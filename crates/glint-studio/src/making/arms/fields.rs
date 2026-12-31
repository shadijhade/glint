//! The lines of a field: how it is parted in two tinctures, and the bands and crosses that lie on it. All of them reach
//! beyond the shield, which cuts them off.

use crate::making::drawn::svg::{Pen, Point, pen};
use crate::making::js;
use crate::making::math;
use std::f64::consts::{PI, SQRT_2};

/// How a field is divided in two.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Parted {
    /// From top to foot.
    Pale,
    /// From side to side.
    Fess,
    /// Aslant, from the upper left to the lower right.
    Bend,
    /// By a line with a point.
    Chevron,
    /// By two lines aslant, in four.
    Saltire,
    /// By an upright line and a level one, in four.
    Quarterly,
    /// By all four of these lines, in eight.
    Gyronny,
}

/// How a field goes from one tincture to the other again and again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Varied {
    /// In level bars.
    Barry,
    /// In upright bars.
    Paly,
    /// In bars aslant.
    Bendy,
    /// In squares.
    Checky,
    /// In lozenges.
    Lozengy,
}

/// What lies on a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ordinary {
    /// A band along the top.
    Chief,
    /// A level band through the middle.
    Fess,
    /// An upright band through the middle.
    Pale,
    /// A band aslant.
    Bend,
    /// A band with a point.
    Chevron,
    /// An upright band and a level one.
    Cross,
    /// Two bands aslant that cross.
    Saltire,
    /// A border all along the outline.
    Bordure,
}

/// What a line looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Edge {
    /// Straight.
    Straight,
    /// In waves.
    Wavy,
    /// With teeth as on a wall.
    Embattled,
    /// In a zigzag.
    Indented,
}

impl Parted {
    /// As heralds call it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Pale => "pale",
            Self::Fess => "fess",
            Self::Bend => "bend",
            Self::Chevron => "chevron",
            Self::Saltire => "saltire",
            Self::Quarterly => "quarterly",
            Self::Gyronny => "gyronny",
        }
    }
}

impl Varied {
    /// As heralds call it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Barry => "barry",
            Self::Paly => "paly",
            Self::Bendy => "bendy",
            Self::Checky => "checky",
            Self::Lozengy => "lozengy",
        }
    }
}

impl Ordinary {
    /// As heralds call it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Chief => "chief",
            Self::Fess => "fess",
            Self::Pale => "pale",
            Self::Bend => "bend",
            Self::Chevron => "chevron",
            Self::Cross => "cross",
            Self::Saltire => "saltire",
            Self::Bordure => "bordure",
        }
    }
}

impl Edge {
    /// As heralds call it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Straight => "straight",
            Self::Wavy => "wavy",
            Self::Embattled => "embattled",
            Self::Indented => "indented",
        }
    }
}

/// What the lines have to know of a shield, which is 200 wide: how high it is, and how far down they cross.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    /// How high the shield is.
    pub high: f64,
    /// How far down the lines cross.
    pub middle: f64,
}

/// Further than any shield reaches from its middle.
const FAR: f64 = 220.0;

/// Half of how high a band is with charges on it, and of one that lies between them: that is a fifth of the shield.
const WIDE: f64 = 36.0;
const NARROW: f64 = 20.0;

/// How high a chevron is, and how far above the middle its point.
const CHEVRON_HIGH: f64 = 48.0;
const CHEVRON_UP: f64 = 50.0;

/// A place on a line, and toward what the line bends on its way there.
type Step = (Point, Option<Point>);

/// A line from place to place. Where one bends, it says toward what.
type Way = Vec<Step>;

/// How far above the middle the arms of a cross meet the upright.
const RISE: f64 = 6.0;

