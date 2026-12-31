//! A drawing of a theme as a pad, to go on with it: one that is made of whole cells, whoever wrote it.

use super::pad::{Ink, Pad, SIZES};
use crate::making::js::{self, larger, smaller};
use crate::making::letters::{is_word, trimmed};
use glint_model::num::{nearest_f64, saturating_usize};

/// What a path begins with.
const PATH: &str = "<path ";

/// The side of the square from 0 that `text` begins with in quotes, as it is written.
fn square_at(text: &str) -> Option<&str> {
    let quote = text.chars().next().filter(|quote| matches!(quote, '"' | '\''))?;
    let rest = text.strip_prefix(quote)?.strip_prefix("0 0 ")?;
    let long = rest.find(|digit: char| !digit.is_ascii_digit()).unwrap_or(rest.len());
    let (side, rest) = rest.split_at_checked(long)?;
    let rest = rest.strip_prefix(' ')?.strip_prefix(side)?;
    (!side.is_empty() && rest.starts_with(quote)).then_some(side)
}

/// A drawing of nothing but paths on a square: how many cells there are to a side of it, and each of the paths.
fn paths_in(svg: &str) -> Option<(usize, Vec<&str>)> {
    let (head, mut rest) = svg.strip_prefix("<svg ")?.split_once('>')?;
    // The first square that the head names is the one, whatever else there is.
    let mut frames = head.match_indices("viewBox=");
    let written = frames.find_map(|(at, name)| square_at(head.get(at + name.len()..)?))?;
    let mut paths = Vec::new();
    while rest.starts_with(PATH) {
        let (path, after) = rest.split_once('>')?;
        if !path.strip_prefix(PATH)?.ends_with('/') {
            return None;
        }
        paths.push(rest.get(..=path.len())?);
        rest = after;
    }
    let size = SIZES.into_iter().find(|size| written.parse() == Ok(*size))?;
    (!paths.is_empty() && rest == "</svg>").then_some((size, paths))
}

/// A name with its value in quotes at the beginning of `text`, and what comes after them. No value goes over the end
/// of a line.
fn said_at(text: &str) -> Option<(&str, &str, &str)> {
    let long = text.find(|sign: char| !(is_word(sign) || sign == '-'));
    let (name, rest) = text.split_at_checked(long.unwrap_or(text.len()))?;
    let rest = rest.strip_prefix('=')?;
    let quote = rest.chars().next().filter(|quote| matches!(quote, '"' | '\''))?;
    let (value, rest) = rest.strip_prefix(quote)?.split_once(quote)?;
    let ends_line = |sign: char| matches!(sign, '\n' | '\r' | '\u{2028}' | '\u{2029}');
    (!name.is_empty() && !value.contains(ends_line)).then_some((name, value, rest))
}

/// What a path says of itself: each name with its value. Of a name that comes again, the last value counts.
fn said_in(path: &str) -> Vec<(&str, &str)> {
    let mut said: Vec<(&str, &str)> = Vec::new();
    let mut rest = path;
    while let Some((_, after)) = rest.split_once(' ') {
        rest = after;
        if let Some((name, value, after)) = said_at(after) {
            match said.iter_mut().find(|(known, _)| *known == name) {
                Some((_, known)) => *known = value,
                None => said.push((name, value)),
            }
            rest = after;
        }
    }
    said
}

/// The number that a script reads in `text`, where blanks at the ends don't count.
fn number_in(text: &str) -> f64 {
    const NEXT_LINE: char = '\u{85}';
    let text = trimmed(text);
    // This sign is no blank to a script, so that there is no number where one is left at an end.
    if text.starts_with(NEXT_LINE) || text.ends_with(NEXT_LINE) {
        f64::NAN
    } else {
        js::number(text)
    }
}

/// Whether `text` is what an ink looks like in a drawing.
fn is_ink(text: &str) -> bool {
    if let Some(color) = text.strip_prefix('#') {
        return color.len() == 6 && color.bytes().all(|digit| digit.is_ascii_hexdigit());
    }
    let name = text.strip_prefix('@');
    name.is_some_and(|name| !name.is_empty() && name.bytes().all(|sign| sign.is_ascii_alphanumeric() || sign == b'-'))
}

