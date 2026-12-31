//! A city by night: rows of houses, one behind the other, with light in some of the windows, and a new moon over them.

use super::maker::{HEAD, How, Maker, SCENE, Use, behind_name, slider};
use super::noise::field;
use super::svg::{Pen, blend, drawing, glow, graded, path, pen, short, tag};
use crate::making::chance::{Dice, dice_of};
use crate::making::js;
use crate::making::math;
use crate::{english, says};

/// Draws a city by night.
pub static CITY: Maker = Maker {
    id: "city",
    label: english!("City at night"),
    detail: english!("Rows of houses with lit windows"),
    uses: &[Use::Scene, Use::Head],
    sliders: &[
        slider("height", english!("Height"), 10.0, 100.0, 50.0),
        slider("wide", english!("Width of the houses"), 0.0, 100.0, 40.0),
        slider("rows", english!("Rows of houses"), 1.0, 5.0, 3.0),
        slider("lights", english!("Lit windows"), 0.0, 100.0, 45.0),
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
    let place = if is_head {
        Place {
            from: HEAD.from,
            wide,
            foot: high,
            middle: 1860.0,
            reach: 420.0,
            tall: 0.155,
            size: 0.4,
        }
    } else {
        Place {
            from: -30.0,
            wide,
            foot: high,
            middle: 1190.0,
            reach: 480.0,
            tall: 1.0,
            size: 1.0,
        }
    };
    let seed = js::text(how.seed);
    let count = how.value("rows");
    let mut rows = Vec::new();
    let mut nth = 0.0;
    while nth < count {
        // The rows count from the nearest: another one behind them leaves those that are there as they are.
        let back = count - 1.0 - nth;
        let row = format!("{seed} row {}", js::text(back));
        rows.push(row_of(&row, 1.0 - back / 5.0, nth, how, &place));
        nth += 1.0;
    }
    let hazes: String = rows.iter().map(|row| row.haze.as_str()).collect();
    let defs = format!("{}{hazes}", light_of_moon());
    let mut drawn = vec![sky(&mut dice_of(&format!("{seed} sky")), is_head)];
    drawn.extend(rows.into_iter().map(|row| row.houses));
    if is_head {
        behind_name(&defs, &drawn)
    } else {
        drawn.insert(0, tag("defs", &[], &defs));
        drawing(wide, high, &drawn)
    }
}

/// Where a city is in a drawing.
struct Place {
    from: f64,
    wide: f64,
    foot: f64,
    /// Where the high houses are, and how far they reach.
    middle: f64,
    reach: f64,
    /// How high the houses are, and how large what is on them is, where 1 is as in a scene.
    tall: f64,
    size: f64,
}

fn light_of_moon() -> String {
    glow("moon", "@second", 0.4)
}

/// A new moon and some stars.
fn sky(throws: &mut Dice, is_head: bool) -> String {
    let (from, wide, high) = if is_head {
        (HEAD.from, HEAD.wide, HEAD.high)
    } else {
        (0.0, SCENE.wide, SCENE.high)
    };
    let size = if is_head { 13.0 } else { 62.0 };
    let (x, y) = if is_head {
        (throws.between(1540.0, 1660.0), 30.0)
    } else {
        (throws.between(760.0, 980.0), throws.between(170.0, 260.0))
    };
    let mut stars = pen();
    for _ in 0..60 {
        stars.dot(throws.between(from, wide), math::pow(throws.next(), 1.5) * high * 0.6);
    }
    let (mut moon, tip) = (pen(), size * 0.92);
    moon.move_to(x - tip * 0.42, y - tip)
        .arc(size, x + tip, y + tip * 0.42, false, true)
        .arc(size * 0.86, x - tip * 0.42, y - tip, true, false);
    let stars = path(
        &stars,
        &says![
            "stroke": "@text",
            "stroke-opacity": 0.4,
            "stroke-width": if is_head { 1.6 } else { 3.0 },
            "stroke-linecap": "round",
        ],
    );
    let light = tag(
        "circle",
        &says!["cx": x, "cy": y, "r": size * 4.5, "fill": "url(#moon)"],
        "",
    );
    format!("{stars}{light}{}", path(moon.close(), &says!["fill": "@second"]))
}

/// How high a floor is.
const FLOOR: f64 = 17.0;
/// How high the light in the windows of a floor is.
const LIGHT: f64 = 8.0;

/// One row of houses, and the haze that it goes into at its foot.
struct Row {
    haze: String,
    houses: String,
}

/// One row of houses, and the haze that it goes into at its foot. `near` is 1 for the nearest one.
fn row_of(seed: &str, near: f64, nth: f64, how: &How, place: &Place) -> Row {
    let (height, broad, lights) = (how.value("height"), how.value("wide"), how.value("lights"));
    let mut throws = dice_of(seed);
    let land = field(&mut dice_of(&format!("{seed} land")), 64.0, 1.0);
    let (mut one, mut other) = (pen(), pen());
    let mut columns = [pen(), pen(), pen(), pen()];
    let (size, foot) = (place.size, place.foot);
    let tall = (330.0 + height * 6.4) * (1.3 - near * 0.75) * place.tall;
    let (mut x, mut is_odd) = (place.from, false);
    while x < place.wide {
        // Every now and then there is a tower, narrow and higher than all around it.
        let (slim, much) = if throws.does(0.13) { (0.7, 1.35) } else { (1.0, 1.0) };
        let wide = js::round((3.0 + broad * 0.05) * throws.between(0.7, 1.7) * slim + 1.0) * 14.0 * size;
        let off = (x - place.middle) / place.reach;
        let main = math::exp(-(off * off));
        let usual = tall * (0.17 + main * 0.6 + land(x / 170.0 / size, 0.0) * 0.14);
        let high = usual * throws.between(0.62, 1.1) * much;
        let top = foot - high.max(FLOOR * 2.4 * size);
        let lines = if is_odd { &mut one } else { &mut other };
        roofed(lines, &mut throws, x, top, wide, place);
        windows(&mut columns, &mut throws, x, top, wide, place);
        x += wide;
        is_odd = !is_odd;
    }
    let strong = js::round(10.0 + near * 26.0);
    let fades = |id: &str, much: f64| {
        let first = format!("@accent-{}", js::text(much));
        let second = format!("@accent-{}", js::text(js::round(much * 0.45)));
        graded(id, &blend(&first, &second), Some(([0.0, foot - tall], [0.0, foot])))
    };
    let looks: String = columns
        .iter()
        .enumerate()
        .map(|(at, lines)| {
            let floors = lit(&mut dice_of(&format!("{seed} floors {at}")), lights / 100.0, size);
            let says = says![
                "stroke": if at == 3 { "@second" } else { "@folder" },
                "stroke-opacity": 0.2 + near * 0.7,
                "stroke-width": 6.0 * size,
                "stroke-dasharray": floors,
            ];
            path(lines, &says)
        })
        .collect();
    let nth = js::text(nth);
    Row {
        haze: format!(
            "{}{}",
            fades(&format!("a{nth}"), strong),
            fades(&format!("b{nth}"), strong + 7.0)
        ),
        houses: format!(
            "{}{}{}",
            path(&one, &says!["fill": format!("url(#a{nth})")]),
            path(&other, &says!["fill": format!("url(#b{nth})")]),
            if lights > 0.0 { looks.as_str() } else { "" }
        ),
    }
}

/// A house with one of the roofs that there are.
fn roofed(lines: &mut Pen, throws: &mut Dice, x: f64, top: f64, wide: f64, place: &Place) {
    let (foot, size) = (place.foot, place.size);
    let kind = throws.next();
    let high = throws.between(18.0, 60.0) * size;
    let part = throws.between(0.2, 0.32) * wide;
    let end = x + wide;
    lines.move_to(x, foot);
    if kind < 0.42 {
        lines.line(x, top).line(end, top);
    } else if kind < 0.6 {
        let step = top - high * 0.6;
        lines
            .line(x, top)
            .line(x + part, top)
            .line(x + part, step)
            .line(end - part, step)
            .line(end - part, top)
            .line(end, top);
    } else if kind < 0.7 {
        lines.line(x, top - high).line(end, top);
    } else if kind < 0.78 {
        lines.line(x, top).line(x + wide / 2.0, top - high).line(end, top);
    } else {
        let (mast, tip) = (x + part * 1.6, top - high * 1.6);
        lines
            .line(x, top)
            .line(mast, top)
            .line(mast, tip)
            .line(mast + 3.0 * size, tip)
            .line(mast + 3.0 * size, top)
            .line(end, top);
    }
    lines.line(end, foot).close();
}

/// The windows of a house, one line for each that are over each other.
fn windows(columns: &mut [Pen; 4], throws: &mut Dice, x: f64, top: f64, wide: f64, place: &Place) {
    let (foot, size) = (place.foot, place.size);
    let mut at = x + 14.0 * size;
    while at < x + wide - 6.0 * size {
        // One time in five there is none.
        let which = throws.place(columns.len() + 1);
        if let Some(lines) = columns.get_mut(which) {
            lines.move_to(at, top + 13.0 * size).line(at, foot);
        }
        at += 14.0 * size;
    }
}

/// On which floors there is light, as lengths of a line and of the gaps in it.
fn lit(throws: &mut Dice, much: f64, size: f64) -> String {
    let mut all: Vec<f64> = Vec::new();
    let mut gap = 0.0;
    for floor in 0..14 {
        let is_lit = throws.next() < much * 1.1 || floor == 0;
        if is_lit {
            if !all.is_empty() {
                all.push(gap);
            }
            all.push(LIGHT);
        }
        gap = if is_lit { FLOOR - LIGHT } else { gap + FLOOR };
    }
    all.push(gap);
    let all: Vec<String> = all.into_iter().map(|long| short(long * size, 1)).collect();
    all.join(" ")
}
