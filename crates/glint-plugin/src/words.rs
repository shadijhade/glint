//! A plugin's own sentences in the interface's language.
//!
//! A sentence is written in English where it is said: `say!("Saved {name}", name = file)`. What it is in the other languages
//! stands in tables that the plugin has ([`Language`]), by the English one. Where a table has none, the English one is
//! said. One that is written in a list and said elsewhere is `sentence!("…")` there, and [`say`] where it is shown.
//! `test::words` finds both, and looks whether every language has them.

use super::format;
use super::now::app;
use super::sides;
use std::cell::Cell;

/// The forms of a count that a language can have, as Unicode calls them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Form {
    /// Nothing, in Arabic.
    Zero,
    /// One, and what goes with it: 21 in Russian.
    One,
    /// Two, in Arabic and Hebrew.
    Two,
    /// A few: 2 to 4 in Polish, 3 to 10 in Arabic.
    Few,
    /// Many: 5 to 21 in Polish, 11 to 99 in Arabic.
    Many,
    /// All others.
    Other,
}

/// A sentence as a language has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Text {
    /// The same for all that it is about.
    Said(&'static str),
    /// Another one for one than for many, by how many `n` are.
    Counted(&'static [(Form, &'static str)]),
}

/// The sentences of a language.
#[derive(Debug, Clone, Copy)]
pub struct Language {
    /// Its code, as Glint says it: "de", "pt-BR".
    pub code: &'static str,
    /// What it has for each sentence that the plugin says in English.
    pub words: &'static [(&'static str, Text)],
}

/// All languages that a plugin has.
pub type Languages = &'static [Language];

thread_local! {
    static LANGUAGES: Cell<Languages> = const { Cell::new(&[]) };
}

/// From now on these are the plugin's languages.
pub fn speak(languages: Languages) {
    LANGUAGES.with(|held| held.set(languages));
}

/// The languages of the plugin.
#[must_use]
pub fn languages() -> Languages {
    LANGUAGES.with(Cell::get)
}

