//! The notice for an archive read whole.

use super::{READING_EVERY, READING_FIRST};
use crate::explorer::model::Explorer;
use crate::explorer::types::{ExplorerEvent, ReadingNote};
use gpui_kit::AppContext as _;
use gpui_kit::{App, AsyncApp, Context, Global, Task, WeakEntity};
use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

/// How far the first read of an archive has come: the archive's path, and compressed bytes read of its size
/// (`ReadProgress`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ArchiveRead {
    pub(super) archive: String,
    pub(super) done: u64,
    pub(super) total: u64,
}

/// What the archive-reading notice asks glint-core: how far the read has come, and to stop it. The app uses
/// [`ArchiveProbe::core`]; a test puts its own in a global.
#[derive(Clone)]
pub(super) struct ArchiveProbe {
    pub(super) progress: ReadProgress,
    pub(super) cancel: Arc<dyn Fn(&str) + Send + Sync>,
}

/// Asks how far the read of the archive a path is in has come, if one is under way.
pub(super) type ReadProgress = Arc<dyn Fn(&str) -> Option<ArchiveRead> + Send + Sync>;

impl Global for ArchiveProbe {}

impl ArchiveProbe {
    /// glint-core's own (`archive_progress`, `cancel_archive_read`): quick looks at what its reads keep.
    pub(super) fn core() -> Self {
        ArchiveProbe {
            progress: Arc::new(|path| {
                let found = glint_core::archive::archive_progress(path)?;
                Some(ArchiveRead {
                    archive: found.path,
                    done: found.done,
                    total: found.total,
                })
            }),
            cancel: Arc::new(glint_core::archive::cancel_archive_read),
        }
    }
}

pub(super) fn archive_probe(cx: &App) -> ArchiveProbe {
    cx.try_global::<ArchiveProbe>()
        .cloned()
        .unwrap_or_else(ArchiveProbe::core)
}

/// The folders whose reading Stop was pressed on, in lower case: their notice is not shown again while the read
/// winds down.
#[derive(Default)]
pub(super) struct ReadingStops(pub(super) HashSet<String>);

impl Global for ReadingStops {}

pub(super) fn stop_key(target: &str) -> String {
    target.to_lowercase()
}

/// Watches one navigation for an archive being read whole; [`ReadingWatch::finish`] ends it.
pub(super) struct ReadingWatch {
    /// The explorer navigating, which tells the notice ([`ExplorerEvent::Reading`]).
    explorer: WeakEntity<Explorer>,
    target: String,
    /// The notice was shown.
    shown: Rc<Cell<bool>>,
    /// Looks every so often; dropped (cancelled) when the navigation ends.
    _poll: Task<()>,
}

impl ReadingWatch {
    /// The folder is listed or failed: the looking stops and the notice goes.
    pub(super) fn finish(self, cx: &mut AsyncApp) {
        let ReadingWatch {
            explorer,
            target,
            shown,
            _poll: poll,
        } = self;
        drop(poll);
        cx.update(|cx| {
            let stopped = cx.default_global::<ReadingStops>().0.remove(&stop_key(&target));
            // Stop already took the notice away.
            if shown.get()
                && !stopped
                && let Some(explorer) = explorer.upgrade()
            {
                let note = ReadingNote::Ended { target, shown: true };
                explorer.update(cx, |_, cx| cx.emit(ExplorerEvent::Reading(note)));
            }
        });
    }
}

impl Explorer {
    /// Looks, after a moment and then every so often, whether `target` is an archive being read whole, and says
    /// how far along that is ([`ReadingNote`]) until the returned watch is finished.
    pub(super) fn watch_archive_reading(target: &str, cx: &mut Context<Self>) -> ReadingWatch {
        let shown = Rc::new(Cell::new(false));
        let seen = shown.clone();
        let asked = target.to_string();
        let poll = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(READING_FIRST).await;
            loop {
                let probe = cx.update(|cx| archive_probe(cx));
                let looking = asked.clone();
                // Off the UI thread: core's reads keep their state behind a lock.
                let progress = cx.background_spawn(async move { (probe.progress)(&looking) }).await;
                let stopped = cx.update(|cx| {
                    cx.try_global::<ReadingStops>()
                        .is_some_and(|stops| stops.0.contains(&stop_key(&asked)))
                });
                if stopped {
                    return;
                }
                if let Some(read) = progress {
                    seen.set(true);
                    let note = ReadingNote::Progress {
                        target: asked.clone(),
                        archive: read.archive,
                        done: read.done,
                        total: read.total,
                    };
                    if this.update(cx, |_, cx| cx.emit(ExplorerEvent::Reading(note))).is_err() {
                        return;
                    }
                }
                cx.background_executor().timer(READING_EVERY).await;
            }
        });
        ReadingWatch {
            explorer: cx.weak_entity(),
            target: target.to_string(),
            shown,
            _poll: poll,
        }
    }

    /// Stop on the archive-reading notice: the first read of the archive `target` is in is cancelled (its
    /// listing then fails as cancelled, which says nothing), and the notice isn't shown again meanwhile. The
    /// caller takes the notice down once this has returned.
    pub fn stop_archive_reading(target: &str, cx: &mut Context<Self>) {
        cx.default_global::<ReadingStops>().0.insert(stop_key(target));
        let probe = archive_probe(cx);
        let target = target.to_string();
        cx.background_spawn(async move { (probe.cancel)(&target) }).detach();
    }
}
