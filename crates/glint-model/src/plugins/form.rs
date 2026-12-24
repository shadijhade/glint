//! What a person fills in: the fields of a plugin's pages.

use crate::format::format_number;
use crate::style::Color;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

/// The most fields of a form.
pub(super) const MOST_FIELDS: usize = 100;

/// The most choices of a field.
const MOST_CHOICES: usize = 1_000;

/// A field of a form.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Field {
    /// What its value is called among those that go to the plugin.
    pub id: String,
    /// What stands before it.
    #[serde(default)]
    pub label: String,
    /// What stands under it, for who wants to know more.
    #[serde(default)]
    pub hint: Option<String>,
    /// What is wrong with what is in it, which stands there in place of the hint.
    #[serde(default)]
    pub wrong: Option<String>,
    /// Whether it can't be changed now.
    #[serde(default, rename = "off")]
    pub is_off: bool,
    /// The function to call with each change, for a plugin that doesn't wait for a button.
    #[serde(default)]
    pub change: Option<String>,
    /// What is filled in.
    #[serde(flatten)]
    pub input: Input,
}

/// What a field is, and what is in it at first.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Input {
    /// Words.
    Text {
        /// What is in it.
        #[serde(default)]
        value: String,
        /// What stands in it while it is empty.
        #[serde(default)]
        placeholder: Option<String>,
        /// How many lines of it are in sight. With more than one, Enter begins the next.
        #[serde(default = "one")]
        lines: u8,
        /// Whether it is code: then each letter is as wide as any other.
        #[serde(default, rename = "code")]
        is_code: bool,
    },
    /// A password or a key, which nobody can read while it is typed.
    Secret {
        /// What is in it.
        #[serde(default)]
        value: String,
        /// What stands in it while it is empty.
        #[serde(default)]
        placeholder: Option<String>,
    },
    /// A number to type.
    Number {
        /// What is in it, if anything is.
        #[serde(default)]
        value: Option<f64>,
        /// The least it can be.
        #[serde(default)]
        min: Option<f64>,
        /// The most it can be.
        #[serde(default)]
        max: Option<f64>,
        /// What it is a number of, such as "px".
        #[serde(default)]
        unit: Option<String>,
    },
    /// A number between two others, to drag.
    Slider {
        /// Where it stands.
        value: f64,
        /// Its start.
        #[serde(default)]
        min: f64,
        /// Its end.
        #[serde(default = "hundred")]
        max: f64,
        /// How far one step is.
        #[serde(default = "whole")]
        step: f64,
        /// What it is a number of, such as "%".
        #[serde(default)]
        unit: Option<String>,
    },
    /// One of several.
    Choice {
        /// The one chosen, by its value.
        #[serde(default)]
        value: String,
        /// Those to choose from.
        of: Vec<Choice>,
    },
    /// On or off.
    Switch {
        /// Whether it is on.
        #[serde(default)]
        value: bool,
    },
    /// A color, to mix or to type.
    Color {
        /// The one it is.
        value: Color,
    },
    /// One that a later version of Glint has.
    #[serde(other)]
    Later,
}

fn one() -> u8 {
    1
}

fn hundred() -> f64 {
    100.0
}

fn whole() -> f64 {
    1.0
}

/// One of several to choose from: a text, or what the plugin calls it and what the person reads.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(from = "WrittenChoice")]
pub struct Choice {
    /// What the plugin gets.
    pub value: String,
    /// What the person reads.
    pub label: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum WrittenChoice {
    Text(String),
    Both { value: String, label: Option<String> },
}

impl From<WrittenChoice> for Choice {
    fn from(written: WrittenChoice) -> Self {
        match written {
            WrittenChoice::Text(value) => Self {
                label: value.clone(),
                value,
            },
            WrittenChoice::Both { value, label } => Self {
                label: label.unwrap_or_else(|| value.clone()),
                value,
            },
        }
    }
}

impl Input {
    /// What is in it, unless only a later version knows.
    #[must_use]
    pub fn held(&self) -> Option<Held> {
        Some(match self {
            Self::Text { value, .. } | Self::Secret { value, .. } | Self::Choice { value, .. } => {
                Held::Text(value.clone())
            }
            Self::Number { value, .. } => Held::Number(*value),
            Self::Slider { value, .. } => Held::Number(Some(*value)),
            Self::Switch { value } => Held::Switch(*value),
            Self::Color { value } => Held::Text(value.hex()),
            Self::Later => return None,
        })
    }
}

/// What is in a field, as it goes to the plugin: a text, a number or null, yes or no.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Held {
    /// What was typed, or the value of what was chosen.
    Text(String),
    /// The number, unless its box is empty.
    Number(Option<f64>),
    /// Whether the switch is on.
    Switch(bool),
}

