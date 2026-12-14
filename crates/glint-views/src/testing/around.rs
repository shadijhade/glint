//! What a view leaves of the mouse wheel to the area around it.

use super::open_window;
use crate::kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{ElementId, InputEvent as _, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext};

/// A view, in an element that counts the turns of the wheel it leaves to it.
pub struct Around<V> {
    view: Entity<V>,
    heard: usize,
}

impl<V: Render> Render for Around<V> {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("around")
            .size_full()
            .on_scroll(cx.listener(|this, _: &ScrollEvent, _, _| this.heard += 1))
            .child(self.view.clone())
    }
}

impl<V: Render> Around<V> {
    /// Opens the view `build` makes in a window of its own, with the element around it.
    pub fn open(
        cx: &mut TestAppContext,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
    ) -> (VisualTestContext, Entity<V>, Entity<Self>) {
        let (visual, around) = open_window(cx, |window, cx| {
            let view = build(window, cx);
            cx.new(|_| Around { view, heard: 0 })
        });
        let view = around.read_with(&visual, |around, _| around.view.clone());
        (visual, view, around)
    }
}

/// Turns the wheel `notches` up (below zero, down) over the middle of the element `id`. Returns whether the view left
/// the turn to the element around it.
pub fn turn_wheel<V: Render>(
    visual: &mut VisualTestContext,
    around: &Entity<Around<V>>,
    id: impl Into<ElementId>,
    notches: f32,
    modifiers: Modifiers,
) -> bool {
    let before = around.read_with(visual, |around, _| around.heard);
    visual.update(|window, cx| {
        window.render_frame(cx);
        let event = ScrollEvent {
            position: window.find(id).bounds().center(),
            delta: ScrollDelta::Lines(point(0., notches * 3.)),
            modifiers,
            ..ScrollEvent::default()
        };
        window.dispatch_event(event.to_platform_input(), cx);
    });
    around.read_with(visual, |around, _| around.heard) > before
}
