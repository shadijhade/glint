//! What becomes of a look's own colors when the five on the wheel are moved. Five colors can't say all that a look is:
//! it can have a black bar, a yellow sheet, or signs that are all green. So each of its colors goes along with the one
//! of the five that it is like, by as much as that is moved, and what is like none of them stays as it is.

use crate::making::color::{
    Fill, Lch, color_of, colors_of, contrast, distance, fill_of, lch_of, light, text_of, way_round,
};
use crate::making::harmony::Five;
use crate::making::js::{larger, smaller};
use crate::making::math::{atan2, cos, hypot2, sin};
use crate::making::modes::{of, under_files, whole_of};
use crate::making::palette::{Wish, palette_from, room_for};
use crate::making::record::Record;
use crate::making::theme::{Palette, SIGNS, Seen, Theme, palette_of};
use std::f64::consts::PI;

/// The colors that a look has of its own, and the five that come the nearest to them.
#[derive(Debug, Clone, PartialEq)]
pub struct Own {
    /// The five.
    pub five: Five,
    /// Those that it names.
    pub named: Palette,
    /// All of them.
    seen: Seen,
    /// What the five alone would make.
    made: Seen,
    /// Which of the five the two ends of each go along with, if any.
    leaders: Record<[Option<usize>; 2]>,
    inks: Vec<Ink>,
}

impl Own {
    /// Whether the color `key` goes along with the one of the five at `which`.
    #[must_use]
    pub fn goes_with(&self, key: &str, which: usize) -> bool {
        let leaders = self.leaders.get(key);
        leaders.is_some_and(|leaders| leaders.contains(&Some(which)))
    }
}

/// A color that can be read on some grounds, and how well it is to be read on them.
#[derive(Debug, Clone, PartialEq)]
struct Ink {
    key: &'static str,
    on: Vec<&'static str>,
    least: f64,
}

/// Which of the five the two ends of a color are of by themselves. What isn't here is a ground, and of the first.
const MADE_OF: [(&str, [usize; 2]); 6] = [
    ("accent", [1, 1]),
    ("selection", [1, 1]),
    ("folder", [2, 2]),
    ("glow", [4, 3]),
    ("patternColor", [3, 3]),
    ("weatherColor", [4, 4]),
];
const GROUND: usize = 0;
const ACCENT: usize = 1;
const THIRD: usize = 4;

/// The colors of words, and what those can be on. All else that is read is on what the files lie on, and beside them.
const WORDS: [&str; 2] = ["text", "quiet"];
const GROUNDS: [&str; 9] = [
    "sheet", "panel", "window", "title", "sidebar", "head", "toolbar", "preview", "card",
];
const BESIDE: [&str; 3] = ["sidebar", "preview", "panel"];

/// How well something has to be read, at least and at the most. It is meant to be read where it can be read at least so
/// well, and doesn't have to be read better than so.
const INKS: [(&str, f64, f64); 4] = [
    ("text", 4.5, 4.5),
    ("quiet", 4.5, 4.5),
    ("accent", 3.0, 3.0),
    ("folder", 1.5, 1.5),
];

/// The same for a sign, which is seen as badly as Glint's own yellow on white, and no worse.
const SIGN: (f64, f64) = (1.9, 2.2);

/// What Glint has of its own or works out others from. It is named once it has changed, though the look doesn't name
/// it.
fn is_root(key: &str) -> bool {
    ["window", "sheet", "accent", "folder"].contains(&key) || SIGNS.contains(&key)
}

/// Weaker than this, a color goes along with what it is made of, and weaker than that it has no place on the wheel.
const PALE: f64 = 0.02;
const GRAY: f64 = 0.004;

/// How far on the wheel a color can be from one of the five to go along with it, and from the one that it is made of.
const LIKE: f64 = 28.0;
const RELATED: f64 = 60.0;

/// From this distance on, a sidebar has a color of its own.
const APART: f64 = 0.05;

/// A color that is as near as this to one of the five is that color.
const SAME: f64 = 0.1;

/// In steps of so much lightness, a color is looked for that can be read, and in so many of them.
const STEP: f64 = 0.04;
const STEPS: u32 = 25;

/// `value`, but neither less than 0 nor more than 1.
fn clamp(value: f64) -> f64 {
    smaller(1.0, larger(0.0, value))
}

/// The color at one end of a fill. One that has a single color has it at both.
fn end_of(fill: &str, end: usize) -> String {
    let mut colors = colors_of(fill);
    let at = if end < colors.len() { end } else { 0 };
    colors.swap_remove(at)
}

