//! The map of an underground that there is nowhere: lines in all colors that run side by side, part and meet again.

use super::maker::{HEAD, How, Maker, SCENE, Use, behind_name, behind_window, slider};
use super::svg::{Pen, Point, path, pen, tag};
use crate::making::chance::{Dice, dice_of};
use crate::making::js;
use crate::making::math;
use crate::{english, says};
use std::f64::consts::PI;

/// Draws the map of an underground.
pub static METRO: Maker = Maker {
    id: "metro",
    label: english!("Underground map"),
    detail: english!("Colored lines with their stations"),
    uses: &[Use::Scene, Use::Head],
    sliders: &[
        slider("lines", english!("Lines"), 2.0, 10.0, 7.0),
        slider("thick", english!("Thickness"), 0.0, 100.0, 40.0),
        slider("stations", english!("Stations"), 0.0, 100.0, 55.0),
        slider("bends", english!("Soft bends"), 0.0, 100.0, 50.0),
    ],
    drawn: draw,
};

fn draw(how: &How) -> String {
    let lines = how.value("lines");
    let mut throws = dice_of(&format!("{} map", js::text(how.seed)));
    if how.what == Use::Head {
        let x = throws.between(1380.0, 1480.0);
        let main = Bundle {
            x,
            y: 50.0,
            way: 0.0,
            long: throws.between(1780.0, 1880.0) - x,
            lines,
        };
        // There is room for seven lines. More of them are thinner.
        let thick = (5.0 + how.value("thick") * 0.06) * 1.0_f64.min(7.0 / lines);
        return behind_name("", &[map(&[main], how, thick, 0.55)]);
    }
    let (x, y) = (throws.between(1120.0, 1320.0), throws.between(520.0, 700.0));
    let many = (lines / 2.0).ceil();
    let (back, up) = (throws.between(300.0, 480.0), throws.between(130.0, 240.0));
    let bundles = [
        Bundle {
            x: x - back,
            y,
            way: 0.0,
            long: back + throws.between(90.0, 170.0),
            lines: many,
        },
        Bundle {
            x,
            y: y - up,
            way: 2.0,
            long: up + throws.between(90.0, 170.0),
            lines: lines - many,
        },
    ];
    let water = river(&mut throws);
    behind_window("", &[water, map(&bundles, how, 9.0 + how.value("thick") * 0.14, 1.0)])
}

/// Lines that run side by side for a while.
#[derive(Clone, Copy)]
struct Bundle {
    x: f64,
    y: f64,
    /// Which way they go from there, in eighths of a turn: 0 is to the right, and 2 is down.
    way: f64,
    long: f64,
    /// How many there are.
    lines: f64,
}

/// The color of each line. There are as many as there can be lines.
const COLORS: [&str; 10] = [
    "@accent", "@folder", "@teal", "@pink", "@green", "@purple", "@red", "@blue", "@orange", "@yellow",
];

/// A step so many eighths of a turn from the right.
fn step_of(way: f64) -> Point {
    [math::cos((way * PI) / 4.0), math::sin((way * PI) / 4.0)]
}

fn add([x, y]: Point, [to_x, to_y]: Point, far: f64) -> Point {
    [x + to_x * far, y + to_y * far]
}

/// How far one of so many lines is from the middle of them.
fn aside_of(line: f64, lines: f64, gap: f64) -> f64 {
    (line - (lines - 1.0) / 2.0) * gap
}

fn map(bundles: &[Bundle], how: &How, thick: f64, scale: f64) -> String {
    let (wide, high) = if how.what == Use::Head {
        (HEAD.wide, HEAD.high)
    } else {
        (SCENE.wide, SCENE.high)
    };
    let is_in = |[x, y]: Point| x >= -40.0 && y >= -40.0 && x <= wide + 40.0 && y <= high + 40.0;
    let gap = thick * 1.45;
    // Without stations it is farther to the next one than any line goes.
    let apart = if how.value("stations") > 0.0 {
        (230.0 - how.value("stations") * 1.5) * scale
    } else {
        f64::INFINITY
    };
    let mut lines: Vec<String> = Vec::new();
    let mut stops: Vec<(Option<&str>, Pen)> = Vec::new();
    let mut signs = pen();
    for (nth, bundle) in bundles.iter().enumerate() {
        let mut throws = dice_of(&format!("{} bundle {nth}", js::text(how.seed)));
        let [end_x, end_y] = add([bundle.x, bundle.y], step_of(bundle.way), bundle.long);
        let end = Bundle {
            x: end_x,
            y: end_y,
            ..*bundle
        };
        let ahead = ends_of(&mut throws, &end, gap, scale);
        let back = Bundle {
            way: bundle.way + 4.0,
            ..*bundle
        };
        let behind = ends_of(&mut throws, &back, gap, scale);
        changes(&mut signs, &mut throws, bundle, gap, apart * 1.2);
        let mut line = 0.0;
        while line < bundle.lines {
            let (one, mut other) = (ahead(line), behind(bundle.lines - 1.0 - line));
            let stroke = COLORS.get(lines.len()).copied();
            let mut dots = pen();
            for [x, y] in [stations_on(&one, apart, is_in), stations_on(&other, apart, is_in)].concat() {
                dots.dot(x, y);
            }
            other.reverse();
            other.extend(one);
            let round = (14.0 + how.value("bends") * 0.7) * scale;
            lines.push(path(&bent(&other, round), &says!["stroke": stroke]));
            stops.push((stroke, dots));
            line += 1.0;
        }
    }
    let dotted = |drawn: &Pen, stroke: Option<&str>, much: f64| {
        path(drawn, &says!["stroke": stroke, "stroke-width": thick * much])
    };
    let mut all: Vec<String> = stops
        .iter()
        .map(|(color, dots)| format!("{}{}", dotted(dots, *color, 2.0), dotted(dots, Some("@window"), 1.1)))
        .collect();
    all.push(format!(
        "{}{}",
        dotted(&signs, Some("@text"), 2.1),
        dotted(&signs, Some("@window"), 1.2)
    ));
    let lines = tag(
        "g",
        &says!["fill": "none", "stroke-width": thick, "stroke-linejoin": "round"],
        &lines.concat(),
    );
    let stations = tag("g", &says!["fill": "none", "stroke-linecap": "round"], &all.concat());
    format!("{lines}{stations}")
}

