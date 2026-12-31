//! The colors in a text that somebody has copied from anywhere: a piece of CSS, a list, or the web address of a
//! palette.

use super::color::{Lch, color_of, distance, hex_of};
use super::js;
use super::letters::{is_space, is_word};
use super::photo::Main;
use glint_model::num::nearest_f64;
use std::collections::HashMap;
use std::f64::consts::PI;

/// How many colors are taken from a text at most.
const MOST: usize = 10;

/// Colors that are nearer than this to each other are one that was written in two ways.
const SAME: f64 = 0.012;

/// Whether the letters from `at` on begin with `word`, in small letters or in capitals.
fn begins(letters: &[char], at: usize, word: &str) -> bool {
    let mut rest = letters.get(at..).unwrap_or_default().iter();
    word.chars()
        .all(|wanted| rest.next().is_some_and(|letter| letter.eq_ignore_ascii_case(&wanted)))
}

/// How many of the letters from `at` on are such, one after another.
fn run(letters: &[char], at: usize, is_such: impl Fn(char) -> bool) -> usize {
    let rest = letters.get(at..).unwrap_or_default();
    rest.iter().take_while(|letter| is_such(**letter)).count()
}

/// Whether the six digits of a color begin at `at`.
fn has_six(letters: &[char], at: usize) -> bool {
    let six = letters.get(at..at.saturating_add(6));
    six.is_some_and(|six| six.iter().all(char::is_ascii_hexdigit))
}

/// The colors in `text`, the first ones first: it is taken for the largest. A color that comes more often counts for
/// more. Digits without a sign before them are colors only where nothing is written as CSS has it.
#[must_use]
pub fn colors_in(text: &str) -> Vec<Main> {
    let letters: Vec<char> = text.chars().collect();
    let written = written_in(&letters);
    let listed = listed_in(&letters);
    let counted = if text.starts_with("GIMP Palette") {
        counted_in(&letters)
    } else {
        Vec::new()
    };
    let is_color = |color: &Option<String>| color.as_deref().is_some_and(|color| !color.is_empty());
    let all = [counted, written, listed]
        .into_iter()
        .find(|one| one.iter().any(is_color));
    let mut places: HashMap<String, usize> = HashMap::new();
    let mut often: Vec<(String, f64)> = Vec::new();
    for color in all
        .unwrap_or_default()
        .into_iter()
        .flatten()
        .filter(|color| !color.is_empty())
    {
        let place = *places.entry(color.clone()).or_insert(often.len());
        match often.get_mut(place) {
            Some((_, times)) => *times += 1.0,
            None => often.push((color, 1.0)),
        }
    }
    let mut others: Vec<(String, f64)> = Vec::new();
    for (color, times) in often {
        if others.len() == MOST {
            break;
        }
        if !others.iter().any(|(one, _)| distance(one, &color) < SAME) {
            others.push((color, times));
        }
    }
    let shares = others
        .iter()
        .enumerate()
        .map(|(nth, (_, times))| times / (nearest_f64(nth) + 2.0));
    let shares: Vec<f64> = shares.collect();
    let whole = shares.iter().fold(0.0, |sum, share| sum + share);
    let colors = others.into_iter().zip(shares).map(|((color, _), share)| Main {
        color,
        share: share / whole,
    });
    colors.collect()
}

/// Colors as CSS writes them: "#2a9d8f", "#fff", or a name with numbers behind it. One that is written so and is no
/// color after all is found as none.
fn written_in(letters: &[char]) -> Vec<Option<String>> {
    let mut found = Vec::new();
    let mut at = 0;
    while at < letters.len() {
        match digits_at(letters, at).or_else(|| named_at(letters, at)) {
            Some((end, colors)) => {
                found.extend(colors);
                at = end;
            }
            None => at += 1,
        }
    }
    found
}

