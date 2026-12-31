//! Colors as people see them. In OKLCH, equal steps look equally large: `l` is how light a color is, `c` how strong,
//! and `h` which one it is on the wheel. A theme writes its colors as "#rrggbb", and a ground as one or as two with a
//! way between them: "#1b2430 to #402040 at 90". A ground can be a blend of more of them too, along a line, out of a
//! point, round one or across a grid: "oklch(#1b1030, #7a2060 45%, #ff4d8d) at 135". Those are the model's own.

use super::js;
use super::letters;
use super::math;
use glint_model::style::{Color, Fill as Blend};
use std::f64::consts::PI;

/// A color by its light (0 to 1), its strength (0 to about 0.37) and its place on the wheel (0 to 360).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lch {
    /// How light it is.
    pub l: f64,
    /// How strong it is.
    pub c: f64,
    /// Where it is on the wheel.
    pub h: f64,
}

/// Red, green and blue, each from 0 to 1.
pub type Rgb = [f64; 3];

/// A ground: one color, or a way from one to another. At 0 it goes up, at 90 to the right and at 180 down.
#[derive(Debug, Clone, PartialEq)]
pub struct Fill {
    /// The color, or the one that the way begins with.
    pub from: String,
    /// The one that the way ends with.
    pub to: Option<String>,
    /// Which way it goes.
    pub at: Option<f64>,
}

/// Which way a ground of two colors goes when it doesn't say so.
const DOWN: f64 = 180.0;

/// Below this much light, white is what can be read on a color.
const DARK: f64 = 0.179;

