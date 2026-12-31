//! Draws a menu and drives it from the keyboard.
//!
//! The kit's `PopupMenu` lacks a strip of icon buttons, headings and rows that stay unmirrored in Arabic, so this view
//! draws them with the kit's tokens and keys. A submenu is a flyout: a column of its own in a deferred layer, opened by
//! the pointer resting on its row for [`OPEN_AFTER`] (moving toward it keeps it open for [`GRACE`]) or by a click.
//! `levels[0]` is the menu and `active` is the column the keyboard is in. Up, Down, Home, End, Enter, Space and the
//! arrows work as in the kit. No column is taller than `kit::menu_max_height`; the rows scroll under the head. Its rows
//! decide how wide a column is (`fit`). Windows' own menu is a flyout too, which Windows draws (`side`).
//! Typing in an open menu filters every row, flyouts included (`filter::matches`).

mod draw;
mod fit;
pub(super) mod side;

use super::filter::{self, Found};
use super::sheet::Apart;
use super::spec::{Entry, Glyph, Head, Node, Run, Switch};
use super::windows::WindowsMenus;
use crate::kit::menu_max_height;
use crate::kit::prelude::*;
use crate::{i18n, theme};
use gpui_kit::base::actions::{Cancel, Confirm};
use side::Side;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

/// The longest the typed filter may grow: nothing is as long as this in a menu.
const MOST_TYPED: usize = 64;
/// How tall a menu must be let grow for its head to be drawn: below it the rows need the room more.
const HEAD_WANTS: Pixels = px(240.);
/// How many ids a column keeps for itself: the rows of column `lv` are `lv * LEVEL_STEP + their place`.
pub(super) const LEVEL_STEP: usize = 1000;
/// How long the pointer rests on a submenu's row before the flyout opens.
pub(super) const OPEN_AFTER: Duration = Duration::from_millis(150);
/// How long a flyout stays open while the pointer is on its way to it across the parent's other rows.
pub(super) const GRACE: Duration = Duration::from_millis(300);
/// How long the pointer rests on a strip's button before its name shows.
const TIP_AFTER: Duration = Duration::from_millis(300);
/// How far a flyout reaches back over its parent, so the pointer never crosses a gap.
const OVERLAP: f32 = 3.;

/// What the view tells its host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuViewEvent {
    /// An item was chosen.
    Chose(Run),
    /// Escape, or a press outside the menu.
    Dismissed,
}

impl EventEmitter<MenuViewEvent> for MenuView {}

/// One place the keyboard can be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stop {
    /// A row or a submenu, by its place in the level's nodes.
    Row(usize),
    /// A button of the strip: the strip's place, then the button's.
    Button(usize, usize),
}

/// Which row a drawn row is: one of a column's nodes (the column, then the node), or one the filter found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spot {
    Row(usize, usize),
    Found(usize),
}

impl Spot {
    /// The column it is in: what the filter found is in the first.
    fn column(self) -> usize {
        match self {
            Spot::Row(lv, _) => lv,
            Spot::Found(_) => 0,
        }
    }
}

/// Shows whether `switch` is `on` in every row of `nodes` that turns it on and off.
fn tick(nodes: &mut [Node], switch: Switch, on: bool) {
    for node in nodes {
        match node {
            Node::Item(entry) if entry.run == Run::Toggle(switch) => entry.check = Some(on),
            Node::Menu { items, .. } => tick(items, switch, on),
            _ => {}
        }
    }
}

/// Whether a key's text is something to type: there is some, and none of it is a control character.
fn visible_text(text: &str) -> bool {
    !text.is_empty() && !text.chars().any(char::is_control)
}

/// Whether `p` is inside the triangle `a`, `b`, `c` (the pointer on its way from where it was to a flyout's
/// near edge).
pub(super) fn inside_triangle(p: Point<Pixels>, a: Point<Pixels>, b: Point<Pixels>, c: Point<Pixels>) -> bool {
    let side = |p1: Point<Pixels>, p2: Point<Pixels>, p3: Point<Pixels>| -> f32 {
        f32::from(p1.x - p3.x) * f32::from(p2.y - p3.y) - f32::from(p2.x - p3.x) * f32::from(p1.y - p3.y)
    };
    let (d1, d2, d3) = (side(p, a, b), side(p, b, c), side(p, c, a));
    let negative = d1 < 0. || d2 < 0. || d3 < 0.;
    let positive = d1 > 0. || d2 > 0. || d3 > 0.;
    !(negative && positive)
}

/// A column to draw: which, how tall it may be, whether a filter is being typed, the flyouts drawn over it, and how
/// it arrives (what keys its arrival, and the arrival: it grows from the corner it hangs from).
struct Column {
    lv: usize,
    cap: Pixels,
    typing: bool,
    extras: Vec<AnyElement>,
    arrival: (ElementId, Arrival),
}

