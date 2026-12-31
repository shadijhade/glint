//! The paint box of the pad: what one can draw in, and what color each of those has in the look that there is.

use super::beside::{WIDE, free_beside, on_drawn, on_picture};
use crate::english;
use crate::making::color::{READ, distance, fill_of, grounds_in, is_dark, middle, mixed, readable};
use crate::making::js::{self, smaller};
use crate::making::pixels::pad::{Ink, Pad};
use crate::making::theme::{Palette, Seen, palette_of};
use crate::pages::work::Work;
use crate::sdk::picture::{Picture, Seen as Shown};
use glint_model::num::{nearest_f64, saturating_usize};

/// What always stands in the paint box, each with what it is called in English. What has a "@" is a color of the look,
/// and changes with it.
const INKS: [(&str, &str); 17] = [
    ("@accent", english!("Accent")),
    ("@red", english!("Red")),
    ("@orange", english!("Orange")),
    ("@yellow", english!("Yellow")),
    ("@green", english!("Green")),
    ("@teal", english!("Teal")),
    ("@blue", english!("Blue")),
    ("@purple", english!("Purple")),
    ("@pink", english!("Pink")),
    ("@second", english!("Second color")),
    ("@text", english!("Text")),
    ("@quiet", english!("Quiet text")),
    ("#1e1a2b", english!("Ink")),
    ("#ffffff", english!("White")),
    ("#c9cbe6", english!("Silver")),
    ("#f6cfa8", english!("Cream")),
    ("#8a5a3c", english!("Brown")),
];

/// What a drawing by chance has its outline and its eyes in.
const OUTLINE: &str = "#1e1a2b";

/// How many stand side by side.
pub const ACROSS: usize = 9;

/// How large the place of one is in the drawing of the paint box, and how much of that is free around it.
const PLACE: f64 = 70.0;
const FREE: f64 = 5.0;

/// Which of the inks in the paint box is the person's own. The others that are on the pad stand behind it.
pub const OWN: usize = INKS.len();

/// Something in the paint box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paint {
    /// The ink.
    pub ink: Ink,
    /// What it is called, in English.
    pub label: &'static str,
}

/// What is in the paint box: what always is, the person's `own` color, what else is on the pad, and what is `chosen`.
#[must_use]
pub fn inks_for(pad: &Pad, own: &str, chosen: &str) -> Vec<Paint> {
    let is_known = |ink: &str| ink == own || INKS.iter().any(|(known, _)| *known == ink);
    let there = pad.cells.iter().flatten().map(String::as_str);
    let there = there.chain(std::iter::once(chosen));
    let mut others: Vec<&str> = there.filter(|ink| !ink.is_empty() && !is_known(ink)).collect();
    others.sort_by(|one, other| js::order(one, other));
    others.dedup();
    let others = others.into_iter().map(|ink| (ink, english!("A color on the pad")));
    let all = INKS
        .into_iter()
        .chain([(own, english!("Your own color"))])
        .chain(others);
    all.map(|(ink, label)| Paint {
        ink: ink.to_owned(),
        label,
    })
    .collect()
}

/// What color Glint gives each ink where the window has the look of `work`.
pub fn ink_colors(work: &Work) -> impl Fn(&str) -> String + Clone + use<> {
    let (theme, seen) = (work.theme(), work.seen());
    colors_in(&palette_of(&theme, work.is_dark()), seen)
}

/// The same for a side of a look with these colors of its `own`, whose colors are all `seen`.
pub(super) fn colors_in(own: &Palette, mut seen: Seen) -> impl Fn(&str) -> String + Clone + use<> {
    let of = |key: &str| seen.get(key).cloned().unwrap_or_default();
    let said = |key: &str| own.get(key).cloned();
    let (accent, glow) = (fill_of(&of("accent")), fill_of(&said("glow").unwrap_or_default()));
    // The highlight is read on all grounds, where the look names one of them or a highlight.
    let is_turned = is_dark(&middle(&of("window"))) != is_dark(&of("sheet"));
    let mut grounds = if is_turned {
        Vec::new()
    } else {
        grounds_in(&of("window"))
    };
    grounds.extend([of("sheet"), of("panel")]);
    let is_own = ["accent", "window", "sheet", "panel", "text", "quiet"]
        .iter()
        .any(|key| said(key).is_some_and(|color| !color.is_empty()));
    let main = if is_own {
        readable(&accent.from, &grounds, READ)
    } else {
        accent.from.clone()
    };
    let second = accent
        .to
        .or(glow.to)
        .or_else(|| said("glow"))
        .unwrap_or_else(|| of("folder"));
    let (text, window) = (of("text"), middle(&of("window")));
    seen.set("accent", main);
    seen.set("second", second);
    move |ink| {
        let Some(name) = ink.strip_prefix('@') else {
            return ink.to_owned();
        };
        let mut parts = name.split('-');
        let role = parts.next().unwrap_or_default();
        let color = middle(seen.get(role).unwrap_or(&text));
        match parts.next().filter(|part| !part.is_empty()) {
            Some(part) => mixed(&window, &color, js::number(part) / 100.0),
            None => color,
        }
    }
}

