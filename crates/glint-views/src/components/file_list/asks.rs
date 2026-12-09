//! What the empty places ask of the PC, in the list (`states.rs`) and the grid (`file_grid/empty.rs`): a folder for the
//! Gallery, and whether Windows keeps recently opened items.

use crate::explorer::TabId;
use crate::kit::prelude::*;
use crate::platform::pickers::{self, Options, PickerError};
use crate::{core_bridge, state, t};
use glint_model::paths::same_path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long what Windows said about keeping recent items is trusted before Recent asks again.
const RECENT_FRESH: Duration = Duration::from_secs(5);

/// Opens the folder picker: the dialog's title and the owner window in, the chosen folder out.
type PickFolder = Arc<dyn Fn(String, isize) -> pickers::Fut<Result<Option<String>, PickerError>> + Send + Sync>;

/// What the empty states ask of the PC. Tests put their own in with `set_services`.
#[derive(Clone)]
struct Services {
    /// A folder the person picks (`None`: cancelled), given the dialog's title and the owner window.
    pick_folder: PickFolder,
    /// Whether Windows keeps recently opened items. Blocks (the registry), so it runs off the UI thread.
    recent_kept: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl Default for Services {
    fn default() -> Self {
        Services {
            pick_folder: Arc::new(|title, owner| pickers::open_folder(Options::new().title(title).owner(owner))),
            recent_kept: Arc::new(glint_core::recent::recent_kept),
        }
    }
}

impl Global for Services {}

/// Instead of the PC's own: the folder picker and the answer about Recent (tests).
#[cfg(test)]
pub(crate) fn set_services(
    cx: &mut App,
    pick_folder: impl Fn(String, isize) -> pickers::Fut<Result<Option<String>, PickerError>> + Send + Sync + 'static,
    recent_kept: impl Fn() -> bool + Send + Sync + 'static,
) {
    cx.set_global(Services {
        pick_folder: Arc::new(pick_folder),
        recent_kept: Arc::new(recent_kept),
    });
    cx.set_global(RecentKnown::default());
}

fn services(cx: &App) -> Services {
    cx.try_global::<Services>().cloned().unwrap_or_default()
}

/// What Windows last said about keeping recent items, and whether the question is out.
#[derive(Default)]
struct RecentKnown {
    kept: Option<(bool, Instant)>,
    asking: bool,
}

impl Global for RecentKnown {}

/// "Add a folder" in the empty Gallery: a folder picked is added to Settings' gallery folders, and the Gallery is
/// read again.
pub(crate) fn add_gallery_folder(tab: TabId, window: &mut Window, cx: &mut App) {
    let owner = core_bridge::hwnd_of(window).map_or(0, |h| h.0 as isize);
    let picked = (services(cx).pick_folder)(t!("A folder for the gallery").to_string(), owner);
    cx.spawn(async move |cx| {
        let Ok(Some(folder)) = picked.await else {
            return;
        };
        cx.update(|cx| {
            state::update(cx, |settings| {
                // The picker names the folder as text.
                if !settings
                    .gallery_folders
                    .iter()
                    .any(|f| same_path(&f.to_string_lossy(), &folder))
                {
                    settings.gallery_folders.push(folder.into());
                }
            });
            if let Some(explorer) = crate::explorer::try_explorer(cx) {
                explorer.update(cx, |explorer, cx| {
                    let here = explorer
                        .tab(tab)
                        .is_some_and(|t| t.location.is_gallery() && t.find.is_none());
                    if here {
                        explorer.reload(Some(tab), cx).detach();
                    }
                });
            }
        });
    })
    .detach();
}

/// Whether Windows is set not to keep recently opened items. Asked off the UI thread; until it answers (and
/// while the answer is older than a few seconds) the last answer stands, "kept" at first. A changed answer
/// redraws every window: the list and the grid may both be showing it.
pub(crate) fn recent_is_off(cx: &mut App) -> bool {
    if !cx.has_global::<RecentKnown>() {
        cx.set_global(RecentKnown::default());
    }
    let known = cx.global::<RecentKnown>();
    let off = known.kept.is_some_and(|(kept, _)| !kept);
    let stale = known.kept.is_none_or(|(_, at)| at.elapsed() > RECENT_FRESH);
    if stale && !known.asking {
        cx.global_mut::<RecentKnown>().asking = true;
        let ask = services(cx).recent_kept;
        cx.spawn(async move |cx| {
            let kept = cx.background_spawn(async move { ask() }).await;
            cx.update(|cx| {
                let known = cx.global_mut::<RecentKnown>();
                let changed = known.kept.is_none_or(|(was, _)| was != kept);
                known.kept = Some((kept, Instant::now()));
                known.asking = false;
                if changed {
                    cx.refresh_windows();
                }
            });
        })
        .detach();
    }
    off
}
