//! One status-ordered view over both managers, before pagination.
use crate::media::{
    catalog::{media_key, movie_item, queue_acquisition, series_item},
    model::*,
    service::MediaService,
    upstream::UpQueue,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

impl MediaService {
    pub async fn library(&self, query: LibraryQuery) -> Result<LibraryPage, ApiErrorCode> {
        let limit = query.limit.unwrap_or(20);
        if !(1..=100).contains(&limit) {
            return Err(ApiErrorCode::InvalidArguments);
        }
        let after = query
            .page_token
            .as_deref()
            .map(|token| {
                if token.len() > 2048 {
                    return Err(ApiErrorCode::InvalidArguments);
                }
                let cursor: Cursor =
                    serde_json::from_str(token).map_err(|_| ApiErrorCode::InvalidArguments)?;
                if cursor.filter != query.status {
                    return Err(ApiErrorCode::InvalidArguments);
                }
                Ok(cursor.order)
            })
            .transpose()?;
        let (
            (movies, movie_source),
            (series, tv_source),
            movie_choices,
            tv_choices,
            movie_queue,
            tv_queue,
        ) = tokio::join!(
            self.movie_records(),
            self.series_records(),
            self.native_choices(ManagerId::Radarr),
            self.native_choices(ManagerId::Sonarr),
            self.queue_records(ManagerId::Radarr),
            self.queue_records(ManagerId::Sonarr),
        );
        let mut entries = Vec::with_capacity(movies.len() + series.len());
        let movie_activity = queue_by_title(&movie_queue.0, |entry| {
            entry
                .movie_id
                .or_else(|| entry.movie.as_ref().map(|movie| movie.id))
        });
        let tv_activity = queue_by_title(&tv_queue.0, |entry| {
            entry
                .series_id
                .or_else(|| entry.series.as_ref().map(|series| series.id))
        });
        for movie in movies {
            let id = movie.id;
            let availability = movie_choices
                .as_ref()
                .map_or(RequestAvailability::ParentSetupRequired, |choices| {
                    choices.movie_availability(&movie)
                });
            let item = movie_item(movie, availability)?;
            entries.push(library_entry(
                item,
                movie_activity.get(&id).copied(),
                &movie_source,
                &movie_queue.1,
            ));
        }
        for show in series {
            let id = show.id;
            let availability = tv_choices
                .as_ref()
                .map_or(RequestAvailability::ParentSetupRequired, |choices| {
                    choices.series_availability(&show)
                });
            let item = series_item(show, availability)?;
            entries.push(library_entry(
                item,
                tv_activity.get(&id).copied(),
                &tv_source,
                &tv_queue.1,
            ));
        }
        let mut counts = BTreeMap::new();
        // Keys are computed once, including the case-folded title. Movie and TV
        // identities break ties, even when two releases share title and year.
        let mut matches = Vec::new();
        for entry in entries {
            *counts.entry(entry.status).or_insert(0_u32) += 1;
            if query.status.is_some_and(|status| status != entry.status) {
                continue;
            }
            let title = match &entry.media {
                MediaItem::Movie { title, .. } | MediaItem::Series { title, .. } => title,
            };
            let order = Order {
                status: entry.status,
                title: title.to_lowercase(),
                id: media_key(&entry.media),
            };
            if after.as_ref().is_none_or(|anchor| order > *anchor) {
                matches.push((order, entry));
            }
        }
        matches.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
        let more = matches.len() > limit as usize;
        matches.truncate(limit as usize);
        let next_page = if more {
            matches
                .last()
                .map(|(order, _)| {
                    serde_json::to_string(&Cursor {
                        filter: query.status,
                        order: order.clone(),
                    })
                    .map_err(|_| ApiErrorCode::InvalidUpstreamResponse)
                })
                .transpose()?
        } else {
            None
        };
        Ok(LibraryPage {
            items: matches.into_iter().map(|(_, entry)| entry).collect(),
            next_page,
            counts,
            coverage: vec![movie_source, tv_source],
        })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    filter: Option<LibraryStatus>,
    order: Order,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Ord, PartialOrd)]
#[serde(deny_unknown_fields)]
struct Order {
    status: LibraryStatus,
    title: String,
    id: String,
}

fn queue_by_title(
    records: &[UpQueue],
    id: impl Fn(&UpQueue) -> Option<u32>,
) -> BTreeMap<u32, &UpQueue> {
    let mut result = BTreeMap::new();
    for entry in records {
        let Some(id) = id(entry) else { continue };
        let current = result.entry(id).or_insert(entry);
        if queue_rank(entry) < queue_rank(current) {
            *current = entry;
        }
    }
    result
}
fn queue_rank(entry: &UpQueue) -> u8 {
    match queue_acquisition(entry) {
        Acquisition::Blocked { .. } => 0,
        Acquisition::Importing => 1,
        Acquisition::Downloading { .. } => 2,
        _ => 3,
    }
}

fn library_entry(
    mut media: MediaItem,
    queue: Option<&UpQueue>,
    source: &SourceCoverage,
    queue_source: &SourceCoverage,
) -> LibraryEntry {
    let (acquisition, partial, known_missing) = match &mut media {
        MediaItem::Movie { acquisition, .. } => (acquisition, false, true),
        MediaItem::Series {
            seasons,
            acquisition,
            ..
        } => {
            let mut known = seasons
                .iter()
                .filter(|s| s.number > 0 && s.monitored)
                .peekable();
            let complete =
                known.peek().is_some() && known.clone().all(|s| s.state == SeasonState::Imported);
            let any_files = seasons
                .iter()
                .any(|s| s.imported_count.is_some_and(|count| count > 0));
            let known_missing =
                known.peek().is_some() && known.all(|s| s.state == SeasonState::Missing);
            if complete {
                *acquisition = Acquisition::Imported;
            }
            (acquisition, any_files, known_missing)
        }
    };
    let status = if source.state != CoverageState::Available {
        LibraryStatus::Unverified
    } else if matches!(acquisition, Acquisition::Imported) {
        LibraryStatus::Imported
    } else if let Some(entry) = queue.filter(|_| {
        queue_source.state == CoverageState::Available
            || queue_source.state == CoverageState::Partial
    }) {
        *acquisition = queue_acquisition(entry);
        match acquisition {
            Acquisition::Blocked { .. } => LibraryStatus::Attention,
            Acquisition::Downloading { .. } | Acquisition::Importing => LibraryStatus::InProgress,
            _ if partial => LibraryStatus::Partial,
            Acquisition::Waiting => LibraryStatus::Waiting,
            _ => LibraryStatus::Unverified,
        }
    } else if partial {
        LibraryStatus::Partial
    } else if known_missing && queue_source.state == CoverageState::Available {
        *acquisition = Acquisition::Waiting;
        LibraryStatus::Waiting
    } else {
        LibraryStatus::Unverified
    };
    LibraryEntry { status, media }
}
