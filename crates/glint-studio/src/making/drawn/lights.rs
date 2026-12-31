//! Large soft lights that run into each other, as on the lock screen of a phone. They give glass something to show.

use super::maker::{HEAD, How, Maker, SCENE, Use, behind_name, slider};
use super::svg::{Stop, drawing, radiant, short, tag};
use crate::making::chance::dice_of;
use crate::making::js;
use crate::making::math;
use crate::{english, says};
use glint_model::num::{nearest_f64, saturating_u32, saturating_usize};

/// Large soft lights in the colors of the theme, all over the window or along the head.
pub static LIGHTS: Maker = Maker {
    id: "lights",
    label: english!("Soft lights"),
    detail: english!("Colors that run into each other"),
    uses: &[Use::Scene, Use::Head],
    sliders: &[
        slider("many", english!("How many lights"), 2.0, 12.0, 6.0),
        slider("size", english!("Size of the lights"), 0.0, 100.0, 50.0),
        slider("bright", english!("How bright they are"), 10.0, 80.0, 38.0),
        slider("colors", english!("Colors"), 1.0, 6.0, 3.0),
    ],
    drawn: draw,
};

fn draw(how: &How) -> String {
    let is_head = how.what == Use::Head;
    let shades = shades_of(how);
    let defs: String = shades
        .iter()
        .enumerate()
        .map(|(nth, color)| radiant(&format!("l{nth}"), &softly(color), None, None))
        .collect();
    let lights = if is_head { in_head(how) } else { in_scene(how) };
    let spots = lights.iter().enumerate().map(|(nth, light)| {
        let shade = js::text(nearest_f64(nth) % nearest_f64(shades.len()));
        let says = says![
            "cx": short(light.x, 0),
            "cy": short(light.y, 0),
            "rx": short(light.wide, 0),
            "ry": short(light.high, 0),
            "fill": format!("url(#l{shade})"),
        ];
        tag("ellipse", &says, "")
    });
    if is_head {
        return behind_name(&defs, &spots.collect::<Vec<_>>());
    }
    let parts: Vec<String> = [tag("defs", &[], &defs)].into_iter().chain(spots).collect();
    drawing(SCENE.wide, SCENE.high, &parts)
}

/// Where a light is, and how far it reaches.
struct Light {
    x: f64,
    y: f64,
    wide: f64,
    high: f64,
}

/// The colors of the lights: the two of the theme come first, and then others that Glint has.
fn shades_of(how: &How) -> Vec<String> {
    let others =
        dice_of(&format!("{} colors", js::text(how.seed))).mixed(&["purple", "blue", "teal", "pink", "orange"]);
    let bright = js::text(how.value("bright"));
    ["accent", "second"]
        .into_iter()
        .chain(others)
        .take(saturating_usize(how.value("colors")))
        .map(|name| format!("@{name}-{bright}"))
        .collect()
}

/// Lights all over the window, each a turn of the golden angle on from the last, so that no place stays empty.
#[expect(
    clippy::approx_constant,
    reason = "the first light lies anywhere in 6.28 of a turn, which is what gives the drawings that are known"
)]
fn in_scene(how: &How) -> Vec<Light> {
    let (many, size) = (how.value("many"), how.value("size"));
    let mut throws = dice_of(&format!("{} places", js::text(how.seed)));
    let first = throws.between(0.0, 6.28);
    let light = |nth: f64| {
        let (way, far) = (first + nth * 2.4, ((nth + 0.6) / many).sqrt());
        let reach = (300.0 + size * 6.0) * throws.between(0.8, 1.25);
        Light {
            x: SCENE.wide / 2.0 + math::cos(way) * far * 820.0,
            y: SCENE.high / 2.0 + math::sin(way) * far * 540.0,
            wide: reach,
            high: reach * throws.between(0.7, 0.95),
        }
    };
    (0..saturating_u32(many)).map(f64::from).map(light).collect()
}

/// Lights along the head, some over its top and some under its foot.
fn in_head(how: &How) -> Vec<Light> {
    let (many, size) = (how.value("many"), how.value("size"));
    let mut throws = dice_of(&format!("{} places", js::text(how.seed)));
    let between = (HEAD.wide - HEAD.from) / many;
    let light = |nth: f64| Light {
        x: HEAD.from + between * (nth + throws.between(0.3, 1.1)),
        y: if nth % 2.0 == 0.0 {
            throws.between(-20.0, 40.0)
        } else {
            throws.between(60.0, 120.0)
        },
        wide: (150.0 + size * 3.2) * throws.between(0.8, 1.25),
        high: (60.0 + size * 0.9) * throws.between(0.8, 1.25),
    };
    (0..saturating_u32(many)).map(f64::from).map(light).collect()
}

/// How much of a light there is, from its middle to its edge. It ends as softly as it begins, so that no ring is seen.
const MUCH: [f64; 7] = [1.0, 0.93, 0.75, 0.5, 0.25, 0.07, 0.0];

fn softly(color: &str) -> Vec<Stop<'_>> {
    let last = nearest_f64(MUCH.len() - 1);
    MUCH.iter()
        .zip(0_u32..)
        .map(|(much, nth)| (f64::from(nth) / last, color, Some(*much)))
        .collect()
}
