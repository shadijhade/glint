//! Words on a poster. A plugin can't measure letters, so it knows about how wide they are in the fonts of Windows.

use super::look::{filled, n};
use crate::making::js;
use crate::making::letters::{apart, is_capital, is_control, is_format, is_mark, is_picture, is_space};
use glint_model::num::nearest_f64;
use std::fmt::Write as _;

/// How wide the letters from a to z and from A to Z are in most fonts, in hundredths of their size.
const SMALL: [u8; 26] = [
    51, 56, 46, 56, 51, 32, 53, 56, 26, 26, 52, 26, 85, 56, 55, 56, 55, 38, 44, 34, 56, 50, 75, 49, 49, 47,
];
const LARGE: [u8; 26] = [
    66, 61, 63, 69, 58, 54, 69, 72, 30, 41, 64, 54, 85, 72, 73, 59, 73, 64, 54, 57, 70, 63, 93, 61, 59, 58,
];

/// How a font differs from most, where its size is 1.
#[derive(Clone, Copy)]
struct Measure {
    /// How much wider its letters are, and what each has besides. Where all are as wide as each other, that is all.
    times: f64,
    more: f64,
    /// How much air there is before a letter that begins with a stem.
    air: f64,
    /// What each letter has more where the font is heavy, and where it is as black as it can be.
    heavy: f64,
    black: f64,
    /// How high its large letters are.
    high: f64,
}

const fn measure(times: f64, more: f64, air: f64) -> Measure {
    Measure {
        times,
        more,
        air,
        heavy: 0.0,
        black: 0.0,
        high: 0.71,
    }
}

impl Measure {
    /// Where each letter has so much more in all that is heavy.
    const fn heavy(self, more: f64) -> Self {
        Self {
            heavy: more,
            black: more,
            ..self
        }
    }

    /// Where each letter has even more in what is black.
    const fn black(self, more: f64) -> Self {
        Self { black: more, ..self }
    }

    const fn high(self, high: f64) -> Self {
        Self { high, ..self }
    }
}

/// The fonts of Windows that a theme is likely to name. A name that goes on after one of these is taken for it.
const FONTS: [(&str, Measure); 27] = [
    ("Book Antiqua", measure(1.08, -0.01, 0.03).heavy(0.03)),
    ("Comic Sans MS", measure(1.0, 0.05, 0.06).heavy(0.01)),
    ("Franklin Gothic", measure(0.96, 0.0, 0.07).high(0.67)),
    ("Ink Free", measure(0.94, 0.06, 0.02)),
    ("Lucida Sans", measure(1.02, 0.03, 0.09)),
    ("Palatino Linotype", measure(1.08, -0.01, 0.03).heavy(0.03)),
    ("Segoe Print", measure(1.08, 0.04, 0.07)),
    ("Segoe Script", measure(0.94, 0.17, 0.09)),
    ("Segoe UI Variable", measure(1.1, -0.05, 0.08).heavy(0.01).black(0.03)),
    ("Segoe UI", measure(1.06, -0.03, 0.08).heavy(0.02).black(0.06)),
    ("Times New Roman", measure(1.04, -0.02, 0.02).heavy(0.03).high(0.66)),
    ("Trebuchet MS", measure(0.76, 0.11, 0.07).heavy(0.03)),
    ("Arial", measure(1.14, -0.06, 0.07).heavy(0.03).black(0.11)),
    ("Bahnschrift", measure(0.92, 0.04, 0.08)),
    ("Calibri", measure(0.96, -0.02, 0.07).heavy(0.01).high(0.64)),
    ("Cambria", measure(0.9, 0.04, 0.05).heavy(0.03).high(0.67)),
    ("Candara", measure(1.02, -0.03, 0.08).heavy(0.01).high(0.64)),
    ("Cascadia", measure(0.0, 0.58, 0.07)),
    ("Consolas", measure(0.0, 0.55, 0.07).high(0.64)),
    ("Constantia", measure(1.0, 0.01, 0.04).heavy(0.04).high(0.68)),
    ("Corbel", measure(0.98, -0.02, 0.08).heavy(0.02).high(0.65)),
    ("Gabriola", measure(0.72, 0.01, 0.01).high(0.56)),
    ("Georgia", measure(1.08, -0.01, 0.03).heavy(0.08)),
    ("Impact", measure(0.8, 0.06, 0.04).high(0.79)),
    ("Sitka", measure(0.86, 0.01, 0.04).heavy(0.02).black(0.04).high(0.64)),
    ("Tahoma", measure(0.96, 0.01, 0.07).heavy(0.08)),
    ("Verdana", measure(1.06, 0.03, 0.09).heavy(0.07)),
];
/// What any other font is taken for, and one whose letters are all as wide as each other.
const OTHER: Measure = measure(1.06, 0.02, 0.04).heavy(0.03);
const EVEN: Measure = measure(0.0, 0.6, 0.07);

