//! Corners that are cut in other ways than round, and lines that are drawn in other styles than a plain one: what a part
//! of a small window has of both, and the ways round it. A look that says nothing of them is drawn as it always was.

use super::look::{Corners, Look, Room, cornered, lined, n, path, rect};
use crate::making::math;
use std::f64::consts::{FRAC_1_SQRT_2, SQRT_2};

/// How a corner is cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cut {
    /// Round.
    Round,
    /// Round, but it begins earlier and more gently.
    Squircle,
    /// Cut off in a straight line.
    Chamfer,
    /// Scooped out.
    Notch,
    /// In two steps.
    Step,
}

/// A way to somewhere across and down.
type Way = [f64; 2];

impl Cut {
    fn of(word: &str) -> Self {
        match word {
            "squircle" => Self::Squircle,
            "chamfer" => Self::Chamfer,
            "notch" => Self::Notch,
            "step" => Self::Step,
            _ => Self::Round,
        }
    }

    /// How far along both of its edges a corner goes that is so `round`, on something whose smaller side is this long.
    fn reach(self, round: f64, smaller: f64) -> f64 {
        if self == Self::Squircle {
            (round * 1.5).min(smaller / 2.0)
        } else {
            round
        }
    }

    /// How round a corner is that goes along beside one that is so `round`, so far further in.
    fn further_in(self, round: f64, by: f64) -> f64 {
        let less = match self {
            Self::Round | Self::Squircle => 1.0,
            Self::Chamfer => 2.0 - SQRT_2,
            Self::Notch | Self::Step => 0.0,
        };
        (round - by * less).max(0.0)
    }

    /// The way through a corner that is so `round`, for one who comes along `into` and goes on along `on`.
    fn through(self, round: f64, smaller: f64, into: Way, on: Way) -> String {
        if round <= 0.0 {
            return String::new();
        }
        let reach = self.reach(round, smaller);
        let to = |along: f64, across: f64| {
            let [x, y] = [0, 1].map(|at| along * into[at] + across * on[at]);
            format!("{} {}", n(x), n(y))
        };
        match self {
            Self::Round => format!("a{0} {0} 0 0 1 {1}", n(round), to(round, round)),
            Self::Notch => format!("a{0} {0} 0 0 0 {1}", n(round), to(round, round)),
            Self::Chamfer => format!("l{}", to(round, round)),
            Self::Step => {
                let near = (round / 3.0).round().max(1.0).min(round);
                let far = (round * 2.0 / 3.0).round().max(near).min(round);
                let steps = [
                    (round - far, 0.0),
                    (0.0, near),
                    (far - near, 0.0),
                    (0.0, far - near),
                    (near, 0.0),
                    (0.0, round - far),
                ];
                steps.map(|(along, across)| format!("l{}", to(along, across))).concat()
            }
            Self::Squircle => {
                // As far from the corner in its middle as a round one that begins later.
                let bend = (0.5 - (1.0 - FRAC_1_SQRT_2) * round / reach) / 0.375;
                format!(
                    "c{} {} {}",
                    to(bend * reach, 0.0),
                    to(reach, reach - bend * reach),
                    to(reach, reach)
                )
            }
        }
    }
}

const RIGHT: Way = [1.0, 0.0];
const DOWN: Way = [0.0, 1.0];
const LEFT: Way = [-1.0, 0.0];
const UP: Way = [0.0, -1.0];

/// What has no cut of its own, whatever part it is on: a chip, a bar, a switch.
pub const ANYTHING: &str = "";

/// How the corners of a `part` are cut that are so `round` on something whose smaller side is this long. A part can have
/// a cut of its own: "Rows", "Tabs", "Controls", "Panels", "Sheet" and "Bar". A circle and a pill have none.
#[must_use]
pub fn cut_of(look: &Look, part: &str, smaller: f64, round: f64) -> Cut {
    let all = Cut::of(look.chosen("cornerShape"));
    // An island beside the sheet is cut as that is.
    let kind = match part {
        "Island" | "Head" => "Sheet",
        "Button" => "Controls",
        "Selected" => "Rows",
        _ => part,
    };
    let own = ["cornerShape", kind].concat();
    let own = look.is_on(&own).then(|| Cut::of(look.chosen(&own)));
    match own.filter(|own| *own != all) {
        Some(own) => own,
        None if round >= smaller / 2.0 => Cut::Round,
        None => all,
    }
}

