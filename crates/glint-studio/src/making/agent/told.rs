//! The options of a theme in few words, as the tools tell them: made of what the Studio knows, so that none is missing.

use super::values::{BAR_PARTS, BESIDE, Beside};
use crate::making::js;
use crate::making::options::{OPTIONS, Setting, Usual, option};
use crate::making::theme::Part;

/// What an option can be, which is of another kind than a word, a number, or yes and no.
fn otherwise(key: &str) -> Option<String> {
    match key {
        "folderSign" => Some(r#"a motif such as "own:moon", "words:Hello" or an emoji, or """#.into()),
        "emblem" => Some(r#"a motif such as "own:moon" or an emoji, or """#.into()),
        "barHides" => Some(format!("a list of {}", BAR_PARTS.join(", "))),
        _ => None,
    }
}

/// What an option can be: its words with | between them, and the usual one first.
#[must_use]
pub fn values_of(key: &str, setting: &Setting) -> String {
    if let Some(said) = otherwise(key) {
        return said;
    }
    let usual = match setting.usual {
        Usual::Level(level) => return format!("0-100 ({})", js::text(level)),
        Usual::Flag(flag) => return format!("true|false ({flag})"),
        Usual::Text("") if key == "tabMarks" => "as marks",
        Usual::Text("") => "as corners",
        Usual::Text(text) => text,
    };
    format!("{} ({usual})", setting.of.as_deref().unwrap_or_default().join("|"))
}

/// The same of an option that is only named.
#[must_use]
pub fn values_by(key: &str) -> String {
    option(key).map(|setting| values_of(key, setting)).unwrap_or_default()
}

/// All options of some parts of a theme, by their keys.
#[must_use]
pub fn keys_of(parts: &[Part]) -> Vec<&'static str> {
    let own = OPTIONS.iter().filter(|(_, setting)| parts.contains(&setting.part));
    own.map(|(key, _)| *key).collect()
}

/// All options in one line for each part, for who writes a change.
#[must_use]
pub fn all_options() -> String {
    let lines = [Part::Background, Part::Shapes, Part::Files, Part::Bars].map(|part| {
        let own = OPTIONS.iter().filter(|(_, setting)| setting.part == part);
        let said = own.map(|(key, setting)| format!("{key}: {}", values_of(key, setting)));
        said.collect::<Vec<_>>().join("; ")
    });
    let beside = BESIDE.map(|(key, of)| match of {
        Beside::Font => format!("{key}: a font's name"),
        Beside::Flag => format!("{key}: true|false"),
        Beside::Of(of) => format!("{key}: {}", of.join("|")),
    });
    format!("{}.\n{}", lines.join(".\n"), beside.join("; "))
}