/// A submenu's row to draw: its place in its column, its name and picture, and whether it can be opened.
#[derive(Clone, Copy)]
struct MenuRow<'a> {
    lv: usize,
    ix: usize,
    label: &'a SharedString,
    glyph: Option<&'a Glyph>,
    disabled: bool,
}

/// A strip of icon buttons to draw, or with `dots` the row of the labels' dots: its place in its column, its
/// entries, and whether it is the last thing there (it has no line under it).
#[derive(Clone, Copy)]
struct Strip<'a> {
    lv: usize,
    ix: usize,
    entries: &'a [Entry],
    last: bool,
    dots: bool,
}

/// A column of the menu: the menu itself, or a flyout.
struct Level {
    /// The submenu's name; none for the top.
    title: Option<SharedString>,
    nodes: Vec<Node>,
    /// Where the keyboard is, as an index into [`Level::stops`].
    at: Option<usize>,
    /// The row of the column before this one that opened it.
    from: usize,
    /// Which flyout it is (counted over the menu's life): what keys its arrival.
    born: usize,
    /// How wide it is: worked out from its rows when it is first drawn, and the same from then on.
    width: Option<Pixels>,
    /// Whether it is Windows' own menu, which has no rows here and isn't drawn here.
    windows: bool,
}

impl Level {
    fn new(title: Option<SharedString>, nodes: Vec<Node>, from: usize, born: usize) -> Level {
        let mut level = Level {
            title,
            nodes,
            at: None,
            from,
            born,
            width: None,
            windows: false,
        };
        level.at = level.first_row();
        level
    }

    /// Windows' own menu, beside row `from` of the column before it.
    fn of_windows(from: usize, born: usize) -> Level {
        Level {
            windows: true,
            ..Level::new(None, Vec::new(), from, born)
        }
    }

    /// The first row past the strip, failing that the first thing there is.
    fn first_row(&self) -> Option<usize> {
        let stops = self.stops();
        stops
            .iter()
            .position(|s| matches!(s, Stop::Row(_)))
            .or(if stops.is_empty() { None } else { Some(0) })
    }

    /// Everything that can be chosen, in the order Down goes through it.
    fn stops(&self) -> Vec<Stop> {
        let mut stops = Vec::new();
        for (i, node) in self.nodes.iter().enumerate() {
            match node {
                Node::Item(entry) if !entry.disabled => stops.push(Stop::Row(i)),
                Node::Menu { disabled: false, .. } => stops.push(Stop::Row(i)),
                Node::Strip(entries) | Node::Swatches(entries) => {
                    for (j, entry) in entries.iter().enumerate() {
                        if !entry.disabled {
                            stops.push(Stop::Button(i, j));
                        }
                    }
                }
                _ => {}
            }
        }
        stops
    }

    fn stop(&self) -> Option<Stop> {
        self.at.and_then(|at| self.stops().get(at).copied())
    }

    /// How many nodes at the top stay put (the head and the strips) while the rest scrolls under them.
    fn first_scrolled(&self) -> usize {
        self.nodes
            .iter()
            .take_while(|node| matches!(node, Node::Head(_) | Node::Strip(_) | Node::Swatches(_)))
            .count()
    }
}

/// Where things were last painted: what a flyout is placed by, and what a press is judged by.
#[derive(Default)]
struct Geometry {
    /// Each column's frame.
    frames: Vec<Bounds<Pixels>>,
    /// The rows a flyout hangs from, by (column, node).
    rows: HashMap<(usize, usize), Bounds<Pixels>>,
    /// The tooltip, in a menu that has a window of its own.
    tip: Option<Bounds<Pixels>>,
}

type SharedGeometry = Rc<RefCell<Geometry>>;

/// A menu on screen.
pub struct MenuView {
    levels: Vec<Level>,
    /// A scroll handle for each column.
    scrolls: Vec<ScrollHandle>,
    /// The column the keyboard is in.
    active: usize,
    focus: FocusHandle,
    /// Scroll this child of this column's list into view at the next frame (the keyboard moved to it).
    scroll_to: Option<(usize, usize)>,
    /// Whether the keyboard moved last (it is drawn as a fill at once), or the pointer did (its fill fades in
    /// by itself).
    by_keys: bool,
    /// Where each column's lit row was when the last frame was drawn, so each row doesn't work it out again.
    lit: Vec<Option<Stop>>,
    /// What a screen reader calls the menu.
    label: SharedString,
    /// What has been typed: the menu shows the rows that match it, in place of itself.
    query: String,
    /// The rows that match `query`, best first.
    found: Vec<Found>,
    /// Which of `found` the keyboard is on.
    found_at: usize,
    /// How tall the menu was drawn when nothing was typed: it keeps that height while typing, so the few rows
    /// found don't make it jump to another place in the window.
    rest_height: Rc<Cell<f32>>,
    /// Where the menu was asked for (the point it grows from).
    at: Option<Point<Pixels>>,
    geometry: SharedGeometry,
    /// Whether the head has a line of badges: decided when the menu opens, so the head's height never changes.
    badge_line: bool,
    /// How many flyouts were opened (what keys each one's arrival).
    flights: usize,
    /// The flyout about to open once the pointer has rested on its row, which is here by its column and its place there.
    opening: Option<((usize, usize), Task<()>)>,
    /// The flyout about to close, after the pointer is on its way across the other rows.
    closing: Option<Task<()>>,
    pointer: Pointer,
    /// What the menu has said and been told, each once.
    told: Told,
    /// Where Windows' menus come from; none in a menu that has no row for one.
    windows: Option<WindowsMenus>,
    /// Windows' menu, once it was asked for.
    side: Option<Side>,
    /// Where the menu is in the window it belongs to, when it is drawn in another (`sheet`). The keyboard is in the first.
    apart: Option<Apart>,
}

