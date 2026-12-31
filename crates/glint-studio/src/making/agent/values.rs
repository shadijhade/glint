//! Whether what an agent writes for an option is something that Glint knows, and where it isn't, what is nearest to it.
//! What is only written in another way is taken as it is meant.

use crate::making::check::text_of;
use crate::making::color::{colors_of, hex_of, is_color, is_fill};
use crate::making::js;
use crate::making::letters::{is_letter, is_space, is_word, trimmed};
use crate::making::options::{Setting, is_before, option, options};
use crate::making::poster::words::parted;
use crate::making::theme::{FILLS, PAPERS, PLAIN};
use glint_model::num::nearest_f64;
use glint_model::style::Fill as Blend;
use serde_json::Value as Json;
use std::sync::LazyLock;

/// What a value is taken as.
#[derive(Debug, Clone, PartialEq)]
pub struct Read {
    /// The value as Glint takes it.
    pub value: Json,
    /// What is a little otherwise than it was said.
    pub note: Option<String>,
}

impl Read {
    /// What is taken as it is meant.
    pub(super) fn of(value: impl Into<Json>) -> Self {
        Self {
            value: value.into(),
            note: None,
        }
    }

    /// What is taken a little otherwise than it was said.
    fn noted(value: impl Into<Json>, note: String) -> Self {
        Self {
            value: value.into(),
            note: Some(note),
        }
    }
}

/// What a value is taken as, or why it isn't.
pub type Reading = Result<Read, String>;

/// The signs that a drawing can be named by: `own:moon`.
pub const OWN: &str = "own:";

/// What an option that stands beside a theme's style can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beside {
    /// One of these words.
    Of(&'static [&'static str]),
    /// The name of a font.
    Font,
    /// Yes or no.
    Flag,
}

/// The options that stand beside a theme's style, and what each can be. The last is one that the studio's script didn't
/// have.
static BESIDE: [(&str, Beside); 7] = [
    ("backdrop", Beside::Of(&["mica", "solid"])),
    ("font", Beside::Font),
    ("headFont", Beside::Font),
    ("codeFont", Beside::Font),
    ("textWeight", Beside::Of(&["regular", "semibold", "bold"])),
    ("stripes", Beside::Flag),
    ("numberFont", Beside::Font),
];

/// The options that stand beside a theme's style, and what each can be.
#[must_use]
pub fn all_beside() -> &'static [(&'static str, Beside)] {
    match BESIDE.split_last() {
        Some((_, first)) if is_before() => first,
        _ => &BESIDE,
    }
}

/// What the option `key` beside a theme's style can be, if there is one.
#[must_use]
pub fn beside(key: &str) -> Option<Beside> {
    all_beside().iter().find(|(name, _)| *name == key).map(|(_, of)| *of)
}

/// What the toolbar can be without.
pub const BAR_PARTS: [&str; 7] = ["new", "paste", "tools", "views", "disk", "palette", "switches"];

/// The colors of a side.
pub static COLORS: LazyLock<Vec<&'static str>> = LazyLock::new(|| [&FILLS[..], &PLAIN].concat());

/// The options that a side can have for itself alone.
#[must_use]
pub fn of_sides() -> Vec<&'static str> {
    let sided = options().iter().filter(|(_, option)| option.has_sides);
    sided.map(|(key, _)| *key).collect()
}

/// The longest name of a font, and the longest words that are drawn.
const LONGEST_FONT: usize = 64;
const LONGEST_WORDS: usize = 40;

/// How many letters have to be changed to come from one word to another.
fn apart(one: &str, other: &str) -> usize {
    let mut row: Vec<usize> = (0..=other.len()).collect();
    for (at, letter) in one.bytes().enumerate() {
        let mut next = vec![at + 1];
        for (to, wanted) in other.bytes().enumerate() {
            let changed = row[to] + usize::from(letter != wanted);
            next.push((next[to] + 1).min(row[to + 1] + 1).min(changed));
        }
        row = next;
    }
    row[other.len()]
}

/// Two words as they are compared: only their letters and digits, in small ones.
fn bare(word: &str) -> String {
    let small = word.to_lowercase();
    small.chars().filter(char::is_ascii_alphanumeric).collect()
}

