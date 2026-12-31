//! A desert under a low sun: dunes with a bright side and a dark one, and the ripples that the wind draws between them.

use super::maker::{HEAD, How, Maker, SCENE, Use, behind_name, slider};
use super::noise::{FAR, field};
use super::svg::{Point, blend, drawing, graded, path, pen, tag};
use crate::making::chance::dice_of;
use crate::making::js;
use crate::making::math;
use crate::{english, says};
use glint_model::num::{nearest_f64, saturating_u32};

/// Dunes one behind the other under a low sun, with the ripples of the wind between their crests.
pub static DUNES: Maker = Maker {
    id: "dunes",
    label: english!("Dunes"),
    detail: english!("Sand with lines drawn by the wind"),
    uses: &[Use::Scene, Use::Head],
    sliders: &[
        slider("dunes", english!("Dunes"), 2.0, 8.0, 5.0),
        slider("swing", english!("Height of the dunes"), 0.0, 100.0, 50.0),
        slider("ripples", english!("Ripples"), 0.0, 14.0, 7.0),
        slider("sun", english!("Sun"), 0.0, 100.0, 50.0),
    ],
    drawn: draw,
};

fn draw(how: &How) -> String {
    if how.what == Use::Head { head(how) } else { scene(how) }
}

fn scene(how: &How) -> String {
    let (wide, high) = (SCENE.wide, SCENE.high);
    let (swing, sun) = (how.value("swing"), how.value("sun"));
    let lie = Lie {
        from: 0.0,
        wide,
        step: 80.0,
        long: 620.0,
        tall: 40.0 + swing * 2.4,
        farthest: 480.0,
        nearest: 930.0,
    };
    let crests = crests_of(how.seed, how.value("dunes"), &lie);
    let place = [
        dice_of(&format!("{} sun", js::text(how.seed))).between(1020.0, 1300.0),
        420.0 - swing * 0.6,
    ];
    let (defs, shapes) = sand(&crests, high, how.value("ripples"), 1.5);
    let (sun_defs, sun_shape) = if sun > 0.0 {
        sun_at(place, 40.0 + sun * 1.7)
    } else {
        NO_SUN
    };
    let parts = [tag("defs", &[], &[sun_defs, defs].concat()), sun_shape, shapes];
    drawing(wide, high, &parts)
}

fn head(how: &How) -> String {
    let (from, wide, high) = (HEAD.from, HEAD.wide, HEAD.high);
    let (swing, sun) = (how.value("swing"), how.value("sun"));
    let lie = Lie {
        from,
        wide,
        step: 40.0,
        long: 330.0,
        tall: 12.0 + swing * 0.5,
        farthest: 58.0,
        nearest: 96.0,
    };
    let crests = crests_of(how.seed, js::round(1.0 + how.value("dunes") / 2.0), &lie);
    let (defs, shapes) = sand(&crests, high, (how.value("ripples") / 2.0).ceil(), 1.0);
    let place = [
        dice_of(&format!("{} sun", js::text(how.seed))).between(1720.0, 1860.0),
        44.0,
    ];
    let (sun_defs, sun_shape) = if sun > 0.0 {
        sun_at(place, 10.0 + sun * 0.5)
    } else {
        NO_SUN
    };
    behind_name(&[sun_defs, defs].concat(), &[sun_shape, shapes])
}

/// A sun that goes from one color to another, as it does when it is low. What it needs defined comes first, and
/// then its shape.
fn sun_at([x, y]: Point, size: f64) -> (String, String) {
    (
        graded(
            "sun",
            &blend("@accent", "@second"),
            Some(([x, y - size], [x, y + size])),
        ),
        tag("circle", &says!["cx": x, "cy": y, "r": size, "fill": "url(#sun)"], ""),
    )
}

const NO_SUN: (String, String) = (String::new(), String::new());

