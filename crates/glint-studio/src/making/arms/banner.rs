//! A coat of arms as a picture on a page: the shield on a banner in the colour of its house.

use super::blazon::Arms;
use super::draw::{Parts, box_of, parts_of, put};
use super::shields::Place;
use crate::making::color::{Lch, changed};
use crate::making::drawn::maker::Size;
use crate::making::drawn::svg::{blend, graded, tag};
use crate::making::js;
use crate::says;

/// How large the banner is, and how high the shield on it.
const WIDE: f64 = 640.0;
const HIGH: f64 = 360.0;
const SHIELD: f64 = 300.0;

/// How far apart the charges behind the shield are, across and down, and half of their size.
const ACROSS: f64 = 128.0;
const DOWN: f64 = 90.0;
const SIZE: f64 = 24.0;

/// The banner of a coat of arms, as an SVG that is a picture of its own.
#[must_use]
pub fn banner_of(arms: &Arms) -> String {
    let Size { wide, high } = box_of(arms);
    let Parts { defs, shield } = parts_of(arms);
    let lit = |l: f64| {
        changed(arms.shades.of(arms.colours.0), |Lch { l: own, c, h }| Lch {
            l: l.min(own),
            c: c * 0.9,
            h,
        })
    };
    let scale = SHIELD / high;
    let (left, top) = ((WIDE - wide * scale) / 2.0, (HIGH - SHIELD) / 2.0);
    let strewn: String = (0..5 * 6_u32)
        .map(|nth| {
            let (row, column) = (nth / 6, nth % 6);
            let place = Place {
                at: [
                    (f64::from(column) + f64::from(row % 2) / 2.0) * ACROSS,
                    f64::from(row) * DOWN,
                ],
                size: SIZE,
                turn: None,
            };
            put(arms.charge, &place, &[])
        })
        .collect();
    let (upper, lower) = (lit(0.36), lit(0.27));
    let ground = graded("ground", &blend(&upper, &lower), None);
    let moved = format!(
        "translate({} {}) scale({})",
        js::text(left),
        js::text(top),
        js::text(scale)
    );
    let all = [
        tag("defs", &[], &format!("{ground}{defs}")),
        tag(
            "rect",
            &says!["width": WIDE, "height": HIGH, "fill": "url(#ground)"],
            "",
        ),
        tag(
            "g",
            &says!["fill": arms.shades.of(arms.metal), "opacity": 0.14],
            &strewn,
        ),
        tag("g", &says!["transform": moved], &shield),
    ];
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{}' height='{}'>{}</svg>",
        js::text(WIDE),
        js::text(HIGH),
        all.concat()
    )
}
