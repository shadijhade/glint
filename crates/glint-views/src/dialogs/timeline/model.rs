//! The timeline's model: where the scan comes from, what the dialog does to the app, the scan's state and
//! the filters over its answer.

use crate::dialogs::action_run::{CoreError, Fut};
use crate::kit::prelude::*;
use crate::{core_bridge, explorer, t};
use glint_core::timeline::{LiveFsEvent, TimelineEntry, TimelineReport};
use glint_model::location::Location;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

/// One hour: where the dialog starts (`DEFAULT_WINDOW_MS`).
pub const DEFAULT_WINDOW_MS: i64 = 60 * 60 * 1000;

const MINUTE: i64 = 60 * 1000;
pub(super) const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// The time horizons offered: short label, long name, milliseconds.
pub(super) fn windows() -> [(SharedString, SharedString, i64); 6] {
    [
        // For translators: the last 15 minutes, in short, on a small button.
        (t!("15m"), t!("Last 15 minutes"), 15 * MINUTE),
        // For translators: the last hour, in short, on a small button.
        (t!("1h"), t!("Last hour"), HOUR),
        // For translators: the last 6 hours, in short, on a small button.
        (t!("6h"), t!("Last 6 hours"), 6 * HOUR),
        (t!("24h"), t!("Last 24 hours"), DAY),
        (t!("7d"), t!("Last 7 days"), 7 * DAY),
        (t!("30d"), t!("Last 30 days"), 30 * DAY),
    ]
}

/// The shortest horizon that goes back to `at`: its long name and milliseconds.
pub(super) fn horizon_to(at: i64, now: i64) -> Option<(SharedString, i64)> {
    let ago = now.saturating_sub(at);
    let shortest = windows().into_iter().find(|(_, _, ms)| ago < *ms);
    shortest.map(|(_, name, ms)| (name, ms))
}

/// What the dialog asks glint-core: glint-core's in the app, a fake in tests.
#[derive(Clone)]
pub struct Source {
    /// Scans a folder over a time horizon (`scan_timeline(root, window_ms)`).
    pub scan: Arc<dyn Fn(String, i64) -> Fut<TimelineReport, CoreError> + Send + Sync>,
    /// Stops the scan under way (`cancel_timeline`).
    pub stop: Arc<dyn Fn() + Send + Sync>,
}

impl Source {
    /// glint-core's timeline.
    pub fn core() -> Self {
        Self {
            scan: Arc::new(|root, window_ms| {
                Box::pin(async move {
                    glint_core::timeline::scan_timeline(root.into(), window_ms)
                        .await
                        .map_err(CoreError::failed)
                })
            }),
            stop: Arc::new(glint_core::timeline::cancel_timeline),
        }
    }
}

/// What happens to a path, given the app.
type OnPath = Rc<dyn Fn(&str, &mut App)>;

/// What the dialog does to the rest of the app: the explorer's, in the app; recorders in tests.
#[derive(Clone)]
pub struct Effects {
    /// Shows a file in its folder, selected.
    pub reveal: OnPath,
    /// Opens a folder in the active tab (`navigate`).
    pub navigate: OnPath,
    /// Shows a file in Windows' File Explorer.
    pub show_in_file_explorer: OnPath,
}

impl Effects {
    /// The explorer's and Windows'.
    #[must_use]
    pub fn app() -> Self {
        Self {
            // The scan names files and folders as text.
            reveal: Rc::new(|path, cx| {
                if let Some(explorer) = explorer::try_explorer(cx) {
                    let options = explorer::NavOptions::default().selecting(path);
                    let folder = Location::parse(path).parent();
                    explorer.update(cx, |explorer, cx| explorer.navigate(folder, options, cx));
                }
            }),
            navigate: Rc::new(|path, cx| {
                if let Some(explorer) = explorer::try_explorer(cx) {
                    let folder = Location::parse(path);
                    explorer.update(cx, |explorer, cx| {
                        explorer.navigate(folder, explorer::NavOptions::default(), cx);
                    });
                }
            }),
            show_in_file_explorer: Rc::new(|path, cx| {
                // `explorer.exe /select,"path"` opens the folder with the file chosen. Starting it is quick, but
                // it still isn't done on the UI thread.
                let path = path.to_string();
                cx.background_spawn(async move {
                    use std::os::windows::process::CommandExt;
                    if let Err(error) = std::process::Command::new("explorer.exe")
                        .raw_arg(format!("/select,\"{path}\""))
                        .spawn()
                    {
                        glint_core::crash::note(format_args!("couldn't start Explorer for {path}: {error}"));
                    }
                })
                .detach();
            }),
        }
    }
}

/// Where the scan stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Reading modification times across the folder.
    Loading,
    /// Core couldn't scan, with the reason.
    Failed(CoreError),
    /// `report` is the answer.
    Ready,
}

/// The recent changes under a folder, for one time horizon.
pub struct Timeline {
    root: String,
    window_ms: i64,
    source: Source,
    state: State,
    /// The last answer, shared with the view's rows: a render clones the handle, never the report.
    report: Option<Rc<TimelineReport>>,
    /// The scan asked for last: an older one that answers late is ignored.
    run: u64,
}

