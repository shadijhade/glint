//! What else there is to choose about a sticker: how fast and how far it moves and what it hangs from, the pictures that it
//! shows one after another, how far it goes along with the files and with the pointer, and in which mode it is there. Of a
//! few that are chosen together, how they are put next to each other.

use super::window::frame_of;
use super::{For, Stick, all, change, level_row, picture, spots};
use crate::components::settings::level::Level;
use crate::components::settings::widgets::{self, stacked_row};
use crate::kit::prelude::*;
use crate::{art, i18n, state, t, theme};
use glint_model::num::saturating_u8;
use glint_model::store::Settings;
use glint_model::style::craft::snap::{Align, Frame};
use glint_model::style::{Frames, ModeFilter, Motif, Moves, Sticker, Stickers};
use glint_model::wallpaper::Percent;

/// How many pictures a second one shows that is given its first one more.
const USUAL_PACE: u8 = 2;
/// The paces there are to choose from, in pictures a second.
const PACES: [u8; 6] = [1, 2, 4, 8, 12, Sticker::FASTEST];
/// How large a picture is in the strip of those that are shown one after another.
const PICTURE: f32 = 12.;

/// The sliders of a sticker that not every one needs.
#[derive(Clone)]
pub(super) struct MoreLevels {
    /// How fast and how far it moves.
    moves: [Entity<Level>; 2],
    /// How far it goes with the files, across and down, and with the pointer.
    along: [Entity<Level>; 4],
}

/// What share of the way `percent` is: half of it is none, and what is less goes the other way.
fn share_at(percent: Percent) -> i8 {
    i8::try_from((i16::from(percent.get()) - 50) * 2).unwrap_or_default()
}

/// Which percent of it `share` is.
fn percent_of(share: i8) -> Percent {
    Percent::new(saturating_u8((f32::from(share) / 2.).round() + 50.))
}

/// Has `sticker` show `motif` after all that it shows. One that showed one alone begins to change.
pub(super) fn add_frame(sticker: &mut Sticker, motif: Motif) {
    sticker.frames = sticker.frames.iter().cloned().chain([motif]).collect();
    if sticker.fps == 0 {
        sticker.fps = USUAL_PACE;
    }
}

/// `sticker` no longer shows the picture that is `nth` after its first.
fn take_frame(sticker: &mut Sticker, nth: usize) {
    let kept = sticker.frames.iter().enumerate().filter(|(at, _)| *at != nth);
    sticker.frames = kept.map(|(_, motif)| motif.clone()).collect();
}

impl MoreLevels {
    /// Those of sticker `nth`.
    pub(super) fn of(nth: usize, cx: &mut Context<Stick>) -> Self {
        let part = |slot: &'static str,
                    name: fn() -> SharedString,
                    get: fn(&Sticker) -> Percent,
                    set: fn(&mut Sticker, Percent),
                    says: fn(Percent) -> SharedString,
                    cx: &mut Context<Stick>| {
            let of = move |s: &Settings| s.style.stickers.get(nth).map_or(Sticker::USUAL, get);
            let put = move |s: &mut Settings, to: Percent| change(s, nth, |sticker| set(sticker, to));
            cx.new(|cx| Level::new(slot, name, of, put, cx).saying(says))
        };
        // Half of it is as fast and as far as one goes that doesn't say.
        let times: fn(Percent) -> SharedString = |percent| t!("{n}%", n = u16::from(percent.get()) * 2);
        let share: fn(Percent) -> SharedString = |percent| t!("{n}%", n = share_at(percent));
        let speed = part(
            "sticker-speed",
            || t!("Speed"),
            |sticker| sticker.speed,
            |sticker, to| sticker.speed = to,
            times,
            cx,
        );
        let reach = part(
            "sticker-reach",
            || t!("How far"),
            |sticker| sticker.reach,
            |sticker, to| sticker.reach = to,
            times,
            cx,
        );
        let scroll_x = part(
            "sticker-scroll-x",
            // For translators: the name of a slider: how far a sticker goes along to the side while the files are scrolled
            // to the side.
            || t!("With the files, to the side"),
            |sticker| percent_of(sticker.parallax.scroll_x),
            |sticker, to| sticker.parallax.scroll_x = share_at(to),
            share,
            cx,
        );
        let scroll_y = part(
            "sticker-scroll-y",
            // For translators: the name of a slider: how far a sticker goes along up and down while the files are scrolled.
            || t!("With the files, up and down"),
            |sticker| percent_of(sticker.parallax.scroll_y),
            |sticker, to| sticker.parallax.scroll_y = share_at(to),
            share,
            cx,
        );
        let pointer_x = part(
            "sticker-pointer-x",
            // For translators: the name of a slider: how far a sticker goes along to the side with the mouse pointer.
            || t!("With the pointer, to the side"),
            |sticker| percent_of(sticker.parallax.pointer_x),
            |sticker, to| sticker.parallax.pointer_x = share_at(to),
            share,
            cx,
        );
        let pointer_y = part(
            "sticker-pointer-y",
            // For translators: the name of a slider: how far a sticker goes along up and down with the mouse pointer.
            || t!("With the pointer, up and down"),
            |sticker| percent_of(sticker.parallax.pointer_y),
            |sticker, to| sticker.parallax.pointer_y = share_at(to),
            share,
            cx,
        );
        Self {
            moves: [speed, reach],
            along: [scroll_x, scroll_y, pointer_x, pointer_y],
        }
    }

