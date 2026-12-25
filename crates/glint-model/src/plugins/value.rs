//! The values in what a plugin shows. A plugin gives a size, a date or a number as it is, and Glint writes it in the
//! interface's language and as Windows' region has it. So a column of them is sorted by what they are too.

use super::page::Place;
use crate::collate::compare_base_numeric;
use crate::columns::clock_time;
use crate::english;
use crate::format::{format_count, format_date, format_number, format_size};
use crate::i18n::{self, Language};
use crate::num::{saturating_i64, saturating_u64, saturating_usize};
use chrono::DateTime;
use serde::Deserialize;
use serde_json::{Map, Value as Json};
use std::cmp::Ordering;
use std::hash::{Hash, Hasher};
use std::mem::discriminant;

/// What the values of a column are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Whatever each of them is.
    #[default]
    Text,
    /// Numbers of something.
    Number,
    /// Numbers of bytes.
    Size,
    /// Moments.
    Date,
    /// Lengths of time, in seconds.
    Duration,
    /// Yes or no.
    YesNo,
    /// Lines of code, and what else is read letter by letter.
    Code,
}

impl Kind {
    /// What all of `values` are, but for those that are nothing. It is text where they are of several kinds.
    #[must_use]
    pub fn of<'a>(values: impl Iterator<Item = &'a Value>) -> Self {
        let mut kinds = values.filter(|value| !value.is_nothing()).map(Value::kind);
        let first = kinds.next().unwrap_or_default();
        if kinds.all(|kind| kind == first) {
            first
        } else {
            Self::Text
        }
    }

    /// Whether they are numbers of something, which stand at the end of their column.
    #[must_use]
    pub fn is_number(self) -> bool {
        matches!(self, Self::Number | Self::Size | Self::Duration)
    }

    /// Whether a list that is sorted by them begins with the greatest at first: the largest, the newest. Words begin with A,
    /// and what is so comes before what isn't.
    #[must_use]
    pub fn begins_with_greatest(self) -> bool {
        self.is_number() || self == Self::Date
    }
}

/// How something is meant for the person, which is what gives it a color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    /// Good to know.
    #[default]
    Info,
    /// It went well.
    Good,
    /// Mind this first.
    Warn,
    /// It went wrong.
    Bad,
}

/// A value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// There is none.
    Nothing,
    /// Words, a name, or a number that is one: a year, a version.
    Text(String),
    /// How many of something there are.
    Number(f64),
    /// This many bytes.
    Size(u64),
    /// A moment, in milliseconds since 1970.
    Date(i64),
    /// A length of time, in seconds.
    Duration(f64),
    /// Yes or no.
    YesNo(bool),
    /// A line of code, or what else is read letter by letter, as a command or a checksum.
    Code(String),
    /// A word or two that stand out.
    Chip(String, Option<Tone>),
    /// What a file or a folder is called.
    File {
        /// Its name.
        name: String,
        /// Whether it is a folder.
        is_folder: bool,
        /// Where it is, if the plugin says so.
        path: Option<String>,
    },
}

/// Each is the same as itself, as all numbers in JSON are numbers.
impl Eq for Value {}

impl Hash for Value {
    fn hash<H: Hasher>(&self, state: &mut H) {
        discriminant(self).hash(state);
        match self {
            Self::Nothing => {}
            Self::Text(text) | Self::Code(text) => text.hash(state),
            // Zero is the same with a minus before it.
            Self::Number(number) | Self::Duration(number) => (number + 0.).to_bits().hash(state),
            Self::Size(bytes) => bytes.hash(state),
            Self::Date(date) => date.hash(state),
            Self::YesNo(yes) => yes.hash(state),
            Self::Chip(text, tone) => (text, tone).hash(state),
            Self::File { name, is_folder, path } => (name, is_folder, path).hash(state),
        }
    }
}

impl Value {
    /// The value `json` is where one of `kind` is expected: a date as text where dates are. One that isn't of that kind
    /// is what it is by itself, as a column of numbers can have an "n/a" in it.
    ///
    /// An object says itself what its value is, as in `{"size": 1024}`.
    #[must_use]
    pub fn read(json: &Json, kind: Kind) -> Self {
        match json {
            Json::Bool(yes) => Self::YesNo(*yes),
            Json::Number(number) => number
                .as_f64()
                .map_or(Self::Nothing, |number| Self::of_number(number, kind)),
            Json::String(text) => Self::of_text(text, kind),
            Json::Object(object) => Self::of_object(object),
            Json::Null | Json::Array(_) => Self::Nothing,
        }
    }

