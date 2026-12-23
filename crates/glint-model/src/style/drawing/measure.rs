//! How large the parts of a drawing are where they are drawn, and what it takes to draw them.
//!
//! What makes a picture of a drawing does as it is told, and a few lines can tell it to draw each other thousands of
//! times, to cut a curve into millions of pieces because it is so large, or to hold more sheets at a time than there is
//! memory for. So all of that is counted here before it is tried.

use super::kinds::Kind;
use super::links::Stay;
use super::outline::{Bounds, bends, length, walk};
use super::paint::Flat;
use super::parts::Part;
use super::place::{Matrix, View, origin, turned_round};
use crate::num::nearest_f64;

/// The most elements it takes to draw one, those that are drawn again counted each time.
const MOST_DRAWN: f64 = 20_000.;
/// How deep they are in each other then, at most.
const DEEPEST_DRAWN: usize = 64;
/// How many bytes of path data count for an element more.
const BYTES_FOR_AN_ELEMENT: f64 = 200.;
/// For how many elements one counts that needs a sheet of its own to be drawn on: one that shows through, or that is
/// cut.
const COST_OF_A_SHEET: f64 = 10.;
/// How many times as wide and as high as the drawing a sheet gets at most, whatever is on it.
const WIDEST_SHEET: f64 = 5.;
/// The most sheets that are needed at a time, each as large as the drawing. Behind a large window one takes 26 MB.
const MOST_SHEETS: f64 = 32.;
/// How many times all of the drawing can be painted over.
const MOST_PAINTED: f64 = 1_000.;
/// How many colors of a gradient count for painting once more: each is looked at for each point.
const COLORS_FOR_A_COAT: f64 = 4.;
/// How many times as large as the drawing a curve can be, its line with it. A picture is made with numbers of seven
/// digits, and past that they no longer tell where a curve goes.
const LARGEST_CURVE: f64 = 500.;
/// How many times as large as it says a part can be drawn.
const LARGEST_SCALE: f64 = 1e9;
/// The most dashes in all the lines of a drawing.
const MOST_DASHES: f64 = 200_000.;
/// How many times as long as the drawing all the lines can be together that are drawn in dashes.
const LONGEST_DASHED: f64 = 10_000.;
/// How small a mask can be, for how far it is from the start of the plane, and still be told from one that is nowhere.
const SMALLEST_MASK: f64 = 1e-5;

/// How the lines of a part are drawn.
#[derive(Debug, Clone, Copy, Default)]
struct Pen {
    /// Whether they are at all.
    draws: bool,
    /// How thick they are.
    width: f64,
    /// How many dashes there are in a unit of one. Nothing for a line without gaps.
    dashes: f64,
}

/// How a part is drawn, in all the places where it is.
#[derive(Debug, Clone, Copy, Default)]
struct Drawn {
    /// How many places those are.
    times: f64,
    /// How deep it is in others, at most.
    depth: usize,
    /// How many times as large as it says, at most.
    scale: f64,
    /// How many sheets as large as the drawing are in use while it is drawn, at most.
    sheets: f64,
    /// How large each sheet is at least that it takes itself. What cuts something needs sheets as large as that.
    sheet: f64,
    /// The pen of what it is in.
    pen: Pen,
}

/// All it takes to draw a drawing.
#[derive(Debug, Default)]
struct Work {
    /// How many elements are drawn.
    elements: f64,
    /// How many dashes.
    dashes: f64,
    /// How many times as long as the drawing the lines are together that have dashes.
    dashed: f64,
    /// How many times all of the drawing is painted over, taken together.
    painted: f64,
}

impl Pen {
    /// The one a drawing begins with.
    const FIRST: Self = Self {
        draws: false,
        width: 1.,
        dashes: 0.,
    };

    /// It with what `part` says of it.
    fn held_by(self, part: &Part, view: View) -> Self {
        let row = part.said("stroke-dasharray");
        Self {
            draws: match part.stroke.flat {
                Some(flat) => flat != Flat::Nothing,
                None => self.draws || part.stroke.gradient.to.is_some(),
            },
            width: part.long("stroke-width", view.diagonal()).unwrap_or(self.width),
            dashes: if row.is_empty() {
                self.dashes
            } else {
                dashes_in_a_unit(row)
            },
        }
    }
}

impl Drawn {
    /// Takes in one more place where it is drawn.
    fn take(&mut self, place: Self) {
        self.times += place.times;
        self.depth = self.depth.max(place.depth);
        self.scale = self.scale.max(place.scale);
        self.sheets = self.sheets.max(place.sheets);
        self.sheet = self.sheet.max(place.sheet);
        self.pen = Pen {
            draws: self.pen.draws || place.pen.draws,
            width: self.pen.width.max(place.pen.width),
            dashes: self.pen.dashes.max(place.pen.dashes),
        };
    }
}