/// The way round a room whose corners are cut in this way.
#[must_use]
pub fn way_of(room: Room, corners: Corners, cut: Cut) -> String {
    if cut == Cut::Round {
        return cornered(room, corners);
    }
    let [top, right, bottom, left] = sides_of(room, corners, cut);
    let start = starts(room, corners, cut);
    [start, top, right, bottom, left, "z".to_owned()].concat()
}

/// Where the way round a room begins: at its left side, under the first corner.
fn starts(room: Room, [first, ..]: Corners, cut: Cut) -> String {
    let smaller = room.wide.min(room.high);
    let reach = cut.reach(first.min(smaller / 2.0), smaller);
    format!("M{} {}", n(room.x), n(room.y + reach))
}

/// The way round a room in four pieces: through both upper corners, down the right side, back through both lower ones,
/// and up the left side.
fn sides_of(room: Room, corners: Corners, cut: Cut) -> [String; 4] {
    let Room { x, y, wide, high } = room;
    let smaller = wide.min(high);
    let corners = corners.map(|round| round.min(smaller / 2.0));
    let [first, second, third, fourth] = corners;
    let through = |round: f64, into: Way, on: Way| cut.through(round, smaller, into, on);
    let [_, right, low, left] = corners.map(|round| cut.reach(round, smaller));
    [
        [
            through(first, UP, RIGHT),
            format!("H{}", n(x + wide - right)),
            through(second, RIGHT, DOWN),
        ]
        .concat(),
        format!("V{}", n(y + high - low)),
        [
            through(third, DOWN, LEFT),
            format!("H{}", n(x + left)),
            through(fourth, LEFT, UP),
        ]
        .concat(),
        format!("V{}", n(y + cut.reach(first, smaller))),
    ]
}

/// The way up one side of a tab that stands on something, over it and down again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tab {
    /// Its left side.
    pub x: f64,
    /// Its right side.
    pub right: f64,
    /// Its head.
    pub y: f64,
    /// How round it is there.
    pub round: f64,
}

/// The way round a sheet, and round the tab that is a part of it. The edge of one with round corners bends into the
/// sheet's at its foot.
#[must_use]
pub fn sheet_way(look: &Look, room: Room, corners: Corners, tab: Option<Tab>) -> String {
    let Some(tab) = tab else {
        return way_round(look, "Sheet", room, corners);
    };
    let Room { x, y, wide, high } = room;
    let smaller = wide.min(high);
    let round = tab.round;
    let small = (tab.right - tab.x).min(y - tab.y);
    let roundest = corners.into_iter().fold(0.0, f64::max);
    let (own, its) = (
        cut_of(look, "Sheet", smaller, roundest),
        cut_of(look, "Tabs", small, round),
    );
    let foot = if matches!(its, Cut::Round | Cut::Squircle) {
        (round * 0.75 - 0.5).max(0.0)
    } else {
        0.0
    };
    // At its foot an edge goes the other way round.
    let bend = |down: f64| {
        if foot > 0.0 {
            format!("a{0} {0} 0 0 0 {0} {1}", n(foot), n(foot * down))
        } else {
            String::new()
        }
    };
    let [first, second, third, fourth] = corners.map(|round| own.reach(round, smaller));
    let reach = its.reach(round, small);
    let through = |round: f64, into: Way, on: Way| own.through(round, smaller, into, on);
    let over = |into: Way, on: Way| its.through(round, small, into, on);
    [
        format!("M{} {}", n(x), n(y + first)),
        through(corners[0], UP, RIGHT),
        format!("H{}", n(tab.x - foot)),
        bend(-1.0),
        format!("V{}", n(tab.y + reach)),
        over(UP, RIGHT),
        format!("H{}", n(tab.right - reach)),
        over(RIGHT, DOWN),
        format!("V{}", n(y - foot)),
        bend(1.0),
        format!("H{}", n(x + wide - second)),
        through(corners[1], RIGHT, DOWN),
        format!("V{}", n(y + high - third)),
        through(corners[2], DOWN, LEFT),
        format!("H{}", n(x + fourth)),
        through(corners[3], LEFT, UP),
        "Z".to_owned(),
    ]
    .concat()
}

