//! A level from nothing to all of something, as Settings draws it: a track filled from the start edge up to a
//! thumb, with the percent beside it.
//!
//! A press on the track puts the level there and a drag moves it, also once the pointer has left the track. With
//! the keyboard on it the arrows step it by one percent (up is more, as is the arrow towards the end edge), Page
//! Up and Page Down by ten, and Home and End take it to its ends. It reads its setting each time it is drawn and writes through `state::update`, as every control of
//! Settings does, so a level set from elsewhere (a preset, a reset) shows at once.

use super::widgets;
use crate::components::preview::player::engine::across;
use crate::kit::prelude::*;
use crate::{i18n, state, t, theme};
use glint_model::num::saturating_u8;
use glint_model::store::Settings;
use glint_model::wallpaper::Percent;
use std::cell::Cell;
use std::rc::Rc;

/// How far Page Up and Page Down move a level, in percent.
const PAGE: i16 = 10;

/// Puts a level in the settings.
type Put = Rc<dyn Fn(&mut Settings, Percent)>;

/// A level and the setting it is.
pub(crate) struct Level {
    /// Its element's name, after `settings-level-`.
    slot: &'static str,
    /// What it is called for a screen reader: its row's label.
    name: fn() -> SharedString,
    get: Rc<dyn Fn(&Settings) -> Percent>,
    set: Put,
    /// What is said of a percent of it.
    says: fn(Percent) -> SharedString,
    /// What a key moves it by, in percent. It stands at whole ones of these alone.
    step: u8,
    focus: FocusHandle,
    /// Where the track was drawn last.
    track: Rc<Cell<Bounds<Pixels>>>,
    /// The pointer holds the thumb.
    held: bool,
}

