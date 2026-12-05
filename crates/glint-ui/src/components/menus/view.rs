//! Draws a menu and drives it from the keyboard.
//!
//! The kit's `PopupMenu` is not used for this because Glint's menus need three things it doesn't have: a strip of
//! icon buttons at the top, headings, and rows that are not mirrored by the kit for the Arabic interface. This
//! view is those, with the kit's tokens and the same keys.
//!
//! **Submenus are flyouts.** A submenu opens beside the menu (toward the end of the line; toward the start when
//! there is no room), as a column of its own drawn in a deferred layer, so a menu that scrolls doesn't clip it.
//! The pointer resting on its row for [`OPEN_AFTER`] opens it; moving toward it keeps it open (a safe triangle
//! from where the pointer was, and a [`GRACE`] period inside it); resting on another row of the parent closes it;
//! a click opens it at once. Flyouts nest. `levels[0]` is the menu, the rest are its flyouts, and `active` is
//! the column the keyboard is in.
//!
//! **Keys.** Down and Up move through everything that can be chosen in the active column, round the ends; Home and End
//! jump; Enter and Space choose; the arrow toward the end of the line (Right in English, Left in Arabic) opens a
//! submenu and moves into it or, in the strip, moves to the next button; the arrow toward the start (and Backspace)
//! goes back to the submenu's row; Escape does that too, and closes the menu from the top. The first row past the strip
//! is selected when a menu opens.
//!
//! **Height.** No column is taller than `kit::menu_max_height`. The head and the strip stay put and the rows
//! scroll under them, with a thin scroll bar, and the bottom edge fades while more is below.
//!
//! **What Glint knows** (`crate::aware`) adds two things: a menu may start with a *head* (the item's picture, name,
//! facts and badges: [`Node::Head`]), and a row may say why it is greyed out. Typing in an open menu *filters* every
//! row, flyouts included (`filter::matches`).

mod draw;

use super::filter::{self, Found};
use super::spec::{Badge, Entry, Head, HeadPicture, Node, Run, Tone};
use crate::kit::prelude::*;
use crate::kit::{menu_max_height, rtl_line};
use crate::{art, i18n, t, theme};
use gpui_kit::{Anchor, anchored, deferred, rems};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

/// The longest the typed filter may grow: nothing is as long as this in a menu.
const MOST_TYPED: usize = 64;
/// How many badges a head draws; with more, the last place says how many are not shown.
const MOST_BADGES: usize = 3;
/// What a head (name and facts) takes from the room the rows may use, so the whole menu fits its cap.
const HEAD_ROOM: f32 = 66.;
/// What the line of badges adds to it.
const BADGE_LINE_ROOM: f32 = 24.;
/// What the filter line takes.
const FILTER_ROOM: f32 = 56.;
/// What a strip that stays at the top takes.
const STRIP_ROOM: f32 = 46.;
/// What the row of the labels' dots takes.
const SWATCH_ROOM: f32 = 40.;
/// The frame's own padding and border.
const FRAME_ROOM: f32 = 10.;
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
#[derive(Clone, Debug, PartialEq)]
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

/// How a column arrives: what keys its animation, how long it takes, and the corner it grows from (0 to 1 of
/// its box along each side).
struct Arrival {
    key: ElementId,
    duration: Duration,
    from: (f32, f32),
}

/// A column to draw: which, how tall it may be, whether a filter is being typed, the flyouts drawn over it, and how
/// it arrives.
struct Column {
    lv: usize,
    cap: Pixels,
    typing: bool,
    extras: Vec<AnyElement>,
    arrival: Arrival,
}

/// A submenu's row to draw: its place in its column, its name and picture, and whether it can be opened.
#[derive(Clone, Copy)]
struct MenuRow<'a> {
    lv: usize,
    ix: usize,
    label: &'a SharedString,
    glyph: Option<IconName>,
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
}

