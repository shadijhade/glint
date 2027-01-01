//! What a person stuck on their window ([`Sticker`]): behind everything, on the sheet under the files, behind the folder's
//! name and out over the top of that, or over all of it, where the pointer goes through them. Some of them move, by the clock
//! that the weather has too: they float, swing and breathe, show one drawing after another, and go a little of the way
//! that the files and the pointer go.

use super::own::{Asked, Pose};
use super::page::{Line, Page, Script, Stretch};
use super::{motif, own, small, weather};
use crate::theme;
use glint_model::num::saturating_u8;
use glint_model::style::{self, Drawing, Mirrors, Motif, Moves, Spot, StickOn, Sticker};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, Corners, DispatchPhase, MouseMoveEvent, Pixels, Point, Size,
    Window, WindowId, canvas, div, point, px, radians, size,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

thread_local! {
    /// The room each layer of stickers had when it was last drawn.
    static ROOMS: Cell<[Option<Room>; StickOn::ALL.len()]> = const { Cell::new([None; StickOn::ALL.len()]) };
    /// Whether all of them are at their places, since the pointer has hold of one.
    static HELD: Cell<bool> = const { Cell::new(false) };
    /// How far the files are scrolled in the windows that said so last, across and down, in pixels.
    static SCROLLED: RefCell<Vec<(WindowId, (f32, f32))>> = const { RefCell::new(Vec::new()) };
}

/// Of how many windows it is known how far their files are scrolled.
const WINDOWS: usize = 16;

/// Notes how far the files of `window` are scrolled, for what is stuck on it and goes a little of that way, and has it drawn
/// again where something does. Said by whoever shows the files, each time they are somewhere else, with the `offset` that
/// their list has then.
pub fn files_scrolled(offset: Point<Pixels>, window: &Window, cx: &mut App) {
    // A list that is scrolled down by 40 pixels is drawn 40 higher: its offset is less than nothing.
    let by = (-f32::from(offset.x), -f32::from(offset.y));
    let id = window.window_handle().window_id();
    let is_elsewhere = SCROLLED.with_borrow_mut(|all| note_scrolled(all, id, by));
    let goes_with = |sticker: &Sticker| sticker.parallax.scroll_x != 0 || sticker.parallax.scroll_y != 0;
    let stuck = !cx.reduce_motion() && theme::stickers(cx).iter().any(goes_with);
    if is_elsewhere && (stuck || super::backdrop::goes_with_files(cx)) {
        // Once whatever goes on now is over: a window that is being drawn can't be asked to be drawn.
        window.defer(cx, |window, _| window.refresh());
    }
}

/// Notes in `all` that the files of the window `id` are scrolled `by` so much. Says whether that is news.
fn note_scrolled(all: &mut Vec<(WindowId, (f32, f32))>, id: WindowId, by: (f32, f32)) -> bool {
    let far = |(across, down): (f32, f32), (to_across, to_down): (f32, f32)| {
        (across - to_across).abs().max((down - to_down).abs())
    };
    if let Some((_, kept)) = all.iter_mut().find(|(window, _)| *window == id) {
        let is_elsewhere = far(*kept, by) > 0.01;
        *kept = by;
        return is_elsewhere;
    }
    if all.len() >= WINDOWS {
        all.remove(0);
    }
    all.push((id, by));
    far(by, (0., 0.)) > 0.01
}

/// How far the files of `window` are scrolled, as far as anyone said.
pub(super) fn scrolled(window: &Window) -> (f32, f32) {
    let id = window.window_handle().window_id();
    SCROLLED.with_borrow(|all| {
        all.iter()
            .find(|(window, _)| *window == id)
            .map_or((0., 0.), |(_, by)| *by)
    })
}

/// Where the lines of a head are on it, in pixels of the window from its corner at the top and the left: the name of the
/// folder, and the facts under it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lines {
    name: Bounds<Pixels>,
    facts: Option<Bounds<Pixels>>,
}

impl Lines {
    /// Those in a `block` on the `head`, whose name has letters of the size `title` on a line that is `line` high.
    #[must_use]
    pub fn of(block: Bounds<Pixels>, head: Bounds<Pixels>, (title, line): (Pixels, Pixels)) -> Self {
        /// How much of a line the letters take that is as high as their size.
        const LETTERS: f32 = 0.9;
        let corner = block.origin - head.origin;
        let wide = block.size.width;
        let over = (line - title * LETTERS).max(px(0.)) / 2.;
        let row = |from: Pixels, high: Pixels| {
            let from = corner + point(px(0.), from);
            Bounds::new(from.map(|at| at.round()), size(wide.round(), high.max(px(0.)).round()))
        };
        Self {
            name: row(over, line - over * 2.),
            facts: Some(row(line, block.size.height - line)),
        }
    }