/// The values of a slider: those from `min` to `max` that are a number of steps from `min`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scale {
    /// The first.
    pub min: f64,
    /// What none is past.
    pub max: f64,
    /// How far they are from each other.
    pub step: f64,
}

impl Scale {
    /// The value nearest to `value`.
    #[must_use]
    pub fn nearest(self, value: f64) -> f64 {
        // 0.3 is 2.9999999999999996 steps of 0.1.
        let last = ((self.max - self.min) / self.step + 1e-9).floor();
        let steps = ((value - self.min) / self.step).round().clamp(0.0, last);
        // And three steps of 0.1 are 0.30000000000000004.
        let digits = decimals(self.min).max(decimals(self.step));
        let nearest = steps.mul_add(self.step, self.min);
        format!("{nearest:.digits$}").parse().unwrap_or(nearest)
    }

    /// The value `steps` further than `value`, as far as they go.
    #[must_use]
    pub fn moved(self, value: f64, steps: f64) -> f64 {
        self.nearest(steps.mul_add(self.step, value))
    }

    /// How many steps a tenth of them is, at least one.
    #[must_use]
    pub fn tenth(self) -> f64 {
        ((self.max - self.min) / self.step / 10.0).round().max(1.0)
    }

    /// The part of the way from its start to its end that `value` is at, from 0 to 1.
    #[must_use]
    pub fn share(self, value: f64) -> f64 {
        ((value - self.min) / (self.max - self.min)).clamp(0.0, 1.0)
    }

    /// The part of that way that is filled at `value`, by where it begins and where it ends: from the start on, or from 0
    /// where that lies between the ends.
    #[must_use]
    pub fn filled(self, value: f64) -> (f64, f64) {
        let has_zero = self.min < 0.0 && self.max > 0.0;
        let (from, to) = (if has_zero { self.share(0.0) } else { 0.0 }, self.share(value));
        (from.min(to), from.max(to))
    }

    /// The value at `share` of that way.
    #[must_use]
    pub fn at(self, share: f64) -> f64 {
        self.nearest(share.mul_add(self.max - self.min, self.min))
    }
}

/// How many decimals `number` has.
fn decimals(number: f64) -> usize {
    number
        .to_string()
        .split_once('.')
        .map_or(0, |(_, decimals)| decimals.len())
}

/// The number a person typed, if it is one: with the decimal mark that Windows' region has, or the other of "." and ","
/// where that doesn't set off groups of three digits. Digits from an Arabic, a Persian or a Chinese keyboard are digits.
#[must_use]
pub fn read_number(typed: &str) -> Option<f64> {
    let half = format_number(0.5);
    let mark = half.chars().find(|c| !c.is_ascii_digit()).unwrap_or('.');
    read_number_with(typed, mark)
}

