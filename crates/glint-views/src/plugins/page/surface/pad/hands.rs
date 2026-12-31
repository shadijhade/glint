//! What the pointer and the keys do on the board.

use super::Pad;
use crate::kit::prelude::*;
use crate::plugins::settles::is_meant;
use glint_model::num::nearest_f32;
use glint_model::style::craft::pad::{Area, Board, Corner, Shape, Spot, Tool};
use glint_model::style::craft::snap::{self, Frame, NEAR, Snap};
use std::rc::Rc;

/// How far a drag goes at least before a corner of a path is round, in pixels.
const BENDS: f64 = 3.;
/// How far an arrow key moves what is chosen with Shift, in pixels. Without it is one.
const STRIDE: f64 = 10.;
/// How much larger one press on Plus makes what is chosen.
const GROWS: f64 = 1.05;

/// What something is held by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Grip {
    /// All of it, to move it.
    Whole,
    /// One of its corners, to size it: whether that is at the right, and whether it is at the foot.
    Corner(bool, bool),
    /// The dot over it, to turn it.
    Turn,
}

/// What the pointer holds.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Held {
    /// The brush, which went along these.
    Brush(Vec<Spot>),
    /// A figure, which is drawn out from here.
    Figure(Spot),
    /// The corner of a path that was set last, which a curve is drawn out from.
    Corner,
    /// Pixels, or the rubber, which was here last.
    Goes(Spot),
    /// The shape that is chosen, by this and from here, and how it was then.
    Shape(Grip, Spot, Shape),
    /// The box that says something of the whole drawing, by this and from here, and where it was then.
    Area(Grip, Spot, Area),
}

impl Pad {
    /// How much of the drawing a pixel of the board is.
    pub(super) fn dot(&self) -> f64 {
        let wide = f64::from(self.area.get().size.width.max(px(1.)));
        self.now().view.wide / wide
    }

    /// What is at this place of the window on the drawing.
    fn spot(&self, position: Point<Pixels>) -> Spot {
        let (view, by, dot) = (self.now().view, position - self.area.get().origin, self.dot());
        (view.left + f64::from(by.x) * dot, view.top + f64::from(by.y) * dot)
    }

    /// How near the pointer has to come to something.
    fn near(&self) -> f64 {
        f64::from(NEAR) * self.dot()
    }