impl Work {
    /// Whether it is little enough to be done.
    fn is_done_soon(&self) -> bool {
        self.elements <= MOST_DRAWN
            && self.dashes <= MOST_DASHES
            && self.dashed <= LONGEST_DASHED
            && self.painted <= MOST_PAINTED
    }
}

/// Settles the transforms that turn round a point of what they move, now that it is known what that is.
pub(super) fn settle_turns(parts: &mut [Part], inside: &[Vec<usize>], order: &[usize], view: View) {
    if parts.iter().any(|part| part.around.is_some()) {
        let there = vec![true; parts.len()];
        boxes(parts, inside, order, &there, view);
    }
}

/// The box round what each part draws, in the units it is drawn in, before its own transform moves it. Only what is
/// `there` counts. A transform that turns round a point of such a box is settled on the way.
pub(super) fn boxes(
    parts: &mut [Part],
    inside: &[Vec<usize>],
    order: &[usize],
    there: &[bool],
    view: View,
) -> Vec<Bounds> {
    let mut boxes = vec![Bounds::NOTHING; parts.len()];
    for &index in order {
        let part = &parts[index];
        let mut bounds = Bounds::NOTHING;
        walk(part.steps(view), |point, _| bounds.take(point));
        let drawn = inside[index].iter().filter(|child| parts[**child].kind.is_drawn());
        let drawn = drawn.map(|child| (*child, Matrix::STILL));
        let again = part.again().map(|to| (to, put(part, &parts[to], view)));
        for (child, put) in drawn.chain(again).filter(|(child, _)| there[*child]) {
            let moved = put.after(parts[child].matrix());
            for corner in boxes[child].corners().into_iter().flatten() {
                bounds.take(moved.bring(corner));
            }
        }
        if let Some(around) = parts[index].around.take()
            && let Some((corner, size)) = bounds.sized()
            && let Some(point) = origin(&around, corner, size)
            && let Some(text) = turned_round(parts[index].said("transform"), point)
        {
            parts[index].say("transform", text);
        }
        boxes[index] = bounds;
    }
    boxes
}

/// Where `user` puts `what`, which it draws again.
fn put(user: &Part, what: &Part, view: View) -> Matrix {
    let (width, height) = view.size;
    let corner = (
        user.long("x", width).unwrap_or_default(),
        user.long("y", height).unwrap_or_default(),
    );
    match View::read(what.said("viewBox")) {
        Some(shown) => {
            let size = (
                user.long("width", width).unwrap_or(width),
                user.long("height", height).unwrap_or(height),
            );
            shown.into_box(corner, size, what.said("preserveAspectRatio"))
        }
        None => Matrix::to(corner),
    }
}

/// Lets a mask no longer say where it is, where it says so in parts of the box round what it is for and those come to
/// nothing there. What makes a picture stops at a mask that is nowhere. `boxes` are those of the parts that are
/// `there`.
pub(super) fn settle_regions(parts: &mut [Part], there: &[bool], boxes: &[Bounds]) {
    // Where one starts in the box, and how large it is, when it doesn't say.
    const USUAL: (f64, f64) = (-0.1, 1.2);
    for index in 0..parts.len() {
        let Some(to) = parts[index].mask.to.filter(|_| there[index]) else {
            continue;
        };
        let mask = &parts[to];
        let is_there = |from: &str, long: &str, corner: f64, size: f64| {
            let from = mask.long(from, 1.).unwrap_or(USUAL.0) * size;
            let long = mask.long(long, 1.).unwrap_or(USUAL.1) * size;
            long > SMALLEST_MASK * (corner.abs() + from.abs())
        };
        let has_room = boxes[index].sized().is_some_and(|(corner, size)| {
            is_there("x", "width", corner.0, size.0) && is_there("y", "height", corner.1, size.1)
        });
        // Without a word on its units they are those of the box.
        if !has_room && mask.said("maskUnits").is_empty() {
            for name in ["x", "y", "width", "height"] {
                parts[to].say(name, String::new());
            }
        }
    }
}

