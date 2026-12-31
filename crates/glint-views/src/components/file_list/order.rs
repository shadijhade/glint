//! The order of the list's columns. The head of one is dragged onto another, whose place the column takes; a line shows
//! where it would land. So do *Move left* and *Move right* in the menu of its head, and in the one that the keyboard opens
//! for any column.
//!
//! The name stands first, and after it where each item is in a list of items from many folders: what is dropped there comes
//! right after them. A narrow list leaves columns out, and a column goes past those that are in sight.

use super::header::{HeaderPick, ROOM, is_fixed};
use super::pointer::DRAG_AFTER;
use super::sideways::Across;
use super::{FileList, TabView, Track, layout};
use crate::components::menus::{Entry, Node};
use crate::components::sidebar::chip;
use crate::explorer::TabId;
use crate::kit::prelude::*;
use crate::theme::Tokens;
use crate::{i18n, t};
use glint_model::columns::{ColumnId, moved_to};

/// A column that is dragged by its head (GPUI's drag payload).
struct DraggedColumn {
    /// What its head says.
    name: SharedString,
    is: Dragged,
}

/// Which column that is.
#[derive(Clone, Copy)]
pub(super) struct Dragged {
    id: ColumnId,
    /// The list it is a column of: another pane's columns are that pane's own.
    list: EntityId,
    /// The tab that the list showed then.
    tab: TabId,
}

/// What follows the pointer while a column is dragged.
struct ColumnChip(SharedString);

impl Render for ColumnChip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        chip(None, self.0.clone(), cx)
    }
}

/// Where the column that is dragged would land.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Lands {
    /// The column whose place it takes.
    to: ColumnId,
    /// How far from the end of the header the line is that shows it.
    line: Pixels,
}

impl FileList {
    /// Has `head`, of the column `id` that it calls `name`, be what the column is dragged by, unless the columns of `view`
    /// are fixed. A click still sorts, also where the hand slips a little.
    pub(super) fn dragged_by(
        head: Stateful<Div>,
        (id, name): (ColumnId, SharedString),
        view: &TabView,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        if is_fixed(view) {
            return head;
        }
        let is = Dragged {
            id,
            list: cx.entity_id(),
            tab: view.id,
        };
        let dragged = DraggedColumn { name, is };
        head.drag_after(px(DRAG_AFTER)).on_drag(dragged, |dragged, _, _, cx| {
            cx.new(|_| ColumnChip(dragged.name.clone()))
        })
    }

