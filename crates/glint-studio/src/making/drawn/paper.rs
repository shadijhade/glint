//! Sheets of colored paper on top of each other, each cut along a wavy line, with a soft shadow on the one below.

use super::maker::{HEAD, How, Maker, SCENE, Use, slider};
use super::noise::{FAR, Field, field, rough};
use super::svg::{Point, Value, both, drawing, path, pen, tag};
use crate::making::chance::dice_of;
use crate::making::js;
use crate::making::math;
use crate::{english, says};
use std::f64::consts::PI;

/// Draws sheets of cut paper.
pub static PAPER: Maker = Maker {
    id: "paper",
    label: english!("Cut paper"),
    detail: english!("Sheets of paper with soft shadows"),
    uses: &[Use::Scene, Use::Head],
    sliders: &[
        slider("sheets", english!("Sheets of paper"), 2.0, 10.0, 7.0),
        slider("wavy", english!("Waves"), 0.0, 100.0, 50.0),
        slider("shadow", english!("Shadow"), 0.0, 100.0, 50.0),
        slider("reach", english!("How far the sheets reach"), 0.0, 100.0, 50.0),
    ],
    drawn: draw,
};

fn draw(how: &How) -> String {
    let is_head = how.what == Use::Head;
    let (wide, high) = if is_head {
        (HEAD.wide, HEAD.high)
    } else {
        (SCENE.wide, SCENE.high)
    };
    let seed = js::text(how.seed);
    let waves = rough(field(&mut dice_of(&format!("{seed} waves")), FAR, FAR), 2.0, 0.4);
    let corner = [dice_of(&format!("{seed} corner")).between(1480.0, 1680.0), 1120.0];
    let (count, shadow) = (how.value("sheets"), how.value("shadow"));
    let (mut shapes, mut sheets) = (String::new(), Vec::new());
    let mut nth = 0.0;
    while nth < count {
        let near = nth / (count - 1.0);
        let edge = if is_head {
            edge_in_head(&waves, near, how)
        } else {
            edge_in_scene(&waves, near, corner, how)
        };
        let beside = wide + 300.0;
        let mut shape = pen();
        shape.soft(&edge, false);
        if let Some([_, last]) = edge.last() {
            shape.line(beside, *last);
        }
        shape.line(beside, high + 300.0).close();
        shapes.push_str(&path(&shape, &says!["id": format!("s{}", js::text(nth))]));
        let scale = (if is_head { 0.34 } else { 1.0 }) * (0.3 + shadow / 70.0);
        sheets.push(sheet_of(nth, near, scale, shadow));
        nth += 1.0;
    }
    sheets.insert(0, tag("defs", &[], &shapes));
    drawing(wide, high, &sheets)
}

/// Where a sheet ends in a scene. The lowest one, where `near` is 0, reaches the farthest from the corner.
fn edge_in_scene(waves: &Field, near: f64, [x, y]: Point, how: &How) -> Vec<Point> {
    let (sheets, strong, reach) = (how.value("sheets"), how.value("wavy"), how.value("reach"));
    let (least, most) = (120.0 + 800.0 / sheets, 1000.0 + reach * 11.0);
    let far = most + (least - most) * math::pow(near, 0.8);
    let mut edge = Vec::new();
    let mut at = 0.0;
    while at < 24.0 {
        let way = PI * (0.7 + (at / 23.0) * 1.1);
        // Each sheet is cut nearly as the one below it, or their edges would cross.
        let long = far * (1.0 + waves(way * 1.25, near * 1.7) * strong * 0.0072);
        edge.push([x + math::cos(way) * long, y + math::sin(way) * long]);
        at += 1.0;
    }
    edge
}

/// The same in a head, where all that is seen of an edge is a line from its foot to its top.
fn edge_in_head(waves: &Field, near: f64, how: &How) -> Vec<Point> {
    let (sheets, strong, reach) = (how.value("sheets"), how.value("wavy"), how.value("reach"));
    let (least, most) = (40.0 + 240.0 / sheets, 480.0 + reach * 6.0);
    let mut edge = Vec::new();
    let mut at = 0.0;
    while at < 15.0 {
        let y = 120.0 - at * 10.0;
        let wave = waves(y / 95.0 + near * 0.5, near * 3.0) * 130.0 + (50.0 - y) * 0.5;
        edge.push([HEAD.wide - most + (most - least) * near + wave * (strong / 50.0), y]);
        at += 1.0;
    }
    edge
}

/// How broad the shadow is in each of its layers. All of them are over each other at the edge of a sheet.
const SHADES: [f64; 7] = [5.0, 11.0, 18.0, 27.0, 38.0, 52.0, 70.0];

/// A sheet in its color, and its shadow on those below it.
fn sheet_of(nth: f64, near: f64, scale: f64, shadow: f64) -> String {
    let sheet = |says: &[(&str, Value)]| {
        let href = says!["href": format!("#s{}", js::text(nth))];
        tag("use", &both(&href, says), "")
    };
    let shades: String = SHADES
        .iter()
        .map(|wide| sheet(&says!["stroke-width": wide * scale]))
        .collect();
    let around = says!["fill": "none", "stroke": "#000000", "stroke-opacity": 0.01 + shadow * 0.0006];
    let fill = if near > 0.75 {
        format!("@second-{}", js::text(js::round(20.0 + near * 55.0)))
    } else {
        format!("@accent-{}", js::text(js::round(12.0 + near * 58.0)))
    };
    format!("{}{}", tag("g", &around, &shades), sheet(&says!["fill": fill]))
}