/// The colors that `theme` has of its own on this side, once it is known which five come the nearest to them.
#[must_use]
pub fn own_of(theme: &Theme, five: &Five, wish: Wish) -> Own {
    let named = palette_of(theme, wish.is_dark);
    let (seen, made) = (whole_of(&named, wish.is_dark), made_by(five, wish));
    let has_sidebar = distance(&end_of(of(&seen, "sidebar"), 0), &end_of(of(&seen, "window"), 0)) > APART;
    let signs = SIGNS.into_iter().filter_map(|name| named.get(name));
    let signs: Vec<Lch> = signs.filter(|sign| !sign.is_empty()).map(|sign| lch_of(sign)).collect();
    // On an old terminal all signs are of one color. Elsewhere a red one stays red.
    let is_like = |sign: &Lch| {
        signs
            .first()
            .is_some_and(|first| way_round(first.h, sign.h).abs() < LIKE)
    };
    let are_one = signs.len() > 3 && signs.iter().all(is_like);
    let leaders_of = |key: &str, fill: &str| {
        let is_sign = SIGNS.contains(&key);
        let made_of = match key {
            _ if is_sign => Some([ACCENT, ACCENT]),
            "sidebar" if has_sidebar => Some([THIRD, THIRD]),
            _ => MADE_OF.iter().find(|(name, _)| *name == key).map(|(_, of)| *of),
        };
        let leader = |end: usize| {
            if is_sign && !are_one {
                return None;
            }
            let ground = lch_of(&end_of(of(&made, key), end));
            let mut all = *five;
            // One that has no color is none that another could go along with.
            if ground.c.partial_cmp(&GRAY).is_none_or(std::cmp::Ordering::is_ge) {
                all[GROUND] = ground;
            }
            let own = made_of.map_or(GROUND, |made_of| made_of[end]);
            leader_of(lch_of(&end_of(fill, end)), own, &all)
        };
        // A part of one color stays that, but for a light that goes to the second color.
        let is_plain = colors_of(fill).len() == 1 && made_of.is_none_or(|[from, to]| from == to);
        if is_plain {
            [leader(0); 2]
        } else {
            [leader(0), leader(1)]
        }
    };
    let leaders = seen.iter().map(|(key, fill)| (key, leaders_of(key, fill))).collect();
    let inks = inks_of(&seen, under_files(theme));
    Own {
        five: *five,
        named,
        seen,
        made,
        leaders,
        inks,
    }
}