    /// Has `header` take a column that is dragged along it, wherever it is let go of there, and show where it would land.
    pub(super) fn takes_columns<E>(&self, header: E, t: &Tokens, cx: &mut Context<Self>) -> E
    where
        E: InteractiveElement + ParentElement,
    {
        header
            .on_drag_move(cx.listener(|this, event: &DragMoveEvent<DraggedColumn>, window, cx| {
                let (dragged, x) = (event.drag(cx).is, event.event.position.x);
                let lands = this.lands_at(dragged, x, window, cx).filter(|_| event.is_hovered);
                if event.is_hovered {
                    this.bring_columns(dragged, x, window, cx);
                }
                if this.lands != lands {
                    this.lands = lands;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|this, dragged: &DraggedColumn, window, cx| this.let_go_of(dragged.is, window, cx)))
            .children(self.landing_line(t, cx))
    }

    /// Where `dragged` would land, let go of at `x`. None where it stands already, and for another list's column.
    pub(super) fn lands_at(&self, dragged: Dragged, x: Pixels, window: &Window, cx: &Context<Self>) -> Option<Lands> {
        if dragged.list != cx.entity_id() || dragged.tab != self.frame.tab {
            return None;
        }
        let room = f32::from(space(ROOM).to_pixels(window.rem_size()));
        let (columns, sizes): (Vec<ColumnId>, Vec<(f32, f32)>) = self
            .frame
            .tracks
            .iter()
            .filter_map(|track| match *track {
                Track::Column { id, width, apart } => {
                    Some((id, (f32::from(width), if apart { 2. * room } else { room })))
                }
                Track::Name | Track::Where => None,
            })
            .unzip();
        let standing = layout::Standing {
            columns: sizes,
            rest: room,
        };
        let from = columns.iter().position(|id| *id == dragged.id)?;
        let area = self.area.get();
        let from_end = if i18n::is_rtl() {
            x - area.left()
        } else {
            area.right() - x
        };
        // Where not all have room, some are past the end, and some behind the names. What is dropped on the names is first.
        let across = self.frame.across;
        let past_the_end = across.map_or(px(0.), Across::to_come);
        let to = match across {
            Some(across) if from_end > across.shown + px(room) => 0,
            _ => standing.at(f32::from(from_end + past_the_end)),
        };
        // It comes to stand after the one whose place it takes when it was before it.
        let before = if to > from { to + 1 } else { to };
        Some(Lands {
            to: *columns.get(to).filter(|_| to != from)?,
            line: {
                let line = px(standing.line(before)) - past_the_end;
                let begin = across.map_or(line, |across| across.shown + px(room / 2.));
                line.min(begin).max(px(1.))
            },
        })
    }

    /// The line where the column that is dragged would land, upright between two heads.
    fn landing_line(&self, t: &Tokens, cx: &App) -> Option<Div> {
        let lands = self.lands.filter(|_| cx.has_active_drag())?;
        let line = div()
            .absolute()
            .top(px(3.))
            .bottom(px(3.))
            .w(px(2.))
            .rounded_full()
            .bg(t.primary);
        let from_end = lands.line - px(1.);
        Some(if i18n::is_rtl() {
            line.left(from_end)
        } else {
            line.right(from_end)
        })
    }

    /// `dragged` was let go of on the header: it goes where the line is.
    fn let_go_of(&mut self, dragged: Dragged, window: &mut Window, cx: &mut Context<Self>) {
        self.lands = None;
        cx.notify();
        let lands = self.lands_at(dragged, window.mouse_position().x, window, cx);
        // Another tab may have come to the front meanwhile, or a search.
        let view = self
            .read_tab(cx)
            .filter(|view| view.id == dragged.tab && !is_fixed(view));
        let Some((lands, view)) = lands.zip(view) else {
            return;
        };
        // What the pointer is over moves from under it, and its tooltip was on the way.
        window.dismiss_tooltips();
        self.move_column(&view.columns, dragged.id, lands.to, cx);
    }

    /// Puts the column `id` where `to` stands among the list's `columns`.
    pub(super) fn move_column(&self, columns: &[ColumnId], id: ColumnId, to: ColumnId, cx: &mut Context<Self>) {
        let columns = moved_to(columns, id, to);
        self.arrange(cx, |explorer, cx| explorer.set_columns(columns, cx));
    }
}

/// What the header's menu was opened on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OpenedOn {
    /// The head of a column.
    Column(ColumnId),
    /// The head of the names, or the room beside one.
    Header,
    /// Nothing: the keyboard opened it.
    Keyboard,
}

/// The columns that the header's menu can put elsewhere.
#[derive(Clone)]
pub(super) struct Moves {
    /// Those in sight, as they stand, with what their heads say. None where they are fixed.
    pub in_sight: Vec<(ColumnId, SharedString)>,
    pub on: OpenedOn,
}

impl Moves {
    /// Left and right, each with whether that is back to where the line starts.
    fn ways() -> [(SharedString, IconName, bool); 2] {
        let is_mirrored = i18n::is_rtl();
        [
            (t!("Move left"), IconName::ArrowLeft, !is_mirrored),
            (t!("Move right"), IconName::ArrowRight, is_mirrored),
        ]
    }

    /// What puts the column at `at` past the next one, `back` or on. None where none is that way.
    fn past(&self, at: usize, back: bool) -> Option<HeaderPick> {
        let next = if back { at.checked_sub(1)? } else { at + 1 };
        let ((id, _), (to, _)) = (self.in_sight.get(at)?, self.in_sight.get(next)?);
        Some(HeaderPick::Move { id: *id, to: *to })
    }

    /// On the head of a column: its rows, under its name.
    pub(super) fn of_the_head(&self) -> Vec<Node> {
        let mut columns = self.in_sight.iter().enumerate();
        let Some((at, (_, name))) = columns.find(|(_, (id, _))| self.on == OpenedOn::Column(*id)) else {
            return Vec::new();
        };
        let rows = Self::ways()
            .into_iter()
            .filter_map(|(label, icon, back)| Some(Entry::pick(label, icon, self.past(at, back)?).node()));
        std::iter::once(Node::Heading(name.clone())).chain(rows).collect()
    }

    /// For the keyboard, which is on no head: a menu for each way, of the columns that can go there.
    pub(super) fn of_any(&self) -> Vec<Node> {
        if self.on != OpenedOn::Keyboard {
            return Vec::new();
        }
        let menu = |(label, icon, back): (SharedString, IconName, bool)| {
            let row = |(at, (_, name)): (usize, &(ColumnId, SharedString))| {
                Some(Entry::pick(name.clone(), icon, self.past(at, back)?).node())
            };
            Node::Menu {
                label,
                items: self.in_sight.iter().enumerate().filter_map(row).collect(),
                icon: Some(icon.into()),
                disabled: false,
            }
        };
        Self::ways().into_iter().map(menu).collect()
    }
}