    /// A `name` alone on all of `head`.
    #[must_use]
    pub fn only(name: Bounds<Pixels>, head: Bounds<Pixels>) -> Self {
        let (from, large) = (name.origin - head.origin, name.size);
        Self {
            name: Bounds::new(
                from.map(|at| at.round()),
                size(large.width.round(), large.height.round()),
            ),
            facts: None,
        }
    }
}

/// What is written on a head that something is stuck on.
#[derive(Clone, Copy, Debug)]
struct Written {
    lines: Lines,
    page: Page,
}

impl Written {
    /// `lines` in the colors of the part of the window that is drawn now.
    fn of(lines: Lines, cx: &App) -> Self {
        let t = theme::settled(cx);
        let page = Page {
            ground: theme::as_color(t.background),
            text: theme::as_color(t.foreground),
            quiet: theme::as_color(t.muted_foreground),
        };
        Self { lines, page }
    }

    /// What of it is over a picture at `place` on the head, which is all of `room`. It is so many `device` pixels across and
    /// down, and so many hundredths of it are `seen`.
    fn over(self, place: Bounds<Pixels>, room: Bounds<Pixels>, device: (u16, u16), seen: u8) -> Option<Script> {
        /// How far beside a line a picture goes on giving way to it, as a share of the head, and how far over and under it.
        const ASIDE: f32 = 0.08;
        const DOWN: Pixels = px(12.);
        /// How much of the air may be that which there is between a line and the edge of the head.
        const OF_AIR: f32 = 0.66;
        let corner = place.origin - room.origin;
        // From where the picture begins, in its pixels. A long one has as many as a picture can have at most, and fewer for a
        // length than one of its other side: each side goes by its own.
        let stretch = |(from, to): (Pixels, Pixels), all: Pixels, soft: Pixels, own: (Pixels, Pixels), many: u16| {
            let (begins, long) = own;
            let scale = f32::from(many) / f32::from(long).max(1.);
            let at = |place: Pixels| f32::from(place - begins) * scale;
            let air = |air: Pixels| f32::from((air * OF_AIR).clamp(px(0.), soft)) * scale;
            Stretch::on((at(from), at(to)), (air(from), air(all - to)), many)
        };
        let (own_across, own_down) = ((corner.x, place.size.width), (corner.y, place.size.height));
        let line = |line: Bounds<Pixels>| {
            let (wide, high) = (room.size.width, room.size.height);
            Some(Line {
                across: stretch((line.left(), line.right()), wide, wide * ASIDE, own_across, device.0)?,
                down: stretch((line.top(), line.bottom()), high, DOWN, own_down, device.1)?,
            })
        };
        let (name, facts) = (line(self.lines.name), self.lines.facts.and_then(line));
        (name.is_some() || facts.is_some()).then_some(Script {
            page: self.page,
            name,
            facts,
            seen,
        })
    }

    /// How much is left of something at `place` on the head, which is all of `room`, that gives way as a whole: all of it
    /// where no line comes near its side, and nothing where one is over it.
    fn leaves(self, place: Bounds<Pixels>, room: Bounds<Pixels>) -> f32 {
        /// How near a line comes before it begins to go.
        const NEAR: Pixels = px(14.);
        /// How much of the height of a line is air, at its head and at its foot.
        const AIR: f32 = 0.12;
        let place = Bounds::new(place.origin - room.origin, place.size);
        let left = |line: Bounds<Pixels>| {
            let air = line.size.height * AIR;
            let is_in_its_row = line.top() + air < place.bottom() && line.bottom() - air > place.top();
            let beside = (place.left() - line.right()).max(line.left() - place.right());
            if is_in_its_row {
                (beside / NEAR).clamp(0., 1.)
            } else {
                1.
            }
        };
        let lines = [Some(self.lines.name), self.lines.facts];
        lines.into_iter().flatten().map(left).fold(1., f32::min)
    }
}

/// Has all stickers stay at their places while something is done to one (`held`), and go on moving after that.
pub fn hold_stickers(held: bool) {
    HELD.set(held);
}

/// Where the files are on their sheet, when the preview can be on it too, beside them.
#[derive(Clone, Debug, Default)]
pub struct FilesAt(Rc<Cell<Option<Bounds<Pixels>>>>);

impl FilesAt {
    /// Notes the box that this is put in as theirs.
    #[must_use]
    pub fn here(&self) -> impl IntoElement + use<> {
        let at = self.0.clone();
        canvas(move |place, _, _| at.set(Some(place)), |_, (), _, _| ())
            .absolute()
            .inset_0()
    }
}

