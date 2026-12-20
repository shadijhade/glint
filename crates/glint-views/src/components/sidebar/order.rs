//! The order of the sidebar ([#35](https://github.com/shadijhade/glint/issues/35)): of its sections, and of the pinned
//! places in theirs.
//!
//! A section's title or a pinned place is dragged to another, whose place it takes; a line shows where it would land.
//! So do *Move up* and *Move down* on a title's menu, *Move up in sidebar* and *Move down in sidebar* on a pinned
//! place's, and Alt+Shift with Up or Down on the row the keyboard is on. The sections' order is kept in the settings (`Settings::sidebar_order`), and the pinned
//! places stand as `AppState::pinned` has them.

use super::rows::Row;
use super::{Sidebar, pins, row_name};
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
    /// A pinned place, among the others of its section.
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

/// A title or a pinned place being dragged (GPUI's drag payload), and what it is called.
#[derive(Clone, Debug)]
pub(super) struct Dragged {
    what: Movable,
    name: SharedString,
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

/// Where what is dragged would land: where what row `row` stands for is now, below that when it comes from above it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Landing {
    row: usize,
    below: bool,
}

impl Sidebar {
    /// Has `el`, which draws `row`, be what the row is dragged by, where it can be put elsewhere.
    pub(super) fn dragged_by<E: StatefulInteractiveElement>(el: E, row: &Row) -> E {
        let Some(what) = Movable::of(row) else {
            return el;
        };
        let dragged = Dragged {
            what,
            name: row_name(row).into(),
        };
        el.on_drag(dragged, |dragged, _, _, cx| cx.new(|_| Chip(dragged.name.clone())))
    }

    /// The rows that go with row `ix` when it is put elsewhere: all of a section, or a pinned place's open folders.
    fn rows_with(&self, ix: usize) -> Range<usize> {
        let section = self.rows.get(ix).is_some_and(Row::is_title);
        let goes_along = |row: &&Row| match row.plain() {
            Row::Folder(_) | Row::Note { .. } => true,
            Row::Place(_) | Row::Search(_) | Row::Label(_) | Row::Tag(_) => section,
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

    /// Where `dragged` would land with the pointer at height `y` of the window. None where it can't, or is already.
    fn landing(&self, dragged: &Movable, y: Pixels) -> Option<Landing> {
        let line = self.lines.iter().enumerate().find(|(nth, _)| {
            let bounds = self.list.bounds_for_item(*nth);
            bounds.is_some_and(|bounds| bounds.top() <= y && y < bounds.bottom())
        });
        let under = match line {
            Some((_, line)) => line.rows().first().copied()?,
            // Below them all is the end of them.
            None => self.rows.len().checked_sub(1)?,
        };
        // The last row belongs to no section, and is the end of them too.
        let under = match self.rows.get(under)? {
            Row::AddConnection | Row::Reset => under.checked_sub(1)?,
            _ => under,
        };
        let is_it = |row: &Row| Movable::of(row).as_ref() == Some(dragged);
        let from = self.rows.iter().position(is_it)?;
        let alike: Vec<usize> = match dragged {
            Movable::Section(_) => (0..self.rows.len()).filter(|&ix| self.rows[ix].is_title()).collect(),
            Movable::Pin(_) => {
                let title = self.rows[..from].iter().rposition(Row::is_title)?;
                self.rows_with(title)
                    .filter(|&ix| matches!(Movable::of(&self.rows[ix]), Some(Movable::Pin(_))))
                    .collect()
            }
        };
        let row = alike.into_iter().find(|&ix| self.rows_with(ix).contains(&under))?;
        (row != from).then_some(Landing { row, below: from < row })
    }

    /// A title or a pinned place is dragged over the list: shows where it would land.
    pub(super) fn reorder_over(&mut self, event: &DragMoveEvent<Dragged>, _: &mut Window, cx: &mut Context<Self>) {
        let at = event.event.position;
        let what = event.drag(cx).what.clone();
        let landing = event.bounds.contains(&at).then(|| self.landing(&what, at.y)).flatten();
        if self.landing != landing {
            self.landing = landing;
            cx.notify();
        }
    }

    /// It was dropped on the list: it goes where the line was.
    pub(super) fn reorder(&mut self, dragged: &Dragged, window: &mut Window, cx: &mut Context<Self>) {
        let landing = self.landing.take();
        cx.notify();
        if let Some(target) = landing
            .and_then(|landing| self.rows.get(landing.row))
            .and_then(Movable::of)
        {
            // What the pointer is over moves from under it, and its tooltip was on the way.
            window.dismiss_tooltips();
            dragged.what.take_place_of(&target, window, cx);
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

    /// The line where what is dragged would land, over the list.
    pub(super) fn landing_mark(&self, t: &Tokens, cx: &App) -> Option<Div> {
        let landing = self.landing.filter(|_| cx.has_active_drag())?;
        let rows = self.rows_with(landing.row);
        let at = self.line_of(if landing.below { rows.end - 1 } else { rows.start });
        let (line, list) = (self.list.bounds_for_item(at)?, self.list.viewport_bounds());
        let edge = if landing.below { line.bottom() } else { line.top() };
        let y = (edge - list.top()).clamp(px(1.), (list.size.height - px(1.)).max(px(1.)));
        let mark = div().absolute().left_0().right_0().top(y - px(1.)).h(px(2.));
        Some(mark.rounded_full().bg(t.primary))
    }
}
