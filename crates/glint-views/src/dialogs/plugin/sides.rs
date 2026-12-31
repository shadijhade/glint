//! The two sides of the dialog that a page is in. Dragging either makes the dialog wider or narrower, for a table or a long text
//! that can do with more room or less, and a double click on it has it as wide as it is by itself. It stays so for the command
//! that it is of, also the next time Glint runs.

use super::page::PageDialog;
use crate::components::menus::tooltip_under;
use crate::dialogs::Live as _;
use crate::kit::prelude::*;
use crate::{persistence, t, theme};
use glint_model::store::AppState;

/// How narrow a dialog can be made: a page's buttons and boxes have room.
const NARROWEST: Pixels = px(400.);

/// How much of the window stays free on each side of a dialog, as its layer has it, which holds the handles.
const FREE: Pixels = px(16.);

/// How much of a side can be taken hold of, beside the dialog and in it. What is in the dialog begins with a scroll bar.
const BESIDE: Pixels = px(12.);
const INSIDE: Pixels = px(3.);

/// The handle on the edge of each side that shows that it can be dragged, and the bar in it.
const HANDLE: Size<Pixels> = size(px(12.), px(36.));
const BAR: Size<Pixels> = size(px(2.), px(14.));

/// A side of a dialog, on the screen.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

/// The side that is held, where the press was, and how wide the dialog was then.
#[derive(Clone, Copy)]
struct Held {
    side: Side,
    from: Pixels,
    width: Pixels,
}

/// How wide a dialog was made, and the side that is held.
#[derive(Default)]
pub(super) struct Sides {
    own: Option<Pixels>,
    held: Option<Held>,
}

impl Sides {
    /// The sides of the dialog of the command that is known as `key`, which was made as wide as that before.
    pub(super) fn of(key: Option<&str>, cx: &App) -> Self {
        let kept = key.and_then(|key| persistence::app(cx)?.plugin_widths.get(key).copied());
        Self {
            own: kept.map(px),
            held: None,
        }
    }

    /// How wide the dialog was made, if it was.
    pub(super) fn own(&self) -> Option<Pixels> {
        self.own.map(|own| own.max(NARROWEST))
    }
}

/// What the width of the dialog is known by that comes from the command `label` of the plugin in the folder called `plugin`. No
/// folder has a slash in its name.
pub(super) fn key(plugin: &str, label: &str) -> String {
    format!("{plugin}/{label}")
}

impl PageDialog {
    /// Both sides, over the dialog.
    pub(super) fn sides(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        Vec::from([Side::Left, Side::Right].map(|side| self.side(side, cx).into_any_element()))
    }

    fn side(&self, side: Side, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme::tokens(cx);
        let is_held = self.sides.held.is_some_and(|held| held.side == side);
        let is_right = side == Side::Right;
        let id = if is_right { "dialog-right" } else { "dialog-left" };
        let (still, under) = (t.muted_foreground, t.foreground);
        let bar = div()
            .w(BAR.width)
            .h(BAR.height)
            .rounded_full()
            .bg(if is_held { t.primary } else { still })
            .when(!is_held, |bar| bar.group_hover(id, |bar| bar.bg(under)));
        // Of what the dialog is made of, as an ear of it, so that it is seen over whatever lies behind.
        let handle = div()
            .absolute()
            .map(|handle| if is_right { handle.left_0() } else { handle.right_0() })
            .w(HANDLE.width)
            .h(HANDLE.height)
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .border_color(if is_held { t.primary } else { t.border })
            .bg(t.background)
            .when(!is_held, |handle| {
                handle.group_hover(id, |handle| handle.border_color(still))
            })
            .child(bar);
        div()
            .id(id)
            .group(id)
            .role(Role::Splitter)
            .aria_label(t!("Width of the dialog"))
            .aria_description(t!("Drag to resize · Double-click to reset"))
            .tooltip(|window, cx| tooltip_under(t!("Drag to resize · Double-click to reset"), window, cx))
            .test_support()
            .absolute()
            .top_0()
            .bottom_0()
            .w(BESIDE + INSIDE)
            .map(|side| {
                if is_right {
                    side.right(-BESIDE)
                } else {
                    side.left(-BESIDE)
                }
            })
            .flex()
            .items_center()
            .occlude()
            .cursor_col_resize()
            .child(handle)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |dialog, event: &MouseDownEvent, window, cx| {
                    // Nothing in the dialog loses the keyboard, and the dialog doesn't close as after a press beside it.
                    window.prevent_default();
                    cx.stop_propagation();
                    if window.clicks_on(id, event.click_count) >= 2 {
                        dialog.sides = Sides::default();
                        dialog.keeps_width(cx);
                    } else {
                        let (from, width) = (event.position.x, dialog.width_in(window, cx));
                        dialog.sides.held = Some(Held { side, from, width });
                    }
                    cx.notify();
                }),
            )
            .on_drag(side, |_, _, _, cx| cx.new(|_| Empty))
            .on_drag_move(cx.listener(move |dialog, event: &DragMoveEvent<Side>, window, cx| {
                dialog.is_dragged(side, event.event.position.x, window, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |dialog, _, _, cx| dialog.is_let_go(side, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |dialog, _, _, cx| dialog.is_let_go(side, cx)),
            )
    }

    /// The pointer is at `to` with this `side` held. The dialog stays in the middle of the window: for its side to be under the
    /// pointer, it gets wider by twice as much as the pointer went.
    fn is_dragged(&mut self, side: Side, to: Pixels, window: &Window, cx: &mut Context<Self>) {
        let Some(held) = self.sides.held.filter(|held| held.side == side) else {
            return;
        };
        let wider = match side {
            Side::Left => held.from - to,
            Side::Right => to - held.from,
        };
        let most = window.viewport_size().width - FREE * 2.;
        let wanted = (held.width + wider * 2.).round().min(most).max(NARROWEST);
        if self.sides.own != Some(wanted) {
            self.sides.own = Some(wanted);
            cx.notify();
        }
    }

    /// The button went up. The width it was dragged to is kept.
    fn is_let_go(&mut self, side: Side, cx: &mut Context<Self>) {
        if self.sides.held.is_none_or(|held| held.side != side) {
            return;
        }
        self.sides.held = None;
        self.keeps_width(cx);
        cx.notify();
    }

    /// Keeps how wide the dialog was made for its command, or that it wasn't.
    fn keeps_width(&self, cx: &mut Context<Self>) {
        let Some(key) = self.key(cx) else {
            return;
        };
        let own = self.sides.own.map(f32::from);
        if persistence::app(cx).is_some_and(|app| app.plugin_widths.get(&key).copied() != own) {
            persistence::update_app(cx, move |app: &mut AppState| {
                match own {
                    Some(own) => app.plugin_widths.insert(key, own),
                    None => app.plugin_widths.remove(&key),
                };
            });
        }
    }

    /// How wide the dialog is in `window`, which can be too narrow for it.
    fn width_in(&self, window: &Window, cx: &App) -> Pixels {
        let most = (window.viewport_size().width - FREE * 2.).max(px(0.));
        self.width(cx).min(most)
    }
}