/// The room that a layer of stickers has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Room {
    whole: Bounds<Pixels>,
    /// The part of it that what is at its top is placed in: from its top to its foot, and as wide as the head that is there.
    under_head: Bounds<Pixels>,
}

impl Room {
    /// One that a head goes all along, if it has any.
    fn all(whole: Bounds<Pixels>) -> Self {
        Self {
            whole,
            under_head: whole,
        }
    }

    /// `whole`, whose head is that of the `files`.
    fn of(whole: Bounds<Pixels>, files: Option<&FilesAt>) -> Self {
        let Some(files) = files.and_then(|files| files.0.get()) else {
            return Self::all(whole);
        };
        let (left, right) = (files.left().max(whole.left()), files.right().min(whole.right()));
        Self {
            whole,
            under_head: Bounds::from_corners(point(left, whole.top()), point(right.max(left), whole.bottom())),
        }
    }

    /// The part of it that something at `spot` is placed in.
    fn at(self, spot: Spot) -> Bounds<Pixels> {
        if spot.at().1 == 0 { self.under_head } else { self.whole }
    }

    /// Whether `sticker`, whose box is so `tall`, is there in it.
    fn has(self, sticker: &Sticker, tall: f32) -> bool {
        let room = self.at(sticker.at).size;
        sticker.has_room((room.width.into(), room.height.into()), tall)
    }
}

/// The room the stickers on `layer` were last drawn in. `None` while there was none.
#[must_use]
fn room_of(layer: StickOn) -> Option<Room> {
    ROOMS.get()[layer as usize]
}

/// Notes that the stickers on `layer` have the `room`, or none.
fn note_room(layer: StickOn, room: Option<Room>) {
    let mut rooms = ROOMS.get();
    rooms[layer as usize] = room;
    ROOMS.set(rooms);
}

