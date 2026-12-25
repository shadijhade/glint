//! Pictures in rows on a plugin's page, as the pages of a PDF or the photos of a folder. They can be ticked, opened and
//! put into another order: by a press, by a double click and by dragging them, or with the keyboard by the space bar, Enter
//! and an arrow with Alt+Shift.
//!
//! Like a table they are one stop for the keyboard. Only the rows in sight are drawn, and only those pictures are made that
//! have been in sight.

use super::Did;
use super::picture::{Draws, Sight};
use crate::components::cursor::menu_under;
use crate::i18n;
use crate::kit::page_list;
use crate::kit::prelude::*;
use glint_model::num::saturating_usize;
use glint_model::plugins::page::{self, Grid, Landing, Line, Ticks, Way, follows, moved};
use gpui_kit::{DragMoveEvent, ScrollStrategy, UniformListScrollHandle};
use std::cell::Cell;
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

mod draw;

/// How many of the pictures that were made are kept, and how far from those in sight they are at most.
const KEPT: usize = 300;
const KEPT_AROUND: usize = 100;

/// How near to its top or its bottom the list scrolls while a tile is held there, and the most that it does each time.
const EDGE: Pixels = px(40.);
const PULL: Pixels = px(18.);

/// The time from one to the next.
const PULLS: Duration = Duration::from_millis(16);

/// The tiles of a block.
pub(super) struct Tiles {
    /// What the plugin said.
    block: Arc<page::Tiles>,
    ticks: Ticks,
    draws: Draws,
    /// The pictures that were made, by the numbers of their tiles, and the tiles that were in sight last.
    sights: HashMap<usize, Entity<Sight>>,
    in_sight: Range<usize>,
    /// How they stood when they were drawn last, where, and how tall the place of a picture was.
    grid: Grid,
    area: Rc<Cell<Bounds<Pixels>>>,
    picture: Pixels,
    /// The tile that the keyboard is on, and the one that a press with Shift ticks from.
    cursor: usize,
    anchor: usize,
    /// The one whose menu is open.
    pointed: Option<usize>,
    /// The order that the plugin was asked for last.
    asked: Option<Vec<usize>>,
    held: Option<Held>,
    focus: FocusHandle,
    list: UniformListScrollHandle,
}

impl EventEmitter<Did> for Tiles {}

/// A tile that is dragged, as GPUI has it until it is let go.
struct Carried {
    /// The view that it is of.
    from: EntityId,
    number: usize,
    title: SharedString,
    /// How many go along with it.
    others: usize,
}

/// Where the pointer holds a tile over the others.
struct Held {
    at: Point<Pixels>,
    /// Where it would go.
    landing: Option<Landing>,
    /// Scrolls the list while it is held at an edge.
    _pulls: Option<Task<()>>,
}

impl Tiles {
    pub(super) fn new(block: Arc<page::Tiles>, draws: Draws, cx: &mut Context<Self>) -> Self {
        Self {
            ticks: Ticks::new(&block.does),
            grid: Grid::within(1., 1., 1., block.each.len()),
            block,
            draws,
            sights: HashMap::new(),
            in_sight: 0..0,
            area: Rc::default(),
            picture: Pixels::ZERO,
            cursor: 0,
            anchor: 0,
            pointed: None,
            asked: None,
            held: None,
            focus: cx.focus_handle().tab_stop(true),
            list: UniformListScrollHandle::new(),
        }
    }

