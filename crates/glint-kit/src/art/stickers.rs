//! What a person stuck on their window ([`Sticker`]): behind everything, on the sheet under the files, behind the folder's
//! name and out over the top of that, or over all of it, where the pointer goes through them.

use super::own::Pose;
use super::{motif, own, small};
use crate::theme;
use glint_model::style::{Mirrors, StickOn, Sticker};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ContentMask, Corners, Pixels, Point, Size, Window, canvas, div, point, px, relative, size,
};
use std::cell::Cell;

thread_local! {
    /// The room each layer of stickers had when it was last drawn.
    static ROOMS: Cell<[Option<Bounds<Pixels>>; StickOn::ALL.len()]> = const { Cell::new([None; StickOn::ALL.len()]) };
}

/// The room the stickers on `layer` were last drawn in. `None` while there was none.
#[must_use]
fn room_of(layer: StickOn) -> Option<Bounds<Pixels>> {
    ROOMS.get()[layer as usize]
}

/// Notes that the stickers on `layer` have the `room`, or none.
fn note_room(layer: StickOn, room: Option<Bounds<Pixels>>) {
    let mut rooms = ROOMS.get();
    rooms[layer as usize] = room;
    ROOMS.set(rooms);
}

/// Where the box of `sticker` is in `room` when it is `own` large, as the window is read.
#[must_use]
fn place_of(sticker: &Sticker, room: Bounds<Pixels>, own: Size<Pixels>) -> Bounds<Pixels> {
    let sides = |of: Size<Pixels>| (f32::from(of.width), f32::from(of.height));
    let (from_start, down) = sticker.place(sides(room.size), sides(own));
    let across = if crate::i18n::is_rtl() {
        room.size.width - own.width - px(from_start)
    } else {
        px(from_start)
    };
    Bounds::new(point(room.left() + across, room.top() + px(down)), own)
}

/// How large the box of `sticker` is, turned as it is.
#[must_use]
pub fn sides_of(sticker: &Sticker, cx: &App) -> Size<Pixels> {
    sides_turned(sticker, sticker.turn, cx)
}

/// How large the box of `sticker` is where it is turned `turn` degrees.
fn sides_turned(sticker: &Sticker, turn: i16, cx: &App) -> Size<Pixels> {
    let high = px(f32::from(sticker.size));
    let wide = motif::wide(&sticker.draw, high, cx);
    let turn = if motif::turns(&sticker.draw) { turn } else { 0 };
    let (wide, high) = own::box_of((f32::from(wide), f32::from(high)), turn);
    size(px(wide), px(high))
}

/// Where `sticker` is in the window, in the room its layer had when it was drawn last.
#[must_use]
pub fn sticker_box(sticker: &Sticker, cx: &App) -> Option<Bounds<Pixels>> {
    Some(place_of(sticker, room_of(sticker.on)?, sides_of(sticker, cx)))
}

/// Puts `sticker` where its box begins `at` in the window, at its left and its top: at the spot nearest to it there, so that it
/// stays where it looks to be when the window gets another size.
pub fn put_sticker(sticker: &mut Sticker, at: Point<Pixels>, cx: &App) {
    let Some(room) = room_of(sticker.on) else {
        return;
    };
    let own = sides_of(sticker, cx);
    let from_left = at.x - room.left();
    let from_start = if crate::i18n::is_rtl() {
        room.size.width - own.width - from_left
    } else {
        from_left
    };
    let sides = |of: Size<Pixels>| (f32::from(of.width), f32::from(of.height));
    sticker.put(
        (f32::from(from_start), f32::from(at.y - room.top())),
        sides(room.size),
        sides(own),
    );
}

/// `sticker` as it is seen: where the window is mirrored it can look the other way, and lean that way too.
fn seen(sticker: &Sticker, cx: &App) -> Sticker {
    let mut sticker = sticker.clone();
    if crate::i18n::is_rtl() && theme::mirrors(cx) == Mirrors::All {
        (sticker.flip, sticker.turn) = (!sticker.flip, -sticker.turn);
    }
    sticker
}

