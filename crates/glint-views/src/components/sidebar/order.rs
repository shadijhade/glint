//! The order of the sidebar ([#35](https://github.com/shadijhade/glint/issues/35)): of its sections, and of the pinned
//! places in theirs.
//!
//! A section's title or a pinned place is dragged to another, whose place it takes; a line shows where it would land.
//! So do *Move up* and *Move down* on a title's menu, *Move up in sidebar* and *Move down in sidebar* on a pinned
//! place's, and Alt+Shift with Up or Down on the row the keyboard is on. The sections' order is kept in the settings
//! (`Settings::sidebar_order`), and the pinned places stand as `AppState::pinned` has them.
//!
//! A pinned place can also be dragged to Quick access, and back to the section it came from
//! ([#49](https://github.com/shadijhade/glint/issues/49)): between the pinned places there, where the line shows, or on
//! anything else of that section to come after them all.
//!
//! Dropped on the panes, a place or a folder of the tree is tiled there instead ([`DraggedPlace`]).

use super::rows::{Line, Row};
use super::{Sidebar, pins, row_name};
use crate::components::slim;
use crate::kit::prelude::*;
use crate::{state, theme};
use glint_model::location::Location;
use glint_model::sidebar::SidebarSection;
use std::ops::Range;
use theme::Tokens;

/// What can be put elsewhere in the sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Movable {
    Section(SidebarSection),
    /// A pinned place: among the others of its section, or in another one ([`pins::put_in`]).
    Pin(Location),
}

impl Movable {
    /// What `row` stands for, where that can be put elsewhere.
    pub(super) fn of(row: &Row) -> Option<Self> {
        match row.plain() {
            Row::Heading { section, .. } => Some(Self::Section(*section)),
            Row::Place(place) if place.is_pin() => Some(Self::Pin(place.location.clone())),
            _ => None,
        }
    }

    /// Puts it where `target`, one of its kind, stands, which makes room. `window` says so when that wasn't done.
    pub(super) fn take_place_of(&self, target: &Self, window: &mut Window, cx: &mut App) {
        match (self, target) {
            (Self::Section(section), Self::Section(target)) => {
                state::update(cx, |s| section.take_place_of(*target, &mut s.sidebar_order));
            }
            (Self::Pin(pin), Self::Pin(target)) => pins::move_to(pin, target, window, cx),
            (Self::Section(_), Self::Pin(_)) | (Self::Pin(_), Self::Section(_)) => {}
        }
    }
}

/// A row of the sidebar being dragged (GPUI's drag payload): a title, a pinned place or any other folder. The sidebar
/// takes what can stand elsewhere in it, and the panes take a folder, which is tiled among them
/// ([`TileZone`](crate::components::mosaic::TileZone)).
#[derive(Clone, Debug)]
pub struct DraggedPlace {
    /// What can be put elsewhere in the sidebar. None for a place that Glint has there itself, and for a folder of the
    /// tree.
    what: Option<Movable>,
    /// The folder that the row opens.
    folder: Option<Location>,
    name: SharedString,
}

impl DraggedPlace {
    /// The folder that is dragged, if it is one.
    #[must_use]
    pub fn folder(&self) -> Option<&Location> {
        self.folder.as_ref()
    }
}

/// What follows the pointer while a row is dragged, which GPUI holds until that drag is over.
struct PlaceDrag(WeakEntity<Chip>);

impl Global for PlaceDrag {}

/// Whether a row of the sidebar is being dragged.
pub fn place_is_dragged(cx: &App) -> bool {
    cx.try_global::<PlaceDrag>()
        .is_some_and(|drag| drag.0.upgrade().is_some())
}

/// What follows the pointer meanwhile.
struct Chip(SharedString);

impl Render for Chip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        row_start()
            .h(space(7.))
            .px(space(2.5))
            .max_w(space(52.))
            .rounded(theme::size::RADIUS_LG)
            .border_1()
            .border_color(t.stroke)
            .bg(t.popover)
            .text_color(t.foreground)
            .text_size(theme::size::SM)
            .shadow(theme::elevation::floating(cx))
            .child(div().min_w_0().truncate().child(isolate(self.0.clone())))
    }
}

/// Where what is dragged would land: beside what row `row` stands for, before it or after it. In its own section it
/// takes that one's place, so it lands after it when it comes from before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Landing {
    row: usize,
    after: bool,
    /// The section that a pinned place would come to, where it isn't in it already.
    into: Option<SidebarSection>,
}

impl Sidebar {
    /// Has `el`, which draws `row`, be what the row is dragged by, where it can be put elsewhere or opens a folder.
    pub(super) fn dragged_by<E: StatefulInteractiveElement>(el: E, row: &Row) -> E {
        let what = Movable::of(row);
        let folder = match row {
            Row::Place(place) => Some(place.location.clone()),
            Row::Folder(folder) => Some(folder.location.clone()),
            _ => None,
        };
        if what.is_none() && folder.is_none() {
            return el;
        }
        let dragged = DraggedPlace {
            what,
            folder,
            name: row_name(row).into(),
        };
        el.on_drag(dragged, |dragged, _, _, cx| {
            let chip = cx.new(|_| Chip(dragged.name.clone()));
            cx.set_global(PlaceDrag(chip.downgrade()));
            chip
        })
    }