/// What can be read in a look that is `seen` so, where the `files` lie on these grounds.
fn inks_of(seen: &Seen, files: &[&'static str]) -> Vec<Ink> {
    let signs = SIGNS.into_iter().map(|name| (name, SIGN.0, SIGN.1));
    let ink = |(key, least, most): (&'static str, f64, f64)| {
        let grounds = if WORDS.contains(&key) {
            GROUNDS.to_vec()
        } else {
            let sheet: &[&str] = if key == "accent" { &["sheet"] } else { &[] };
            [files, &BESIDE, sheet].concat()
        };
        let reads = grounds.into_iter().map(|on| (on, worst(of(seen, key), of(seen, on))));
        let reads: Vec<(&str, f64)> = reads.filter(|(_, how)| *how >= least).collect();
        Ink {
            key,
            on: reads.iter().map(|(on, _)| *on).collect(),
            least: reads.iter().fold(most, |least, (_, how)| smaller(least, *how)),
        }
    };
    INKS.into_iter().chain(signs).map(ink).collect()
}

/// What the five make, but for the blocks that are only there where all is bold: a look has them of its own or not at
/// all.
fn made_by(five: &Five, wish: Wish) -> Seen {
    let mut colors = palette_from(five, wish);
    colors.remove("sidebar");
    colors.remove("head");
    whole_of(&colors, wish.is_dark)
}

/// Which one of the `five` this `color` goes along with, or none. By itself it is made of the one at `of`.
fn leader_of(color: Lch, of: usize, five: &Five) -> Option<usize> {
    // White snow has no color that could go along with one.
    if color.c < GRAY && of == THIRD && five[of].c >= GRAY {
        return None;
    }
    if color.c < PALE {
        return Some(of);
    }
    let ways = five.iter().enumerate().map(|(at, one)| {
        let way = way_round(one.h, color.h).abs();
        if at == of {
            if way < RELATED { way - RELATED } else { f64::INFINITY }
        } else if one.c > PALE && way < LIKE {
            way
        } else {
            f64::INFINITY
        }
    });
    let mut nearest = (None, f64::INFINITY);
    for (at, way) in ways.enumerate() {
        if way < nearest.1 {
            nearest = (Some(at), way);
        }
    }
    nearest.0
}

/// The look's own colors where the five and the wish are as they are `now`. What could be read can still be read, and
/// where nothing has changed they are the same.
#[must_use]
pub fn carried(own: &Own, now: &Five, wish: Wish) -> Palette {
    let made = made_by(now, wish);
    let mut all = Seen::new();
    for (key, fill) in own.seen.iter() {
        let leaders = own.leaders.get(key).copied().unwrap_or_default();
        let end = |end: usize| {
            let color = end_of(fill, end);
            match leaders[end] {
                None => color,
                Some(GROUND) => {
                    let [was, is] = [&own.made, &made].map(|made| lch_of(&end_of(of(made, key), end)));
                    along(&color, was, is, true)
                }
                Some(leader) => along(&color, own.five[leader], now[leader], leader == THIRD),
            }
        };
        let fill = Fill {
            from: end(0),
            to: Some(end(1)),
            at: fill_of(fill).at.or_else(|| fill_of(of(&made, key)).at),
        };
        all.set(key, text_of(&fill));
    }
    // A ground gives way to the words on it. All else that is on it gives way to the ground.
    let (words, others) = own.inks.split_at(1);
    for ink in words {
        for ground in &ink.on {
            let read = read_on(of(&all, ground), &[of(&all, "text")], ink.least);
            all.set(*ground, read);
        }
    }
    for Ink { key, on, least } in others {
        let grounds: Vec<String> = on.iter().flat_map(|ground| colors_of(of(&all, ground))).collect();
        let read = read_on(of(&all, key), &grounds, *least);
        all.set(*key, read);
    }
    let is_changed = |key: &str| of(&all, key) != of(&own.seen, key);
    let is_named = |key: &str| {
        !of(&own.named, key).is_empty() || (is_root(key) && is_changed(key)) || (key == "sheet" && is_changed("window"))
    };
    let named = all.iter().filter(|(key, _)| is_named(key));
    named.map(|(key, fill)| (key, fill.clone())).collect()
}

/// `color` moved as another was moved, from `was` to `is`: turned by as much on the wheel, and as much stronger or
/// paler. One that is only of the same kind doesn't get as much lighter or darker.
fn along(color: &str, was: Lch, is: Lch, is_ground: bool) -> String {
    if was == is {
        return color.to_owned();
    }
    let own = lch_of(color);
    let has_place = was.c >= GRAY;
    let part = if distance(color, &color_of(was)) < SAME {
        1.0
    } else {
        0.3
    };
    let less = if has_place { smaller(1.0, is.c / was.c) } else { 1.0 };
    let more = larger(0.0, is.c - was.c) * if has_place { smaller(1.0, own.c / was.c) } else { 1.0 };
    let turn = if has_place && is.c >= GRAY {
        way_round(was.h, is.h)
    } else {
        0.0
    };
    let [from, to] = [own.h + turn, is.h].map(|h| h * PI / 180.0);
    let a = own.c * less * cos(from) + more * cos(to);
    let b = own.c * less * sin(from) + more * sin(to);
    let mut moved = Lch {
        l: clamp(own.l + (is.l - was.l) * part),
        c: hypot2(a, b),
        h: atan2(b, a) * 180.0 / PI,
    };
    if is_ground {
        moved.l = room_for(moved);
    }
    color_of(moved)
}

/// `fill` with each of its colors as [`readable`] has it.
fn read_on<Ground: AsRef<str>>(fill: &str, others: &[Ground], least: f64) -> String {
    let Fill { from, to, at } = fill_of(fill);
    text_of(&Fill {
        from: readable(&from, others, least),
        to: to.map(|to| readable(&to, others, least)),
        at,
    })
}

/// The color nearest to `color` that can be told from all `others` so well, also where some are light and some dark.
/// Where there is none, it is the best there is.
fn readable<Ground: AsRef<str>>(color: &str, others: &[Ground], least: f64) -> String {
    let lights: Vec<f64> = others.iter().map(|other| light(other.as_ref())).collect();
    let read_as = |color: &str| {
        let own = light(color);
        let reads = lights
            .iter()
            .map(|other| (larger(own, *other) + 0.05) / (smaller(own, *other) + 0.05));
        reads.fold(f64::INFINITY, smaller)
    };
    if read_as(color) >= least {
        return color.to_owned();
    }
    let Lch { l: own, c, h } = lch_of(color);
    let reads = |l: f64| read_as(&color_of(Lch { l, c, h }));
    let steps = (1..=STEPS).map(|step| f64::from(step) * STEP);
    let near = steps.flat_map(|far| [own - far, own + far]);
    let near: Vec<f64> = near.filter(|l| (0.0..=1.0).contains(l)).collect();
    let Some(first) = near.iter().copied().find(|l| reads(*l) >= least) else {
        let best = near
            .into_iter()
            .reduce(|best, l| if reads(l) > reads(best) { l } else { best });
        return best.map_or_else(|| color.to_owned(), |l| color_of(Lch { l, c, h }));
    };
    let mut far = first;
    let mut before = first + if first < own { STEP } else { -STEP };
    for _ in 0..5 {
        let half = f64::midpoint(far, before);
        if reads(half) >= least {
            far = half;
        } else {
            before = half;
        }
    }
    color_of(Lch { l: far, c, h })
}

/// How well one is read on the other where that is hardest.
fn worst(one: &str, other: &str) -> f64 {
    let grounds = colors_of(other);
    let each = colors_of(one).into_iter().flat_map(|color| {
        let on = grounds.iter().map(|ground| contrast(&color, ground));
        on.collect::<Vec<_>>()
    });
    each.fold(f64::INFINITY, smaller)
}