/// What the menu knows of the pointer.
#[derive(Clone, Copy, Default)]
struct Pointer {
    /// Where it last was over the menu.
    at: Option<Point<Pixels>>,
    /// Where it last was on the row that opened the flyout (the apex of the safe triangle).
    trail: Option<Point<Pixels>>,
    /// Whether it was over the window when the last frame was drawn.
    over_window: bool,
    /// Whether it has left the window since it was last on a row or a button. Neither is told that it left there, nor that
    /// it is back.
    was_away: bool,
    /// Whether it is on Windows' menu as the frame is drawn. Then nothing here lights up under it.
    on_windows: bool,
}

/// What the menu has said and been told: it is told it is open (tooltips under it are dismissed once), and says it
/// was dismissed (a press outside is noticed by every column).
#[derive(Clone, Copy, Default)]
struct Told {
    announced: bool,
    dismissed: bool,
}

impl MenuView {
    /// A menu of `nodes` (already cleaned by [`visible_items`](super::spec::visible_items)).
    pub fn new(nodes: Vec<Node>, label: SharedString, cx: &mut Context<Self>) -> MenuView {
        let badge_line = nodes
            .iter()
            .any(|node| matches!(node, Node::Head(head) if !head.badges.is_empty()));
        MenuView {
            levels: vec![Level::new(None, nodes, 0, 0)],
            scrolls: vec![ScrollHandle::new()],
            active: 0,
            focus: cx.focus_handle(),
            scroll_to: None,
            by_keys: true,
            lit: Vec::new(),
            label,
            query: String::new(),
            found: Vec::new(),
            found_at: 0,
            rest_height: Rc::default(),
            at: None,
            geometry: Rc::default(),
            badge_line,
            flights: 0,
            opening: None,
            closing: None,
            pointer: Pointer::default(),
            told: Told::default(),
            windows: None,
            side: None,
            apart: None,
        }
    }

    /// Says where the menu was asked for: it grows from there, and from the side of it that is nearer the
    /// window's edge when it had to open the other way.
    pub fn anchored_at(&mut self, at: Point<Pixels>) {
        self.at = Some(at);
    }

    /// Says that the menu is about to be drawn in a window of its own, with where that is, and where it was asked for there.
    pub(super) fn stands_apart(&mut self, apart: Apart, at: Point<Pixels>) {
        self.apart = Some(apart);
        self.at = Some(at);
        self.geometry.borrow_mut().tip = None;
    }

    /// What was last drawn of a menu in a window of its own: its columns, without Windows' menu, and the tooltip.
    pub(super) fn drawn(&self) -> Vec<Bounds<Pixels>> {
        let geometry = self.geometry.borrow();
        let own = |(lv, frame): (usize, &Bounds<Pixels>)| {
            // The frame is noted inside its hairline.
            (Some(lv) != self.windows_column()).then(|| frame.dilate(px(1.)))
        };
        let drawn = |frame: &Bounds<Pixels>| frame.size.width > px(2.);
        let columns = geometry.frames.iter().take(self.levels.len()).enumerate();
        columns.filter_map(own).chain(geometry.tip).filter(drawn).collect()
    }

    /// What has the keyboard for a menu in a window of its own, in the window that it belongs to. Nothing of it is seen, and a
    /// press anywhere there dismisses the menu.
    pub(super) fn keys(view: &Entity<Self>, window: &Window, cx: &App) -> impl IntoElement + use<> {
        let menu = view.read(cx);
        div()
            .id("menu-keys")
            .role(Role::Menu)
            .aria_label(menu.label.clone())
            .key_context("Menu")
            .track_focus(&menu.focus)
            .on_key_down(window.listener_for(view, Self::on_key_down))
            .on_action(window.listener_for(view, |menu, _: &Confirm, _, cx| _ = menu.press("enter", cx)))
            .on_action(window.listener_for(view, |menu, _: &Cancel, _, cx| _ = menu.press("escape", cx)))
            .on_mouse_down_out(window.listener_for(view, |menu, _: &MouseDownEvent, _, cx| menu.say_dismissed(cx)))
    }