/// Whether what stays of a drawing that shows `view` can be drawn: it takes neither too long nor too much room, and
/// nothing in it is too large to be counted with. `boxes` are those of its parts.
pub(super) fn can_be_drawn(
    parts: &[Part],
    inside: &[Vec<usize>],
    order: &[usize],
    stay: &[Stay],
    boxes: &[Bounds],
    view: View,
) -> bool {
    let whole = view.size.0.max(view.size.1);
    // The pen each part has where it stands, which is the one a mask has wherever it is used.
    let mut pens: Vec<Pen> = Vec::with_capacity(parts.len());
    for part in parts {
        let above = part.within.map_or(Pen::FIRST, |within| pens[within]);
        pens.push(above.held_by(part, view));
    }
    let gradients = parts.iter().zip(inside).filter(|(part, _)| part.kind.is_gradient());
    let colors = gradients.map(|(_, stops)| stops.len()).max().unwrap_or_default();
    let coat = 1. + nearest_f64(colors) / COLORS_FOR_A_COAT;
    let mut work = Work::default();
    let mut drawn = vec![Drawn::default(); parts.len()];
    drawn[0] = Drawn {
        times: 1.,
        scale: 1.,
        pen: Pen::FIRST,
        ..Drawn::default()
    };
    // Each part comes after all that it is in and all that draws it again.
    for &index in order.iter().rev() {
        let (part, place) = (&parts[index], drawn[index]);
        if stay[index] != Stay::Whole || place.times == 0. {
            continue;
        }
        let size = boxes[index].longest();
        let scale = place.scale * part.matrix().stretch();
        let pen = place.pen.held_by(part, view);
        let wide = (size * scale / whole).min(WIDEST_SHEET);
        let sheet = (wide * wide).max(place.sheet);
        let sheets = nearest_f64(part.sheets());
        let inner = Drawn {
            depth: place.depth + 1,
            scale,
            sheets: place.sheets + sheets * sheet,
            pen,
            ..place
        };
        let data = nearest_f64(part.said("d").len() + part.said("points").len());
        let one = 1. + data / BYTES_FOR_AN_ELEMENT + sheets * COST_OF_A_SHEET * sheet.sqrt().max(1.);
        work.elements += place.times * one;
        let steps = part.steps(view);
        if pen.draws && pen.dashes > 0. {
            let long = place.times * length(steps.iter().copied());
            work.dashes += long * pen.dashes;
            work.dashed += long * scale / whole;
        }
        let bent = part.is_rounded() || steps.iter().any(|(letter, _)| bends(*letter));
        let line = if pen.draws { pen.width } else { 0. };
        if part.kind.is_shape() {
            let over = |side: f64| ((side + line) * scale / whole).min(1.);
            let (wide, high) = boxes[index].sized().map_or((0., 0.), |(_, size)| size);
            work.painted += place.times * over(wide) * over(high) * coat;
        }
        let curve = if bent { (size + line) * scale / whole } else { 0. };
        let fits = scale <= LARGEST_SCALE
            && curve <= LARGEST_CURVE
            && inner.depth <= DEEPEST_DRAWN
            && inner.sheets <= MOST_SHEETS
            && work.is_done_soon();
        if !fits {
            return false;
        }
        for child in inside[index].iter().filter(|child| parts[**child].kind.is_drawn()) {
            drawn[*child].take(inner);
        }
        if let Some(to) = part.again() {
            let scale = scale * put(part, &parts[to], view).stretch();
            drawn[to].take(Drawn { scale, ..inner });
        }
        // What cuts it is measured in its units, or in the box round it.
        let within = |to: usize, units: &str| {
            if parts[to].said(units).is_empty() {
                scale
            } else {
                scale * size
            }
        };
        if let Some(to) = part.clip.to {
            drawn[to].take(Drawn {
                scale: within(to, "clipPathUnits"),
                sheet,
                pen: Pen::default(),
                ..inner
            });
        }
        if let Some(to) = part.mask.to {
            drawn[to].take(Drawn {
                scale: within(to, "maskContentUnits"),
                sheet,
                pen: parts[to].within.map_or(Pen::FIRST, |within| pens[within]),
                ..inner
            });
        }
    }
    true
}

impl Part {
    /// How many sheets it takes to draw it, besides those for what is in it.
    fn sheets(&self) -> usize {
        let needs = [
            !self.said("opacity").is_empty(),
            self.clip.to.is_some(),
            self.mask.to.is_some(),
            // What is past the box of one of these is cut off.
            self.kind == Kind::Symbol,
        ];
        needs.iter().filter(|needs| **needs).count()
    }

    /// Whether it is a shape that says a radius to each side: an ellipse, or a rectangle with round corners.
    fn is_rounded(&self) -> bool {
        self.kind.is_shape() && ["rx", "ry"].iter().any(|name| !self.said(name).is_empty())
    }
}

/// How many dashes there are in a unit of a line that is drawn in the dashes `row` says.
fn dashes_in_a_unit(row: &str) -> f64 {
    let lengths: Vec<f64> = row.split(' ').filter_map(|length| length.parse().ok()).collect();
    let long: f64 = lengths.iter().sum();
    if long > 0. {
        nearest_f64(lengths.len()) / 2. / long
    } else {
        0.
    }
}