/// What can stand in a sentence.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A name, or another text.
    Text(String),
    /// A number, which is written as the person's region has it.
    Number(f64),
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for Value {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<&String> for Value {
    fn from(text: &String) -> Self {
        Self::Text(text.clone())
    }
}

impl From<f64> for Value {
    fn from(number: f64) -> Self {
        Self::Number(number)
    }
}

macro_rules! values_of_wholes {
    ($($kind:ty),+) => {$(
        impl From<$kind> for Value {
            fn from(number: $kind) -> Self {
                Self::Number(glint_num::nearest_f64(number))
            }
        }
    )+};
}
values_of_wholes!(usize, u64, u32, i64, i32);

impl Value {
    /// As it stands in a sentence, or in the code in one.
    pub(crate) fn written(&self, is_code: bool) -> String {
        match self {
            Self::Text(text) if is_code => text.clone(),
            Self::Text(text) => sides::apart(text),
            Self::Number(number) => {
                let written = format::number(*number, 3);
                // Digits stand as they are read, whatever is around them. A minus before them doesn't.
                if is_code || *number >= 0.0 {
                    written
                } else {
                    sides::apart(&written)
                }
            }
        }
    }
}

/// A sentence in the interface's language: `say!("Saved {name}", name = file)`. A value is a text or a number.
#[macro_export]
macro_rules! say {
    ($text:expr) => {
        $crate::words::said($text, &[])
    };
    ($text:expr, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::words::said($text, &[$((stringify!($name), $crate::words::Value::from($value))),+])
    };
}

/// An English sentence that is said elsewhere, with [`say`]: marked so that it is looked for in every language.
#[macro_export]
macro_rules! sentence {
    ($text:literal) => {
        $text
    };
}

/// `sentence`, which has nothing to fill in, in the interface's language.
#[must_use]
pub fn say(sentence: &str) -> String {
    said(sentence, &[])
}

/// `sentence` in the interface's language, with its `{name}` parts filled from `values`. [`say!`](crate::say) writes that
/// shorter.
#[must_use]
pub fn said(sentence: &str, values: &[(&str, Value)]) -> String {
    let line = match found(&app().language, sentence) {
        None => sentence,
        Some((_, Text::Said(line))) => line,
        Some((code, Text::Counted(forms))) => {
            let count = values.iter().find(|(name, _)| *name == "n");
            let form = match count {
                Some((_, Value::Number(number))) => form_of(code, *number),
                _ => Form::Other,
            };
            let line = |wanted| forms.iter().find(|(own, _)| *own == wanted).map(|(_, line)| *line);
            line(form).or_else(|| line(Form::Other)).unwrap_or(sentence)
        }
    };
    let line = sides::filled(&sides::in_order(line), |name, is_code| {
        // A name that Rust has for itself, such as `type`, is written as `r#type` there.
        let value = values
            .iter()
            .find(|(own, _)| own.strip_prefix("r#").unwrap_or(own) == name);
        value.map(|(_, value)| value.written(is_code))
    });
    sides::from_its_side(&line)
}

/// What the language `spoken` has for `sentence`, or else the next best one, with that one's code. `None` where the sentence
/// stands as it is.
fn found(spoken: &str, sentence: &str) -> Option<(&'static str, Text)> {
    let whole = spoken.split('-').next().unwrap_or(spoken);
    let languages = languages();
    [spoken, whole, "en"].into_iter().find_map(|code| {
        let language = languages.iter().find(|language| language.code == code)?;
        let (_, text) = language.words.iter().find(|(own, _)| *own == sentence)?;
        Some((language.code, *text))
    })
}

/// The form that a count of `number` takes in the language `code`.
#[must_use]
pub fn form_of(code: &str, number: f64) -> Form {
    let number = number.abs();
    let is_whole = number.fract() == 0.0;
    let (whole, ten, hundred) = (number.trunc(), number.trunc() % 10.0, number.trunc() % 100.0);
    let is = |number: f64, other: f64| (number - other).abs() < 0.5;
    let within = |number: f64, least: f64, most: f64| number > least - 0.5 && number < most + 0.5;
    let is_one = is_whole && is(whole, 1.0);
    let is_of_millions = is_whole && whole > 0.5 && is(whole % 1e6, 0.0);
    let is_teen = within(hundred, 12.0, 14.0);
    match code.split('-').next().unwrap_or(code) {
        "ar" if is_whole => match whole {
            _ if is(whole, 0.0) => Form::Zero,
            _ if is(whole, 1.0) => Form::One,
            _ if is(whole, 2.0) => Form::Two,
            _ if within(hundred, 3.0, 10.0) => Form::Few,
            _ if within(hundred, 11.0, 99.0) => Form::Many,
            _ => Form::Other,
        },
        "he" if is_one || (!is_whole && is(whole, 0.0)) => Form::One,
        "he" if is_whole && is(whole, 2.0) => Form::Two,
        "pl" if is_one => Form::One,
        "ru" | "uk" if is_whole && is(ten, 1.0) && !is(hundred, 11.0) => Form::One,
        "pl" | "ru" | "uk" if is_whole && within(ten, 2.0, 4.0) && !is_teen => Form::Few,
        "pl" | "ru" | "uk" if is_whole => Form::Many,
        "pt" if within(whole, 0.0, 1.0) => Form::One,
        "pt" | "es" if is_of_millions => Form::Many,
        "en" | "de" | "es" | "tr" if is_one => Form::One,
        _ => Form::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::now::{App, set_app};

    const TABLES: Languages = &[
        Language {
            code: "en",
            words: &[(
                "{n} fonts",
                Text::Counted(&[(Form::One, "{n} font"), (Form::Other, "{n} fonts")]),
            )],
        },
        Language {
            code: "de",
            words: &[
                (
                    "{n} fonts",
                    Text::Counted(&[(Form::One, "{n} Schrift"), (Form::Other, "{n} Schriften")]),
                ),
                ("Saved {name}", Text::Said("{name} gespeichert")),
            ],
        },
        Language {
            code: "ar",
            words: &[("Saved {name}", Text::Said("تم حفظ {name}"))],
        },
    ];

    fn speaks(language: &str) {
        set_app(App {
            language: language.into(),
            is_right_to_left: language == "ar",
            ..App::default()
        });
        speak(TABLES);
    }

    #[test]
    fn a_sentence_is_said_in_the_language_or_else_in_english() {
        speaks("de");
        assert_eq!(say!("{n} fonts", n = 1), "1 Schrift");
        assert_eq!(say!("{n} fonts", n = 1_234_usize), "1,234 Schriften");
        assert_eq!(say!("Saved {name}", name = "a.png"), "a.png gespeichert");
        assert_eq!(say!("Nobody has {this} in {that}", this = 2), "Nobody has 2 in {that}");
        // Austria's German is Germany's here, and who speaks none of them hears English.
        speaks("de-AT");
        assert_eq!(say!("{n} fonts", n = 2), "2 Schriften");
        speaks("fr");
        assert_eq!(
            (say!("{n} fonts", n = 1), say(sentence!("Save"))),
            ("1 font".into(), "Save".into())
        );
        speaks("ar");
        assert_eq!(say!("Saved {name}", name = "a.png"), "تم حفظ \u{202a}a.png\u{202c}");
    }

    #[test]
    fn a_count_has_the_form_that_unicode_says() {
        // What JavaScript's `Intl.PluralRules` says of 0 to 130, and of some larger ones and parts.
        let counts = (0..=130).map(f64::from).chain([
            1000.0,
            1001.0,
            1002.0,
            1003.0,
            1011.0,
            1012.0,
            1e6,
            2e6,
            1_000_001.0,
            0.5,
            1.5,
            2.5,
            0.1,
            -1.0,
            -2.0,
            5.0,
            1e7,
        ]);
        let counts: Vec<f64> = counts.collect();
        for (code, said) in include_str!("gold/forms.txt")
            .lines()
            .filter_map(|line| line.split_once(' '))
        {
            let forms: String = counts
                .iter()
                .map(|count| match form_of(code, *count) {
                    Form::Zero => 'z',
                    Form::One => '1',
                    Form::Two => '2',
                    Form::Few => 'f',
                    Form::Many => 'm',
                    Form::Other => 'o',
                })
                .collect();
            assert_eq!(forms, said, "{code}");
        }
    }
}
