//! A theme from a picture: the colors that the eye remembers of it, and eight ways to see them as a theme.

use super::color::{
    Fill, Lch, changed, color_of, colors_of, distance, hex_of, is_dark as is_dark_color, lch_of, mixed, readable,
    text_of, turned, way_round,
};
use super::js;
use super::theme::{Palette, SIGNS, Theme, side_key};
use crate::english;
use glint_model::num::nearest_f64;
use serde_json::{Map, Value as Json, json};
use std::cmp::Ordering;
use std::f64::consts::PI;

/// A picture as a canvas gives it: the red, the green, the blue and the opacity of each pixel.
pub use crate::sdk::picture::Pixels;

/// A color of a picture, and the part of the picture that has it, from 0 to 1.
#[derive(Debug, Clone, PartialEq)]
pub struct Main {
    /// The color, as "#rrggbb".
    pub color: String,
    /// The part of the picture that has it.
    pub share: f64,
}

/// A way to see the colors of a picture as a theme. With a `mode`, it is for that side alone.
pub struct Reading {
    /// What it is known by.
    pub id: &'static str,
    /// What it is called.
    pub label: &'static str,
    mode: Option<fn(&Cast) -> bool>,
    /// The fonts, and what else isn't in the style.
    beside: &'static [(&'static str, &'static str)],
    style: fn(&Cast, bool) -> Map<String, Json>,
    side: fn(&Cast, bool) -> Wanted,
}

/// The smaller of two, and no number where one of them is none.
fn smaller(one: f64, other: f64) -> f64 {
    if one.is_nan() || other.is_nan() {
        f64::NAN
    } else {
        one.min(other)
    }
}

/// The larger of two, and no number where one of them is none.
fn larger(one: f64, other: f64) -> f64 {
    if one.is_nan() || other.is_nan() {
        f64::NAN
    } else {
        one.max(other)
    }
}

fn clamp(value: f64, least: f64, most: f64) -> f64 {
    smaller(most, larger(least, value))
}

/// Greater numbers before smaller ones, as a script's `sort((one, other) => other - one)` has them. What is no
/// number comes last, so that there is an order whatever the numbers are.
fn falling(one: f64, other: f64) -> Ordering {
    match (one.is_nan(), other.is_nan()) {
        (false, false) => other.partial_cmp(&one).unwrap_or(Ordering::Equal),
        (one, other) => one.cmp(&other),
    }
}

/// Where the greatest of `all` is: the first of them, where there are several.
fn greatest(all: &[f64]) -> usize {
    let mut best = 0;
    for (at, much) in all.iter().enumerate() {
        if all.get(best).is_some_and(|most| much > most) {
            best = at;
        }
    }
    best
}

/// How far it is to what is so far away in each of these directions. The squares are summed with what the sum
/// before lost, which gives the last digit that the colors of a picture were first told apart with.
fn reach(parts: &[f64]) -> f64 {
    if parts.iter().any(|part| part.is_infinite()) {
        return f64::INFINITY;
    }
    if parts.iter().any(|part| part.is_nan()) {
        return f64::NAN;
    }
    let most = parts.iter().fold(0.0_f64, |most, part| most.max(part.abs()));
    if most == 0.0 {
        return 0.0;
    }
    let (mut sum, mut lost) = (0.0, 0.0);
    for part in parts {
        let part = part.abs() / most;
        let summand = part * part - lost;
        let so_far = sum + summand;
        lost = (so_far - sum) - summand;
        sum = so_far;
    }
    sum.sqrt() * most
}

// ----------------------------------------------------------------------------------------- The colors of a picture

/// One or more colors that are nearly the same: where they are for the eye, and how much of the picture they are.
#[derive(Debug, Clone, Copy)]
struct Spot {
    l: f64,
    a: f64,
    b: f64,
    /// How many pixels have it.
    many: f64,
    /// How much it is noticed: strong colors more than gray ones, and soft edges hardly at all.
    weight: f64,
}

/// How much a difference in light counts beside one in color: a shadow on something red is still red.
const LIGHT: f64 = 0.75;

/// How many groups the colors are put into at first.
const GROUPS: usize = 18;

/// How far apart two groups are at least: less in a picture that has little contrast.
const NEAREST: [f64; 2] = [0.03, 0.075];

/// Colors that are so near to the main one of a group are taken for the same.
const SAME: f64 = 0.04;

/// How much a pixel counts that is only the soft edge between two others, and how far apart those two have to be.
const EDGE: f64 = 0.1;
const STEP: f64 = 60.0;

/// What is less than this part of all that is noticed isn't remembered.
const TINY: f64 = 0.0015;

/// So far from all others, a color is as new as it can be.
const NEW: f64 = 0.18;

/// How many colors [`main_colors`] finds at the most when nobody says another number.
pub const MOST: usize = 6;

/// The colors that one remembers of a picture, the largest first and `most` of them at the most. They aren't
/// averages: a small red boat on a gray sea is one of them. See-through pixels don't count, and where all are,
/// there are no colors.
#[must_use]
pub fn main_colors(pixels: &Pixels, most: usize) -> Vec<Main> {
    let spots = spots_of(pixels);
    if spots.is_empty() {
        return Vec::new();
    }
    let near = clamp(spread_of(&spots) * 0.5, NEAREST[0], NEAREST[1]);
    let groups = merged(grouped(&spots), near);
    let faces: Vec<Spot> = groups.iter().map(|group| face_of(group)).collect();
    let main = remembered(&faces, most);
    let mut shares = vec![0.0; main.len()];
    for face in &faces {
        if let Some(share) = shares.get_mut(nearest_of(*face, &main)) {
            *share += face.many;
        }
    }
    let all = shares.iter().fold(0.0, |sum, many| sum + many);
    let colors = main.iter().zip(&shares).map(|(face, share)| Main {
        color: color_of_spot(*face),
        share: share / all,
    });
    let mut colors: Vec<Main> = colors.collect();
    colors.sort_by(|one, other| falling(one.share, other.share));
    colors
}

/// "#rrggbb" as [`hex_of`] writes it, but with "NaN" for a part that is no number, as where a picture breaks off
/// within a pixel. What reads the text ends at it, and so the parts before it are the last ones of the color.
fn hex_written(rgb: [f64; 3]) -> String {
    if rgb.iter().all(|part| !part.is_nan()) {
        return hex_of(rgb);
    }
    let two = |part: f64| {
        if part.is_nan() {
            return "NaN".to_owned();
        }
        hex_of([part; 3]).chars().skip(1).take(2).collect()
    };
    let [red, green, blue] = rgb.map(two);
    format!("#{red}{green}{blue}")
}

/// A part of a pixel. Where a picture has fewer pixels than it says, the part is no number.
fn read(data: &[u8], at: usize) -> f64 {
    data.get(at).map_or(f64::NAN, |part| f64::from(*part))
}

