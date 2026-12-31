//! The ways in which effects change a color. Each of these is made for some light, strength and place on the wheel,
//! and then takes one color and gives another.

use super::filter::Dye;
use crate::making::color::{Lch, changed, color_of, lch_of, mixed, way_round};
use std::rc::Rc;

/// How much of the way a color goes to another when nobody says: nearly all of it.
const NEARLY: f64 = 0.88;

/// A color as it is, with something of it changed.
#[must_use]
pub fn made(change: impl Fn(Lch) -> Lch + 'static) -> Dye {
    Rc::new(move |color, _| changed(color, &change))
}

/// Nearly all the way to one color.
#[must_use]
pub fn to(l: f64, c: f64, h: f64) -> Dye {
    to_light(l, c, h, NEARLY, NEARLY)
}

/// So `much` of the way to one color.
#[must_use]
pub fn to_much(l: f64, c: f64, h: f64, much: f64) -> Dye {
    to_light(l, c, h, much, much)
}

/// So `much` of the way to one color. Its light goes another part of the way: so much as `light` says.
#[must_use]
pub fn to_light(l: f64, c: f64, h: f64, much: f64, light: f64) -> Dye {
    Rc::new(move |color, _| {
        let was = lch_of(color);
        let now = was.l + (l - was.l) * light;
        mixed(&color_of(Lch { l: now, ..was }), &color_of(Lch { l: now, c, h }), much)
    })
}

/// As light as it is, and so much of it in the color of this place on the wheel.
#[must_use]
pub fn tinted(h: f64, c: f64, much: f64) -> Dye {
    Rc::new(move |color, _| {
        let there = color_of(Lch {
            l: lch_of(color).l,
            c,
            h,
        });
        mixed(color, &there, much)
    })
}

/// Always this color, whatever there was.
#[must_use]
pub fn only(color: &str) -> Dye {
    let color = color.to_owned();
    Rc::new(move |_, _| color.clone())
}

/// How far a color is from a place on the wheel, whichever way round.
#[must_use]
pub fn away_from(color: &str, h: f64) -> f64 {
    way_round(lch_of(color).h, h).abs()
}

/// The one of `all` that is nearest to `color` on the wheel.
#[must_use]
pub fn nearest<'all>(color: &str, all: &[&'all str]) -> &'all str {
    let h = lch_of(color).h;
    let nearer = |best: &'all str, one: &'all str| {
        if away_from(one, h) < away_from(best, h) {
            one
        } else {
            best
        }
    };
    all.iter().copied().reduce(nearer).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::js;

    #[test]
    fn each_dye_makes_of_a_color_what_the_script_made_of_it() {
        let colors = [
            "#000000", "#ffffff", "#808080", "#ff0000", "#00ff00", "#0000ff", "#f4b429", "#12283a", "#db2777",
            "#7c3aed", "#0d9488",
        ];
        let inks = [
            "#0078bf", "#ff48b0", "#ff5c4d", "#ff7a2f", "#f5c400", "#00a95c", "#00838a", "#765ba7",
        ];
        let dyes = [
            made(|lch| Lch { l: lch.l * 0.5, ..lch }),
            made(|lch| Lch {
                c: lch.c * 2.0,
                h: lch.h + 90.0,
                ..lch
            }),
            to(0.5, 0.1, 200.0),
            to_much(0.9, 0.02, 80.0, 0.5),
            to_light(0.2, 0.15, 300.0, 0.75, 0.9),
            to_light(1.0, 0.0, 0.0, 1.0, 0.0),
            tinted(60.0, 0.075, 0.5),
            tinted(248.0, 0.16, 0.45),
            only("#123456"),
        ];
        let lines: Vec<String> = colors
            .iter()
            .map(|color| {
                let after = dyes.iter().map(|dye| dye(color, "window"));
                // To nine places: the last digits of a place on the wheel are those of a cube root, which isn't the
                // same everywhere.
                let away = [0.0, 200.0, 359.5].map(|h| js::fixed(away_from(color, h), 9));
                let near = [
                    nearest(color, &inks),
                    nearest(color, &["#abcdef"]),
                    nearest(color, &colors),
                ];
                let all = std::iter::once((*color).to_owned()).chain(after).chain(away);
                all.chain(near.map(str::to_owned)).collect::<Vec<_>>().join(" ")
            })
            .collect();
        assert_eq!(
            lines.join("\n"),
            include_str!("../gold/effects_dyes.txt").trim().replace("\r\n", "\n")
        );
        assert_eq!(nearest("#ff0000", &[]), "");
    }
}
