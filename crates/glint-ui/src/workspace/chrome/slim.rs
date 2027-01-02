//! The sidebar that opens on hover ([`crate::components::slim`]), in the window: when it opens and when it closes, how far
//! open it is in a frame, and how it lies over the files.
//!
//! The files have the room beside its strip at any moment, so opening it moves and measures nothing of them. They are cut
//! where it is over them, and not covered: what the window is made of (Mica, the light, a wallpaper) goes on under the
//! sidebar as it always does.

use super::sheet::Sheet;
use crate::components::slim::{self, Slim};
use crate::components::tab_strip::menu as tab_menu;
use crate::components::{menus, preview};
use crate::kit::prelude::*;
use crate::state;
use crate::theme::{self, motion};
use crate::workspace::{SIDEBAR_GRIP, Workspace};
use glint_model::style::{RailStyle, SheetShape, SidebarAt, TabsAt};
use gpui_kit::base::{SignedDuration, Transition, transition};
use gpui_kit::{Background, DispatchPhase, Hitbox, HitboxBehavior, Task};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

#[cfg(test)]
mod tests;

/// How long the pointer is on the strip until it opens: one that only crosses it, on the way to something else, opens
/// nothing.
const OPENS_AFTER: Duration = Duration::from_millis(60);
/// How long the open sidebar waits for a pointer that left it to come back.
const CLOSES_AFTER: Duration = Duration::from_millis(120);
/// The key context of all of the sidebar, its tabs and its places: the keyboard is in it where this is among those of what
/// has that.
pub(super) const PLACE: &str = "WholeSidebar";

/// The sidebar that opens on hover, between frames.
#[derive(Default)]
pub(in crate::workspace) struct SlimRail {
    /// Whether it is open, or on its way there.
    open: bool,
    /// Opens or closes it, once the pointer has been long enough where it is.
    due: Option<Task<()>>,
    /// The keyboard came into it, and holds it open.
    keyed: bool,
    pointer: Rc<Cell<Pointer>>,
    /// The window at the last frame.
    was: Was,
    /// Hides Windows' previewers while it is over the preview pane.
    cover: Option<preview::Cover>,
    /// How it is in this frame. None where the sidebar doesn't open on hover.
    drawn: Option<Drawn>,
}

/// The pointer, as the sidebar hears of it.
#[derive(Clone, Copy, Default)]
struct Pointer {
    /// Whether it is on the sidebar.
    on: bool,
    /// Whether a button was held at its last move, with nothing dragged. What that press began, such as a selection by a
    /// rectangle or a scrollbar's move, goes on wherever the pointer is: it is where it was, until the button is let go of.
    held: bool,
}

/// What the window was at a frame.
#[derive(Default)]
struct Was {
    /// Whether the pointer was over it, as far as Windows says.
    pointed_at: bool,
    /// Whether it had a dialog.
    in_dialog: bool,
}

/// The sidebar in one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Drawn {
    /// The room that its strip has beside the files.
    pub(super) strip: Pixels,
    /// How far the middle of the strip's icons is from the window's edge.
    pub(super) middle: Pixels,
    /// How wide it is now: what is more than the strip is over the files.
    pub(super) now: Pixels,
    /// What the tabs and the places in it go by.
    pub(super) slim: Slim,
}

impl Workspace {
    /// How the sidebar is in this frame, where it opens on hover.
    pub(super) fn slim_now(&self) -> Option<Drawn> {
        self.slim.drawn
    }

    /// The room the sidebar has beside the files: its strip's, where it opens over them.
    pub(super) fn rail_room(&self) -> Pixels {
        self.slim.drawn.map_or(self.sidebar_width, |drawn| drawn.strip)
    }

    /// Whether the sidebar's edge is where it is dragged from: not while it is a strip, or on its way.
    pub(super) fn rail_is_whole(&self) -> bool {
        self.slim.drawn.is_none_or(|drawn| drawn.slim.open >= 1.)
    }

