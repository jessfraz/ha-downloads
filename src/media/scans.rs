//! Import-driven Plex refreshes run independently of Activity and HA readers.
use crate::media::{
    imports::{NativeImport, WINDOW},
    model::{ApiErrorCode, CoverageState, ImportId, ManagerId},
    plex::Plex,
    requests::{utc_instant, utc_timestamp},
    service::MediaService,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::sync::watch;

#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Checkpoint {
    since: String,
    completed: BTreeMap<ManagerId, BTreeSet<u32>>,
}

impl MediaService {
    pub(super) async fn scan_loop(&self, mut stop: watch::Receiver<bool>) {
        if self.config.plex.url.is_empty()
            || !(self.radarr.configured() || self.sonarr.configured())
        {
            return;
        }
        eprintln!("Downloads: automatic Plex folder scans enabled");
        let started = crate::monitor::unix_ms();
        let mut offset = 0;
        let mut tick = tokio::time::interval(Duration::from_secs(30));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = stop.changed() => return,
                _ = tick.tick() => {}
            }
            // Complete the atomic checkpoint even if shutdown follows the last refresh.
            if self
                .refresh_imports(started, &mut stop, &mut offset)
                .await
                .is_err()
            {
                eprintln!("Downloads: could not checkpoint Plex imports");
            }
            if *stop.borrow() || stop.has_changed().is_err() {
                return;
            }
        }
    }

    async fn refresh_imports(
        &self,
        started: u64,
        stop: &mut watch::Receiver<bool>,
        offset: &mut usize,
    ) -> Result<(), ApiErrorCode> {
        let checkpoint: Checkpoint = match self.store.scan_checkpoint().await? {
            Some(bytes) => {
                serde_json::from_slice(&bytes).map_err(|_| ApiErrorCode::InvalidArguments)?
            }
            None => {
                let initial = Checkpoint {
                    since: utc_timestamp(started)?,
                    completed: BTreeMap::new(),
                };
                self.save_scanned(&initial).await?;
                initial
            }
        };
        let since = utc_instant(&checkpoint.since).ok_or(ApiErrorCode::InvalidArguments)?;
        let mut next = checkpoint.clone();
        let mut pending: BTreeMap<(ManagerId, PathBuf), Vec<u32>> = BTreeMap::new();
        for manager in [ManagerId::Radarr, ManagerId::Sonarr] {
            if !self.manager(manager).configured() {
                continue;
            }
            let (records, source) = tokio::select! {
                _ = stop.changed() => return Ok(()),
                result = self.native_imports(manager) => result
            };
            if !matches!(
                source.state,
                CoverageState::Available | CoverageState::Partial
            ) {
                continue;
            }
            let seen = next.completed.entry(manager).or_default();
            let mut unique = BTreeSet::new();
            for record in &records {
                if !unique.insert(record.id)
                    || seen.contains(&record.id)
                    || utc_instant(&record.date).is_none_or(|at| at < since)
                {
                    continue;
                }
                if let Some(folder) = import_folder(manager, record) {
                    pending
                        .entry((manager, folder.to_owned()))
                        .or_default()
                        .push(record.id);
                }
            }
            // Retain IDs across temporary omissions. Prune only at the history bound.
            if seen.len() + unique.difference(seen).count() > WINDOW {
                seen.retain(|id| unique.contains(id));
            }
        }
        if !pending.is_empty() && self.accepting() {
            let plex = Plex::new(&self.config.plex, &self.egress)
                .map_err(|_| ApiErrorCode::UpstreamUnavailable)?;
            let libraries = tokio::select! {
                _ = stop.changed() => return Ok(()),
                result = plex.import_libraries() => match result {
                    Ok(libraries) => libraries,
                    Err(_) => return Ok(()),
                }
            };
            // Bound catch-up bursts after an outage. A failed request is
            // eligible again on a later poll, never from a read of Activity.
            let targets: Vec<_> = pending
                .into_iter()
                .filter_map(|((manager, folder), ids)| {
                    let section = libraries.section(manager, &folder)?;
                    Some((section, manager, folder, ids))
                })
                .collect();
            // Rotate so a failing section cannot starve the other manager.
            for _ in 0..targets.len().min(32) {
                if !self.accepting() || *stop.borrow() {
                    break;
                }
                let (key, manager, folder, ids) = &targets[*offset % targets.len()];
                *offset = (*offset + 1) % targets.len();
                // Finish this bounded request before saving IDs on shutdown.
                if plex.scan_folder(*key, folder).await.is_ok() {
                    eprintln!(
                        "Downloads: Plex accepted a folder scan for {} {manager} imports",
                        ids.len()
                    );
                    next.completed.entry(*manager).or_default().extend(ids);
                }
            }
        }
        if next != checkpoint {
            self.save_scanned(&next).await?
        }
        Ok(())
    }
    async fn save_scanned(&self, value: &Checkpoint) -> Result<(), ApiErrorCode> {
        let bytes = serde_json::to_vec(value).map_err(|_| ApiErrorCode::InvalidArguments)?;
        self.store.save_scans(&bytes).await
    }
}

fn import_folder(manager: ManagerId, entry: &NativeImport) -> Option<&Path> {
    ImportId::new(manager, entry.id).ok()?;
    if entry.event_type != "downloadFolderImported" {
        return None;
    }
    let title = match manager {
        ManagerId::Radarr => &entry.movie.as_ref()?.path,
        ManagerId::Sonarr => &entry.series.as_ref()?.path,
    };
    let file = entry.data.imported_path.as_deref()?;
    let valid = |s: &str| {
        s.starts_with('/')
            && !s.chars().any(char::is_control)
            && !s.contains('\\')
            && !s
                .split('/')
                .skip(1)
                .any(|part| matches!(part, "" | "." | ".."))
    };
    if !valid(file) || !valid(title) {
        return None;
    }
    let folder = Path::new(file).parent()?;
    folder.starts_with(title).then_some(folder)
}