    /// The rows that go with row `ix` when it is put elsewhere: all of a section, or a pinned place's open folders.
    fn rows_with(&self, ix: usize) -> Range<usize> {
        let section = self.rows.get(ix).is_some_and(Row::is_title);
        let goes_along = |row: &&Row| match row.plain() {
            Row::Folder(_) | Row::Note { .. } => true,
            Row::Place(_) | Row::Group(_) | Row::Search(_) | Row::Label(_) | Row::Tag(_) => section,
            Row::Heading { .. } | Row::Offer { .. } | Row::AddConnection | Row::Edit(_) | Row::Reset => false,
        };
        let after = self.rows.iter().skip(ix + 1).take_while(goes_along).count();
        ix..ix + 1 + after
    }

    /// What stands above and below what row `ix` stands for and could make room for it: the sections there, or the
    /// pinned places in its section.
    pub(super) fn beside(&self, ix: usize) -> (Option<Movable>, Option<Movable>) {
        let Some(what) = self.rows.get(ix).and_then(Movable::of) else {
            return (None, None);
        };
        let nearest = |rows: &mut dyn Iterator<Item = &Row>| {
            rows.filter_map(Movable::of)
                // A pinned place stays in its section: none is looked for past a title.
                .find(|other| matches!(other, Movable::Section(_)) || matches!(what, Movable::Pin(_)))
                .filter(|other| std::mem::discriminant(other) == std::mem::discriminant(&what))
        };
        let (above, below) = (&self.rows[..ix], &self.rows[ix + 1..]);
        (nearest(&mut above.iter().rev()), nearest(&mut below.iter()))
    }

    /// The title of the section that row `ix` is in, which may be itself, and that section.
    fn title_of(&self, ix: usize) -> Option<(usize, SidebarSection)> {
        let mut upward = self.rows.get(..=ix)?.iter().enumerate().rev();
        upward.find_map(|(at, row)| match row.plain() {
            Row::Heading { section, .. } => Some((at, *section)),
            _ => None,
        })
    }

    /// The pinned places of the section with the title `title`, by their rows.
    fn pins_under(&self, title: usize) -> Vec<usize> {
        self.rows_with(title)
            .filter(|&ix| matches!(Movable::of(&self.rows[ix]), Some(Movable::Pin(_))))
            .collect()
    }

    /// The row at `at`, a point of the window, and whether that is on its second half: the lower one, or a tile's
    /// farther one along the line. Below them all is the end of them.
    fn row_at(&self, at: Point<Pixels>) -> Option<(usize, bool)> {
        let line = self.lines.iter().enumerate().find_map(|(nth, line)| {
            let bounds = self.list.bounds_for_item(nth)?;
            (bounds.top() <= at.y && at.y < bounds.bottom()).then_some((line, bounds))
        });
        let (row, second_half) = match line {
            Some((Line::Pair(first, second), bounds)) => {
                let from_start = if crate::i18n::is_rtl() {
                    bounds.right() - at.x
                } else {
                    at.x - bounds.left()
                };
                // Two tiles, so four halves.
                let along = 4. * (from_start / bounds.size.width);
                match second {
                    Some(second) if along >= 2. => (*second, along >= 3.),
                    _ => (*first, along >= 1.),
                }
            }
            Some((line, bounds)) => (line.rows().first().copied()?, at.y >= bounds.center().y),
            None => (self.rows.len().checked_sub(1)?, true),
        };
        // The last row belongs to no section, and is the end of them too.
        match self.rows.get(row)? {
            Row::AddConnection | Row::Reset => Some((row.checked_sub(1)?, true)),
            _ => Some((row, second_half)),
        }
    }

    /// Where `dragged` would land with the pointer at `at`. None where it can't, or is already.
    fn landing(&self, dragged: &Movable, at: Point<Pixels>) -> Option<Landing> {
        let (under, second_half) = self.row_at(at)?;
        let is_it = |row: &Row| Movable::of(row).as_ref() == Some(dragged);
        let from = self.rows.iter().position(is_it)?;
        let alike: Vec<usize> = match dragged {
            Movable::Section(_) => (0..self.rows.len()).filter(|&ix| self.rows[ix].is_title()).collect(),
            Movable::Pin(pin) => {
                let (title, section) = self.title_of(under)?;
                let pins = self.pins_under(title);
                if !pins.contains(&from) {
                    return self.landing_in(section, pin, (under, second_half));
                }
                pins
            }
        };
        let row = alike.into_iter().find(|&ix| self.rows_with(ix).contains(&under))?;
        (row != from).then_some(Landing {
            row,
            after: from < row,
            into: None,
        })
    }