    fn of_number(number: f64, kind: Kind) -> Self {
        match kind {
            Kind::Text | Kind::Number | Kind::YesNo => Self::Number(number),
            Kind::Size => Self::Size(saturating_u64(number)),
            Kind::Date => Self::Date(saturating_i64(number)),
            Kind::Duration => Self::Duration(number),
            Kind::Code => Self::Code(format_number(number)),
        }
    }

    fn of_text(text: &str, kind: Kind) -> Self {
        let date = (kind == Kind::Date).then(|| DateTime::parse_from_rfc3339(text));
        match date {
            Some(Ok(date)) => Self::Date(date.timestamp_millis()),
            _ if kind == Kind::Code => Self::Code(text.to_owned()),
            _ => Self::Text(text.to_owned()),
        }
    }

    /// What `object` says that it is. One that this version of Glint doesn't know has a text for it.
    fn of_object(object: &Map<String, Json>) -> Self {
        let text = |key: &str| object.get(key)?.as_str().map(str::to_owned);
        if let Some(chip) = text("chip") {
            let tone = object.get("tone").and_then(|tone| Tone::deserialize(tone).ok());
            return Self::Chip(chip, tone);
        }
        if let Some(name) = text("file") {
            let is_folder = object.get("isFolder").and_then(Json::as_bool).unwrap_or_default();
            let path = text("path").filter(|path| !path.is_empty());
            return Self::File { name, is_folder, path };
        }
        let kinds = [
            ("number", Kind::Number),
            ("size", Kind::Size),
            ("date", Kind::Date),
            ("duration", Kind::Duration),
            ("code", Kind::Code),
            ("text", Kind::Text),
        ];
        let said = kinds.iter().find_map(|(key, kind)| Some((object.get(*key)?, *kind)));
        match said {
            Some((value, kind)) if !value.is_object() => Self::read(value, kind),
            _ => Self::Nothing,
        }
    }

    /// The value in words. Yes and no are words here too, for whoever hears them.
    #[must_use]
    pub fn words(&self) -> String {
        self.words_in(i18n::current())
    }

    fn words_in(&self, language: Language) -> String {
        match self {
            Self::Nothing => String::new(),
            Self::Text(text) | Self::Code(text) | Self::Chip(text, _) | Self::File { name: text, .. } => text.clone(),
            Self::Number(number) => grouped(*number),
            Self::Size(bytes) => format_size(*bytes),
            Self::Date(ms) => format_date(*ms, None, language),
            Self::Duration(seconds) => clock_time(*seconds),
            Self::YesNo(yes) => {
                let word = if *yes { english!("Yes") } else { english!("No") };
                i18n::t(language, word, &[]).into_owned()
            }
        }
    }

    /// Which of two values comes first in a column that begins with the least. Texts go by name as files do. Nothing
    /// comes last here, and in a column that begins with the greatest as well: see [`Self::is_nothing`].
    #[must_use]
    pub fn compare(&self, other: &Self) -> Ordering {
        let numbers = |a: f64, b: f64| a.total_cmp(&b);
        match (self, other) {
            (Self::Number(a), Self::Number(b)) | (Self::Duration(a), Self::Duration(b)) => numbers(*a, *b),
            (Self::Size(a), Self::Size(b)) => a.cmp(b),
            (Self::Date(a), Self::Date(b)) => a.cmp(b),
            (Self::YesNo(a), Self::YesNo(b)) => b.cmp(a),
            _ => match (self.text(), other.text()) {
                (Some(a), Some(b)) => compare_base_numeric(a, b),
                _ => self.place().cmp(&other.place()),
            },
        }
    }

    /// The file or the folder that it is, where the plugin says where that is.
    pub(super) fn item(&self) -> Option<Place> {
        match self {
            Self::File {
                is_folder,
                path: Some(path),
                ..
            } => Some(Place {
                path: path.clone(),
                is_folder: *is_folder,
            }),
            _ => None,
        }
    }