/// The stickers `all` that are on `layer`, over all of the box this is put in, whose corners are `round`. They let the pointer
/// through. `None` where there is none.
pub fn stickers(all: &[Sticker], layer: StickOn, round: Corners<Pixels>, cx: &App) -> Option<AnyElement> {
    let mut on = all.iter().filter(|sticker| sticker.is_on(layer)).peekable();
    on.peek()?;
    let note = move |room: Bounds<Pixels>, _: &mut Window, _: &mut App| {
        // Those of a picture of a window are no one's to move.
        if small::clock().is_some() {
            return;
        }
        note_room(layer, Some(room));
        if layer == StickOn::Head {
            note_room(StickOn::Breakout, Some(room));
        }
    };
    let noted = canvas(note, |_, (), _, _| ()).absolute().inset_0();
    let whole = div().absolute().inset_0().overflow_hidden().child(noted);
    let drawn = on.filter_map(|sticker| {
        // One that goes on over the top isn't cut at the corners there.
        let round = if sticker.on == StickOn::Breakout {
            Corners {
                top_left: px(0.),
                top_right: px(0.),
                ..round
            }
        } else {
            round
        };
        one(&seen(sticker, cx), round, Part::Within, cx)
    });
    Some(whole.children(drawn).into_any_element())
}

/// Notes that the head of the window has no stickers now, so that nothing goes out of it either.
pub fn no_stickers_on_head() {
    note_room(StickOn::Head, None);
    note_room(StickOn::Breakout, None);
}

/// Where the head is that something goes out of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadAt {
    /// It is all of the box that this is put in.
    Here,
    /// It is where the head of the window was drawn last: this is put somewhere after it, in the same window.
    Window,
}

/// The stickers of `all` that go out over the top of the head that is `at`: the part of each that is over it. What of them is on
/// the head is there with the others ([`stickers`]). `None` where there is none.
pub fn out_of_head(all: &[Sticker], at: HeadAt, cx: &App) -> Option<AnyElement> {
    let out = all.iter().filter(|sticker| sticker.on == StickOn::Breakout);
    let out: Vec<Sticker> = out.map(|sticker| seen(sticker, cx)).collect();
    if out.is_empty() {
        return None;
    }
    // Where the head is isn't known before everything has its place.
    let make = move |here: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
        let head = match at {
            HeadAt::Here => here,
            HeadAt::Window => room_of(StickOn::Breakout)?,
        };
        let drawn = out
            .iter()
            .filter_map(|sticker| one(sticker, Corners::default(), Part::Over, cx));
        let mut drawn = div()
            .relative()
            .w(head.size.width)
            .h(head.size.height)
            .children(drawn)
            .into_any_element();
        drawn.prepaint_as_root(head.origin, head.size.into(), window, cx);
        Some((over(head), drawn))
    };
    let paint = |_: Bounds<Pixels>, made: Option<(Bounds<Pixels>, AnyElement)>, window: &mut Window, cx: &mut App| {
        if let Some((bounds, mut drawn)) = made {
            window.with_content_mask(Some(ContentMask { bounds }), |window| drawn.paint(window, cx));
        }
    };
    Some(canvas(make, paint).absolute().inset_0().into_any_element())
}

/// Which part of a sticker is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// What is within its room.
    Within,
    /// What is over it.
    Over,
}

/// All that is over `head`: as wide as that, and higher than any sticker.
fn over(head: Bounds<Pixels>) -> Bounds<Pixels> {
    let high = px(2. * f32::from(*Sticker::SIZES.end()));
    Bounds::new(point(head.left(), head.top() - high), size(head.size.width, high))
}

/// How round a picture at `place` is in a `room` whose corners are `round`: where it is over one of them, and nowhere else.
fn round_at(place: Bounds<Pixels>, room: Bounds<Pixels>, round: Corners<Pixels>) -> Corners<Pixels> {
    let (left, right) = (place.left() <= room.left(), place.right() >= room.right());
    let (top, bottom) = (place.top() <= room.top(), place.bottom() >= room.bottom());
    let at = |is_over: bool, round: Pixels| if is_over { round } else { px(0.) };
    Corners {
        top_left: at(top && left, round.top_left),
        top_right: at(top && right, round.top_right),
        bottom_right: at(bottom && right, round.bottom_right),
        bottom_left: at(bottom && left, round.bottom_left),
    }
}