/// The one of `all` that is most like `word`, if one is.
#[must_use]
pub fn nearest<'one, One: AsRef<str>>(word: &str, all: &'one [One]) -> Option<&'one str> {
    let said = bare(word);
    let far_of = |one: &str| {
        let other = bare(one);
        let is_in = said.len() > 2 && other.len() > 2 && (said.contains(&other) || other.contains(&said));
        if said == other {
            0.0
        } else if is_in {
            0.2
        } else {
            nearest_f64(apart(&said, &other)) / nearest_f64(said.len().max(other.len()).max(1))
        }
    };
    let ways = all.iter().map(|one| (one.as_ref(), far_of(one.as_ref())));
    let best = ways.min_by(|(_, one), (_, other)| one.total_cmp(other));
    best.filter(|(_, far)| *far <= 0.5).map(|(one, _)| one)
}

/// A value as an answer names it.
pub(super) fn quoted(value: &Json) -> String {
    let text = js::stringify(value);
    if js::length(&text) > 60 {
        format!("{}…", js::first(&text, 57))
    } else {
        text
    }
}

/// One of a few words.
pub(super) fn one_of(value: &Json, of: &[&str]) -> Reading {
    let said = text_of(value);
    if of.contains(&said.as_str()) {
        return Ok(Read::of(value.clone()));
    }
    let near = nearest(&said, of);
    if let Some(near) = near.filter(|near| bare(near) == bare(&said)) {
        return Ok(Read::of(near));
    }
    let near = near.map_or_else(String::new, |near| format!(". The nearest is \"{near}\""));
    Err(format!("{} isn't one of {}{near}", quoted(value), of.join(", ")))
}

/// Yes or no.
pub(super) fn flag(value: &Json) -> Reading {
    match value {
        Json::Bool(_) => Ok(Read::of(value.clone())),
        Json::String(text) if text == "true" || text == "false" => Ok(Read::of(text == "true")),
        _ => Err(format!("{} is neither true nor false", quoted(value))),
    }
}

/// A whole number that goes from `least` to `most`.
pub(super) fn whole(value: &Json, least: f64, most: f64) -> Reading {
    let number = match value {
        Json::String(text) if !trimmed(text).is_empty() => js::number(text),
        _ => value.as_f64().unwrap_or(f64::NAN),
    };
    let goes = format!("from {} to {}", js::text(least), js::text(most));
    if number.is_nan() {
        return Err(format!("{} is no number {goes}", quoted(value)));
    }
    let held = js::round(number.clamp(least, most));
    if (held - number).abs() > 0.0 {
        let note = format!("it goes {goes}, so it is {}", js::text(held));
        return Ok(Read::noted(js::num(held), note));
    }
    Ok(Read::of(js::num(held)))
}

fn level(value: &Json) -> Reading {
    whole(value, 0.0, 100.0)
}

/// The digits at the beginning of `text`, of which there are one to three, as a part of a color, and what is after them.
fn part_in(text: &str) -> Option<(f64, &str)> {
    let long = text.bytes().take(3).take_while(u8::is_ascii_digit).count();
    let (digits, rest) = text.split_at(long);
    (long > 0).then(|| (js::number(digits) / 255.0, rest))
}

/// The three parts of a color that is written as `rgb(1, 2, 3)`.
fn parts_in(said: &str) -> Option<[f64; 3]> {
    let is_between = |letter: char| is_space(letter) || letter == ',';
    let after = |text: &str| {
        let next = text.trim_start_matches(is_between);
        (next.len() < text.len()).then(|| next.to_owned())
    };
    let rest = said.strip_prefix("rgb")?;
    let rest = rest.strip_prefix('a').unwrap_or(rest).strip_prefix('(')?;
    let (red, rest) = part_in(rest.trim_start_matches(is_space))?;
    let rest = after(rest)?;
    let (green, rest) = part_in(&rest)?;
    let rest = after(rest)?;
    let (blue, rest) = part_in(&rest)?;
    (!rest.starts_with(is_word)).then_some([red, green, blue])
}

/// One color, however it is written that Glint doesn't read: `#abc`, `#aabbccff`, `rgb(1, 2, 3)`.
fn color_of(value: &str) -> Option<String> {
    let said = trimmed(value).to_lowercase();
    if is_color(&said) {
        return Some(said);
    }
    let digits = said
        .strip_prefix('#')
        .filter(|digits| digits.bytes().all(|digit| digit.is_ascii_hexdigit()));
    match digits.map(|digits| (digits, digits.len())) {
        Some((digits, 3 | 4)) => {
            let twice = digits.chars().take(3).flat_map(|digit| [digit, digit]);
            return Some(format!("#{}", twice.collect::<String>()));
        }
        Some((_, 8)) => return Some(js::first(&said, 7).to_owned()),
        _ => {}
    }
    match said.as_str() {
        "white" => Some("#ffffff".into()),
        "black" => Some("#000000".into()),
        _ => parts_in(&said).map(hex_of),
    }
}