    /// Where the pinned place `pin` would land in `section`, which it isn't in, with the pointer on row `under` of it,
    /// or on the second half of that: beside the pinned place there, and from anything else after them all. None in a
    /// section that it can't be put in.
    fn landing_in(
        &self,
        section: SidebarSection,
        pin: &Location,
        (under, second_half): (usize, bool),
    ) -> Option<Landing> {
        if section != SidebarSection::QuickAccess && section != SidebarSection::home_of_pin(pin) {
            return None;
        }
        let (title, _) = self.title_of(under)?;
        let pins = self.pins_under(title);
        let (row, after) = match pins.iter().find(|&&ix| self.rows_with(ix).contains(&under)) {
            // A folder that is open in its tree is after it.
            Some(&ix) => (ix, second_half || ix != under),
            None => (
                pins.last().copied().unwrap_or_else(|| self.rows_with(title).end - 1),
                true,
            ),
        };
        Some(Landing {
            row,
            after,
            into: Some(section),
        })
    }

    /// A title or a pinned place is dragged over the list: shows where it would land.
    pub(super) fn reorder_over(&mut self, event: &DragMoveEvent<DraggedPlace>, _: &mut Window, cx: &mut Context<Self>) {
        let at = event.event.position;
        let over = slim::is_at(self.slim.get(), event.bounds, at, cx);
        let what = event.drag(cx).what.clone().filter(|_| over);
        let landing = what.and_then(|what| self.landing(&what, at));
        if self.landing != landing {
            self.landing = landing;
            cx.notify();
        }
    }

    /// It was dropped on the list: it goes where the line was.
    pub(super) fn reorder(&mut self, dragged: &DraggedPlace, window: &mut Window, cx: &mut Context<Self>) {
        let landing = self.landing.take();
        cx.notify();
        let Some((landing, what)) = landing.zip(dragged.what.as_ref()) else {
            return;
        };
        // What the pointer is over moves from under it, and its tooltip was on the way.
        window.dismiss_tooltips();
        match (what, landing.into) {
            (Movable::Pin(pin), Some(section)) => {
                // The next one there makes room for it.
                let from = landing.row + usize::from(landing.after);
                let next = self.rows.iter().skip(from).take_while(|row| !row.is_title());
                let next = next.filter_map(Movable::of).find_map(|next| match next {
                    Movable::Pin(next) => Some(next),
                    Movable::Section(_) => None,
                });
                pins::put_in(pin, section, next.as_ref(), window, cx);
            }
            (what, _) => {
                if let Some(target) = self.rows.get(landing.row).and_then(Movable::of) {
                    what.take_place_of(&target, window, cx);
                }
            }
        }
    }

    /// Alt+Shift with Up or Down: what row the keyboard is on goes up or down, and the keyboard with it. False where
    /// the row can't be put elsewhere, or is the last that way.
    pub(super) fn move_row(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(ix) = self.cursor else {
            return false;
        };
        let (above, below) = self.beside(ix);
        let (Some(what), Some(target)) = (
            self.rows.get(ix).and_then(Movable::of),
            if down { below } else { above },
        ) else {
            return false;
        };
        what.take_place_of(&target, window, cx);
        self.refresh(cx);
        self.set_cursor(self.cursor, cx);
        true
    }

    /// The line where what is dragged would land, over the list: across it between two rows, and upright beside a tile.
    pub(super) fn landing_mark(&self, t: &Tokens, cx: &App) -> Option<Div> {
        let landing = self.landing.filter(|_| cx.has_active_drag())?;
        let rows = self.rows_with(landing.row);
        let row = if landing.after { rows.end - 1 } else { rows.start };
        let at = self.line_of(row);
        let (line, list) = (self.list.bounds_for_item(at)?, self.list.viewport_bounds());
        let within = |at: Pixels, end: Pixels| at.clamp(px(1.), (end - px(1.)).max(px(1.)));
        let mark = div().absolute().rounded_full().bg(t.primary);
        if self.rows.get(row)?.is_tile() {
            // At the start of the line, in its middle or at its end.
            let second = matches!(self.lines.get(at), Some(Line::Pair(_, Some(second))) if *second == row);
            let halves = f32::from(u8::from(second) + u8::from(landing.after));
            let x = within(line.size.width * 0.5 * halves, line.size.width) - px(1.);
            let top = (line.top() - list.top()).max(px(0.));
            let bottom = (line.bottom() - list.top()).min(list.size.height);
            let mark = mark.top(top).h((bottom - top).max(px(0.))).w(px(2.));
            return Some(if crate::i18n::is_rtl() {
                mark.right(x)
            } else {
                mark.left(x)
            });
        }
        let edge = if landing.after { line.bottom() } else { line.top() };
        let y = within(edge - list.top(), list.size.height) - px(1.);
        Some(mark.left_0().right_0().top(y).h(px(2.)))
    }
}
