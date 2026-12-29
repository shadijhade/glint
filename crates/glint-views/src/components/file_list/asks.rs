//! What the empty places ask of the PC, in the list (`states.rs`) and the grid (`file_grid/empty.rs`): a folder for the
//! Gallery, and who keeps what Recent lists.

use crate::explorer::{TabId, same_item};
use crate::kit::prelude::*;
use crate::platform::pickers::{self, Options, PickerError};
use crate::{core_bridge, state, t};
use glint_win::window::Hwnd;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long what Windows said about keeping recent items is trusted before Recent asks again.
const RECENT_FRESH: Duration = Duration::from_secs(5);

/// The folder picked, `None` when the picker was cancelled.
pub(crate) type Picked = pickers::Fut<Result<Option<String>, PickerError>>;

/// Opens the folder picker: the dialog's title and the owner window in, the chosen folder out.
type PickFolder = Arc<dyn Fn(String, Option<Hwnd>) -> Picked + Send + Sync>;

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
    pick_folder: impl Fn(String, Option<Hwnd>) -> Picked + Send + Sync + 'static,
    recent_kept: impl Fn() -> bool + Send + Sync + 'static,
) {
    cx.set_global(Services {
        pick_folder: Arc::new(pick_folder),
        recent_kept: Arc::new(recent_kept),
    });
    cx.set_global(RecentKnown::default());
}

/// A folder picker for [`set_services`] that answers `folder` each time, `None` being a cancel (tests).
#[cfg(test)]
pub(crate) fn picking(folder: Option<&'static str>) -> impl Fn(String, Option<Hwnd>) -> Picked + Send + Sync + 'static {
    move |_, _| Box::pin(async move { Ok(folder.map(str::to_owned)) })
}

/// A folder picker for [`set_services`] that fails each time, as one dropped before it answered (tests).
#[cfg(test)]
pub(crate) fn failing(_: String, _: Option<Hwnd>) -> Picked {
    Box::pin(async { Err(PickerError::Unanswered(async_channel::RecvError)) })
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
    let owner = core_bridge::hwnd_of(window);
    let picked = (services(cx).pick_folder)(t!("A folder for the gallery").to_string(), owner);
    window
        .spawn(cx, async move |cx| {
            let Some(folder) = pickers::chosen(picked, cx).await else {
                return;
            };
            // The picker names the folder as text.
            let folder = PathBuf::from(folder);
            cx.update(|_, cx| {
                state::update(cx, |settings| {
                    if !settings.gallery_folders.iter().any(|f| same_item(f, &folder)) {
                        settings.gallery_folders.push(folder);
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
            })
            .ok();
        })
        .detach();
}

/// Who keeps what Recent lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RecentFrom {
    /// Windows keeps recently opened items, of every app. Glint may keep its own list as well.
    EveryApp,
    /// Glint alone, in its own list: what it opens, and what programs open or save through its dialog.
    Glint,
    /// Nobody: Settings has Glint keep no list, and Windows is set not to keep recently opened items.
    Nobody,
}

/// Who keeps what Recent lists now ([`RecentFrom`]): Glint as Settings has it, and Windows as it last said.
pub(crate) fn recent_from(cx: &mut App) -> RecentFrom {
    let glint_keeps = state::settings(cx).recent.keeps;
    match (windows_keeps_none(cx), glint_keeps) {
        (false, _) => RecentFrom::EveryApp,
        (true, true) => RecentFrom::Glint,
        (true, false) => RecentFrom::Nobody,
    }
}

/// The heading of a Recent that lists nothing, and the note under it.
pub(crate) fn recent_empty_words(from: RecentFrom) -> (SharedString, SharedString) {
    match from {
        RecentFrom::EveryApp => (
            t!("Nothing opened lately"),
            t!(
                "The files and folders you open, here or in any app, come here, newest first. What is on a network drive isn't listed."
            ),
        ),
        RecentFrom::Glint => (
            t!("Nothing opened lately"),
            t!(
                "The files you open in Glint come here, newest first, and so do the ones that other programs open or save while Settings → Windows → Use Glint in Open and Save dialogs is on. What is on a network drive isn't listed."
            ),
        ),
        RecentFrom::Nobody => (
            t!("Recent is turned off"),
            t!("Glint is set not to remember recent files, and Windows is set not to keep recently opened items."),
        ),
    }
}

/// "Remember recent files" where Recent is turned off: Glint keeps its own list from now on, as the switch in Settings →
/// History has it.
pub(crate) fn remember_recent(id: &'static str) -> Button {
    Button::new(id)
        .outline()
        .small()
        .label(t!("Remember recent files"))
        .on_click(|_, _, cx| state::update(cx, |settings| settings.recent.keeps = true))
}

/// Whether Windows is set not to keep recently opened items. Asked off the UI thread; until it answers (and
/// while the answer is older than a few seconds) the last answer stands, "kept" at first. A changed answer
/// redraws every window: the list and the grid may both be showing it.
fn windows_keeps_none(cx: &mut App) -> bool {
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
