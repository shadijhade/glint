//! A landscape as a hiking map shows it: a line for each height, the fifth heavier, and a trail up to the summit.

use super::maker::{HEAD, How, Maker, SCENE, Use, behind_name, slider, tiled};
use super::noise::{FAR, Field, along, field, rough, within};
use super::rounds::{Heights, heights_of, highest_of, range_of, rounds_at};
use super::svg::{Point, Stop, Value, both, drawing, path, pen, radiant, tag};
use crate::making::chance::{Dice, dice_of};
use crate::making::js;
use crate::making::math;
use crate::{english, says};
use glint_model::num::saturating_u32;
use std::rc::Rc;

/// Once in so many lines, one is heavier.
const HEAVY: f64 = 5.0;

/// A line with no more places than this is no hill, but a speck.
const SPECK: usize = 6;

/// The lines of a hiking map, with a trail up to the summit where there is room for one.
pub static HILLS: Maker = Maker {
    id: "hills",
    label: english!("Contour lines"),
    detail: english!("A landscape as a hiking map shows it"),
    uses: &[Use::Scene, Use::Pattern, Use::Head],
    sliders: &[
        slider("lines", english!("Lines"), 6.0, 26.0, 14.0),
        slider("size", english!("Size of the hills"), 0.0, 100.0, 50.0),
        slider("rough", english!("Roughness"), 0.0, 100.0, 35.0),
        slider("tint", english!("Color in the heights"), 0.0, 100.0, 45.0),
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

fn scene(how: &How) -> String {
    let (wide, high) = (SCENE.wide, SCENE.high);
    let land = land_of(how.seed, 280.0 + how.value("size") * 4.0, how.value("rough") / 160.0);
    let mut throws = dice_of(&format!("{} summit", js::text(how.seed)));
    let (middle_x, middle_y) = (throws.between(1080.0, 1340.0), throws.between(540.0, 740.0));
    let mountain = |x: f64, y: f64| {
        let (across, down) = (x - middle_x, y - middle_y);
        math::exp(-(across * across + down * down * 1.5) / 2.0 / (330.0 * 330.0))
    };
    let raised = |x: f64, y: f64| land(x, y) * 0.75 + 1.15 * mountain(x, y);
    let heights = heights_of(&raised, wide, high, 22.0 + how.value("lines") * 0.6);
    let summit = highest_of(&heights, |x, y| math::hypot2(x - middle_x, y - middle_y) < 300.0);
    let look = says!["stroke": "url(#a)", "stroke-width": 1.4];
    let parts = [
        tag("defs", &[], &radiant("a", &WEAKER, Some(summit), Some(1350.0))),
        lines(&heights, how.value("lines"), how.value("tint"), &look),
        trail(&raised, summit, &mut throws),
    ];
    drawing(wide, high, &parts)
}

/// The lines are weaker the farther they are from the summit.
const WEAKER: [Stop; 3] = [
    (0.0, "@accent", None),
    (0.5, "@accent", Some(0.65)),
    (1.0, "@accent", Some(0.35)),
];

fn head(how: &How) -> String {
    let (from, wide, high) = (HEAD.from, HEAD.wide, HEAD.high);
    let land = land_of(how.seed, 115.0 + how.value("size") * 1.2, how.value("rough") / 160.0);
    let heights = heights_of(&*land, wide - from, high, 11.0);
    let look = says!["stroke": "@accent", "stroke-width": 1.2];
    let drawn = lines(&heights, how.value("lines") * 0.7, how.value("tint") * 1.6, &look);
    let moved = says!["transform": format!("translate({})", js::text(from))];
    behind_name("", &[tag("g", &moved, &drawn)])
}

fn tile(how: &How) -> String {
    let side = 480.0;
    let across = js::round(within(4.6 - how.value("size") / 28.0, 1.0, 5.0));
    let throws = &mut dice_of(&format!("{} land", js::text(how.seed)));
    let land = rough(field(throws, across, across), 3.0, how.value("rough") / 160.0);
    let heights = heights_of(&|x, y| land((x / side) * across, (y / side) * across), side, side, 16.0);
    let look = says!["stroke": "@text", "stroke-opacity": 0.6, "stroke-width": 1.2];
    let drawn = lines(&heights, how.value("lines") * 0.75, how.value("tint") * 1.4, &look);
    tiled(side, side, 0.55, "", &[drawn])
}

/// Land with hills about so `wide`.
fn land_of(seed: f64, wide: f64, much: f64) -> Field {
    let throws = &mut dice_of(&format!("{} land", js::text(seed)));
    let land = rough(field(throws, FAR, FAR), 3.0, much);
    Rc::new(move |x, y| land(x / wide + 7.0, y / wide + 9.0))
}

/// So `many` lines round the heights, and in the upper half of them a sheet of color in each.
fn lines(heights: &Heights, many: f64, tint: f64, look: &[(&str, Value)]) -> String {
    let (least, most) = range_of(heights);
    let width = look.iter().find_map(|(name, value)| match value {
        Value::Number(width) if *name == "stroke-width" => Some(*width),
        _ => None,
    });
    let line = |nth: f64| {
        let mut drawn = pen();
        for round in rounds_at(heights, least + ((most - least) * (nth + 1.0)) / (many + 1.0)) {
            if round.len() > SPECK {
                drawn.soft(&round, true);
            }
        }
        let is_heavy = nth % HEAVY == HEAVY - 1.0;
        let says = says![
            "stroke-width": is_heavy.then(|| width.unwrap_or(f64::NAN) * 2.0),
            "fill-opacity": (nth * 2.0 < many - 1.0).then_some(0.0),
        ];
        path(&drawn, &says)
    };
    let all: String = (0..saturating_u32(js::round(many))).map(f64::from).map(line).collect();
    let sheets = says![
        "fill": "@accent",
        "fill-opacity": (tint / 100.0) * (1.6 / many),
        "fill-rule": "evenodd",
    ];
    tag("g", &both(look, &sheets), &all)
}

/// The way up to the `summit` in dashes, as steep as one can walk, and a sign at its top.
fn trail(land: &dyn Fn(f64, f64) -> f64, summit: Point, throws: &mut Dice) -> String {
    // No slope and no way at all count as 1, so that there is something to divide by.
    let or_one = |long: f64| if long == 0.0 || long.is_nan() { 1.0 } else { long };
    let mut way: Vec<Point> = Vec::new();
    let (mut x, mut y) = (throws.between(380.0, 620.0), 1010.0);
    let mut step = 0.0_f64;
    while step < 140.0 && math::hypot2(summit[0] - x, summit[1] - y) > 26.0 {
        way.push([x, y]);
        let slope = [land(x + 4.0, y) - land(x - 4.0, y), land(x, y + 4.0) - land(x, y - 4.0)];
        let slant = or_one(math::hypot2(slope[0], slope[1]));
        let near = along(math::hypot2(summit[0] - x, summit[1] - y), 700.0, 60.0);
        let toward = math::atan2(summit[1] - y, summit[0] - x) + math::sin(step / 5.0) * 1.1 * (1.0 - near);
        let go_x = math::cos(toward) + (slope[0] / slant) * 0.35;
        let go_y = math::sin(toward) + (slope[1] / slant) * 0.35;
        let long = or_one(math::hypot2(go_x, go_y));
        x += (go_x / long) * 22.0;
        y += (go_y / long) * 22.0;
        step += 1.0;
    }
    let [at_x, at_y] = summit;
    let mut sign = pen();
    sign.move_to(at_x, at_y - 15.0)
        .line(at_x + 13.0, at_y + 7.0)
        .line(at_x - 13.0, at_y + 7.0)
        .close();
    way.push(summit);
    let mut dashed = pen();
    dashed.soft(&way, false);
    let says = says![
        "fill": "none",
        "stroke": "@second",
        "stroke-width": 3.0,
        "stroke-dasharray": "9 9",
        "stroke-linecap": "round",
        "stroke-opacity": 0.85,
    ];
    [path(&dashed, &says), path(&sign, &says!["fill": "@second"])].concat()
}