/// How long one tooth or wave of a line is, and how far it goes to each side.
const fn teeth_of(edge: Edge) -> Option<[f64; 2]> {
    match edge {
        Edge::Straight => None,
        Edge::Wavy => Some([50.0, 15.0]),
        Edge::Embattled => Some([40.0, 9.0]),
        Edge::Indented => Some([28.0, 9.0]),
    }
}

/// A line from left to right at the height `down`, with its teeth alike on both sides of the middle.
fn line_of(edge: Edge, down: f64, is_turned: bool) -> Way {
    let Some([long, high]) = teeth_of(edge) else {
        return vec![([-FAR, down], None), ([FAR, down], None)];
    };
    let (upper, lower) = if is_turned {
        (down + high, down - high)
    } else {
        (down - high, down + high)
    };
    let count = (FAR / long).ceil();
    let mut places = Vec::new();
    let mut nth = 0.0;
    while nth < 2.0 * count + 1.0 {
        places.push((nth - count) * long);
        nth += 1.0;
    }
    match edge {
        Edge::Wavy => places
            .iter()
            .enumerate()
            .map(|(nth, x)| {
                (
                    [*x, down],
                    Some([x - long / 2.0, if nth % 2 == 1 { upper } else { lower }]),
                )
            })
            .collect(),
        Edge::Indented => places
            .iter()
            .flat_map(|x| [([x - long / 2.0, lower], None), ([*x, upper], None)])
            .collect(),
        _ => places
            .iter()
            .flat_map(|x| {
                let (from, to) = (x - long / 4.0, x + long / 4.0);
                [
                    ([from, lower], None),
                    ([from, upper], None),
                    ([to, upper], None),
                    ([to, lower], None),
                ]
            })
            .collect(),
    }
}

/// `way` from its end to its beginning.
fn back(way: &[Step]) -> Way {
    (0..way.len())
        .map(|nth| {
            let bend = way.get(way.len() - nth).and_then(|(_, by)| *by);
            (way[way.len() - 1 - nth].0, bend)
        })
        .collect()
}

/// Draws along `ways`, one after another, turned round `middle` by so many degrees.
fn along(ways: &[&[Step]], middle: Point, degrees: f64, drawn: &mut Pen) {
    let turn = (degrees * PI) / 180.0;
    let (cos, sin) = (math::cos(turn), math::sin(turn));
    let at = |[x, y]: Point| -> Point { [middle[0] + x * cos - y * sin, middle[1] + x * sin + y * cos] };
    for (nth, (to, by)) in ways.iter().flat_map(|way| way.iter()).enumerate() {
        let [x, y] = at(*to);
        if nth == 0 {
            drawn.move_to(x, y);
        } else if let Some(by) = by {
            drawn.bend(at(*by), x, y);
        } else {
            drawn.line(x, y);
        }
    }
    drawn.close();
}

/// A band through `middle`, twice as high as `half`.
fn band(edge: Edge, half: f64, middle: Point, degrees: f64, drawn: &mut Pen) {
    // The teeth of a wall stand out on both sides. Waves and zigzags go on side by side.
    let (upper, lower) = (
        line_of(edge, -half, false),
        line_of(edge, half, edge == Edge::Embattled),
    );
    along(&[&upper, &back(&lower)], middle, degrees, drawn);
}

/// All that is on one side of a line through `middle`: below it, or above it where it is turned by 180 degrees.
fn beyond(edge: Edge, middle: Point, degrees: f64) -> Pen {
    let mut drawn = pen();
    let line = line_of(edge, 0.0, false);
    along(
        &[&line, &[([FAR, FAR], None), ([-FAR, FAR], None)]],
        middle,
        degrees,
        &mut drawn,
    );
    drawn
}

/// A band with a point, whose upper edge has it at `top`. It is `high`, and falls as steeply as it is wide.
fn chevron(top: f64, high: f64) -> Pen {
    let foot = top + FAR + 100.0;
    let upper: [Point; 3] = [[-FAR, foot], [100.0, top], [FAR + 200.0, foot]];
    let [first, second, third] = upper.map(|[x, y]| [x, y + high]);
    let mut drawn = pen();
    drawn.straight(&[upper[0], upper[1], upper[2], third, second, first], true);
    drawn
}