    /// The text it is, if it is one.
    pub(crate) fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) | Self::Code(text) | Self::Chip(text, _) | Self::File { name: text, .. } => Some(text),
            _ => None,
        }
    }

    /// Where its kind comes in a column that has several.
    fn place(&self) -> u8 {
        match self {
            Self::Number(_) => 0,
            Self::Size(_) => 1,
            Self::Date(_) => 2,
            Self::Duration(_) => 3,
            Self::YesNo(_) => 4,
            Self::Text(_) | Self::Code(_) | Self::Chip(..) | Self::File { .. } => 5,
            Self::Nothing => 6,
        }
    }

    /// What it is by itself.
    fn kind(&self) -> Kind {
        match self {
            Self::Nothing | Self::Text(_) | Self::Chip(..) | Self::File { .. } => Kind::Text,
            Self::Number(_) => Kind::Number,
            Self::Size(_) => Kind::Size,
            Self::Date(_) => Kind::Date,
            Self::Duration(_) => Kind::Duration,
            Self::YesNo(_) => Kind::YesNo,
            Self::Code(_) => Kind::Code,
        }
    }

    /// Whether there is none.
    #[must_use]
    pub fn is_nothing(&self) -> bool {
        matches!(self, Self::Nothing)
    }

    /// Whether it is a number of something, which stands at the end of its column.
    #[must_use]
    pub fn is_number(&self) -> bool {
        matches!(self, Self::Number(_) | Self::Size(_) | Self::Duration(_))
    }
}

