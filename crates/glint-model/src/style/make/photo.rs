//! From the colors of a picture to a theme that anybody sees that picture in: its large areas are the grounds, and what
//! stands out in it stands out in the window.
//!
//! Nothing is painted behind such a window. The colors are what there is to see, and the picture may be there itself.

use super::super::Color;
use super::dice::Dice;
use super::families::{FAMILIES, Family, Kin};
use super::oklch::Oklch;
use super::shades::SHADES;
use super::story::{Day, Night, Seen, Story, Tint, Tints, tint, tints};
use super::wish::Wish;
use crate::num::{nearest_f64, saturating_u16};

/// The tag of every theme that is made of a picture.
pub(super) const PHOTO: &str = "photo";

/// How much color there is at the least in what is one to the eye.
const COLORED: f64 = 0.045;
/// The lightness a picture has at the least that is a light one, as the eye sees it.
const LIGHT: f64 = 0.55;
/// How far apart in hue two colors are at the least that answer each other, in degrees.
const APART: f64 = 32.;
/// The ground of what has none.
const GRAY: Tint = tint(255, 4);

/// The families whose windows are a picture already, which a photo's colors would only look wrong on.
const PICTURES: [Kin; 5] = [Kin::Terminal, Kin::Old, Kin::Arcade, Kin::Space, Kin::Blueprint];
/// The families that a picture without color goes to.
const GRAYS: [Kin; 5] = [Kin::Mono, Kin::Newsroom, Kin::Concrete, Kin::Paper, Kin::Porcelain];

/// A color of a picture.
#[derive(Debug, Clone, Copy)]
struct Part {
    /// It.
    color: Oklch,
    /// How much of the picture has it, where all of it is 1.
    share: f64,
}

impl Part {
    /// How much it catches the eye: a small red dot does, and a large gray wall doesn't.
    fn catches(&self) -> f64 {
        let is_there = self.color.chroma > COLORED && (0.16..0.97).contains(&self.color.light);
        if is_there {
            self.color.chroma.min(0.22) * self.share.powf(0.3)
        } else {
            0.
        }
    }

    /// Its tint, with `times` as much color, between `least` and `most`.
    fn tinted(&self, times: f64, least: u16, most: u16) -> Tint {
        let own = Tint::of(self.color);
        if own.chroma < 12 {
            // What hue a gray has is only what was rounded off.
            return tint(GRAY.hue, least);
        }
        let chroma = saturating_u16((self.color.chroma * 1000. * times).round());
        tint(own.hue, chroma.clamp(least, most))
    }

    /// How far its hue is from that of `other`, in degrees.
    fn way_from(&self, other: &Self) -> f64 {
        self.color.way_to(other.color.hue).abs()
    }
}

/// The family that a picture with these `colors` leads to, what is wished of it, and the dice for the rest, which
/// `seed` throws. None where there are no colors.
pub(super) fn asked(colors: &[(Color, f32)], seed: u64) -> Option<(&'static Family, Wish, Dice)> {
    let parts = parts(colors);
    if parts.is_empty() {
        return None;
    }
    // Another picture is another window, whatever the seed is.
    let own: Vec<String> = parts.iter().map(|part| part.color.color().hex()).collect();
    let dice = Dice::new(seed).about(&own.join(" "));
    let light: f64 = parts.iter().map(|part| part.color.light * part.share).sum();
    let tints = tints_of(&parts, light, &mut dice.about("tints"));
    let family = family_for(&tints, light < LIGHT, &mut dice.about("family"))?;
    let wish = Wish {
        dark: Some(light < LIGHT),
        story: dice.about("story").early(family.stories),
        tints: Some(tints),
        tags: vec![PHOTO.to_owned(), nearest_name(tints.accent)],
        bare: true,
        ..Wish::default()
    };
    Some((family, wish, dice))
}