    /// Replaces the head of the top menu (what is known about the item changed while the menu is open). Nothing
    /// else moves: its height is fixed, and the keyboard stays where it was (a menu's rows never move once it is on
    /// screen).
    pub fn set_head(&mut self, head: Head, cx: &mut Context<Self>) {
        let Some(top) = self.levels.first_mut() else { return };
        let Some(slot) = top.nodes.iter_mut().find(|node| matches!(node, Node::Head(_))) else {
            return;
        };
        *slot = Node::Head(head);
        cx.notify();
    }

    /// Works out how wide the columns are that haven't been drawn yet. A column keeps its width: facts and badges that
    /// come late, what is typed and a flyout beside it change nothing about it.
    fn measure(&mut self, window: &Window) {
        for level in self.levels.iter_mut().filter(|level| level.width.is_none()) {
            let headed = level.nodes.iter().any(|node| matches!(node, Node::Head(_)));
            let narrowest = if headed { fit::NARROWEST } else { fit::NARROWEST_PLAIN };
            level.width = Some(fit::column_width(&level.nodes, narrowest, window));
        }
    }

    /// How wide column `lv` is, once it has been measured.
    fn width(&self, lv: usize) -> Pixels {
        self.levels.get(lv).and_then(|level| level.width).unwrap_or_default()
    }

    /// How wide its rows are, between the frame's paddings.
    fn room(&self, lv: usize, window: &Window) -> Pixels {
        fit::inside(self.width(lv), window)
    }

