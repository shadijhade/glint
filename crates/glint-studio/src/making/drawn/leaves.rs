//! Branches with leaves, each leaf with a bright half and a dark one, as a herbarium or an old wallpaper has them.

use super::maker::{HEAD, How, Maker, SCENE, Use, behind_name, repeated, slider, tiled};
use super::noise::within;
use super::svg::{Pen, Point, drawing, path, pen};
use crate::making::chance::{Dice, dice_of};
use crate::making::js;
use crate::making::math;
use crate::{english, says};
use glint_model::num::{nearest_f64, saturating_u32, saturating_usize};
use std::f64::consts::PI;

/// Branches with leaves and berries: from the edges of the window, along the head, or up a tile without an end.
pub static LEAVES: Maker = Maker {
    id: "leaves",
    label: english!("Leaves"),
    detail: english!("Branches that grow in from the edges"),
    uses: &[Use::Scene, Use::Pattern, Use::Head],
    sliders: &[
        slider("branches", english!("Branches"), 1.0, 9.0, 6.0),
        slider("size", english!("Size of the leaves"), 0.0, 100.0, 50.0),
        slider("slim", english!("Slim leaves"), 0.0, 100.0, 50.0),
        slider("bend", english!("Bend"), 0.0, 100.0, 50.0),
        slider("berries", english!("Berries"), 0.0, 100.0, 30.0),
    ],
    drawn: draw,
};

fn draw(how: &How) -> String {
    match how.what {
        Use::Pattern => tile(how),
        Use::Head => head(how),
        Use::Scene => scene(how),
    }
}

/// Where a branch of a scene comes in, which way it goes and turns, how long it is and its leaves are, and which of
/// the colors it has.
struct Place {
    from: Point,
    way: f64,
    turn: f64,
    long: f64,
    leaf: f64,
    color: usize,
}

/// Where the branches of a scene come in, the first ones first, and how each turns on its way.
const PLACES: [Place; 9] = [
    Place {
        from: [1650.0, 880.0],
        way: -2.86,
        turn: 0.75,
        long: 1010.0,
        leaf: 1.0,
        color: 0,
    },
    Place {
        from: [1560.0, 1040.0],
        way: -1.7,
        turn: -0.85,
        long: 900.0,
        leaf: 1.25,
        color: 1,
    },
    Place {
        from: [1640.0, 30.0],
        way: 2.85,
        turn: -0.95,
        long: 540.0,
        leaf: 0.9,
        color: 0,
    },
    Place {
        from: [330.0, 1040.0],
        way: -1.95,
        turn: 0.9,
        long: 470.0,
        leaf: 0.8,
        color: 2,
    },
    Place {
        from: [1000.0, 1040.0],
        way: -1.95,
        turn: -0.5,
        long: 480.0,
        leaf: 0.75,
        color: 3,
    },
    Place {
        from: [1650.0, 560.0],
        way: -2.75,
        turn: -0.4,
        long: 430.0,
        leaf: 0.7,
        color: 2,
    },
    Place {
        from: [130.0, 1040.0],
        way: -1.2,
        turn: -0.7,
        long: 330.0,
        leaf: 0.65,
        color: 1,
    },
    Place {
        from: [1180.0, -40.0],
        way: 1.95,
        turn: 0.6,
        long: 330.0,
        leaf: 0.7,
        color: 2,
    },
    Place {
        from: [690.0, 1040.0],
        way: -1.3,
        turn: 0.5,
        long: 330.0,
        leaf: 0.65,
        color: 0,
    },
];

/// The two halves of a leaf, its branch and its berries.
#[derive(Clone, Copy)]
struct Colors {
    bright: &'static str,
    dark: &'static str,
    stem: &'static str,
    berry: &'static str,
}

/// The two halves of a leaf, its branch and its berries.
const COLORS: [Colors; 4] = [
    Colors {
        bright: "@accent-62",
        dark: "@accent-44",
        stem: "@accent-50",
        berry: "@second",
    },
    Colors {
        bright: "@second-62",
        dark: "@second-44",
        stem: "@second-50",
        berry: "@accent",
    },
    Colors {
        bright: "@accent-32",
        dark: "@accent-21",
        stem: "@accent-26",
        berry: "@second-70",
    },
    Colors {
        bright: "@folder-62",
        dark: "@folder-44",
        stem: "@folder-50",
        berry: "@accent",
    },
];