    /// Brings a sidebar that opens on hover up to this frame, and tells what is in it how far open it is. For the start of
    /// a frame.
    pub(super) fn follow_slim(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Under the gallery there is none, and none that a pointer had come onto is left open once that is gone.
        if slim::is_on(cx) && self.gallery_in_front().is_none() {
            self.turn_slim(window, cx);
            self.slim.drawn = Some(self.draw_slim(window, cx));
            // Windows' previewers are windows of their own, over all that is drawn.
            let covers = self.slim.open && self.slim_reaches_preview(window, cx);
            if covers != self.slim.cover.is_some() {
                self.slim.cover = covers.then(|| preview::Cover::new(cx));
            }
        } else if self.slim.drawn.is_some() {
            self.slim = SlimRail::default();
            slim::put_at(None, cx);
        }
        let slim = self.slim.drawn.map(|drawn| drawn.slim);
        self.sidebar.read(cx).slim().set(slim);
        let has_tabs = state::settings(cx).style.tabs == TabsAt::Sidebar;
        self.tabs.read(cx).slim().set(slim.filter(|_| has_tabs));
    }

    /// Has the sidebar open or close, as the pointer and the keyboard ask for.
    fn turn_slim(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A pointer that leaves the window from the sidebar says nothing to that. For Windows it is over the program that
        // files are dragged from.
        let pointed_at = window.is_window_hovered() || cx.has_active_drag();
        if std::mem::replace(&mut self.slim.was.pointed_at, pointed_at) && !pointed_at {
            self.slim.pointer.take();
        }
        let in_dialog = window.has_active_dialog(cx);
        let left_dialog = std::mem::replace(&mut self.slim.was.in_dialog, in_dialog) && !in_dialog;
        if in_dialog {
            self.open_slim(false, window, cx);
            return;
        }
        let has_keyboard = self.slim_has_keyboard(window);
        // A dialog gives the keyboard back to what had it, and that can be a place that was clicked: nobody came there
        // with the keyboard.
        let came = window.last_input_was_keyboard() && !left_dialog;
        self.slim.keyed = has_keyboard && (self.slim.keyed || came);
        if left_dialog && has_keyboard && !self.slim.keyed {
            cx.defer_in(window, Self::focus_files);
        }
        if is_under_menu(cx) {
            // Nothing moves under a menu.
            self.slim.due = None;
        } else if self.slim.keyed || self.sidebar_drag.is_some() || self.sidebar.read(cx).is_edited() {
            self.open_slim(true, window, cx);
        } else {
            self.open_slim_soon(self.slim.pointer.get().on, window, cx);
        }
    }

    /// Whether what has the keyboard is in the sidebar. In a window's first frame nothing has been drawn that could be.
    fn slim_has_keyboard(&self, window: &Window) -> bool {
        self.slim.drawn.is_some() && has_keyboard(window)
    }

    /// Has the sidebar open on hover, or be whole at any time again. The keyboard would hold the strip open that was just
    /// asked for: it goes on with the files.
    pub(super) fn toggle_slim(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        state::update(cx, |s| s.rail.opens_on_hover = !s.rail.opens_on_hover);
        if slim::is_on(cx) && has_keyboard(window) {
            self.focus_files(window, cx);
        }
    }

