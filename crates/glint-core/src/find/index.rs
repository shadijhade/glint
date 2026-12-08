//! The index service's part of a search, and whether the running service reads all of a query.

use super::{Engine, FindOptions, IndexCancel, Out};
use crate::fsx::Entry;
use glint_query::Filters;
use std::sync::PoisonError;
use std::sync::atomic::{AtomicBool, Ordering};

/// What the index answered: the folders it couldn't (searched with fd instead), whether it stopped at
/// the result limit, and whether these are close matches.
pub(super) struct Answered {
    pub(super) skipped: Vec<String>,
    pub(super) limited: bool,
    pub(super) fuzzy: bool,
}

/// Asks the index service. None when it isn't running, isn't allowed, or covers none of `roots`.
pub(super) fn search_index(
    roots: &[String],
    query: &str,
    options: &FindOptions,
    stop: &AtomicBool,
    cancel: &IndexCancel,
    out: &mut Out<'_>,
) -> Option<Answered> {
    use shadui_index::client::{self, Event};
    let request = index_request(roots, query, options, options.index.marks && same_service());
    let mut answered = None;
    // A failure halfway keeps what arrived; one before the plan leaves everything to fd.
    let _ = client::search_until(&request, cancel, |event| {
        if stop.load(Ordering::SeqCst) {
            return false;
        }
        match event {
            Event::Plan { indexed, skipped } => {
                if indexed.is_empty() {
                    return false;
                }
                out.started(if skipped.is_empty() {
                    Engine::Index
                } else {
                    Engine::IndexAndFd
                });
                answered = Some(Answered {
                    skipped,
                    limited: false,
                    fuzzy: false,
                });
            }
            Event::Hits(hits) => add_hits(hits, out),
            Event::Done { limited, fuzzy, .. } => {
                if let Some(answered) = answered.as_mut() {
                    (answered.limited, answered.fuzzy) = (limited, fuzzy);
                }
            }
        }
        true
    });
    answered
}

/// The request for the index. `marks` is whether the service is known to read it.
pub(super) fn index_request(
    roots: &[String],
    query: &str,
    options: &FindOptions,
    marks: bool,
) -> shadui_index::proto::SearchRequest {
    shadui_index::proto::SearchRequest {
        query: query.to_string(),
        roots: roots.to_vec(),
        hidden: options.hidden,
        exclude: options.exclude.clone(),
        max_results: options.max_results,
        matching: shadui_index::proto::SearchMatching {
            fuzzy: options.index.fuzzy,
            rank: options.index.rank,
        },
        answer: shadui_index::proto::SearchAnswer {
            marks,
            count_only: false,
        },
    }
}

/// A batch of the index's hits becomes entries; the ones found by a comment or a tag are told as `Marked`.
pub(super) fn add_hits(hits: Vec<shadui_index::proto::Hit>, out: &mut Out<'_>) {
    for hit in hits {
        let name = hit.path.rsplit('\\').next().unwrap_or(&hit.path).into();
        let by = hit.by;
        out.push_hit(
            Entry {
                name,
                path: Some(hit.path.into()),
                dir: hit.dir,
                size: hit.size,
                modified: hit.modified,
                attrs: hit.attrs,
            },
            by,
        );
    }
}

/// Whether the running service is this app's version (so it reads every filter this app knows). Asked before
/// every search with a filter or a path (as each key is typed), and the service counts every record to answer,
/// so the answer is kept a minute; a service that didn't answer is asked again next time.
pub(crate) fn same_service() -> bool {
    static KNOWN: std::sync::Mutex<Option<(bool, std::time::Instant)>> = std::sync::Mutex::new(None);
    const KNOWN_FOR: std::time::Duration = std::time::Duration::from_secs(60);
    if let Some((same, at)) = *KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
        && at.elapsed() < KNOWN_FOR
    {
        return same;
    }
    let Ok(status) = shadui_index::client::status() else {
        return false;
    };
    let same = status.version == shadui_index::VERSION;
    *KNOWN.lock().unwrap_or_else(PoisonError::into_inner) = Some((same, std::time::Instant::now()));
    same
}

/// Whether the running service reads all of a query: an older one reads ext: and the like, and paths
/// (src\lib, path:docs), as part of a name and finds nothing, so fd answers those until it's updated.
/// Asking it can wait on its pipe.
pub(crate) fn service_reads(terms: &[String], filters: &Filters) -> bool {
    any_service_reads(terms, filters) || same_service()
}

/// A query of names alone, which every version of the service reads.
pub(super) fn any_service_reads(terms: &[String], filters: &Filters) -> bool {
    filters.is_empty() && !terms.iter().any(|t| glint_query::is_path_term(t))
}
