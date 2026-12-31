//! The sea as Japanese cloth and prints have it: rows of round waves, each row in front of the last one.

use super::maker::{HEAD, How, Maker, SCENE, Use, repeated, slider, tiled};
use super::noise::along;
use super::svg::{Pen, drawing, path, pen, short, tag};
use crate::making::chance::{Dice, dice_of};
use crate::making::js;
use crate::making::math;
use crate::{english, says};
use std::f64::consts::PI;

/// Rows of round waves under a sun, or all over a tile.
pub static WAVES: Maker = Maker {
    id: "waves",
    label: english!("Japanese waves"),
    detail: english!("Rows of round waves, one in front of the other"),
    uses: &[Use::Scene, Use::Pattern, Use::Head],
    sliders: &[
        slider("size", english!("Size of the waves"), 0.0, 100.0, 45.0),
        slider("rings", english!("Lines in a wave"), 1.0, 7.0, 4.0),
        slider("swell", english!("Swell"), 0.0, 100.0, 50.0),
        slider("mixed", english!("Different kinds of waves"), 0.0, 100.0, 40.0),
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
    let mut throws = dice_of(&format!("{} sea", js::text(how.seed)));
    let (first, second) = (throws.between(0.0, 6.0), throws.between(0.0, 6.0));
    let swell = how.value("swell");
    let rise = |x: f64| {
        along(x, 200.0, 1500.0) * 1.1 + math::sin(x / 210.0 + first) * 0.24 + math::sin(x / 95.0 + second) * 0.08
    };
    let edge = |x: f64| 790.0 - swell * 2.7 * rise(x);
    let radius = 52.0 + how.value("size") * 1.1;
    let sun_x = throws.between(940.0, 1260.0);
    let sun = says!["cx": sun_x, "cy": edge(sun_x) - radius - 40.0, "r": 150.0, "fill": "@second"];
    let parts = [
        tag("circle", &sun, ""),
        sea(radius, &edge, wide, high, &mut throws, how),
    ];
    drawing(wide, high, &parts)
}

fn head(how: &How) -> String {
    let (wide, high) = (HEAD.wide, HEAD.high);
    let mut throws = dice_of(&format!("{} sea", js::text(how.seed)));
    let first = throws.between(0.0, 6.0);
    let swell = how.value("swell");
    let rise = |x: f64| along(x, 700.0, 1950.0) * (70.0 + swell * 0.5) + math::sin(x / 90.0 + first) * swell * 0.12;
    let sun = says!["cx": throws.between(1650.0, 1780.0), "cy": 46.0, "r": 27.0, "fill": "@second"];
    let edge = |x: f64| 150.0 - rise(x);
    let radius = 17.0 + how.value("size") * 0.2;
    let parts = [
        tag("circle", &sun, ""),
        sea(radius, &edge, wide, high, &mut throws, how),
    ];
    drawing(wide, high, &parts)
}

/// All waves under the line `edge`, from the farthest to the nearest.
fn sea(radius: f64, edge: &dyn Fn(f64) -> f64, wide: f64, high: f64, throws: &mut Dice, how: &How) -> String {
    let (rings, mixed) = (how.value("rings"), how.value("mixed"));
    let ground = tag("circle", &says!["r": radius], "");
    let kinds = kinds_of(radius, rings, &ground, (radius / 17.0).max(2.0));
    let mut rows = String::new();
    let top = high - (high / radius).ceil() * radius;
    let (mut row, mut y) = (0.0, top);
    while y < high + radius * 0.9 {
        let near = along(y, high * 0.3, high * 1.1);
        let tints = [
            format!("@accent-{}", js::text(js::round(16.0 + near * 30.0))),
            format!("@accent-{}", js::text(js::round(24.0 + near * 32.0))),
            "@second-45".to_owned(),
        ];
        let mut waves = [String::new(), String::new(), String::new()];
        let mut x = if row % 2.0 == 0.0 { 0.0 } else { radius };
        while x < wide + radius {
            // What a wave is stays with its place, also where there is none.
            let (tint, kind) = (throws.next(), kind_of(throws, mixed));
            if y >= edge(x) {
                let which = if tint < 0.09 { 2 } else { usize::from(tint < 0.5) };
                waves[which].push_str(&place(kind, x, y));
            }
            x += radius * 2.0;
        }
        for (waves, tint) in waves.iter().zip(&tints) {
            if !waves.is_empty() {
                rows.push_str(&tag("g", &says!["fill": tint], waves));
            }
        }
        row += 1.0;
        y += radius / 2.0;
    }
    [
        tag("defs", &[], &kinds),
        tag("g", &says!["stroke": "@window", "stroke-linecap": "round"], &rows),
    ]
    .concat()
}

/// In a tile the waves are seen through, so of each there is only what those in front of it leave.
fn tile(how: &How) -> String {
    let (swell, mixed) = (how.value("swell"), how.value("mixed"));
    let radius = 4.0 * js::round(5.0 + how.value("size") * 0.12);
    let (across, down) = (js::round(240.0 / radius).max(3.0), js::round(400.0 / radius).max(4.0));
    let (wide, high) = (across * radius * 2.0, down * radius);
    // With much swell the waves are higher than they are wide.
    let tall = 4.0 * js::round((high * (0.7 + swell * 0.006)) / 4.0);
    let mut throws = dice_of(&format!("{} waves", js::text(how.seed)));
    let tints = ["none", "@accent", "@second"];
    let mut waves = [String::new(), String::new(), String::new()];
    let mut row = 0.0;
    while row < down * 2.0 {
        let mut column = 0.0;
        while column < across {
            let (x, y) = (
                column * radius * 2.0 + if row % 2.0 == 0.0 { 0.0 } else { radius },
                ((row + 1.0) * radius) / 2.0,
            );
            let (tint, kind) = (throws.next() * 100.0, kind_of(&mut throws, mixed));
            let which = if tint < mixed * 0.12 {
                2
            } else {
                usize::from(tint < mixed * 0.6)
            };
            for [at_x, at_y] in repeated(x, y, radius, wide, high) {
                waves[which].push_str(&place(kind, at_x, at_y));
            }
            column += 1.0;
        }
        row += 1.0;
    }
    let mut left = pen();
    let ground = path(left_of(&mut left, radius), &says!["stroke": "none"]);
    let kinds = kinds_of(radius, how.value("rings"), &ground, 1.0 + radius / 60.0);
    let colors: String = waves
        .iter()
        .zip(tints)
        .filter(|(waves, _)| !waves.is_empty())
        .map(|(waves, tint)| tag("g", &says!["fill": tint, "fill-opacity": 0.4], waves))
        .collect();
    let transform = format!("scale(1 {})", short(tall / high, 4));
    let lines = says![
        "transform": transform,
        "stroke": "@text",
        "stroke-opacity": 0.55,
        "stroke-linecap": "round",
    ];
    tiled(wide, tall, 0.34, &kinds, &[tag("g", &lines, &colors)])
}

fn place(kind: f64, x: f64, y: f64) -> String {
    format!(
        "<use href='#w{}' x='{}' y='{}'/>",
        js::text(kind),
        short(x, 1),
        short(y, 1)
    )
}

/// Which kind a wave is. The first is the usual one.
fn kind_of(throws: &mut Dice, mixed: f64) -> f64 {
    let (chance, other) = (throws.next() * 100.0, throws.whole(1.0, 3.0));
    if chance < mixed { other } else { 0.0 }
}

/// The kinds that there are, each on its `ground`: lines, wide bands, dots and rays.
#[expect(clippy::float_cmp, reason = "a ring has a whole number")]
fn kinds_of(radius: f64, rings: f64, ground: &str, thin: f64) -> String {
    let gap = radius / (rings + 0.6);
    let (mut plain, mut wide, mut dots, mut rays) = (pen(), pen(), pen(), pen());
    let mut ring = 1.0;
    while ring < rings {
        let far = radius - ring * gap;
        round(&mut plain, radius, far);
        if ring % 2.0 == 1.0 {
            round(&mut wide, radius, far - gap * 0.3);
        }
        spread(&mut dots, radius, far, far * 0.98, js::round((far * 2.6) / gap));
        ring += 1.0;
    }
    spread(&mut rays, radius, radius * 0.4, radius * 0.8, 4.0 + rings);
    round(&mut rays, radius, radius * 0.14);
    let line = |drawn: &Pen, width: f64| path(drawn, &says!["fill": "none", "stroke-width": width]);
    let mut edge = pen();
    let rim = line(round(&mut edge, radius, radius), thin);
    let insides = [
        line(&plain, thin),
        line(&wide, gap * 0.8),
        line(&dots, gap * 0.4),
        line(&rays, thin * 1.5),
    ];
    insides
        .iter()
        .enumerate()
        .map(|(kind, inside)| tag("g", &says!["id": format!("w{kind}")], &format!("{ground}{rim}{inside}")))
        .collect()
}

/// So many short lines from `from` to `to` in all directions in which a wave is seen.
fn spread(lines: &mut Pen, radius: f64, from: f64, to: f64, count: f64) {
    let end = end_of(radius, from).min(end_of(radius, to)) - 0.12;
    let mut nth = 0.0;
    while nth <= count {
        let way = end - ((PI + 2.0 * end) * nth) / count;
        lines
            .move_to(math::cos(way) * from, math::sin(way) * from)
            .line(math::cos(way) * to, math::sin(way) * to);
        nth += 1.0;
    }
}

/// The angle at which a ring so `far` out goes behind the waves in front of it, at its right end.
fn end_of(radius: f64, far: f64) -> f64 {
    let beside = (far * far + (radius * radius) / 4.0) / (far * radius * 5.0_f64.sqrt());
    let below = math::asin(far / radius / 2.0);
    below.min(if beside < 1.0 {
        math::atan(0.5) - math::acos(beside)
    } else {
        below
    })
}

/// A ring so `far` out, as much of it as is seen.
fn round(lines: &mut Pen, radius: f64, far: f64) -> &mut Pen {
    let way = end_of(radius, far);
    let (x, y) = (math::cos(way) * far, math::sin(way) * far);
    lines.move_to(-x, y).arc(far, x, y, true, way > 0.0)
}

/// What is left of a wave where those in front are taken from it.
fn left_of(lines: &mut Pen, radius: f64) -> &mut Pen {
    let way = end_of(radius, radius);
    let (x, y) = (math::cos(way) * radius, math::sin(way) * radius);
    let (foot_x, foot_y) = (radius * 0.129, radius * 0.009);
    round(lines, radius, radius)
        .arc(radius, foot_x, foot_y, false, false)
        .arc(radius, -foot_x, foot_y, false, false)
        .arc(radius, -x, y, false, false)
        .close()
}