/// Far out from the middle of a shield, by the winds.
const NORTH: Point = [0.0, -FAR];
const NORTH_EAST: Point = [FAR, -FAR];
const EAST: Point = [FAR, 0.0];
const SOUTH_EAST: Point = [FAR, FAR];
const SOUTH: Point = [0.0, FAR];
const SOUTH_WEST: Point = [-FAR, FAR];
const WEST: Point = [-FAR, 0.0];
const NORTH_WEST: Point = [-FAR, -FAR];

/// The parts of a field with the second tincture that go out from its middle, each by the winds between which it is.
const fn parts_of(parted: Parted) -> &'static [&'static [Point]] {
    match parted {
        Parted::Quarterly => &[&[NORTH, NORTH_EAST, EAST], &[SOUTH, SOUTH_WEST, WEST]],
        Parted::Saltire => &[&[NORTH_EAST, SOUTH_EAST], &[SOUTH_WEST, NORTH_WEST]],
        Parted::Gyronny => &[
            &[NORTH, NORTH_EAST],
            &[EAST, SOUTH_EAST],
            &[SOUTH, SOUTH_WEST],
            &[WEST, NORTH_WEST],
        ],
        _ => &[],
    }
}

/// What has the second tincture in a field that is parted.
#[must_use]
pub fn part_of(parted: Parted, room: Room, edge: Edge) -> String {
    let middle: Point = [100.0, room.middle];
    let drawn = match parted {
        Parted::Chevron => chevron(room.middle - 26.0, 2.0 * FAR),
        Parted::Fess => beyond(edge, middle, 0.0),
        Parted::Bend => beyond(edge, middle, 45.0),
        Parted::Pale => beyond(edge, middle, -90.0),
        _ => {
            let mut drawn = pen();
            for winds in parts_of(parted) {
                let mut corners = vec![middle];
                corners.extend(winds.iter().map(|[x, y]| [100.0 + x, room.middle + y]));
                drawn.straight(&corners, true);
            }
            drawn
        }
    };
    drawn.text().to_owned()
}

/// How far down a chief goes.
#[must_use]
pub fn top_of(room: Room) -> f64 {
    js::round(room.high * 0.3)
}

/// A bar that begins at a place, so wide and so high.
fn bar(drawn: &mut Pen, x: f64, y: f64, wide: f64, high: f64) {
    drawn
        .move_to(x, y)
        .line(x + wide, y)
        .line(x + wide, y + high)
        .line(x, y + high)
        .close();
}

/// What has the second tincture in a field below a chief that goes from the one to the other again and again.
#[must_use]
pub fn rows_of(varied: Varied, room: Room) -> String {
    let (top, mut drawn) = (top_of(room), pen());
    match varied {
        Varied::Barry => {
            let high = (room.high - top) / 6.0;
            let mut y = top + high;
            while y < room.high {
                bar(&mut drawn, 0.0, y, 200.0, high);
                y += 2.0 * high;
            }
        }
        Varied::Paly => {
            let mut x = 200.0 / 6.0;
            while x < 200.0 {
                bar(&mut drawn, x, top, 200.0 / 6.0, room.high);
                x += 400.0 / 6.0;
            }
        }
        Varied::Bendy => {
            let high = 25.0;
            let mut y = -5.0 * high;
            while y < 6.0 * high {
                let way = [
                    ([-FAR, y], None),
                    ([FAR, y], None),
                    ([FAR, y + high], None),
                    ([-FAR, y + high], None),
                ];
                along(&[&way], [100.0, room.middle], 45.0, &mut drawn);
                y += 2.0 * high;
            }
        }
        Varied::Checky => {
            let side = 40.0;
            let mut row = 0_u32;
            while top + f64::from(row) * side < room.high {
                let mut x = if row % 2 == 1 { 0.0 } else { side };
                while x < 200.0 {
                    bar(&mut drawn, x, top + f64::from(row) * side, side, side);
                    x += 2.0 * side;
                }
                row += 1;
            }
        }
        Varied::Lozengy => {
            let (wide, high) = (25.0, 34.0);
            let mut y = top;
            while y < room.high + high {
                let mut x = 0.0;
                while x <= 200.0 {
                    drawn
                        .move_to(x, y - high)
                        .line(x + wide, y)
                        .line(x, y + high)
                        .line(x - wide, y)
                        .close();
                    x += 2.0 * wide;
                }
                y += 2.0 * high;
            }
        }
    }
    drawn.text().to_owned()
}

