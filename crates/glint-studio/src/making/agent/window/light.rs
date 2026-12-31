//! The light behind a window, in each of the shapes that it can have.

use super::frame::Frame;
use super::tones::{WHITE, bounded_in};
use crate::making::color::{colors_of, hex_of, rgb_of};
use crate::making::js;
use crate::making::math;
use crate::making::poster::look::{n, rect};
use crate::making::theme::palette_of;

/// Two colors, and how much there is of each where there is the most.
struct Light {
    colors: [String; 2],
    much: [f64; 2],
}

/// From 0 to 1 in so many steps that one doesn't see them.
fn steps() -> impl Iterator<Item = f64> {
    (0..=12_u32).map(|step| f64::from(step) / 12.0)
}

/// One at 0, and from there down as a bell does.
fn bell(off: f64, reach: f64) -> f64 {
    let far = off / reach;
    math::exp(-(far * far))
}

/// The color between two of light, which mixes otherwise than paint does.
fn lit([one, other]: &[String; 2], far: f64) -> String {
    let [from, to] = [one, other].map(|color| rgb_of(color));
    hex_of([0, 1, 2].map(|at| (from[at] * from[at] * (1.0 - far) + to[at] * to[at] * far).sqrt()))
}

/// The accent's own light: its place on the wheel, and as full and as light as Glint has it for all of them.
#[expect(clippy::float_cmp, reason = "the largest of three is one of them")]
fn shine_of(accent: &str, is_dark: bool) -> Option<String> {
    let [red, green, blue] = rgb_of(accent);
    let (most, least) = (red.max(green).max(blue), red.min(green).min(blue));
    let spread = most - least;
    let full = spread / (1.0 - (most + least - 1.0).abs()).max(1e-6);
    if full < 0.06 {
        return None;
    }
    let turn = if most == red {
        ((green - blue) / spread + 6.0) % 6.0
    } else if most == green {
        (blue - red) / spread + 2.0
    } else {
        (red - green) / spread + 4.0
    };
    let light: f64 = if is_dark { 0.6 } else { 0.62 };
    let part = |at: f64| {
        let far = (at + turn * 2.0) % 12.0;
        light - 0.78 * light.min(1.0 - light) * (far - 3.0).min(9.0 - far).clamp(-1.0, 1.0)
    };
    Some(hex_of([part(0.0), part(8.0), part(4.0)]))
}

/// The light of a theme. There is none where it says so, and none of a gray.
fn light_of(frame: &Frame) -> Option<Light> {
    let look = &frame.look;
    let window = &frame.tones.window;
    let times = look.level("glowStrength") / 50.0;
    if times == 0.0 {
        return None;
    }
    if look.chosen("glowFrom") == "own" {
        let palette = palette_of(&look.theme, look.is_dark);
        let named = palette.get("glow").or_else(|| palette.get("accent"));
        let mut colors = colors_of(named.unwrap_or(&window.accent)).into_iter();
        let first = colors.next()?;
        let second = colors.next().unwrap_or_else(|| first.clone());
        let colors = [first, second];
        let much = [0, 1].map(|nth| bounded_in(window, &colors[nth], 0.36 * times));
        return Some(Light { colors, much });
    }
    let color = shine_of(&window.accent, window.is_dark)?;
    Some(Light {
        colors: [color.clone(), color],
        much: [0.16 * times; 2],
    })
}

/// What is drawn of the light, which comes from the side that the sidebar is at.
#[must_use]
pub fn light_in(frame: &Frame) -> String {
    let Some(light) = light_of(frame) else {
        return String::new();
    };
    let drawn = match frame.look.chosen("glowShape") {
        "lamp" => lamp(frame, &light),
        "corners" => corners(frame, &light),
        "whole" => whole(frame, &light),
        "horizon" => horizon(frame, &light),
        _ => corner(frame, &light),
    };
    if frame.look.chosen("sidebar") == "end" {
        format!(
            r#"<g transform="translate({} 0) scale(-1 1)">{drawn}</g>"#,
            n(frame.wide)
        )
    } else {
        drawn
    }
}

fn stop(at: f64, color: &str, much: f64) -> String {
    format!(
        r#"<stop offset="{}" stop-color="{color}" stop-opacity="{}"/>"#,
        n(at),
        js::text(js::round(much * 1000.0) / 1000.0)
    )
}