/// What a line along any way has more than a plain one of its own width, in the style that the look has for its lines.
#[must_use]
pub fn along_way(look: &Look) -> String {
    let wide = width_of(look);
    let width = if wide > 1.0 {
        format!(r#" stroke-width="{}""#, n(wide))
    } else {
        String::new()
    };
    let dashes = match look.chosen("lineStyle") {
        "dashed" => format!(r#" stroke-dasharray="{} {}""#, n(wide * 2.0), n(wide)),
        "dotted" => format!(r#" stroke-linecap="round" stroke-dasharray=".01 {}""#, n(wide * 2.0)),
        _ => String::new(),
    };
    [width, dashes].concat()
}

/// The corners of something: how round each is, and how they are cut.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    /// How round each is.
    pub corners: Corners,
    /// How they are cut.
    pub cut: Cut,
}

/// The corners of a `part` that is so `round`.
#[must_use]
pub fn shape_of(look: &Look, part: &str, room: Room, round: f64) -> Shape {
    Shape {
        corners: [round; 4],
        cut: cut_of(look, part, room.wide.min(room.high), round),
    }
}

/// A room with these corners, painted so.
#[must_use]
pub fn shaped(room: Room, shape: Shape, paint: &str) -> String {
    let Room { x, y, wide, high } = room;
    let [first, others @ ..] = shape.corners;
    let is_even = others.iter().all(|other| other.total_cmp(&first).is_eq());
    if is_even && shape.cut == Cut::Round {
        rect(x, y, wide, high, first, paint)
    } else {
        path(&way_of(room, shape.corners, shape.cut), paint)
    }
}

/// The way round a `part` that has these corners.
#[must_use]
pub fn way_round(look: &Look, part: &str, room: Room, corners: Corners) -> String {
    let roundest = corners.into_iter().fold(0.0, f64::max);
    way_of(room, corners, cut_of(look, part, room.wide.min(room.high), roundest))
}

/// A `part` with all corners as round as each other, painted so.
#[must_use]
pub fn boxed(look: &Look, part: &str, room: Room, round: f64, paint: &str) -> String {
    shaped(room, shape_of(look, part, room, round), paint)
}

/// A line just inside the edge of something.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line<'look> {
    /// Its color.
    pub color: &'look str,
    /// How plain it is, from 0 to 1.
    pub much: f64,
    /// How wide it is.
    pub wide: f64,
}

/// How wide the lines are that a look has round its parts.
fn width_of(look: &Look) -> f64 {
    match look.chosen("lineWidth") {
        "medium" => 1.5,
        "thick" => 2.0,
        "bold" => 3.0,
        _ => 1.0,
    }
}

/// Whether a part has its lines in the look's own style. Those round a field and a tile are always plain.
fn is_ruled(part: &str) -> bool {
    ["Sheet", "Island", "Bar", "Panels"].contains(&part)
}

/// Whether a part has a plain line round it, just as wide as it says, with round corners.
#[must_use]
pub fn is_plain(look: &Look, part: &str, smaller: f64, round: f64) -> bool {
    let is_bare = ["", "solid"].contains(&look.chosen("lineStyle")) && width_of(look) <= 1.0;
    (is_bare || !is_ruled(part)) && cut_of(look, part, smaller, round) == Cut::Round
}

/// A line in the style of the look round a `part`, which has these corners.
#[must_use]
pub fn ruled(look: &Look, part: &str, room: Room, corners: Corners, line: Line) -> String {
    let (style, wide) = if is_ruled(part) {
        (look.chosen("lineStyle"), line.wide.max(width_of(look)))
    } else {
        ("solid", line.wide)
    };
    if line.wide <= 0.0 || line.much <= 0.0 {
        return String::new();
    }
    let roundest = corners.into_iter().fold(0.0, f64::max);
    let cut = cut_of(look, part, room.wide.min(room.high), roundest);
    let ruler = Ruler { room, corners, cut };
    let Line { color, much, .. } = line;
    let plain = |by: f64, wide: f64, much: f64| path(&ruler.way(by + wide / 2.0), &lined(color, wide, much));
    let dashed = |dashes: String| path(&ruler.way(wide / 2.0), &[lined(color, wide, much), dashes].concat());
    match style {
        "dashed" => dashed(format!(r#" stroke-dasharray="{} {}""#, n(wide * 2.0), n(wide))),
        "dotted" => dashed(format!(
            r#" stroke-linecap="round" stroke-dasharray=".01 {}""#,
            n(wide * 2.0)
        )),
        // Two that are narrower than a third of three can't be told apart.
        "double" if wide >= 3.0 => [plain(0.0, wide / 3.0, much), plain(wide * 2.0 / 3.0, wide / 3.0, much)].concat(),
        "bevelRaised" => [plain(0.0, wide, much), ruler.lit(0.0, wide, much, true)].concat(),
        "bevelSunken" => [plain(0.0, wide, much), ruler.lit(0.0, wide, much, false)].concat(),
        "ridge" => {
            let half = wide / 2.0;
            let halves = [ruler.lit(0.0, half, much, true), ruler.lit(half, half, much, false)];
            [plain(0.0, wide, much), halves.concat()].concat()
        }
        "glow" => {
            let soft = wide * 2.5 + 1.5;
            let far = [(0.0, 2.0), (2.0, 2.0), (4.0, 2.0), (6.0, 3.0)];
            let shine = far.map(|(begins, long)| {
                let inside: f64 = begins + long / 2.0;
                plain(wide + begins, long, much * 0.55 * math::exp(-inside / soft))
            });
            [plain(0.0, wide, much), shine.concat()].concat()
        }
        _ => plain(0.0, wide, much),
    }
}

/// How much of the light a side of a raised line gets that looks up, and one that looks to the left. The other two are
/// as much darker.
const LIT_ABOVE: f64 = 0.4;
const LIT_BESIDE: f64 = 0.21;

/// What a line is drawn along.
struct Ruler {
    room: Room,
    corners: Corners,
    cut: Cut,
}

impl Ruler {
    /// The room so far further in, with the corners that it has there.
    fn further_in(&self, by: f64) -> (Room, Corners) {
        let Room { x, y, wide, high } = self.room;
        let room = Room {
            x: x + by,
            y: y + by,
            wide: wide - by * 2.0,
            high: high - by * 2.0,
        };
        let round = |round: f64| {
            if round > 0.0 {
                self.cut.further_in(round, by)
            } else {
                0.0
            }
        };
        (room, self.corners.map(round))
    }

    /// The way round, so far inside the edge.
    fn way(&self, by: f64) -> String {
        let (room, corners) = self.further_in(by);
        way_of(room, corners, self.cut)
    }

    /// The light on a line that begins so far inside the edge, where it stands out of the window or is pressed into it.
    fn lit(&self, by: f64, wide: f64, much: f64, is_raised: bool) -> String {
        let (room, corners) = self.further_in(by + wide / 2.0);
        let Room { x, y, high, .. } = room;
        let smaller = room.wide.min(high);
        let [first, second, third, fourth] = corners.map(|round| self.cut.reach(round.min(smaller / 2.0), smaller));
        let [top, right, bottom, left] = sides_of(room, corners, self.cut);
        let end = x + room.wide;
        let sides = [
            (x, y + first, top, LIT_ABOVE),
            (end, y + second, right, -LIT_BESIDE),
            (end, y + high - third, bottom, -LIT_ABOVE),
            (x, y + high - fourth, left, LIT_BESIDE),
        ];
        let sides = sides.map(|(x, y, side, light)| {
            let color = if (light > 0.0) == is_raised {
                "#ffffff"
            } else {
                "#000000"
            };
            let paint = lined(color, wide, light.abs() * much);
            path(&format!("M{} {}{side}", n(x), n(y)), &paint)
        });
        sides.concat()
    }
}

#[cfg(test)]
mod tests {
    use super::super::look::{card, look_of};
    use super::*;
    use crate::making::poster::look::RESTS;
    use crate::making::seen::seen_of;
    use crate::making::theme::{plain, with_style};
    use serde_json::{Value as Json, json};

    const ROOM: Room = Room {
        x: 10.0,
        y: 20.0,
        wide: 200.0,
        high: 100.0,
    };

    fn look(style: &Json) -> Look {
        let style = style.as_object().expect("a style").iter();
        let theme = with_style(
            &plain("Cut"),
            style.map(|(key, value)| (key.clone(), Some(value.clone()))),
        );
        look_of(&theme, &seen_of(&theme, false))
    }

    #[test]
    fn each_cut_goes_through_the_corner_in_its_own_way() {
        let through = |cut: Cut| cut.through(12.0, 100.0, RIGHT, DOWN);
        assert_eq!(through(Cut::Round), "a12 12 0 0 1 12 12");
        assert_eq!(through(Cut::Notch), "a12 12 0 0 0 12 12");
        assert_eq!(through(Cut::Chamfer), "l12 12");
        assert_eq!(through(Cut::Step), "l4 0l0 4l4 0l0 4l4 0l0 4");
        // It begins half as much earlier as it is round.
        assert!(through(Cut::Squircle).ends_with(" 18 18"));
        assert_eq!(through(Cut::Squircle), "c14.63 0 18 3.37 18 18");
        assert_eq!(Cut::Chamfer.through(0.0, 100.0, RIGHT, DOWN), "");
    }

    #[test]
    fn a_way_comes_back_to_where_it_began() {
        for cut in [Cut::Squircle, Cut::Chamfer, Cut::Notch, Cut::Step] {
            for corners in [[12.0; 4], [0.0, 8.0, 0.0, 20.0], [80.0; 4]] {
                let way = way_of(ROOM, corners, cut);
                let (mut x, mut y) = (0.0, 0.0);
                let mut spots: Vec<[f64; 2]> = Vec::new();
                let words = way.trim_end_matches('z');
                let starts: Vec<usize> = words
                    .char_indices()
                    .filter(|(_, letter)| letter.is_ascii_alphabetic())
                    .map(|(at, _)| at)
                    .collect();
                for (nth, at) in starts.iter().enumerate() {
                    let end = starts.get(nth + 1).copied().unwrap_or(words.len());
                    let numbers: Vec<f64> = words
                        .get(at + 1..end)
                        .expect("a piece")
                        .split(' ')
                        .filter(|number| !number.is_empty())
                        .map(|number| number.parse().expect("a number"))
                        .collect();
                    let last = |back: usize| numbers[numbers.len() - back];
                    match words.get(*at..=*at).expect("a letter") {
                        "M" => (x, y) = (last(2), last(1)),
                        "H" => x = last(1),
                        "V" => y = last(1),
                        _ => (x, y) = (x + last(2), y + last(1)),
                    }
                    spots.push([x, y]);
                }
                let (first, last) = (spots[0], spots[spots.len() - 1]);
                assert!(
                    (first[0] - last[0]).abs() < 0.05 && (first[1] - last[1]).abs() < 0.05,
                    "{cut:?} {corners:?}: {way}"
                );
                let is_inside = |[x, y]: &[f64; 2]| {
                    (ROOM.x - 0.05..=ROOM.x + ROOM.wide + 0.05).contains(x)
                        && (ROOM.y - 0.05..=ROOM.y + ROOM.high + 0.05).contains(y)
                };
                assert!(spots.iter().all(is_inside), "{cut:?} {corners:?}: {way}");
            }
        }
    }

    #[test]
    fn a_part_has_its_own_cut_and_a_pill_only_that() {
        let look = look(&json!({ "cornerShape": "chamfer", "cornerShapeTabs": "step", "cornerShapeRows": "chamfer" }));
        assert_eq!(cut_of(&look, "Sheet", 100.0, 10.0), Cut::Chamfer);
        assert_eq!(cut_of(&look, "Tabs", 100.0, 10.0), Cut::Step);
        assert_eq!(cut_of(&look, "Controls", 30.0, 15.0), Cut::Round);
        assert_eq!(cut_of(&look, "Rows", 30.0, 15.0), Cut::Round, "it says what all have");
        assert_eq!(cut_of(&look, "Tabs", 30.0, 15.0), Cut::Step);
    }

    #[test]
    fn a_line_has_the_style_of_the_look_where_glint_rules_it() {
        let line = Line {
            color: "#102030",
            much: 1.0,
            wide: 1.0,
        };
        let drawn = |style: &str, part: &str| {
            let look = look(&json!({ "lineStyle": style, "lineWidth": "bold" }));
            ruled(&look, part, ROOM, [10.0; 4], line)
        };
        for (style, count) in [
            ("solid", 1),
            ("double", 2),
            ("dashed", 1),
            ("dotted", 1),
            ("bevelRaised", 5),
            ("bevelSunken", 5),
            ("ridge", 9),
            ("glow", 5),
        ] {
            assert_eq!(drawn(style, "Sheet").matches("<path").count(), count, "{style}");
            let plain = drawn(style, "Rows");
            assert_eq!(plain.matches("<path").count(), 1);
            assert!(plain.contains(r#"stroke-width="1""#), "{plain}");
        }
        assert!(drawn("dashed", "Bar").contains(r#"stroke-dasharray="6 3""#));
        assert!(drawn("solid", "Panels").contains(r#"stroke-width="3""#));
    }

    #[test]
    fn a_card_without_a_word_about_it_is_what_it_was() {
        let plain = card(&look(&json!({})), "Sheet", ROOM, 10.0, "", &RESTS);
        assert!(!plain.contains("<path"), "{plain}");
        let cut = card(
            &look(&json!({ "cornerShape": "notch" })),
            "Sheet",
            ROOM,
            10.0,
            "",
            &RESTS,
        );
        assert_eq!(cut.matches("<path").count(), 2, "{cut}");
    }
}
