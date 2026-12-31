//! Where the toolbar is, changed on the toolbar itself: a grip at its top edge that carries it to another edge or side,
//! and the menu of a right click, with everything Settings → Layout says of it.
//!
//! The grip is there while the pointer is over the toolbar and takes no room from the buttons. While it is held the
//! toolbar goes to whichever of its places is nearest to the pointer, so what is seen is where it will stay.

use super::menus::{self, Pick};
use super::{CommandBar, ISLAND_EDGE};
use crate::kit::prelude::*;
use crate::{i18n, state, t, theme};
use glint_model::style::{Bar, BarAlign, BarEdge, BarWords};
use std::cell::Cell;
use std::rc::Rc;

/// How large the grip is, and how large what takes the pointer around it is.
const GRIP: (Pixels, Pixels) = (px(28.), px(3.));
const GRIP_AREA: (Pixels, Pixels) = (px(64.), px(6.));
/// The name the grip shows itself by, with the pointer over the toolbar.
const GROUP: &str = "command-bar";

/// The grip's state.
#[derive(Default)]
pub(super) struct Grip {
    /// The pointer holds it.
    held: bool,
    /// Where the dock was drawn last.
    dock: Rc<Cell<Bounds<Pixels>>>,
}

/// The place nearest to the pointer at `at`: the half of the window it is in, and of the toolbar's three places along
/// the `dock` the one whose middle is nearest, where the toolbar is `wide`. Of two as near, `now` stays.
fn nearest(at: Point<Pixels>, dock: Bounds<Pixels>, wide: Pixels, tall: Pixels, now: BarAlign) -> (BarEdge, BarAlign) {
    let edge = if at.y < tall / 2. {
        BarEdge::Top
    } else {
        BarEdge::Bottom
    };
    let along = if i18n::is_rtl() {
        dock.right() - at.x
    } else {
        at.x - dock.left()
    };
    let half = wide / 2. + ISLAND_EDGE;
    let far = |align: BarAlign| {
        let middle = match align {
            BarAlign::Start => half,
            BarAlign::Center => dock.size.width / 2.,
            BarAlign::End => dock.size.width - half,
        };
        (along - middle).abs()
    };
    let align = BarAlign::ALL.iter().copied().fold(
        now,
        |best, align| if far(align) + px(1.) < far(best) { align } else { best },
    );
    (edge, align)
}

/// Changes the toolbar's settings.
pub(super) fn change(cx: &mut App, change: impl FnOnce(&mut Bar)) {
    state::update(cx, |s| change(&mut s.style.bar));
}

impl CommandBar {
    fn grab(&mut self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The keyboard stays where it is.
        window.prevent_default();
        cx.stop_propagation();
        self.grip.held = true;
        cx.notify();
    }

    fn carried(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        // A button let go outside the window never said so.
        if event.pressed_button != Some(MouseButton::Left) {
            self.let_go(cx);
            return;
        }
        let wide = px(self.measured.island.get());
        let tall = window.viewport_size().height;
        let (edge, align) = nearest(event.position, self.grip.dock.get(), wide, tall, self.style.align);
        if (edge, align) != (self.style.edge, self.style.align) {
            change(cx, |bar| (bar.edge, bar.align) = (edge, align));
        }
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        if self.grip.held {
            self.grip.held = false;
            cx.notify();
        }
    }

    /// Whether the toolbar is being carried.
    pub(super) const fn is_carried(&self) -> bool {
        self.grip.held
    }

