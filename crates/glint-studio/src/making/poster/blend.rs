//! A ground of more than two colors, in a picture that is made of shapes. One that goes along a line or out of a point is
//! what such a picture can paint with by itself. One that goes round a point, or whose colors run into each other, is
//! woven of rows.

use super::look::{Look, clear};
use crate::making::chance::hash_of;
use crate::making::{js, math};
use glint_model::style::{Fill, RadialShape, Spread};
use glint_model::wallpaper::Percent;
use std::f64::consts::PI;
use std::fmt::Write as _;

/// As a window is: so many times as wide as it is high.
const WIDE: f64 = 1.6;

/// So many steps a way is cut into. From one to the next it is straight.
const STEPS: u32 = 16;

/// So many rows one that goes no straight way is woven of.
const ROWS: u32 = 12;

/// A share of what is painted, as short as it can be written.
fn part(share: f64) -> String {
    js::text(js::round(share * 10_000.0) / 10_000.0)
}

/// What to paint `blend` with.
#[must_use]
pub fn blended(look: &Look, blend: Fill, much: f64) -> String {
    let id = format!("blend-{}", hash_of(&blend.text()));
    if !look.defs.has(&id) {
        let drawn = match blend.spread() {
            Some(Spread::Radial { center, shape, .. }) => {
                let center = <[Percent; 2]>::from(center).map(|share| f64::from(share.get()) / 100.0);
                out_of(&id, blend, center, shape == RadialShape::Circle)
            }
            Some(Spread::Conic { .. } | Spread::Mesh(_)) => {
                let colors = blend.sampler(WIDE);
                woven(look, &id, (ROWS, STEPS), |x, y| colors.at(x, y).hex())
            }
            _ => along(&id, blend),
        };
        look.defs.set(id.as_str(), drawn);
    }
    format!(r#"fill="url(#{id})"{}"#, clear("fill", much))
}

/// The colors on a way, by what is there from 0 to 1.
fn stops(color: impl Fn(f64) -> String) -> String {
    stops_in(STEPS, color)
}

/// The same in so many `steps`.
fn stops_in(steps: u32, color: impl Fn(f64) -> String) -> String {
    let stop = |step: u32| {
        let at = f64::from(step) / f64::from(steps);
        format!(r#"<stop offset="{}" stop-color="{}"/>"#, part(at), color(at))
    };
    (0..=steps).map(stop).collect()
}

/// Along a line from one corner to another, as a window has it.
fn along(id: &str, blend: Fill) -> String {
    let turn = f64::from(blend.angle()) * PI / 180.0;
    let (right, up) = (WIDE * math::sin(turn), math::cos(turn));
    let long = right.abs() + up.abs();
    let (across, down) = (right / long, -up / long);
    let far = 2.0 * (across * across + down * down);
    let (x, y) = (across / far, down / far);
    let ends = format!(
        r#"x1="{}" y1="{}" x2="{}" y2="{}""#,
        part(0.5 - x),
        part(0.5 - y),
        part(0.5 + x),
        part(0.5 + y)
    );
    let straight = blend.with_angle(90).sampler(1.0);
    let stops = stops(|at| straight.at(at, 0.5).hex());
    format!(r#"<linearGradient id="{id}" {ends}>{stops}</linearGradient>"#)
}

/// Out of a point to the farthest corner.
fn out_of(id: &str, blend: Fill, [x, y]: [f64; 2], is_circle: bool) -> String {
    let wide = if is_circle { WIDE } else { 1.0 };
    let corner = [x, y].map(|at| if at < 0.5 { 1.0 } else { 0.0 });
    let far = math::hypot2((corner[0] - x) * wide, corner[1] - y);
    let colors = blend.sampler(WIDE);
    let stops = stops(|at| {
        let on_way = |from: f64, to: f64| from + (to - from) * at;
        colors.at(on_way(x, corner[0]), on_way(y, corner[1])).hex()
    });
    let turned = if is_circle {
        let less = 1.0 / wide;
        format!(
            r#" gradientTransform="matrix({} 0 0 1 {} 0)""#,
            part(less),
            part(x * (1.0 - less))
        )
    } else {
        String::new()
    };
    format!(
        r#"<radialGradient id="{id}" cx="{}" cy="{}" r="{}"{turned}>{stops}</radialGradient>"#,
        part(x),
        part(y),
        part(far)
    )
}

/// How much of each row there is again under the next one, so that no line is seen between them.
const UNDER: f64 = 0.5;

/// So many rows from the top to the foot. Each has the colors that are there from the start to the end, in so many steps,
/// and goes over into those of the next one. `color` says the one that is at a place, each from 0 to 1.
pub(super) fn woven(look: &Look, id: &str, (all, steps): (u32, u32), color: impl Fn(f64, f64) -> String) -> String {
    let fade = [
        r#"<linearGradient id="fades" x2="0" y2="1"><stop stop-color="black"/><stop offset=""#,
        &part(1.0 / (1.0 + UNDER)),
        r#"" stop-color="white"/></linearGradient><mask id="fading" maskContentUnits="objectBoundingBox">"#,
        r#"<path d="M0 0h1v1H0z" fill="url(#fades)"/></mask>"#,
    ];
    look.defs.set("fading", fade.concat());
    let each = 1.0 / f64::from(all);
    let high = part(each * (1.0 + UNDER));
    let (mut ways, mut rows) = (String::new(), String::new());
    for row in 0..=all {
        let way = stops_in(steps, |at| color(at, f64::from(row) * each));
        let _ = write!(ways, r#"<linearGradient id="{id}-{row}">{way}</linearGradient>"#);
    }
    for row in 0..all {
        let y = part(f64::from(row) * each);
        for (way, seen) in [(row, ""), (row + 1, r#" mask="url(#fading)""#)] {
            let _ = write!(
                rows,
                r#"<rect y="{y}" width="1" height="{high}" fill="url(#{id}-{way})"{seen}/>"#
            );
        }
    }
    let units = r#"width="1" height="1" patternContentUnits="objectBoundingBox""#;
    format!(r#"{ways}<pattern id="{id}" {units}>{rows}</pattern>"#)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::poster::look::{look_of, painted};
    use crate::making::seen::seen_of;
    use crate::making::theme::plain;

    const LINE: &str = "oklch(#1b1030, #7a2060 45%, #ff4d8d) at 135";
    const POINT: &str = "radial(#ffffff, #000000 at 25% 20% circle)";
    const ROUND: &str = "conic(#ff4d8d, #40c9ff, #ff4d8d at 50% 40% from 45 in oklch)";
    const GRID: &str = "mesh(2x2: #ff4d8d, #40c9ff, #1b1030, #ffe066)";

    fn look() -> Look {
        let theme = plain("Blends");
        look_of(&theme, &seen_of(&theme, true))
    }

    #[test]
    fn a_blend_is_painted_with_all_that_is_on_its_way() {
        let look = look();
        let paint = painted(&look, LINE, 0.5);
        let id = paint
            .strip_prefix(r#"fill="url(#"#)
            .and_then(|rest| rest.strip_suffix(r#")" fill-opacity="0.5""#))
            .expect("a name")
            .to_owned();
        let drawn = look.defs.all();
        assert!(drawn.starts_with(&format!(r#"<linearGradient id="{id}" "#)), "{drawn}");
        assert_eq!(drawn.matches("<stop ").count(), 17);
        assert!(
            drawn.contains(r##"offset="0" stop-color="#1b1030""##)
                && drawn.contains(r##"offset="1" stop-color="#ff4d8d""##)
        );
        // The same is drawn once, however often it is painted with.
        assert_eq!(painted(&look, LINE, 1.0), format!(r#"fill="url(#{id})""#));
        assert_eq!(look.defs.all(), drawn);
    }

    #[test]
    fn one_out_of_a_point_ends_at_the_farthest_corner() {
        let look = look();
        let _ = painted(&look, POINT, 1.0);
        let drawn = look.defs.all();
        assert!(drawn.contains(r#"cx="0.25" cy="0.2""#), "{drawn}");
        assert!(drawn.contains(r##"offset="0" stop-color="#ffffff""##), "{drawn}");
        assert!(drawn.contains(r##"offset="1" stop-color="#000000""##), "{drawn}");
        assert!(drawn.contains("gradientTransform="), "{drawn}");
    }

    #[test]
    fn what_goes_no_straight_way_is_woven() {
        for text in [ROUND, GRID] {
            let look = look();
            let _ = painted(&look, text, 1.0);
            let drawn = look.defs.all();
            assert_eq!(drawn.matches("<pattern ").count(), 1);
            for part in drawn.split("url(#").skip(1) {
                let name = part.split(')').next().expect("a name");
                assert!(drawn.contains(&format!(r#"id="{name}""#)), "{name}");
            }
        }
    }
}