/// Where the box of `sticker` is in `room` when it is `own` large, as the window is read.
#[must_use]
fn place_of(sticker: &Sticker, room: Room, own: Size<Pixels>) -> Bounds<Pixels> {
    let room = room.at(sticker.at);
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

/// The room in the window that the stickers on `layer` had when they were drawn last. `None` while there was none.
#[must_use]
pub fn sticker_room(layer: StickOn) -> Option<Bounds<Pixels>> {
    room_of(layer).map(|room| room.whole)
}

/// Puts `sticker` where its box begins `at` in the window, at its left and its top: at the spot nearest to it there, so that it
/// stays where it looks to be when the window gets another size.
pub fn put_sticker(sticker: &mut Sticker, at: Point<Pixels>, cx: &App) {
    let Some(room) = room_of(sticker.on) else {
        return;
    };
    let own = sides_of(sticker, cx);
    put_in(sticker, at, room.whole, own);
    let beside_head = room.at(sticker.at);
    if beside_head != room.whole {
        // Half of it stays in that part. It would be out of the window else, once nothing is beside the head any more.
        let half = own.width / 2.;
        let within = at.x.clamp(beside_head.left() - half, beside_head.right() - half);
        put_in(sticker, point(within, at.y), beside_head, own);
    }
}

/// Puts `sticker`, which is `own` large, where its box begins `at` in the window, as it is in `room`.
fn put_in(sticker: &mut Sticker, at: Point<Pixels>, room: Bounds<Pixels>, own: Size<Pixels>) {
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

/// How much of a sidebar's top and of its foot is kept clear for those of `all` that nothing is to lie over. The sidebar is
/// so `large`.
#[must_use]
pub fn kept_clear(all: &[Sticker], large: Size<Pixels>, cx: &App) -> (Pixels, Pixels) {
    let tall = |sticker: &Sticker| sides_of(sticker, cx).height.into();
    let room = (large.width.into(), large.height.into());
    let (top, foot) = style::kept_clear(all, room, tall);
    (px(top), px(foot))
}

/// `sticker` as it is seen: where the window is mirrored it can look the other way, and lean that way too.
fn seen(sticker: &Sticker, cx: &App) -> Sticker {
    let mut sticker = sticker.clone();
    if sticker.mirrors && crate::i18n::is_rtl() && theme::mirrors(cx) == Mirrors::All {
        (sticker.flip, sticker.turn) = (!sticker.flip, -sticker.turn);
    }
    if crate::i18n::is_rtl() {
        // The point it hangs from is at the side it is on as the window is read.
        let (along, down) = sticker.pivot.at();
        sticker.pivot = Spot::of((2 - along.min(2), down));
    }
    sticker
}

/// How long it is until `sticker` is drawn again: it moves, or it shows another drawing.
fn step_of(sticker: &Sticker) -> Option<u64> {
    sticker.moves.step().into_iter().chain(sticker.frame_step()).min()
}

/// Whether `sticker` goes with the pointer.
const fn goes_with_pointer(sticker: &Sticker) -> bool {
    sticker.parallax.pointer_x != 0 || sticker.parallax.pointer_y != 0
}

/// How far `sticker` is beside its place in the room `whole`, across and down, since the files of `window` are scrolled
/// and its pointer is where it is.
fn gone_with(sticker: &Sticker, whole: Bounds<Pixels>, window: &Window) -> (f32, f32) {
    let pointer = window.mouse_position() - whole.center();
    let pointer = (f32::from(pointer.x), f32::from(pointer.y));
    sticker.parallax.shift(scrolled(window), pointer)
}

/// The stickers `all` that are on `layer`, over all of the box this is put in, whose corners are `round`. They let the pointer
/// through. `None` where there is none.
pub fn stickers(all: &[Sticker], layer: StickOn, round: Corners<Pixels>, cx: &App) -> Option<AnyElement> {
    stuck(all, layer, None, None, round, cx)
}

/// Those of `all` that are under the `files`, as [`stickers`] has them. What is at the top of the sheet goes with the files'
/// head, which such a sticker often goes on from, so it ends where that does, and everything else has all of the sheet. Where
/// the files are has to be known before this gets its place ([`crate::kit::on_ground`]).
pub fn stickers_under_files(all: &[Sticker], files: &FilesAt, round: Corners<Pixels>, cx: &App) -> Option<AnyElement> {
    stuck(all, StickOn::Files, None, Some(files), round, cx)
}

/// Those of `all` that are on a head, as [`stickers`] has them, behind the `lines` of that: where one of them is behind a
/// line it gives way, as far as that needs to be read. A sign or an emoji goes back as a whole there, and words, which nobody
/// could read under others, are gone. One that goes by stays as it is.
pub fn stickers_on_head(all: &[Sticker], lines: Lines, round: Corners<Pixels>, cx: &App) -> Option<AnyElement> {
    stuck(all, StickOn::Head, Some(Written::of(lines, cx)), None, round, cx)
}

/// [`stickers`], behind what is `written` there, or under the `files`.
fn stuck(
    all: &[Sticker],
    layer: StickOn,
    written: Option<Written>,
    files: Option<&FilesAt>,
    round: Corners<Pixels>,
    cx: &App,
) -> Option<AnyElement> {
    let mut on = all.iter().filter(|sticker| sticker.is_on(layer)).peekable();
    on.peek()?;
    let steps = on.clone().filter_map(|sticker| {
        let step = step_of(sticker)?;
        Some((sticker.clone(), sides_of(sticker, cx).height.into(), step))
    });
    let steps: Vec<(Sticker, f32, u64)> = steps.collect();
    // What goes with the pointer is drawn again wherever that goes: never in a picture of a window, which has none.
    let with_pointer = small::clock().is_none() && !cx.reduce_motion() && on.clone().any(goes_with_pointer);
    let at = files.cloned();
    let note = move |whole: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
        let room = Room::of(whole, at.as_ref());
        // Those there is no room for don't have the window drawn again.
        let there = steps.iter().filter(|(sticker, tall, _)| room.has(sticker, *tall));
        let step = there.map(|(.., step)| Duration::from_millis(*step)).min();
        if let Some(step) = step.filter(|_| !HELD.get()) {
            weather::goes_on(step, window, cx);
        }
        // Those of a picture of a window are no one's to move.
        if small::clock().is_some() {
            return;
        }
        note_room(layer, Some(room));
        if layer == StickOn::Head {
            note_room(StickOn::Breakout, Some(room));
        }
    };
    let follow = move |_: Bounds<Pixels>, (): (), window: &mut Window, _: &mut App| {
        if with_pointer && !HELD.get() {
            window.on_mouse_event(|_: &MouseMoveEvent, phase, window, _| {
                if phase == DispatchPhase::Bubble {
                    window.refresh();
                }
            });
        }
    };
    let noted = canvas(note, follow).absolute().inset_0();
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
        one(&seen(sticker, cx), files, round, Part::Within, written, cx)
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
            HeadAt::Window => room_of(StickOn::Breakout)?.whole,
        };
        let drawn = out
            .iter()
            .filter_map(|sticker| one(sticker, None, Corners::default(), Part::Over, None, cx));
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

/// The first drawing of `sticker` where it shows one after another, as `ask` asks for a drawing of it: it stands in for one
/// that isn't made yet. The others are asked for here, before their turn comes. `None` for a sticker that shows one alone.
fn first_of(sticker: &Sticker, ask: &impl Fn(&Drawing) -> Asked, cx: &App) -> Option<(Asked, Drawing)> {
    sticker.frame_step()?;
    for next in sticker.frames.iter().filter_map(|frame| motif::drawing(frame, cx)) {
        own::picture_soon(&next, ask(&next), cx);
    }
    motif::drawing(&sticker.draw, cx).map(|first| (ask(&first), first))
}

/// A `part` of `sticker` in its place in the box this is put in, over all of it, under the `files` or behind what is `written`
/// there.
fn one(
    sticker: &Sticker,
    files: Option<&FilesAt>,
    round: Corners<Pixels>,
    part: Part,
    written: Option<Written>,
    cx: &App,
) -> Option<AnyElement> {
    let held = HELD.get();
    let time = if held { 0. } else { weather::time() };
    let sides = sides_of(sticker, cx);
    let (high, color) = (px(f32::from(sticker.size)), theme::ink(sticker.ink, cx));
    // How plain it is, how far it is turned and how large it is by now, wherever it is.
    let now = sticker.moved(time, 0., 0., 0.);
    let layer = div().absolute().inset_0().opacity(sticker.strength.share() * now.seen);
    // It goes with the files and the pointer while things move at all, and never in a picture of a window.
    let follows = !held && !sticker.parallax.is_none() && small::clock().is_none() && !cx.reduce_motion();
    // Where it is at rest, and where its middle is by now. None where there is no room for it.
    let places = {
        let (sticker, files) = (sticker.clone(), files.cloned());
        move |whole: Bounds<Pixels>, window: &Window| {
            let room = Room::of(whole, files.as_ref());
            let place = place_of(&sticker, room, sides);
            // One that goes by does that through all of it.
            let from_left = f32::from(place.left() - whole.left());
            let moved = sticker.moved(time, from_left, whole.size.width.into(), sides.width.into());
            let with = if follows {
                gone_with(&sticker, whole, window)
            } else {
                (0., 0.)
            };
            let middle = place.center() + point(px(moved.across + with.0), px(moved.down + with.1));
            room.has(&sticker, sides.height.into()).then_some((place, middle))
        }
    };
    let written = written.filter(|_| sticker.moves != Moves::Passes);
    // What it shows by now, where it shows one drawing after another.
    let shown = sticker.shown(time);
    if let Some(drawing) = motif::drawing(shown, cx) {
        // Its colors are those of the part of the window that this is made for.
        let pose = Pose::from(sticker);
        let ask = |drawing: &Drawing| Asked::of(drawing, (sides.width, sides.height), color, None, pose, cx);
        let asked = ask(&drawing);
        let first = first_of(sticker, &ask, cx);
        let seen = saturating_u8((sticker.strength.share() * 100.).round());
        let moves = sticker.moves != Moves::Still || follows;
        let turns = matches!(sticker.moves, Moves::Swings | Moves::Bobs);
        let sticker = sticker.clone();
        let paint = move |room: Bounds<Pixels>, (): (), window: &mut Window, cx: &mut App| {
            let Some((rests, middle)) = places(room, window) else {
                return;
            };
            let script = |asked: Asked| written.and_then(|written| written.over(rests, room, asked.device(), seen));
            let made = own::picture_soon(&drawing, asked.under(script(asked)), cx).or_else(|| {
                let (asked, first) = first.as_ref()?;
                own::picture_soon(first, asked.under(script(*asked)), cx)
            });
            let Some((picture, pose)) = made else {
                return;
            };
            // One that is still turned as it was goes about the same middle. What is over the edge of the room ends there, at
            // its round corners too.
            let own = sides_turned(&sticker, pose.turn, cx);
            let place = Bounds::centered_at(middle, size(own.width * now.scale, own.height * now.scale));
            let (room, round) = match part {
                Part::Within => (room, round),
                Part::Over => (over(room), Corners::default()),
            };
            let painted = if turns {
                window.paint_image_turned(room, place, round, radians(now.turn.to_radians()), &picture)
            } else if moves {
                window.paint_image_between_pixels(room, place, round, &picture)
            } else {
                window.paint_image(room, place, round_at(place, room, round), picture, 0, false)
            };
            if let Err(e) = painted {
                glint_core::crash::note(format_args!("can't draw a sticker: {e:#}"));
            }
        };
        return Some(layer.child(canvas(|_, _, _| (), paint).size_full()).into_any_element());
    }
    let (drawn, _) = motif::moved(shown, high, Pose::from(sticker), (now.turn, now.scale), color, cx)?;
    // Words are never quite as wide as their letters: they end where their spot is at the end.
    let ends = match sticker.at.at().0 {
        1 => None,
        side => Some((side == 2) != crate::i18n::is_rtl()),
    };
    let held = div().flex().w(sides.width).h(sides.height).child(drawn);
    let held = match ends {
        None => held.justify_center(),
        Some(true) => held.justify_end(),
        Some(false) => held,
    };
    // How much is left of it behind a line.
    let least = if matches!(sticker.draw, Motif::Words(_)) {
        0.
    } else {
        0.25
    };
    let make = move |room: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
        let (rests, middle) = places(room, window)?;
        let left = written.map_or(1., |written| written.leaves(rests, room));
        let place = Bounds::centered_at(middle, sides);
        let mut held = held.opacity(least + (1. - least) * left).into_any_element();
        held.prepaint_as_root(place.origin, sides.map(AvailableSpace::Definite), window, cx);
        Some(held)
    };
    let paint = |_: Bounds<Pixels>, held: Option<AnyElement>, window: &mut Window, cx: &mut App| {
        if let Some(mut held) = held {
            held.paint(window, cx);
        }
    };
    Some(layer.child(canvas(make, paint).size_full()).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use glint_model::store::Settings;
    use gpui_kit::TestAppContext;

    /// What is written on a head 600 wide and 130 high: a name in the middle of it, and facts under that.
    fn written(cx: &App) -> Written {
        let row =
            |left: f32, top: f32, wide: f32, high: f32| Bounds::new(point(px(left), px(top)), size(px(wide), px(high)));
        let lines = Lines {
            name: row(200., 40., 200., 50.),
            facts: Some(row(220., 96., 160., 18.)),
        };
        Written::of(lines, cx)
    }

    #[gpui_kit::test]
    fn a_picture_as_long_as_a_head_gives_way_in_the_rows_that_a_line_is_in(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        cx.update(|cx| {
            let room = Bounds::new(point(px(10.), px(20.)), size(px(600.), px(130.)));
            // An awning along the head's top, three thousand pixels long, of which a picture has two thousand and forty-eight.
            let awning = |high: f32| Bounds::new(room.origin, size(px(3000.), px(high)));
            let written = written(cx);
            let under = |high: f32, device: (u16, u16)| written.over(awning(high), room, device, 100);
            assert!(under(24., (2048, 24)).is_none(), "it ends far over the name");
            let script = under(100., (2048, 100)).expect("the name is on it");
            let (name, alone) = (script.name.expect("the name"), under(100., (3000, 100)));
            let alone = alone.and_then(|script| script.name).expect("the name");
            assert_eq!(name.down, alone.down, "down it has a pixel for each of the window's");
            assert_ne!(name.across, alone.across);
        });
    }

    #[gpui_kit::test]
    fn what_is_no_drawing_goes_back_as_a_line_comes_to_it(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        cx.update(|cx| {
            let room = Bounds::new(point(px(10.), px(20.)), size(px(600.), px(130.)));
            let left = |x: f32, y: f32| {
                let place = Bounds::new(room.origin + point(px(x), px(y)), size(px(60.), px(20.)));
                (written(cx).leaves(place, room) * 100.).round()
            };
            assert_eq!(left(20., 96.), 100., "far beside the facts");
            assert_eq!(left(153., 96.), 50., "seven pixels before they begin");
            assert_eq!(left(170., 96.), 0., "behind them");
            assert_eq!(left(270., 10.), 100., "over the name");
        });
    }

    #[test]
    fn a_sticker_is_where_its_spot_says_in_the_room_there_is() {
        let _guard = testing::lock();
        let sticker = Sticker {
            at: Spot::BottomEnd,
            x: 20,
            y: 10,
            ..Sticker::new(Motif::parse("cat").expect("a sign"))
        };
        let room = Bounds::new(point(px(100.), px(50.)), size(px(800.), px(600.)));
        let own = size(px(120.), px(120.));
        let place = place_of(&sticker, Room::all(room), own);
        assert_eq!(place.origin, point(px(760.), px(520.)));
        assert_eq!(place.size, own);
    }

    /// The light that falls out of a window in a head was on the sheet beside that, under the preview.
    #[gpui_kit::test]
    fn what_is_at_the_top_under_the_files_ends_where_their_head_does(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let box_of =
            |left: f32, top: f32, wide: f32, high: f32| Bounds::new(point(px(left), px(top)), size(px(wide), px(high)));
        let sheet = box_of(100., 50., 900., 600.);
        // Under a toolbar, with the preview beside them.
        let files = FilesAt::default();
        files.0.set(Some(box_of(100., 90., 600., 560.)));
        let sticker = |at| Sticker {
            at,
            x: 0,
            y: 0,
            ..Sticker::new(Motif::parse("cat").expect("a sign"))
        };
        let own = size(px(100.), px(80.));
        let places = || {
            let room = Room::of(sheet, Some(&files));
            [Spot::TopStart, Spot::Top, Spot::TopEnd, Spot::BottomEnd].map(|at| {
                let place = place_of(&sticker(at), room, own);
                (f32::from(place.left()), f32::from(place.top()))
            })
        };
        assert_eq!(places(), [(100., 50.), (350., 50.), (600., 50.), (900., 570.)]);
        testing::set_rtl(true);
        files.0.set(Some(box_of(400., 90., 600., 560.)));
        assert_eq!(places(), [(900., 50.), (650., 50.), (400., 50.), (100., 570.)]);
        testing::set_rtl(false);

        files.0.set(Some(box_of(100., 90., 600., 560.)));
        cx.update(|cx| {
            note_room(StickOn::Files, Some(Room::of(sheet, Some(&files))));
            let half = f32::from(sides_of(&sticker(Spot::Top), cx).width) / 2.;
            let put = |x: f32, y: f32| {
                let mut sticker = sticker(Spot::Middle);
                put_sticker(&mut sticker, point(px(x), px(y)), cx);
                let place = sticker_box(&sticker, cx).expect("there is a room");
                (sticker.at, f32::from(place.left()))
            };
            assert_eq!(put(560., 60.), (Spot::TopEnd, 560.), "where it was put");
            assert_eq!(put(560., 300.), (Spot::Middle, 560.));
            assert_eq!(
                put(900., 60.),
                (Spot::TopEnd, 700. - half),
                "half over the end of the head"
            );
            note_room(StickOn::Files, None);
        });
    }

    /// A sign stood in the mirror where it says something: a sticker with letters keeps its way, and its place alone is at the
    /// other side.
    #[gpui_kit::test]
    fn what_has_letters_in_it_never_looks_the_other_way(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let mut settings = Settings::default();
        settings.style.mirrors = Mirrors::All;
        cx.update(|cx| {
            theme::set_looks(cx, theme::Looks::from(&settings));
            theme::apply(cx);
            let stands = |mirrors, cx: &App| {
                let sticker = Sticker {
                    turn: 20,
                    mirrors,
                    ..Sticker::new(Motif::parse("cat").expect("a sign"))
                };
                let seen = seen(&sticker, cx);
                (seen.flip, seen.turn)
            };
            assert_eq!([stands(true, cx), stands(false, cx)], [(false, 20); 2]);
            testing::set_rtl(true);
            assert_eq!([stands(true, cx), stands(false, cx)], [(true, -20), (false, 20)]);
            testing::set_rtl(false);
        });
    }

    /// Those of a window are drawn by its own clock, and only as long as there is something that moves.
    #[gpui_kit::test]
    fn a_window_is_drawn_again_for_what_moves_and_has_room(cx: &mut TestAppContext) {
        struct Shows(Vec<Sticker>, usize);
        impl Render for Shows {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                self.1 += 1;
                div()
                    .size_full()
                    .children(stickers(&self.0, StickOn::Top, Corners::default(), cx))
            }
        }
        let _guard = testing::lock();
        cx.update(testing::init);
        let drawn = |moves, room, cx: &mut TestAppContext| {
            let sticker = Sticker {
                on: StickOn::Top,
                moves,
                room,
                ..Sticker::new(Motif::parse("cat").expect("a sign"))
            };
            let (view, window) = cx.add_window_view(|_, _| Shows(vec![sticker], 0));
            window.run_until_parked();
            window.update(|window, _| window.activate_window());
            window.run_until_parked();
            let before = view.read_with(window, |view, _| view.1);
            window.executor().advance_clock(Duration::from_millis(100));
            window.run_until_parked();
            view.read_with(window, |view, _| view.1) > before
        };
        assert!(drawn(Moves::Floats, 0, cx));
        assert!(!drawn(Moves::Still, 0, cx));
        assert!(!drawn(Moves::Floats, 4000, cx), "there is no room for it");
        hold_stickers(true);
        assert!(!drawn(Moves::Floats, 0, cx), "the pointer has hold of one");
        hold_stickers(false);
    }

    /// A candle flickers though it stays where it is, and what goes with the pointer is drawn again where that goes.
    #[gpui_kit::test]
    fn a_window_is_drawn_again_for_one_that_shows_another_drawing_or_goes_with_the_pointer(cx: &mut TestAppContext) {
        struct Shows(Vec<Sticker>, usize);
        impl Render for Shows {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                self.1 += 1;
                div()
                    .size_full()
                    .children(stickers(&self.0, StickOn::Top, Corners::default(), cx))
            }
        }
        let _guard = testing::lock();
        cx.update(testing::init);
        let cat = || Sticker {
            on: StickOn::Top,
            ..Sticker::new(Motif::parse("cat").expect("a sign"))
        };
        let flickers = Sticker {
            frames: [Motif::parse("dog").expect("a sign")].into_iter().collect(),
            fps: 8,
            ..cat()
        };
        assert_eq!((step_of(&cat()), step_of(&flickers)), (None, Some(125)));
        assert_eq!(flickers.shown(0.), &flickers.draw);
        assert_eq!(Some(flickers.shown(0.13)), flickers.frames.first());
        let with_pointer = Sticker {
            parallax: style::Parallax {
                pointer_x: 50,
                ..style::Parallax::default()
            },
            ..cat()
        };
        let drawn = |sticker: Sticker, moves_pointer: bool, cx: &mut TestAppContext| {
            let (view, window) = cx.add_window_view(|_, _| Shows(vec![sticker], 0));
            window.run_until_parked();
            window.update(|window, _| window.activate_window());
            window.run_until_parked();
            let before = view.read_with(window, |view, _| view.1);
            if moves_pointer {
                window.simulate_mouse_move(point(px(300.), px(200.)), None, gpui_kit::Modifiers::default());
            }
            window.executor().advance_clock(Duration::from_millis(200));
            window.run_until_parked();
            view.read_with(window, |view, _| view.1) > before
        };
        assert!(drawn(flickers, false, cx));
        assert!(!drawn(cat(), true, cx), "it goes with nothing");
        assert!(drawn(with_pointer.clone(), true, cx));
        assert!(!drawn(with_pointer.clone(), false, cx), "the pointer is where it was");
        cx.update(|cx| cx.set_reduce_motion(true));
        assert!(!drawn(with_pointer, true, cx), "nothing moves where animations are off");
        cx.update(|cx| cx.set_reduce_motion(false));
    }

    #[test]
    fn how_far_the_files_are_scrolled_is_news_once_for_each_window() {
        let id = |nth: u64| WindowId::from(nth);
        let mut all = Vec::new();
        assert!(!note_scrolled(&mut all, id(1), (0., 0.)), "they are where they begin");
        assert!(note_scrolled(&mut all, id(1), (0., 40.)));
        assert!(!note_scrolled(&mut all, id(1), (0., 40.)));
        assert!(
            note_scrolled(&mut all, id(2), (0., 40.)),
            "another window's are its own"
        );
        assert!(note_scrolled(&mut all, id(1), (0., 0.)));
        for nth in 3..40 {
            note_scrolled(&mut all, id(nth), (0., 1.));
        }
        assert_eq!(all.len(), WINDOWS);
        assert!(
            all.iter().all(|(window, _)| *window != id(1)),
            "the oldest are forgotten"
        );
    }

    /// A list that is scrolled down has an offset of less than nothing, and its files have gone up.
    #[gpui_kit::test]
    fn what_goes_with_the_files_goes_up_as_they_are_scrolled_down(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let goes_half = Sticker {
            parallax: style::Parallax {
                scroll_x: -50,
                scroll_y: 50,
                ..style::Parallax::default()
            },
            ..Sticker::new(Motif::parse("cat").expect("a sign"))
        };
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            let room = Bounds::new(point(px(0.), px(0.)), size(px(800.), px(600.)));
            files_scrolled(point(px(-10.), px(-40.)), window, cx);
            assert_eq!(
                scrolled(window),
                (10., 40.),
                "as far as they went, and no less than nothing"
            );
            assert_eq!(gone_with(&goes_half, room, window), (5., -20.));
            files_scrolled(point(px(0.), px(0.)), window, cx);
            assert_eq!(gone_with(&goes_half, room, window), (0., 0.));
        });
    }

    #[gpui_kit::test]
    fn what_swings_hangs_from_the_side_it_is_on_as_the_window_is_read(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        cx.update(|cx| {
            let hangs = Sticker {
                pivot: Spot::TopStart,
                moves: Moves::Swings,
                ..Sticker::new(Motif::parse("cat").expect("a sign"))
            };
            assert_eq!(seen(&hangs, cx).pivot, Spot::TopStart);
            testing::set_rtl(true);
            assert_eq!(seen(&hangs, cx).pivot, Spot::TopEnd);
            let middle = Sticker {
                pivot: Spot::Top,
                ..hangs.clone()
            };
            assert_eq!(seen(&middle, cx).pivot, Spot::Top);
            testing::set_rtl(false);
            // It is turned about that point: its middle goes the other way than its foot would.
            let swung = hangs.moved(1., 0., 800., 120.);
            assert!(swung.turn.abs() > 0.1 && (swung.scale - 1.).abs() < f32::EPSILON);
        });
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
    fn nothing_goes_out_of_a_head_that_has_no_stickers(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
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
        note_room(StickOn::Breakout, Some(Room::all(Bounds::default())));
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