    /// Has `tiles` for those before. Ticks and pictures go with their tiles, and so does the keyboard, which comes into
    /// sight with its tile where the person put them into another order.
    pub(super) fn take(&mut self, tiles: &Arc<page::Tiles>, is_waited: bool, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.block, tiles.clone());
        let asked = self.asked.take().filter(|order| before.is_put(order, tiles));
        let was_put = asked.is_some();
        let stood = asked.map_or_else(|| before.stood(tiles), |order| order.into_iter().map(Some).collect());
        let lines = |tiles: &page::Tiles| (0..tiles.each.len()).map(Line::Row).collect::<Vec<_>>();
        self.cursor = follows(&lines(&before), self.cursor, &stood, &lines(tiles)).unwrap_or_default();
        if was_put {
            self.goes_to(self.cursor);
        }
        self.anchor = self.cursor;
        self.ticks.take(&tiles.does, is_waited, &stood);
        let mut sights = std::mem::take(&mut self.sights);
        for (number, stood) in stood.into_iter().enumerate() {
            let picture = tiles.each.get(number).and_then(|tile| tile.picture.as_ref());
            let sight = stood.and_then(|stood| sights.remove(&stood));
            // One that is to look different is made anew, and what there was stays until then.
            if let Some((picture, sight)) = picture.zip(sight) {
                sight.update(cx, |sight, cx| sight.take(picture, cx));
                self.sights.insert(number, sight);
            }
        }
        cx.notify();
    }

    /// The picture of the tile of the number `number`.
    fn sight(&mut self, number: usize, cx: &mut Context<Self>) -> Option<Entity<Sight>> {
        if let Some(sight) = self.sights.get(&number) {
            return Some(sight.clone());
        }
        let picture = self.block.each.get(number)?.picture.clone()?;
        let draws = self.draws.clone();
        let sight = cx.new(|_| Sight::new(picture, draws));
        cx.observe(&sight, |_, _, cx| cx.notify()).detach();
        self.sights.insert(number, sight.clone());
        Some(sight)
    }

    /// Lets go of pictures far from the tiles `in_sight`, once there are many.
    fn forgets(&mut self, in_sight: Range<usize>) {
        if self.sights.len() > KEPT {
            let near = in_sight.start.saturating_sub(KEPT_AROUND)..in_sight.end + KEPT_AROUND;
            self.sights.retain(|number, _| near.contains(number));
        }
        self.in_sight = in_sight;
    }

    /// They aren't on the page any more, and can come back. Until then only the pictures are kept that were in sight.
    pub(super) fn leaves(&mut self) {
        self.sights.retain(|number, _| self.in_sight.contains(number));
        (self.held, self.pointed) = (None, None);
    }

    /// What they are now, as the plugin gave them.
    pub(super) fn tiles(&self) -> &page::Tiles {
        &self.block
    }

    /// The numbers of those that are ticked, if any can be, for the plugin to hear of now.
    pub(super) fn tell(&mut self) -> Option<Vec<usize>> {
        self.ticks.tell();
        let numbers = || self.ticks.numbers().iter().copied().collect();
        self.ticks.is_possible().then(numbers)
    }

    /// Whether there is something to do with them.
    pub(super) fn can_be_used(&self) -> bool {
        self.can_be_pressed() || self.block.has_menus()
    }

    /// Whether that is more than what they have menus for.
    pub(super) fn can_be_pressed(&self) -> bool {
        let does = self.ticks.is_possible() || self.block.does.open.is_some() || self.block.order.is_some();
        does && !self.block.each.is_empty()
    }

    /// The menu key points at the tile that the keyboard is on. Whether that has a menu.
    pub(super) fn points(&self, window: &Window, cx: &mut Context<Self>) -> bool {
        self.focus.is_focused(window) && self.points_at(self.cursor, menu_under(self.place_of(self.cursor)), cx)
    }

    /// The person points `at` the tile of the number `number`. Whether it has a menu.
    fn points_at(&self, number: usize, at: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let has_menu = !self.block.menu(number).is_empty();
        if has_menu {
            cx.emit(Did::PointedAt {
                number,
                column: None,
                at,
            });
        }
        has_menu
    }

    /// Where the tile of the number `number` is, or the nearest place in sight.
    fn place_of(&self, number: usize) -> Bounds<Pixels> {
        let area = self.area.get();
        let (along, down) = self.grid.place(number);
        let (wide, tall) = (px(self.grid.wide), px(self.grid.tall));
        let left = if i18n::is_rtl() {
            area.right() - px(along) - wide
        } else {
            area.left() + px(along)
        };
        let top = area.top() + self.list.0.borrow().base_handle.offset().y + px(down);
        let top = top.min(area.bottom() - tall).max(area.top());
        Bounds::new(point(left, top), size(wide, tall))
    }

    /// Has a ring around the tile of this `number`, whose menu is open, or around none.
    pub(super) fn rings(&mut self, number: Option<usize>, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.pointed, number) != number {
            cx.notify();
        }
    }

    /// Enter with the keyboard on them opens the one that it is on. Whether it did.
    pub(super) fn enter(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        self.focus.is_focused(window) && self.open(self.cursor, cx)
    }

    fn open(&mut self, number: usize, cx: &mut Context<Self>) -> bool {
        let is_there = number < self.block.each.len();
        let function = self.block.does.open.clone().filter(|_| is_there);
        let opens = function.is_some();
        if let Some(function) = function {
            cx.emit(Did::Opened(function, number));
        }
        opens
    }

    /// Others are ticked than before.
    fn ticked(&mut self, cx: &mut Context<Self>) {
        if let Some(function) = self.block.does.change.clone() {
            cx.emit(Did::Ticked(function));
        }
        cx.notify();
    }

    /// Ticks the tile of the number `number`, or takes that away.
    fn turn(&mut self, number: usize, cx: &mut Context<Self>) {
        self.anchor = number;
        if self.ticks.turn(number) {
            self.ticked(cx);
        }
    }

    /// Ticks all from the one that was pressed last to the one of the number `number`.
    fn turn_until(&mut self, number: usize, cx: &mut Context<Self>) {
        let all = self.anchor.min(number)..=self.anchor.max(number);
        let others: Vec<usize> = all.filter(|&number| !self.ticks.has(number)).collect();
        for &number in &others {
            self.ticks.turn(number);
        }
        if !others.is_empty() {
            self.ticked(cx);
        }
    }

    fn clicked(&mut self, number: usize, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let of = ElementId::from(("plugin-tile", cx.entity_id()));
        let title = self
            .block
            .each
            .get(number)
            .map(|tile| tile.title.as_str())
            .unwrap_or_default();
        let clicks = window.clicks_on((of, format!("{number} {title}")), event.click_count());
        if clicks != event.click_count() {
            // It was meant for what the click before it went to.
            return;
        }
        self.focus.focus(window, cx);
        self.cursor = number;
        if event.modifiers().shift && self.ticks.takes_many() {
            self.turn_until(number, cx);
        } else {
            // The second press of two takes back what the first one did, and opens it.
            self.turn(number, cx);
            if clicks == 2 {
                self.open(number, cx);
            }
        }
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.block.each.is_empty() || !self.focus.is_focused(window) {
            return;
        }
        let modifiers = event.keystroke.modifiers;
        match self.way_of(event) {
            Some(way) if modifiers.alt && modifiers.shift && !modifiers.control && !modifiers.platform => {
                let moving = self.go_along_with(self.cursor);
                self.put(&moving, self.grid.beyond(&moving, way), cx);
            }
            Some(way) if !modifiers.modified() => self.goes_to(self.grid.gone(self.cursor, way)),
            None if event.keystroke.key == "space" && !modifiers.modified() => self.turn(self.cursor, cx),
            None if event.keystroke.key == "a" && modifiers.secondary(cx) && self.ticks.takes_many() => {
                if self.ticks.turn_all(self.block.each.len(), true) {
                    self.ticked(cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// The way that a key goes among them.
    fn way_of(&self, event: &KeyDownEvent) -> Option<Way> {
        let in_sight = f32::from(self.area.get().size.height) / self.grid.tall;
        let in_sight = saturating_usize(in_sight.floor()).max(1);
        let is_turned = i18n::is_rtl();
        Some(match event.keystroke.key.as_str() {
            "up" => Way::Up(1),
            "down" => Way::Down(1),
            "pageup" => Way::Up(in_sight),
            "pagedown" => Way::Down(in_sight),
            "home" => Way::First,
            "end" => Way::Last,
            "left" if is_turned => Way::Next,
            "right" if is_turned => Way::Back,
            "left" => Way::Back,
            "right" => Way::Next,
            _ => return None,
        })
    }

    /// The keyboard goes to the tile of the number `number`, and that comes into sight.
    fn goes_to(&mut self, number: usize) {
        self.cursor = number;
        let row = number / self.grid.across;
        self.list.scroll_to_item(row, ScrollStrategy::Nearest);
    }

    /// Those that are moved with the tile of the number `number`: all that are ticked, where it is one of them.
    fn go_along_with(&self, number: usize) -> BTreeSet<usize> {
        if self.ticks.has(number) {
            self.ticks.numbers().clone()
        } else {
            BTreeSet::from([number])
        }
    }

    /// Asks the plugin for another order, in which those that are `moving` stand before the one of the number `to`.
    fn put(&mut self, moving: &BTreeSet<usize>, to: usize, cx: &mut Context<Self>) {
        let order = moved(self.block.each.len(), moving, to);
        if let Some((function, order)) = self.block.order.clone().zip(order) {
            self.asked = Some(order.clone());
            cx.emit(Did::Moved(function, order));
        }
    }

    /// A tile is dragged somewhere in the window.
    fn dragged(&mut self, event: &DragMoveEvent<Carried>, _: &mut Window, cx: &mut Context<Self>) {
        let at = event.event.position;
        let is_over = event.drag(cx).from == cx.entity_id() && event.bounds.contains(&at);
        let was_over = self.held.is_some();
        if !is_over {
            self.held = None;
        } else if let Some(held) = &mut self.held {
            held.at = at;
        } else {
            self.held = Some(Held {
                at,
                landing: None,
                _pulls: Some(Self::pulls(cx)),
            });
        }
        if self.lands() || was_over != is_over {
            cx.notify();
        }
    }

    /// Finds where the tile that is held would go. Whether that is somewhere else than before.
    fn lands(&mut self) -> bool {
        let Some(held) = &mut self.held else {
            return false;
        };
        let area = self.area.get();
        let along = if i18n::is_rtl() {
            area.right() - held.at.x
        } else {
            held.at.x - area.left()
        };
        let scrolled = self.list.0.borrow().base_handle.offset().y;
        let down = held.at.y - area.top() - scrolled;
        let landing = self.grid.landing(f32::from(along), f32::from(down));
        std::mem::replace(&mut held.landing, landing) != landing
    }

    /// Scrolls the list for as long as a tile is held near to its top or its bottom, the faster the nearer.
    fn pulls(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PULLS).await;
                let goes_on = this.update(cx, |tiles, cx| {
                    let is_held = cx.has_active_drag();
                    if is_held && tiles.pull() {
                        tiles.lands();
                        cx.notify();
                    }
                    is_held
                });
                if !goes_on.unwrap_or_default() {
                    break;
                }
            }
        })
    }

    /// Scrolls the list by what is in sight of it. Whether there was more.
    pub(super) fn scroll(&self, page: Page) -> bool {
        page_list(&self.list, page)
    }

    /// Whether the list has scrolled.
    fn pull(&self) -> bool {
        let Some(held) = &self.held else {
            return false;
        };
        let area = self.area.get();
        let above = (area.top() + EDGE - held.at.y).clamp(Pixels::ZERO, EDGE);
        let below = (held.at.y - (area.bottom() - EDGE)).clamp(Pixels::ZERO, EDGE);
        let by = PULL * ((above - below) / EDGE);
        let list = self.list.0.borrow().base_handle.clone();
        let mut offset = list.offset();
        let before = offset.y;
        offset.y = (before + by).clamp(-list.max_offset().y, Pixels::ZERO);
        list.set_offset(offset);
        offset.y != before
    }

    /// It was let go over them.
    fn dropped(&mut self, carried: &Carried, _: &mut Window, cx: &mut Context<Self>) {
        let landing = self.held.take().and_then(|held| held.landing);
        if let Some(landing) = landing.filter(|_| carried.from == cx.entity_id()) {
            let moving = self.go_along_with(carried.number);
            self.cursor = carried.number;
            self.put(&moving, landing.before(), cx);
        }
        cx.notify();
    }
}

impl Focusable for Tiles {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
