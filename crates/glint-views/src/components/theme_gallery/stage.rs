//! The stage in a theme's own room: its art over all of it with its name in its letters, and before that the window as
//! it would be, larger than on any poster. Beside it can be what there is now, or the night beside the day, with a line
//! between the two that is moved.

use super::poster::halves;
use super::works::{Modes, Work};
use super::{Gallery, Room};
use crate::components::miniature::{self, Files, Look, Miniature, NAMED};
use crate::components::segments::{self, Segment};
use crate::components::style::keep::called;
use crate::kit::prelude::*;
use crate::theme::{self, Tokens};
use crate::{art, i18n, t};
use glint_model::file_types::kind_of_name;
use glint_model::num::{nearest_f32, saturating_u16};
use std::cell::Cell;
use std::rc::Rc;

/// How high the stage is on which everything is as large as it is written here, and how small it is made at the least.
const FULL: f32 = 780.;
const LEAST: f32 = 0.42;
/// How high a stage is at the least that has the name over its window, and things that stand on that.
const LOW: f32 = 360.;
/// The room at the sides of the window, and under it for what there is to choose.
const PAD: f32 = 40.;
const FOOT: f32 = 64.;
/// How high the window is for its width at the least, and at the most. It takes the room there is.
const WIDEST: f32 = 0.5;
const TALLEST: f32 = 0.8;
/// How wide it is in its own pixels, and at the least; and how small it is made before it is a narrower one.
const OF_WIDTH: f32 = 960.;
const NARROW: f32 = 720.;
const LEGIBLE: f32 = 0.6;
/// How large the folder is that stands on it, and the pages beside that, each a file of that name.
const FOLDER: f32 = 112.;
const PAGE: f32 = 62.;
const PAGES: [&str; 3] = ["a.mp3", "a.docx", "a.png"];
/// How much of its height one has under it, which it is that much lower for: it is to stand on the window.
const UNDER_FOLDER: f32 = 0.1;
const UNDER_PAGE: f32 = 0.07;
/// The room between two of them, and to the window's end.
const APART: f32 = 12.;
const INSET: f32 = 22.;
/// How far from the line the names of the two halves are, and how much of the window a half has at the least that says
/// its own.
const FROM_LINE: f32 = 12.;
const SAYS: f32 = 0.12;
/// How wide what is held of the line is, and how large the grip on it.
const HELD: Pixels = px(28.);
const GRIP: Pixels = px(30.);
/// How far a key moves it.
const STEP: f32 = 0.05;

/// Which mode of a theme that is made for both is seen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Seen {
    Light,
    /// The day beside the night.
    #[default]
    Both,
    Dark,
}

/// The line between two halves of the window.
#[derive(Default)]
pub(super) struct Line {
    /// How far along it is, from 0 to 1. In the middle until it is moved.
    at: Option<f32>,
    held: bool,
    /// Where the window was drawn that it parts.
    across: Rc<Cell<Bounds<Pixels>>>,
}

impl Line {
    fn at(&self) -> f32 {
        self.at.unwrap_or(0.5)
    }

    fn put(&mut self, at: f32) {
        self.at = Some(at.clamp(0.02, 0.98));
    }

    /// Puts it where the pointer is.
    fn put_under(&mut self, pointer: Pixels) {
        let across = self.across.get();
        let from_left = (pointer - across.left()) / across.size.width.max(px(1.));
        self.put(if i18n::is_rtl() { 1. - from_left } else { from_left });
    }
}

/// Where things are on a stage.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Plan {
    /// How many times as large as on a full one they are.
    times: f32,
    /// How far the window is from the sides, and from the top.
    side: f32,
    top: f32,
    window: Size<f32>,
    /// Whether the name is over it, and something stands on it.
    is_named: bool,
}

impl Plan {
    /// Those on one that is so large.
    fn of(all: Size<Pixels>) -> Self {
        let (wide, high) = (f32::from(all.width), f32::from(all.height));
        let times = miniature::in_steps((high / FULL).clamp(LEAST, 1.));
        let is_named = high >= LOW;
        let pad = PAD * times;
        let top = if is_named { NAMED * times } else { pad };
        let room = size((wide - pad * 2.).max(0.), (high - top - FOOT).max(0.));
        let across = room.width.min(room.height / WIDEST);
        Self {
            times,
            side: (wide - across) / 2.,
            top,
            window: size(across, room.height.min(across * TALLEST)),
            is_named,
        }
    }