/// A `part` of `sticker` in its place in the box this is put in, over all of it.
fn one(sticker: &Sticker, round: Corners<Pixels>, part: Part, cx: &App) -> Option<AnyElement> {
    let layer = div().absolute().inset_0().opacity(sticker.strength.share());
    let (high, color) = (px(f32::from(sticker.size)), theme::ink(sticker.ink, cx));
    if let Some(drawing) = motif::drawing(&sticker.draw, cx) {
        let sides = sides_of(sticker, cx);
        let (picture, pose) = own::picture_soon(&drawing, (sides.width, sides.height), color, sticker.into(), cx)?;
        // One that is still turned as it was goes about the same middle.
        let shown = sides_turned(sticker, pose.turn, cx);
        let sticker = sticker.clone();
        let paint = move |room: Bounds<Pixels>, (): (), window: &mut Window, _: &mut App| {
            // What is over the edge of the room ends there, at its round corners too.
            let place = Bounds::centered_at(place_of(&sticker, room, sides).center(), shown);
            let room = match part {
                Part::Within => room,
                Part::Over => over(room),
            };
            let round = round_at(place, room, round);
            if let Err(e) = window.paint_image(room, place, round, picture, 0, false) {
                glint_core::crash::note(format_args!("can't draw a sticker: {e:#}"));
            }
        };
        return Some(layer.child(canvas(|_, _, _| (), paint).size_full()).into_any_element());
    }
    let (drawn, _) = motif(&sticker.draw, high, Pose::from(sticker), color, cx)?;
    // Laid out from the side its spot is at, as `place_of` says it.
    let own = sides_of(sticker, cx);
    let (across, down) = sticker.at.at();
    let (x, y) = (px(f32::from(sticker.x)), px(f32::from(sticker.y)));
    let mirrored = crate::i18n::is_rtl();
    let stuck = div().absolute().child(drawn);
    let stuck = match across {
        1 => stuck
            .left(relative(0.5))
            .ml(if mirrored { -x } else { x } - own.width / 2.),
        side if (side == 0) != mirrored => stuck.left(x),
        _ => stuck.right(x),
    };
    let stuck = match down {
        0 => stuck.top(y),
        1 => stuck.top(relative(0.5)).mt(y - own.height / 2.),
        _ => stuck.bottom(y),
    };
    Some(layer.child(stuck).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::style::{Motif, Spot};

    #[test]
    fn a_sticker_is_where_its_spot_says_in_the_room_there_is() {
        let _guard = crate::testing::lock();
        let sticker = Sticker {
            at: Spot::BottomEnd,
            x: 20,
            y: 10,
            ..Sticker::new(Motif::parse("cat").expect("a sign"))
        };
        let room = Bounds::new(point(px(100.), px(50.)), size(px(800.), px(600.)));
        let own = size(px(120.), px(120.));
        let place = place_of(&sticker, room, own);
        assert_eq!(place.origin, point(px(760.), px(520.)));
        assert_eq!(place.size, own);
    }

    #[test]
    fn what_goes_out_of_a_head_is_as_wide_as_it_and_ends_where_it_begins() {
        let head = Bounds::new(point(px(250.), px(84.)), size(px(700.), px(140.)));
        let over = over(head);
        assert_eq!((over.left(), over.right()), (head.left(), head.right()));
        assert_eq!(over.bottom(), head.top());
        assert!(over.top() < px(-1000.), "as high as the largest sticker and more");
    }

    #[gpui_kit::test]
    fn nothing_goes_out_of_a_head_that_has_no_stickers(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(crate::testing::init);
        let sticker = |on| Sticker {
            on,
            ..Sticker::new(Motif::parse("cat").expect("a sign"))
        };
        cx.update(|cx| {
            let goes_out = |on, cx: &App| out_of_head(&[sticker(on)], HeadAt::Window, cx).is_some();
            assert!(goes_out(StickOn::Breakout, cx));
            assert!(!goes_out(StickOn::Head, cx) && !goes_out(StickOn::Top, cx));
            // What of it is on the head is drawn with those that are there.
            assert!(stickers(&[sticker(StickOn::Breakout)], StickOn::Head, Corners::default(), cx).is_some());
            assert!(stickers(&[sticker(StickOn::Breakout)], StickOn::Top, Corners::default(), cx).is_none());
        });
        note_room(StickOn::Breakout, Some(Bounds::default()));
        no_stickers_on_head();
        assert_eq!(room_of(StickOn::Breakout), None);
    }

    /// The corners of a postcard were cut off in the middle of the sheet.
    #[test]
    fn a_sticker_is_round_only_where_the_room_ends() {
        let room = Bounds::new(point(px(100.), px(50.)), size(px(800.), px(600.)));
        let round = Corners::all(px(12.));
        let at = |x: f32, y: f32| round_at(Bounds::new(point(px(x), px(y)), size(px(200.), px(100.))), room, round);
        assert_eq!(at(400., 300.), Corners::default());
        assert_eq!(at(90., 300.), Corners::default(), "over the side, not over a corner");
        let last = Corners {
            bottom_right: px(12.),
            ..Corners::default()
        };
        assert_eq!(at(700., 550.), last);
        assert_eq!(round_at(room, room, round), round);
    }
}