/// The parts of a picture with these `colors`, the largest first, with shares that make one together. What is no share
/// is left out.
fn parts(colors: &[(Color, f32)]) -> Vec<Part> {
    /// The most colors that are looked at.
    const MOST: usize = 24;
    let shares = colors.iter().filter(|(_, share)| share.is_finite() && *share > 0.);
    let mut parts: Vec<Part> = shares
        .map(|(color, share)| Part {
            color: Oklch::of(*color),
            share: f64::from(*share),
        })
        .collect();
    parts.sort_by(|one, other| other.share.total_cmp(&one.share));
    parts.truncate(MOST);
    let all: f64 = parts.iter().map(|part| part.share).sum();
    for part in &mut parts {
        part.share /= all;
    }
    parts
}

/// The one of `parts` that has the most `merit`. None where none has any.
fn best(parts: &[Part], merit: impl Fn(&Part) -> f64) -> Option<&Part> {
    parts
        .iter()
        .filter(|part| merit(part) > 0.)
        .max_by(|one, other| merit(one).total_cmp(&merit(other)))
}

/// The colors of a theme in the colors of a picture that is `light` as a whole.
fn tints_of(parts: &[Part], light: f64, dice: &mut Dice) -> Tints {
    // The ground of the night is the largest of what is dark, and that of the day the largest of what is light.
    let night = best(parts, |part| part.share.powf(0.7) * (1.15 - part.color.light).powi(2));
    let day = best(parts, |part| part.share.powf(0.7) * (part.color.light + 0.1).powi(2));
    let across = if light < LIGHT { night } else { day }.and_then(|ground| across(parts, ground));
    let under_night = night.map_or(GRAY, |part| part.tinted(0.85, 4, 64));
    let under_day = day.map_or(GRAY, |part| part.tinted(0.55, 3, 34));
    let Some(accent) = carrier(parts, |_| 1., dice) else {
        // A picture without color is ink on paper.
        let ink = |chroma| tint(under_night.hue, chroma);
        return exact(tints(under_night, under_day, ink(9), ink(24), ink(16)).vivid(45));
    };
    // By day it is an ink. Orange and yellow are none: as dark as an ink is, they are mud.
    let noon = carrier(
        parts,
        |part| {
            if (42. ..=128.).contains(&part.color.hue) {
                0.4
            } else {
                1.
            }
        },
        dice,
    );
    let answers = |part: &Part| {
        if part.way_from(accent) >= APART {
            part.catches()
        } else {
            0.
        }
    };
    let answer = across.or_else(|| best(parts, answers));
    let own = accent.tinted(1.12, 80, 215);
    let second = answer.map_or_else(
        || {
            // It has one color. What it goes to is on the way to its ground.
            let lean = own.shade().leaning(nearest_f64(under_night.hue), 1., 36.);
            Tint::of(lean.colored(0.8))
        },
        |answer| answer.tinted(1.05, 70, 190),
    );
    let amber = |part: &Part| {
        if (38. ..=98.).contains(&part.color.hue) {
            part.catches()
        } else {
            0.
        }
    };
    let folder = best(parts, amber).or(answer).unwrap_or(accent);
    let (nights, days) = grounds_of(across.is_some(), light);
    let is_near = answer.is_some_and(|answer| answer.way_from(accent) < 65.);
    exact(Tints {
        noon: noon.map(|noon| noon.tinted(1.12, 80, 215)),
        bold: Some(own),
        seen: seen(parts),
        flows: is_near && dice.chance(30),
        ..tints(under_night, under_day, own, second, folder.tinted(1., 55, 155)).on(nights, days)
    })
}

/// `tints`, which stay what they are.
const fn exact(tints: Tints) -> Tints {
    Tints { exact: true, ..tints }
}

/// The largest area of a picture that has another color than its `ground`: the sky over the sand.
fn across<'a>(parts: &'a [Part], ground: &Part) -> Option<&'a Part> {
    /// How much of a picture is an area of it, and no longer a thing in it.
    const AREA: f64 = 0.12;
    best(parts, |part| {
        let is_area = part.share >= AREA && part.color.chroma > COLORED && part.way_from(ground) >= 25.;
        if is_area { part.share } else { 0. }
    })
}