    /// How wide the window is in its own pixels.
    fn of_width(&self) -> f32 {
        (self.window.width / LEGIBLE).clamp(NARROW, OF_WIDTH)
    }
}

impl Gallery {
    /// Whether `work` is seen in the dark in its room, where one mode of it is seen.
    pub(super) fn is_in_the_dark(room: &Room, work: &Work, cx: &App) -> bool {
        work.modes().dark(match room.seen {
            Seen::Light => false,
            Seen::Dark => true,
            Seen::Both => theme::is_dark(cx),
        })
    }

    /// The stage of `work`, over `all` of that.
    pub(super) fn stage(
        &mut self,
        work: &Work,
        all: Size<Pixels>,
        t: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(room) = &self.room else {
            return div().into_any_element();
        };
        let (files, came, key) = (room.files, room.came, room.key());
        let dark = Self::is_in_the_dark(room, work, cx);
        let clock = room.clock(window, cx);
        let plan = Plan::of(all);
        let Plan {
            times,
            side,
            top,
            window: Size {
                width: across,
                height: deep,
            },
            is_named,
        } = plan;

        let look = self.looks.of(work, dark, cx);
        let named = if is_named { look.clone() } else { look.nameless() };
        let ground = Miniature::new(&named)
            .files(Files::Stage {
                far: saturating_u16((side / times).round()),
            })
            .of_width(f32::from(all.width) / times)
            .round(px(0.))
            .clock(clock);
        let of_width = plan.of_width();
        let picture = |look: &Look| Miniature::new(look).files(files).of_width(of_width).clock(clock);
        let shown = match self.parted(work, &look, cx) {
            Some(([first, second], sides)) => {
                let at = self.room.as_ref().map_or(0.5, |room| room.line.at());
                div()
                    .relative()
                    .size_full()
                    .child(halves(
                        px(across),
                        at,
                        picture(&first).into_any_element(),
                        picture(&second).into_any_element(),
                    ))
                    .children(self.line(px(across), cx))
                    .children(side_names(sides, across, at, t, cx))
                    .into_any_element()
            }
            None => picture(&look).into_any_element(),
        };
        let shown = div()
            .size_full()
            .rounded(px(8. * (across / of_width).min(1.)))
            .shadow(deep_shadow(times))
            .child(shown);
        // It comes from where one goes on to.
        let from = Arrival::from(28. * came, if came == 0. { 16. } else { 0. });
        let shown = arrives(
            SharedString::from(format!("room-window-{key}")),
            shown,
            from.about(0.5, 0.5).over(theme::motion::SLOW),
        );
        let over = size(across, top);
        let things = is_named.then(|| {
            theme::wearing(look.outfit(), cx, |cx: &mut Context<Self>| {
                shelf(&key, came, over, all.width.into(), times, cx)
            })
        });
        div()
            .id("room-stage")
            .relative()
            .flex_none()
            .w(all.width)
            .h(all.height)
            .overflow_hidden()
            .bg(t.chrome)
            .child(div().absolute().inset_0().child(ground))
            .child(at_start(side).top(px(top)).w(px(across)).h(px(deep)).child(shown))
            .child(at_start(side).top_0().w(px(across)).h(px(top)).children(things))
            .child(
                at_start(side)
                    .top(px(top + deep))
                    .h(px(FOOT))
                    .flex()
                    .items_center()
                    .child(self.choices(work, t, cx)),
            )
            .into_any_element()
    }

