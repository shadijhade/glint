//! Writes formats that are texts, such as OBJ, in parts that are neither too small nor too large.

use super::Sink;
use crate::pause::Pause;
use glint_num::{nearest_f64, saturating_i64};
use glint_plugin::fault::Done;
use glint_plugin::{js, letters};
use std::fmt::Write as _;

/// How long a part is at least, but for the last one.
const LONG: usize = 1 << 20;

/// A text that is written line by line.
pub struct Lines<'a> {
    sink: &'a mut dyn Sink,
    /// The lines that haven't gone there yet.
    text: String,
    /// How many lines are done, and about how many there will be.
    done: usize,
    count: usize,
    pause: Pause<'a>,
}

impl<'a> Lines<'a> {
    /// One with about so many lines, which goes to a `sink`.
    pub fn of(sink: &'a mut dyn Sink, count: usize, pause: Pause<'a>) -> Self {
        Self {
            sink,
            text: String::new(),
            done: 0,
            count,
            pause,
        }
    }

    /// Adds what `line` makes, which ends with a line.
    pub fn add(&mut self, line: impl FnOnce(&mut String)) -> Done {
        line(&mut self.text);
        self.done += 1;
        if self.text.len() < LONG {
            return Ok(());
        }
        self.sink.add(self.text.as_bytes())?;
        self.text.clear();
        (self.pause)(nearest_f64(self.done.min(self.count)), nearest_f64(self.count))
    }

    /// Adds a `text` that ends with a line.
    pub fn say(&mut self, text: &str) -> Done {
        self.add(|line| line.push_str(text))
    }

    /// That is all.
    pub fn finish(self) -> Done {
        self.sink.add(self.text.as_bytes())
    }
}

/// Makes the texts of numbers: as short as they can be with seven digits for the largest one.
#[derive(Debug, Clone, Copy)]
pub struct Numbers {
    digits: usize,
    scale: f64,
}

/// A whole number with fewer digits than this stands for no other one behind a point.
const MOST_EXACT: f64 = 1e15;

impl Numbers {
    /// For numbers that go up to `most`.
    #[must_use]
    pub fn up_to(most: f64) -> Self {
        let most = if most == 0.0 { 1.0 } else { most };
        // How many digits there are behind the first one, in front of the point.
        let size = format!("{most:e}")
            .rsplit('e')
            .next()
            .and_then(|power| power.parse().ok());
        let digits = (6 - size.unwrap_or(0_i32)).clamp(0, 20);
        let scale = format!("1e{digits}").parse().unwrap_or(1.0);
        Self {
            digits: usize::try_from(digits).unwrap_or(0),
            scale,
        }
    }

    /// Adds the text of `value` to a `line`.
    pub fn write(&self, line: &mut String, value: f64) {
        let scaled = js::round(value * self.scale);
        let size = scaled.abs();
        if size == 0.0 {
            line.push('0');
        } else if size < MOST_EXACT && size / self.scale >= 1e-6 {
            self.write_whole(line, saturating_i64(scaled));
        } else {
            let text = js::text(scaled / self.scale);
            // Not every program knows what 1e-7 is.
            line.push_str(&if text.contains('e') {
                js::fixed(value, self.digits)
            } else {
                text
            });
        }
    }

    /// Adds a whole number with a point before its last digits, as far as there is something behind that.
    fn write_whole(&self, line: &mut String, scaled: i64) {
        if scaled < 0 {
            line.push('-');
        }
        let mut digits = [b'0'; 40];
        let (mut rest, mut at) = (scaled.unsigned_abs(), digits.len());
        while rest > 0 {
            at -= 1;
            digits[at] = b'0' + u8::try_from(rest % 10).unwrap_or(0);
            rest /= 10;
        }
        let point = digits.len() - self.digits;
        let (whole, part) = digits.split_at(point);
        let whole = &whole[at.min(point - 1)..];
        let end = part.iter().rposition(|digit| *digit != b'0').map_or(0, |last| last + 1);
        line.extend(whole.iter().map(|digit| char::from(*digit)));
        if end > 0 {
            line.push('.');
            line.extend(part[..end].iter().map(|digit| char::from(*digit)));
        }
    }
}

/// The largest of the `values`, however small they are below zero.
#[must_use]
pub fn most_of(values: &[f32]) -> f64 {
    values.iter().fold(0.0, |most, value| f64::from(*value).abs().max(most))
}

/// A `number` with so many digits behind the point, and without the zeros at its end.
#[must_use]
pub fn rounded(number: f64, digits: usize) -> String {
    js::text(js::number(&js::fixed(number, digits)))
}

/// A name in one word, as some programs end it at a blank. A \ at its end would join the next line to it.
#[must_use]
pub fn in_one_word(name: &str) -> String {
    joined(letters::trimmed(name), "_", |letter| {
        letters::is_space(letter) || letter == '\\' || letters::is_control(letter)
    })
}

/// A `text` with `other` in the place of each run of letters that are so.
pub(super) fn joined(text: &str, other: &str, is_so: impl Fn(char) -> bool) -> String {
    let mut made = String::with_capacity(text.len());
    let mut is_in_run = false;
    for letter in text.chars() {
        let is_one = is_so(letter);
        if !is_one {
            made.push(letter);
        } else if !is_in_run {
            made.push_str(other);
        }
        is_in_run = is_one;
    }
    made
}

/// A text as it stands in XML. Some characters can't be there at all.
#[must_use]
pub fn in_xml(text: &str) -> String {
    let is_none = |letter: char| letters::is_control(letter) || matches!(letter, '\u{fffe}' | '\u{ffff}');
    let mut made = String::with_capacity(text.len());
    for letter in joined(text, " ", is_none).chars() {
        match letter {
            '&' => made.push_str("&amp;"),
            '<' => made.push_str("&lt;"),
            '>' => made.push_str("&gt;"),
            '"' => made.push_str("&quot;"),
            _ => made.push(letter),
        }
    }
    made
}

/// Adds a whole `number` to a `line`.
pub fn write_number(line: &mut String, number: u32) {
    // A text takes all of it.
    let _ = write!(line, "{number}");
}