/// [`read_number`] where `mark` goes before a number's decimals.
fn read_number_with(typed: &str, mark: char) -> Option<f64> {
    let other = if mark == ',' { '.' } else { ',' };
    let mut written = String::new();
    for c in typed.trim().chars() {
        match c {
            // Spaces and apostrophes set off groups too, and marks of the direction come with a number that is pasted.
            ' ' | '\u{A0}' | '\u{202F}' | '\'' | '\u{2019}' | '\u{66C}' | '\u{200E}' | '\u{200F}' | '\u{61C}' => {}
            '\u{2212}' => written.push('-'),
            '\u{66B}' => written.push(mark),
            '\u{FF0E}' => written.push('.'),
            '\u{FF0C}' => written.push(','),
            c => written.push(ascii_digit(c)),
        }
    }
    let (whole, decimals) = match written.split_once(mark) {
        Some((whole, decimals)) => (whole, Some(decimals)),
        None => (written.as_str(), None),
    };
    let number = if is_grouped(whole, other) {
        let whole = whole.replace(other, "");
        decimals.map_or_else(|| whole.clone(), |decimals| format!("{whole}.{decimals}"))
    } else if decimals.is_none() {
        // The other mark, by itself: 1.5 where 1,5 is written.
        whole.replacen(other, ".", 1)
    } else {
        return None;
    };
    // Rust reads "inf" and "1e5" as numbers too.
    let is_number = number
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.'));
    let number: f64 = number.parse().ok().filter(|_| is_number)?;
    number.is_finite().then_some(number)
}

/// Whether each `mark` in `whole` sets off a group of digits: three of them at the end, and two or three before, as an
/// Indian region has it. A number without one is such a number too.
fn is_grouped(whole: &str, mark: char) -> bool {
    let mut groups = whole.split(mark).skip(1).peekable();
    while let Some(group) = groups.next() {
        let is_last = groups.peek().is_none();
        if group.len() != 3 && (is_last || group.len() != 2) {
            return false;
        }
    }
    let first = whole.split(mark).next().unwrap_or_default();
    !whole.contains(mark) || matches!(first.trim_start_matches(['-', '+']).len(), 1..=3)
}

/// `c`, or the digit from 0 to 9 it is in another script.
fn ascii_digit(c: char) -> char {
    let zeros = ['\u{660}', '\u{6F0}', '\u{FF10}'];
    let digit = zeros.into_iter().find_map(|zero| {
        let digit = u32::from(c).checked_sub(u32::from(zero))?;
        char::from_digit(digit, 10)
    });
    digit.unwrap_or(c)
}

impl Field {
    /// The field `json` is.
    ///
    /// # Errors
    ///
    /// What isn't as a field has it, for who wrote the plugin.
    pub(super) fn read(json: Json) -> Result<Self, String> {
        let mut field: Self = serde_json::from_value(json).map_err(|error| error.to_string())?;
        if field.id.is_empty() {
            return Err("a field needs an `id`".into());
        }
        match &mut field.input {
            Input::Number { value, min, max, .. } => {
                let (least, most) = (min.unwrap_or(f64::MIN), max.unwrap_or(f64::MAX));
                check_range(least, most)?;
                *value = value.map(|value| value.clamp(least, most));
            }
            Input::Slider {
                value, min, max, step, ..
            } => {
                check_range(*min, *max)?;
                if *step <= 0.0 {
                    return Err(format!("`step` is {step}"));
                }
                *value = value.clamp(*min, *max);
                if *min < *max {
                    *step = step.min(*max - *min);
                } else {
                    // As with the pages of a document that has one: there is nowhere to drag it.
                    field.is_off = true;
                    *max = *min + *step;
                }
            }
            Input::Choice { value, of } => {
                let count = of.len();
                let Some(first) = of.first().filter(|_| count <= MOST_CHOICES) else {
                    return Err(format!("{count} choices: there can be 1 to {MOST_CHOICES}"));
                };
                if !of.iter().any(|choice| choice.value == *value) {
                    value.clone_from(&first.value);
                }
            }
            Input::Text { lines, .. } => *lines = (*lines).clamp(1, 40),
            Input::Secret { .. } | Input::Switch { .. } | Input::Color { .. } | Input::Later => {}
        }
        Ok(field)
    }
}