    /// The two looks that the window of `work` has a half of each of, and what they are: how Glint is now beside
    /// `look`, or the day beside the night. `None` where all of it is in one.
    fn parted(&mut self, work: &Work, look: &Look, cx: &mut Context<Self>) -> Option<([Look; 2], [Side; 2])> {
        let room = self.room.as_ref()?;
        let is_both = work.modes() == Modes::Both && room.seen == Seen::Both;
        // The look there is now has nothing beside it.
        if room.beside && !work.is_worn() {
            let now = self.looks.now(theme::is_dark(cx), cx);
            // For translators: over the half of a picture with Glint as it looks now. The other half is in another theme.
            let sides = [(None, t!("Now")), (None, called(work.theme()))];
            return Some(([now, look.clone()], sides));
        }
        let sides = [(Some(IconName::Sun), t!("Light")), (Some(IconName::Moon), t!("Dark"))];
        is_both.then(|| ([false, true].map(|dark| self.looks.of(work, dark, cx)), sides))
    }

    /// The line, `wide` being how wide the window is that it parts.
    fn line(&self, wide: Pixels, cx: &mut Context<Self>) -> Option<AnyElement> {
        let line = &self.room.as_ref()?.line;
        let (at, held, across) = (line.at(), line.held, line.across.clone());
        let this = cx.weak_entity();
        // Every move in the window while it is held, not only those over it.
        let follows = canvas(
            move |bounds, _, _| across.set(bounds),
            move |_, (), window, _| {
                if !held {
                    return;
                }
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        let moved = |this: &mut Self, cx: &mut Context<Self>| {
                            this.with_line(cx, |line| {
                                // A button let go of outside the window never said so.
                                line.held = event.pressed_button == Some(MouseButton::Left);
                                if line.held {
                                    line.put_under(event.position.x);
                                }
                            });
                        };
                        this.update(cx, moved).ok();
                    }
                });
            },
        );
        let step = |by: f32| {
            let this = cx.weak_entity();
            move |_: Option<&_>, _: &mut Window, cx: &mut App| {
                this.update(cx, |this, cx| this.with_line(cx, |line| line.put(line.at() + by)))
                    .ok();
            }
        };
        let (more, less) = (step(STEP), step(-STEP));
        let let_go = |this: &mut Self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>| {
            this.with_line(cx, |line| line.held = false);
        };
        let ring = theme::tokens(cx).ring;
        let handle = at_start(f32::from(wide) * at - f32::from(HELD) / 2.)
            .id("room-line")
            .role(Role::Slider)
            // For translators: the line between the halves of a picture. It can be moved.
            .aria_label(t!("The line between the two"))
            .aria_numeric_value(f64::from((at * 100.).round()))
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(100.)
            .aria_numeric_value_step(f64::from(STEP * 100.))
            .on_a11y_action(AccessibleAction::Increment, more)
            .on_a11y_action(AccessibleAction::Decrement, less)
            .test_support()
            .tab_index(0)
            .top_0()
            .h_full()
            .w(HELD)
            .flex()
            .items_center()
            .justify_center()
            .cursor_col_resize()
            .rounded(px(8.))
            .focus_visible(move |line| line.bg(ring.opacity(0.3)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.with_line(cx, |line| {
                        line.held = true;
                        line.put_under(event.position.x);
                    });
                }),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(let_go))
            .on_mouse_up_out(MouseButton::Left, cx.listener(let_go))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let on = match event.keystroke.key.as_str() {
                    "right" => !i18n::is_rtl(),
                    "left" => i18n::is_rtl(),
                    _ => return,
                };
                cx.stop_propagation();
                this.with_line(cx, |line| line.put(line.at() + if on { STEP } else { -STEP }));
            }))
            .children(drawn_line(cx));
        let whole = div().absolute().inset_0();
        Some(
            whole
                .child(follows.absolute().inset_0())
                .child(handle)
                .into_any_element(),
        )
    }

    fn with_line(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Line)) {
        if let Some(room) = &mut self.room {
            change(&mut room.line);
            cx.notify();
        }
    }

    /// What there is to choose of what is seen: how the files lie, the day or the night, and what there is now beside it.
    fn choices(&self, work: &Work, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(room) = &self.room else {
            return div().into_any_element();
        };
        let this = cx.weak_entity();
        let change = |change: fn(&mut Room, Choice)| {
            let this = this.clone();
            move |choice: Choice, _: &mut Window, cx: &mut App| {
                this.update(cx, |this, cx| {
                    if let Some(room) = &mut this.room {
                        change(room, choice);
                    }
                    cx.notify();
                })
                .ok();
            }
        };
        let files = segments::segmented_small(
            "room-files",
            t!("Files"),
            &Choice::Files(room.files),
            vec![
                Segment::new(Choice::Files(Files::List), t!("List")),
                Segment::new(Choice::Files(Files::Tiles), t!("Grid")),
            ],
            change(Room::choose),
            cx,
        );
        let modes = (work.modes() == Modes::Both).then(|| {
            segments::segmented_small(
                "room-mode",
                t!("Light or dark"),
                &Choice::Seen(room.seen),
                vec![
                    Segment::new(Choice::Seen(Seen::Light), t!("Light")),
                    // For translators: the light and the dark side of a theme, both at once.
                    Segment::new(Choice::Seen(Seen::Both), t!("Both")),
                    Segment::new(Choice::Seen(Seen::Dark), t!("Dark")),
                ],
                change(Room::choose),
                cx,
            )
        });
        let beside = (!work.is_worn()).then(|| {
            // For translators: a switch. The window as it is now stands beside the one with the theme.
            Button::new("room-beside")
                .ghost()
                .xsmall()
                .icon(IconName::Columns2)
                .label(t!("Beside mine"))
                .selected(room.beside)
                .toggled(room.beside)
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(room) = &mut this.room {
                        room.beside = !room.beside;
                    }
                    cx.notify();
                }))
        });
        row_start()
            .id("room-choices")
            .role(Role::Toolbar)
            .aria_label(t!("What the picture shows"))
            .flex_none()
            .gap(px(4.))
            .p(px(4.))
            .rounded(px(9.))
            .bg(t.popover)
            .text_color(t.foreground)
            .text_size(theme::size::XS)
            .shadow(theme::elevation::floating(cx))
            .child(files)
            .children(modes)
            .children(beside)
            .into_any_element()
    }
}