/// The font of Windows, which words have when nobody says another.
const USUAL: &str = "Segoe UI";

/// How heavy words are when nobody says it.
pub const REGULAR: f64 = 400.0;

/// Whether one of `parts` is in the name of a font, in small or in capital letters.
fn has_one(font: &str, parts: &[&str]) -> bool {
    let small = font.to_ascii_lowercase();
    parts.iter().any(|part| small.contains(part))
}

fn measure_of(font: &str) -> Measure {
    let is_it = |name: &str| {
        font.strip_prefix(name)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    };
    let known = FONTS.iter().find(|(name, _)| is_it(name));
    known.map_or_else(
        || {
            if has_one(font, &["mono", "code", "console", "courier"]) {
                EVEN
            } else {
                OTHER
            }
        },
        |(_, measure)| *measure,
    )
}

/// The fonts whose letters hold on to each other.
const JOINED: [&str; 5] = ["script", "print", "gabriola", "hand", "brush"];

/// Whether it is a letter that is written from the right.
fn is_right(letter: char) -> bool {
    matches!(letter, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}')
}

/// Whether it is a letter of China, Japan or Korea, which are as wide as high.
fn is_square(letter: char) -> bool {
    matches!(letter, '\u{2e80}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}')
}

/// How much air there is before `text` where its size is 1. Large words stand under small ones without it.
#[must_use]
pub fn air_before(text: &str, font: Option<&str>) -> f64 {
    if text.contains(is_square) || is_from_right(text) {
        return 0.0;
    }
    let Measure { air, .. } = measure_of(font.unwrap_or(USUAL));
    let begins = |letters: &str| text.starts_with(|first| letters.contains(first));
    if begins("BDEFHIKLMNPRUbhiklmnpru") {
        air
    } else if begins("CGOQSacdegoqs") {
        air.min(0.03)
    } else {
        0.0
    }
}

/// Whether `text` is written from the right.
#[must_use]
pub fn is_from_right(text: &str) -> bool {
    text.contains(is_right)
}

/// About how wide `text` is where its size is 1, in this font, or in that of Windows, and so heavy: [`REGULAR`] when
/// nobody says it.
#[must_use]
pub fn wide_of(text: &str, font: Option<&str>, weight: f64) -> f64 {
    let font = font.unwrap_or(USUAL);
    let Measure {
        times,
        more,
        heavy,
        black,
        ..
    } = measure_of(font);
    let extra = if weight >= 800.0 || font.ends_with(" Black") {
        black
    } else if weight >= 600.0 {
        heavy
    } else {
        0.0
    };
    let each = more + extra;
    text.chars().fold(0.0, |sum, letter| {
        if is_mark(letter) || is_format(letter) {
            sum
        } else if is_picture(letter) {
            // Small pictures are wider than all others.
            sum + 1.38
        } else if letter >= '\u{2e80}' {
            sum + 1.0
        } else {
            sum + (usual_wide(letter) * times + each)
        }
    })
}

/// How wide a letter is in most fonts.
fn usual_wide(letter: char) -> f64 {
    let within = |table: &[u8; 26], first: u8| {
        let at = u8::try_from(letter).ok()?.checked_sub(first)?;
        table.get(usize::from(at)).map(|wide| f64::from(*wide) / 100.0)
    };
    let known = within(&SMALL, b'a').or_else(|| within(&LARGE, b'A'));
    known.unwrap_or_else(|| {
        if is_space(letter) || ".,:;'!|()-".contains(letter) {
            0.27
        } else if is_capital(letter) {
            0.66
        } else {
            0.55
        }
    })
}

/// The widest of `lines`, where their size is 1.
fn widest_of(lines: &[String], font: Option<&str>, weight: f64) -> f64 {
    lines
        .iter()
        .map(|line| wide_of(line, font, weight))
        .fold(f64::NEG_INFINITY, f64::max)
}

/// The words of `text` and what is between them. What is written in square letters can be broken after each.
fn words_of(text: &str, is_squared: bool) -> (Vec<String>, &'static str) {
    if is_squared {
        (text.chars().map(String::from).collect(), "")
    } else {
        (text.split(' ').map(str::to_owned).collect(), " ")
    }
}

