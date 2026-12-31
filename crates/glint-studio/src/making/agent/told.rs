//! The options of a theme in few words, as the tools tell them: made of what the Studio knows, so that none is missing.

use super::values::{BAR_PARTS, Beside, all_beside};
use crate::making::js;
use crate::making::options::{Setting, Usual, option, options};
use crate::making::theme::Part;
use crate::making::wholes::Takes;
use glint_model::style::Speck;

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
        Usual::Text("") if key.starts_with("cornerShape") => "as cornerShape",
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

/// What can stand in one place of what is more than one choice, in few words.
#[must_use]
pub fn said_of(takes: &Takes) -> String {
    let each = |all: &[Takes], between: &str| all.iter().map(said_of).collect::<Vec<_>>().join(between);
    match takes {
        Takes::Word(all) => all.join("|"),
        Takes::Whole(least, most) => format!("{least} to {most}"),
        Takes::Hour => "0 to 24".into(),
        Takes::Flag => "true|false".into(),
        Takes::Color => r##""#rrggbb""##.into(),
        Takes::Fill => "a color or a blend".into(),
        Takes::Ink => r##""#rrggbb" or a color of the window by its name"##.into(),
        Takes::Mote => {
            let shapes: Vec<&str> = Speck::ALL.iter().map(|speck| speck.slot()).collect();
            format!("{}, or a motif such as \"own:leaf\"", shapes.join("|"))
        }
        Takes::Motif => r#"a motif such as "own:leaf""#.into(),
        Takes::Drawing => r#"one of the theme's drawings, "own:head-music""#.into(),
        Takes::Steps => "a list of steps".into(),
        Takes::Row(all) => format!("[{}]", each(all, ", ")),
        Takes::List(of, 0, most) => format!("a list of up to {most}, each {}", said_of(of)),
        Takes::List(of, least, most) => format!("a list of {least} to {most}, each {}", said_of(of)),
        Takes::Object(object) => {
            let names: Vec<&str> = object.fields.iter().map(|(name, _)| *name).collect();
            format!("{{ {} }}", names.join(", "))
        }
        Takes::Effect(object) => format!("true, or {}", said_of(&Takes::Object(object.clone()))),
        Takes::Either(ways) => each(ways, " or "),
    }
}

/// All options of some parts of a theme, by their keys.
#[must_use]
pub fn keys_of(parts: &[Part]) -> Vec<&'static str> {
    let own = options().iter().filter(|(_, setting)| parts.contains(&setting.part));
    own.map(|(key, _)| *key).collect()
}

/// All options in one line for each part, for who writes a change.
#[must_use]
pub fn all_options() -> String {
    let lines = [Part::Background, Part::Shapes, Part::Files, Part::Bars].map(|part| {
        let own = options().iter().filter(|(_, setting)| setting.part == part);
        let said = own.map(|(key, setting)| format!("{key}: {}", values_of(key, setting)));
        said.collect::<Vec<_>>().join("; ")
    });
    let beside = all_beside().iter().map(|(key, of)| match of {
        Beside::Font => format!("{key}: a font's name"),
        Beside::Flag => format!("{key}: true|false"),
        Beside::Of(of) => format!("{key}: {}", of.join("|")),
    });
    format!("{}.\n{}", lines.join(".\n"), beside.collect::<Vec<_>>().join("; "))
}
