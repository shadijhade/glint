//! Ribbons that all follow one wind: broad ones first, then narrower ones where there is still room between them.

use super::maker::{HEAD, How, Maker, SCENE, Use, behind_name, behind_window, often_of, slider, tiled};
use super::noise::{FAR, Field, field, in_round};
use super::svg::{Point, path, pen};
use crate::making::chance::{Dice, dice_of};
use crate::making::js;
use crate::making::math;
use crate::{english, says};
use glint_model::num::{nearest_f64, saturating_usize};
use std::rc::Rc;

/// Draws ribbons in the wind.
pub static FLOW: Maker = Maker {
    id: "flow",
    label: english!("Ribbons in the wind"),
    detail: english!("Colored bands that all follow one wind"),
    uses: &[Use::Scene, Use::Pattern, Use::Head],
    sliders: &[
        slider("size", english!("Width of the ribbons"), 0.0, 100.0, 45.0),
        slider("turns", english!("Turns of the wind"), 0.0, 100.0, 50.0),
        slider("long", english!("Length of the ribbons"), 5.0, 100.0, 55.0),
        slider("many", english!("How many ribbons"), 10.0, 100.0, 80.0),
    ],
    drawn: draw,
};

fn draw(how: &How) -> String {
    let asked = how.value("size");
    if how.what == Use::Pattern {
        let side = 600.0;
        return tiled(
            side,
            side,
            0.36,
            "",
            &[ribbons(how, [side, side], 0.34 + asked * 0.004, true)],
        );
    }
    if how.what == Use::Head {
        return behind_name("", &[ribbons(how, [HEAD.wide, HEAD.high], 0.22 + asked * 0.003, false)]);
    }
    behind_window(
        "",
        &[ribbons(how, [SCENE.wide, SCENE.high], 0.6 + asked * 0.013, false)],
    )
}

/// Where the ribbons are.
#[derive(Clone, Copy)]
struct Room {
    wide: f64,
    high: f64,
    /// Whether a ribbon that leaves the room comes in again at the other side.
    is_tile: bool,
}

/// How broad the ribbons are, from the first to the last, and how many there are to be of each.
const BREADTHS: [(f64, f64); 4] = [(42.0, 26.0), (26.0, 60.0), (14.0, 160.0), (6.0, 420.0)];

/// The colors of the ribbons: that of each line, how much of it there is, and how often it is thrown.
const COLORS: [(&str, f64, f64); 5] = [
    ("@accent", 0.9, 8.0),
    ("@accent", 0.45, 9.0),
    ("@second", 0.85, 6.0),
    ("@folder", 0.85, 4.0),
    ("@text", 0.3, 4.0),
];

/// How large a square of the ground is that is taken or free.
const SQUARE: f64 = 4.0;

/// A tile and the eight round it, as steps to the right and down.
const AROUND: [Point; 9] = [
    [-1.0, -1.0],
    [0.0, -1.0],
    [1.0, -1.0],
    [-1.0, 0.0],
    [0.0, 0.0],
    [1.0, 0.0],
    [-1.0, 1.0],
    [0.0, 1.0],
    [1.0, 1.0],
];

/// The ribbons in a room. `scale` is how broad they are, where 1 is as in a scene.
fn ribbons(how: &How, [wide, high]: Point, scale: f64, is_tile: bool) -> String {
    let room = Room { wide, high, is_tile };
    let seed = js::text(how.seed);
    let wind = wind_of(&mut dice_of(&format!("{seed} wind")), how.value("turns") / 100.0, room);
    let mut throws = dice_of(&format!("{seed} ribbons"));
    let mut ground = Ground::of(room);
    let step = 14.0 * 1.0_f64.min(scale + 0.2);
    // A longer one would go round a tile and lie on its own beginning.
    let most = if is_tile { wide * 0.8 } else { f64::INFINITY };
    let mut all = BREADTHS.map(|_| COLORS.map(|_| pen()));
    let often = COLORS.map(|(_, _, often)| often);
    let around: &[Point] = if is_tile { &AROUND } else { &[[0.0, 0.0]] };
    for ((broad, tries), colors) in BREADTHS.into_iter().zip(&mut all) {
        let (thick, gap) = (broad * scale, 5.0 * scale + 1.0);
        let area = (wide * high) / (1600.0 * 1000.0) / math::pow(scale, 1.6);
        let mut nth = 0.0;
        while nth < tries * area * (how.value("many") / 100.0) * 1.6 {
            nth += 1.0;
            let start = [throws.next() * wide, throws.next() * high];
            let (color, part) = (
                often_of(&mut throws, &often),
                throws.between(0.4, 1.3) * if broad > 20.0 { 1.0 } else { 0.7 },
            );
            let long = most.min(part * (60.0 + how.value("long") * 11.0) * scale.sqrt());
            let is_free = |place: Point| ground.is_free(place, wind(place[0], place[1]), thick / 2.0 + gap);
            let line = line_of(start, &wind, is_free, step, long / step);
            if line.len() < 4 {
                continue;
            }
            for place in &line {
                ground.take(*place, thick / 2.0 + gap);
            }
            let is_seen = |[x, y]: &Point| *x > -thick && *y > -thick && *x < wide + thick && *y < high + thick;
            for [right, down] in around {
                let moved: Vec<Point> = line.iter().map(|[x, y]| [x + right * wide, y + down * high]).collect();
                let some: Vec<Point> = moved
                    .iter()
                    .enumerate()
                    .filter(|(at, _)| at % 3 == 0 || *at == moved.len() - 1)
                    .map(|(_, place)| *place)
                    .collect();
                if moved.iter().any(is_seen)
                    && let Some(lines) = colors.get_mut(color)
                {
                    lines.soft(&some, false);
                }
            }
        }
    }
    let mut paths = String::new();
    for (colors, (broad, _)) in all.iter().zip(BREADTHS) {
        for (lines, (stroke, much, _)) in colors.iter().zip(COLORS) {
            let thick = broad * scale;
            let says = says!["fill": "none", "stroke": stroke, "stroke-opacity": much, "stroke-width": thick];
            paths.push_str(&path(lines, &says));
        }
    }
    paths
}

