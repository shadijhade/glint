//! The night sky as an old chart shows it: stars of all sizes, constellations, and the circles that they turn in.

use super::maker::{HEAD, How, Maker, SCENE, Use, behind_name, repeated, slider, tiled};
use super::noise::in_round;
use super::svg::{Pen, Point, Stop, both, drawing, graded, path, pen, radiant, short, tag};
use crate::making::chance::{Dice, dice_of};
use crate::making::js;
use crate::making::math;
use crate::{english, says};
use glint_model::num::{nearest_f64, saturating_u32};
use std::f64::consts::PI;

/// A chart of the night sky: stars, the Milky Way, constellations and the circles of the chart.
pub static STARS: Maker = Maker {
    id: "stars",
    label: english!("Constellations"),
    detail: english!("A chart of the night sky"),
    uses: &[Use::Scene, Use::Pattern, Use::Head],
    sliders: &[
        slider("stars", english!("Stars"), 5.0, 100.0, 50.0),
        slider("signs", english!("Constellations"), 0.0, 9.0, 5.0),
        slider("milky", english!("Milky Way"), 0.0, 100.0, 50.0),
        slider("circles", english!("Circles of the chart"), 0.0, 8.0, 4.0),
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

/// Where the constellations of a scene are, the first ones first.
const PLACES: [Point; 9] = [
    [360.0, 800.0],
    [1280.0, 260.0],
    [1180.0, 760.0],
    [760.0, 420.0],
    [1460.0, 560.0],
    [700.0, 850.0],
    [240.0, 420.0],
    [1000.0, 130.0],
    [1500.0, 880.0],
];

fn scene(how: &How) -> String {
    let (wide, high) = (SCENE.wide, SCENE.high);
    let seed = js::text(how.seed);
    let mut throws = dice_of(&format!("{seed} milky"));
    // The Milky Way goes from the lower left up to the right.
    let (middle_x, middle_y, turn) = (
        throws.between(950.0, 1150.0),
        throws.between(480.0, 620.0),
        throws.between(-38.0, -24.0),
    );
    let (to_x, to_y) = (math::cos((turn * PI) / 180.0), math::sin((turn * PI) / 180.0));
    let stars = how.value("stars");
    let milk = how.value("milky") / 100.0;
    let mut sky = sky_of(1.15);
    let mut all = dice_of(&format!("{seed} stars"));
    let mut nth = 0.0;
    while nth < 700.0 {
        let (x, y, size) = (all.next() * wide, all.next() * high, all.next());
        let (along, aside) = (all.between(-1100.0, 1100.0), all.bell() * 95.0);
        if nth < stars * 5.0 {
            sky.put(x, y, size);
        }
        if nth < stars * 14.0 * milk {
            sky.put(
                middle_x + to_x * along - to_y * aside,
                middle_y + to_y * along + to_x * aside,
                size * 0.97,
            );
        }
        nth += 1.0;
    }
    let turned = format!(
        "rotate({} {} {})",
        short(turn, 1),
        short(middle_x, 1),
        short(middle_y, 1)
    );
    let place = says!["cx": middle_x, "cy": middle_y, "transform": turned];
    let lights = [
        milk_of("a", "@accent", 0.36 * milk),
        milk_of("b", "@second", 0.32 * milk),
    ];
    let parts = [
        tag("defs", &[], &lights.concat()),
        tag(
            "ellipse",
            &both(&place, &says!["rx": 1050.0, "ry": 270.0, "fill": "url(#a)"]),
            "",
        ),
        tag(
            "ellipse",
            &both(&place, &says!["rx": 560.0, "ry": 120.0, "fill": "url(#b)"]),
            "",
        ),
        circles([1230.0, 1120.0], 210.0, how.value("circles"), 1.5),
        sky.drawn(),
        signs_of(
            &mut dice_of(&format!("{seed} signs")),
            how.value("signs"),
            &PLACES,
            1.0,
            "@accent",
        ),
    ];
    drawing(wide, high, &parts)
}

fn head(how: &How) -> String {
    let (from, wide, high) = (HEAD.from, HEAD.wide, HEAD.high);
    let seed = js::text(how.seed);
    let mut sky = sky_of(0.6);
    let mut all = dice_of(&format!("{seed} stars"));
    let mut nth = 0.0;
    while nth < how.value("stars") * 3.5 {
        let (x, y, size) = (all.between(from, wide), all.next() * high, all.next());
        sky.put(x, y, size);
        nth += 1.0;
    }
    let places = [1880.0, 1690.0, 1510.0, 1340.0, 1180.0].map(|x| [x, 50.0]);
    let milky_way = says![
        "cx": 1720.0,
        "cy": 60.0,
        "rx": 620.0,
        "ry": 60.0,
        "fill": "url(#a)",
        "transform": "rotate(-3 1720 60)",
    ];
    let parts = [
        tag("ellipse", &milky_way, ""),
        circles([1830.0, 190.0], 56.0, how.value("circles"), 0.9),
        sky.drawn(),
        signs_of(
            &mut dice_of(&format!("{seed} signs")),
            (how.value("signs") / 2.0).ceil(),
            &places,
            0.4,
            "@accent",
        ),
    ];
    behind_name(&milk_of("a", "@accent", how.value("milky") * 0.0045), &parts)
}

/// In a tile the Milky Way goes from corner to corner, so that it goes on in the next one.
fn tile(how: &How) -> String {
    let side = 420.0;
    let seed = js::text(how.seed);
    let (stars, milky) = (how.value("stars"), how.value("milky"));
    let mut sky = sky_of(0.75);
    let mut put = |x: f64, y: f64, large: f64| {
        for [at_x, at_y] in repeated(in_round(x, side), in_round(y, side), 20.0, side, side) {
            sky.put(at_x, at_y, large);
        }
    };
    let mut all = dice_of(&format!("{seed} stars"));
    let mut nth = 0.0;
    while nth < 200.0 {
        let (x, y, large, aside) = (all.next() * side, all.next() * side, all.next(), all.bell() * 24.0);
        if nth < stars * 2.0 {
            put(x, y, large);
        }
        if nth < stars * milky * 0.03 {
            put(x + aside, side - x + aside, large * 0.9);
        }
        nth += 1.0;
    }
    let stop = |nth: f64| -> Stop {
        let strong = f64::midpoint(1.0, math::cos((nth * PI) / 2.0));
        (nth / 8.0, "@accent", Some(strong * strong * milky * 0.0025))
    };
    let milk: Vec<Stop> = (0..9).map(f64::from).map(stop).collect();
    let places = [[105.0, 110.0], [315.0, 310.0], [320.0, 95.0], [100.0, 320.0]];
    let rounds: String = repeated(210.0, 210.0, 44.0 * 9.2, side, side)
        .into_iter()
        .map(|place| circles(place, 44.0, how.value("circles"), 0.9))
        .collect();
    let parts = [
        tag("rect", &says!["width": side, "height": side, "fill": "url(#milk)"], ""),
        rounds,
        sky.drawn(),
        signs_of(
            &mut dice_of(&format!("{seed} signs")),
            (how.value("signs") / 2.3).ceil(),
            &places,
            0.55,
            "@text",
        ),
    ];
    let defs = graded("milk", &milk, Some(([0.0, 0.0], [side, side])));
    tiled(side, side, 0.8, &defs, &parts)
}

/// The stars of a sky, by how large they are. `scale` is how large all of them are.
struct Sky {
    scale: f64,
    small: Pen,
    middling: Pen,
    large: Pen,
    shining: Pen,
}

/// A sky with no stars in it yet. `scale` is how large they are.
fn sky_of(scale: f64) -> Sky {
    Sky {
        scale,
        small: pen(),
        middling: pen(),
        large: pen(),
        shining: pen(),
    }
}

impl Sky {
    /// Puts a star at a place. The nearer `size` is to 1 the larger it is, and only the last few have rays.
    fn put(&mut self, x: f64, y: f64, size: f64) {
        if size < 0.68 {
            self.small.dot(x, y);
        } else if size < 0.9 {
            self.middling.dot(x, y);
        } else if size < 0.965 {
            self.large.dot(x, y);
        } else {
            rays(&mut self.shining, x, y, (9.0 + (size - 0.965) * 400.0) * self.scale);
        }
    }

    fn drawn(&self) -> String {
        let dots = |lines: &Pen, wide: f64, stroke: &str, much: f64| {
            let says = says![
                "stroke": stroke,
                "stroke-opacity": much,
                "stroke-width": wide * self.scale,
                "stroke-linecap": "round",
            ];
            path(lines, &says)
        };
        [
            dots(&self.small, 2.8, "@text", 0.45),
            dots(&self.middling, 4.4, "@text", 0.7),
            dots(&self.large, 7.0, "@folder", 0.95),
            path(&self.shining, &says!["fill": "@second"]),
        ]
        .concat()
    }
}

/// A star with four rays.
fn rays(lines: &mut Pen, x: f64, y: f64, far: f64) {
    let middle = [x, y];
    lines
        .move_to(x, y - far)
        .bend(middle, x + far * 0.7, y)
        .bend(middle, x, y + far)
        .bend(middle, x - far * 0.7, y)
        .bend(middle, x, y - far)
        .close();
}

/// The light of the Milky Way.
fn milk_of(id: &str, color: &str, much: f64) -> String {
    radiant(id, &[(0.0, color, Some(much)), (1.0, color, Some(0.0))], None, None)
}

/// The circles in which the stars turn. Every other one has the marks of the hours.
fn circles([x, y]: Point, step: f64, count: f64, thin: f64) -> String {
    let dashes = format!("{} {}", short(thin, 1), short(thin * 9.0, 1));
    let marks = says!["stroke-dasharray": dashes, "stroke-width": thin * 7.0];
    let circle = |nth: f64| {
        let says = says!["cx": x, "cy": y, "r": step * (nth + 1.2)];
        if nth % 2.0 == 0.0 {
            tag("circle", &says, "")
        } else {
            tag("circle", &both(&says, &marks), "")
        }
    };
    let all: String = (0..saturating_u32(count)).map(f64::from).map(circle).collect();
    let look = says!["fill": "none", "stroke": "@accent", "stroke-opacity": 0.4, "stroke-width": thin];
    if count > 0.0 {
        tag("g", &look, &all)
    } else {
        String::new()
    }
}

/// So `many` constellations, each round one of the `places`. Their lines have the color `stroke`.
fn signs_of(throws: &mut Dice, many: f64, places: &[Point], scale: f64, stroke: &str) -> String {
    let (mut lines, mut dots, mut rings) = (pen(), pen(), pen());
    for ([middle_x, middle_y], nth) in places.iter().zip(0_u32..) {
        let all: Vec<Point> = sign_of(throws)
            .into_iter()
            .map(|[x, y]| [middle_x + x * scale, middle_y + y * scale])
            .collect();
        if f64::from(nth) >= many {
            continue;
        }
        for [from, to] in tree_of(&all) {
            join(&mut lines, all[from], all[to], 13.0 * scale);
        }
        for [x, y] in &all {
            dots.dot(*x, *y);
        }
        if let Some([x, y]) = all.first() {
            rings.circle(*x, *y, 13.0 * scale);
        }
    }
    let line = says!["fill": "none", "stroke": stroke, "stroke-width": (2.0 * scale).max(1.0)];
    let round = says!["stroke-width": 12.0 * scale, "stroke-linecap": "round"];
    [
        path(&lines, &both(&line, &says!["stroke-opacity": 0.65])),
        path(&rings, &line),
        path(&dots, &both(&line, &round)),
    ]
    .concat()
}

/// The stars of a constellation round its middle, none too near to another.
fn sign_of(throws: &mut Dice) -> Vec<Point> {
    let mut all: Vec<Point> = Vec::new();
    let count = throws.whole(5.0, 8.0);
    for _ in 0..60 {
        let place = [throws.between(-150.0, 150.0), throws.between(-105.0, 105.0)];
        let is_free = all.iter().all(|[x, y]| math::hypot2(x - place[0], y - place[1]) > 62.0);
        if is_free && nearest_f64(all.len()) < count {
            all.push(place);
        }
    }
    all
}

/// The shortest lines that join all of the `stars`, each from one of them to another.
fn tree_of(stars: &[Point]) -> Vec<[usize; 2]> {
    let mut lines = Vec::new();
    let mut joined = vec![0];
    let mut left: Vec<usize> = (1..stars.len()).collect();
    while !left.is_empty() {
        let (mut best, mut line) = (f64::INFINITY, [0, 0]);
        for from in &joined {
            for to in &left {
                let long = math::hypot2(stars[*from][0] - stars[*to][0], stars[*from][1] - stars[*to][1]);
                if long < best {
                    (best, line) = (long, [*from, *to]);
                }
            }
        }
        lines.push(line);
        joined.push(line[1]);
        left.retain(|star| *star != line[1]);
    }
    lines
}

/// A line from one star to another that ends a little before each of them.
fn join(lines: &mut Pen, [from_x, from_y]: Point, [to_x, to_y]: Point, gap: f64) {
    let long = math::hypot2(to_x - from_x, to_y - from_y);
    let (x, y) = (((to_x - from_x) / long) * gap, ((to_y - from_y) / long) * gap);
    lines.move_to(from_x + x, from_y + y).line(to_x - x, to_y - y);
}
