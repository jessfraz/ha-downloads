//! Delete one native library title. The journal is committed before the only
//! destructive call so a lost response cannot cause a second file deletion.
use crate::media::{
    model::*,
    plex::Plex,
    service::{MediaService, digest, fingerprint, hash, safe_text},
    store::Checkpoint,
    upstream::{TitleDeleteAttempt, UpMovie, UpRoot, UpSeries},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    io::ErrorKind,
    path::{Component as PathComponent, Path, PathBuf},
};

const REVIEW_MS: u64 = 5 * 60 * 1000;
const JOURNAL_LIMIT: usize = 5000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LibraryDeletionState {
    Reviewed,
    CheckingNative,
    CheckingStorage,
    #[serde(alias = "checking_exclusion")]
    CheckingPlex,
    Complete,
    Rejected,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LibraryDeletion {
    pub id: LibraryDeletionId,
    pub identity: MediaIdentity,
    pub title: String,
    pub year: u16,
    pub folder_name: String,
    pub folder_present: bool,
    pub review_expires_at_unix_ms: u64,
    pub state: LibraryDeletionState,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct StoredDeletion {
    actor: String,
    record: LibraryDeletion,
    target: Target,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    removed_request_count: Option<usize>,
}

impl StoredDeletion {
    pub(crate) fn prevents_requests(&self, identity: &MediaIdentity) -> bool {
        self.record.identity == *identity
            && matches!(
                self.record.state,
                LibraryDeletionState::CheckingNative | LibraryDeletionState::CheckingStorage
            )
    }

    pub(crate) fn removed_title(&self) -> Option<(&MediaIdentity, usize)> {
        self.removed_request_count
            .map(|count| (&self.record.identity, count))
    }

    pub(crate) fn migrate_activity_cutoff(&mut self, request_count: usize) -> bool {
        if self.removed_request_count.is_none()
            && matches!(
                self.record.state,
                LibraryDeletionState::CheckingPlex | LibraryDeletionState::Complete
            )
        {
            // Version 0.6 blocked all new requests for a removed title. Every
            // request currently in that journal predates reopening the title.
            self.removed_request_count = Some(request_count);
            return true;
        }
        false
    }
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
struct Target {
    connection: String,
    plex_connection: String,
    upstream_id: u32,
    root_id: u32,
    root: PathBuf,
    root_identity: FileIdentity,
    folder: PathBuf,
    folder_identity: Option<FileIdentity>,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
struct FileIdentity {
    device: u64,
    inode: u64,
}

struct Candidate {
    id: u32,
    title: String,
    year: u16,
    path: String,
}

struct LibrarySource {
    manager: ManagerId,
    collection: &'static str,
}

impl LibrarySource {
    fn for_title(identity: &MediaIdentity) -> Self {
        match identity {
            MediaIdentity::Movie { .. } => Self {
                manager: ManagerId::Radarr,
                collection: "movie",
            },
            MediaIdentity::Series { .. } => Self {
                manager: ManagerId::Sonarr,
                collection: "series",
            },
        }
    }
}

impl MediaService {
    pub async fn preview_deletion(
        &self,
        actor: &str,
        identity: MediaIdentity,
    ) -> Result<LibraryDeletion, ApiErrorCode> {
        let _guard = self.operations.lock().await;
        let existing = self.store.snapshot().await;
        if let Some(prior) = existing
            .deletions
            .iter()
            .find(|row| row.prevents_requests(&identity))
        {
            return Ok(prior.record.clone());
        }
        self.ensure_no_pending_request(&identity).await?;
        let (candidate, target) = self.deletion_target(&identity).await?;
        let folder_name = target
            .folder
            .file_name()
            .and_then(|part| part.to_str())
            .ok_or(ApiErrorCode::UnsafeLibraryFolder)?;
        let deadline = crate::monitor::unix_ms().saturating_add(REVIEW_MS);
        let id = LibraryDeletionId::from_digest(digest(&[
            actor,
            &fingerprint(&target)?,
            &deadline.to_string(),
            &existing.deletions.len().to_string(),
        ]));
        let record = LibraryDeletion {
            id,
            identity,
            title: safe_text(&candidate.title, 300),
            year: candidate.year,
            folder_name: safe_text(folder_name, 300),
            folder_present: target.folder_identity.is_some(),
            review_expires_at_unix_ms: deadline,
            state: LibraryDeletionState::Reviewed,
        };
        self.store
            .update(|state| {
                state.deletions.retain(|row| {
                    if row.record.state == LibraryDeletionState::Rejected {
                        return row.record.review_expires_at_unix_ms >= crate::monitor::unix_ms();
                    }
                    row.record.state != LibraryDeletionState::Reviewed
                        || (row.record.review_expires_at_unix_ms >= crate::monitor::unix_ms()
                            && (row.actor != actor || row.record.identity != record.identity))
                });
                if state.deletions.len() >= JOURNAL_LIMIT {
                    return Err(ApiErrorCode::UpstreamUnavailable);
                }
                state.deletions.push(StoredDeletion {
                    actor: actor.into(),
                    record: record.clone(),
                    target,
                    removed_request_count: None,
                });
                Ok(record)
            })
            .await
    }

    pub async fn confirm_deletion(
        &self,
        actor: &str,
        id: &LibraryDeletionId,
    ) -> Result<LibraryDeletion, ApiErrorCode> {
        self.check_deletion(id, Some(actor)).await
    }

    pub async fn deletion_status(
        &self,
        id: &LibraryDeletionId,
    ) -> Result<LibraryDeletion, ApiErrorCode> {
        self.check_deletion(id, None).await
    }

    async fn check_deletion(
        &self,
        id: &LibraryDeletionId,
        confirming_actor: Option<&str>,
    ) -> Result<LibraryDeletion, ApiErrorCode> {
        let _guard = self.operations.lock().await;
        let snapshot = self.store.snapshot().await;
        let mut saved = snapshot
            .deletions
            .iter()
            .find(|row| &row.record.id == id)
            .cloned()
            .ok_or(ApiErrorCode::NotFound)?;
        if matches!(
            saved.record.state,
            LibraryDeletionState::Complete | LibraryDeletionState::Rejected
        ) {
            return Ok(saved.record);
        }
        let identity = &saved.record.identity;
        let source = LibrarySource::for_title(identity);
        let manager = self.manager(source.manager);
        let route = format!("{}/{}", source.collection, saved.target.upstream_id);
        if saved.target.connection != self.library_connection(source.manager)
            || saved.target.plex_connection != hash(&[&self.config.plex.url])
        {
            return Err(ApiErrorCode::LibraryReviewChanged);
        }
        if saved.record.state == LibraryDeletionState::Reviewed {
            let Some(actor) = confirming_actor else {
                return Ok(saved.record);
            };
            if saved.actor != actor {
                return Err(ApiErrorCode::PermissionDenied);
            }
            if saved.record.review_expires_at_unix_ms < crate::monitor::unix_ms() {
                return Err(ApiErrorCode::LibraryReviewChanged);
            }
            if let Some(prior) = snapshot
                .deletions
                .iter()
                .find(|row| row.prevents_requests(identity))
            {
                return Ok(prior.record.clone());
            }
            self.ensure_no_pending_request(identity).await?;
            let (latest, target) = self.deletion_target(identity).await?;
            if target != saved.target
                || safe_text(&latest.title, 300) != saved.record.title
                || latest.year != saved.record.year
            {
                return Err(ApiErrorCode::LibraryReviewChanged);
            }
            self.set_deletion_state(id, LibraryDeletionState::CheckingNative)
                .await?;
            saved.record.state = LibraryDeletionState::CheckingNative;
            // A lost response leaves a durable readback operation. Retrying an
            // approved receipt never issues a second native DELETE.
            if matches!(
                manager.delete_title(&route).await,
                TitleDeleteAttempt::Rejected
            ) {
                self.set_deletion_state(id, LibraryDeletionState::Rejected)
                    .await?;
                saved.record.state = LibraryDeletionState::Rejected;
                return Ok(saved.record);
            }
        }
        // Once the native title and its folder are gone, a later request owns any
        // replacement. An old receipt must never inspect or refresh the new copy.
        let entering_plex = saved.record.state != LibraryDeletionState::CheckingPlex;
        if entering_plex {
            let observed = self.native_removal(&source, &saved.target, &route).await?;
            if observed != saved.record.state {
                self.set_deletion_state(id, observed).await?;
                saved.record.state = observed;
            }
            if observed != LibraryDeletionState::CheckingPlex {
                return Ok(saved.record);
            }
        }
        if !self.config.plex.url.is_empty()
            && let Ok(plex) = Plex::new(&self.config.plex, &self.egress)
            && plex
                .confirm_title_removed(
                    identity,
                    &saved.target.folder,
                    &saved.target.root,
                    entering_plex,
                )
                .await
                == Ok(true)
        {
            self.set_deletion_state(id, LibraryDeletionState::Complete)
                .await?;
            saved.record.state = LibraryDeletionState::Complete;
        }
        Ok(saved.record)
    }

    async fn set_deletion_state(
        &self,
        id: &LibraryDeletionId,
        state: LibraryDeletionState,
    ) -> Result<(), ApiErrorCode> {
        self.store
            .update(|journal| {
                let saved = journal
                    .deletions
                    .iter_mut()
                    .find(|row| &row.record.id == id)
                    .ok_or(ApiErrorCode::NotFound)?;
                if state == LibraryDeletionState::CheckingPlex {
                    // The idempotency journal is append-only. Capture its length while
                    // the native-removal lock still excludes replacement requests.
                    saved.removed_request_count = Some(journal.requests.len());
                }
                saved.record.state = state;
                Ok(())
            })
            .await
    }

    async fn ensure_no_pending_request(
        &self,
        identity: &MediaIdentity,
    ) -> Result<(), ApiErrorCode> {
        let journal = self.store.snapshot().await;
        if journal.requests.iter().any(|row| {
            row.record.input.identity() == *identity
                && !matches!(row.checkpoint, Checkpoint::Complete)
        }) {
            return Err(ApiErrorCode::LibraryDownloadActive);
        }
        Ok(())
    }

    fn library_connection(&self, manager: ManagerId) -> String {
        let url = match manager {
            ManagerId::Radarr => &self.config.radarr.url,
            ManagerId::Sonarr => &self.config.sonarr.url,
        };
        hash(&[url])
    }

    async fn deletion_target(
        &self,
        identity: &MediaIdentity,
    ) -> Result<(Candidate, Target), ApiErrorCode> {
        let source = LibrarySource::for_title(identity);
        let (movies, series, movie_roots, series_roots) = tokio::try_join!(
            self.radarr.get::<Vec<UpMovie>>("movie", &[]),
            self.sonarr.get::<Vec<UpSeries>>("series", &[]),
            self.radarr.get::<Vec<UpRoot>>("rootfolder", &[]),
            self.sonarr.get::<Vec<UpRoot>>("rootfolder", &[]),
        )?;
        if movies.len() > 10_000
            || series.len() > 10_000
            || movie_roots.len() > 1000
            || series_roots.len() > 1000
        {
            return Err(ApiErrorCode::InvalidUpstreamResponse);
        }
        let roots = match source.manager {
            ManagerId::Radarr => &movie_roots,
            ManagerId::Sonarr => &series_roots,
        };
        let mut candidates = movies
            .into_iter()
            .filter_map(|movie| {
                let tmdb_id = TmdbId::try_from(movie.tmdb_id).ok()?;
                Some((
                    MediaIdentity::Movie { tmdb_id },
                    Candidate {
                        id: movie.id,
                        title: movie.title,
                        year: movie.year,
                        path: movie.path,
                    },
                ))
            })
            .chain(series.into_iter().filter_map(|show| {
                let tvdb_id = TvdbId::try_from(show.tvdb_id).ok()?;
                Some((
                    MediaIdentity::Series { tvdb_id },
                    Candidate {
                        id: show.id,
                        title: show.title,
                        year: show.year,
                        path: show.path,
                    },
                ))
            }))
            .collect::<Vec<_>>();
        let index = candidates
            .iter()
            .position(|(key, _)| key == identity)
            .ok_or(ApiErrorCode::NotFound)?;
        let (_, candidate) = candidates.swap_remove(index);
        let folder = PathBuf::from(&candidate.path);
        let root = folder
            .parent()
            .filter(|root| *root != self.library_mount && root.starts_with(&self.library_mount))
            .ok_or(ApiErrorCode::UnsafeLibraryFolder)?;
        if candidate.id == 0
            || !plain_absolute_path(&folder)
            || candidates.iter().any(|(key, _)| key == identity)
        {
            return Err(ApiErrorCode::UnsafeLibraryFolder);
        }
        let root_entry = roots
            .iter()
            .find(|native| Path::new(&native.path) == root && native.id > 0)
            .ok_or(ApiErrorCode::UnsafeLibraryFolder)?;
        let titles: Vec<_> = candidates
            .into_iter()
            .filter(|(_, record)| !record.path.is_empty())
            .map(|(_, record)| PathBuf::from(record.path))
            .collect();
        let registered: Vec<_> = movie_roots
            .iter()
            .chain(&series_roots)
            .map(|root| PathBuf::from(&root.path))
            .collect();
        let mount = self.library_mount.clone();
        let reviewed_folder = folder.clone();
        tokio::task::spawn_blocking(move || {
            exclusive_folder(&mount, &reviewed_folder, titles, registered)
        })
        .await
        .map_err(|_| ApiErrorCode::UpstreamUnavailable)??;
        let (queue, coverage) = self.queue_records(source.manager).await;
        if coverage.state != CoverageState::Available {
            return Err(ApiErrorCode::UpstreamUnavailable);
        }
        if queue.iter().any(|entry| match source.manager {
            ManagerId::Radarr => entry.movie_id.or_else(|| entry.movie.as_ref().map(|movie| movie.id)),
            ManagerId::Sonarr => entry.series_id.or_else(|| entry.series.as_ref().map(|series| series.id)),
        } == Some(candidate.id)) {
            return Err(ApiErrorCode::LibraryDownloadActive);
        }
        let root_identity = directory_identity(root).await?;
        let folder_identity = match tokio::fs::symlink_metadata(&folder).await {
            Ok(_) => Some(directory_identity(&folder).await?),
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(_) => return Err(ApiErrorCode::UnsafeLibraryFolder),
        };
        if folder_identity.is_some_and(|folder| root_identity.device != folder.device) {
            return Err(ApiErrorCode::UnsafeLibraryFolder);
        }
        let target = Target {
            connection: self.library_connection(source.manager),
            plex_connection: hash(&[&self.config.plex.url]),
            upstream_id: candidate.id,
            root_id: root_entry.id,
            root: root.to_owned(),
            root_identity,
            folder,
            folder_identity,
        };
        Ok((candidate, target))
    }

    async fn native_removal(
        &self,
        source: &LibrarySource,
        target: &Target,
        route: &str,
    ) -> Result<LibraryDeletionState, ApiErrorCode> {
        let manager = self.manager(source.manager);
        let removed = match source.manager {
            ManagerId::Radarr => matches!(
                manager.get::<UpMovie>(route, &[]).await,
                Err(ApiErrorCode::NotFound)
            ),
            ManagerId::Sonarr => matches!(
                manager.get::<UpSeries>(route, &[]).await,
                Err(ApiErrorCode::NotFound)
            ),
        };
        if !removed || directory_identity(&target.root).await? != target.root_identity {
            return Ok(LibraryDeletionState::CheckingNative);
        }
        match tokio::fs::symlink_metadata(&target.folder).await {
            Ok(_) => return Ok(LibraryDeletionState::CheckingStorage),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(_) => return Ok(LibraryDeletionState::CheckingNative),
        }
        Ok(LibraryDeletionState::CheckingPlex)
    }
}

fn plain_absolute_path(path: &Path) -> bool {
    path.is_absolute()
        && path
            .components()
            .all(|part| matches!(part, PathComponent::RootDir | PathComponent::Normal(_)))
}

fn exclusive_folder(
    mount: &Path,
    folder: &Path,
    titles: Vec<PathBuf>,
    roots: Vec<PathBuf>,
) -> Result<(), ApiErrorCode> {
    let paths = titles
        .into_iter()
        .map(|path| (path, true))
        .chain(roots.into_iter().map(|path| (path, false)));
    for (path, title) in paths {
        if !plain_absolute_path(&path) {
            return Err(ApiErrorCode::UnsafeLibraryFolder);
        }
        if !path.starts_with(mount) {
            continue;
        }
        let real = observable_path(&path, mount)?;
        if [path, real]
            .iter()
            .any(|path| path.starts_with(folder) || (title && folder.starts_with(path)))
        {
            return Err(ApiErrorCode::UnsafeLibraryFolder);
        }
    }
    Ok(())
}

fn observable_path(path: &Path, mount: &Path) -> Result<PathBuf, ApiErrorCode> {
    let mut ancestor = path;
    let mut missing = Vec::new();
    loop {
        match std::fs::canonicalize(ancestor) {
            Ok(mut real) => {
                real.extend(missing.into_iter().rev());
                return Ok(real);
            }
            Err(error) if error.kind() == ErrorKind::NotFound && ancestor != mount => {
                // Preserve nonexistent title paths using their closest real
                // ancestor. A broken link has no verifiable location.
                if !matches!(std::fs::symlink_metadata(ancestor), Err(error) if error.kind() == ErrorKind::NotFound)
                {
                    return Err(ApiErrorCode::UnsafeLibraryFolder);
                }
                missing.push(
                    ancestor
                        .file_name()
                        .ok_or(ApiErrorCode::UnsafeLibraryFolder)?,
                );
                ancestor = ancestor.parent().ok_or(ApiErrorCode::UnsafeLibraryFolder)?;
            }
            Err(_) => return Err(ApiErrorCode::UnsafeLibraryFolder),
        }
    }
}

async fn directory_identity(path: &Path) -> Result<FileIdentity, ApiErrorCode> {
    let canonical = tokio::fs::canonicalize(path)
        .await
        .map_err(|_| ApiErrorCode::UnsafeLibraryFolder)?;
    if canonical != path || !plain_absolute_path(path) {
        return Err(ApiErrorCode::UnsafeLibraryFolder);
    }
    let metadata = tokio::fs::symlink_metadata(path)
        .await
        .map_err(|_| ApiErrorCode::UnsafeLibraryFolder)?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(ApiErrorCode::UnsafeLibraryFolder);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(FileIdentity {
            device: metadata.dev(),
            inode: metadata.ino(),
        })
    }
    #[cfg(not(unix))]
    {
        Err(ApiErrorCode::UnsafeLibraryFolder)
    }
}