/// All colors of a picture, where those with the same five bits of red, green and blue are one.
fn spots_of(pixels: &Pixels) -> Vec<Spot> {
    let Pixels { data, width, height } = pixels;
    let (width, height) = (*width, *height);
    let row = width.saturating_mul(4);
    let mut sums = vec![0.0_f64; 5 << 15];
    for y in 0..height {
        for x in 0..width {
            let at = y.saturating_mul(width).saturating_add(x).saturating_mul(4);
            if read(data, at.saturating_add(3)) < 128.0 {
                continue;
            }
            let left = if x > 0 { at.saturating_sub(4) } else { at };
            let right = if x < width - 1 { at.saturating_add(4) } else { at };
            let over = if y > 0 { at.saturating_sub(row) } else { at };
            let under = if y < height - 1 { at.saturating_add(row) } else { at };
            let is_edge = is_between(data, at, left, right) || is_between(data, at, over, under);
            let much = if is_edge { EDGE } else { 1.0 };
            let five = |part: usize| usize::from(data.get(at.saturating_add(part)).copied().unwrap_or(0) >> 3);
            let key = 5 * ((five(0) << 10) | (five(1) << 5) | five(2));
            if let Some([red, green, blue, noticed, many]) = sums.get_mut(key..key + 5) {
                *red += read(data, at) / 255.0 * much;
                *green += read(data, at.saturating_add(1)) / 255.0 * much;
                *blue += read(data, at.saturating_add(2)) / 255.0 * much;
                *noticed += much;
                *many += 1.0;
            }
        }
    }
    let mut spots = Vec::new();
    for [red, green, blue, much, many] in sums.as_chunks::<5>().0 {
        if *many > 0.0 {
            spots.push(spot_of(
                &hex_written([red / much, green / much, blue / much]),
                *many,
                *much,
            ));
        }
    }
    spots
}

/// Whether a pixel is only the way from the one before it to the one after it, as at the soft edge of a shape.
fn is_between(data: &[u8], at: usize, before: usize, after: usize) -> bool {
    let (mut step, mut bend) = (0.0, 0.0);
    for part in 0..3 {
        let [here, from, to] = [at, before, after].map(|place| read(data, place.saturating_add(part)));
        step += (from - to).abs();
        bend += (2.0 * here - from - to).abs();
    }
    step > STEP && bend < step * 0.8
}

fn spot_of(color: &str, many: f64, much: f64) -> Spot {
    let Lch { l, c, h } = lch_of(color);
    let turn = h * PI / 180.0;
    Spot {
        l: l * LIGHT,
        a: c * turn.cos(),
        b: c * turn.sin(),
        many,
        weight: much * (0.03 + c),
    }
}

fn color_of_spot(spot: Spot) -> String {
    color_of(Lch {
        l: spot.l / LIGHT,
        c: reach(&[spot.a, spot.b]),
        h: spot.b.atan2(spot.a) * 180.0 / PI,
    })
}

fn far_of(one: Spot, other: Spot) -> f64 {
    reach(&[one.l - other.l, one.a - other.a, one.b - other.b])
}

/// Which of `all` is nearest to `spot`.
fn nearest_of(spot: Spot, all: &[Spot]) -> usize {
    let (mut nearest, mut least) = (0, f64::INFINITY);
    for (at, other) in all.iter().enumerate() {
        let [light, green_red, blue_yellow] = [spot.l - other.l, spot.a - other.a, spot.b - other.b];
        let far = light * light + green_red * green_red + blue_yellow * blue_yellow;
        if far < least {
            (nearest, least) = (at, far);
        }
    }
    nearest
}

/// What is in the middle of `spots`, as many and as much noticed as all of them.
fn middle_of(spots: &[Spot]) -> Spot {
    let mut middle = Spot {
        l: 0.0,
        a: 0.0,
        b: 0.0,
        many: 0.0,
        weight: 0.0,
    };
    for spot in spots {
        middle.l += spot.l * spot.weight;
        middle.a += spot.a * spot.weight;
        middle.b += spot.b * spot.weight;
        middle.many += spot.many;
        middle.weight += spot.weight;
    }
    let weight = middle.weight;
    Spot {
        l: middle.l / weight,
        a: middle.a / weight,
        b: middle.b / weight,
        ..middle
    }
}

/// How far the colors of a picture are from their middle.
fn spread_of(spots: &[Spot]) -> f64 {
    let middle = middle_of(spots);
    let all = spots.iter().fold(0.0, |sum, spot| {
        let far = far_of(*spot, middle);
        sum + spot.weight * (far * far)
    });
    (all / middle.weight).sqrt()
}

fn heaviest(spots: &[Spot]) -> Option<Spot> {
    let heavier = |best: Spot, spot: Spot| if spot.weight > best.weight { spot } else { best };
    spots.iter().copied().reduce(heavier)
}

/// The spots in groups of those that are near to one another. Even a small color far from all others has a group.
fn grouped(spots: &[Spot]) -> Vec<Vec<Spot>> {
    let Some(first) = heaviest(spots) else {
        return Vec::new();
    };
    let mut middles = vec![first];
    let mut far: Vec<f64> = spots.iter().map(|spot| far_of(*spot, first)).collect();
    while middles.len() < GROUPS {
        let worth = far.iter().zip(spots).map(|(far, spot)| far * far * spot.weight.sqrt());
        let worth: Vec<f64> = worth.collect();
        let next = greatest(&worth);
        let (Some(much), Some(new)) = (worth.get(next), spots.get(next)) else {
            break;
        };
        if *much == 0.0 {
            break;
        }
        middles.push(*new);
        for (far, spot) in far.iter_mut().zip(spots) {
            *far = smaller(*far, far_of(*spot, *new));
        }
    }
    let mut groups = Vec::new();
    for _ in 0..10 {
        let mut next: Vec<Vec<Spot>> = middles.iter().map(|_| Vec::new()).collect();
        for spot in spots {
            if let Some(group) = next.get_mut(nearest_of(*spot, &middles)) {
                group.push(*spot);
            }
        }
        groups = next.into_iter().filter(|group| !group.is_empty()).collect();
        middles = groups.iter().map(|group| middle_of(group)).collect();
    }
    groups
}

/// The groups, where any two that are nearer than `near` have become one.
fn merged(groups: Vec<Vec<Spot>>, near: f64) -> Vec<Vec<Spot>> {
    let with_middle = |group: Vec<Spot>| {
        let middle = middle_of(&group);
        (group, middle)
    };
    let mut left: Vec<(Vec<Spot>, Spot)> = groups.into_iter().map(with_middle).collect();
    loop {
        let (mut pair, mut least) = (None, near);
        for (one, (_, middle)) in left.iter().enumerate() {
            for (other, (_, beside)) in left.iter().enumerate().skip(one + 1) {
                let far = far_of(*middle, *beside);
                if far < least {
                    (pair, least) = (Some((one, other)), far);
                }
            }
        }
        let Some((first, second)) = pair else {
            return left.into_iter().map(|(group, _)| group).collect();
        };
        let (mut joined, _) = left.remove(second);
        if let Some((group, middle)) = left.get_mut(first) {
            group.append(&mut joined);
            *middle = middle_of(group);
        }
    }
}

/// The color that a group is remembered by: the one it has most of, and not the middle of all.
fn face_of(group: &[Spot]) -> Spot {
    let Spot { many, weight, .. } = middle_of(group);
    let like: Vec<Spot> = match heaviest(group) {
        Some(peak) => group
            .iter()
            .copied()
            .filter(|spot| far_of(*spot, peak) < SAME)
            .collect(),
        None => Vec::new(),
    };
    Spot {
        many,
        weight,
        ..middle_of(&like)
    }
}