    pub(super) fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.takes_keyboard(window, cx);
        cx.stop_propagation();
        if !is_meant(("pad-board", cx.entity_id()), event.click_count, window) {
            return;
        }
        let at = self.spot(event.position);
        self.refusal = None;
        self.by = None;
        match self.tool {
            Tool::Select => self.takes_hold(at, cx),
            Tool::Brush => {
                self.held = Some(Held::Brush(vec![at]));
                self.strokes(&[at]);
            }
            Tool::Pen => self.sets_corner(at, event.click_count > 1, cx),
            Tool::Fill => {
                let mut board = Board::clone(&self.now());
                if self.hand.fills(&mut board, at, self.near()) {
                    self.goes(board, None, cx);
                }
            }
            Tool::Pixels | Tool::Rubber => {
                self.held = Some(Held::Goes(at));
                self.goes_over(at, at);
            }
            Tool::Line | Tool::Box | Tool::Oval | Tool::Corners | Tool::Star => self.held = Some(Held::Figure(at)),
        }
        cx.notify();
    }

    /// The keyboard is on the board, and stays there after a press on it.
    fn takes_keyboard(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.keyboard, cx);
        window.prevent_default();
    }

    /// What a press on a dot does: it takes hold of what is chosen by this.
    pub(super) fn grabs(grip: Grip, cx: &Context<Self>) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + use<> {
        let this = cx.weak_entity();
        move |event, window, cx| {
            cx.stop_propagation();
            this.update(cx, |this, cx| {
                this.takes_keyboard(window, cx);
                this.holds(grip, this.spot(event.position));
                cx.notify();
            })
            .ok();
        }
    }

    /// Takes hold of what is chosen by this.
    fn holds(&mut self, grip: Grip, at: Spot) {
        let board = self.now();
        self.held = match self.chosen.and_then(|nth| board.shapes.get(nth)) {
            Some(shape) => Some(Held::Shape(grip, at, shape.clone())),
            None => self.boxed().map(|area| Held::Area(grip, at, area)),
        };
    }

    /// What is at `at` is chosen and held: the shape in front there, or else the box of the drawing.
    fn takes_hold(&mut self, at: Spot, cx: &mut Context<Self>) {
        let nth = self.now().at(at, self.near());
        self.choose(nth, cx);
        let is_in = |area: Area| {
            let far = area.far();
            (area.left..=far.0).contains(&at.0) && (area.top..=far.1).contains(&at.1)
        };
        if nth.is_some() || self.boxed().is_some_and(is_in) {
            self.holds(Grip::Whole, at);
        }
    }

    /// The board is seen with what the brush leaves along `spots`.
    fn strokes(&mut self, spots: &[Spot]) {
        let stroke = self.hand.stroke(&self.now(), spots, self.dot());
        self.live = stroke.map(|stroke| Rc::new(self.with(stroke)));
    }

    /// Paints the pixels from one place to the other, or rubs out what is there.
    fn goes_over(&mut self, from: Spot, to: Spot) {
        let mut board = Board::clone(&self.seen());
        let is_changed = if self.tool == Tool::Rubber {
            self.hand.rubs(&mut board, from, to, self.near())
        } else {
            self.hand.paints(&mut board, from, to)
        };
        if is_changed {
            self.live = Some(Rc::new(board));
        }
    }

    /// Sets a corner of the path here. On the first one the path is closed, and the second press of two ends it.
    fn sets_corner(&mut self, at: Spot, is_last: bool, cx: &mut Context<Self>) {
        let near = self.near();
        let is_on = |corner: &Corner| (corner.at.0 - at.0).hypot(corner.at.1 - at.1) <= near;
        if self.corners.len() > 2 && self.corners.first().is_some_and(is_on) {
            return self.ends_path(true, cx);
        }
        if is_last {
            return self.ends_path(false, cx);
        }
        self.corners.push(Corner::at(at));
        self.held = Some(Held::Corner);
        self.sets_path(cx);
    }

    /// The board is seen with the path as far as its corners are set.
    pub(super) fn sets_path(&mut self, cx: &mut Context<Self>) {
        let path = self.hand.path(&self.now(), &self.corners, false);
        self.live = path.map(|path| Rc::new(self.with(path)));
        cx.notify();
    }

    /// The path is as it should be, and is a shape from now on. One of a single corner is none.
    pub(super) fn ends_path(&mut self, is_closed: bool, cx: &mut Context<Self>) {
        let corners = std::mem::take(&mut self.corners);
        if corners.is_empty() {
            return;
        }
        self.held = None;
        self.live = None;
        if let Some(path) = self.hand.path(&self.now(), &corners, is_closed) {
            self.goes(self.with(path), None, cx);
        }
        cx.notify();
    }

    pub(super) fn dragged(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let (at, keys) = (self.spot(event.position), event.modifiers);
        // Whatever is done meanwhile is done to the drawing as it was.
        let Some(mut held) = self.held.take() else {
            return;
        };
        match &mut held {
            Held::Brush(spots) => {
                spots.push(at);
                self.strokes(spots);
            }
            Held::Figure(from) => {
                let figure = self.hand.figure(self.tool, &self.now(), (*from, at), keys.shift);
                self.live = figure.map(|figure| Rc::new(self.with(figure)));
            }
            Held::Corner => {
                let near = BENDS * self.dot();
                if let Some(corner) = self.corners.last_mut() {
                    let is_far = (corner.at.0 - at.0).hypot(corner.at.1 - at.1) > near;
                    *corner = if is_far {
                        Corner::toward(corner.at, at)
                    } else {
                        Corner::at(corner.at)
                    };
                }
                self.sets_path(cx);
            }
            Held::Goes(from) => {
                let from = std::mem::replace(from, at);
                self.goes_over(from, at);
            }
            Held::Shape(grip, from, was) => {
                let shape = self.dragged_shape(was, (*grip, *from, at), keys);
                let mut board = Board::clone(&self.now());
                if let Some(there) = self.chosen.and_then(|nth| board.shapes.get_mut(nth)) {
                    *there = shape;
                    self.live = Some(Rc::new(board));
                }
            }
            Held::Area(grip, from, was) => {
                let area = match *grip {
                    Grip::Corner(right, foot) => sized(*was, (right, foot), at, (keys.shift, self.dot())),
                    Grip::Whole | Grip::Turn => {
                        let by = self.snapped(*was, (at.0 - from.0, at.1 - from.1), None, keys.alt);
                        moved(*was, by)
                    }
                };
                let area = kept_in(area, self.now().view, *grip == Grip::Whole);
                self.live = Some(Rc::new(self.with_box(area)));
            }
        }
        self.held = Some(held);
        cx.notify();
    }

    /// `was` as it is once what it is held by went from one place to the other.
    fn dragged_shape(&mut self, was: &Shape, (grip, from, at): (Grip, Spot, Spot), keys: Modifiers) -> Shape {
        let Some(area) = was.area() else {
            return was.clone();
        };
        let by = (at.0 - from.0, at.1 - from.1);
        match grip {
            Grip::Whole => match self.cells_by(was, by) {
                Some(by) => was.moved(by),
                None => was.moved(self.snapped(area, by, self.chosen, keys.alt)),
            },
            Grip::Corner(right, foot) => was.sized(sized(area, (right, foot), at, (keys.shift, self.dot()))),
            Grip::Turn => {
                let middle = area.middle();
                let angle = |spot: Spot| (spot.1 - middle.1).atan2(spot.0 - middle.0);
                was.turned(held_turn((angle(at) - angle(from)).to_degrees(), keys.shift))
            }
        }
    }

    /// `by` in whole cells of the grid, where `shape` is made of those.
    fn cells_by(&self, shape: &Shape, by: Spot) -> Option<Spot> {
        let grid = self.hand.grid(&self.now());
        grid.cells(shape)?;
        let side = grid.area((0, 0)).wide;
        Some(((by.0 / side).round() * side, (by.1 / side).round() * side))
    }

    /// How far something in the box `area` goes that is moved so far: a little more or less where one of its sides or its
    /// middle comes near to a line of the drawing or of another shape than the one of this number. With Alt held it is
    /// `free`.
    fn snapped(&mut self, area: Area, by: Spot, nth: Option<usize>, free: bool) -> Spot {
        let (board, dot) = (self.now(), self.dot());
        let view = board.view;
        let frame = |area: Area| Frame {
            left: nearest_f32((area.left - view.left) / dot),
            top: nearest_f32((area.top - view.top) / dot),
            wide: nearest_f32(area.wide / dot),
            high: nearest_f32(area.high / dot),
        };
        self.snap = if free {
            Snap::default()
        } else {
            let others = board.shapes.iter().enumerate().filter(|(other, _)| Some(*other) != nth);
            let others = others.filter_map(|(_, shape)| shape.area());
            let all: Vec<Frame> = std::iter::once(view).chain(others).map(frame).collect();
            snap::to_lines(frame(moved(area, by)), &all)
        };
        let more = |by: f32| f64::from(by) * dot;
        (by.0 + more(self.snap.by.0), by.1 + more(self.snap.by.1))
    }

    /// The pointer has let go: what was drawn is a step.
    pub(super) fn lets_go_of(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(held) = self.held.take() else {
            return;
        };
        self.snap = Snap::default();
        // The corners of a path are set one by one.
        if held != Held::Corner
            && let Some(board) = self.live.take()
        {
            self.goes(Rc::unwrap_or_clone(board), None, cx);
        }
        cx.notify();
    }

    /// The keys with the keyboard on the board. The arrows move what is chosen, or the cell that Space draws in.
    pub(super) fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keys = event.keystroke.modifiers;
        let is_plain = !keys.control && !keys.alt && !keys.platform;
        let far = if keys.shift { STRIDE } else { 1. };
        let is_taken = match event.keystroke.key.as_str() {
            "d" if keys.control && !keys.alt && !keys.shift => self.doubles(cx),
            _ if !is_plain => false,
            "escape" => self.lets_go(cx),
            "delete" | "backspace" => self.removes(cx),
            "enter" if !self.corners.is_empty() => {
                self.ends_path(false, cx);
                true
            }
            "enter" | "space" => self.does(keys.shift, cx),
            "left" => self.walks((-far, 0.), cx),
            "right" => self.walks((far, 0.), cx),
            "up" => self.walks((0., -far), cx),
            "down" => self.walks((0., far), cx),
            "+" | "=" => self.grows(GROWS, cx),
            "-" => self.grows(1. / GROWS, cx),
            _ => false,
        };
        if is_taken {
            cx.stop_propagation();
        }
    }

    /// Whether the tool goes by the cell that the keyboard is on.
    pub(super) const fn has_cell(&self) -> bool {
        matches!(self.tool, Tool::Pixels | Tool::Fill | Tool::Rubber | Tool::Pen)
    }

    /// An arrow key. Whether there is anything that it moves.
    fn walks(&mut self, by: Spot, cx: &mut Context<Self>) -> bool {
        let board = self.now();
        if self.has_cell() {
            let (across, down) = self.hand.grid(&board).sides();
            let step = |at: u16, by: f64, count: u16| {
                let to = (f64::from(at) + by).clamp(0., f64::from(count.saturating_sub(1)));
                glint_model::num::saturating_u16(to)
            };
            self.cell = (step(self.cell.0, by.0, across), step(self.cell.1, by.1, down));
            cx.notify();
            return true;
        }
        if self.tool != Tool::Select {
            return false;
        }
        let dot = self.dot();
        let way = (by.0 * dot, by.1 * dot);
        if let Some(shape) = self.chosen.and_then(|nth| board.shapes.get(nth)) {
            let side = self.hand.grid(&board).area((0, 0)).wide;
            // Pixels go from cell to cell.
            let way = self.cells_by(shape, (by.0 * side, by.1 * side)).unwrap_or(way);
            self.change(Some("pad-walk"), |shape| *shape = shape.moved(way), cx);
            return true;
        }
        let Some(area) = self.boxed() else {
            return false;
        };
        let area = kept_in(moved(area, way), board.view, true);
        self.goes(self.with_box(area), Some("pad-walk"), cx);
        true
    }

    /// Makes what is chosen so many times as large, round its middle. Whether there is anything.
    fn grows(&mut self, by: f64, cx: &mut Context<Self>) -> bool {
        if self.tool != Tool::Select {
            return false;
        }
        let grown = |area: Area| Area {
            left: area.left - area.wide * (by - 1.) / 2.,
            top: area.top - area.high * (by - 1.) / 2.,
            wide: area.wide * by,
            high: area.high * by,
        };
        let board = self.now();
        if let Some(shape) = self.chosen.and_then(|nth| board.shapes.get(nth)) {
            if let Some(area) = shape.area() {
                self.change(Some("pad-grow"), |shape| *shape = shape.sized(grown(area)), cx);
            }
            return true;
        }
        let Some(area) = self.boxed() else {
            return false;
        };
        self.goes(
            self.with_box(kept_in(grown(area), board.view, false)),
            Some("pad-grow"),
            cx,
        );
        true
    }

    /// Enter or Space: the tool does what it does where the keyboard is. One that takes hold of shapes goes on to the next,
    /// or `back` to the one before, and one that draws a figure puts it in the middle, to be moved from there. Whether it
    /// does anything.
    fn does(&mut self, back: bool, cx: &mut Context<Self>) -> bool {
        let mut board = Board::clone(&self.now());
        let at = self.hand.grid(&board).middle(self.cell);
        let is_changed = match self.tool {
            Tool::Select => {
                let count = board.shapes.len();
                let next = match (self.chosen, back) {
                    (None, false) => Some(0),
                    (None, true) => count.checked_sub(1),
                    (Some(nth), false) => Some(nth + 1),
                    (Some(nth), true) => nth.checked_sub(1),
                };
                self.choose(next.filter(|next| *next < count), cx);
                return true;
            }
            Tool::Brush => return false,
            Tool::Pen => {
                self.sets_corner(at, false, cx);
                self.held = None;
                return true;
            }
            Tool::Pixels => self.hand.paints(&mut board, at, at),
            Tool::Fill => self.hand.fills(&mut board, at, self.near()),
            Tool::Rubber => self.hand.rubs(&mut board, at, at, self.near()),
            Tool::Line | Tool::Box | Tool::Oval | Tool::Corners | Tool::Star => {
                let Some(figure) = self.hand.figure_in_middle(self.tool, &board) else {
                    return false;
                };
                let nth = board.put(figure);
                self.goes(board, None, cx);
                self.tool = Tool::Select;
                self.choose(Some(nth), cx);
                return true;
            }
        };
        if is_changed {
            self.goes(board, None, cx);
        }
        true
    }

    /// One more of the chosen shape, a little further, which is chosen from then on. Whether there is a chosen one.
    pub(super) fn doubles(&mut self, cx: &mut Context<Self>) -> bool {
        let mut board = Board::clone(&self.now());
        let Some(shape) = self.chosen.and_then(|nth| board.shapes.get(nth)) else {
            return false;
        };
        let far = STRIDE * self.dot();
        let by = self.cells_by(shape, (far, far)).unwrap_or((far, far));
        let nth = board.put(shape.moved(by));
        self.goes(board, None, cx);
        self.choose(Some(nth), cx);
        true
    }

    /// Takes the chosen shape off. With a path that is being set, that is gone. Whether there was either.
    pub(super) fn removes(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.corners.is_empty() {
            self.goes_back(true, cx);
            return true;
        }
        let Some(nth) = self.chosen.take() else {
            return false;
        };
        let mut board = Board::clone(&self.now());
        board.take(nth);
        self.goes(board, None, cx);
        true
    }

    /// Has the chosen shape one place further in front, or behind.
    pub(super) fn brings(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(nth) = self.chosen {
            let mut board = Board::clone(&self.now());
            self.chosen = Some(board.bring(nth, forward));
            self.goes(board, None, cx);
        }
    }
}