/// A branch that has no leaves yet.
struct Branch {
    /// The places where they are, from the first to the last, and which way the branch goes there.
    places: Vec<Point>,
    ways: Vec<f64>,
    /// How long a leaf is.
    leaf: f64,
    /// From 0 for round leaves to 1 for slim ones.
    slim: f64,
    /// How broad the branch is.
    thick: f64,
    /// Whether it goes on without an end. Then all its leaves are as large.
    is_endless: bool,
}

fn scene(how: &How) -> String {
    let seed = js::text(how.seed);
    let branch = |(nth, place): (usize, &Place)| {
        let Place {
            from: [x, y],
            way,
            turn,
            long,
            leaf,
            color,
        } = *place;
        let mut throws = dice_of(&format!("{seed} branch {nth}"));
        let aside = throws.between(-60.0, 60.0);
        let from = if x > 1600.0 { [x, y + aside] } else { [x + aside, y] };
        let size = (66.0 + how.value("size") * 1.15) * leaf * throws.between(0.85, 1.15);
        let slim = slim_of(how.value("slim"), &mut throws);
        let count = count_of(long * throws.between(0.9, 1.1), size, slim);
        let bend = turn * (how.value("bend") / 50.0) * throws.between(0.75, 1.25);
        let start = way + throws.between(-0.12, 0.12) + (turn - bend) / 2.0;
        let (places, ways) = bough(from, start, bend, long, count);
        let branch = Branch {
            places,
            ways,
            leaf: size,
            slim,
            thick: 3.4,
            is_endless: false,
        };
        let drawn = grown(&branch, &mut throws, how.value("berries"), &COLORS[color], None);
        (color, drawn)
    };
    let all: Vec<(usize, String)> = PLACES
        .iter()
        .take(saturating_usize(how.value("branches")))
        .enumerate()
        .map(branch)
        .collect();
    // What is pale is behind the others.
    let behind = all.iter().filter(|(color, _)| *color == 2);
    let before = all.iter().filter(|(color, _)| *color != 2).rev();
    let parts: Vec<&str> = behind.chain(before).map(|(_, drawn)| drawn.as_str()).collect();
    drawing(SCENE.wide, SCENE.high, &parts)
}

/// A branch of a head: how large its leaves are, how far it swings, how far down it is, and which of the colors it has.
struct Across {
    size: f64,
    swing: f64,
    y: f64,
    color: usize,
}

/// The branches of a head, the first ones first. All of them come in from its end, and each grows in three steps.
const ACROSS: [Across; 3] = [
    Across {
        size: 1.0,
        swing: 0.26,
        y: 54.0,
        color: 0,
    },
    Across {
        size: 0.8,
        swing: -0.26,
        y: 44.0,
        color: 2,
    },
    Across {
        size: 0.62,
        swing: 0.4,
        y: 50.0,
        color: 3,
    },
];

#[expect(clippy::float_cmp, reason = "a branch that is all there is one whole, and no less")]
fn head(how: &How) -> String {
    let seed = js::text(how.seed);
    let (branches, bend) = (how.value("branches"), how.value("bend"));
    let branch = |(across, nth): (&Across, u32)| {
        let Across { size, swing, y, color } = *across;
        let mut throws = dice_of(&format!("{seed} branch {nth}"));
        let leaf = (38.0 + how.value("size") * 0.3) * size;
        let slim = slim_of(how.value("slim"), &mut throws);
        let (start, step) = (throws.between(0.0, 6.0), step_of(leaf, slim) * AIRY);
        let far = within((branches - f64::from(nth) * 3.0) / 3.0, 0.0, 1.0);
        let place = |at: f64| {
            let x = HEAD.wide + 30.0 - at * step;
            [x, y + math::sin(x / 105.0 + start) * swing * bend]
        };
        let count = js::round(((HEAD.wide - HEAD.from) * far) / step);
        let places: Vec<Point> = (0..saturating_u32(count)).map(f64::from).map(place).collect();
        let branch = Branch {
            ways: ways_of(&places),
            places,
            leaf,
            slim,
            thick: 1.8,
            is_endless: far == 1.0,
        };
        grown(&branch, &mut throws, how.value("berries"), &COLORS[color], None)
    };
    let mut all: Vec<String> = ACROSS
        .iter()
        .take(saturating_usize((branches / 3.0).ceil()))
        .zip(0..)
        .map(branch)
        .collect();
    all.reverse();
    behind_name("", &all)
}