/// The signs where one can change from one line to another: each goes over some or all of the lines of a bundle.
#[expect(
    clippy::float_cmp,
    reason = "both are whole numbers: a sign from a line to itself is a dot"
)]
fn changes(signs: &mut Pen, throws: &mut Dice, bundle: &Bundle, gap: f64, apart: f64) {
    let Bundle { x, y, way, long, lines } = *bundle;
    let (ahead, across, last) = (step_of(way), step_of(way + 2.0), lines - 1.0);
    let count = (long / apart).floor();
    let mut nth = 0.0;
    while nth < count {
        let middle = add([x, y], ahead, ((nth + 0.5) / count) * long);
        let (one, other) = if throws.does(0.4) {
            (0.0, last)
        } else {
            (throws.whole(0.0, last), throws.whole(0.0, last))
        };
        let [from, to] = [one, other].map(|line| add(middle, across, aside_of(line, lines, gap)));
        if one == other {
            signs.dot(from[0], from[1]);
        } else {
            signs.move_to(from[0], from[1]).line(to[0], to[1]);
        }
        nth += 1.0;
    }
}

/// How each line of a bundle goes on from its end: they turn off one after another, and a second time farther on.
#[expect(
    clippy::float_cmp,
    reason = "all are whole numbers: the place of a line among the others, and a turn to one side or the other"
)]
fn ends_of(throws: &mut Dice, bundle: &Bundle, gap: f64, scale: f64) -> impl Fn(f64) -> Vec<Point> + use<> {
    let Bundle { x, y, way, lines, .. } = *bundle;
    let (turn, next) = (throws.one(&[-1.0, 1.0]), throws.one(&[-1.0, 1.0]));
    let (apart, far, further) = (
        throws.between(1.5, 4.0),
        throws.between(90.0, 260.0),
        throws.between(1.2, 3.0),
    );
    let goes_on = throws.does(0.6);
    let (ahead, across) = (step_of(way), step_of(way + 2.0));
    let (off, on) = (step_of(way + turn), step_of(way + turn + next));
    move |line| {
        // The line at the side to which they turn is the first to leave: so none has to cross another.
        let order = if turn > 0.0 { lines - 1.0 - line } else { line };
        let start = add(
            add([x, y], across, aside_of(line, lines, gap)),
            ahead,
            order * apart * gap,
        );
        if order == lines - 1.0 && goes_on && lines > 1.0 {
            return vec![start, add(start, ahead, 2400.0)];
        }
        let later = if next == turn { order } else { lines - 1.0 - order };
        let corner = add(start, off, far * scale + later * further * gap);
        vec![start, corner, add(corner, on, 2400.0)]
    }
}

/// Which way it is from one place to another, as a step, and how far.
fn way_to([from_x, from_y]: Point, [to_x, to_y]: Point) -> (Point, f64) {
    let far = math::hypot2(to_x - from_x, to_y - from_y);
    let long = if far == 0.0 || far.is_nan() { 1.0 } else { far };
    ([(to_x - from_x) / long, (to_y - from_y) / long], long)
}

/// Places on a line that are so far `apart`, as long as they are in the drawing.
fn stations_on(line: &[Point], apart: f64, is_in: impl Fn(Point) -> bool) -> Vec<Point> {
    let mut all = Vec::new();
    for ends in line.windows(2) {
        let (from, to) = (ends[0], ends[1]);
        let (step, long) = way_to(from, to);
        let mut far = apart * 0.6;
        while far < long - apart * 0.3 {
            let place = add(from, step, far);
            if !is_in(place) {
                break;
            }
            all.push(place);
            far += apart;
        }
    }
    all
}

/// A line with round corners.
fn bent(corners: &[Point], round: f64) -> Pen {
    let mut drawn = pen();
    let (Some(first), Some(last)) = (corners.first(), corners.last()) else {
        return drawn;
    };
    drawn.move_to(first[0], first[1]);
    for three in corners.windows(3) {
        let corner = three[1];
        let [before, after] = [three[0], three[2]].map(|other| {
            let (step, long) = way_to(corner, other);
            add(corner, step, round.min(long / 2.0))
        });
        drawn.line(before[0], before[1]).bend(corner, after[0], after[1]);
    }
    drawn.line(last[0], last[1]);
    drawn
}

/// A broad river under the lines.
fn river(throws: &mut Dice) -> String {
    let start = throws.between(200.0, 700.0);
    let banks = [
        [start - 500.0, -60.0],
        [start, 440.0],
        [start + throws.between(160.0, 420.0), 440.0],
        [start + 1100.0, 1180.0],
    ];
    let says = says!["fill": "none", "stroke": "@accent", "stroke-opacity": 0.13, "stroke-width": 86.0];
    path(&bent(&banks, 120.0), &says)
}