/// Where the dunes are, and what they are like.
struct Lie {
    /// Where they begin, and where they end.
    from: f64,
    wide: f64,
    /// How far it is from one place of a crest to the next.
    step: f64,
    /// How long and how high a dune is.
    long: f64,
    tall: f64,
    /// How far down the farthest one is, and the nearest.
    farthest: f64,
    nearest: f64,
}

/// The crest of each dune, from the farthest to the nearest.
#[expect(clippy::float_cmp, reason = "a count is a whole number")]
fn crests_of(seed: f64, many: f64, lie: &Lie) -> Vec<Vec<Point>> {
    let Lie {
        from,
        wide,
        step,
        long,
        tall,
        farthest,
        nearest,
    } = *lie;
    let land = field(&mut dice_of(&format!("{} dunes", js::text(seed))), FAR, FAR);
    let crest = |nth: f64| {
        let near = if many == 1.0 { 1.0 } else { nth / (many - 1.0) };
        let (y, size) = (farthest + (nearest - farthest) * math::pow(near, 0.9), 0.8 + near * 0.7);
        let count = ((wide - from) / step).ceil() + 2.0;
        let place = |at: f64| {
            let x = from + (at - 0.5) * step;
            // The crests are not where those before them are, and the wind comes from the left.
            let lean = land(x / long / size + nth * 3.7, nth * 5.1);
            [
                x,
                y - tall * (1.0 - near * 0.45) * (lean * 1.1 + (x / wide - 0.5) * 0.5),
            ]
        };
        (0..saturating_u32(count)).map(f64::from).map(place).collect()
    };
    (0..saturating_u32(many)).map(f64::from).map(crest).collect()
}

/// The dunes, each with so many ripples between its crest and the next one. `thin` is how broad those are. What they
/// need defined comes first, and then their shapes.
#[expect(clippy::float_cmp, reason = "a count is a whole number")]
fn sand(crests: &[Vec<Point>], high: f64, ripples: f64, thin: f64) -> (String, String) {
    let count = nearest_f64(crests.len());
    let (mut defs, mut shapes) = (String::new(), String::new());
    for (at, crest) in crests.iter().enumerate() {
        let near = if count == 1.0 {
            1.0
        } else {
            nearest_f64(at) / (count - 1.0)
        };
        let under_last: Vec<Point>;
        let below = if let Some(next) = crests.get(at + 1) {
            next
        } else {
            under_last = crest.iter().map(|[x, y]| [*x, (y + 40.0).max(high + 60.0)]).collect();
            &under_last
        };
        let top = crest.iter().map(|[_, y]| *y).fold(f64::INFINITY, f64::min);
        let colors = (
            format!("@folder-{}", js::text(js::round(26.0 + near * 32.0))),
            format!("@accent-{}", js::text(js::round(12.0 + near * 22.0))),
        );
        defs.push_str(&graded(
            &format!("d{at}"),
            &blend(&colors.0, &colors.1),
            Some(([0.0, top], [0.0, top + (high - top) * 0.9])),
        ));
        let (Some(first), Some(last)) = (crest.first(), crest.last()) else {
            continue;
        };
        let mut body = pen();
        body.soft(crest, false).line(last[0], high).line(first[0], high).close();
        let mut lines = pen();
        let mut ripple = 1.0;
        while ripple <= ripples {
            let far = math::pow(ripple / (ripples + 1.0), 1.35);
            let places: Vec<Point> = crest
                .iter()
                .zip(below)
                .map(|([x, y], under)| [*x, y + (under[1] - y) * far])
                .collect();
            lines.soft(&places, false);
            ripple += 1.0;
        }
        shapes.push_str(&path(&body, &says!["fill": format!("url(#d{at})")]));
        let says = says!["fill": "none", "stroke": "@folder", "stroke-opacity": 0.32, "stroke-width": thin];
        shapes.push_str(&path(&lines, &says));
    }
    (defs, shapes)
}