/// The largest of `faces`, and then one after another that is strong, stands out and isn't like those before it.
fn remembered(faces: &[Spot], most: usize) -> Vec<Spot> {
    let Spot { many: all, weight, .. } = middle_of(faces);
    let worth = faces.iter().map(|face| {
        let stands = faces
            .iter()
            .fold(0.0, |sum, other| sum + (other.many / all) * far_of(*face, *other));
        (face.weight / weight).powf(0.35) * (0.05 + reach(&[face.a, face.b]) + stands)
    });
    let worth: Vec<f64> = worth.collect();
    let larger = |largest: Spot, face: Spot| if face.many > largest.many { face } else { largest };
    let Some(largest) = faces.iter().copied().reduce(larger) else {
        return Vec::new();
    };
    let mut main = vec![largest];
    while main.len() < most {
        let news = faces.iter().zip(&worth).map(|(face, worth)| {
            if face.weight / weight < TINY {
                return 0.0;
            }
            let nearest = main
                .iter()
                .fold(f64::INFINITY, |least, other| smaller(least, far_of(*face, *other)));
            worth * smaller(1.0, nearest / NEW)
        });
        let news: Vec<f64> = news.collect();
        let next = greatest(&news);
        let (Some(much), Some(face)) = (news.get(next), faces.get(next)) else {
            break;
        };
        if *much == 0.0 {
            break;
        }
        main.push(*face);
    }
    main
}

// ----------------------------------------------------------------------------------------------- What they are for

/// A color of the picture by its light, its strength and its place on the wheel.
#[derive(Debug, Clone, Copy)]
struct Tone {
    l: f64,
    c: f64,
    h: f64,
    share: f64,
}

impl Tone {
    const fn lch(self) -> Lch {
        Lch {
            l: self.l,
            c: self.c,
            h: self.h,
        }
    }
}

/// The picture's colors, by what they are good for.
struct Cast {
    /// All of them, the largest first.
    all: Vec<Tone>,
    /// The largest one, and the next that is large too. Where none is, both are the same.
    ground: Tone,
    other: Tone,
    /// Whether the picture is more dark than light.
    is_dark: bool,
    /// How strong its strongest colors are.
    strength: f64,
}

/// Below this strength, a color is a gray.
const GRAY: f64 = 0.025;

/// A picture without any color of its own.
const NOTHING: (&str, f64) = ("#8a8a8a", 1.0);

fn cast_of(colors: &[Main]) -> Cast {
    let tone_of = |color: &str, share: f64| {
        let Lch { l, c, h } = lch_of(color);
        Tone { l, c, h, share }
    };
    let nothing = tone_of(NOTHING.0, NOTHING.1);
    let mut all: Vec<Tone> = colors.iter().map(|main| tone_of(&main.color, main.share)).collect();
    if all.is_empty() {
        all.push(nothing);
    }
    all.sort_by(|one, other| falling(one.share, other.share));
    let ground = all.first().copied().unwrap_or(nothing);
    let rest = all.get(1..).unwrap_or_default();
    let sum = all.iter().fold(0.0, |sum, tone| sum + tone.share);
    let whole = if sum == 0.0 || sum.is_nan() { 1.0 } else { sum };
    let mut strengths: Vec<f64> = all.iter().map(|tone| tone.c).collect();
    strengths.sort_by(|one, other| falling(*one, *other));
    let strongest = strengths.iter().take(3).fold(0.0, |sum, strength| sum + strength);
    Cast {
        ground,
        other: rest
            .iter()
            .copied()
            .find(|tone| tone.share >= 0.12 * whole)
            .unwrap_or(ground),
        is_dark: all.iter().fold(0.0, |sum, tone| sum + tone.l * tone.share) / whole < 0.52,
        strength: strongest / nearest_f64(strengths.len().min(3)),
        all,
    }
}

fn apart(one: Lch, other: Lch) -> f64 {
    way_round(one.h, other.h).abs()
}

/// Whether a color is a yellow, which is brown or olive once it is dark.
fn is_yellow(tone: Lch) -> bool {
    tone.h > 62.0 && tone.h < 118.0
}

/// Whether a color is an orange or a yellow.
fn is_warm(tone: Lch) -> bool {
    tone.h > 40.0 && tone.h < 118.0
}

/// The two colors that stand out most over light or over dark files: the first for what is written or marked, the
/// second for folders. Where the picture has no other, the second is the first one a little lighter or darker.
fn leaders(cast: &Cast, is_dark: bool) -> [Tone; 2] {
    let ground = cast.ground;
    let worth = |tone: &Tone| {
        let is_other = if ground.c < GRAY {
            0.7
        } else {
            smaller(1.0, apart(tone.lch(), ground.lch()) / 70.0)
        };
        let fits = 1.0 - 0.7 * (tone.l - if is_dark { 0.78 } else { 0.56 }).abs();
        let is_mud = !is_dark && is_yellow(tone.lch());
        let size = 0.6 + 0.4 * smaller(1.0, tone.share * 12.0);
        smaller(0.2, tone.c) * (0.55 + 0.45 * is_other) * fits * size * if is_mud { 0.5 } else { 1.0 }
    };
    let mut sorted: Vec<(f64, Tone)> = cast.all.iter().map(|tone| (worth(tone), *tone)).collect();
    sorted.sort_by(|one, other| falling(one.0, other.0));
    let first = sorted.first().map_or(ground, |(_, tone)| *tone);
    let rest = || sorted.iter().skip(1).map(|(_, tone)| *tone);
    let second = rest()
        .find(|tone| tone.c > 0.035 && apart(first.lch(), tone.lch()) > 30.0)
        .or_else(|| rest().find(|tone| reach(&[tone.l - first.l, tone.c - first.c]) > 0.16))
        .unwrap_or(Tone {
            l: first.l + if is_dark { 0.14 } else { -0.14 },
            ..first
        });
    // A pale color can't be written in on white, but folders can have it.
    if !is_dark && first.l - second.l > 0.15 {
        [second, first]
    } else {
        [first, second]
    }
}

/// `tone` so light and so strong. A yellow that gets darker goes to ochre and not to olive, as with a painter.
fn shaded(tone: Lch, l: f64, c: f64) -> String {
    let strength = if tone.c < GRAY { smaller(tone.c, c) } else { c };
    if !is_yellow(tone) {
        return color_of(Lch {
            l,
            c: strength,
            h: tone.h,
        });
    }
    let down = clamp((0.82 - l) / 0.4, 0.0, 1.0);
    color_of(Lch {
        l,
        c: strength * (1.0 - 0.25 * down),
        h: tone.h + (56.0 - tone.h) * down,
    })
}

/// How strong a color is at the least and at the most that is [`alive`], where nothing else is said.
const ALIVE: [f64; 2] = [0.08, 0.2];

/// `tone` so light, and as strong as it is or a little stronger, as one remembers it.
fn alive(tone: Lch, l: f64, [least, most]: [f64; 2]) -> String {
    shaded(tone, l, clamp(tone.c * 1.25, least, most))
}

/// `tone` so light, and no stronger than `most`.
fn pale(tone: Lch, l: f64, most: f64) -> String {
    shaded(tone, l, smaller(most, tone.c * 1.3))
}

/// The ground from one color to another.
fn way(from: String, to: String, at: f64) -> String {
    text_of(&Fill {
        from,
        to: Some(to),
        at: Some(at),
    })
}

/// The ground from one color down to another. Where the two would have mud between them, the second is nearly gray.
fn ground_of(one: Lch, other: Lch, light: impl Fn(f64) -> f64, most: f64) -> String {
    let is_friend = apart(one, other) < 110.0 || smaller(one.c, other.c) < GRAY;
    let from = pale(one, light(one.l), most);
    let to = pale(other, light(other.l), if is_friend { most } else { most * 0.4 });
    if distance(&from, &to) < 0.02 {
        return from;
    }
    way(from, to, 180.0)
}