/// The inks of the look that can be told apart in one drawing, for one by chance.
#[must_use]
pub fn inks_by_chance(colors: impl Fn(&str) -> String) -> Vec<Ink> {
    let mut apart = vec![OUTLINE.to_owned()];
    for (ink, _) in INKS {
        let is_new = || {
            let differs = |other: &Ink| distance(&colors(ink), &colors(other)) > 0.12;
            apart.iter().all(differs)
        };
        if ink.starts_with('@') && is_new() {
            apart.push(ink.to_owned());
        }
    }
    apart
}

fn rows_for(count: usize) -> f64 {
    nearest_f64(count.div_ceil(ACROSS))
}

/// Where an ink stands in the paint box, from 0 to 1, and how far a key goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    /// How far from the left.
    pub across: f64,
    /// How far from the top.
    pub down: f64,
    /// How far a key goes.
    pub step: f64,
}

/// Where the ink with this `number` stands among so many, from 0 to 1.
#[must_use]
pub fn place_of(number: usize, count: usize) -> Spot {
    let (column, row) = (nearest_f64(number % ACROSS), nearest_f64(number / ACROSS));
    let across = nearest_f64(ACROSS);
    Spot {
        across: on_picture((column + 0.5) / across),
        down: (row + 0.5) / rows_for(count),
        step: 1.0 / across,
    }
}

/// The number of the ink among so many that stands at a place, or nearest to it.
#[must_use]
pub fn number_at(across: f64, down: f64, count: usize) -> usize {
    let at = |part: f64, of: f64| smaller(of - 1.0, (part * of).floor());
    let wide = nearest_f64(ACROSS);
    let number = at(down, rows_for(count)) * wide + at(on_drawn(across), wide);
    saturating_usize(smaller(nearest_f64(count) - 1.0, number))
}

/// The number of the ink where the handle goes `from` one. A key moves it by a column, which is less than a row is high.
#[must_use]
#[expect(
    clippy::float_cmp,
    reason = "a key leaves the one as it was, and stops just at the edge"
)]
pub fn number_from(from: usize, across: f64, down: f64, count: usize) -> usize {
    let here = place_of(from, count);
    let steps = (down - here.down).abs() / here.step;
    let is_step = [1.0, 5.0].iter().any(|far| (steps - far).abs() < 1e-6);
    let is_key = across == here.across && (down == 0.0 || down == 1.0 || is_step);
    let next = if down > here.down {
        from.checked_add(ACROSS)
    } else if down < here.down {
        from.checked_sub(ACROSS)
    } else {
        Some(from)
    };
    let next = next.filter(|next| is_key && *next < count);
    next.unwrap_or_else(|| number_at(across, down, count))
}

/// The picture of the paint box. What changes with the look is round in it, and what stays as it is has corners.
#[must_use]
pub fn box_of(inks: &[Paint], colors: impl Fn(&str) -> String) -> Shown {
    Picture::of_bytes(drawn_box(inks, colors).into_bytes()).into()
}

/// The drawing of that.
pub(super) fn drawn_box(inks: &[Paint], colors: impl Fn(&str) -> String) -> String {
    let side = PLACE - 2.0 * FREE;
    let each = inks.iter().enumerate().map(|(number, Paint { ink, .. })| {
        let x = nearest_f64(number % ACROSS) * PLACE + FREE;
        let y = nearest_f64(number / ACROSS) * PLACE + FREE;
        let round = if ink.starts_with('@') { side / 2.0 } else { side / 5.0 };
        let color = colors(ink);
        let line = if is_dark(&color) { "#ffffff" } else { "#000000" };
        let edge = format!(
            r#"<rect x="{x}" y="{y}" width="{side}" height="{side}" rx="{round}" fill="{color}" stroke="{line}" stroke-opacity=".22" stroke-width="2"/>"#
        );
        if number != OWN {
            return edge;
        }
        let (middle, across) = (y + side / 2.0, x + side / 2.0);
        let plus = format!("M{} {middle}h24M{across} {}v24", across - 12.0, middle - 12.0);
        format!(r#"{edge}<path d="{plus}" stroke="{line}" stroke-width="5" stroke-linecap="round"/>"#)
    });
    let each: String = each.collect();
    let beside = nearest_f64(ACROSS) * PLACE;
    let (wide, high) = (beside + free_beside(beside), rows_for(inks.len()) * PLACE);
    let scale = (WIDE + free_beside(WIDE)) / wide;
    let [width, height] = [wide * scale, high * scale].map(js::text);
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {wide} {high}">{each}</svg>"#
    )
}
