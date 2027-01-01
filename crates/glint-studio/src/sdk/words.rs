//! The studio's sentences in the interface's language. They are in Glint's own catalogs (`locales/<code>.po`), which
//! `glint_model::i18n` reads: the English sentence is the key, as everywhere in Glint.
//!
//! A sentence that is said where it is written is `t!("…")`. One that is written in a table and said elsewhere (the
//! label of a maker, the name of a palette) is `english!("…")` there and [`said`] where it is shown. A sentence
//! that is another for one than for many is [`plural_sentence`]. `node scripts/i18n.mjs update` finds all three.

use super::now::app;
use crate::making::js;
use glint_model::i18n;

pub use glint_model::format::plural_sentence;

/// `text` in the interface's language, with its `{name}` parts filled from `vars`. [`crate::t`] writes that shorter.
#[must_use]
pub fn said(text: &str, vars: &[(&str, String)]) -> String {
    #[cfg(test)]
    let text = crate::making::options::before::as_it_was(text);
    let vars: Vec<(&str, &str)> = vars.iter().map(|(name, value)| (*name, value.as_str())).collect();
    i18n::t(i18n::current(), text, &vars).into_owned()
}

/// `text` in the interface's language, where it has nothing to fill in.
#[must_use]
pub fn say(text: &str) -> String {
    said(text, &[])
}

/// A sentence in the interface's language: `t!("Text")`, or `t!("{n} of {all}", n = 2, all = 5)`. A value is a text,
/// or a number, which is written as the person's region has it. English is the key: `node scripts/i18n.mjs update`
/// finds every one of them.
#[macro_export]
macro_rules! t {
    ($text:expr) => {
        $crate::sdk::words::said($text, &[])
    };
    ($text:expr, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::sdk::words::said($text, &[$((stringify!($name), $crate::sdk::words::Worded::worded(&$value))),+])
    };
}

/// An English sentence that is said elsewhere, with [`said`] or [`say`]: marked so that the catalogs get it.
#[macro_export]
macro_rules! english {
    ($text:literal) => {
        $text
    };
}

/// What can stand in a sentence.
pub trait Worded {
    /// As it stands there.
    fn worded(&self) -> String;
}

impl Worded for str {
    fn worded(&self) -> String {
        self.to_owned()
    }
}

impl Worded for String {
    fn worded(&self) -> String {
        self.clone()
    }
}

impl<Of: Worded + ?Sized> Worded for &Of {
    fn worded(&self) -> String {
        (**self).worded()
    }
}

impl Worded for f64 {
    fn worded(&self) -> String {
        number(*self, 3)
    }
}

macro_rules! worded_wholes {
    ($($kind:ty),+) => {$(
        impl Worded for $kind {
            fn worded(&self) -> String {
                number(glint_model::num::nearest_f64(*self), 0)
            }
        }
    )+};
}
worded_wholes!(usize, u32, u64, i32, i64);

/// A number as the person's region writes it, with so many digits after the point at most: 1,234.5.
#[must_use]
pub fn number(number: f64, digits: usize) -> String {
    if !number.is_finite() {
        return js::text(number);
    }
    let app = app();
    let (decimal, group) = (app.decimal.as_str(), app.group.as_str());
    let fixed = js::fixed(number.abs(), digits);
    let (whole, part) = fixed.split_once('.').unwrap_or((&fixed, ""));
    let part = part.trim_end_matches('0');
    let mut written = String::new();
    if number < 0.0 && fixed.bytes().any(|digit| digit.is_ascii_digit() && digit != b'0') {
        written.push('-');
    }
    for (at, digit) in whole.chars().enumerate() {
        if at > 0 && (whole.len() - at) % 3 == 0 {
            written.push_str(group);
        }
        written.push(digit);
    }
    if !part.is_empty() {
        written.push_str(decimal);
        written.push_str(part);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::i18n::{Language, speaking};

    #[test]
    fn a_sentence_is_said_with_what_it_is_about() {
        speaking(Language::En, || {
            assert_eq!(t!("Theme Studio"), "Theme Studio");
            assert_eq!(t!("{n} of {all}", n = 2, all = 5_000_usize), "2 of 5,000");
            assert_eq!(t!("{name} at {far}", name = "Dusk", far = 0.25), "Dusk at 0.25");
            assert_eq!(say(english!("Theme Studio")), "Theme Studio");
            assert_eq!(plural_sentence(1, "One sticker", "{n} stickers", &[]), "One sticker");
        });
        assert_eq!(
            [
                number(1_234_567.891_2, 3),
                number(-0.000_1, 3),
                number(-12.5, 0),
                number(1e3, 2)
            ],
            ["1,234,567.891", "0", "-13", "1,000"]
        );
    }
}