/// `text` before and after the first `word` that stands in it by itself, between blanks.
fn around<'text>(text: &'text str, word: &str) -> Option<(&'text str, &'text str)> {
    let mut from = 0;
    loop {
        let rest = text.get(from..)?;
        let at = rest.char_indices().map(|(at, _)| at).find(|at| {
            rest.get(*at..*at + word.len())
                .is_some_and(|part| part.eq_ignore_ascii_case(word))
        })?;
        let (before, after) = (text.get(..from + at)?, text.get(from + at + word.len()..)?);
        if before.ends_with(is_space) && after.starts_with(is_space) && !trimmed(before).is_empty() {
            return Some((trimmed(before), trimmed(after)));
        }
        from += at + word.len();
    }
}

/// The way that the end of a ground says: "at 90", "at 90 deg", "at 90°". And what is before that.
fn way_in(text: &str) -> Option<(&str, f64)> {
    let (color, way) = around(text, "at")?;
    let small = way.to_ascii_lowercase();
    let unsaid = small.strip_suffix("deg").or_else(|| small.strip_suffix('°'));
    let digits = trimmed(unsaid.unwrap_or(&small));
    let bare = digits.strip_prefix('-').unwrap_or(digits);
    let is_whole = !bare.is_empty() && bare.bytes().all(|digit| digit.is_ascii_digit());
    is_whole.then(|| (color, js::number(digits)))
}

/// Whether `key` can be more than one color.
fn is_ground(key: &str) -> bool {
    FILLS.contains(&key) || (PAPERS.contains(&key) && !is_before())
}

/// The blend that is written in `said`, as a theme has it.
fn blend_in(said: &str) -> Option<String> {
    let blend = Blend::parse(said)
        .filter(|_| said.contains('(') && !is_before())?
        .text();
    is_fill(&blend).then_some(blend)
}