/// The place on the wheel of each sign.
const HUES: [(&str, f64); 8] = [
    ("red", 25.0),
    ("orange", 52.0),
    ("yellow", 88.0),
    ("green", 150.0),
    ("teal", 190.0),
    ("blue", 258.0),
    ("purple", 300.0),
    ("pink", 350.0),
];

/// How light and how strong signs are, and how far each goes to the color of the picture that is nearest to it.
type Inks = [f64; 3];

fn signs_of(cast: &Cast, sheet: &str, [l, c, pull]: Inks) -> Palette {
    let strong: Vec<Lch> = cast
        .all
        .iter()
        .filter(|tone| tone.c > 0.05)
        .map(|tone| tone.lch())
        .collect();
    let mut signs = Palette::new();
    for name in SIGNS {
        let place = HUES
            .iter()
            .find(|(sign, _)| *sign == name)
            .map_or(f64::NAN, |(_, place)| *place);
        let own = Lch {
            l: if name == "yellow" { l + 0.04 } else { l },
            c,
            h: place,
        };
        let near = strong
            .iter()
            .filter(|tone| apart(own, **tone) < 26.0)
            .min_by(|one, other| apart(own, **one).total_cmp(&apart(own, **other)));
        let color = color_of(Lch {
            l: own.l,
            c: if near.is_some() { c * 1.15 } else { c },
            h: near.map_or(own.h, |near| own.h + way_round(own.h, near.h) * pull),
        });
        signs.set(name, readable(&color, &[sheet], 3.1));
    }
    signs
}

/// What a way to see a picture says about one side. The rest is worked out from it.
#[derive(Default)]
struct Wanted {
    window: String,
    sidebar: Option<String>,
    sheet: String,
    panel: Option<String>,
    text: Option<String>,
    accent: String,
    /// Where the accent goes to.
    second: Option<String>,
    folder: String,
    inks: Option<Inks>,
    /// Whatever else it has a color for.
    more: Palette,
}

/// All colors of a side. What is read is as light or as dark as it has to be for that.
fn side_of(cast: &Cast, is_dark: bool, wanted: Wanted) -> Palette {
    let Wanted {
        window,
        sidebar,
        sheet,
        panel,
        text,
        accent,
        second,
        folder,
        inks,
        more,
    } = wanted;
    let sidebar = sidebar.filter(|sidebar| !sidebar.is_empty());
    let panel = panel.unwrap_or_else(|| {
        changed(&sheet, |lch| Lch {
            l: if is_dark {
                lch.l + 0.045
            } else {
                smaller(1.0, lch.l + 0.015)
            },
            ..lch
        })
    });
    // A dark window or sidebar beside light files has light words, which Glint sees to.
    let beside = colors_of(&window).into_iter().chain(sidebar.clone());
    let mut grounds = vec![sheet.clone(), panel.clone()];
    grounds.extend(beside.filter(|color| is_dark_color(color) == is_dark));
    let place = lch_of(&sheet).h;
    let ink = text.unwrap_or_else(|| {
        let (light, strength) = if is_dark { (0.955, 0.014) } else { (0.25, 0.04) };
        color_of(Lch {
            l: light,
            c: strength,
            h: place,
        })
    });
    let text = readable(&ink, &grounds, 7.0);
    let first = readable(&accent, &grounds, 4.5);
    let least = if cast.strength < GRAY { 0.03 } else { 0.08 };
    let usual = || {
        let light = if is_dark { 0.77 } else { 0.58 };
        [light, clamp(cast.strength * 1.1, least, 0.15), 0.5]
    };
    let inks = inks.unwrap_or_else(usual);
    let quiet = readable(&mixed(&text, &sheet, 0.36), &grounds, 4.6);
    let accent = match second.filter(|second| !second.is_empty()) {
        Some(second) => way(first, readable(&second, &grounds, 3.0), 90.0),
        None => first,
    };
    let folder = readable(&folder, &[sheet.as_str()], if is_dark { 3.0 } else { 1.7 });
    let signs = signs_of(cast, &sheet, inks);
    let mut side = Palette::new()
        .with("window", window)
        .with("sheet", sheet)
        .with("panel", panel)
        .with("text", text)
        .with("quiet", quiet)
        .with("accent", accent)
        .with("folder", folder)
        .merged(&signs);
    if let Some(sidebar) = sidebar {
        side.set("sidebar", sidebar);
    }
    side.merged(&more)
}

/// The color nearest to `color` that either black or white words can be read on.
fn under_words(color: &str) -> String {
    let [bright, dark] = ["#0e0e0e", "#f6f6f6"].map(|ink| readable(color, &[ink], 4.6));
    if distance(color, &bright) < distance(color, &dark) {
        bright
    } else {
        dark
    }
}

/// How strong folders are at the most, where nothing else is said.
const FOLDER: f64 = 0.16;

/// What folders look like in these colors: gold rather than brown, and in the strong color rather than gray.
fn folder_of([first, second]: [Tone; 2], is_dark: bool, most: f64) -> String {
    let tone = if second.c < GRAY { first } else { second }.lch();
    let l = if is_dark {
        0.8
    } else if is_warm(tone) {
        0.77
    } else {
        0.66
    };
    alive(tone, l, [0.09, most])
}

// -------------------------------------------------------------------------------------------- The ways to see them

/// The scene that the picture's colors could be from. One in black and white has none.
fn scene_of(cast: &Cast) -> Option<&'static str> {
    let Cast { all, ground, .. } = cast;
    if cast.strength < 0.01 {
        return None;
    }
    // The part of the picture that is between two places on the wheel.
    let part = |from: f64, to: f64| {
        let there = all
            .iter()
            .filter(|tone| tone.c > 0.03 && turned(tone.h - from) < turned(to - from));
        there.fold(0.0, |sum, tone| sum + tone.share)
    };
    let [green, blue, warm, violet] = [
        part(110.0, 180.0),
        part(195.0, 285.0),
        part(25.0, 110.0),
        part(285.0, 320.0),
    ];
    let flat: Vec<Lch> = all
        .iter()
        .filter(|tone| tone.c > 0.12 && tone.share > 0.05)
        .map(|tone| tone.lch())
        .collect();
    if flat
        .iter()
        .any(|one| flat.iter().filter(|other| apart(*one, **other) > 55.0).count() > 1)
    {
        return Some("shapes");
    }
    if cast.is_dark {
        if ground.c > 0.02 && blue > 0.25 && warm > 0.004 {
            return Some("city");
        }
        if green > 0.25 {
            return Some("forest");
        }
        if violet > 0.3 {
            return Some("planets");
        }
        return Some(if warm > 0.3 { "dunes" } else { "peaks" });
    }
    if green > 0.12 {
        return Some(if blue > 0.1 { "meadow" } else { "forest" });
    }
    if warm > 0.35 {
        return Some("dunes");
    }
    Some(if blue > 0.3 { "sea" } else { "peaks" })
}

/// What there is to see by night, up to a place on the wheel.
const NIGHTS: [(f64, &str); 7] = [
    (30.0, "rooftops"),
    (110.0, "city"),
    (170.0, "forest"),
    (225.0, "peaks"),
    (280.0, "sea"),
    (335.0, "planets"),
    (360.0, "rooftops"),
];

/// What is written as an object of JSON.
fn map_of(value: Json) -> Map<String, Json> {
    match value {
        Json::Object(map) => map,
        _ => Map::new(),
    }
}