/// `text` on so many lines, broken where they are as even as they can be.
fn broken(text: &str, count: usize, font: Option<&str>, weight: f64) -> Vec<String> {
    let (words, between) = words_of(text, text.contains(is_square) && !text.contains(' '));
    if count == 1 || words.len() < count {
        return vec![text.to_owned()];
    }
    let ways = (1..words.len()).map(|at| {
        let (first, rest) = words.split_at(at);
        let mut lines = vec![first.join(between)];
        lines.extend(broken(&rest.join(between), count - 1, font, weight));
        let widest = widest_of(&lines, font, weight);
        (widest, lines)
    });
    let best = ways.reduce(|best, way| if way.0 < best.0 { way } else { best });
    best.map_or_else(|| vec![text.to_owned()], |(_, lines)| lines)
}

/// A text that is as large as there is room for.
#[derive(Debug, Clone, PartialEq)]
pub struct Fitted {
    /// Its lines.
    pub lines: Vec<String>,
    /// How large it is.
    pub size: f64,
    /// How far its first line is under its top.
    pub rise: f64,
    /// How far each line is under the one before it.
    pub step: f64,
    /// How far the last line goes down.
    pub drop: f64,
}

/// How high letters are, and how far they go down where that can't be left out, where their size is 1.
fn height_of(text: &str, font: Option<&str>) -> (f64, f64) {
    let has_pictures = text.contains(is_picture);
    if has_pictures || text.contains(is_square) {
        return (0.86, if has_pictures { 0.18 } else { 0.1 });
    }
    if is_from_right(text) {
        return (0.76, 0.3);
    }
    let Measure { high, .. } = measure_of(font.unwrap_or(USUAL));
    // Where none of them goes up over the others, all are low.
    let is_low = |letter: char| matches!(letter, 'a' | 'c' | 'e' | 'g' | 'm'..='s' | 'u'..='z') || is_space(letter);
    if !text.is_empty() && text.chars().all(is_low) {
        return (high * 0.72, 0.0);
    }
    // A mark over a large letter stands above all others.
    let taken = apart(text);
    let is_marked = taken
        .chars()
        .zip(taken.chars().skip(1))
        .any(|(letter, mark)| is_capital(letter) && matches!(mark, '\u{300}'..='\u{30c}'));
    (high + if is_marked { 0.26 } else { 0.0 }, 0.0)
}

/// What a text has to fit into: how wide and how high that is, how large it is at most, and on how many lines.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame<'font> {
    /// How wide it is.
    pub wide: f64,
    /// How high it is.
    pub high: f64,
    /// How large the text is at most.
    pub most: f64,
    /// On how many lines it can be.
    pub lines: usize,
    /// The font that it is written in, where that isn't the one of Windows.
    pub font: Option<&'font str>,
    /// How heavy it is: [`REGULAR`] when nobody says it.
    pub weight: f64,
}

/// `text` as large as it can be in a frame.
#[must_use]
pub fn fitted(text: &str, frame: Frame) -> Fitted {
    let Frame {
        wide,
        high,
        most,
        lines,
        font,
        weight,
    } = frame;
    let (rise, drop) = height_of(text, font);
    let step = (rise + drop + 0.06).max(0.98);
    let ways = (1..=lines).map(|count| {
        let lines = broken(text, count, font, weight);
        let widest = widest_of(&lines, font, weight);
        let tall = rise + drop + (nearest_f64(lines.len()) - 1.0) * step;
        let size = most.min(wide / widest).min(high / tall);
        Fitted {
            lines,
            size,
            rise: size * rise,
            step: size * step,
            drop: size * drop,
        }
    });
    // On one line more it has to be well worth it.
    let best = ways.reduce(|best, one| if one.size > best.size * 1.18 { one } else { best });
    best.unwrap_or_else(|| Fitted {
        lines: Vec::new(),
        size: 0.0,
        rise: 0.0,
        step: 0.0,
        drop: 0.0,
    })
}

/// The parts of `text` that something is between which `is_between` knows, one or more of it. There is an empty part
/// before what stands at the beginning, and after what stands at the end.
pub(in crate::making) fn parted(text: &str, is_between: impl Fn(char) -> bool) -> Vec<&str> {
    let all: Vec<&str> = text.split(is_between).collect();
    let last = all.len().saturating_sub(1);
    let parts = all.into_iter().enumerate();
    parts
        .filter(|(at, part)| !part.is_empty() || *at == 0 || *at == last)
        .map(|(_, part)| part)
        .collect()
}

