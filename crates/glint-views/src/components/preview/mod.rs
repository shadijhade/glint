//! The preview pane and Quick Look: which previewer a file gets, the pane beside the files, the Quick Look overlay
//! (Space), pictures, and Windows' own preview handlers.

pub mod data;
pub mod hex;
pub mod markdown;
pub mod text;

pub mod cards;
pub mod choose;
mod cover;
pub mod delimited;
pub mod details;
mod encodings;
pub mod find;
mod foot;
pub mod frame;
mod handover;
mod inside;
pub mod look;
pub mod marks;
pub mod more;
pub mod on_core;
mod on_page;
pub mod pane;
pub mod pdf;
pub mod picture;
pub mod player;
pub mod plugin;
pub mod previewer;
pub mod probe;
pub mod quick_look;
mod room;
pub mod sheet;
pub mod shell;
pub mod sources;
pub mod states;
mod table;
#[cfg(test)]
mod tests;
mod toolbar;
pub mod trouble;

use crate::explorer::{self, ExplorerEvent};
use glint_model::paths::same_path;
use std::ops::Range;
use std::path::Path;

pub use cover::Cover;
#[cfg(test)]
pub(crate) use cover::is_covered;
pub use frame::{EntryEvent, EntryView, Place};
pub use pane::{PreviewPane, can_move, is_in_sidebar, move_pane, should_show, toggle as toggle_pane};
pub use shell::unblocked;
pub(crate) use toolbar::ZoomCommand;

/// A line of a file that a search found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundLine {
    pub path: String,
    /// The line, from 1.
    pub line: u64,
    /// What was found first in it, in bytes.
    pub first: Option<Range<usize>>,
}

#[cfg(test)]
impl FoundLine {
    /// All of line `line` of the file at `path`.
    pub(crate) fn whole(path: &str, line: u64) -> Self {
        Self {
            path: path.to_owned(),
            line,
            first: None,
        }
    }
}

/// A line of a file to show in its preview: a search's matching line that was pressed in the list. The preview of that
/// file turns to its text ([`frame`]), and the text previewer scrolls to what was found in the line and selects it, once.
pub struct Spot {
    pub found: FoundLine,
    /// Where a previewer has shown it: the pane and Quick Look each do so once.
    shown: Vec<Place>,
    /// Drops it once its file isn't selected any more: a preview of that much later is the usual one.
    _left: Option<gpui_kit::Subscription>,
}

impl gpui_kit::Global for Spot {}

impl Spot {
    /// The line of the file at `path` that is to be shown in `place`, and that no previewer has shown there yet.
    fn waiting<'a>(path: &str, place: Place, cx: &'a gpui_kit::App) -> Option<&'a FoundLine> {
        let spot = cx.try_global::<Spot>()?;
        (!spot.shown.contains(&place) && same_path(&spot.found.path, path)).then_some(&spot.found)
    }
}

/// Asks the preview of the file to show the line found in it: the pane's, if it is open now or when it opens on that file
/// while it is still selected.
pub fn spot(cx: &mut gpui_kit::App, found: FoundLine) {
    let left = explorer::try_explorer(cx).map(|explorer| {
        cx.subscribe(&explorer, |explorer, event, cx| {
            let ExplorerEvent::SelectionChanged(changed) = event else {
                return;
            };
            let (Some(spot), Some(tab)) = (cx.try_global::<Spot>(), explorer.read(cx).active_tab()) else {
                return;
            };
            if tab.id == *changed && !tab.selection.contains(Path::new(&spot.found.path)) {
                cx.remove_global::<Spot>();
            }
        })
    });
    cx.set_global(Spot {
        found,
        shown: Vec::new(),
        _left: left,
    });
}

/// The narrowest the resize handle drags the pane, in pixels.
pub const MIN_WIDTH: f32 = 256.;

/// The list's share of the room it has with the pane, in rems: room for names alone.
const LIST: f32 = 14.;

/// The least room, in rems, in which the pane shows anything of use.
const LEAST: f32 = 10.;

/// Whether there is room for the pane beside the list in `container`, which is in pixels.
#[must_use]
pub fn has_room(container: f32, rem: f32) -> bool {
    container >= (LIST + LEAST) * rem
}

/// The least and the most of `container` that the pane may have, in pixels: `min(16rem, container - the list's share)` and
/// `min(60%, container - the list's share)`. The list's share is 14 rem, as a pane that is narrower than its own text is
/// of no use; 30 rem when `medium`. Where the two limits cross, the lower one wins.
#[must_use]
pub fn pane_limits(container: f32, rem: f32, medium: bool) -> (f32, f32) {
    let list = if medium { 30. } else { LIST } * rem;
    let least = (16. * rem).min(container - list).max(0.);
    (least, (0.6 * container).min(container - list).max(least))
}

/// The pane's width in pixels: the saved width, else 28% of `container` up to 28 rem, kept inside its [`pane_limits`].
pub fn pane_width(saved: Option<f64>, container: f32, rem: f32, medium: bool) -> f32 {
    let (least, most) = pane_limits(container, rem, medium);
    let wanted = saved.map_or_else(|| (0.28 * container).min(28. * rem), glint_model::num::nearest_f32);
    wanted.min(most).max(least)
}

/// The least height of the pane at the foot of the sidebar, in pixels: its name, a picture and the strip.
pub const MIN_HEIGHT: f32 = 180.;

/// The pane's height in pixels at the foot of a sidebar that is `sidebar` pixels tall: the saved height, else 42% of it
/// up to 24 rem. The places over it keep at least 30% of the sidebar.
pub fn pane_height(saved: Option<f64>, sidebar: f32, rem: f32) -> f32 {
    let wanted = saved.map_or_else(|| (0.42 * sidebar).min(24. * rem), glint_model::num::nearest_f32);
    wanted.max(MIN_HEIGHT).min(0.7 * sidebar)
}