/// The pad that the drawing `svg` is, or `None` if there is more in it than cells.
#[must_use]
#[expect(
    clippy::float_cmp,
    reason = "what stands for an empty pad says this number, and no other"
)]
pub fn pad_in(svg: &str) -> Option<Pad> {
    let (size, paths) = paths_in(svg)?;
    let mut cells: Vec<Option<Ink>> = vec![None; size * size];
    for path in paths {
        let said = said_in(path);
        let value = |name: &str| said.iter().find(|(known, _)| *known == name).map(|(_, value)| *value);
        let (d, fill) = (value("d").unwrap_or_default(), value("fill").unwrap_or_default());
        // This is what an empty pad has in it.
        if value("fill-opacity").is_some_and(|much| number_in(much) == 0.01) {
            continue;
        }
        let is_plain = said.iter().all(|(name, _)| matches!(*name, "d" | "fill"));
        let is_in = if is_ink(fill) && is_plain {
            cells_in(d, size)
        } else {
            None
        }?;
        for (cell, is_in) in cells.iter_mut().zip(is_in) {
            if is_in {
                *cell = Some(fill.to_owned());
            }
        }
    }
    Some(Pad { size, cells })
}

/// A step of a path along the sides of cells.
enum Step {
    /// A new shape begins at this place.
    To(f64, f64),
    /// A new shape begins so far from here.
    By(f64, f64),
    /// So far to the right.
    Across(f64),
    /// So far down.
    Down(f64),
    /// Back to where the shape began.
    Close,
}

/// The whole number that `text` begins with, and what comes after it.
fn whole_at(text: &str) -> Option<(f64, &str)> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let long = digits
        .find(|digit: char| !digit.is_ascii_digit())
        .unwrap_or(digits.len());
    let (written, rest) = text.split_at_checked(text.len() - digits.len() + long)?;
    (long > 0).then(|| (js::number(written), rest))
}

/// The steps of the path `d`, or `None` if it isn't one along the sides of cells.
fn steps_in(d: &str) -> Option<Vec<Step>> {
    let mut steps = Vec::new();
    let mut rest = d;
    while let Some(letter) = rest.chars().next() {
        let after = rest.strip_prefix(letter)?;
        rest = match letter {
            'M' | 'm' => {
                let (far, after) = whole_at(after)?;
                let (down, after) = whole_at(after.strip_prefix(' ')?)?;
                steps.push(if letter == 'M' {
                    Step::To(far, down)
                } else {
                    Step::By(far, down)
                });
                after
            }
            'h' | 'v' => {
                let (far, after) = whole_at(after)?;
                steps.push(if letter == 'h' {
                    Step::Across(far)
                } else {
                    Step::Down(far)
                });
                after
            }
            'z' => {
                steps.push(Step::Close);
                after
            }
            _ => return None,
        };
    }
    (!steps.is_empty()).then_some(steps)
}

/// Which of the cells the path `d` goes round, or `None` if it isn't one along their sides.
#[expect(
    clippy::float_cmp,
    reason = "a shape ends on the line that it began on, and not near it"
)]
fn cells_in(d: &str, size: usize) -> Option<Vec<bool>> {
    let steps = steps_in(d)?;
    let wide = nearest_f64(size);
    let mut rounds = vec![0_i32; size * size];
    let (mut x, mut y, mut start_x, mut start_y) = (0.0, 0.0, 0.0, 0.0);
    // A side that goes down leads round all that is to the right of it, and one that goes up leads back.
    let mut goes_to = |x: f64, y: f64, to_y: f64| {
        let turn = if to_y < y { -1 } else { 1 };
        let mut row = larger(0.0, smaller(y, to_y));
        while row < smaller(wide, larger(y, to_y)) {
            let mut column = larger(0.0, x);
            while column < wide {
                if let Some(many) = rounds.get_mut(saturating_usize(row * wide + column)) {
                    *many += turn;
                }
                column += 1.0;
            }
            row += 1.0;
        }
    };
    for step in steps {
        match step {
            Step::Across(far) => x += far,
            Step::Down(far) => {
                goes_to(x, y, y + far);
                y += far;
            }
            Step::Close => {
                if x != start_x && y != start_y {
                    return None;
                }
                goes_to(x, y, start_y);
                (x, y) = (start_x, start_y);
            }
            Step::To(far, down) => {
                (x, y) = (far, down);
                (start_x, start_y) = (x, y);
            }
            Step::By(far, down) => {
                (x, y) = (x + far, y + down);
                (start_x, start_y) = (x, y);
            }
        }
    }
    Some(rounds.into_iter().map(|many| many != 0).collect())
}
