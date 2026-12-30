//! The preview pane and Quick Look: which previewer a file gets, the pane beside the files, the Quick Look overlay
//! (Space), pictures, and Windows' own preview handlers.

pub mod data;
pub mod hex;
pub mod markdown;
pub mod text;

mod archive;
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
mod walk;

use crate::explorer::{self, ExplorerEvent};
use glint_model::paths::same_path;
use glint_model::quote::Quote;
use std::ops::Range;
use std::path::Path;

pub use cover::Cover;
#[cfg(test)]
pub(crate) use cover::is_covered;
pub use frame::{EntryEvent, EntryView, Place};
pub use pane::{PreviewPane, can_move, is_in_sidebar, move_pane, should_show, toggle as toggle_pane};
pub use shell::unblocked;
pub(crate) use toolbar::ZoomCommand;

/// What a search found in a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub path: String,
    pub at: FoundAt,
}

/// Where in a file something was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FoundAt {
    /// In a line of its text, from 1, and what was found first in it, in bytes.
    Line { line: u64, first: Option<Range<usize>> },
    /// On a page of a PDF.
    Page(Passage),
    /// In a sheet of a workbook.
    Row(SheetRow),
    /// In a document that is shown as one text.
    Quote(Quoted),
}

/// What was found on a page of a PDF.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Passage {
    /// The page, from 1.
    pub page: usize,
    /// The line of its text, from 1.
    pub line: u64,
    /// What was found first in the line, in bytes, and as it was written.
    pub first: Range<usize>,
    pub words: String,
}

/// What was found in a row of a workbook.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetRow {
    /// The name of the row's sheet.
    pub sheet: String,
    /// Its number there, from 1.
    pub row: u32,
    /// What was found first in the row's line ([`glint_core::doctext::cell_in`]), in bytes, where that is known, and as
    /// it was written.
    pub first: Option<Range<usize>>,
    pub words: String,
}

/// What was found in a text document or a presentation. Its preview doesn't number the lines as the search does, so it is
/// told by the line itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quoted {
    /// The slide that the line is on, from 1. None in what has no slides.
    pub slide: Option<usize>,
    pub line: Quote,
}

#[cfg(test)]
impl Found {
    /// All of line `line` of the file at `path`.
    pub(crate) fn line(path: &str, line: u64) -> Self {
        Self {
            path: path.to_owned(),
            at: FoundAt::Line { line, first: None },
        }
    }
}

/// What to show of a file in its preview: a search's matching line that was pressed in the list. The preview of that file
/// turns to its text, a PDF's pages, a workbook's sheets or a document ([`frame`]), and the previewer scrolls to what was
/// found and selects or marks it, once.
pub struct Spot {
    pub found: Found,
    /// Where a previewer has shown it: the pane and Quick Look each do so once.
    shown: Vec<Place>,
    /// Drops it once its file isn't selected any more: a preview of that much later is the usual one.
    _left: Option<gpui_kit::Subscription>,
}

impl gpui_kit::Global for Spot {}

impl Spot {
    /// What is to be shown in `place` of the file at `path`, and what no previewer has shown there yet.
    fn waiting<'a>(path: &str, place: Place, cx: &'a gpui_kit::App) -> Option<&'a FoundAt> {
        let spot = cx.try_global::<Spot>()?;
        (!spot.shown.contains(&place) && same_path(&spot.found.path, path)).then_some(&spot.found.at)
    }

    /// Takes what is to be shown in `place` of the file at `path`, when it is something that `of` gives: no previewer has
    /// to show it there any more.
    fn take<T>(path: &str, place: Place, cx: &mut gpui_kit::App, of: impl FnOnce(&FoundAt) -> Option<T>) -> Option<T> {
        let found = Self::waiting(path, place, cx).and_then(of)?;
        // This tells every previewer again, also the one that has just asked.
        cx.global_mut::<Self>().shown.push(place);
        Some(found)
    }
}

/// Asks the preview of the file to show what was found in it: the pane's, if it is open now or when it opens on that file
/// while it is still selected.
pub fn spot(cx: &mut gpui_kit::App, found: Found) {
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

/// How much of the sidebar the pane at its foot has at most. The places over it keep the rest.
const OF_SIDEBAR: f32 = 0.7;

/// The least height, in rems, in which the pane shows anything of use.
const LEAST_HEIGHT: f32 = 7.;

/// Whether there is room for the pane at the foot of a sidebar that is `sidebar` pixels tall.
#[must_use]
pub fn has_room_in_sidebar(sidebar: f32, rem: f32) -> bool {
    OF_SIDEBAR * sidebar >= LEAST_HEIGHT * rem
}

/// The pane's height in pixels at the foot of a sidebar that is `sidebar` pixels tall: the saved height, else 42% of it
/// up to 24 rem. The places over it keep at least 30% of the sidebar.
pub fn pane_height(saved: Option<f64>, sidebar: f32, rem: f32) -> f32 {
    let wanted = saved.map_or_else(|| (0.42 * sidebar).min(24. * rem), glint_model::num::nearest_f32);
    wanted.max(MIN_HEIGHT).min(OF_SIDEBAR * sidebar)
}