/// The stops from the first color to the second, with so `much` of the light at each place, which is so far `along`.
fn stops(light: &Light, share: impl Fn(f64) -> f64, along: impl Fn(f64) -> f64) -> String {
    let Light { colors, much } = light;
    let each = steps().map(|at| {
        let far = along(at).clamp(0.0, 1.0);
        stop(at, &lit(colors, far), (much[0] + (much[1] - much[0]) * far) * share(at))
    });
    each.collect()
}

/// What is painted all over the window with the way that is called `id`.
fn all_over(frame: &Frame, id: &str) -> String {
    rect(0.0, 0.0, frame.wide, frame.high, 0.0, &format!(r#"fill="url(#{id})""#))
}

fn straight(frame: &Frame, id: &str, ends: [f64; 4], inside: &str) {
    let [x1, y1, x2, y2] = ends.map(n);
    let way = format!(r#"<linearGradient id="{id}" x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}">{inside}</linearGradient>"#);
    frame.look.defs.set(id, way);
}

fn round(frame: &Frame, id: &str, room: [f64; 4], inside: &str) {
    let [x, y, wide, high] = room.map(n);
    let at = format!("translate({x} {y}) scale({wide} {high})");
    let all = format!(r#"gradientUnits="userSpaceOnUse" cx="0" cy="0" r="1" gradientTransform="{at}""#);
    let way = format!(r#"<radialGradient id="{id}" {all}>{inside}</radialGradient>"#);
    frame.look.defs.set(id, way);
}

/// Less and less of what is within it, along the window or down it.
fn fading(frame: &Frame, id: &str, is_down: bool, much: impl Fn(f64) -> f64, inside: &str) -> String {
    let slope: String = steps().map(|at| stop(at, WHITE, much(at))).collect();
    let way = format!("{id}-way");
    let ends = if is_down {
        [0.0, 0.0, 0.0, 1.0]
    } else {
        [0.0, 0.0, 1.0, 0.0]
    };
    straight(frame, &way, ends, &slope);
    let mask = format!(r#"<mask id="{id}">{}</mask>"#, all_over(frame, &way));
    frame.look.defs.set(id, mask);
    format!(r#"<g mask="url(#{id})">{inside}</g>"#)
}

/// From the corner over the sidebar, and thinner along the top.
fn corner(frame: &Frame, light: &Light) -> String {
    let ends = [0.0882, 0.0529, 0.6029, 0.3618];
    straight(frame, "light", ends, &stops(light, |_| 1.0, |at| at));
    let all = all_over(frame, "light");
    let down = fading(frame, "light-down", true, |y| bell(y, 0.33), &all);
    fading(frame, "light-along", false, |x| 0.28 + 0.72 * bell(x, 0.44), &down)
}

/// From the middle of its head.
fn lamp(frame: &Frame, light: &Light) -> String {
    let Frame { wide, high, .. } = *frame;
    let far = 1.9;
    let inside = stops(light, |at| bell(at * far, 0.8), |at| (at * far) / 0.95);
    let room = [wide / 2.0, 0.0, wide * 0.5 * far, high * 0.62 * far];
    round(frame, "light", room, &inside);
    all_over(frame, "light")
}

/// From two corners, one for each color.
fn corners(frame: &Frame, light: &Light) -> String {
    let Frame { wide, high, .. } = *frame;
    let Light { colors, much } = light;
    let at = |nth: usize| -> String {
        let each = steps().map(|at| stop(at, &colors[nth], much[nth] * bell(at * 1.3, 0.5)));
        each.collect()
    };
    let (across, down) = (wide * 1.3, (high / 0.8) * 1.3);
    round(frame, "light", [0.0, 0.0, across, down], &at(0));
    round(frame, "light-end", [wide, high, across, down], &at(1));
    [all_over(frame, "light"), all_over(frame, "light-end")].concat()
}

/// Everywhere.
fn whole(frame: &Frame, light: &Light) -> String {
    straight(frame, "light", [0.0, 0.0, 1.0, 1.0], &stops(light, |_| 0.72, |at| at));
    all_over(frame, "light")
}

/// From the foot of the window.
fn horizon(frame: &Frame, light: &Light) -> String {
    straight(
        frame,
        "light",
        [0.0, 1.0, 0.0, 0.0],
        &stops(light, |_| 1.0, |at| at / 0.5),
    );
    let all = all_over(frame, "light");
    let down = fading(frame, "light-down", true, |y| bell(1.0 - y, 0.46), &all);
    fading(
        frame,
        "light-along",
        false,
        |x| 0.62 + 0.38 * bell(x - 0.5, 0.42),
        &down,
    )
}