/// `text` on as few lines as it can be, none wider than `wide`, and all of them about as long as each other.
#[must_use]
pub fn wrapped(text: &str, size: f64, wide: f64, font: Option<&str>) -> Vec<String> {
    let is_wider = |line: &str, most: f64| wide_of(line, font, REGULAR) * size > most;
    // A word that is wider than a line, such as an address, goes on on the next one.
    let pieces = |word: &str| {
        let mut all = Vec::new();
        let mut last = String::new();
        for letter in word.chars() {
            let is_first = last.is_empty();
            last.push(letter);
            if !is_first && is_wider(&last, wide) {
                last.pop();
                all.push(std::mem::replace(&mut last, letter.to_string()));
            }
        }
        all.push(last);
        all
    };
    let (words, between) = if text.contains(is_square) {
        words_of(text, true)
    } else {
        (parted(text, is_space).into_iter().flat_map(pieces).collect(), " ")
    };
    let within = |most: f64| {
        let mut lines: Vec<String> = Vec::new();
        for word in &words {
            let longer = lines.last().map(|line| format!("{line}{between}{word}"));
            if let Some(longer) = longer.filter(|longer| !is_wider(longer, most)) {
                lines.pop();
                lines.push(longer);
            } else {
                lines.push(word.clone());
            }
        }
        lines
    };
    let mut best = within(wide);
    let mut most = wide * 0.96;
    while most > wide * 0.5 {
        let lines = within(most);
        if lines.len() > best.len() {
            break;
        }
        best = lines;
        most -= wide * 0.04;
    }
    best
}

/// What of some words is at the place that they are written at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum At {
    /// Their left side.
    #[default]
    Left,
    /// Their middle.
    Middle,
    /// Their right side.
    Right,
}

/// How words are written. `Words { color, ..Words::sized(14.0) }` says only what isn't as usual.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Words<'words> {
    /// How large they are.
    pub size: f64,
    /// Their color.
    pub color: &'words str,
    /// What to paint them with, where that isn't one color.
    pub paint: Option<&'words str>,
    /// Their font, where that isn't the one of Windows.
    pub font: Option<&'words str>,
    /// How heavy they are.
    pub weight: f64,
    /// What of the words is at `x`.
    pub at: At,
    /// How much further apart their letters stand than in the font, as a share of how large they are.
    pub spaced: f64,
}

impl Words<'_> {
    /// Words so large, and all else as usual.
    #[must_use]
    pub const fn sized(size: f64) -> Self {
        Self {
            size,
            color: "",
            paint: None,
            font: None,
            weight: REGULAR,
            at: At::Left,
            spaced: 0.0,
        }
    }
}