/// `area` so much further.
const fn moved(area: Area, by: Spot) -> Area {
    Area {
        left: area.left + by.0,
        top: area.top + by.1,
        ..area
    }
}

/// `area` with its corner at the right or not, and at the foot or not, brought to `at`. `even` keeps the two sides as they
/// are to each other, and no side is shorter than `least`.
fn sized(area: Area, (right, foot): (bool, bool), at: Spot, (even, least): (bool, f64)) -> Area {
    let far = area.far();
    let fixed = (
        if right { area.left } else { far.0 },
        if foot { area.top } else { far.1 },
    );
    let long = |at: f64, fixed: f64, is_after: bool| (if is_after { at - fixed } else { fixed - at }).max(least);
    let (mut wide, mut high) = (long(at.0, fixed.0, right), long(at.1, fixed.1, foot));
    if even && area.wide > 0. && area.high > 0. {
        let by = (wide / area.wide).max(high / area.high);
        (wide, high) = (area.wide * by, area.high * by);
    }
    // A line that goes straight across has no height to be sized.
    let wide = if area.wide > 0. { wide } else { 0. };
    let high = if area.high > 0. { high } else { 0. };
    let to = (
        fixed.0 + if right { wide } else { -wide },
        fixed.1 + if foot { high } else { -high },
    );
    Area::between(fixed, to)
}