/// Looks whether a value can be `min` at least and `max` at most.
///
/// # Errors
///
/// When none can.
fn check_range(min: f64, max: f64) -> Result<(), String> {
    if min <= max {
        Ok(())
    } else {
        Err(format!("`min` is {min} and `max` is {max}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn input(json: Json) -> Input {
        let said = json.to_string();
        Field::read(json)
            .unwrap_or_else(|error| panic!("{said}: {error}"))
            .input
    }

    #[test]
    fn a_field_has_what_is_written_and_what_goes_without_saying() {
        let field = Field::read(json!({
            "id": "quality", "label": "Quality", "hint": "Less is smaller", "kind": "slider", "value": 80, "change": "3"
        }));
        assert_eq!(
            field,
            Ok(Field {
                id: "quality".into(),
                label: "Quality".into(),
                hint: Some("Less is smaller".into()),
                wrong: None,
                is_off: false,
                change: Some("3".into()),
                input: Input::Slider {
                    value: 80.0,
                    min: 0.0,
                    max: 100.0,
                    step: 1.0,
                    unit: None
                },
            })
        );
        assert_eq!(
            input(json!({"id": "a", "kind": "text"})),
            Input::Text {
                value: String::new(),
                placeholder: None,
                lines: 1,
                is_code: false
            }
        );
        assert_eq!(
            input(json!({"id": "a", "kind": "switch", "value": true})),
            Input::Switch { value: true }
        );
        let secret = input(json!({"id": "a", "kind": "secret", "value": "1234"}));
        assert_eq!(secret.held(), Some(Held::Text("1234".into())));
        assert_eq!(input(json!({"id": "a", "kind": "map", "value": [1, 2]})), Input::Later);
    }

    #[test]
    fn a_value_stays_between_its_ends() {
        let value = |json: Json| match input(json) {
            Input::Slider { value, .. } => value,
            Input::Number { value, .. } => value.expect("a value"),
            other => panic!("{other:?}"),
        };
        for (kind, given, kept) in [
            ("slider", 500, 100.0),
            ("slider", -1, 1.0),
            ("number", 500, 100.0),
            ("number", 7, 7.0),
        ] {
            let field = json!({"id": "a", "kind": kind, "value": given, "min": 1, "max": 100});
            assert!((value(field) - kept).abs() < f64::EPSILON, "{kind} {given}");
        }
        for wrong in [
            json!({"id": "a", "kind": "slider", "value": 1, "min": 5, "max": 4}),
            json!({"id": "a", "kind": "slider", "value": 1, "step": 0}),
            json!({"id": "a", "kind": "number", "min": 2, "max": 1}),
            json!({"id": "", "kind": "switch"}),
            json!({"id": "a", "kind": "choice", "of": []}),
            json!({"id": "a", "kind": "slider"}),
            json!({"kind": "switch"}),
        ] {
            assert!(Field::read(wrong.clone()).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_slider_can_have_less_than_a_step_to_go() {
        let slider = |min: f64, max: f64| {
            let field = json!({"id": "a", "kind": "slider", "value": 9, "min": min, "max": max});
            let field = Field::read(field).expect("a slider");
            let Input::Slider {
                value, min, max, step, ..
            } = field.input
            else {
                panic!("{:?}", field.input);
            };
            (
                field.is_off,
                [value, min, max, step].map(|number| number.to_string()).join(" "),
            )
        };
        assert_eq!(slider(0.0, 0.5), (false, "0.5 0 0.5 0.5".into()));
        // The only page of a document.
        assert_eq!(slider(1.0, 1.0), (true, "1 1 2 1".into()));
        let one = Field::read(json!({"id": "a", "kind": "number", "value": 7, "min": 1, "max": 1}));
        assert_eq!(one.expect("a number").input.held(), Some(Held::Number(Some(1.0))));
    }

    /// Whether two numbers are the same, not only nearly.
    fn same(a: f64, b: f64) -> bool {
        a.to_bits() == b.to_bits()
    }

    #[test]
    fn a_slider_stops_at_its_steps() {
        let tenths = Scale {
            min: 0.0,
            max: 1.0,
            step: 0.1,
        };
        for (value, nearest) in [(0.31, 0.3), (0.96, 1.0), (7.0, 1.0), (-1.0, 0.0), (0.7, 0.7)] {
            assert!(
                same(tenths.nearest(value), nearest),
                "{value}: {}",
                tenths.nearest(value)
            );
        }
        assert!(same(tenths.moved(0.2, 1.0), 0.3) && same(tenths.moved(0.2, -9.0), 0.0));
        assert!(same(tenths.tenth(), 1.0) && same(tenths.at(0.52), 0.5) && same(tenths.share(0.3), 0.3));
        // Its end isn't one of the steps.
        let odd = Scale {
            min: 10.0,
            max: 100.0,
            step: 40.0,
        };
        assert!(same(odd.nearest(100.0), 90.0) && same(odd.at(0.0), 10.0) && same(odd.share(55.0), 0.5));
        let hundreds = Scale {
            min: 0.0,
            max: 1000.0,
            step: 1.0,
        };
        assert!(same(hundreds.tenth(), 100.0));
    }

    #[test]
    fn a_slider_is_filled_from_its_start_or_from_zero() {
        for (min, max, value, from, to) in [
            (0.0, 100.0, 25.0, 0.0, 0.25),
            (-100.0, 100.0, 50.0, 0.5, 0.75),
            (-100.0, 100.0, -50.0, 0.25, 0.5),
            (-60.0, -10.0, -35.0, 0.0, 0.5),
        ] {
            let filled = Scale { min, max, step: 1.0 }.filled(value);
            assert!(same(filled.0, from) && same(filled.1, to), "{min} to {max}: {filled:?}");
        }
    }

    #[test]
    fn a_number_is_read_as_it_is_typed_in_any_region() {
        for (typed, mark, number) in [
            ("48", '.', Some(48.0)),
            (" -1.5 ", '.', Some(-1.5)),
            ("+2", '.', Some(2.0)),
            (".5", '.', Some(0.5)),
            ("1,5", '.', Some(1.5)),
            ("1.5", ',', Some(1.5)),
            ("1,5", ',', Some(1.5)),
            ("1,234", '.', Some(1234.0)),
            ("1,234,567.5", '.', Some(1_234_567.5)),
            ("12,34,567", '.', Some(1_234_567.0)),
            ("1.234", ',', Some(1234.0)),
            ("1.234,5", ',', Some(1234.5)),
            ("1 234,5", ',', Some(1234.5)),
            ("1\u{202F}234", ',', Some(1234.0)),
            ("1\u{2019}234.5", '.', Some(1234.5)),
            // Arabic, Persian and full-width digits, and the marks between them.
            ("\u{661}\u{662}\u{66B}\u{665}", '.', Some(12.5)),
            ("\u{6F1}\u{6F2}", ',', Some(12.0)),
            ("\u{FF11}\u{FF0E}\u{FF15}", '.', Some(1.5)),
            ("\u{2212}7", '.', Some(-7.0)),
            ("", '.', None),
            ("-", '.', None),
            ("1.2.3", '.', None),
            ("1,2,3", '.', None),
            ("1,23.5", '.', None),
            ("12px", '.', None),
            ("1e5", '.', None),
            ("inf", '.', None),
            ("nan", '.', None),
        ] {
            assert_eq!(
                read_number_with(typed, mark),
                number,
                "{typed:?} where {mark} is the mark"
            );
        }
        assert_eq!(read_number(&format_number(1234.5)), Some(1234.5));
    }

    #[test]
    fn a_choice_is_a_text_or_two() {
        let choice = |value: &str, label: &str| Choice {
            value: value.into(),
            label: label.into(),
        };
        let of = json!(["png", {"value": "webp", "label": "WebP"}]);
        assert_eq!(
            input(json!({"id": "a", "kind": "choice", "value": "webp", "of": of})),
            Input::Choice {
                value: "webp".into(),
                of: vec![choice("png", "png"), choice("webp", "WebP")]
            }
        );
        // When none of them is chosen, the first is.
        assert_eq!(
            input(json!({"id": "a", "kind": "choice", "value": "gif", "of": [{"value": "png"}]})),
            Input::Choice {
                value: "png".into(),
                of: vec![choice("png", "png")]
            }
        );
    }
}