    /// Takes the keyboard.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.focus.focus(window, cx);
    }

    /// The nodes of the column the keyboard is in (the menu's, or a flyout's).
    #[cfg(test)]
    #[must_use]
    pub fn nodes(&self) -> &[Node] {
        self.levels.get(self.active).map_or(&[], |l| &l.nodes)
    }

    /// How many columns are open (1 for the menu alone, 2 with a flyout).
    #[cfg(test)]
    #[must_use]
    pub fn depth(&self) -> usize {
        self.levels.len()
    }

    /// Which column the keyboard is in (0 is the menu).
    #[cfg(test)]
    #[must_use]
    pub fn active_level(&self) -> usize {
        self.active
    }

    /// The label of the row the keyboard is on, for tests and screen readers.
    #[cfg(test)]
    #[must_use]
    pub fn selected_label(&self) -> Option<SharedString> {
        if !self.query.is_empty() {
            return self.found.get(self.found_at).map(|f| f.entry.label.clone());
        }
        let level = self.levels.get(self.active)?;
        match level.stop()? {
            Stop::Row(i) => match level.nodes.get(i)? {
                Node::Item(e) => Some(e.label.clone()),
                Node::Menu { label, .. } => Some(label.clone()),
                _ => None,
            },
            Stop::Button(i, j) => match level.nodes.get(i)? {
                Node::Strip(entries) | Node::Swatches(entries) => entries.get(j).map(|e| e.label.clone()),
                _ => None,
            },
        }
    }

    /// The labels of the rows the filter found, best first, for tests.
    #[cfg(test)]
    #[must_use]
    pub fn found_labels(&self) -> Vec<SharedString> {
        self.found.iter().map(|f| f.entry.label.clone()).collect()
    }

    /// Scrolls node `i` of column `lv` into view, as the keyboard does (tests click what a capped menu scrolled
    /// out of sight).
    #[cfg(test)]
    pub(super) fn reveal(&mut self, lv: usize, i: usize) {
        if let (Some(level), Some(scroll)) = (self.levels.get(lv), self.scrolls.get(lv))
            && let Some(child) = i.checked_sub(level.first_scrolled())
        {
            scroll.scroll_to_item(child);
        }
    }

    /// Where the child of the column's scroll list for `stop` is; none for what stays put above it.
    fn child_of(level: &Level, stop: Stop) -> Option<usize> {
        match stop {
            Stop::Row(i) | Stop::Button(i, _) => i.checked_sub(level.first_scrolled()),
        }
    }

    fn move_to(&mut self, at: usize, cx: &mut Context<Self>) {
        let lv = self.active;
        let Some(level) = self.levels.get_mut(lv) else { return };
        level.at = Some(at);
        if let Some(stop) = level.stops().get(at).copied() {
            self.scroll_to = Self::child_of(level, stop).map(|child| (lv, child));
        }
        self.by_keys = true;
        cx.notify();
    }

    /// Down (`step` 1) or Up (-1), round the ends.
    fn step(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(level) = self.levels.get(self.active) else {
            return;
        };
        let count = level.stops().len();
        if count == 0 {
            return;
        }
        let at = match level.at {
            Some(at) if step > 0 => (at + 1) % count,
            Some(at) => (at + count - 1) % count,
            None if step > 0 => 0,
            None => count - 1,
        };
        self.move_to(at, cx);
    }

    /// Home and End.
    fn jump(&mut self, last: bool, cx: &mut Context<Self>) {
        let count = self.levels.get(self.active).map_or(0, |l| l.stops().len());
        if count > 0 {
            self.move_to(if last { count - 1 } else { 0 }, cx);
        }
    }

    /// The arrow toward the end of the line (`toward_end`) or the start: in the strip it moves along the buttons,
    /// otherwise toward the end opens a submenu and moves into it, and toward the start goes back.
    fn sideways(&mut self, toward_end: bool, cx: &mut Context<Self>) {
        let lv = self.active;
        let Some(level) = self.levels.get(lv) else { return };
        let stops = level.stops();
        match level.stop() {
            Some(Stop::Button(strip, button)) => {
                let here = stops.iter().position(|s| *s == Stop::Button(strip, button));
                let next = if toward_end {
                    here.map(|p| p + 1)
                } else {
                    here.and_then(|p| p.checked_sub(1))
                };
                if let Some(next) = next.filter(|n| matches!(stops.get(*n), Some(Stop::Button(s, _)) if *s == strip)) {
                    self.move_to(next, cx);
                }
            }
            Some(Stop::Row(i)) if toward_end => {
                if self.opens(lv, i) {
                    self.enter(lv, i, cx);
                }
            }
            _ if !toward_end => self.leave(cx),
            _ => {}
        }
    }

    /// Stops what the pointer started: a flyout about to open or to close.
    fn cancel_timers(&mut self) {
        self.opening = None;
        self.closing = None;
    }

    /// Runs `then` after `delay`, unless the task is dropped first.
    fn after(
        delay: Duration,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) -> Task<()> {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update(cx, |this, cx| then(this, cx)).ok();
        })
    }

    /// Closes every flyout past the first `keep` columns.
    fn close_beyond(&mut self, keep: usize, cx: &mut Context<Self>) {
        let keep = keep.max(1);
        if self.levels.len() <= keep {
            return;
        }
        self.close_windows_past(keep);
        self.levels.truncate(keep);
        self.scrolls.truncate(keep);
        self.active = self.active.min(keep - 1);
        if self.scroll_to.is_some_and(|(lv, _)| lv >= keep) {
            self.scroll_to = None;
        }
        let mut geometry = self.geometry.borrow_mut();
        geometry.frames.truncate(keep);
        geometry.rows.retain(|(lv, _), _| *lv < keep);
        drop(geometry);
        self.pointer.trail = None;
        cx.notify();
    }

    /// Whether row `i` of column `lv` opens a flyout: a submenu, or Windows' own menu.
    fn opens(&self, lv: usize, i: usize) -> bool {
        let node = self.levels.get(lv).and_then(|level| level.nodes.get(i));
        matches!(node, Some(Node::Menu { disabled: false, .. })) || self.hangs_windows(lv, i)
    }

    /// Opens what row `i` of column `lv` opens as a flyout, without moving the keyboard into it. `enter` says that it
    /// will be.
    fn open_flyout(&mut self, lv: usize, i: usize, enter: bool, cx: &mut Context<Self>) {
        if self.hangs_windows(lv, i) {
            return self.open_windows(lv, i, enter, cx);
        }
        let Some(Node::Menu { label, items, .. }) = self.levels.get(lv).and_then(|l| l.nodes.get(i)).cloned() else {
            return;
        };
        self.close_beyond(lv + 1, cx);
        self.flights += 1;
        let mut level = Level::new(Some(label), items, i, self.flights);
        // The keyboard stays where it was until it is sent in.
        level.at = None;
        self.levels.push(level);
        self.scrolls.push(ScrollHandle::new());
        self.pointer.trail = self.pointer.at.filter(|at| self.is_on_row(lv, i, *at));
        cx.notify();
    }

    /// Whether `position` is on row `ix` of column `lv`, one that opens a flyout, as it was last drawn.
    fn is_on_row(&self, lv: usize, ix: usize, position: Point<Pixels>) -> bool {
        let geometry = self.geometry.borrow();
        geometry.rows.get(&(lv, ix)).is_some_and(|row| row.contains(&position))
    }

    /// Opens the submenu at node `i` of column `lv` and moves the keyboard into it (Right, Enter, a click).
    fn enter(&mut self, lv: usize, i: usize, cx: &mut Context<Self>) {
        self.cancel_timers();
        if let Some(level) = self.levels.get_mut(lv)
            && let Some(at) = level.stops().iter().position(|s| *s == Stop::Row(i))
        {
            level.at = Some(at);
        }
        let open = self.levels.get(lv + 1).is_some_and(|l| l.from == i);
        if open {
            self.close_beyond(lv + 2, cx);
            self.enter_windows(lv + 1);
        } else {
            self.open_flyout(lv, i, true, cx);
        }
        if self.levels.len() <= lv + 1 {
            return;
        }
        self.active = lv + 1;
        if let Some(level) = self.levels.get_mut(lv + 1) {
            if level.at.is_none() {
                level.at = level.first_row();
            }
            let scroll = level
                .at
                .and_then(|at| level.stops().get(at).copied())
                .and_then(|stop| Self::child_of(level, stop));
            self.scroll_to = scroll.map(|child| (lv + 1, child));
        }
        self.by_keys = true;
        cx.notify();
    }

    /// Back to the row that opened the flyout the keyboard is in; from the menu, closes a flyout the pointer
    /// opened.
    fn leave(&mut self, cx: &mut Context<Self>) {
        self.cancel_timers();
        if self.active > 0 {
            let to = self.active;
            self.active = to - 1;
            self.close_beyond(to, cx);
            if let Some(level) = self.levels.get(self.active) {
                self.scroll_to = level
                    .stop()
                    .and_then(|stop| Self::child_of(level, stop))
                    .map(|child| (self.active, child));
            }
            self.by_keys = true;
            cx.notify();
        } else if self.levels.len() > 1 {
            self.close_beyond(1, cx);
        }
    }

    /// Chooses what the keyboard is on.
    fn activate(&mut self, cx: &mut Context<Self>) {
        let lv = self.active;
        let Some(level) = self.levels.get(lv) else { return };
        let entry = match level.stop() {
            Some(Stop::Row(i)) if self.opens(lv, i) => return self.enter(lv, i, cx),
            Some(Stop::Row(i)) => match level.nodes.get(i) {
                Some(Node::Item(entry)) => Some(entry),
                _ => None,
            },
            Some(Stop::Button(i, j)) => match level.nodes.get(i) {
                Some(Node::Strip(entries) | Node::Swatches(entries)) => entries.get(j),
                _ => None,
            },
            None => None,
        };
        if let Some(run) = entry.filter(|entry| !entry.disabled).map(|entry| entry.run.clone()) {
            self.choose(run, cx);
        }
    }

    /// Does `run`: a setting is turned on or off here, and the menu stays open. The host does the rest.
    fn choose(&mut self, run: Run, cx: &mut Context<Self>) {
        match run {
            Run::Nothing => {}
            Run::Toggle(switch) => {
                let on = switch.flip(cx);
                for level in &mut self.levels {
                    tick(&mut level.nodes, switch, on);
                }
                for found in &mut self.found {
                    if found.entry.run == run {
                        found.entry.check = Some(on);
                    }
                }
                cx.notify();
            }
            _ => cx.emit(MenuViewEvent::Chose(run)),
        }
    }

    /// The keyboard.
    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let mods = event.keystroke.modifiers;
        if mods.control || mods.alt || mods.platform {
            return;
        }
        if self.hand_to_windows(&event.keystroke) {
            cx.stop_propagation();
            return;
        }
        let key = event.keystroke.key.as_str();
        if !self.press(key, cx) {
            // Anything else that is text starts or goes on a filter.
            let Some(text) = event.keystroke.key_char.as_deref().filter(|text| visible_text(text)) else {
                return;
            };
            self.type_text(text, cx);
        }
        cx.stop_propagation();
    }

    /// What `key` does in the menu. False when it does nothing there.
    pub(super) fn press(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        // The keyboard waits for Windows' menu: these take it back to this one, and go on from the row.
        if self.windows_column() == Some(self.active) && matches!(key, "up" | "down" | "home" | "end") {
            self.leave(cx);
        }
        let rtl = i18n::is_rtl();
        let typing = !self.query.is_empty();
        match key {
            "down" if typing => self.step_found(1, cx),
            "up" if typing => self.step_found(-1, cx),
            "home" if typing => self.jump_found(false, cx),
            "end" if typing => self.jump_found(true, cx),
            "enter" if typing => self.choose_found(cx),
            "space" if typing => self.type_text(" ", cx),
            "right" | "left" if typing => {}
            "backspace" if typing => {
                self.query.pop();
                self.refilter(cx);
            }
            "escape" if typing => {
                self.query.clear();
                self.refilter(cx);
            }
            "down" => self.step(1, cx),
            "up" => self.step(-1, cx),
            "home" => self.jump(false, cx),
            "end" => self.jump(true, cx),
            "enter" | "space" => self.activate(cx),
            "right" => self.sideways(!rtl, cx),
            "left" => self.sideways(rtl, cx),
            "backspace" => self.leave(cx),
            "escape" => {
                if self.levels.len() > 1 {
                    // Back to the row, as the arrow toward the start does.
                    self.active = self.active.max(1);
                    self.leave(cx);
                } else {
                    self.say_dismissed(cx);
                }
            }
            _ => return false,
        }
        true
    }

    /// Tells the host the menu was dismissed (once).
    pub(super) fn say_dismissed(&mut self, cx: &mut Context<Self>) {
        if !self.told.dismissed {
            self.told.dismissed = true;
            cx.emit(MenuViewEvent::Dismissed);
        }
    }

    /// A press at `position`: outside every column of the menu it dismisses it.
    fn pressed_at(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let inside = self
            .geometry
            .borrow()
            .frames
            .iter()
            .any(|frame| frame.dilate(px(1.)).contains(&position));
        if !inside {
            self.say_dismissed(cx);
        }
    }

    /// Adds what was typed to the filter.
    fn type_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.query.chars().count() + text.chars().count() <= MOST_TYPED {
            self.query.push_str(text);
        }
        self.refilter(cx);
    }

    /// Looks through the whole menu (the top one, whatever flyouts are open) for what is typed.
    fn refilter(&mut self, cx: &mut Context<Self>) {
        self.cancel_timers();
        self.close_windows_menu(cx);
        self.found = match self.levels.first() {
            Some(top) if !self.query.is_empty() => filter::matches(&top.nodes, &self.query),
            _ => Vec::new(),
        };
        self.found_at = 0;
        if let Some(scroll) = self.scrolls.first() {
            scroll.set_offset(point(px(0.), px(0.)));
        }
        cx.notify();
    }

    fn move_found(&mut self, at: usize, cx: &mut Context<Self>) {
        self.found_at = at;
        self.scroll_to = Some((0, at));
        cx.notify();
    }

    /// Down (`step` 1) or Up (-1) through the found rows, round the ends.
    fn step_found(&mut self, step: isize, cx: &mut Context<Self>) {
        let count = self.found.len();
        if count == 0 {
            return;
        }
        let at = if step > 0 {
            (self.found_at + 1) % count
        } else {
            (self.found_at + count - 1) % count
        };
        self.move_found(at, cx);
    }

    /// Home and End through the found rows.
    fn jump_found(&mut self, last: bool, cx: &mut Context<Self>) {
        if !self.found.is_empty() {
            self.move_found(if last { self.found.len() - 1 } else { 0 }, cx);
        }
    }

    /// Chooses the found row the keyboard is on (nothing when nothing was found).
    fn choose_found(&mut self, cx: &mut Context<Self>) {
        // Only what can be chosen is found.
        if let Some(run) = self.found.get(self.found_at).map(|found| found.entry.run.clone()) {
            self.choose(run, cx);
        }
    }

    /// Whether `stop` is the lit one of column `lv` as of the frame being drawn.
    fn is_lit(&self, lv: usize, stop: Stop) -> bool {
        self.lit.get(lv).copied().flatten() == Some(stop)
    }

    /// Makes `stop` the place the keyboard is in column `lv`.
    fn set_at(&mut self, lv: usize, stop: Stop, cx: &mut Context<Self>) {
        let Some(level) = self.levels.get_mut(lv) else { return };
        if let Some(at) = level.stops().iter().position(|s| *s == stop)
            && (level.at != Some(at) || self.by_keys)
        {
            level.at = Some(at);
            self.by_keys = false;
            cx.notify();
        }
    }

    /// The pointer is over `spot`: the keyboard follows it, a submenu's row opens its flyout after a moment,
    /// and what was open from another row closes (unless the pointer is on its way to it).
    fn pointed(&mut self, spot: Spot, position: Point<Pixels>, cx: &mut Context<Self>) {
        let (lv, ix) = match spot {
            Spot::Found(i) => {
                if self.found_at != i {
                    self.found_at = i;
                    cx.notify();
                }
                return;
            }
            Spot::Row(lv, ix) => (lv, ix),
        };
        if self.is_under_windows() {
            return;
        }
        self.cancel_timers();
        self.pointer.at = Some(position);
        self.set_at(lv, Stop::Row(ix), cx);
        if self.active != lv {
            self.active = lv;
            cx.notify();
        }
        let opens = self.opens(lv, ix);
        let open_from = self.levels.get(lv + 1).map(|l| l.from);
        if open_from == Some(ix) {
            // The row of the flyout that is up: what is deeper than it goes.
            self.close_beyond(lv + 2, cx);
        } else if opens {
            let wait = Self::after(OPEN_AFTER, cx, move |this, cx| {
                this.opening = None;
                this.open_flyout(lv, ix, false, cx);
            });
            self.opening = Some(((lv, ix), wait));
        } else if open_from.is_some() {
            if self.on_its_way(lv, position) {
                self.closing = Some(Self::after(GRACE, cx, move |this, cx| {
                    this.closing = None;
                    if !this.reached_windows(lv + 1, cx) {
                        this.close_beyond(lv + 1, cx);
                    }
                }));
            } else {
                self.close_beyond(lv + 1, cx);
            }
        }
    }

    /// The pointer is over button `j` of the strip at `ix` of column `lv`, which opens nothing: what a row had open closes.
    fn pointed_button(&mut self, lv: usize, ix: usize, j: usize, cx: &mut Context<Self>) {
        if self.is_under_windows() {
            return;
        }
        self.cancel_timers();
        self.set_at(lv, Stop::Button(ix, j), cx);
        self.active = lv;
        self.close_beyond(lv + 1, cx);
    }

    /// Whether the pointer is over the window now. One that has just left it only crossed the row it was on.
    pub(super) fn heed_window(&mut self, over: bool) {
        if self.pointer.over_window && !over {
            self.opening = None;
            self.pointer.was_away = true;
        }
        self.pointer.over_window = over;
    }

    /// The pointer left `spot`: it only crossed a row whose flyout hasn't opened yet.
    fn unpointed(&mut self, spot: Spot) {
        self.opening.take_if(|((lv, ix), _)| spot == Spot::Row(*lv, *ix));
    }

    /// Whether the pointer at `position` is inside the triangle from where it last was on the row that opened
    /// column `lv`'s flyout to the flyout's near edge: it is going there.
    fn on_its_way(&self, lv: usize, position: Point<Pixels>) -> bool {
        let Some(apex) = self.pointer.trail else { return false };
        let geometry = self.geometry.borrow();
        let Some(frame) = geometry.frames.get(lv + 1) else {
            return false;
        };
        // The side it faces the menu with, wherever it found room.
        let edge = if geometry.frames[lv].center().x < frame.center().x {
            frame.left()
        } else {
            frame.right()
        };
        inside_triangle(position, apex, point(edge, frame.top()), point(edge, frame.bottom()))
    }

    /// The pointer moved over column `lv`: where it is on the row that opened the flyout is remembered.
    fn moved_over(&mut self, lv: usize, position: Point<Pixels>) {
        self.pointer.at = Some(position);
        let Some(from) = self.levels.get(lv + 1).map(|l| l.from) else {
            return;
        };
        if self.is_on_row(lv, from, position) {
            self.pointer.trail = Some(position);
        }
    }

    /// A press on a row of column `lv`.
    fn pressed_row(&mut self, lv: usize, ix: usize, cx: &mut Context<Self>) {
        self.cancel_timers();
        self.set_at(lv, Stop::Row(ix), cx);
        self.active = lv;
        if self.hangs_windows(lv, ix) {
            // Without the wait, and with nothing selected in it: the pointer is what goes on. One that is open stays.
            if self.levels.get(lv + 1).is_none_or(|level| level.from != ix) {
                self.open_windows(lv, ix, false, cx);
            }
            return;
        }
        self.close_beyond(lv + 1, cx);
        self.activate(cx);
    }
}

