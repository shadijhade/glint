//! What a coat of arms becomes behind the window and behind its head: the charge strewn all over, or the field, so
//! large that the window is only a part of it.

use super::blazon::Arms;
use super::charges::path_of;
use super::draw::put;
use super::fields::{Ordinary, Room, ordinary_of, part_of};
use super::shields::Place;
use crate::making::drawn::maker::{HEAD, SCENE};
use crate::making::drawn::svg::{drawing, tag};
use crate::making::js;
use crate::making::math;
use crate::says;

/// The charge once, to be put in many places.
fn once(arms: &Arms) -> String {
    let charge = tag("path", &says!["id": arms.charge.name(), "d": path_of(arms.charge)], "");
    tag("defs", &[], &charge)
}

/// A tile strewn with the charge, which heralds call semé.
#[must_use]
pub fn strewn_of(arms: &Arms) -> String {
    let side = 72.0;
    let all: String = [side / 4.0, (side * 3.0) / 4.0]
        .iter()
        .map(|at| {
            let place = Place {
                at: [*at, *at],
                size: 9.5,
                turn: None,
            };
            put(arms.charge, &place, &[])
        })
        .collect();
    drawing(side, side, &[once(arms), tag("g", &says!["fill": "@color"], &all)])
}

/// A strip strewn with the charge, for the end of the head. There is less and less of it toward the folder's name.
#[must_use]
pub fn strip_of(arms: &Arms) -> String {
    let (high, step, size, count) = (120.0, 60.0, 15.0, 9_u32);
    let mut all = String::new();
    for nth in 0..count {
        let opacity = js::fixed(math::pow((f64::from(nth) + 1.0) / f64::from(count), 2.0), 2);
        let downs: &[f64] = if nth % 2 == 1 {
            &[0.0, high / 2.0, high]
        } else {
            &[high / 4.0, (high * 3.0) / 4.0]
        };
        for down in downs {
            let place = Place {
                at: [(f64::from(nth) + 0.5) * step, *down],
                size,
                turn: None,
            };
            all += &put(arms.charge, &place, &says!["opacity": opacity.as_str()]);
        }
    }
    drawing(
        f64::from(count) * step,
        high,
        &[once(arms), tag("g", &says!["fill": "@color"], &all)],
    )
}

/// A thick and a thin line along the foot of the head, as under the name of a newspaper.
#[must_use]
pub fn rules_of() -> String {
    let (wide, high) = (HEAD.wide, HEAD.high);
    let rule = |y: f64, height: f64| {
        tag(
            "rect",
            &says!["y": y, "width": wide, "height": height, "fill": "@accent"],
            "",
        )
    };
    drawing(wide, high, &[rule(high - 5.0, 1.8), rule(high - 2.0, 0.7)])
}

/// The field as large as the window: its lines, or the charge alone where it has none.
#[must_use]
pub fn scene_of(arms: &Arms) -> String {
    let (wide, high) = (SCENE.wide, SCENE.high);
    let lines = lines_of(arms);
    if lines.is_empty() {
        let place = Place {
            at: [1180.0, 560.0],
            size: 520.0,
            turn: None,
        };
        let large = put(arms.charge, &place, &says!["fill": "@accent", "fill-opacity": "0.08"]);
        return drawing(wide, high, &[once(arms), large]);
    }
    // The lines are those of a shield of 200, whose middle comes to that of the window.
    let transform = format!(
        "translate({} {}) scale(5)",
        js::text(wide / 2.0 - 500.0),
        js::text(high / 2.0 - 500.0)
    );
    let field = tag(
        "path",
        &says!["d": lines, "fill": "@accent", "fill-opacity": 0.07, "transform": transform],
        "",
    );
    drawing(wide, high, &[field])
}

/// The lines that go through the middle of the field, on one of 200.
fn lines_of(arms: &Arms) -> String {
    let room = Room {
        high: 200.0,
        middle: 100.0,
    };
    if let Some(parted) = arms.field.parted {
        return part_of(parted, room, arms.edge);
    }
    match &arms.ordinary {
        Some(band) if !matches!(band.kind, Ordinary::Chief | Ordinary::Bordure) => {
            ordinary_of(band.kind, room, arms.edge, true)
        }
        _ => String::new(),
    }
}