fn true_style(cast: &Cast, is_dark: bool) -> Map<String, Json> {
    let scene = scene_of(cast);
    js::object([
        ("glowFrom", Some(json!("own"))),
        ("glowShape", Some(json!(if is_dark { "horizon" } else { "lamp" }))),
        ("glowStrength", Some(json!(if is_dark { 70 } else { 40 }))),
        ("scene", scene.map(Json::from)),
        ("sceneStrength", scene.map(|_| json!(90))),
        ("seeThrough", Some(json!(if is_dark { 70 } else { 25 }))),
        ("corners", Some(json!("round"))),
    ])
}

fn true_side(cast: &Cast, is_dark: bool) -> Wanted {
    let pair = leaders(cast, is_dark);
    let [accent, second] = pair.map(Tone::lch);
    let (ground, other) = (cast.ground.lch(), cast.other.lch());
    if is_dark {
        let glow = way(alive(accent, 0.72, ALIVE), alive(second, 0.72, ALIVE), 90.0);
        return Wanted {
            window: ground_of(ground, other, |l| clamp(l * 0.72, 0.17, 0.33), 0.13),
            sheet: pale(ground, clamp(ground.l * 0.7, 0.19, 0.26), 0.03),
            accent: alive(accent, 0.77, ALIVE),
            folder: folder_of(pair, true, FOLDER),
            more: Palette::new().with("glow", glow),
            ..Wanted::default()
        };
    }
    let palest = cast
        .all
        .iter()
        .find(|tone| tone.l > 0.75)
        .map_or(ground, |tone| tone.lch());
    // An orange isn't one any more in a dark window, but brown.
    let deeps = cast.all.iter().map(|tone| (tone.lch(), tone.share));
    let deeps = deeps.filter(|(tone, share)| *share > 0.06 && tone.l < if is_warm(*tone) { 0.6 } else { 0.7 });
    let deeps: Vec<Lch> = deeps.map(|(tone, _)| tone).collect();
    let yellows = deeps.iter().filter(|tone| is_yellow(**tone));
    let mut sorted = deeps.iter().filter(|tone| !is_yellow(**tone)).chain(yellows);
    let window = match sorted.next() {
        Some(deep) => {
            let deeper = sorted.next().unwrap_or(deep);
            ground_of(*deep, *deeper, |l| clamp(l, 0.24, 0.39), 0.13)
        }
        None => ground_of(ground, other, |l| clamp(l, 0.82, 0.95), 0.11),
    };
    Wanted {
        window,
        sheet: pale(palest, 0.975, 0.018),
        accent: alive(accent, 0.54, ALIVE),
        folder: folder_of(pair, false, FOLDER),
        more: Palette::new().with("glow", pale(palest, 0.8, 0.14)),
        ..Wanted::default()
    }
}

fn calm_style(_: &Cast, _: bool) -> Map<String, Json> {
    map_of(json!({
        "sheet": "open",
        "seeThrough": 100,
        "glowStrength": 0,
        "pattern": "hills",
        "patternStrength": 45,
        "lines": "none",
        "tones": "muted",
        "strokes": "thin",
        "motion": "slow",
        "density": "roomy",
        "head": "large",
        "headWeight": "thin",
        "headChips": false,
        "headBand": false,
        "address": "plain",
        "barShape": "flat",
    }))
}

fn calm_side(cast: &Cast, is_dark: bool) -> Wanted {
    let [accent, second] = leaders(cast, is_dark).map(Tone::lch);
    let light = if is_dark { 0.235 } else { 0.94 };
    let most = if is_dark { 0.026 } else { 0.024 };
    let window = ground_of(cast.ground.lch(), cast.other.lch(), |_| light, most);
    Wanted {
        sheet: colors_of(&window).into_iter().next().unwrap_or_default(),
        window,
        accent: shaded(accent, if is_dark { 0.8 } else { 0.5 }, smaller(0.075, accent.c)),
        folder: shaded(second, if is_dark { 0.74 } else { 0.72 }, smaller(0.065, second.c)),
        inks: Some([if is_dark { 0.75 } else { 0.58 }, 0.05, 0.7]),
        ..Wanted::default()
    }
}

fn bold_style(_: &Cast, _: bool) -> Map<String, Json> {
    map_of(json!({
        "corners": "square",
        "lines": "bold",
        "depth": "hard",
        "sheet": "islands",
        "seeThrough": 0,
        "glowStrength": 0,
        "icons": "block",
        "marks": "solid",
        "strokes": "thick",
        "motion": "springy",
        "head": "poster",
        "headWeight": "heavy",
        "headCase": "upper",
        "headPicture": false,
        "headChips": false,
        "headBand": false,
        "tabs": "folder",
        "barShape": "strip",
    }))
}

/// How light a block is at the least, where nothing else is said.
const BLOCK: f64 = 0.55;

/// A color of the picture as a block that words stand on.
fn block(tone: Lch, least: f64) -> String {
    if tone.c < GRAY {
        return under_words(&color_of(tone));
    }
    let l = clamp(tone.l, if is_yellow(tone) { 0.75 } else { least }, 0.86);
    let c = clamp(tone.c * 1.35, 0.11, if l > 0.8 { 0.16 } else { 0.23 });
    under_words(&color_of(Lch { l, c, h: tone.h }))
}

fn bold_side(cast: &Cast, is_dark: bool) -> Wanted {
    let [first, second] = leaders(cast, true).map(Tone::lch);
    let ground = cast.ground.lch();
    let is_third = |tone: &Lch| tone.c > 0.05 && apart(*tone, first) > 25.0 && apart(*tone, second) > 25.0;
    let third = cast.all.iter().map(|tone| tone.lch()).find(is_third).unwrap_or(ground);
    let more = [
        ("title", block(first, BLOCK)),
        ("head", block(first, BLOCK)),
        (
            "toolbar",
            if is_dark {
                block(third, BLOCK)
            } else {
                "#111111".to_owned()
            },
        ),
        ("selection", block(second, 0.7)),
        ("line", if is_dark { "#ffffff" } else { "#111111" }.to_owned()),
    ];
    Wanted {
        window: if is_dark {
            pale(ground, 0.12, 0.02)
        } else {
            pale(third, clamp(third.l, 0.8, 0.92), 0.16)
        },
        sidebar: Some(block(second, 0.4)),
        sheet: if is_dark {
            pale(ground, 0.17, 0.02)
        } else {
            pale(ground, 0.985, 0.012)
        },
        panel: (!is_dark).then(|| "#ffffff".to_owned()),
        text: Some(if is_dark { "#ffffff" } else { "#0c0c0c" }.to_owned()),
        accent: shaded(
            first,
            if is_dark { 0.78 } else { 0.5 },
            clamp(first.c * 1.35, 0.11, 0.22),
        ),
        folder: block(second, BLOCK),
        more: more.into_iter().collect(),
        ..Wanted::default()
    }
}

fn night_style(cast: &Cast, _: bool) -> Map<String, Json> {
    let [first, _] = leaders(cast, true);
    let scene = if first.c < GRAY {
        Some("peaks")
    } else {
        NIGHTS
            .iter()
            .find(|(up_to, _)| first.h <= *up_to)
            .map(|(_, scene)| *scene)
    };
    js::object([
        ("glowFrom", Some(json!("own"))),
        ("glowShape", Some(json!("horizon"))),
        ("glowStrength", Some(json!(100))),
        ("seeThrough", Some(json!(100))),
        ("scene", scene.map(Json::from)),
        ("sceneStrength", Some(json!(85))),
        ("weather", Some(json!("stars"))),
        ("weatherStrength", Some(json!(25))),
        ("corners", Some(json!("round"))),
        ("cornerBar", Some(json!("full"))),
        ("depth", Some(json!("deep"))),
        ("icons", Some(json!("neon"))),
        ("head", Some(json!("huge"))),
        ("headChips", Some(json!(false))),
        ("address", Some(json!("pill"))),
    ])
}