impl Level {
    fn new(title: Option<SharedString>, nodes: Vec<Node>, from: usize, born: usize) -> Level {
        let mut level = Level {
            title,
            nodes,
            at: None,
            from,
            born,
        };
        level.at = level.first_row();
        level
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
    /// The submenu rows, by (column, node).
    rows: HashMap<(usize, usize), Bounds<Pixels>>,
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
    /// The flyout about to open, after the pointer rested on its row.
    opening: Option<gpui_kit::Task<()>>,
    /// The flyout about to close, after the pointer is on its way across the other rows.
    closing: Option<gpui_kit::Task<()>>,
    /// Where the pointer last was on the row that opened the flyout (the apex of the safe triangle).
    trail: Option<Point<Pixels>>,
    /// What the menu has said and been told, each once.
    told: Told,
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
            trail: None,
            told: Told::default(),
        }
    }

    /// Says where the menu was asked for: it grows from there, and from the side of it that is nearer the
    /// window's edge when it had to open the other way.
    pub fn anchored_at(&mut self, at: Point<Pixels>) {
        self.at = Some(at);
    }

    /// Replaces the head of the top menu (what is known about the item changed while the menu is open). Nothing
    /// else moves: its height is fixed, and the keyboard stays where it was (a menu's rows never move once it is on screen).
    pub fn set_head(&mut self, head: Head, cx: &mut Context<Self>) {
        let Some(top) = self.levels.first_mut() else { return };
        let Some(slot) = top.nodes.iter_mut().find(|node| matches!(node, Node::Head(_))) else {
            return;
        };
        *slot = Node::Head(head);
        cx.notify();
    }

    /// Whether the top menu starts with a head.
    fn has_head(&self) -> bool {
        self.levels
            .first()
            .is_some_and(|l| l.nodes.iter().any(|n| matches!(n, Node::Head(_))))
    }

    /// Takes the keyboard.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.focus.focus(window, cx);
    }

    /// The nodes of the column the keyboard is in (the menu's, or a flyout's).
    #[cfg(test)]
    pub fn nodes(&self) -> &[Node] {
        self.levels.get(self.active).map_or(&[], |l| &l.nodes)
    }

    /// How many columns are open (1 for the menu alone, 2 with a flyout).
    #[cfg(test)]
    pub fn depth(&self) -> usize {
        self.levels.len()
    }

    /// Which column the keyboard is in (0 is the menu).
    #[cfg(test)]
    pub fn active_level(&self) -> usize {
        self.active
    }

    /// The label of the row the keyboard is on, for tests and screen readers.
    #[cfg(test)]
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

    // ---- Moving -----------------------------------------------------------------------------------------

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
                if matches!(level.nodes.get(i), Some(Node::Menu { disabled: false, .. })) {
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
    ) -> gpui_kit::Task<()> {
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
        self.trail = None;
        cx.notify();
    }

    /// Opens the submenu at node `i` of column `lv` as a flyout, without moving the keyboard into it.
    fn open_flyout(&mut self, lv: usize, i: usize, cx: &mut Context<Self>) {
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
        self.trail = None;
        cx.notify();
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
        } else {
            self.open_flyout(lv, i, cx);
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
        match level.stop() {
            Some(Stop::Row(i)) => match level.nodes.get(i) {
                Some(Node::Item(entry)) => Self::choose(entry, cx),
                Some(Node::Menu { .. }) => self.enter(lv, i, cx),
                _ => {}
            },
            Some(Stop::Button(i, j)) => {
                if let Some(Node::Strip(entries) | Node::Swatches(entries)) = level.nodes.get(i)
                    && let Some(entry) = entries.get(j)
                {
                    Self::choose(entry, cx);
                }
            }
            None => {}
        }
    }

    fn choose(entry: &Entry, cx: &mut Context<Self>) {
        if entry.disabled || entry.run == Run::Nothing {
            return;
        }
        cx.emit(MenuViewEvent::Chose(entry.run.clone()));
    }

    /// The keyboard.
    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let mods = event.keystroke.modifiers;
        if mods.control || mods.alt || mods.platform {
            return;
        }
        let rtl = i18n::is_rtl();
        let typing = !self.query.is_empty();
        match event.keystroke.key.as_str() {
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
            _ => {
                // Anything else that is text starts or goes on a filter.
                let Some(text) = event.keystroke.key_char.as_deref().filter(|text| visible_text(text)) else {
                    return;
                };
                self.type_text(text, cx);
            }
        }
        cx.stop_propagation();
    }

    /// Tells the host the menu was dismissed (once).
    fn say_dismissed(&mut self, cx: &mut Context<Self>) {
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

    // ---- Typing -----------------------------------------------------------------------------------------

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
        if let Some(found) = self.found.get(self.found_at) {
            Self::choose(&found.entry, cx);
        }
    }

    // ---- The pointer ------------------------------------------------------------------------------------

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
        self.cancel_timers();
        self.set_at(lv, Stop::Row(ix), cx);
        if self.active != lv {
            self.active = lv;
            cx.notify();
        }
        let opens = matches!(
            self.levels.get(lv).and_then(|l| l.nodes.get(ix)),
            Some(Node::Menu { disabled: false, .. })
        );
        let open_from = self.levels.get(lv + 1).map(|l| l.from);
        if open_from == Some(ix) {
            // The row of the flyout that is up: what is deeper than it goes.
            self.close_beyond(lv + 2, cx);
        } else if opens {
            self.opening = Some(Self::after(OPEN_AFTER, cx, move |this, cx| {
                this.opening = None;
                this.open_flyout(lv, ix, cx);
            }));
        } else if open_from.is_some() {
            if self.on_its_way(lv, position) {
                self.closing = Some(Self::after(GRACE, cx, move |this, cx| {
                    this.closing = None;
                    this.close_beyond(lv + 1, cx);
                }));
            } else {
                self.close_beyond(lv + 1, cx);
            }
        }
    }

    /// Whether the pointer at `position` is inside the triangle from where it last was on the row that opened
    /// column `lv`'s flyout to the flyout's near edge: it is going there.
    fn on_its_way(&self, lv: usize, position: Point<Pixels>) -> bool {
        let Some(apex) = self.trail else { return false };
        let geometry = self.geometry.borrow();
        let Some(frame) = geometry.frames.get(lv + 1) else {
            return false;
        };
        let edge = if i18n::is_rtl() { frame.right() } else { frame.left() };
        inside_triangle(position, apex, point(edge, frame.top()), point(edge, frame.bottom()))
    }

    /// The pointer moved over column `lv`: where it is on the row that opened the flyout is remembered.
    fn moved_over(&mut self, lv: usize, position: Point<Pixels>) {
        let Some(from) = self.levels.get(lv + 1).map(|l| l.from) else {
            return;
        };
        let on_the_row = self
            .geometry
            .borrow()
            .rows
            .get(&(lv, from))
            .is_some_and(|row| row.contains(&position));
        if on_the_row {
            self.trail = Some(position);
        }
    }

    /// A press on a row of column `lv`.
    fn pressed_row(&mut self, lv: usize, ix: usize, cx: &mut Context<Self>) {
        self.cancel_timers();
        self.set_at(lv, Stop::Row(ix), cx);
        self.active = lv;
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
            window.defer(cx, gpui_kit::component::tooltip::dismiss_all);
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

        let flyouts: Vec<AnyElement> = if typing {
            Vec::new()
        } else {
            (1..self.levels.len())
                .filter_map(|lv| self.render_flyout(lv, cap, &t, cx))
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
                arrival: Arrival {
                    key: "menu-enter".into(),
                    duration: theme::motion::BASE,
                    from: (grow_x, grow_y),
                },
            },
            &t,
            cx,
        )
    }
}