    /// How sticker `nth` moves, and what there is to choose about that.
    pub(super) fn moves(
        &self,
        nth: usize,
        sticker: &Sticker,
        t: &theme::Tokens,
        cx: &mut Context<Stick>,
    ) -> Vec<AnyElement> {
        let kinds = Moves::ALL.iter().map(|moves| (*moves, i18n::translate(moves.name())));
        let kinds = widgets::segmented(
            "sticker-moves",
            t!("Motion"),
            &sticker.moves,
            kinds.collect(),
            move |moves, _, cx| state::update(cx, |s| change(s, nth, |sticker| sticker.moves = moves)),
            cx,
        );
        let mut rows = vec![stacked_row(t!("Motion"), None, kinds, t)];
        let [speed, reach] = &self.moves;
        if sticker.moves != Moves::Still {
            rows.push(level_row(speed, t, cx));
        }
        // What passes by goes all the way.
        if !matches!(sticker.moves, Moves::Still | Moves::Passes) {
            rows.push(level_row(reach, t, cx));
        }
        if sticker.moves == Moves::Swings {
            let hangs = spots("sticker-hangs", t!("Hangs from"), sticker.pivot, t, move |spot, cx| {
                state::update(cx, |s| change(s, nth, |sticker| sticker.pivot = spot));
            });
            let hint = t!("The point of it that stays where it is while it swings");
            rows.push(widgets::setting_row(t!("Hangs from"), Some(hint), vec![hangs], t));
        }
        rows
    }
}

/// In which mode sticker `nth` is there.
pub(super) fn mode(nth: usize, now: ModeFilter, t: &theme::Tokens, cx: &App) -> AnyElement {
    let modes = ModeFilter::ALL.iter().map(|mode| (*mode, i18n::translate(mode.name())));
    // For translators: a title over choices: whether a sticker is there in the light, in the dark or in both.
    let title = t!("When it is there");
    let modes = widgets::segmented(
        "sticker-mode",
        title.clone(),
        &now,
        modes.collect(),
        move |mode, _, cx| state::update(cx, |s| change(s, nth, |sticker| sticker.mode = mode)),
        cx,
    );
    stacked_row(title, None, modes, t)
}

impl Stick {
    /// The pictures that sticker `nth` shows one after another, and how far it goes along with what moves in the window.
    pub(super) fn more(
        &self,
        nth: usize,
        sticker: &Sticker,
        levels: &MoreLevels,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let film = self.film(nth, sticker, t, cx);
        let hint = t!("What is nearer goes farther. Less than nothing goes the other way.");
        let mut rows = vec![widgets::note(hint, t).into_any_element()];
        rows.extend(levels.along.iter().map(|level| level_row(level, t, cx)));
        // For translators: a title over sliders: how near to the eye or how far from it a sticker seems to be, since it moves
        // more or less than the files and the pointer do.
        let near = widgets::section("sticker-along", t!("Near and far"), None, rows, t);
        col().w_full().gap(space(5.)).children([film, near]).into_any_element()
    }