fn night_side(cast: &Cast, _: bool) -> Wanted {
    let pair = leaders(cast, true);
    let [accent, second] = pair.map(Tone::lch);
    let ground = cast.ground.lch();
    let glow = way(alive(accent, 0.7, [0.12, 0.24]), alive(second, 0.7, [0.12, 0.24]), 90.0);
    Wanted {
        window: way(pale(ground, 0.14, 0.035), pale(accent, 0.25, 0.09), 180.0),
        sheet: pale(ground, 0.165, 0.025),
        accent: alive(accent, 0.8, [0.12, 0.22]),
        second: Some(alive(second, 0.82, [0.12, 0.2])),
        folder: folder_of(pair, true, 0.2),
        inks: Some([0.8, clamp(cast.strength * 1.3, 0.1, 0.18), 0.6]),
        more: Palette::new().with("glow", glow),
        ..Wanted::default()
    }
}

fn paper_style(_: &Cast, _: bool) -> Map<String, Json> {
    map_of(json!({
        "pattern": "dots",
        "patternStrength": 100,
        "film": "grain",
        "glowStrength": 0,
        "seeThrough": 25,
        "corners": "slight",
        "lines": "clear",
        "depth": "none",
        "rows": "ruled",
        "tiles": "polaroid",
        "marks": "line",
        "tones": "two",
        "strokes": "thin",
        "head": "poster",
        "headWeight": "regular",
        "headPicture": false,
        "headChips": false,
        "headBand": false,
        "address": "line",
        "barShape": "flat",
    }))
}

fn paper_side(cast: &Cast, _: bool) -> Wanted {
    let pair = leaders(cast, false);
    let first = pair[0].lch();
    let darker = |dark: Tone, tone: Tone| if tone.l < dark.l { tone } else { dark };
    let darkest = cast.all.iter().copied().reduce(darker).unwrap_or(cast.ground);
    let paper = color_of(Lch {
        l: 0.9,
        ..cast.ground.lch()
    });
    let window = mixed("#eee6d5", &paper, 0.35);
    let ink = pale(darkest.lch(), 0.27, 0.07);
    let more = [
        ("line", mixed(&window, &ink, 0.28)),
        ("patternColor", alive(first, 0.6, [0.12, 0.19])),
    ];
    Wanted {
        window,
        sheet: "#f8f3e7".to_owned(),
        panel: Some("#fcf9f1".to_owned()),
        text: Some(ink),
        accent: alive(first, 0.52, [0.12, 0.19]),
        folder: folder_of(pair, false, FOLDER),
        inks: Some([0.55, 0.11, 0.6]),
        more: more.into_iter().collect(),
        ..Wanted::default()
    }
}

fn one_style(_: &Cast, _: bool) -> Map<String, Json> {
    map_of(json!({
        "sheet": "open",
        "seeThrough": 100,
        "glowStrength": 0,
        "pattern": "grid",
        "patternStrength": 50,
        "corners": "slight",
        "lines": "clear",
        "depth": "none",
        "icons": "line",
        "tones": "one",
        "marks": "outline",
        "strokes": "thin",
        "head": "huge",
        "headWeight": "thin",
        "headChips": false,
        "headBand": false,
        "address": "line",
        "barShape": "flat",
    }))
}

fn one_side(cast: &Cast, is_dark: bool) -> Wanted {
    let stronger = |best: Tone, tone: Tone| if tone.c > best.c { tone } else { best };
    let strongest = cast.all.iter().copied().reduce(stronger).unwrap_or(cast.ground).lch();
    let at = |l: f64, c: f64| shaded(strongest, l, c);
    let mut more = Palette::new();
    for (nth, name) in SIGNS.into_iter().enumerate() {
        let step = nearest_f64(nth % 4);
        let sign = if is_dark {
            at(0.72 + step * 0.06, 0.15)
        } else {
            at(0.42 + step * 0.05, 0.15)
        };
        more.set(name, sign);
    }
    more.set("line", if is_dark { at(0.5, 0.1) } else { at(0.72, 0.1) });
    Wanted {
        window: if is_dark { at(0.27, 0.11) } else { at(0.93, 0.05) },
        sheet: if is_dark { at(0.27, 0.11) } else { at(0.93, 0.05) },
        text: Some(if is_dark { at(0.96, 0.024) } else { at(0.26, 0.12) }),
        accent: if is_dark { at(0.86, 0.12) } else { at(0.42, 0.2) },
        folder: if is_dark { at(0.82, 0.11) } else { at(0.5, 0.18) },
        more,
        ..Wanted::default()
    }
}

fn soft_style(_: &Cast, _: bool) -> Map<String, Json> {
    map_of(json!({
        "glowFrom": "own",
        "glowShape": "whole",
        "glowStrength": 45,
        "seeThrough": 30,
        "sheet": "card",
        "corners": "full",
        "lines": "none",
        "icons": "glass",
        "tones": "pastel",
        "motion": "springy",
        "head": "large",
        "headBand": false,
        "address": "pill",
    }))
}

fn soft_side(cast: &Cast, is_dark: bool) -> Wanted {
    let [accent, second] = leaders(cast, is_dark).map(Tone::lch);
    let dusk = |color: String| mixed(&color, "#2b2745", 0.45);
    let window = if is_dark {
        way(
            dusk(shaded(accent, 0.31, 0.06)),
            dusk(shaded(second, 0.33, 0.065)),
            150.0,
        )
    } else {
        way(shaded(accent, 0.92, 0.045), shaded(second, 0.93, 0.05), 150.0)
    };
    let glow = way(shaded(accent, 0.8, 0.1), shaded(second, 0.85, 0.1), 90.0);
    Wanted {
        window,
        sheet: if is_dark {
            dusk(shaded(accent, 0.24, 0.02))
        } else {
            shaded(accent, 0.985, 0.008)
        },
        accent: if is_dark {
            shaded(accent, 0.82, 0.09)
        } else {
            shaded(accent, 0.56, 0.13)
        },
        folder: shaded(second, if is_dark { 0.84 } else { 0.8 }, 0.09),
        inks: Some([if is_dark { 0.82 } else { 0.62 }, 0.09, 0.4]),
        more: Palette::new().with("glow", glow),
        ..Wanted::default()
    }
}

fn glass_style(_: &Cast, _: bool) -> Map<String, Json> {
    map_of(json!({
        "glowFrom": "own",
        "glowShape": "corners",
        "glowStrength": 100,
        "seeThrough": 92,
        "sheet": "islands",
        "corners": "full",
        "depth": "deep",
        "icons": "glass",
        "head": "large",
        "headChips": false,
        "headBand": false,
        "address": "pill",
    }))
}

