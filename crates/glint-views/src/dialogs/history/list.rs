//! The day list's data: a badge's word, icon and color for a kind of change, and the items built from an answer.

use super::model::Filter;
use super::words::{day_heading, local_day};
use crate::kit::prelude::*;
use crate::theme::Tailwind;
use crate::{t, theme};
use glint_core::index::HistoryKind as Kind;
use glint_core::index::{HistoryAnswer, HistoryEvent};
use std::rc::Rc;

/// The badge's word for a kind of change.
pub(super) fn kind_label(kind: Kind) -> SharedString {
    match kind {
        Kind::Renamed => t!("Renamed"),
        Kind::Moved => t!("Moved"),
        Kind::Deleted => t!("Deleted"),
        Kind::Recycled => t!("Recycled"),
        Kind::Restored => t!("Restored"),
        Kind::Emptied => t!("Emptied"),
    }
}

pub(super) fn kind_icon(kind: Kind) -> IconName {
    match kind {
        Kind::Renamed => IconName::PenLine,
        Kind::Moved => IconName::FolderInput,
        Kind::Deleted | Kind::Emptied => IconName::FileX,
        Kind::Recycled => IconName::Trash,
        Kind::Restored => IconName::Undo2,
    }
}

/// The badge's color: sky for a rename or move, rose for a deletion, amber for the bin, emerald for a restore, in
/// the theme's light or dark shade.
pub(super) fn kind_tone(kind: Kind, t: &theme::Tokens) -> Hsla {
    let color = match (kind, t.dark) {
        (Kind::Renamed | Kind::Moved, false) => Tailwind::Sky600,
        (Kind::Renamed | Kind::Moved, true) => Tailwind::Sky400,
        (Kind::Deleted | Kind::Emptied, _) => Tailwind::Rose500,
        (Kind::Recycled, false) => Tailwind::Amber700,
        (Kind::Recycled, true) => Tailwind::Amber400,
        (Kind::Restored, false) => Tailwind::Emerald600,
        (Kind::Restored, true) => Tailwind::Emerald400,
    };
    color.hsla()
}

/// One line of the day list: a day's heading, or one change. The list draws each one on its own, so a busy span
/// costs what is on screen, not what the service sent.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Item {
    /// A day's heading: "Today", "Yesterday", or the date.
    Day(SharedString),
    /// One change, as its index into the answer's `events`.
    Change(usize),
}

/// The headings and changes the filter keeps, in the service's order (newest first): each day's heading, then its
/// changes. Built once per answer and filter (see [`Shown`]), never on each frame.
pub(super) fn flatten(events: &[HistoryEvent], filter: Filter, now: i64) -> Vec<Item> {
    let mut items = Vec::new();
    let mut day: Option<i64> = None;
    for (index, event) in events.iter().enumerate() {
        if !filter.keeps(event.kind) {
            continue;
        }
        let this_day = local_day(event.time);
        if day != Some(this_day) {
            day = Some(this_day);
            items.push(Item::Day(day_heading(event.time, now)));
        }
        items.push(Item::Change(index));
    }
    items
}

/// The day list as built for one answer and one filter. Rebuilt only when either changes, so typing in the search
/// box, the spinner and the scroll cost nothing here.
#[derive(Default)]
pub(super) struct Shown {
    /// The answer's generation and the filter the list was built from (None before the first build).
    pub(super) key: Option<(u64, Filter)>,
    /// The answer the change items index into.
    pub(super) answer: Option<Rc<HistoryAnswer>>,
    /// The headings and changes, in order.
    pub(super) items: Rc<Vec<Item>>,
    /// How many changes are in `items` (the summary counts them).
    pub(super) count: usize,
}