/// One of the things that are chosen under the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Choice {
    Files(Files),
    Seen(Seen),
}

/// A box so far from where reading starts.
fn at_start(from: f32) -> Div {
    let at = div().absolute();
    if i18n::is_rtl() {
        at.right(px(from))
    } else {
        at.left(px(from))
    }
}

/// The line itself, and the grip in its middle.
fn drawn_line(cx: &App) -> [Div; 2] {
    let shadow = BoxShadow {
        color: black().opacity(0.35),
        offset: Point::default(),
        blur_radius: px(6.),
        spread_radius: px(0.),
        inset: false,
    };
    let line = div()
        .absolute()
        .top_0()
        .h_full()
        .w(px(2.))
        .left((HELD - px(2.)) / 2.)
        .bg(white())
        .shadow(vec![shadow]);
    let grip = div()
        .relative()
        .flex_none()
        .size(GRIP)
        .rounded_full()
        .bg(white())
        .text_color(black().opacity(0.75))
        .shadow(theme::elevation::floating(cx))
        .flex()
        .items_center()
        .justify_center()
        .child(icon(IconName::ChevronsLeftRight).size_4());
    [line, grip]
}

/// What a half of the window is, with a sign before it.
type Side = (Option<IconName>, SharedString);

/// What the two halves are, said beside the line at the window's foot, where that is so far along a window so `wide`. A
/// half that is nearly gone says nothing.
fn side_names(sides: [Side; 2], wide: f32, at: f32, t: &Tokens, cx: &App) -> Vec<AnyElement> {
    let shares = [at, 1. - at];
    let mut names = Vec::new();
    for (nth, ((sign, name), share)) in sides.into_iter().zip(shares).enumerate() {
        if share < SAYS {
            continue;
        }
        let chip = row_start()
            .flex_none()
            .h(px(24.))
            .gap(px(5.))
            .px(px(9.))
            .rounded_full()
            .bg(t.popover)
            .text_color(t.foreground)
            .text_size(theme::size::XS)
            .font_weight(FontWeight::MEDIUM)
            .shadow(theme::elevation::floating(cx))
            .children(sign.map(|sign| icon(sign).size_3p5()))
            .child(name);
        let half = px((wide * share - FROM_LINE).max(0.));
        let row = div().absolute().bottom(px(-12.)).w(half).flex();
        // It is at the line, whichever side of it that is.
        let is_left = (nth == 0) != i18n::is_rtl();
        let row = if is_left {
            row.left_0().justify_end()
        } else {
            row.right_0().justify_start()
        };
        names.push(row.child(chip).into_any_element());
    }
    names
}