/// The colors in digits behind "#", or behind "%23" as an address has that sign, and where they end. No letter or
/// digit follows them.
fn digits_at(letters: &[char], at: usize) -> Option<(usize, Vec<Option<String>>)> {
    let from = match letters.get(at..)? {
        ['#', ..] => at + 1,
        ['%', '2', '3', ..] => at + 3,
        _ => return None,
    };
    let is_sign = |sign: char| matches!(sign, '-' | ',' | ':');
    let is_end = |at: usize| !letters.get(at).is_some_and(|next| is_word(*next));
    // Six digits for each of several colors, with a sign between them. Where a letter follows the last, it is none
    // of them.
    if has_six(letters, from) {
        let mut ends = Vec::new();
        let mut end = from + 6;
        while letters.get(end).is_some_and(|sign| is_sign(*sign)) && has_six(letters, end + 1) {
            end += 7;
            ends.push(end);
        }
        let end = match ends.as_slice() {
            [.., last] if is_end(*last) => Some(*last),
            [.., before, _] => Some(*before),
            _ => None,
        };
        if let Some(end) = end {
            let colors = letters.get(from..end)?.split(|sign| is_sign(*sign)).map(of_digits);
            return Some((end, colors.collect()));
        }
    }
    // Three to eight digits for one color.
    let many = run(letters, from, |digit| digit.is_ascii_hexdigit());
    let end = from + many;
    ((3..=8).contains(&many) && is_end(end)).then(|| (end, vec![of_digits(letters.get(from..end).unwrap_or_default())]))
}

/// The color that is written as the name of a way of CSS, with numbers in brackets behind it, and where it ends.
fn named_at(letters: &[char], at: usize) -> Option<(usize, Vec<Option<String>>)> {
    let before = at.checked_sub(1).and_then(|before| letters.get(before));
    if before.is_some_and(|before| is_word(*before)) {
        return None;
    }
    let name = ["rgb", "hsl", "oklch"]
        .into_iter()
        .find(|name| begins(letters, at, name))?;
    let mut from = at + name.len();
    if begins(letters, from, "a") {
        from += 1;
    }
    if letters.get(from) != Some(&'(') {
        return None;
    }
    from += 1;
    let end = from + run(letters, from, |letter| !matches!(letter, '(' | ')'));
    if letters.get(end) != Some(&')') {
        return None;
    }
    Some((end + 1, vec![of_numbers(name, letters.get(from..end)?)]))
}

/// Six digits for each color, one behind another, as in "264653-2a9d8f-e9c46a" or "2646532a9d8fe9c46a". No letter
/// or digit is before the first or behind the last.
fn listed_in(letters: &[char]) -> Vec<Option<String>> {
    let is_one = |at: usize| letters.get(at).is_some_and(char::is_ascii_alphanumeric);
    let is_sign = |sign: char| matches!(sign, '-' | ',' | ';' | '_' | '+') || is_space(sign);
    let mut found = Vec::new();
    let mut at = 0;
    while at < letters.len() {
        // Where each of the colors ends that follow one another from here.
        let mut ends = Vec::new();
        let mut next = at;
        if at == 0 || !is_one(at - 1) {
            while has_six(letters, next) {
                ends.push(next + 6);
                next += 6;
                next += run(letters, next, is_sign);
            }
        }
        let Some(last) = ends.iter().rposition(|end| !is_one(*end)) else {
            at += 1;
            continue;
        };
        for end in ends.iter().take(last + 1) {
            let digits: String = letters.get(end - 6..*end).unwrap_or_default().iter().collect();
            found.push(Some(format!("#{}", digits.to_lowercase())));
        }
        at = ends.get(last).copied().unwrap_or(at + 1);
    }
    found
}

/// A color in a palette of GIMP: three numbers from 0 to 255, and its name after them.
fn counted_in(letters: &[char]) -> Vec<Option<String>> {
    let is_line_end = |letter: char| matches!(letter, '\n' | '\r' | '\u{2028}' | '\u{2029}');
    let mut found = Vec::new();
    let mut at = 0;
    while at < letters.len() {
        let is_line = at == 0 || letters.get(at - 1).is_some_and(|before| is_line_end(*before));
        let counted = if is_line { counted_at(letters, at) } else { None };
        match counted {
            Some((end, numbers)) => {
                let numbers: Vec<char> = numbers.join(" ").chars().collect();
                found.push(of_numbers("rgb", &numbers));
                at = end;
            }
            None => at += 1,
        }
    }
    found
}