/// `number` with its digits in groups: 1234567.5 is "1,234,567.5".
fn grouped(number: f64) -> String {
    let written = format_number(number);
    // In a float this large there is a gap between one number and the next, and so is there past a decimal exponent.
    let whole = number.abs().trunc();
    if !(1000.0..=9_007_199_254_740_992.0).contains(&whole) {
        return written;
    }
    let digits = saturating_usize(whole).to_string();
    let sign = if number < 0.0 { "-" } else { "" };
    let rest = written
        .trim_start_matches('-')
        .strip_prefix(&digits)
        .unwrap_or_default();
    format!("{sign}{}{rest}", format_count(saturating_usize(whole)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_value_is_what_its_column_has() {
        let read = |json: Json, kind| Value::read(&json, kind);
        assert_eq!(read(json!(1024), Kind::Number), Value::Number(1024.0));
        assert_eq!(read(json!(1024), Kind::Size), Value::Size(1024));
        assert_eq!(read(json!(-5), Kind::Size), Value::Size(0));
        assert_eq!(read(json!(12.5), Kind::Duration), Value::Duration(12.5));
        assert_eq!(
            read(json!(1_766_484_000_000_i64), Kind::Date),
            Value::Date(1_766_484_000_000)
        );
        assert_eq!(
            read(json!("2025-12-23T10:00:00Z"), Kind::Date),
            Value::Date(1_766_484_000_000)
        );
        assert_eq!(
            read(json!("2025-12-23T13:00:00.000+03:00"), Kind::Date),
            Value::Date(1_766_484_000_000)
        );
        // What isn't of the column's kind is itself.
        assert_eq!(read(json!("n/a"), Kind::Number), Value::Text("n/a".into()));
        assert_eq!(read(json!("yesterday"), Kind::Date), Value::Text("yesterday".into()));
        assert_eq!(read(json!(true), Kind::Text), Value::YesNo(true));
        assert_eq!(read(json!(null), Kind::Size), Value::Nothing);
        assert_eq!(
            read(json!("2025-12-23T10:00:00Z"), Kind::Text),
            Value::Text("2025-12-23T10:00:00Z".into())
        );
        assert_eq!(read(json!("  let a;"), Kind::Code), Value::Code("  let a;".into()));
        // Its digits aren't in groups there.
        assert_eq!(read(json!(8080), Kind::Code), Value::Code("8080".into()));
    }

    #[test]
    fn a_kind_is_what_all_values_have() {
        let kind = |values: &[Json]| {
            let values: Vec<_> = values.iter().map(|value| Value::read(value, Kind::Text)).collect();
            Kind::of(values.iter())
        };
        assert_eq!(kind(&[json!(1), json!(null), json!(2.5)]), Kind::Number);
        assert_eq!(kind(&[json!({"size": 1}), json!({"size": 2})]), Kind::Size);
        assert_eq!(kind(&[json!(null), json!({"date": 5})]), Kind::Date);
        assert_eq!(kind(&[json!({"duration": 5})]), Kind::Duration);
        assert_eq!(kind(&[json!(true), json!(false)]), Kind::YesNo);
        assert_eq!(kind(&[json!({"code": "a"}), json!({"code": ""})]), Kind::Code);
        for several in [
            &[json!(1), json!("n/a")][..],
            &[json!("a"), json!(1)],
            &[json!(1), json!({"size": 1})],
            &[json!({"chip": "new"}), json!({"file": "a"})],
            &[json!({"code": "a"}), json!("a")],
            &[json!(null)],
            &[],
        ] {
            assert_eq!(kind(several), Kind::Text, "{several:?}");
        }
    }

    #[test]
    fn an_object_says_itself_what_it_is() {
        let read = |json: Json| Value::read(&json, Kind::Text);
        assert_eq!(read(json!({"size": 1024})), Value::Size(1024));
        assert_eq!(
            read(json!({"date": "2025-12-23T10:00:00Z"})),
            Value::Date(1_766_484_000_000)
        );
        assert_eq!(read(json!({"duration": 185})), Value::Duration(185.0));
        assert_eq!(read(json!({"number": 5})), Value::Number(5.0));
        assert_eq!(read(json!({"code": "a = 5"})), Value::Code("a = 5".into()));
        // One of a later version, and what it says of it.
        assert_eq!(read(json!({"money": 5, "text": "5 €"})), Value::Text("5 €".into()));
        assert_eq!(read(json!({"money": 5})), Value::Nothing);
        assert_eq!(
            read(json!({"chip": "new", "tone": "good"})),
            Value::Chip("new".into(), Some(Tone::Good))
        );
        for no_tone in [
            json!({"chip": "left"}),
            json!({"chip": "left", "tone": "of a later version"}),
        ] {
            assert_eq!(read(no_tone), Value::Chip("left".into(), None));
        }
        let folder = |path: Option<&str>| Value::File {
            name: "Cats".into(),
            is_folder: true,
            path: path.map(str::to_owned),
        };
        assert_eq!(read(json!({"file": "Cats", "isFolder": true})), folder(None));
        let there = json!({"file": "Cats", "isFolder": true, "path": "C:\\Cats"});
        assert_eq!(read(there), folder(Some("C:\\Cats")));
        assert_eq!(read(json!({"size": {"size": 5}})), Value::Nothing);
        assert_eq!(read(json!([5])), Value::Nothing);
    }

    #[test]
    fn a_value_is_written_for_people() {
        let words = |value: Value| value.words_in(Language::En);
        assert_eq!(words(Value::Number(1_234_567.0)), "1,234,567");
        assert_eq!(words(Value::Number(-1234.5)), "-1,234.5");
        assert_eq!(words(Value::Number(999.25)), "999.25");
        assert_eq!(words(Value::Number(0.1)), "0.1");
        assert_eq!(words(Value::Number(1e21)), "1e+21");
        assert_eq!(words(Value::Size(1536)), "1.5 KB");
        assert_eq!(words(Value::Duration(3725.0)), "1:02:05");
        assert_eq!(words(Value::YesNo(false)), "No");
        assert_eq!(words(Value::Nothing), "");
        assert!(words(Value::Date(1_766_484_000_000)).contains("2025"));
    }

    #[test]
    fn a_column_is_sorted_by_what_its_values_are() {
        let mut column = vec![
            Value::Nothing,
            Value::Text("file 10".into()),
            Value::Number(10.0),
            Value::File {
                name: "file 11".into(),
                is_folder: false,
                path: None,
            },
            Value::Text("File 9".into()),
            Value::Chip("file 2".into(), None),
            Value::Code("file 3".into()),
            Value::Number(9.0),
            Value::YesNo(false),
            Value::YesNo(true),
        ];
        column.sort_by(Value::compare);
        assert_eq!(
            column,
            [
                Value::Number(9.0),
                Value::Number(10.0),
                Value::YesNo(true),
                Value::YesNo(false),
                Value::Chip("file 2".into(), None),
                Value::Code("file 3".into()),
                Value::Text("File 9".into()),
                Value::Text("file 10".into()),
                Value::File {
                    name: "file 11".into(),
                    is_folder: false,
                    path: None
                },
                Value::Nothing,
            ]
        );
    }
}