    /// Opens the sidebar or closes it, once the pointer has been where it is for a moment.
    fn open_slim_soon(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.slim.open == open {
            self.slim.due = None;
        } else if self.slim.due.is_none() {
            let after = if open { OPENS_AFTER } else { CLOSES_AFTER };
            self.slim.due = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(after).await;
                this.update_in(cx, |this, window, cx| this.open_slim(open, window, cx))
                    .ok();
            }));
        }
    }

    /// Opens the sidebar, or closes it.
    fn open_slim(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.slim.due = None;
        if self.slim.open == open {
            return;
        }
        self.slim.open = open;
        // What was clicked in it has the keyboard, which goes on with the files as those are all there again.
        if !open && !window.has_active_dialog(cx) && self.slim_has_keyboard(window) {
            self.focus_files(window, cx);
        }
        cx.notify();
    }

    /// Whether the open sidebar is over the preview pane: where they are at the same side, and in a window that is too
    /// narrow for both.
    fn slim_reaches_preview(&self, window: &Window, cx: &App) -> bool {
        if self.preview_beside(cx).is_none() {
            return false;
        }
        let (container, width) = self.preview_room(window, cx);
        let at_end = state::settings(cx).style.sidebar == SidebarAt::End;
        at_end || f32::from(self.sidebar_width - self.rail_room()) > container - width
    }

    /// The sidebar as it is now, on its way from its strip to all of it or back.
    fn draw_slim(&self, window: &mut Window, cx: &mut Context<Self>) -> Drawn {
        let (to, takes) = if self.slim.open {
            (1., motion::FAST)
        } else {
            (0., motion::LEAVE)
        };
        let slowed = motion::slowed();
        let way = Transition::new(takes.mul_f32(slowed))
            .delay(SignedDuration::negative(motion::HEAD_START.mul_f32(slowed)))
            .ease(motion::enter);
        let open = transition("sidebar-opens", to, way, window, cx).clamp(0., 1.);
        let style = &state::settings(cx).style;
        // The room round the card that it is on, and the line round that: before what is in it, and in all.
        let floats = theme::rail_style(cx) == RailStyle::Floating;
        let (before, round) = if style.sheet == SheetShape::Islands || floats {
            (theme::card_gap(cx) + px(1.), theme::card_gap(cx) * 1.5 + px(2.))
        } else {
            (px(0.), px(0.))
        };
        // Whole pixels of the screen: the files' edge is sharp all the way.
        let scale = window.scale_factor();
        let snapped = |width: Pixels| (width * scale).round() / scale;
        let icons = slim::STRIP.to_pixels(theme::rem_size(cx));
        let (strip, middle) = (snapped(icons + round), before + icons / 2.);
        let now = snapped(strip + (self.sidebar_width - strip) * open);
        Drawn {
            strip,
            middle,
            now,
            slim: Slim {
                whole: self.sidebar_width - round,
                now: now - round,
                open,
                at_start: style.sidebar == SidebarAt::Start,
            },
        }
    }

    /// The window's content with the sidebar `rail` over what is `beside` it.
    pub(super) fn over_files(
        &self,
        drawn: Drawn,
        rail: AnyElement,
        beside: AnyElement,
        sheet: Sheet,
        cx: &mut Context<Self>,
    ) -> Div {
        let Drawn { strip, now, slim, .. } = drawn;
        // Between two cards the gap is the files' too, so that the sidebar's card lies on them.
        let gap = if sheet.shape == SheetShape::Islands {
            theme::card_gap(cx) / 2.
        } else {
            px(0.)
        };
        let cut = if slim.is_strip() { strip } else { now - gap };
        let beside = beyond(sheet, cut)
            .when(!slim.is_strip(), Styled::overflow_hidden)
            // Where the strip leaves it, whatever is cut of it.
            .child(beyond(sheet, strip - cut).flex().child(beside));
        let rail = within(sheet, now)
            .on_key_down(cx.listener(Self::on_slim_key))
            .child(rail);
        // As they are read, which is the keyboard's way through them too.
        let (first, last) = if slim.at_start { (rail, beside) } else { (beside, rail) };
        let grip = if self.rail_is_whole() {
            SIDEBAR_GRIP / 2.
        } else {
            px(0.)
        };
        // A press on the edge's handle isn't one on the file that is under half of it.
        let under_grip = self.rail_is_whole().then(|| {
            let layer = div().absolute().top_0().bottom_0().w(now + grip - cut).occlude();
            if sheet.rail_right {
                layer.right(cut)
            } else {
                layer.left(cut)
            }
        });
        div()
            .relative()
            .size_full()
            .child(first)
            .child(last)
            .children((!slim.is_strip()).then(|| edge(slim, cut, sheet, cx)))
            .children(under_grip)
            .child(within(sheet, now + grip).child(self.slim_watch(sheet, grip, cx)))
    }

    /// A key that nothing in the sidebar used: Escape goes back to the files, and the sidebar closes.
    fn on_slim_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let is_escape = event.keystroke.key == "escape" && !event.keystroke.modifiers.modified();
        if !is_escape || is_under_menu(cx) || cx.has_active_drag() || window.has_active_dialog(cx) {
            return;
        }
        // Held down, the key repeats, and the files have a use for it too.
        if !event.is_held {
            self.focus_files(window, cx);
        }
        cx.stop_propagation();
    }

    /// Hears where the pointer is, as large as what it is in: the sidebar, and `grip` more at its edge. It takes nothing
    /// from what is under it.
    fn slim_watch(&self, sheet: Sheet, grip: Pixels, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let me = cx.entity().downgrade();
        let pointer = self.slim.pointer.clone();
        // The layer that its edge is dragged on is over all of the window.
        let is_dragged = self.sidebar_drag.is_some();
        canvas(
            move |bounds, window, cx| {
                let mut rail = bounds;
                rail.size.width -= grip;
                if sheet.rail_right {
                    rail.origin.x += grip;
                }
                slim::put_at(Some(rail), cx);
                window.insert_hitbox(bounds, HitboxBehavior::Normal)
            },
            move |_, hitbox, window, cx| {
                // It can come under a pointer that rests, and go from there. After a key press nothing is under that, and
                // one that has left the window is still where it was.
                let is_there = window.is_window_hovered() || cx.has_active_drag();
                let rests = is_there && !is_dragged && !window.last_input_was_keyboard();
                if rests && look(&pointer, &hitbox, window, cx) {
                    let me = me.clone();
                    window.defer(cx, move |window, cx| {
                        me.update(cx, |this, cx| this.slim_pointed(window, cx)).ok();
                    });
                }
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let held = event.pressed_button.is_some() && !cx.has_active_drag();
                    pointer.set(Pointer { held, ..pointer.get() });
                    if look(&pointer, &hitbox, window, cx) {
                        me.update(cx, |this, cx| this.slim_pointed(window, cx)).ok();
                    }
                });
            },
        )
        .size_full()
    }

    /// The pointer came onto the sidebar, or left it.
    fn slim_pointed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // As it leaves, the keyboard doesn't hold the sidebar open any more.
        self.slim.keyed &= self.slim.pointer.get().on;
        self.turn_slim(window, cx);
    }
}