fn glass_side(cast: &Cast, is_dark: bool) -> Wanted {
    let pair = leaders(cast, is_dark);
    let [accent, second] = pair.map(Tone::lch);
    let ground = cast.ground.lch();
    let glow = if is_dark { 0.62 } else { 0.73 };
    Wanted {
        window: if is_dark {
            way(pale(ground, 0.24, 0.07), pale(second, 0.34, 0.12), 135.0)
        } else {
            way(pale(ground, 0.88, 0.08), pale(second, 0.87, 0.11), 135.0)
        },
        sheet: if is_dark {
            pale(ground, 0.23, 0.03)
        } else {
            pale(ground, 0.985, 0.006)
        },
        accent: pale(accent, if is_dark { 0.8 } else { 0.5 }, 0.2),
        folder: folder_of(pair, is_dark, FOLDER),
        more: Palette::new().with("glow", way(pale(accent, glow, 0.2), pale(second, glow, 0.2), 90.0)),
        ..Wanted::default()
    }
}

/// All ways to see a picture as a theme, from the nearest to it to the freest.
pub static READINGS: [Reading; 8] = [
    Reading {
        id: "true",
        label: english!("Faithful"),
        mode: Some(|cast| cast.is_dark),
        beside: &[],
        style: true_style,
        side: true_side,
    },
    Reading {
        id: "calm",
        label: english!("Calm"),
        mode: None,
        beside: &[],
        style: calm_style,
        side: calm_side,
    },
    Reading {
        id: "bold",
        label: english!("Bold"),
        mode: None,
        beside: &[
            ("backdrop", "solid"),
            ("headFont", "Bahnschrift"),
            ("textWeight", "semibold"),
        ],
        style: bold_style,
        side: bold_side,
    },
    Reading {
        id: "night",
        label: english!("At night"),
        mode: Some(|_| true),
        beside: &[],
        style: night_style,
        side: night_side,
    },
    Reading {
        id: "paper",
        label: english!("On paper"),
        mode: Some(|_| false),
        beside: &[("backdrop", "solid"), ("headFont", "Georgia")],
        style: paper_style,
        side: paper_side,
    },
    Reading {
        id: "one",
        label: english!("One color only"),
        mode: None,
        beside: &[],
        style: one_style,
        side: one_side,
    },
    Reading {
        id: "soft",
        label: english!("Soft"),
        mode: None,
        beside: &[("headFont", "Candara")],
        style: soft_style,
        side: soft_side,
    },
    Reading {
        id: "glass",
        label: english!("Behind glass"),
        mode: None,
        beside: &[],
        style: glass_style,
        side: glass_side,
    },
];