/// Branches that go from the foot to the top without an end, side by side.
fn tile(how: &How) -> String {
    let seed = js::text(how.seed);
    let apart = 190.0 - how.value("branches") * 9.0;
    let (wide, high) = (nearest_f64(COLORS.len()) * apart, 480.0);
    let colors = dice_of(&format!("{seed} colors")).mixed(&COLORS);
    let branch = |(color, nth): (&Colors, u32)| {
        let mut throws = dice_of(&format!("{seed} branch {nth}"));
        let leaf = 34.0 + how.value("size") * 0.5;
        let slim = slim_of(how.value("slim"), &mut throws);
        let start = throws.between(0.0, 1.0);
        let turns = throws.whole(1.0, 2.0);
        let steps = 2.0 * js::round(high / step_of(leaf, slim) / AIRY / 2.0);
        let place = |at: f64| {
            let far = at / steps;
            let swing = (how.value("bend") * 0.5) / turns;
            [
                (f64::from(nth) + 0.5) * apart + math::sin((far * turns + start) * 2.0 * PI) * swing,
                high * (1.0 - far),
            ]
        };
        let places: Vec<Point> = (0..saturating_u32(steps + 1.0)).map(f64::from).map(place).collect();
        let branch = Branch {
            ways: ways_of(&places),
            places,
            leaf,
            slim,
            thick: 1.8,
            is_endless: true,
        };
        grown(&branch, &mut throws, how.value("berries"), color, Some([wide, high]))
    };
    let branches: Vec<String> = colors.iter().zip(0..).map(branch).collect();
    tiled(wide, high, 0.52, "", &branches)
}

/// How slim the leaves of one branch are: not all are as the slider says.
fn slim_of(slim: f64, throws: &mut Dice) -> f64 {
    within(slim + throws.between(-25.0, 25.0), 0.0, 100.0) / 100.0
}

/// How much farther the leaves are from each other where a branch has no end.
const AIRY: f64 = 1.25;

/// Half the breadth of a leaf.
fn broad_of(leaf: f64, slim: f64) -> f64 {
    leaf * (0.36 - slim * 0.24)
}

/// How far it is from one leaf to the next, so that they don't cover each other.
fn step_of(leaf: f64, slim: f64) -> f64 {
    (leaf * 0.29).max(broad_of(leaf, slim) * 1.3)
}

fn count_of(long: f64, leaf: f64, slim: f64) -> f64 {
    js::round(long / step_of(leaf, slim)).max(4.0)
}

/// Places on a branch that turns more and more on its way. With them comes which way it goes at each.
fn bough(from: Point, way: f64, turn: f64, long: f64, count: f64) -> (Vec<Point>, Vec<f64>) {
    let (mut places, mut ways) = (vec![from], vec![way]);
    let [mut x, mut y] = from;
    let mut nth = 1.0;
    while nth <= count {
        let next = way + turn * math::pow(nth / count, 1.2);
        (x, y) = (
            x + (math::cos(next) * long) / count,
            y + (math::sin(next) * long) / count,
        );
        places.push([x, y]);
        ways.push(next);
        nth += 1.0;
    }
    (places, ways)
}

/// Which way a branch goes at each of its places.
fn ways_of(places: &[Point]) -> Vec<f64> {
    let way = |at: usize| {
        let (from, to) = (places[at.saturating_sub(1)], places[(at + 1).min(places.len() - 1)]);
        math::atan2(to[1] - from[1], to[0] - from[0])
    };
    (0..places.len()).map(way).collect()
}