/// Whether what has the keyboard is in the sidebar, as that was drawn last.
fn has_keyboard(window: &Window) -> bool {
    window.context_stack().iter().any(|context| context.contains(PLACE))
}

/// Whether a menu is over the window, a file's or one of the chrome's.
fn is_under_menu(cx: &App) -> bool {
    menus::showing(cx) || tab_menu::is_open(cx)
}

/// Looks whether the `pointer` is on the sidebar, whose place is `hitbox`. True as it has come there, or left.
fn look(pointer: &Cell<Pointer>, hitbox: &Hitbox, window: &Window, cx: &App) -> bool {
    let was = pointer.get();
    if was.held || is_under_menu(cx) {
        return false;
    }
    let on = hitbox.is_hovered(window);
    pointer.set(Pointer { on, ..was });
    on != was.on
}

/// A layer from the side of the window that the sidebar is at as far as `to`.
fn within(sheet: Sheet, to: Pixels) -> Div {
    let layer = div().absolute().top_0().bottom_0().w(to);
    if sheet.rail_right {
        layer.right_0()
    } else {
        layer.left_0()
    }
}

/// A layer from `from`, as far as that is from the sidebar's side of the window, to the other side.
fn beyond(sheet: Sheet, from: Pixels) -> Div {
    let layer = div().absolute().top_0().bottom_0();
    if sheet.rail_right {
        layer.left_0().right(from)
    } else {
        layer.left(from).right_0()
    }
}

/// What parts the open sidebar from the files that it is over from `wide` on: its line, and its shadow on them. A card has a
/// line of its own.
fn edge(slim: Slim, wide: Pixels, sheet: Sheet, cx: &App) -> Div {
    let is_card = sheet.rail_is_card();
    let strip = |reach: Pixels, fill: Background| {
        let strip = div().absolute().top_0().w(reach).bg(fill);
        let strip = if is_card {
            strip.bottom(theme::card_gap(cx))
        } else {
            strip.bottom_0()
        };
        if sheet.rail_right {
            strip.right(wide)
        } else {
            strip.left(wide)
        }
    };
    let shadow = theme::elevation::cast(sheet.rail_right, cx);
    let line = (!is_card).then(|| strip(px(1.), theme::tokens(cx).stroke.into()));
    div()
        .absolute()
        .inset_0()
        .opacity(slim.open)
        .children(shadow.into_iter().map(|(reach, fill)| strip(reach, fill)))
        .children(line)
}