impl Reading {
    /// The theme that these colors become, with this name.
    #[must_use]
    pub fn make(&self, colors: &[Main], name: &str) -> Theme {
        let cast = cast_of(colors);
        let is_dark = self.mode.map(|mode| mode(&cast));
        let mut style = Map::new();
        for is in [false, true] {
            if is_dark.is_none_or(|only| only == is) {
                let side = side_of(&cast, is, (self.side)(&cast, is));
                style.insert(side_key(is).to_owned(), Json::Object(side.to_json()));
            }
        }
        for (key, value) in (self.style)(&cast, is_dark.unwrap_or(false)) {
            style.insert(key, value);
        }
        let mut theme = js::object([
            ("glint", Some(json!("theme"))),
            ("version", Some(json!(1))),
            ("name", Some(json!(name))),
            ("mode", is_dark.map(|is_dark| json!(side_key(is_dark)))),
        ]);
        for (key, value) in self.beside {
            theme.insert((*key).to_owned(), json!(value));
        }
        theme.insert("style".to_owned(), Json::Object(style));
        theme
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::chance::{Dice, dice, hash_of};
    use glint_model::num::saturating_i64;

    type Pixel = [i64; 4];

    /// A picture of so many pixels, each as `paint` says.
    fn picture(width: usize, height: usize, mut paint: impl FnMut(usize, usize) -> Pixel) -> Pixels {
        let part = |part: i64| u8::try_from(part.clamp(0, 255)).unwrap_or(u8::MAX);
        let all = (0..width * height).flat_map(|at| paint(at % width, at / width).map(part));
        Pixels {
            width,
            height,
            data: all.collect(),
        }
    }

    const AIR: Pixel = [255, 0, 255, 0];
    const RED: Pixel = [214, 32, 24, 255];

    fn sea() -> Pixels {
        let is_boat = |x: usize, y: usize| (56..64).contains(&x) && (50..54).contains(&y);
        picture(120, 90, |x, y| {
            let down = i64::try_from(y).expect("a row");
            if is_boat(x, y) {
                RED
            } else {
                [150 - down, 156 - down, 160 - down, 255]
            }
        })
    }

    fn poster() -> Pixels {
        picture(120, 90, |x, y| match (x, y) {
            (_, ..20) => AIR,
            (..60, _) => [240, 232, 214, 255],
            (..100, _) => [30, 78, 156, 255],
            _ => RED,
        })
    }

    fn byte(throws: &mut Dice) -> i64 {
        saturating_i64(throws.whole(0.0, 255.0))
    }

    fn noise() -> Pixels {
        let mut throws = dice(3.0);
        picture(120, 90, |_, _| {
            [byte(&mut throws), byte(&mut throws), byte(&mut throws), 255]
        })
    }

    #[test]
    fn a_small_red_boat_on_a_gray_sea_is_one_of_the_colors() {
        let colors = main_colors(&sea(), MOST);
        let boat = colors.iter().find(|main| distance(&main.color, "#d62018") < 0.02);
        assert!(boat.is_some_and(|boat| boat.share < 0.01), "{colors:?}");
        assert!(colors[0].share > 0.2);
    }

    #[test]
    fn a_poster_has_its_own_colors_and_no_others_the_largest_first_and_what_is_see_through_has_none() {
        let colors = main_colors(&poster(), MOST);
        let shares: Vec<String> = colors.iter().map(|main| js::fixed(main.share, 3)).collect();
        assert_eq!(shares, ["0.500", "0.333", "0.167"]);
        for (at, color) in ["#f0e8d6", "#1e4e9c", "#d62018"].into_iter().enumerate() {
            assert!(distance(&colors[at].color, color) < 0.01);
        }
        assert_eq!(main_colors(&picture(120, 90, |_, _| AIR), MOST), []);
    }

    #[test]
    fn the_same_picture_gives_the_same_colors_and_no_more_of_them_than_are_asked_for() {
        let colors = main_colors(&noise(), MOST);
        assert_eq!(main_colors(&noise(), MOST), colors);
        assert!((colors.iter().fold(0.0, |sum, main| sum + main.share) - 1.0).abs() < 1e-9);
        assert_eq!([colors.len(), main_colors(&noise(), 3).len()], [6, 3]);
    }

    /// Up to six colors, some of them grays, black or white.
    fn any_colors(seed: f64) -> Vec<Main> {
        let mut throws = dice(seed);
        let mut colors = Vec::new();
        for _ in 0..throws.place(7) {
            let l = throws.next() * 1.2 - 0.1;
            let c = if throws.does(0.3) { 0.0 } else { throws.next() * 0.3 };
            let h = throws.next() * 360.0;
            colors.push(Main {
                color: color_of(Lch { l, c, h }),
                share: throws.next(),
            });
        }
        colors
    }

    #[test]
    fn each_way_to_see_a_picture_is_a_whole_theme_that_can_be_read_whatever_its_colors_are() {
        for seed in 0..150 {
            let colors = any_colors(f64::from(seed));
            for way in &READINGS {
                let theme = way.make(&colors, "Any");
                assert_eq!(way.make(&colors, "Any"), theme, "{}, seed {seed}", way.id);
                let sides = ["light", "dark"].map(|side| theme["style"].get(side).is_some());
                match theme.get("mode").and_then(Json::as_str) {
                    Some("dark") => assert_eq!(sides, [false, true]),
                    Some("light") => assert_eq!(sides, [true, false]),
                    _ => assert_eq!(sides, [true, true]),
                }
            }
        }
    }

    #[test]
    fn a_picture_that_has_fewer_pixels_than_it_says_has_black_where_they_are_missing() {
        let whole = picture(4, 2, |_, _| [200, 40, 40, 255]);
        let half = Pixels {
            data: whole.data.iter().copied().take(16).collect(),
            ..whole
        };
        let colors = main_colors(&half, MOST);
        assert_eq!(colors.len(), 2);
        assert_eq!((colors[0].share, colors[1].share), (0.5, 0.5));
        assert!(colors.iter().any(|main| main.color == "#000000"));
    }

    /// A picture that the dice make: its size, its kind and its colors, and then each pixel from the top left.
    fn thrown(seed: f64) -> Pixels {
        let mut throws = dice(seed);
        let (width, height) = (throws.place(48) + 1, throws.place(40) + 1);
        let (kind, count) = (throws.place(6), throws.place(6) + 1);
        let colors: Vec<[i64; 3]> = (0..count)
            .map(|_| [byte(&mut throws), byte(&mut throws), byte(&mut throws)])
            .collect();
        let whole = |number: usize| i64::try_from(number).expect("a small number");
        let band = |at: usize, all: usize| colors[at * count / all];
        picture(width, height, |x, y| match kind {
            0 => [byte(&mut throws), byte(&mut throws), byte(&mut throws), 255],
            1 => {
                let [red, green, blue] = band(x, width);
                [red, green, blue, 255]
            }
            2 => {
                // From the first color to the second across, and to the third down.
                let [one, two, three] = [colors[0], colors[1 % count], colors[2 % count]];
                let part = |part: usize| {
                    let across = (one[part] * whole(width - x) + two[part] * whole(x)) / whole(width);
                    (across * whole(height - y) + three[part] * whole(y)) / whole(height)
                };
                [part(0), part(1), part(2), 255]
            }
            3 => {
                let [red, green, blue] = band(y, height).map(|part| part + saturating_i64(throws.whole(-4.0, 4.0)));
                [red, green, blue, 255]
            }
            4 => {
                // Bands with a soft edge from each to the next.
                let far = x * count * 8 / width;
                let (from, to) = (colors[far / 8 % count], colors[(far / 8 + 1) % count]);
                let step = whole((far % 8).saturating_sub(4));
                let part = |part: usize| (from[part] * (4 - step) + to[part] * step) / 4;
                [part(0), part(1), part(2), 255]
            }
            _ => {
                let [red, green, blue] = band(x, width);
                [red, green, blue, throws.one(&[0, 127, 128, 255])]
            }
        })
    }

    fn written(colors: &[Main]) -> String {
        let all = colors.iter().map(|main| {
            let one = [("color", Some(json!(main.color))), ("share", Some(js::num(main.share)))];
            Json::Object(js::object(one))
        });
        js::stringify(&Json::Array(all.collect()))
    }

    fn text_of_theme(way: &Reading, colors: &[Main], name: &str) -> String {
        js::stringify(&Json::Object(way.make(colors, name)))
    }

    /// How long each way's theme of these colors is as a text, and what stands for it.
    fn marks(colors: &[Main], name: &str) -> String {
        let all = READINGS.iter().map(|way| {
            let text = text_of_theme(way, colors, name);
            format!("{} {}", js::length(&text), hash_of(&text))
        });
        all.collect::<Vec<_>>().join(" ")
    }

    fn report(lines: &mut Vec<String>, name: &str, pixels: &Pixels) {
        for most in [6, 3, 1, 0, 12] {
            lines.push(format!("{name} {most} {}", written(&main_colors(pixels, most))));
        }
        lines.push(format!("{name} {}", marks(&main_colors(pixels, MOST), name)));
    }

    /// Lists of colors that a picture could hardly have.
    fn odd_colors() -> Vec<Vec<Main>> {
        let of = |all: &[(&str, f64)]| -> Vec<Main> {
            let all = all.iter().map(|(color, share)| Main {
                color: (*color).to_owned(),
                share: *share,
            });
            all.collect()
        };
        vec![
            Vec::new(),
            of(&[("#8a8a8a", 0.0)]),
            of(&[("#000000", 1.0)]),
            of(&[("#ffffff", 1.0)]),
            of(&[("#ff0000", 0.5), ("#00ff00", 0.5), ("#0000ff", 0.5)]),
            of(&[("#d4b106", 0.7), ("#806000", 0.3)]),
            of(&[("#f5e6a8", 0.2), ("#e0a030", 0.2), ("#402810", 0.6)]),
            of(&[("#102040", 0.0), ("#f0f0f0", 0.0)]),
            of(&[
                ("#e5484d", 0.05),
                ("#f76b15", 0.1),
                ("#f5b400", 0.15),
                ("#30a46c", 0.2),
                ("#0d9b8a", 0.05),
                ("#1c7ed6", 0.1),
                ("#8e4ec6", 0.1),
                ("#e93d82", 0.05),
                ("#a07553", 0.1),
                ("#7c828a", 0.1),
            ]),
        ]
    }

    #[test]
    fn the_colors_of_pictures_and_the_themes_of_them_are_as_the_script_has_them() {
        let gold = include_str!("gold/basey_photo.txt").trim().replace("\r\n", "\n");
        let mut lines = Vec::new();
        report(&mut lines, "sea", &sea());
        report(&mut lines, "poster", &poster());
        report(&mut lines, "noise", &noise());
        report(&mut lines, "air", &picture(120, 90, |_, _| AIR));
        report(&mut lines, "dot", &picture(1, 1, |_, _| [10, 200, 30, 255]));
        // Pictures that have fewer pixels than they say, or none at all.
        let flat = picture(4, 2, |x, _| if x < 2 { [200, 40, 40, 255] } else { [40, 90, 200, 255] });
        for bytes in [16, 31, 29, 5, 0, 30, 26] {
            let short = Pixels {
                data: flat.data.iter().copied().take(bytes).collect(),
                ..flat
            };
            report(&mut lines, &format!("short{bytes}"), &short);
        }
        let none = Pixels {
            data: [].into(),
            width: 0,
            height: 7,
        };
        report(&mut lines, "flat", &none);
        for seed in 0..90 {
            let pixels = thrown(f64::from(seed));
            report(&mut lines, &format!("thrown{seed}"), &pixels);
            if seed < 4 {
                let colors = main_colors(&pixels, MOST);
                lines.extend(READINGS.iter().map(|way| text_of_theme(way, &colors, "Thrown")));
            }
        }
        for seed in 0..150 {
            let colors = any_colors(f64::from(seed));
            lines.push(format!("any{seed} {} {}", written(&colors), marks(&colors, "Any")));
            if (1..4).contains(&seed) {
                lines.extend(READINGS.iter().map(|way| text_of_theme(way, &colors, "Any")));
            }
        }
        for (nth, colors) in odd_colors().iter().enumerate() {
            lines.push(format!("odd{nth} {}", marks(colors, "Odd")));
            lines.extend(READINGS.iter().map(|way| text_of_theme(way, colors, "Odd")));
        }
        let wanted: Vec<&str> = gold.lines().collect();
        for (at, line) in lines.iter().enumerate() {
            assert_eq!(Some(line.as_str()), wanted.get(at).copied(), "line {}", at + 1);
        }
        assert_eq!(lines.len(), wanted.len());
    }
}
