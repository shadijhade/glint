//! A small sun with its planets, each on its own way round it, as a clockwork of the sky shows them.

use super::maker::{HEAD, How, Maker, SCENE, Use, behind_name, slider};
use super::svg::{Point, Value, both, drawing, glow, graded, path, pen, short, tag};
use crate::making::chance::{Dice, dice_of};
use crate::making::js;
use crate::making::math;
use crate::{english, says};
use glint_model::num::{saturating_u32, saturating_usize};
use std::f64::consts::PI;
use std::sync::LazyLock;

/// A sun with planets on their ways round it, and a belt of stones between them.
pub static ORBITS: Maker = Maker {
    id: "orbits",
    label: english!("Orbits"),
    detail: english!("Planets on their way round a sun"),
    uses: &[Use::Scene, Use::Head],
    sliders: &[
        slider("planets", english!("Planets"), 1.0, 9.0, 6.0),
        slider("size", english!("Size of the planets"), 10.0, 100.0, 45.0),
        slider("tilt", english!("Tilt"), 0.0, 100.0, 45.0),
        slider("belt", english!("Belt of stones"), 0.0, 100.0, 50.0),
    ],
    drawn: draw,
};

fn draw(how: &How) -> String {
    let is_head = how.what == Use::Head;
    let mut throws = dice_of(&format!("{} orbits", js::text(how.seed)));
    // A head shows the same from farther away.
    let lie = Lie {
        x: if is_head {
            throws.between(1760.0, 1870.0)
        } else {
            throws.between(1040.0, 1240.0)
        },
        y: if is_head { 54.0 } else { throws.between(590.0, 690.0) },
        turn: throws.between(-26.0, -12.0) * if is_head { 0.4 } else { 1.0 },
        scale: if is_head { 0.34 } else { 1.0 },
    };
    let place = format!(
        "translate({} {}) rotate({}) scale({})",
        short(lie.x, 1),
        short(lie.y, 1),
        short(lie.turn, 1),
        js::text(lie.scale)
    );
    let system = tag("g", &says!["transform": place], &system_of(how, &lie));
    if is_head {
        behind_name(&DEFS, &[system])
    } else {
        drawing(SCENE.wide, SCENE.high, &[tag("defs", &[], &DEFS), system])
    }
}

/// Where the sun is, how its planets' ways lie round it, and from how far all of it is seen.
struct Lie {
    x: f64,
    y: f64,
    turn: f64,
    scale: f64,
}

/// The colors of a planet, on the side to the sun and on the other one.
struct Colors {
    day: &'static str,
    night: &'static str,
}

/// The colors of the planets, on the side to the sun and on the other one.
const COLORS: [Colors; 4] = [
    Colors {
        day: "@accent",
        night: "@accent-30",
    },
    Colors {
        day: "@folder",
        night: "@folder-30",
    },
    Colors {
        day: "@second",
        night: "@second-30",
    },
    Colors {
        day: "@accent-65",
        night: "@accent-20",
    },
];

/// The light of the sun, and a planet's way from day to night.
static DEFS: LazyLock<String> = LazyLock::new(|| {
    let ways = COLORS.iter().enumerate().map(|(at, colors)| {
        let stops = [(0.4, colors.day, None), (1.0, colors.night, None)];
        graded(&format!("p{at}"), &stops, None)
    });
    [glow("light", "@second", 0.6)].into_iter().chain(ways).collect()
});

/// A planet before it has a place: which one it is, how far from the sun and how large, and the dice that are its own.
struct Planet {
    nth: f64,
    far: f64,
    wide: f64,
    throws: Dice,
}