/// Which way the wind goes at a place, as an angle.
fn wind_of(throws: &mut Dice, turns: f64, room: Room) -> Field {
    let Room { wide, high, is_tile } = room;
    if is_tile {
        let land = field(throws, 2.0, 2.0);
        return Rc::new(move |x, y| land((x / wide) * 2.0, (y / high) * 2.0) * turns * 3.4);
    }
    let base = throws.between(-0.5, 0.2);
    let land = field(throws, FAR, FAR);
    let long = 620.0_f64.min(high * 2.6);
    Rc::new(move |x, y| base + land(x / long + 3.0, y / long + 5.0) * turns * 3.6)
}

/// The way with the wind through a place, to both sides, as long as there is room.
fn line_of(start: Point, wind: &Field, is_free: impl Fn(Point) -> bool, step: f64, most: f64) -> Vec<Point> {
    if !is_free(start) {
        return Vec::new();
    }
    let half = |toward: f64| {
        let mut line: Vec<Point> = Vec::new();
        let [mut x, mut y] = start;
        while nearest_f64(line.len()) < most / 2.0 {
            let way = wind(x, y);
            (x, y) = (x + math::cos(way) * step * toward, y + math::sin(way) * step * toward);
            if !is_free([x, y]) {
                break;
            }
            line.push([x, y]);
        }
        line
    };
    let mut line = half(-1.0);
    line.reverse();
    line.push(start);
    line.extend(half(1.0));
    line
}

/// The ground that the ribbons lie on: it knows where there is one already.
struct Ground {
    border: f64,
    across: f64,
    down: f64,
    is_tile: bool,
    taken: Vec<bool>,
}

impl Ground {
    fn of(room: Room) -> Self {
        let border = if room.is_tile { 0.0 } else { 30.0 };
        let across = (room.wide / SQUARE).ceil() + 2.0 * border;
        let down = (room.high / SQUARE).ceil() + 2.0 * border;
        Self {
            border,
            across,
            down,
            is_tile: room.is_tile,
            taken: vec![false; saturating_usize(across * down)],
        }
    }

    /// Which square a place is in, if it is in one.
    fn at(&self, x: f64, y: f64) -> Option<usize> {
        let (column, row) = ((x / SQUARE).floor() + self.border, (y / SQUARE).floor() + self.border);
        if self.is_tile {
            let place = in_round(row, self.down) * self.across + in_round(column, self.across);
            return Some(saturating_usize(place));
        }
        let is_out = column < 0.0 || row < 0.0 || column >= self.across || row >= self.down;
        (!is_out).then(|| saturating_usize(row * self.across + column))
    }

    /// Whether a ribbon can be at a place, `half` to each side of its middle.
    fn is_free(&self, [x, y]: Point, way: f64, half: f64) -> bool {
        let (sin, cos) = (math::sin(way), math::cos(way));
        [-1.0, -0.5, 0.0, 0.5, 1.0].into_iter().all(|aside| {
            self.at(x - sin * half * aside, y + cos * half * aside)
                .is_some_and(|place| self.taken.get(place) != Some(&true))
        })
    }

    fn take(&mut self, [x, y]: Point, half: f64) {
        let mut down = -half;
        while down <= half {
            let reach = (half * half - down * down).sqrt();
            let mut across = -reach;
            while across <= reach {
                let place = self.at(x + across, y + down);
                if let Some(taken) = place.and_then(|place| self.taken.get_mut(place)) {
                    *taken = true;
                }
                across += SQUARE;
            }
            down += SQUARE;
        }
    }
}