/// The one of `parts` that carries the theme: what catches the eye first, and what does nearly as much now and then.
/// `suits` says how much of what it does counts here.
fn carrier<'a>(parts: &'a [Part], suits: impl Fn(&Part) -> f64, dice: &mut Dice) -> Option<&'a Part> {
    let catches = |part: &Part| part.catches() * suits(part);
    let most = parts.iter().map(catches).fold(0., f64::max);
    if most <= 0. {
        return None;
    }
    dice.weighed(parts, |_, part| (catches(part) / most).powi(9))
}

/// How the grounds stand to each other in the dark and in the light, for a picture that is `light` as a whole: one goes
/// to the other where the picture has two `areas`, as the sky and the sea.
fn grounds_of(areas: bool, light: f64) -> (&'static [Night], &'static [Day]) {
    match (areas, light) {
        (true, ..0.45) => (&[Night::Blend, Night::Deep], &[Day::Blend, Day::Turned]),
        (true, _) => (&[Night::Blend, Night::Rich], &[Day::Blend, Day::Tinted]),
        (false, ..0.28) => (&[Night::Black, Night::Deep], &[Day::Paper, Day::Turned]),
        (false, ..0.55) => (
            &[Night::Deep, Night::Rich, Night::Inset],
            &[Day::Tinted, Day::Turned, Day::Paper],
        ),
        (false, _) => (&[Night::Deep, Night::Inset], &[Day::Tinted, Day::Paper, Day::White]),
    }
}

/// What a picture has of the eight colors that files are told apart by: the most eye-catching of its `parts` near each.
fn seen(parts: &[Part]) -> Seen {
    /// Where the eight are on the wheel, and how far from there one can be and still be told from the next.
    const HUES: [f64; 8] = [24., 52., 88., 148., 192., 254., 300., 352.];
    const NEAR: f64 = 20.;
    HUES.map(|hue| {
        let own = best(parts, |part| {
            let is_near = part.color.way_to(hue).abs() <= NEAR;
            if is_near { part.catches() } else { 0. }
        })?;
        let tinted = own.tinted(1., 60, 175);
        let kept = Oklch::new(0.5, 0.1, hue).leaning(own.color.hue, 1., 13.);
        Some(Tint {
            hue: Tint::of(kept).hue,
            ..tinted
        })
    })
}

/// The family for a picture that wants `tints`, `dark` or light: one whose own colors are the most like them.
fn family_for(tints: &Tints, dark: bool, dice: &mut Dice) -> Option<&'static Family> {
    let is_gray = tints.accent.is_gray();
    let score = |family: &Family| {
        if is_gray {
            return f64::from(u8::from(GRAYS.contains(&family.kin)));
        }
        if PICTURES.contains(&family.kin) {
            return 0.;
        }
        let of_mode = f64::from(if dark { family.dark } else { 100 - family.dark });
        let near = |story: &Story| {
            let ground = if dark {
                likeness(tints.night, story.night)
            } else {
                likeness(tints.day, story.day)
            };
            likeness(tints.accent, story.accent_in(dark)) + 0.6 * ground
        };
        let nearest = family.stories.iter().map(near).fold(0., f64::max);
        nearest.powi(5) * (30. + of_mode)
    };
    dice.weighed(FAMILIES, |_, family| score(family)).copied()
}

/// How alike two tints are, from 0 to 1.
fn likeness(one: Tint, other: Tint) -> f64 {
    (1. - one.shade().apart(other.shade()) * 5.).max(0.02)
}

/// The name of the color that is the nearest to `tint`, as a theme is tagged with it.
fn nearest_name(tint: Tint) -> String {
    let apart = |of: Tint| of.shade().apart(tint.shade());
    let nearest = SHADES
        .iter()
        .min_by(|one, other| apart(one.tint).total_cmp(&apart(other.tint)));
    nearest.map(super::shades::Shade::name).unwrap_or_default()
}