/// The sun in the middle, and all that turns round it.
#[expect(clippy::float_cmp, reason = "the number of a planet is a whole number")]
fn system_of(how: &How, lie: &Lie) -> String {
    let (planets, size, tilt, belt) = (
        how.value("planets"),
        how.value("size"),
        how.value("tilt"),
        how.value("belt"),
    );
    let is_head = how.what == Use::Head;
    let seed = js::text(how.seed);
    let flat = 1.0 - tilt * 0.0078;
    let gap = 840.0 / planets;
    let belt_at = (planets * 0.45).floor();
    let thin = if is_head { 3.0 } else { 1.6 };
    let planet = |nth: u32| {
        let mut throws = dice_of(&format!("{seed} planet {nth}"));
        let nth = f64::from(nth);
        let beyond = if nth >= belt_at && belt > 0.0 { 0.5 } else { 0.0 };
        let far = 170.0 + (nth + throws.between(0.1, 0.5) + beyond) * gap;
        let wide = (14.0 + size * 0.7)
            * (0.35 + 0.85 * math::sin((PI * (nth + 1.4)) / (planets + 1.6)))
            * throws.between(0.7, 1.15);
        Planet { nth, far, wide, throws }
    };
    let mut all: Vec<Planet> = (0..saturating_u32(planets)).map(planet).collect();
    let sides = if is_head {
        [HEAD.wide, HEAD.high]
    } else {
        [SCENE.wide, SCENE.high]
    };
    let mut others: Vec<Point> = Vec::new();
    let mut worlds = String::new();
    for planet in &mut all {
        let [x, y] = free_of(&mut planet.throws, planet.far, flat, &others, sides, lie);
        others.push([x, y]);
        worlds.push_str(&world(&mut planet.throws, planet.nth, x, y, planet.wide, thin));
    }
    let way = |planet: &Planet| {
        let says = says![
            "rx": planet.far,
            "ry": planet.far * flat,
            "stroke-dasharray": (planet.nth % 3.0 == 1.0).then_some("4 12"),
        ];
        tag("ellipse", &says, "")
    };
    let ways: String = all.iter().map(way).collect();
    let lines = says![
        "fill": "none",
        "stroke": "@accent",
        "stroke-opacity": 0.45,
        "stroke-width": thin,
        "stroke-linecap": "round",
    ];
    let marks = says![
        "r": 82.0,
        "stroke": "@second",
        "stroke-width": 9.0,
        "stroke-dasharray": "2.6 10.28",
        "fill": "none",
    ];
    [
        tag("g", &lines, &ways),
        stones(
            &mut dice_of(&format!("{seed} stones")),
            170.0 + (belt_at + 0.3) * gap,
            flat,
            belt,
        ),
        tag("circle", &says!["r": 330.0, "fill": "url(#light)"], ""),
        tag("circle", &says!["r": 54.0, "fill": "@second"], ""),
        tag("circle", &marks, ""),
        worlds,
    ]
    .concat()
}

/// A place on the way of a planet that is in the drawing, and as far as can be from the other planets.
fn free_of(throws: &mut Dice, far: f64, flat: f64, others: &[Point], [wide, high]: [f64; 2], lie: &Lie) -> Point {
    let Lie { x, y, turn, scale } = *lie;
    let (cos, sin) = (
        math::cos((turn * PI) / 180.0) * scale,
        math::sin((turn * PI) / 180.0) * scale,
    );
    let (mut best, mut place) = (f64::NEG_INFINITY, [far, 0.0]);
    for _ in 0..40 {
        let way = throws.between(0.0, 2.0 * PI);
        let (to_x, to_y) = (math::cos(way) * far, math::sin(way) * far * flat);
        let (seen_x, seen_y) = (x + to_x * cos - to_y * sin, y + to_x * sin + to_y * cos);
        let edge = seen_x
            .min(wide - seen_x)
            .min((seen_y / high) * wide)
            .min((1.0 - seen_y / high) * wide);
        let near = others
            .iter()
            .map(|[other_x, other_y]| math::hypot2(to_x - other_x, to_y - other_y))
            .fold(700.0, f64::min);
        let good = near + (edge - wide * 0.09).min(0.0) * 20.0;
        if good > best {
            (best, place) = (good, [to_x, to_y]);
        }
    }
    place
}