/// The three numbers of a color that begin a line at `at`, each of up to three digits, and where they end.
fn counted_at(letters: &[char], at: usize) -> Option<(usize, Vec<String>)> {
    let mut from = at + run(letters, at, is_space);
    let mut numbers = Vec::new();
    for nth in 0..3 {
        if nth > 0 {
            let gap = run(letters, from, is_space);
            if gap == 0 {
                return None;
            }
            from += gap;
        }
        let digits = run(letters, from, |digit| digit.is_ascii_digit());
        if !(1..=3).contains(&digits) {
            return None;
        }
        numbers.push(letters.get(from..from + digits)?.iter().collect());
        from += digits;
    }
    let is_over = letters.get(from).is_none_or(|next| is_space(*next));
    is_over.then_some((from, numbers))
}

/// The color of "2a9d8f", or of "fff". What follows says how far it is seen through, and isn't looked at.
fn of_digits(digits: &[char]) -> Option<String> {
    if digits.len() == 5 || digits.len() == 7 {
        return None;
    }
    let six: String = if digits.len() < 6 {
        digits.iter().take(3).flat_map(|digit| [*digit, *digit]).collect()
    } else {
        digits.iter().take(6).collect()
    };
    Some(format!("#{}", six.to_lowercase()))
}

/// A number in the brackets of a color, with what it is a number of.
struct Part {
    number: f64,
    unit: Option<String>,
}

impl Part {
    /// A part of 1, where `whole` is what a number without "%" is a part of.
    fn share(&self, whole: f64) -> f64 {
        let whole = if self.unit.as_deref() == Some("%") {
            100.0
        } else {
            whole
        };
        (self.number / whole).clamp(0.0, 1.0)
    }

    fn turn(&self) -> f64 {
        let each = match self.unit.as_deref() {
            Some("turn") => 360.0,
            Some("rad") => 180.0 / PI,
            _ => 1.0,
        };
        self.number * each
    }
}

/// The numbers in such brackets: "none", or digits with a point among them and a sign before them, and what each is
/// a number of.
fn parts_in(letters: &[char]) -> Vec<Part> {
    let digits = |at: usize| run(letters, at, |digit| digit.is_ascii_digit());
    let mut parts = Vec::new();
    let mut at = 0;
    while at < letters.len() {
        if begins(letters, at, "none") {
            parts.push(Part {
                number: 0.0,
                unit: None,
            });
            at += 4;
            continue;
        }
        let from = if letters.get(at) == Some(&'-') { at + 1 } else { at };
        let is_point = |at: usize| letters.get(at) == Some(&'.');
        let end = match digits(from) {
            0 if is_point(from) && digits(from + 1) > 0 => from + 1 + digits(from + 1),
            0 => {
                at += 1;
                continue;
            }
            whole if is_point(from + whole) => from + whole + 1 + digits(from + whole + 1),
            whole => from + whole,
        };
        let number: String = letters.get(at..end).unwrap_or_default().iter().collect();
        let unit = ["%", "deg", "turn", "rad"]
            .into_iter()
            .find(|unit| begins(letters, end, unit));
        let after = end + unit.map_or(0, str::len);
        parts.push(Part {
            number: js::number(&number),
            unit: unit.map(|_| letters.get(end..after).unwrap_or_default().iter().collect()),
        });
        at = after;
    }
    parts
}

/// "#rrggbb" as [`hex_of`] writes it, but with "NaN" for a part that is no number: what is no color doesn't look
/// like black then.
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

/// The color that these numbers are in one of the ways of CSS.
fn of_numbers(name: &str, numbers: &[char]) -> Option<String> {
    let parts = parts_in(numbers);
    let [first, second, third, ..] = parts.as_slice() else {
        return None;
    };
    Some(match name {
        "rgb" => hex_written([first.share(255.0), second.share(255.0), third.share(255.0)]),
        "hsl" => of_hsl(first.turn(), second.share(100.0), third.share(100.0)),
        // A turn without an end is no place on the wheel, and without a place no part of a color is a number.
        _ if !third.turn().is_finite() => hex_written([f64::NAN; 3]),
        _ => color_of(Lch {
            l: first.share(1.0),
            c: 0.4 * second.share(0.4),
            h: third.turn(),
        }),
    })
}