impl Timeline {
    /// A model for `root`. It scans nothing until [`Timeline::scan`].
    #[must_use]
    pub fn new(root: String, window_ms: i64, source: Source) -> Self {
        Self {
            root,
            window_ms,
            source,
            state: State::Loading,
            report: None,
            run: 0,
        }
    }

    #[must_use]
    pub fn root(&self) -> &str {
        &self.root
    }

    #[must_use]
    pub fn window_ms(&self) -> i64 {
        self.window_ms
    }

    #[must_use]
    pub fn state(&self) -> &State {
        &self.state
    }

    #[must_use]
    pub fn report(&self) -> Option<&Rc<TimelineReport>> {
        self.report.as_ref()
    }

    /// Scans over `window_ms` (`None`: the horizon already chosen), in the background. A scan still running is
    /// stopped first: its answer would be ignored, and it would compete with this one for the engine's threads.
    pub fn scan(&mut self, window_ms: Option<i64>, cx: &mut Context<Self>) {
        if let Some(window_ms) = window_ms {
            self.window_ms = window_ms;
        }
        if self.run > 0 && self.state == State::Loading {
            (self.source.stop)();
        }
        self.run += 1;
        let run = self.run;
        self.state = State::Loading;
        cx.notify();
        let read = (self.source.scan)(self.root.clone(), self.window_ms);
        cx.spawn(async move |this, cx| {
            let result = core_bridge::call(read).await;
            this.update(cx, |this, cx| {
                if this.run != run {
                    return;
                }
                match result {
                    Ok(report) => {
                        this.report = Some(Rc::new(report));
                        this.state = State::Ready;
                    }
                    Err(error) => this.state = State::Failed(error),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Drop for Timeline {
    /// Closing the dialog stops a scan still running.
    fn drop(&mut self) {
        if self.state == State::Loading {
            (self.source.stop)();
        }
    }
}

/// Which list is showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    /// The files changed over the horizon, newest first.
    History,
    /// What Glint saw change since it started.
    Live,
}

/// Indexes of `entries` whose name or path holds `query` (case-insensitive, trimmed) and, if given, that sit
/// directly in `folder`.
#[must_use]
pub fn filter_entries(entries: &[TimelineEntry], query: &str, folder: Option<&str>) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    entries
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            if folder.is_some_and(|f| !e.folder.eq_ignore_ascii_case(f) && e.folder.to_lowercase() != f.to_lowercase())
            {
                return false;
            }
            q.is_empty() || e.name.to_lowercase().contains(&q) || e.path.to_lowercase().contains(&q)
        })
        .map(|(ix, _)| ix)
        .collect()
}

/// Indexes of the live events whose name or path holds `query`.
#[must_use]
pub fn filter_live(events: &[LiveFsEvent], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    events
        .iter()
        .enumerate()
        .filter(|(_, e)| q.is_empty() || e.name.to_lowercase().contains(&q) || e.path.to_lowercase().contains(&q))
        .map(|(ix, _)| ix)
        .collect()
}

/// A folder as the list shows it: from the root down (`sub\deeper`), "." for the root itself, else whole.
pub(super) fn relative_folder(root: &str, folder: &str) -> String {
    let mut rest = Path::new(folder).components();
    for part in Path::new(root).components() {
        match rest.next() {
            Some(found) if found.as_os_str().eq_ignore_ascii_case(part.as_os_str()) => {}
            _ => return folder.to_string(),
        }
    }
    let rest = glint_model::paths::into_text(rest.as_path().as_os_str());
    let rest = rest.trim_start_matches(['\\', '/']);
    if rest.is_empty() {
        ".".to_string()
    } else {
        rest.to_string()
    }
}

/// The width of a hot folder's bar, in percent of the busiest's, at least 4.
pub(super) fn bar_percent(bytes: u64, busiest: u64) -> f32 {
    let busiest = busiest.max(1);
    let pct = (glint_model::num::nearest_f64(bytes) / glint_model::num::nearest_f64(busiest) * 100.0).round();
    glint_model::num::nearest_f32(pct.clamp(4.0, 100.0))
}

#[cfg(test)]
mod tests {
    use super::relative_folder;

    #[test]
    fn a_folder_is_shown_from_the_root_only_while_it_is_under_it() {
        assert_eq!(relative_folder("C:\\Work", "C:\\Work\\src\\deep"), "src\\deep");
        assert_eq!(relative_folder("C:\\Work", "C:\\Work"), ".");
        assert_eq!(relative_folder("C:\\Work", "D:\\Elsewhere"), "D:\\Elsewhere");
        // A folder whose name only starts with the root's is not under it.
        assert_eq!(relative_folder("C:\\foo", "C:\\foobar"), "C:\\foobar");
        assert_eq!(relative_folder("C:\\foo", "C:\\foobar\\x"), "C:\\foobar\\x");
        // Windows paths compare without case.
        assert_eq!(relative_folder("C:\\Work", "c:\\work\\src"), "src");
    }
}