fn clamp(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

/// Whether `text` is a color as a theme writes it.
#[must_use]
pub fn is_color(text: &str) -> bool {
    text.len() == 7 && text.starts_with('#') && text.bytes().skip(1).all(|digit| digit.is_ascii_hexdigit())
}

/// Whether `text` is a color as a theme writes it, or a blend of some.
#[must_use]
pub fn is_fill(text: &str) -> bool {
    let is_one = |after: &&str| {
        let digits = after.bytes().take_while(u8::is_ascii_hexdigit).count();
        digits == 6
    };
    // Glint also reads a color without its sign or with three digits. What it writes itself has all of them.
    let named = text.split('#').skip(1).filter(is_one).count();
    is_color(text)
        || (text.contains([' ', '(']) && Blend::parse(text).is_some_and(|blend| blend.colors().len() == named))
}

/// The blend that `text` writes, where that is more than one color or two with a way between them.
#[must_use]
pub fn blend_of(text: &str) -> Option<Blend> {
    let blend = text.contains('(').then(|| Blend::parse(text)).flatten();
    blend.filter(|blend| blend.is_rich())
}

/// Whether `text` is a ground of more than one color or two with a way between them, which not every Glint draws.
#[must_use]
pub fn is_blend(text: &str) -> bool {
    blend_of(text).is_some()
}

/// The red, green and blue of "#rrggbb", or of the first color that a ground names.
#[must_use]
pub fn rgb_of(color: &str) -> Rgb {
    let color = match color.find('#') {
        Some(at) if at > 0 => color.get(at..).unwrap_or_default(),
        _ => color,
    };
    let all = js::to_uint32(js::parse_hex(color.get(1..).unwrap_or_default()));
    let part = |shift: u32| f64::from((all >> shift) & 255) / 255.0;
    [part(16), part(8), part(0)]
}

/// "#rrggbb". A part that is no number is written "NaN", so what is no color doesn't look like one.
#[must_use]
pub fn hex_of(rgb: Rgb) -> String {
    let two = |part: f64| {
        let part = js::round(clamp(part) * 255.0);
        if part.is_nan() {
            "NaN".to_owned()
        } else {
            format!("{:02x}", js::to_uint32(part))
        }
    };
    let [red, green, blue] = rgb.map(two);
    format!("#{red}{green}{blue}")
}

fn linear(part: f64) -> f64 {
    if part <= 0.040_45 {
        part / 12.92
    } else {
        math::pow((part + 0.055) / 1.055, 2.4)
    }
}

fn curved(part: f64) -> f64 {
    if part <= 0.003_130_8 {
        part * 12.92
    } else {
        1.055 * math::pow(part, 1.0 / 2.4) - 0.055
    }
}

/// A color in `OKLab`: its light, how red or green it is, and how yellow or blue.
type Lab = [f64; 3];

fn lab_of(rgb: Rgb) -> Lab {
    let [red, green, blue] = rgb.map(linear);
    let long = math::cbrt(0.412_221_470_8 * red + 0.536_332_536_3 * green + 0.051_445_992_9 * blue);
    let middle = math::cbrt(0.211_903_498_2 * red + 0.680_699_545_1 * green + 0.107_396_956_6 * blue);
    let short = math::cbrt(0.088_302_461_9 * red + 0.281_718_837_6 * green + 0.629_978_700_5 * blue);
    [
        0.210_454_255_3 * long + 0.793_617_785 * middle - 0.004_072_046_8 * short,
        1.977_998_495_1 * long - 2.428_592_205 * middle + 0.450_593_709_9 * short,
        0.025_904_037_1 * long + 0.782_771_766_2 * middle - 0.808_675_766 * short,
    ]
}

/// What a screen has for it. A part below 0 or over 1 is one that no screen has.
fn rgb_of_lab(lab: Lab) -> Rgb {
    let [light, green_red, blue_yellow] = lab;
    let long = math::pow(light + 0.396_337_777_4 * green_red + 0.215_803_757_3 * blue_yellow, 3.0);
    let middle = math::pow(light - 0.105_561_345_8 * green_red - 0.063_854_172_8 * blue_yellow, 3.0);
    let short = math::pow(light - 0.089_484_177_5 * green_red - 1.291_485_548 * blue_yellow, 3.0);
    [
        curved(4.076_741_662_1 * long - 3.307_711_591_3 * middle + 0.230_969_929_2 * short),
        curved(-1.268_438_004_6 * long + 2.609_757_401_1 * middle - 0.341_319_396_5 * short),
        curved(-0.004_196_086_3 * long - 0.703_418_614_7 * middle + 1.707_614_701 * short),
    ]
}

fn is_shown(rgb: Rgb) -> bool {
    rgb.iter().all(|part| (-0.000_5..=1.000_5).contains(part))
}

fn lab(lch: Lch) -> Lab {
    let turn = lch.h * PI / 180.0;
    [lch.l, lch.c * math::cos(turn), lch.c * math::sin(turn)]
}

/// `h` as a place on the wheel, from 0 to 360.
#[must_use]
pub fn turned(h: f64) -> f64 {
    ((h % 360.0) + 360.0) % 360.0
}

/// The color "#rrggbb" by its light, its strength and its place on the wheel. A gray has the place 0.
#[must_use]
pub fn lch_of(color: &str) -> Lch {
    let [light, green_red, blue_yellow] = lab_of(rgb_of(color));
    let strength = math::hypot2(green_red, blue_yellow);
    let place = if strength < 0.002 {
        0.0
    } else {
        turned(math::atan2(blue_yellow, green_red) * 180.0 / PI)
    };
    Lch {
        l: light,
        c: strength,
        h: place,
    }
}

/// The color that is nearest to this: as light, of the same place on the wheel, and as strong as a screen has it.
#[must_use]
pub fn color_of(lch: Lch) -> String {
    let wanted = Lch {
        l: clamp(lch.l),
        c: js::larger(0.0, lch.c),
        h: turned(lch.h),
    };
    let rgb = rgb_of_lab(lab(wanted));
    if is_shown(rgb) {
        return hex_of(rgb);
    }
    let strength = strongest(wanted.l, wanted.h, wanted.c);
    hex_of(rgb_of_lab(lab(Lch { c: strength, ..wanted })))
}

/// How strong a color can be that is so light and has this place on the wheel, up to `most`. A script's
/// `strongest(l, h)` has 0.4 for that: [`STRONGEST`].
#[must_use]
pub fn strongest(l: f64, h: f64, most: f64) -> f64 {
    let (mut least, mut over) = (0.0, most);
    if is_shown(rgb_of_lab(lab(Lch { l, c: over, h }))) {
        return over;
    }
    for _ in 0..18 {
        let half = f64::midpoint(least, over);
        if is_shown(rgb_of_lab(lab(Lch { l, c: half, h }))) {
            least = half;
        } else {
            over = half;
        }
    }
    least
}

/// Up to where [`strongest`] looks when nobody says.
pub const STRONGEST: f64 = 0.4;

/// `color` with something of it changed.
#[must_use]
pub fn changed(color: &str, change: impl FnOnce(Lch) -> Lch) -> String {
    color_of(change(lch_of(color)))
}

/// What is between `one` and `other`, so far from the first, without the gray that red and green have between them.
#[must_use]
pub fn mixed(one: &str, other: &str, far: f64) -> String {
    let (from, to) = (lab_of(rgb_of(one)), lab_of(rgb_of(other)));
    let [light, green_red, blue_yellow] = [0, 1, 2].map(|at| from[at] + (to[at] - from[at]) * far);
    color_of(Lch {
        l: light,
        c: math::hypot2(green_red, blue_yellow),
        h: math::atan2(blue_yellow, green_red) * 180.0 / PI,
    })
}

/// How far two colors are from each other for the eye. Below 0.02 nobody tells them apart, and black is 1 from
/// white.
#[must_use]
pub fn distance(one: &str, other: &str) -> f64 {
    let (from, to) = (lab_of(rgb_of(one)), lab_of(rgb_of(other)));
    math::hypot(&[from[0] - to[0], from[1] - to[1], from[2] - to[2]])
}

/// How far it is from `from` to `to` on the wheel, the shorter way: from -180 to 180.
#[must_use]
pub fn way_round(from: f64, to: f64) -> f64 {
    turned(to - from + 180.0) - 180.0
}

/// How much light a color gives, as WCAG reckons it: from 0 for black to 1 for white.
#[must_use]
pub fn light(color: &str) -> f64 {
    let [red, green, blue] = rgb_of(color).map(linear);
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

/// How well one is read on the other, as WCAG reckons it: from 1 to 21. A text needs 4.5, and a sign 3.
#[must_use]
pub fn contrast(one: &str, other: &str) -> f64 {
    let (one, other) = (light(one), light(other));
    let (dark, bright) = if other < one { (other, one) } else { (one, other) };
    (bright + 0.05) / (dark + 0.05)
}

/// Whether light text is what is read on it.
#[must_use]
pub fn is_dark(color: &str) -> bool {
    light(color) < DARK
}

/// The contrast that a text needs, which [`readable`] gives when nobody says another.
pub const READ: f64 = 4.5;

/// The color nearest to `color` that is read on all of `on` with this `least` contrast. It keeps its place on the
/// wheel, and only gets as much lighter or darker as it needs. Where neither is enough, it is the best there is.
#[must_use]
pub fn readable<Ground: AsRef<str>>(color: &str, on: &[Ground], least: f64) -> String {
    let worst = |color: &str| {
        on.iter()
            .map(|ground| contrast(color, ground.as_ref()))
            .fold(f64::INFINITY, f64::min)
    };
    if on.is_empty() || worst(color) >= least {
        return color.to_owned();
    }
    let Lch { l, c, h } = lch_of(color);
    let mut reached = Vec::new();
    for end in [0.0, 1.0] {
        if worst(&color_of(Lch { l: end, c, h })) < least {
            continue;
        }
        let (mut far, mut near) = (end, l);
        for _ in 0..14 {
            let half = f64::midpoint(far, near);
            if worst(&color_of(Lch { l: half, c, h })) >= least {
                far = half;
            } else {
                near = half;
            }
        }
        reached.push(far);
    }
    reached.sort_by(|one, other| (one - l).abs().total_cmp(&(other - l).abs()));
    if let Some(nearest) = reached.first() {
        return color_of(Lch { l: *nearest, c, h });
    }
    if worst("#ffffff") >= worst("#000000") {
        "#ffffff".into()
    } else {
        "#000000".into()
    }
}

/// The ground that is written in `text`. A blend of more colors is what is nearest to it of those that go from one to
/// another.
#[must_use]
pub fn fill_of(text: &str) -> Fill {
    if let Some(blend) = blend_of(text) {
        return Fill {
            from: blend.first().hex(),
            to: blend.second().map(Color::hex),
            at: blend.second().map(|_| f64::from(blend.angle())),
        };
    }
    let mut words = text.split(letters::is_space).filter(|word| !word.is_empty());
    let from = words.next().unwrap_or_default().to_owned();
    let to = words.nth(1).filter(|to| is_color(to));
    let at = words.nth(1);
    match to {
        Some(to) => Fill {
            from,
            to: Some(to.to_owned()),
            at: Some(at.map_or(DOWN, js::number)),
        },
        None => Fill {
            from,
            to: None,
            at: None,
        },
    }
}

/// `fill` as a theme writes it.
#[must_use]
pub fn text_of(fill: &Fill) -> String {
    let Fill { from, to, at } = fill;
    let at = at.unwrap_or(DOWN);
    match to.as_deref().filter(|to| !to.is_empty() && to != from) {
        None => from.clone(),
        Some(to) if turned(at) == DOWN => format!("{from} to {to}"),
        Some(to) => format!("{from} to {to} at {}", js::text(js::round(turned(at)))),
    }
}

/// The colors of a ground: one, two, or all of a blend.
#[must_use]
pub fn colors_of(fill: &str) -> Vec<String> {
    if let Some(blend) = blend_of(fill) {
        return blend.colors().into_iter().map(Color::hex).collect();
    }
    let Fill { from, to, .. } = fill_of(fill);
    std::iter::once(from).chain(to).collect()
}

/// Every color of a ground that what is written there has to be read on: those that it names, and in a blend also what
/// is half way between two that are beside each other, which can be lighter or darker than both.
#[must_use]
pub fn grounds_in(fill: &str) -> Vec<String> {
    match blend_of(fill) {
        Some(blend) => blend.extremes().into_iter().map(Color::hex).collect(),
        None => colors_of(fill),
    }
}

/// The ground `fill` with each of its colors changed.
#[must_use]
pub fn each_of(fill: &str, mut change: impl FnMut(&str) -> String) -> String {
    if let Some(blend) = blend_of(fill) {
        let all = blend.colors().into_iter().enumerate();
        let changed = all.map(|(nth, color)| (nth, Color::parse(&change(&color.hex())).unwrap_or(color)));
        let made = changed.fold(blend, |blend, (nth, color)| blend.with_color(nth, color));
        return made.text();
    }
    let Fill { from, to, at } = fill_of(fill);
    let from = change(&from);
    let to = to.map(|to| change(&to));
    text_of(&Fill { from, to, at })
}

/// The one color that is most like a ground: what is in the middle of it.
#[must_use]
pub fn middle(fill: &str) -> String {
    if let Some(blend) = blend_of(fill) {
        return blend.middle().hex();
    }
    let Fill { from, to, .. } = fill_of(fill);
    match to {
        Some(to) => mixed(&from, &to, 0.5),
        None => from,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::chance::dice;

    fn near(one: f64, other: f64, by: f64) {
        assert!((one - other).abs() <= by, "{one} is not {other}");
    }

    #[test]
    fn a_color_is_known_by_its_light_its_strength_and_its_place_on_the_wheel() {
        // As Björn Ottosson and the CSS Color specification have them.
        let red = lch_of("#ff0000");
        near(red.l, 0.628, 0.002);
        near(red.c, 0.2577, 0.002);
        near(red.h, 29.23, 0.05);
        assert_eq!(
            (lch_of("#ffffff").h, hex_of(rgb_of("#1b2430"))),
            (0.0, "#1b2430".to_owned())
        );
        near(lch_of("#ffffff").l, 1.0, 0.002);
    }

    #[test]
    fn each_color_comes_back_as_it_was() {
        let mut throws = dice(7.0);
        for _ in 0..400 {
            let color = hex_of([throws.next(), throws.next(), throws.next()]);
            let (was, is) = (rgb_of(&color), rgb_of(&color_of(lch_of(&color))));
            for at in 0..3 {
                near(was[at], is[at], 0.0045);
            }
        }
    }

    #[test]
    fn a_color_that_no_screen_has_is_as_strong_as_one_can_be() {
        let strong = lch_of(&color_of(Lch {
            l: 0.7,
            c: 0.4,
            h: 150.0,
        }));
        near(strong.l, 0.7, 0.01);
        near(strong.h, 150.0, 1.5);
        near(strong.c, strongest(0.7, 150.0, STRONGEST), 0.004);
    }

    #[test]
    fn what_cant_be_read_is_changed_as_little_as_it_needs() {
        assert_eq!(readable("#111111", &["#ffffff"], READ), "#111111");
        let gray = readable("#999999", &["#ffffff"], READ);
        assert!(contrast(&gray, "#ffffff") >= 4.5 && contrast(&gray, "#ffffff") < 4.75);
        let blue = readable("#2233aa", &["#101820", "#182430"], READ);
        assert!(contrast(&blue, "#182430") >= 4.5);
        near(way_round(lch_of("#2233aa").h, lch_of(&blue).h), 0.0, 4.0);
        // Nothing is read well on both, so it is what is read best.
        let best = readable("#808080", &["#ffffff", "#000000", "#777777"], 7.0);
        assert!(["#ffffff", "#000000"].contains(&best.as_str()));
    }

    #[test]
    fn grounds_of_two_colors_keep_their_way() {
        let two = |at| Fill {
            from: "#1b2430".into(),
            to: Some("#402040".into()),
            at: Some(at),
        };
        assert_eq!(fill_of("#1b2430 to #402040 at 90"), two(90.0));
        assert_eq!(fill_of("#1b2430 to #402040"), two(180.0));
        assert_eq!(text_of(&two(180.0)), "#1b2430 to #402040");
        assert_eq!(text_of(&two(-45.4)), "#1b2430 to #402040 at 315");
        assert_eq!(each_of("#1b2430 to #402040 at 45", |_| "#000000".into()), "#000000");
        assert_eq!(
            each_of("#ffffff to #000000 at 45", |color| changed(color, |lch| Lch {
                l: 0.5,
                ..lch
            })),
            "#636363"
        );
        assert_eq!(middle("#abcdef"), "#abcdef");
        assert_eq!(colors_of("#1b2430 to #402040 at 90"), ["#1b2430", "#402040"]);
    }

    #[test]
    fn grounds_of_more_colors_keep_their_shape() {
        let dusk = "oklch(#1b1030, #7a2060 45%, #ff4d8d) at 135";
        let lamp = "radial(#ff4d8d, #1b1030 at 25% 20% ellipse in oklab)";
        assert!([dusk, lamp].into_iter().all(|text| is_blend(text) && is_fill(text)));
        let nearest = Fill {
            from: "#1b1030".into(),
            to: Some("#ff4d8d".into()),
            at: Some(135.0),
        };
        assert_eq!(fill_of(dusk), nearest);
        assert_eq!(colors_of(dusk), ["#1b1030", "#7a2060", "#ff4d8d"]);
        let gray = each_of(dusk, |color| {
            if color == "#7a2060" {
                "#777777".into()
            } else {
                color.to_owned()
            }
        });
        assert_eq!(gray, "oklch(#1b1030, #777777 45%, #ff4d8d) at 135");
        assert!(is_color(&middle(lamp)));
        assert_eq!(grounds_in(dusk).len(), 5);
        assert_eq!(grounds_in("#1b1030 to #ff4d8d"), ["#1b1030", "#ff4d8d"]);
        // Two colors with a straight way between them are what every Glint draws.
        assert!(!is_blend("#1b1030 to #ff4d8d at 135") && is_fill("#1b1030 to #ff4d8d at 135"));
        for text in [
            "",
            "#abc",
            "1b1030",
            "#1b1030 to",
            "#1b1030 to #abc",
            "radial(#1b1030)",
            "blend(#1b1030, #ff4d8d)",
        ] {
            assert!(!is_fill(text), "{text}");
        }
    }

    #[test]
    fn there_is_no_gray_between_two_colors_and_black_is_far_from_white() {
        assert!(lch_of(&mixed("#ff0000", "#ffff00", 0.5)).c > 0.14);
        near(distance("#000000", "#ffffff"), 1.0, 0.002);
        assert_eq!((is_dark("#1b2430"), is_dark("#e8e4da")), (true, false));
    }

    /// What the script made of the same: `scratchpad/gold/color.ts` under Deno.
    #[test]
    fn colors_come_out_as_the_script_made_them() {
        let mut throws = dice(11.0);
        let mut made = Vec::new();
        for _ in 0..12 {
            let color = hex_of([throws.next(), throws.next(), throws.next()]);
            let other = color_of(Lch {
                l: throws.next(),
                c: throws.between(0.0, 0.4),
                h: throws.between(-90.0, 720.0),
            });
            made.push(format!(
                "{color} {other} {} {} {}",
                mixed(&color, &other, throws.next()),
                readable(&color, &[other.as_str()], READ),
                changed(&other, |lch| Lch {
                    h: lch.h + 137.5,
                    c: lch.c * 0.5,
                    ..lch
                }),
            ));
        }
        assert_eq!(
            made.join("\n"),
            include_str!("gold/color.txt").trim().replace("\r\n", "\n")
        );
    }
}