    /// The pictures that sticker `nth` shows one after another.
    fn film(&self, nth: usize, sticker: &Sticker, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        // For translators: a title: a sticker can show a few pictures one after another, as a short film does.
        let title = t!("One picture after another");
        let add = widgets::button("sticker-frame", t!("Add a picture"), Some(IconName::Plus))
            .selected(self.is_choosing(For::Frame))
            .disabled(sticker.frames.len() >= Frames::MOST)
            .on_click(cx.listener(|this, _, window, cx| this.open_chooser(For::Frame, window, cx)))
            .into_any_element();
        let hint = t!("A cat that blinks, a candle that flickers");
        let mut rows = vec![widgets::setting_row(
            t!("Pictures to change to"),
            Some(hint),
            vec![add],
            t,
        )];
        rows.extend(self.chooser_for(For::Frame));
        if sticker.frames.is_empty() {
            return widgets::section("sticker-film", title, None, rows, t);
        }
        rows.push(Self::strip(nth, sticker, t, cx));
        // For translators: a title over numbers from 1 to 24: how many pictures a sticker shows in a second.
        let pace = t!("Pictures in a second");
        let paces = widgets::segmented(
            "sticker-pace",
            pace.clone(),
            &sticker.fps,
            PACES.map(|pace| (pace, pace.to_string().into())).to_vec(),
            move |pace, _, cx| state::update(cx, |s| change(s, nth, |sticker| sticker.fps = pace)),
            cx,
        );
        rows.push(stacked_row(pace, None, paces, t));
        // With two, there and back is the same as from the first again.
        if sticker.frames.len() > 1 {
            let back = widgets::switch_row(
                "sticker-back",
                // For translators: a switch: a sticker goes through its pictures from the first to the last and then back.
                t!("There and back"),
                Some(t!(
                    "After the last picture come those before it, and not the first one again"
                )),
                sticker.ping_pong,
                false,
                move |on, _, cx| state::update(cx, |s| change(s, nth, |sticker| sticker.ping_pong = on)),
                t,
            );
            rows.push(back.into_any_element());
        }
        widgets::section("sticker-film", title, None, rows, t)
    }

    /// Its pictures side by side, in the order that they are shown in. All but the first can be taken out here.
    fn strip(nth: usize, sticker: &Sticker, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let shown = std::iter::once(&sticker.draw).chain(sticker.frames.iter());
        let tiles: Vec<AnyElement> = shown
            .enumerate()
            .map(|(at, motif)| {
                let drawn = div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(space(PICTURE))
                    .overflow_hidden()
                    .rounded(theme::size::RADIUS)
                    .border_1()
                    .border_color(t.border)
                    .children(picture(motif, sticker, PICTURE, cx));
                let out = at.checked_sub(1).map(|frame| {
                    let name = t!("Take out picture {n}", n = at + 1);
                    widgets::icon_button(&format!("sticker-frame-{at}"), IconName::X, name)
                        .xsmall()
                        .on_click(move |_, _, cx| {
                            state::update(cx, |s| change(s, nth, |sticker| take_frame(sticker, frame)));
                        })
                });
                col()
                    .flex_none()
                    .items_center()
                    .gap(space(0.5))
                    .child(drawn)
                    .children(out)
                    .into_any_element()
            })
            .collect();
        row_start()
            .id("sticker-frames")
            .role(Role::Group)
            .aria_label(t!("One picture after another"))
            .test_support()
            .items_start()
            .flex_wrap()
            .gap(space(1.))
            .p(space(3.))
            .children(tiles)
            .into_any_element()
    }

    /// Where those of the chosen ones are that are drawn in the window now.
    fn frames(&self, cx: &App) -> Vec<(usize, Frame)> {
        let stickers = all(cx);
        let there = self.held_ones().filter_map(|nth| {
            let place = art::sticker_box(stickers.get(nth)?, cx)?;
            Some((nth, frame_of(place)))
        });
        there.collect()
    }

    /// Puts the chosen ones next to each other as `align` has it.
    fn align(&self, align: Align, cx: &mut Context<Self>) {
        let (which, frames): (Vec<usize>, Vec<Frame>) = self.frames(cx).into_iter().unzip();
        let places = align
            .of(&frames)
            .into_iter()
            .map(|(left, top)| point(px(left), px(top)));
        Self::put(&which.into_iter().zip(places).collect::<Vec<_>>(), cx);
    }