/// A branch with its leaves and berries. With the `sides` of a tile, what goes over one is at the other side too.
#[expect(clippy::float_cmp, reason = "the number of a place is a whole number")]
fn grown(branch: &Branch, throws: &mut Dice, berries: f64, colors: &Colors, sides: Option<Point>) -> String {
    let Branch {
        places,
        ways,
        leaf,
        slim,
        thick,
        is_endless,
    } = branch;
    let (mut lines, mut fruits) = (pen(), pen());
    lines.soft(places, false);
    let mut halves = [pen(), pen()];
    let last = nearest_f64(places.len()) - 1.0;
    for ((place, way), nth) in places.iter().zip(ways).zip(0_u32..) {
        let nth = f64::from(nth);
        let (size, aside, chance, turn) = (
            throws.between(0.84, 1.12),
            throws.between(-0.12, 0.12),
            throws.next(),
            throws.next(),
        );
        if nth == 0.0 {
            continue;
        }
        let far = nth / last;
        let is_end = nth == last && !is_endless;
        // The leaves in the middle are the largest, and those at the end stand closer to the branch.
        let large = if *is_endless {
            0.95
        } else {
            0.5 + 0.62 * math::sin(PI * (0.12 + far * 0.8).min(1.0))
        };
        let long = leaf * size * large;
        let open = if is_end {
            0.0
        } else if *is_endless {
            0.82
        } else {
            1.05 - far * 0.5
        };
        let hand = if nth % 2.0 == 0.0 { -1.0 } else { 1.0 };
        let (to_leaf, to_berries) = (way + hand * open + aside, way - hand * (0.5 + turn * 0.5));
        for at in copies_of(*place, to_leaf, long, sides) {
            leaf_of(&mut halves, at, to_leaf, long, *slim, hand * 0.12);
        }
        if chance * 100.0 > berries * 0.5 || is_end {
            continue;
        }
        for at in copies_of(*place, to_berries, leaf * 0.4, sides) {
            stalks(&mut lines, &mut fruits, at, to_berries, leaf * 0.36);
        }
    }
    let stem = says!["fill": "none", "stroke": colors.stem, "stroke-width": *thick, "stroke-linecap": "round"];
    let berry = says![
        "fill": "none",
        "stroke": colors.berry,
        "stroke-width": leaf * 0.1 + 1.6,
        "stroke-linecap": "round",
    ];
    [
        path(&lines, &stem),
        path(&halves[0], &says!["fill": colors.bright]),
        path(&halves[1], &says!["fill": colors.dark]),
        path(&fruits, &berry),
    ]
    .concat()
}

/// Where something begins that goes `long` toward `way`: there, and in a tile beyond each edge that it goes over.
fn copies_of([x, y]: Point, way: f64, long: f64, sides: Option<Point>) -> Vec<Point> {
    let Some([wide, high]) = sides else {
        return vec![[x, y]];
    };
    let (to_x, to_y) = ((math::cos(way) * long) / 2.0, (math::sin(way) * long) / 2.0);
    repeated(x + to_x, y + to_y, long * 0.62, wide, high)
        .into_iter()
        .map(|[at_x, at_y]| [at_x - to_x, at_y - to_y])
        .collect()
}

/// The two halves of a leaf from a place toward `way`.
fn leaf_of([one, other]: &mut [Pen; 2], [x, y]: Point, way: f64, long: f64, slim: f64, bend: f64) {
    let (cos, sin, broad) = (math::cos(way), math::sin(way), broad_of(long, slim));
    let at = |along: f64, aside: f64| -> Point {
        let off = aside * broad + bend * long * along * along;
        [x + cos * along * long - sin * off, y + sin * along * long + cos * off]
    };
    let (tip, shoulder, round) = (at(1.0, 0.0), 0.62 + 0.36 * (1.0 - slim), 1.35 - 0.6 * slim);
    one.move_to(x, y)
        .curve(at(0.16, 1.3), at(shoulder, round), tip[0], tip[1])
        .bend(at(0.5, 0.03), x, y)
        .close();
    other
        .move_to(x, y)
        .curve(at(0.16, -1.3), at(shoulder, -round), tip[0], tip[1])
        .bend(at(0.5, -0.1), x, y)
        .close();
}

/// Three berries on their stalks.
fn stalks(lines: &mut Pen, fruits: &mut Pen, [x, y]: Point, way: f64, long: f64) {
    for aside in [-0.5_f64, 0.0, 0.45] {
        let far = long * (1.0 - aside.abs() * 0.4);
        let (to_x, to_y) = (x + math::cos(way + aside) * far, y + math::sin(way + aside) * far);
        lines.move_to(x, y).bend(
            [x + math::cos(way) * long * 0.5, y + math::sin(way) * long * 0.5],
            to_x,
            to_y,
        );
        fruits.dot(to_x, to_y);
    }
}