/// A planet with its bright side to the sun. Some have a ring, some have stripes, and some have a moon.
fn world(throws: &mut Dice, nth: f64, x: f64, y: f64, size: f64, thin: f64) -> String {
    let (kind, lean) = (throws.next(), throws.between(-30.0, 30.0));
    let color = saturating_usize(nth) % COLORS.len();
    let lines = says!["fill": "none", "stroke": COLORS[color].day, "stroke-linecap": "round"];
    let toward = short((math::atan2(y, x) * 180.0) / PI - 90.0, 0);
    let says = says![
        "r": size,
        "fill": format!("url(#p{color})"),
        "transform": format!("rotate({toward})"),
    ];
    let ground = tag("circle", &says, "");
    let all = if kind < 0.35 && size > 20.0 {
        ringed(&ground, size, lean, &lines)
    } else if kind < 0.65 && size > 20.0 {
        let turned = says!["transform": format!("rotate({})", short(lean, 0))];
        [ground, tag("g", &turned, &stripes(size))].concat()
    } else if kind < 0.85 {
        [ground, moon(size, throws.between(0.0, 6.0), thin, &lines)].concat()
    } else {
        ground
    };
    let moved = says!["transform": format!("translate({} {})", short(x, 1), short(y, 1))];
    tag("g", &moved, &all)
}

/// A planet in its ring, the front half of which is before it.
fn ringed(ground: &str, size: f64, lean: f64, lines: &[(&str, Value)]) -> String {
    let (wide, high) = (size * 1.95, size * 0.5);
    let front = format!(
        "M{} 0A{} {} 0 0 0 {} 0",
        short(-wide, 1),
        short(wide, 1),
        short(high, 1),
        short(wide, 1)
    );
    let turned = says![
        "stroke-width": size * 0.2,
        "stroke-opacity": 0.75,
        "transform": format!("rotate({})", short(lean, 0)),
    ];
    let look = both(lines, &turned);
    [
        tag("ellipse", &both(&says!["rx": wide, "ry": high], &look), ""),
        ground.to_owned(),
        tag("path", &both(&says!["d": front], &look), ""),
    ]
    .concat()
}

fn stripes(size: f64) -> String {
    let mut drawn = pen();
    for at in [-0.5_f64, -0.12, 0.3, 0.62] {
        let half = (1.0 - at * at).sqrt() * size * 0.86;
        drawn.move_to(-half, at * size).line(half, at * size);
    }
    let says = says![
        "stroke": "@window",
        "stroke-opacity": 0.3,
        "stroke-width": size * 0.13,
        "stroke-linecap": "round",
    ];
    path(&drawn, &says)
}

fn moon(size: f64, way: f64, thin: f64, lines: &[(&str, Value)]) -> String {
    let far = size * 1.6 + 8.0;
    let place = says!["cx": math::cos(way) * far, "cy": math::sin(way) * far];
    let round = both(
        &both(&says!["r": far], lines),
        &says!["stroke-opacity": 0.4, "stroke-width": thin * 0.8],
    );
    let ball = says!["r": 3.0 + size * 0.14, "fill": "@text", "fill-opacity": 0.8];
    [tag("circle", &round, ""), tag("circle", &both(&place, &ball), "")].concat()
}

/// Small stones on a wide way of their own.
fn stones(throws: &mut Dice, far: f64, flat: f64, many: f64) -> String {
    let (mut small, mut large) = (pen(), pen());
    let mut nth = 0.0;
    while nth < many * 3.0 {
        let (way, away) = (throws.between(0.0, 2.0 * PI), far + throws.bell() * 17.0);
        let lines = if throws.does(0.25) { &mut large } else { &mut small };
        lines.dot(math::cos(way) * away, math::sin(way) * away * flat);
        nth += 1.0;
    }
    let look = says!["stroke": "@text", "stroke-opacity": 0.5, "stroke-linecap": "round"];
    [
        path(&small, &both(&look, &says!["stroke-width": 3.0])),
        path(&large, &both(&look, &says!["stroke-width": 6.0])),
    ]
    .concat()
}