/// Bands through `middle`, one over another, each turned by so many degrees.
fn bands(edge: Edge, half: f64, middle: Point, degrees: &[f64]) -> Pen {
    let mut drawn = pen();
    for turn in degrees {
        band(edge, half, middle, *turn, &mut drawn);
    }
    drawn
}

/// What lies on the field, as a path. A bordure isn't one: it goes along the outline of the shield.
#[must_use]
pub fn ordinary_of(kind: Ordinary, room: Room, edge: Edge, is_wide: bool) -> String {
    let Room { middle, .. } = room;
    let half = if is_wide { WIDE } else { NARROW };
    let drawn = match kind {
        Ordinary::Chief => beyond(edge, [100.0, top_of(room)], 180.0),
        Ordinary::Fess => bands(edge, half, [100.0, middle], &[0.0]),
        Ordinary::Pale => bands(edge, half, [100.0, middle], &[90.0]),
        Ordinary::Bend => bands(edge, half, [100.0, middle], &[45.0]),
        Ordinary::Chevron => chevron(middle - CHEVRON_UP, CHEVRON_HIGH),
        Ordinary::Cross => bands(Edge::Straight, half, [100.0, middle - RISE], &[0.0, 90.0]),
        Ordinary::Saltire => bands(Edge::Straight, half, [100.0, middle], &[-45.0, 45.0]),
        Ordinary::Bordure => pen(),
    };
    drawn.text().to_owned()
}

/// What a charge can lie beside.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Beside {
    /// A band along the top.
    Chief,
    /// A level band through the middle.
    Fess,
    /// A band aslant.
    Bend,
    /// A band with a point.
    Chevron,
    /// An upright band and a level one.
    Cross,
    /// Two bands aslant that cross.
    Saltire,
}

impl From<Beside> for Ordinary {
    fn from(beside: Beside) -> Self {
        match beside {
            Beside::Chief => Self::Chief,
            Beside::Fess => Self::Fess,
            Beside::Bend => Self::Bend,
            Beside::Chevron => Self::Chevron,
            Beside::Cross => Self::Cross,
            Beside::Saltire => Self::Saltire,
        }
    }
}

/// How far a place is from what lies on the field between the charges. It is less than 0 within it.
#[must_use]
pub fn away_from(kind: Beside, room: Room, edge: Edge, [x, y]: Point) -> f64 {
    let (out, down) = ((x - 100.0).abs(), y - room.middle);
    let teeth = if edge == Edge::Straight { 0.0 } else { 8.0 };
    match kind {
        Beside::Chief => y - top_of(room) - teeth,
        Beside::Fess => down.abs() - NARROW - teeth,
        Beside::Bend => (x - 100.0 - down).abs() / SQRT_2 - NARROW - teeth,
        Beside::Chevron => {
            let from = down + CHEVRON_UP - out;
            (-from).max(from - CHEVRON_HIGH) / SQRT_2
        }
        Beside::Cross => out.min((down + RISE).abs()) - NARROW,
        Beside::Saltire => (out - down.abs()).abs() / SQRT_2 - NARROW,
    }
}