impl Level {
    pub(crate) fn new(
        slot: &'static str,
        name: fn() -> SharedString,
        get: impl Fn(&Settings) -> Percent + 'static,
        set: impl Fn(&mut Settings, Percent) + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            slot,
            name,
            get: Rc::new(get),
            set: Rc::new(set),
            says: |percent| t!("{n}%", n = percent.get()),
            step: 1,
            focus: cx.focus_handle().tab_stop(true),
            track: Rc::new(Cell::new(Bounds::default())),
            held: false,
        }
    }

    /// This, with what `says` makes of a percent beside it.
    pub(crate) fn saying(mut self, says: fn(Percent) -> SharedString) -> Self {
        self.says = says;
        self
    }

    /// This, in steps of `percent` and nowhere between them.
    pub(crate) fn in_steps(mut self, percent: u8) -> Self {
        self.step = percent.max(1);
        self
    }

    /// What it is called: its row's label too.
    pub(crate) fn name(&self) -> SharedString {
        (self.name)()
    }

    fn at(&self, cx: &App) -> Percent {
        (self.get)(state::settings(cx))
    }

    fn put(&self, percent: Percent, cx: &mut App) {
        if self.at(cx) != percent {
            let set = self.set.clone();
            state::update(cx, |settings| set(settings, percent));
        }
    }

    /// Puts the level where the pointer at `x` is on the track.
    fn put_at(&self, x: Pixels, cx: &mut App) {
        let track = self.track.get();
        let share = across(
            f32::from(x),
            f32::from(track.origin.x),
            f32::from(track.size.width),
            i18n::is_rtl(),
        );
        let step = f64::from(self.step);
        self.put(Percent::new(saturating_u8((share * 100. / step).round() * step)), cx);
    }

    /// Moves the level by `by` percent, as far as it goes.
    fn step(&self, by: i16, cx: &mut App) {
        let to = (i16::from(self.at(cx).get()) + by).clamp(0, 100);
        self.put(Percent::new(u8::try_from(to).unwrap_or_default()), cx);
    }

    fn grab(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.held = true;
        self.put_at(event.position.x, cx);
        cx.notify();
    }

    fn dragged(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        // A button let go outside the window never said so.
        if event.pressed_button == Some(MouseButton::Left) {
            self.put_at(event.position.x, cx);
        } else {
            self.let_go(cx);
        }
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        if self.held {
            self.held = false;
            cx.notify();
        }
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let (more, less) = if i18n::is_rtl() {
            ("left", "right")
        } else {
            ("right", "left")
        };
        let step = i16::from(self.step);
        let by = match event.keystroke.key.as_str() {
            key if key == more => step,
            key if key == less => -step,
            "up" => step,
            "down" => -step,
            "pageup" => PAGE,
            "pagedown" => -PAGE,
            "home" => -100,
            "end" => 100,
            _ => return,
        };
        self.step(by, cx);
        // The page behind scrolls on some of these keys.
        cx.stop_propagation();
    }

    /// What tells the track where it is drawn, and follows the pointer while it holds the thumb: every move in the
    /// window, not only those over the track.
    fn probe(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (track, held) = (self.track.clone(), self.held);
        let this = cx.weak_entity();
        canvas(
            move |bounds, _, _| track.set(bounds),
            move |_, (), window, _| {
                if !held {
                    return;
                }
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        this.update(cx, |level, cx| level.dragged(event, cx)).ok();
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }
}

impl Render for Level {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let at = self.at(cx);
        let share = at.share();
        let said = (self.says)(at);
        // A screen reader's "more" and "less".
        let stepper = |by: i16| {
            let this = cx.weak_entity();
            move |_: Option<&_>, _: &mut Window, cx: &mut App| {
                this.update(cx, |level, cx| level.step(by, cx)).ok();
            }
        };
        let step = i16::from(self.step);
        let (more, less) = (stepper(step), stepper(-step));
        let by_keyboard = self.focus.is_focused(window) && window.last_input_was_keyboard();
        let filled = div()
            .absolute()
            .top(space(2.25))
            .h(space(1.5))
            .w(relative(share))
            .rounded_full()
            .bg(t.primary);
        let thumb = div()
            .absolute()
            .top(space(1.))
            .size(space(4.))
            .rounded_full()
            .bg(t.primary)
            .border_2()
            .border_color(if by_keyboard { t.ring } else { t.background })
            .shadow(theme::elevation::raised(cx));
        let (filled, thumb) = if i18n::is_rtl() {
            (filled.right_0(), thumb.right(relative(share)).mr(space(-2.)))
        } else {
            (filled.left_0(), thumb.left(relative(share)).ml(space(-2.)))
        };
        let track = div()
            .relative()
            .size_full()
            .child(self.probe(cx))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(space(2.25))
                    .h(space(1.5))
                    .rounded_full()
                    .bg(t.foreground.opacity(0.12)),
            )
            .child(filled)
            .child(thumb);
        row_start()
            .flex_none()
            .gap(space(2.))
            .items_center()
            .child(
                div()
                    .id(widgets::id(&["settings-level", self.slot]))
                    .role(Role::Slider)
                    .aria_label(self.name())
                    .aria_value(said.clone())
                    .aria_numeric_value(f64::from(at.get()))
                    .aria_min_numeric_value(0.)
                    .aria_max_numeric_value(100.)
                    .aria_numeric_value_step(f64::from(self.step))
                    .on_a11y_action(AccessibleAction::Increment, more)
                    .on_a11y_action(AccessibleAction::Decrement, less)
                    .test_support()
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(Self::key))
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::grab))
                    // Where the button is let go doesn't matter, and a press let go at once is over before a frame
                    // has drawn the thumb as held.
                    .on_mouse_up(MouseButton::Left, cx.listener(|level, _, _, cx| level.let_go(cx)))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|level, _, _, cx| level.let_go(cx)))
                    .flex_none()
                    .w(space(40.))
                    .h(space(6.))
                    // Half a thumb at each end, so the thumb stays inside at nothing and at all.
                    .px(space(2.))
                    .cursor_pointer()
                    .child(track),
            )
            .child(
                div()
                    .flex_none()
                    .w(space(10.))
                    .text_end()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(said),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Fake, click, go_to, open_settings, settings};
    use super::*;
    use crate::testing;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Modifiers, TestAppContext, VisualTestContext};
    use std::sync::Arc;

    /// Where the level `slot` is drawn.
    fn drawn(visual: &mut VisualTestContext, slot: &str) -> Bounds<Pixels> {
        let id = SharedString::from(format!("settings-level-{slot}"));
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.find(id).bounds()
        })
    }

    #[gpui_kit::test]
    fn a_press_puts_the_level_there_a_drag_moves_it_and_the_keys_step_it(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
        go_to(&mut visual, "wallpaper");
        click(&mut visual, "settings-level-dim");
        // A press on its middle: half.
        assert_eq!(settings(&mut visual).wallpaper.look.dim.get(), 50);
        // Dragged to its end and past it, with the button down: all, and no more.
        let level = drawn(&mut visual, "dim");
        let (start, end) = (level.center(), point(level.right() + px(80.), level.top() - px(40.)));
        visual.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
        visual.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::default());
        assert_eq!(settings(&mut visual).wallpaper.look.dim.get(), 100);
        visual.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
        // Let go, the pointer moves it no more.
        visual.simulate_mouse_move(start, None, Modifiers::default());
        assert_eq!(settings(&mut visual).wallpaper.look.dim.get(), 100);
        // The press left the keyboard on it.
        for (keys, at) in [
            ("left", 99),
            ("pagedown", 89),
            ("right", 90),
            ("home", 0),
            ("left", 0),
            ("pageup", 10),
            ("up", 11),
            ("down", 10),
            ("end", 100),
        ] {
            visual.simulate_keystrokes(keys);
            assert_eq!(settings(&mut visual).wallpaper.look.dim.get(), at, "after {keys}");
        }
    }

    #[gpui_kit::test]
    fn a_level_says_what_it_is_and_shows_a_setting_changed_elsewhere(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
        go_to(&mut visual, "wallpaper");
        let read = |visual: &mut VisualTestContext| {
            visual.update(|window, cx| {
                window.render_frame(cx);
                let level = window.find("settings-level-opacity");
                let said = |text: Option<&str>| text.map(str::to_string);
                (level.role(), said(level.label()), said(level.value()))
            })
        };
        assert_eq!(
            read(&mut visual),
            (Some(Role::Slider), Some("Opacity".into()), Some("100%".into()))
        );
        visual.update(|_, cx| state::update(cx, |settings| settings.wallpaper.look.opacity = Percent::new(35)));
        assert_eq!(read(&mut visual).2.as_deref(), Some("35%"));
    }

    #[gpui_kit::test]
    fn in_arabic_a_level_fills_from_the_right(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
        testing::set_rtl(true);
        go_to(&mut visual, "wallpaper");
        // Into view, by a press on its middle.
        click(&mut visual, "settings-level-dim");
        let level = drawn(&mut visual, "dim");
        // A quarter of the way from its right edge.
        let at = point(level.right() - level.size.width / 4., level.center().y);
        visual.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        visual.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        let dim = settings(&mut visual).wallpaper.look.dim.get();
        assert!((20..=30).contains(&dim), "{dim}");
        visual.simulate_keystrokes("left");
        let stepped = settings(&mut visual).wallpaper.look.dim.get();
        testing::set_rtl(false);
        assert_eq!(stepped, dim + 1);
    }
}