/// `area` as far as `view` goes. One that is `moved` stays as large as it is.
fn kept_in(area: Area, view: Area, moved: bool) -> Area {
    let ((left, top), (right, foot)) = ((view.left, view.top), view.far());
    if moved {
        let at = |at: f64, long: f64, from: f64, to: f64| at.clamp(from, (to - long).max(from));
        return Area {
            left: at(area.left, area.wide, left, right),
            top: at(area.top, area.high, top, foot),
            ..area
        };
    }
    let far = area.far();
    Area::between(
        (area.left.clamp(left, right), area.top.clamp(top, foot)),
        (far.0.clamp(left, right), far.1.clamp(top, foot)),
    )
}

/// So many degrees round, or a quarter of a turn where it is near to one. `stepped` it goes by fifteen degrees.
fn held_turn(degrees: f64, stepped: bool) -> f64 {
    /// How near.
    const NEAR: f64 = 4.;
    let nearest = |step: f64| (degrees / step).round() * step;
    if stepped {
        nearest(15.)
    } else if (degrees - nearest(90.)).abs() <= NEAR {
        nearest(90.)
    } else {
        degrees
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Area = Area {
        left: 10.,
        top: 10.,
        wide: 20.,
        high: 10.,
    };

    #[test]
    fn a_box_is_sized_by_any_of_its_corners() {
        let of = |corner, at, even| sized(AREA, corner, at, (even, 1.));
        assert_eq!(
            of((true, true), (50., 30.), false),
            Area::between((10., 10.), (50., 30.))
        );
        assert_eq!(of((false, false), (5., 0.), false), Area::between((5., 0.), (30., 20.)));
        // As wide to its height as it was, and as large as the longer way asks for.
        assert_eq!(
            of((true, true), (50., 12.), true),
            Area::between((10., 10.), (50., 30.))
        );
        // It is never turned inside out.
        assert_eq!(
            of((true, false), (0., 90.), false),
            Area::between((10., 19.), (11., 20.))
        );
        let line = Area { high: 0., ..AREA };
        let long = sized(line, (true, true), (40., 90.), (false, 1.));
        assert_eq!((long.wide, long.high), (30., 0.));
    }

    #[test]
    fn a_box_stays_on_the_drawing() {
        let view = Area::between((0., 0.), (48., 48.));
        let far = moved(AREA, (100., -100.));
        assert_eq!(
            kept_in(far, view, true),
            Area {
                left: 28.,
                top: 0.,
                ..AREA
            }
        );
        let large = Area::between((-10., 20.), (60., 30.));
        assert_eq!(kept_in(large, view, false), Area::between((0., 20.), (48., 30.)));
    }

    #[test]
    fn a_quarter_of_a_turn_holds() {
        let turns =
            [(87., false), (80., false), (80., true), (-93., false)].map(|(by, stepped)| held_turn(by, stepped));
        assert_eq!(turns, [90., 80., 75., -90.]);
    }
}