/// The color of this place on the wheel, so strong and so light, each from 0 to 1.
fn of_hsl(hue: f64, strength: f64, light: f64) -> String {
    let reach = strength * light.min(1.0 - light);
    let part = |nth: f64| {
        let at = (((nth + hue / 30.0) % 12.0) + 12.0) % 12.0;
        light - reach * (at - 3.0).min(9.0 - at).clamp(-1.0, 1.0)
    };
    hex_written([part(0.0), part(8.0), part(4.0)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::chance::{dice, hash_of};
    use serde_json::{Value as Json, json};

    fn colors_of(text: &str) -> Vec<String> {
        colors_in(text).into_iter().map(|main| main.color).collect()
    }

    #[test]
    fn colors_are_found_in_the_address_of_a_palette_and_in_lists() {
        let palette = ["#264653", "#2a9d8f", "#e9c46a"];
        assert_eq!(colors_of("https://coolors.co/264653-2a9d8f-e9c46a"), palette);
        assert_eq!(colors_of("https://colorhunt.co/palette/2646532A9D8FE9C46A"), palette);
        assert_eq!(colors_of("264653, 2a9d8f\n e9c46a"), palette);
    }

    #[test]
    fn colors_are_found_as_css_writes_them() {
        assert_eq!(
            colors_of("a { color: #FFF; fill: #26465380 } b { color: rgb(233 196 106 / 50%) }"),
            ["#ffffff", "#264653", "#e9c46a"]
        );
        assert_eq!(
            colors_of("hsl(0, 100%, 50%) hsl(0.5turn 100% 50%)"),
            ["#ff0000", "#00ffff"]
        );
        assert_eq!(colors_of("oklch(1 0 0) oklch(0% none 40deg)"), ["#ffffff", "#000000"]);
    }

    #[test]
    fn colors_are_found_in_a_palette_of_gimp() {
        let palette =
            "GIMP Palette\nName: Harbor 2026\nColumns: 3\n# 12 of them\n 38  70  83\tDeep\n233 196 106 Sand\n";
        assert_eq!(colors_of(palette), ["#264653", "#e9c46a"]);
    }

    #[test]
    fn a_color_that_comes_often_counts_for_more_and_all_shares_are_one_whole() {
        let colors = colors_in("#264653 #e9c46a #e9c46a #e9c46a");
        let [first, second] = colors.as_slice() else {
            panic!("{colors:?}");
        };
        assert!(second.share > first.share);
        assert!((first.share + second.share - 1.0).abs() < 1e-9);
    }

    #[test]
    fn words_hashes_and_other_numbers_are_no_colors() {
        let texts = [
            "",
            "Nothing here, not even in 2026",
            "#12345",
            "da39a3ee5e6b4b0d3255bfef95601890afd80709",
        ];
        for text in texts {
            assert_eq!(colors_of(text), [""; 0], "{text}");
        }
    }

    fn written(text: &str) -> String {
        let all = colors_in(text).into_iter().map(|main| {
            let one = [("color", Some(json!(main.color))), ("share", Some(js::num(main.share)))];
            Json::Object(js::object(one))
        });
        js::stringify(&Json::Array(all.collect()))
    }

    #[test]
    fn colors_are_found_as_the_script_finds_them() {
        let gold = include_str!("gold/basey_pasted.txt").trim().replace("\r\n", "\n");
        let mut lines = gold.lines();
        let mut texts = 0;
        // Texts that were written for it: each one, and then what is found in it.
        while let Some(line) = lines.next() {
            if line == "by chance" {
                break;
            }
            let text: String = serde_json::from_str(line).expect("a text");
            assert_eq!(Some(written(&text).as_str()), lines.next(), "{line}");
            texts += 1;
        }
        assert!(texts > 150, "{texts}");
        // Texts thrown together of the pieces that come next, a hundred at a time: what stands for all that is
        // found in them.
        let pieces: Vec<String> = serde_json::from_str(lines.next().expect("pieces")).expect("a list of pieces");
        let mut throws = dice(41.0);
        let mut rounds = 0;
        for wanted in lines {
            let mut all = Vec::new();
            for _ in 0..100 {
                let mut text = String::new();
                if throws.does(0.1) {
                    text += "GIMP Palette\n";
                }
                for _ in 0..=throws.place(14) {
                    text += throws.one_of(&pieces).expect("a piece");
                }
                all.push(written(&text));
            }
            assert_eq!(hash_of(&all.join("\n")).to_string(), wanted, "round {rounds}");
            rounds += 1;
        }
        assert_eq!(rounds, 200);
    }
}
