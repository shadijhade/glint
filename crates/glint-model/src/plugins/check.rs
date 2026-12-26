//! What is found when a plugin is looked at while it is being made: a line of JSON for each step, once it is made.
//! `glint_core::plugins` looks, as the marketplace does before it takes a plugin (`plugin-sdk/check`).

use super::wire::Spot;
use crate::english;
use crate::text::shortened;
use serde::Deserialize;

/// The most faults that are kept of a step: one mistake can make many.
const MOST_FAULTS: usize = 200;

/// The most characters of what a fault says, and of what tests printed.
const LONGEST_TEXT: usize = 8_000;

/// Something that is looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    /// Its files, with its icon and its page.
    Files,
    /// Its `plugin.json`.
    Manifest,
    /// Its card in the marketplace: a description that fits there, and a picture.
    Card,
    /// What it says is new.
    News,
    /// The code: what it imports, and the names in it.
    Code,
    /// Whether the types fit.
    Types,
    /// Whether it starts, and has the functions that its `plugin.json` names.
    Start,
    /// Its tests.
    Tests,
}

impl Step {
    /// All of them, in the order that they are made in.
    pub const ALL: [Self; 8] = [
        Self::Files,
        Self::Manifest,
        Self::Card,
        Self::News,
        Self::Code,
        Self::Types,
        Self::Start,
        Self::Tests,
    ];

    /// What it is called in the check.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Files => "files",
            Self::Manifest => "manifest",
            Self::Card => "card",
            Self::News => "news",
            Self::Code => "code",
            Self::Types => "types",
            Self::Start => "start",
            Self::Tests => "tests",
        }
    }

    /// What is looked at, in English.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Files => english!("Files"),
            Self::Manifest => super::MANIFEST,
            Self::Card => english!("Description and picture"),
            Self::News => english!("What's new"),
            Self::Code => english!("Code"),
            Self::Types => english!("Types"),
            Self::Start => english!("Start"),
            Self::Tests => english!("Tests"),
        }
    }
}

/// Something that is wrong with a plugin.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Deserialize)]
pub struct Wrong {
    /// What, for who writes it. It is in English, as code is.
    pub text: String,
    /// The file that it is in, from the plugin's folder on.
    pub file: Option<String>,
    /// The number of the line there, from 1 on.
    pub line: Option<u32>,
    /// The number of the character in it.
    pub column: Option<u32>,
}

impl Wrong {
    /// Where to look at it, when it is in a file.
    #[must_use]
    pub fn spot(&self) -> Option<Spot> {
        Some(Spot {
            file: self.file.clone()?,
            line: self.line.unwrap_or(1),
            column: self.column.unwrap_or(1),
        })
    }

    /// Where it is, for people: `main.ts:12`.
    #[must_use]
    pub fn place(&self) -> Option<String> {
        let file = self.file.as_deref()?;
        Some(match self.line {
            Some(line) => format!("{file}:{line}"),
            None => file.to_owned(),
        })
    }
}

/// A step that was made.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Looked {
    /// Which one.
    #[serde(rename = "name")]
    pub step: Step,
    /// What was found.
    pub faults: Vec<Wrong>,
    /// How many tests are fine.
    pub passed: Option<usize>,
    /// What the tests printed, when not all of them are.
    pub printed: Option<String>,
}

impl Looked {
    /// The step that `line` tells of. `None` when it is none that this version of Glint knows.
    #[must_use]
    pub fn read(line: &str) -> Option<Self> {
        let mut looked: Self = serde_json::from_str(line).ok()?;
        looked.faults.truncate(MOST_FAULTS);
        let texts = looked.faults.iter_mut().map(|wrong| &mut wrong.text);
        for text in texts.chain(looked.printed.as_mut()) {
            *text = shortened(text, LONGEST_TEXT).into_owned();
        }
        Some(looked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Looked {
        Looked::read(line).unwrap_or_else(|| panic!("{line}"))
    }

    #[test]
    fn a_step_says_what_is_wrong_and_where() {
        let looked = read(
            r#"{"name":"types","faults":[
                {"text":"Type 'string' is not assignable","file":"src/a.ts","line":12,"column":5},
                {"text":"It has no icon","file":"icon.svg"},
                {"text":"It has no plugin.json"}]}"#,
        );
        assert_eq!(looked.step, Step::Types);
        assert_eq!((looked.passed, looked.printed), (None, None));
        let places: Vec<_> = looked.faults.iter().map(Wrong::place).collect();
        assert_eq!(
            places,
            [Some("src/a.ts:12".to_owned()), Some("icon.svg".to_owned()), None]
        );
        let spots: Vec<_> = looked
            .faults
            .iter()
            .map(|wrong| wrong.spot().map(|spot| spot.to_string()))
            .collect();
        assert_eq!(
            spots,
            [Some("src/a.ts:12:5".to_owned()), Some("icon.svg:1:1".to_owned()), None]
        );
    }

    #[test]
    fn tests_say_how_many_are_fine() {
        let looked = read(r#"{"name":"tests","passed":3,"faults":[],"printed":"a"}"#);
        assert_eq!((looked.step, looked.passed), (Step::Tests, Some(3)));
        assert_eq!(looked.printed.as_deref(), Some("a"));
    }

    #[test]
    fn a_later_checks_steps_are_passed_over() {
        for line in ["", "Warning", "{}", r#"{"name":"spelling","faults":[]}"#] {
            assert_eq!(Looked::read(line), None, "{line}");
        }
    }

    #[test]
    fn there_is_an_end_to_what_is_kept() {
        let faults = vec![serde_json::json!({"text": "a".repeat(LONGEST_TEXT + 1)}); MOST_FAULTS + 1];
        let looked = read(&serde_json::json!({"name": "code", "faults": faults}).to_string());
        assert_eq!(looked.faults.len(), MOST_FAULTS);
        assert!(looked.faults[0].text.chars().count() <= LONGEST_TEXT);
    }

    #[test]
    fn each_step_has_its_name_in_the_check() {
        for step in Step::ALL {
            let line = serde_json::json!({"name": step.id(), "faults": []}).to_string();
            assert_eq!(read(&line).step, step);
        }
    }
}