/// `text` written at `x` on the line `y`.
#[must_use]
pub fn say(text: &str, x: f64, y: f64, words: Words) -> String {
    let Words {
        size,
        color,
        paint,
        font,
        weight,
        at,
        spaced,
    } = words;
    let font = font.unwrap_or_default();
    let is_right = is_from_right(text);
    // The fonts for letters from the right have none that are heavier.
    let heavy = if font.ends_with(" Black") {
        900.0
    } else if is_right {
        weight.min(700.0)
    } else {
        weight
    };
    let is_close = size > 60.0 && !is_right && !text.contains(is_square) && !has_one(font, &JOINED);
    let mut said = format!(r#"font-family="{}" font-size="{}""#, family_of(text, font), n(size));
    if heavy != REGULAR {
        let _ = write!(said, r#" font-weight="{}""#, js::text(heavy));
    }
    match at {
        At::Left => {}
        At::Middle => said.push_str(r#" text-anchor="middle""#),
        At::Right => said.push_str(r#" text-anchor="end""#),
    }
    let spaced = if is_close { spaced - 0.015 } else { spaced };
    if spaced.abs() > 0.0 {
        let _ = write!(said, r#" letter-spacing="{}""#, n(size * spaced));
    }
    let paint = paint.map_or_else(|| filled(color, 1.0), str::to_owned);
    if !paint.is_empty() {
        said.push(' ');
        said.push_str(&paint);
    }
    format!(r#"<text x="{}" y="{}" {said}>{}</text>"#, n(x), n(y), escaped(text))
}

fn escaped(text: &str) -> String {
    let mut all = String::with_capacity(text.len());
    for letter in text.chars() {
        if is_control(letter) {
            all.push(' ');
        } else if matches!(letter, '&' | '<' | '>' | '"') {
            let _ = write!(all, "&#{};", u32::from(letter));
        } else {
            all.push(letter);
        }
    }
    all
}

/// What `text` is written in: first the font that has its letters, and then the theme's.
fn family_of(text: &str, font: &str) -> String {
    let own = own_of(text).unwrap_or(font);
    // Some programs know "Sitka Banner" only as "Sitka".
    let first = match font.rsplit_once(' ') {
        Some((first, last)) if !last.is_empty() && !last.contains(is_space) => first,
        _ => font,
    };
    let mut all: Vec<&str> = Vec::new();
    for name in [own, font, first, USUAL] {
        if !name.is_empty() && !all.contains(&name) {
            all.push(name);
        }
    }
    let quoted = all
        .into_iter()
        .map(|name| format!("'{}'", name.replace(['\'', '"', '\\', '&', '<', '>'], "")));
    let others = ["system-ui", "sans-serif"].map(str::to_owned);
    quoted.chain(others).collect::<Vec<_>>().join(", ")
}

/// The font that has the letters of `text`, where most have none for them.
fn own_of(text: &str) -> Option<&'static str> {
    if text.contains(|letter| matches!(letter, '\u{3040}'..='\u{30ff}')) {
        Some("Yu Gothic UI")
    } else if text.contains(|letter| matches!(letter, '\u{ac00}'..='\u{d7af}')) {
        Some("Malgun Gothic")
    } else if text.contains(is_square) {
        Some("Microsoft YaHei UI")
    } else if is_from_right(text) {
        Some(USUAL)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{compare, print_of, said_in, thrown, words_of};
    use super::*;
    use crate::making::chance::dice;
    use glint_model::num::saturating_usize;
    use serde_json::{Value as Json, json};

    const GOLD: &str = include_str!("../gold/poster_words.txt");

    /// All texts that the script was asked with.
    fn texts() -> Vec<String> {
        let lines = GOLD.lines().filter_map(|line| line.strip_prefix("text\t"));
        let there = lines.map(|line| line.split_once('\t').expect("a text").1);
        there.map(|text| serde_json::from_str(text).expect("a text")).collect()
    }

    fn word(value: &Json) -> &str {
        value.as_str().expect("a word")
    }

    fn joined(all: impl IntoIterator<Item = f64>) -> String {
        all.into_iter().map(js::text).collect::<Vec<_>>().join(" ")
    }

    const FRAMES: [(f64, f64, f64, usize); 4] = [
        (1427.84, 246.0, 320.0, 2),
        (931.2, 430.0, 330.0, 3),
        (200.0, 90.0, 40.0, 4),
        (300.0, 2000.0, 500.0, 1),
    ];

    fn fit(text: &str, asked: &Json) -> Json {
        let all = FRAMES.map(|(wide, high, most, lines)| {
            let frame = Frame {
                wide,
                high,
                most,
                lines,
                font: asked[1].as_str(),
                weight: asked[2].as_f64().unwrap_or(REGULAR),
            };
            let Fitted {
                lines,
                size,
                rise,
                step,
                drop,
            } = fitted(text, frame);
            json!([lines, size, rise, step, drop])
        });
        json!(all)
    }

    fn wrap(text: &str, font: Option<&str>) -> Json {
        let sizes = [(20.0, 332.0), (27.0, 332.0), (33.0, 960.0), (40.0, 60.0), (10.0, 5.0)];
        let all = sizes.map(|(size, wide)| wrapped(text, size, wide, font));
        let [first, second, third, narrow, least] = all;
        let count = |lines: &[String]| json!([lines.len(), print_of(&lines.join("\n"))[1]]);
        json!([first, second, third, count(&narrow), count(&least)])
    }

    fn painted(text: &str) -> Json {
        let first = Words {
            paint: Some(r#"fill="url(#a)""#),
            color: "#123456",
            ..Words::sized(60.01)
        };
        let second = Words {
            paint: Some(""),
            font: Some(USUAL),
            ..Words::sized(60.01)
        };
        let third = Words {
            color: "#000000",
            font: Some("Segoe UI Black"),
            weight: 300.0,
            ..Words::sized(1000.0 / 3.0)
        };
        json!([first, second, third].map(|words| say(text, 0.0, 0.0, words)))
    }

    /// Texts that chance puts together of all kinds of letters: all that is made of them.
    fn thrown_in(fonts: &[&str], bits: &[&str], seed: f64) -> String {
        let mut throws = dice(seed);
        let fonts: Vec<Option<&str>> = std::iter::once(None).chain(fonts.iter().copied().map(Some)).collect();
        let all = (0..12).map(|_| {
            let most = throws.one(&[4.0, 12.0, 40.0]);
            let text = thrown(&mut throws, bits, most);
            let font = throws.one_of(&fonts).copied().flatten();
            let weight = throws.one(&[300.0, 400.0, 600.0, 900.0]);
            let frame = Frame {
                wide: throws.between(50.0, 1500.0),
                high: throws.between(20.0, 500.0),
                most: throws.between(10.0, 400.0),
                lines: saturating_usize(throws.whole(1.0, 3.0)),
                font,
                weight,
            };
            let fitted = fitted(&text, frame);
            let (small, wide) = (throws.between(5.0, 60.0), throws.between(20.0, 900.0));
            let words = Words {
                color: "#123456",
                font,
                weight,
                at: throws.one(&[At::Left, At::Middle, At::Right]),
                ..Words::sized(fitted.size)
            };
            [
                js::text(wide_of(&text, font, weight)),
                js::text(air_before(&text, font)),
                is_from_right(&text).to_string(),
                fitted.lines.join("/"),
                js::text(fitted.size),
                js::text(fitted.rise),
                js::text(fitted.step),
                js::text(fitted.drop),
                wrapped(&text, small, wide, font).join("/"),
                say(&text, small, wide, words),
            ]
            .join("|")
        });
        all.collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn words_are_measured_broken_and_written_as_the_script_does_it() {
        let [letters, fonts, bits] = ["letters", "fonts", "bits"].map(|tag| said_in(GOLD, tag));
        let texts = texts();
        let letters: Vec<String> = word(&letters).chars().map(String::from).collect();
        let text_at = |at: &Json| &texts[usize::try_from(at.as_u64().expect("a place")).expect("a place")];
        let weights = [300.0, 400.0, 500.0, 599.5, 600.0, 700.0, 799.0, 800.0, 900.0];
        compare(GOLD, |tag, asked| match tag {
            "text" => json!(text_at(asked)),
            "letters" => json!(letters.concat()),
            "fonts" => fonts.clone(),
            "bits" => bits.clone(),
            "any" => {
                let seed = asked.as_f64().expect("a seed");
                print_of(&thrown_in(&words_of(&fonts), &words_of(&bits), seed))
            }
            "wide" => {
                let font = Some(word(asked));
                let all = weights.map(|weight| joined(texts.iter().map(|text| wide_of(text, font, weight))));
                json!(all.map(|one| print_of(&one)))
            }
            "air" => letters
                .iter()
                .map(|letter| air_before(letter, asked.as_str()))
                .collect(),
            "each" => letters
                .iter()
                .map(|letter| wide_of(letter, asked.as_str(), 600.0))
                .collect(),
            "usual" => {
                let all = texts.iter().map(|text| {
                    json!([
                        wide_of(text, None, REGULAR),
                        air_before(text, None),
                        is_from_right(text)
                    ])
                });
                all.collect()
            }
            "right" => letters.iter().filter(|letter| is_from_right(letter)).cloned().collect(),
            "fitted" => fit(text_at(&asked[0]), asked),
            "wrapped" => wrap(text_at(&asked[0]), asked[1].as_str()),
            "say" => {
                let words = Words {
                    color: "#123456",
                    font: asked[1].as_str(),
                    ..Words::sized(61.0)
                };
                json!(say(text_at(&asked[0]), 1.005, -2.0, words))
            }
            "said" => {
                let all = [At::Left, At::Middle, At::Right].map(|at| {
                    let words = Words {
                        color: "#123456",
                        weight: asked[1].as_f64().expect("a weight"),
                        at,
                        ..Words::sized(60.0)
                    };
                    say(text_at(&asked[0]), 3.0, 4.0, words)
                });
                json!(all)
            }
            "paint" => painted(text_at(asked)),
            _ => panic!("nothing is known of {tag}"),
        });
    }

    #[test]
    fn a_text_is_parted_as_a_script_parts_it() {
        let parted = |text: &'static str| parted(text, is_space);
        assert_eq!(parted("a  b\t\nc"), ["a", "b", "c"]);
        assert_eq!(parted("  a "), ["", "a", ""]);
        assert_eq!(parted(" "), ["", ""]);
        assert_eq!(parted(""), [""]);
    }
}