/// The folder and a few pages as the theme draws them. They stand on the window, at the end of a `room` over it, each
/// settling a moment after the one before. On a stage so `wide` that has a figure there are none: they would stand in front
/// of that.
fn shelf(key: &str, came: f32, room: Size<f32>, wide: f32, times: f32, cx: &mut Context<Gallery>) -> AnyElement {
    let pages = miniature::pages_on_shelf(room.width / times);
    let Some(pages) = pages.filter(|_| miniature::figure_on_stage(wide / times, cx).is_none()) else {
        return div().into_any_element();
    };
    let arrival = |nth: usize, thing: Div, across: f32, under: f32| {
        let slowly = theme::motion::SLOW + std::time::Duration::from_millis(70) * u32::try_from(nth).unwrap_or(0);
        arrives(
            SharedString::from(format!("room-shelf-{key}-{nth}")),
            div()
                .relative()
                .top(px(across * under))
                .flex_none()
                .size(px(across))
                .child(thing),
            Arrival::from(30. * came, -14.).over(slowly),
        )
    };
    let page = PAGE * times;
    let mut things = Vec::new();
    for (nth, name) in PAGES.iter().skip(PAGES.len().saturating_sub(pages)).enumerate() {
        let drawn = art::kind(kind_of_name(name), px(page), cx);
        things.push(arrival(nth, drawn, page, UNDER_PAGE));
    }
    let folder = FOLDER * times;
    let drawn = art::folder(px(folder), theme::folder_tone(cx), None, cx);
    things.push(arrival(pages, drawn, folder, UNDER_FOLDER));
    row_start()
        .size_full()
        .items_end()
        .gap(px(APART * times))
        .pe(INSET * times / 4.)
        .child(div().flex_1())
        .children(things)
        .into_any_element()
}

/// The shadow of the window on the stage, `times` as large as on a full one.
fn deep_shadow(times: f32) -> Vec<BoxShadow> {
    let one = |dark: f32, down: f32, soft: f32, spread: f32| BoxShadow {
        color: black().opacity(dark),
        offset: point(px(0.), px(down * times)),
        blur_radius: px(soft * times),
        spread_radius: px(spread * times),
        inset: false,
    };
    vec![one(0.22, 28., 60., -8.), one(0.16, 6., 18., -2.)]
}

/// For how long, in seconds, something has gone on that `began` then.
pub(super) fn seconds(since: std::time::Duration) -> f32 {
    nearest_f32(u64::try_from(since.as_millis()).unwrap_or(u64::MAX)) / 1000.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_takes_the_room_there_is_on_a_stage() {
        for (wide, high) in [
            (1148., 884.),
            (648., 652.),
            (2224., 952.),
            (744., 300.),
            (520., 240.),
            (300., 900.),
        ] {
            let plan = Plan::of(size(px(wide), px(high)));
            let Size { width, height } = plan.window;
            assert!(
                plan.side >= 0. && plan.side.mul_add(2., width) <= wide + 0.01,
                "{wide} by {high}: {plan:?}"
            );
            assert!(plan.top + height + FOOT <= high + 0.01, "{wide} by {high}: {plan:?}");
            let shape = height / width;
            assert!(
                (WIDEST - 0.001..=TALLEST + 0.001).contains(&shape),
                "{wide} by {high}: {plan:?}"
            );
            // It has all of one way or the other.
            let fills = plan.side <= PAD || (plan.top + height + FOOT - high).abs() < 0.01;
            assert!(fills, "{wide} by {high}: {plan:?}");
            assert_eq!(plan.is_named, high >= LOW);
        }
        // There may be no room at all while a window is made smaller.
        let none = Plan::of(size(px(0.), px(0.))).window;
        assert_eq!((none.width, none.height), (0., 0.));
    }
}