/// The submenu arrow: points right in English, left in Arabic.
fn forward_chevron() -> IconName {
    if i18n::is_rtl() {
        IconName::ChevronLeft
    } else {
        IconName::ChevronRight
    }
}

impl Focusable for MenuView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for MenuView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        if !self.told.announced {
            // The pointer is where the menu opened: the tooltip of what it opened over (up already, or about to
            // come after its delay) must not cover it.
            self.told.announced = true;
            window.dismiss_tooltips();
            window.defer(cx, component::tooltip::dismiss_all);
        }
        if let Some((lv, child)) = self.scroll_to.take() {
            // The children aren't measured until they are drawn once; ask again next frame if need be.
            match self.scrolls.get(lv) {
                Some(scroll) if scroll.bounds_for_item(child).is_some() => scroll.scroll_to_item(child),
                Some(_) => {
                    self.scroll_to = Some((lv, child));
                    cx.notify();
                }
                None => {}
            }
        }
        self.heed_window(window.is_window_hovered());
        self.pointer.on_windows = self.windows_has_pointer();
        let typing = !self.query.is_empty();
        // Where each column's lit row is: the keyboard's, or in a column with a flyout open, the row it is from.
        self.lit = (0..self.levels.len())
            .map(|lv| {
                if lv == self.active {
                    self.levels[lv].stop()
                } else if let Some(next) = self.levels.get(lv + 1) {
                    Some(Stop::Row(next.from))
                } else {
                    self.levels[lv].stop()
                }
            })
            .collect();
        let cap = menu_max_height(window);
        self.measure(window);

        let flyouts: Vec<AnyElement> = if typing {
            Vec::new()
        } else {
            (1..self.levels.len())
                .filter_map(|lv| self.render_flyout(lv, cap, &t, window, cx))
                .collect()
        };
        // It grows from the corner it hangs from: the pointer's, or (for a menu that doesn't know its point, the
        // dock's) the side of the window it is nearer to.
        let upward = match (self.at, self.geometry.borrow().frames.first()) {
            (Some(at), Some(frame)) => frame.center().y < at.y,
            (None, Some(frame)) => frame.center().y > window.viewport_size().height * 0.5,
            _ => false,
        };
        let (grow_x, grow_y) = (if i18n::is_rtl() { 1. } else { 0. }, if upward { 1. } else { 0. });
        self.render_column(
            Column {
                lv: 0,
                cap,
                typing,
                extras: flyouts,
                arrival: (
                    "menu-enter".into(),
                    Arrival::pop().about(grow_x, grow_y).over(theme::motion::BASE),
                ),
            },
            &t,
            window,
            cx,
        )
    }
}