    /// What is done with a few that are chosen together.
    pub(super) fn several(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let there = self.frames(cx).len();
        let button = |align: Align, cx: &mut Context<Self>| {
            let (slot, sign, name) = named(align);
            widgets::icon_button(&format!("stickers-{slot}"), sign, name)
                .disabled(there < align.least())
                .on_click(cx.listener(move |this, _, _, cx| this.align(align, cx)))
        };
        let buttons = Align::ALL.map(|align| button(align, cx));
        let buttons = row_start().flex_wrap().gap(space(1.)).children(buttons);
        let full = all(cx).len() >= Stickers::MOST;
        let copy = widgets::button("stickers-copy", t!("Duplicate"), Some(IconName::Copy))
            .disabled(full)
            .on_click(cx.listener(|this, _, _, cx| this.duplicate(cx)));
        let delete = widgets::button("stickers-delete", t!("Remove"), Some(IconName::Trash))
            .on_click(cx.listener(|this, _, _, cx| this.remove(cx)));
        let hint = t!("Drag one of them in the window, and the others go along");
        let rows = vec![
            stacked_row(t!("Next to each other"), Some(hint), buttons.into_any_element(), t),
            row_start()
                .px(space(4.))
                .py(space(3.))
                .gap(space(1.))
                .flex_wrap()
                .children([copy, delete])
                .into_any_element(),
        ];
        // For translators: a title: what is done with the stickers that the person has chosen together.
        widgets::section("stickers-chosen", t!("The chosen stickers"), None, rows, t)
    }
}

/// What puts a few things next to each other as `align` has it: its slot, its sign and what it is called.
fn named(align: Align) -> (&'static str, IconName, SharedString) {
    match align {
        Align::Left => ("left", IconName::AlignStartVertical, t!("Left sides on one line")),
        Align::Center => ("center", IconName::AlignCenterVertical, t!("Centered above each other")),
        Align::Right => ("right", IconName::AlignEndVertical, t!("Right sides on one line")),
        Align::Top => ("top", IconName::AlignStartHorizontal, t!("Tops on one line")),
        Align::Middle => (
            "middle",
            IconName::AlignCenterHorizontal,
            t!("Centered beside each other"),
        ),
        Align::Foot => ("foot", IconName::AlignEndHorizontal, t!("Bottoms on one line")),
        Align::Spread => (
            "spread",
            IconName::AlignHorizontalDistributeCenter,
            t!("The same gaps from side to side"),
        ),
        Align::SpreadDown => (
            "spread-down",
            IconName::AlignVerticalDistributeCenter,
            t!("The same gaps from top to bottom"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_of_the_way_along_is_none_and_every_other_hundredth_is_there() {
        assert_eq!(share_at(Percent::new(50)), 0);
        assert_eq!((share_at(Percent::NONE), share_at(Percent::ALL)), (-100, 100));
        for percent in 0..=100 {
            let percent = Percent::new(percent);
            assert_eq!(percent_of(share_at(percent)), percent);
        }
        for share in -100..=100 {
            let back = share_at(percent_of(share));
            assert!(back.abs_diff(share) <= 1, "{share}");
        }
    }

    #[test]
    fn a_sticker_that_is_given_another_picture_begins_to_change() {
        let motif = |name: &str| Motif::parse(name).expect("a sign");
        let mut sticker = Sticker::new(motif("cat"));
        add_frame(&mut sticker, motif("dog"));
        assert_eq!((sticker.frames.len(), sticker.fps), (1, USUAL_PACE));
        sticker.fps = 12;
        for _ in 0..2 * Frames::MOST {
            add_frame(&mut sticker, motif("bird"));
        }
        assert_eq!(
            (sticker.frames.len(), sticker.fps),
            (Frames::MOST, 12),
            "there are no more than those"
        );
        take_frame(&mut sticker, 0);
        assert_eq!(sticker.frames.first(), Some(&motif("bird")));
        assert_eq!(sticker.frames.len(), Frames::MOST - 1);
        take_frame(&mut sticker, Frames::MOST);
        assert_eq!(sticker.frames.len(), Frames::MOST - 1, "there is none");
    }
}