    /// Notes where the dock is, and follows the pointer while it holds the grip: every move in the window, not only those
    /// over the toolbar, which goes away from under it.
    pub(super) fn grip_probe(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (dock, held) = (self.grip.dock.clone(), self.grip.held);
        let this = cx.weak_entity();
        canvas(
            move |bounds, _, _| dock.set(bounds),
            move |_, (), window, _| {
                if !held {
                    return;
                }
                let bar = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble {
                        this.update(cx, |bar, cx| bar.carried(event, window, cx)).ok();
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        bar.update(cx, Self::let_go).ok();
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }

    /// The grip, over the middle of the toolbar's top edge.
    pub(super) fn grip(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let held = self.grip.held;
        let pill = div()
            .w(GRIP.0)
            .h(GRIP.1)
            .rounded_full()
            .bg(if held { t.primary } else { t.foreground.opacity(0.35) })
            .when(!held, |pill| {
                pill.opacity(0.).group_hover(GROUP, |pill| pill.opacity(1.))
            });
        let area = div()
            .id("command-bar-grip")
            .test_support()
            .flex()
            .justify_center()
            .pt(px(1.))
            .w(GRIP_AREA.0)
            .h(GRIP_AREA.1)
            .map(|area| {
                if held {
                    area.cursor_grabbing()
                } else {
                    area.cursor_grab()
                }
            })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::grab))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.let_go(cx)))
            .child(pill);
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(area)
    }

    /// `island` with what a right click on it opens, and by the name its grip shows itself by.
    pub(super) fn with_place_menu<E: InteractiveElement>(island: E, cx: &mut Context<Self>) -> E {
        island.group(GROUP).on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.show_place_menu(event.position, window, cx);
            }),
        )
    }

    fn show_place_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        const BY: &str = "place";
        let at = Bounds::new(at, size(px(0.), px(0.)));
        self.anchors.borrow_mut().insert(BY, at);
        let settings = state::settings(cx);
        let nodes = menus::place_menu(settings.style.bar, settings.title_bar.one_row);
        self.open_menu(BY, nodes, t!("Toolbar"), window, cx);
    }

    /// Does what a row of that menu says.
    pub(super) fn pick_place(pick: &Pick, window: &mut Window, cx: &mut App) {
        match *pick {
            // There, and no longer beside the address.
            Pick::BarEdge(edge) => state::update(cx, |s| {
                s.style.bar.edge = edge;
                s.title_bar.one_row = false;
            }),
            Pick::BarBeside => state::update(cx, |s| s.title_bar.one_row = !s.title_bar.one_row),
            Pick::BarAlign(align) => change(cx, |bar| bar.align = align),
            Pick::BarPart(part) => change(cx, |bar| bar.hides = bar.hides.with(part, !bar.hides.has(part))),
            Pick::BarShape(shape) => change(cx, |bar| bar.shape = shape),
            Pick::BarFill(fill) => change(cx, |bar| bar.fill = fill),
            Pick::BarIcons => change(cx, |bar| {
                bar.words = match bar.words {
                    BarWords::Auto => BarWords::Icons,
                    BarWords::Icons => BarWords::Auto,
                };
            }),
            Pick::BarSettings => {
                crate::components::settings::open_at(window, cx, Some("toolbar"));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    /// A dock 1000 px wide at the foot of a window 800 px high, with a toolbar of 400 px.
    fn at(x: f32, y: f32, now: BarAlign) -> (BarEdge, BarAlign) {
        let dock = Bounds::new(point(px(200.), px(748.)), size(px(1000.), px(52.)));
        nearest(point(px(x), px(y)), dock, px(400.), px(800.), now)
    }

    #[test]
    fn the_toolbar_goes_to_the_place_nearest_to_the_pointer() {
        let _guard = testing::lock();
        // Its middle is at 208, 500 or 792 px of the dock.
        assert_eq!(at(410., 760., BarAlign::Center), (BarEdge::Bottom, BarAlign::Start));
        assert_eq!(at(700., 100., BarAlign::Start), (BarEdge::Top, BarAlign::Center));
        assert_eq!(at(1190., 399., BarAlign::Center), (BarEdge::Top, BarAlign::End));
        // Between two it stays.
        assert_eq!(at(554., 760., BarAlign::Start).1, BarAlign::Start);
        assert_eq!(at(554., 760., BarAlign::Center).1, BarAlign::Center);
        testing::set_rtl(true);
        let mirrored = at(410., 760., BarAlign::Center).1;
        testing::set_rtl(false);
        assert_eq!(mirrored, BarAlign::End, "the left is where a line ends");
    }

    #[test]
    fn a_toolbar_as_wide_as_its_dock_stays_where_it_is() {
        let _guard = testing::lock();
        let dock = Bounds::new(point(px(0.), px(748.)), size(px(600.), px(52.)));
        for now in BarAlign::ALL.iter().copied() {
            let to = nearest(point(px(590.), px(760.)), dock, px(584.), px(800.), now);
            assert_eq!(to, (BarEdge::Bottom, now));
        }
    }
}
