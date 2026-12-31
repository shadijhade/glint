//! Draws a coat of arms: the whole shield, and its charge alone.

use super::blazon::{Arms, Band, Laid};
use super::charges::{Charge, path_of};
use super::fields::{Ordinary, ordinary_of, part_of, rows_of};
use super::shields::{Place, Shield};
use crate::making::color::{Lch, changed};
use crate::making::drawn::maker::Size;
use crate::making::drawn::svg::{Value, both, drawing, tag};
use crate::making::js;
use crate::says;

/// How wide the rim of a shield is, and the dark line at each side of it.
const RIM_WITHIN: f64 = 6.5;
const RIM_LINE: f64 = 2.0;
const RIM_AROUND: f64 = 3.5;

/// How wide a border is.
const BORDER: f64 = 25.0;

/// What has the second tincture in the field, as a path.
fn second_of(arms: &Arms) -> String {
    let room = arms.shape.shield().room();
    if let Some(parted) = arms.field.parted {
        return part_of(parted, room, arms.edge);
    }
    arms.field
        .varied
        .map_or_else(String::new, |varied| rows_of(varied, room))
}

/// A charge in its place.
#[must_use]
pub fn put(charge: Charge, place: &Place, says: &[(&str, Value)]) -> String {
    let Place { at: [x, y], size, turn } = *place;
    let turn = turn.unwrap_or(0.0);
    let scale = js::round(size * 20.0) / 1000.0;
    let turned = if turn == 0.0 || turn.is_nan() {
        String::new()
    } else {
        format!(" rotate({})", js::text(turn))
    };
    let transform = format!(
        "translate({} {}){turned} scale({}) translate(-50 -50)",
        js::text(x),
        js::text(js::round(y * 10.0) / 10.0),
        js::text(scale)
    );
    let said = says!["href": format!("#{}", charge.name()), "transform": transform];
    tag("use", &both(&said, says), "")
}

/// The charges of one kind.
fn drawn_on(laid: &Laid, arms: &Arms) -> String {
    let shades = &arms.shades;
    let all: String = laid.places.iter().map(|place| put(laid.charge, place, &[])).collect();
    if laid.is_countered != Some(true) {
        return tag("g", &says!["fill": shades.of(laid.tincture)], &all);
    }
    let under = |nth: usize| laid.on.get(nth).map(|tincture| shades.of(*tincture));
    let other = tag("g", &says!["fill": under(0), "clip-path": "url(#second)"], &all);
    format!("{}{other}", tag("g", &says!["fill": under(1)], &all))
}

/// A band, a cross or a border.
fn band_on(band: &Band, arms: &Arms) -> String {
    let shield = arms.shape.shield();
    let fill = arms.shades.of(band.tincture);
    if band.kind != Ordinary::Bordure {
        let lines = ordinary_of(band.kind, shield.room(), arms.edge, band.is_wide);
        return tag("path", &says!["d": lines, "fill": fill], "");
    }
    // Half of the line is outside the shield.
    tag(
        "path",
        &says!["d": shield.outline, "fill": "none", "stroke": fill, "stroke-width": 2.0 * BORDER],
        "",
    )
}

/// How large the drawing of a shield is.
#[must_use]
pub fn box_of(arms: &Arms) -> Size {
    let Shield { high, around, .. } = *arms.shape.shield();
    Size {
        wide: 200.0 + 2.0 * around,
        high: high + 2.0 * around,
    }
}

/// A shield in parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parts {
    /// What its drawing is made of, to be said once.
    pub defs: String,
    /// The shield itself.
    pub shield: String,
}

/// A shield in parts, to be drawn alone or into something larger.
#[must_use]
pub fn parts_of(arms: &Arms) -> Parts {
    let Arms {
        shades,
        field,
        ordinary,
        charges,
        metal,
        colours,
        shape,
        ..
    } = arms;
    let Shield {
        outline, high, around, ..
    } = *shape.shield();
    let second = second_of(arms);
    let dark = changed(shades.of(colours.0), |Lch { l, c, h }| Lch {
        l: 0.22_f64.min(l * 0.55),
        c: c * 0.55,
        h,
    });
    let line = |color: &str, wide: f64| {
        tag(
            "path",
            &says!["d": outline, "fill": "none", "stroke": color, "stroke-width": wide, "stroke-linejoin": "round"],
            "",
        )
    };
    let mut defs = tag(
        "clipPath",
        &says!["id": "shield"],
        &tag("path", &says!["d": outline], ""),
    );
    if charges.iter().any(|laid| laid.is_countered == Some(true)) {
        defs += &tag(
            "clipPath",
            &says!["id": "second"],
            &tag("path", &says!["d": second.as_str()], ""),
        );
    }
    let mut kinds: Vec<Charge> = Vec::new();
    for laid in charges {
        if !kinds.contains(&laid.charge) {
            kinds.push(laid.charge);
        }
    }
    for kind in kinds {
        defs += &tag("path", &says!["id": kind.name(), "d": path_of(kind)], "");
    }
    let mut within = tag("path", &says!["d": outline, "fill": shades.of(field.tincture)], "");
    if !second.is_empty() {
        let fill = shades.of(field.second.unwrap_or(field.tincture));
        within += &tag("path", &says!["d": second.as_str(), "fill": fill], "");
    }
    if let Some(band) = ordinary {
        within += &band_on(band, arms);
    }
    for laid in charges {
        within += &drawn_on(laid, arms);
    }
    // The right half lies in the shade, as if the shield had a fold.
    within += &tag(
        "path",
        &says!["d": format!("M100 0H200V{}H100z", js::text(high)), "fill": "#000000", "fill-opacity": 0.08],
        "",
    );
    within += &line(&dark, 2.0 * (RIM_WITHIN + RIM_LINE));
    within += &line(shades.of(*metal), 2.0 * RIM_WITHIN);
    let shield = format!(
        "{}{}",
        line(&dark, 2.0 * RIM_AROUND),
        tag("g", &says!["clip-path": "url(#shield)"], &within)
    );
    let moved = format!("translate({} {})", js::text(around), js::text(around));
    Parts {
        defs,
        shield: tag("g", &says!["transform": moved], &shield),
    }
}

/// The shield of a coat of arms, as an SVG.
#[must_use]
pub fn shield_of(arms: &Arms) -> String {
    let Size { wide, high } = box_of(arms);
    let Parts { defs, shield } = parts_of(arms);
    drawing(wide, high, &[tag("defs", &[], &defs), shield])
}

/// The color that Glint gives to what a drawing is on, which [`charge_of`] has when nobody says another.
pub const GIVEN: &str = "@color";

/// The charge of a coat of arms alone, as an SVG: in the color that Glint gives to what it is on, or in `color`. A
/// script's `chargeOf(arms)` has [`GIVEN`] for that.
#[must_use]
pub fn charge_of(arms: &Arms, color: &str) -> String {
    drawing(
        100.0,
        100.0,
        &[tag("path", &says!["d": path_of(arms.charge), "fill": color], "")],
    )
}