/// What the color `key` of a side is told to be: one, or for a ground two and the way from one to the other, or a blend
/// of more.
///
/// # Errors
///
/// Why it is no color.
pub fn read_fill(key: &str, value: &Json) -> Reading {
    let wrong = || {
        let two = r##", or "#1b2430 to #402040 at 90" for two"##;
        let more = r#", or "oklch(#1b1030, #7a2060 45%, #ff4d8d) at 135" for more"#;
        let ways = match (is_ground(key), is_before()) {
            (false, _) => String::new(),
            (true, true) => two.to_owned(),
            (true, false) => [two, more].concat(),
        };
        format!(r##"{} is no color. Write it as "#1b2430"{ways}"##, quoted(value))
    };
    let said = value.as_str().ok_or_else(wrong)?;
    if let Some(blend) = blend_in(said) {
        if is_ground(key) {
            return Ok(Read::of(blend));
        }
        let first = colors_of(&blend).into_iter().next().unwrap_or_default();
        let note = format!("it can only be one color, so it is {first}");
        return Ok(Read::noted(first, note));
    }
    let Some((from, rest)) = around(said, "to") else {
        return Ok(Read::of(color_of(said).ok_or_else(wrong)?));
    };
    let (to, way) = way_in(rest).map_or((rest, None), |(to, way)| (to, Some(way)));
    let from = color_of(from).ok_or_else(wrong)?;
    let to = color_of(to).ok_or_else(wrong)?;
    if !is_ground(key) {
        let note = format!("it can only be one color, so it is {from}");
        return Ok(Read::noted(from, note));
    }
    let way = way.map(|way| format!(" at {}", js::text((way % 360.0 + 360.0) % 360.0)));
    Ok(Read::of(format!("{from} to {to}{}", way.unwrap_or_default())))
}

/// A font by its name. Whether it is on the PC nobody can say here.
fn font(value: &Json) -> Reading {
    let Some(said) = value.as_str().filter(|said| !trimmed(said).is_empty()) else {
        return Err(format!("{} is no name of a font", quoted(value)));
    };
    // A list, as style sheets have it: Glint takes the first, and its own where that isn't there.
    let first = trimmed(said.split(',').next().unwrap_or_default());
    let first = first.strip_prefix(['"', '\'']).unwrap_or(first);
    let first = first.strip_suffix(['"', '\'']).unwrap_or(first);
    if js::length(first) > LONGEST_FONT {
        return Err("that name is too long for a font".into());
    }
    if first == said {
        Ok(Read::of(value.clone()))
    } else {
        Ok(Read::noted(first, format!("it is one font, so it is \"{first}\"")))
    }
}

/// Whether `said` is the name of a sign, or of a drawing that comes with Glint.
fn is_sign(said: &str) -> bool {
    let name = said.strip_prefix("art:").unwrap_or(said);
    let mut letters = name.bytes();
    letters.next().is_some_and(|letter| letter.is_ascii_lowercase())
        && letters.all(|letter| letter.is_ascii_lowercase() || letter.is_ascii_digit() || letter == b'-')
}

/// What is drawn at a sticker, or as a mark: a sign, an emoji, words, or a drawing.
///
/// # Errors
///
/// Why there is nothing to draw.
pub fn motif(value: &Json, drawings: &[String]) -> Reading {
    let Some(said) = value.as_str().filter(|said| !trimmed(said).is_empty()) else {
        return Err(format!(
            "{} is nothing to draw. Write \"own:moon\", \"words:Hello\", an emoji or a sign's name",
            quoted(value)
        ));
    };
    if let Some(words) = said.strip_prefix("words:") {
        let count = words.chars().count();
        if count <= LONGEST_WORDS {
            return Ok(Read::of(value.clone()));
        }
        return Err(format!(
            "there are {count} letters in it, and there can be {LONGEST_WORDS}"
        ));
    }
    let is_drawn = |name: &str| drawings.iter().any(|drawing| drawing == name);
    if let Some(name) = said.strip_prefix(OWN) {
        if is_drawn(name) {
            return Ok(Read::of(value.clone()));
        }
        let instead = nearest(name, drawings).map(|near| format!(". The nearest is \"{OWN}{near}\""));
        return Err(format!(
            "there is no drawing \"{name}\" yet: make it with `draw` first{}",
            instead.unwrap_or_default()
        ));
    }
    // Somebody who writes the name alone of a drawing that is there means that.
    if is_drawn(said) {
        return Ok(Read::of(format!("{OWN}{said}")));
    }
    // A sign has a name in small letters, and an emoji has no letters at all.
    if is_sign(said) || !said.contains(|letter| is_letter(letter) || is_space(letter)) {
        return Ok(Read::of(value.clone()));
    }
    Err(format!(
        "{} is no sign. For words, write \"words:{}\"",
        quoted(value),
        js::first(said, 20)
    ))
}

/// The parts of the toolbar that are named in a list, or in a text with blanks and commas between them.
fn bar_parts(value: &Json) -> Reading {
    let parts = if let Json::Array(all) = value {
        all.clone()
    } else {
        let said = text_of(value);
        let parts = parted(&said, |letter| letter == ',' || is_space(letter));
        parts.into_iter().map(Json::from).collect()
    };
    let read = parts.iter().map(|part| Ok(one_of(part, &BAR_PARTS)?.value));
    Ok(Read::of(read.collect::<Result<Vec<Json>, String>>()?))
}

/// What an option is told to be, by its `key` in a theme's style.
fn choice(key: &str, setting: &Setting, value: &Json, drawings: &[String]) -> Reading {
    if setting.is_level {
        return level(value);
    }
    let Some(of) = &setting.of else {
        return flag(value);
    };
    match key {
        "emblem" | "folderSign" => motif(value, drawings),
        "barHides" => bar_parts(value),
        _ => one_of(value, of),
    }
}

/// What the option `key` is told to be. `drawings` are the names of the drawings that the theme has.
///
/// # Errors
///
/// Why it can't be that.
pub fn read(key: &str, value: &Json, drawings: &[String]) -> Reading {
    match (beside(key), option(key)) {
        (Some(Beside::Font), _) => font(value),
        (Some(Beside::Flag), _) => flag(value),
        (Some(Beside::Of(of)), _) => one_of(value, of),
        (None, Some(setting)) => choice(key, setting, value, drawings),
        (None, None) => Err(format!("Glint has no such option as {key}")),
    }
}

#[cfg(test)]
mod tests;
