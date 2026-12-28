//! The keys of Glint's commands in its texts: in a menu, a tooltip or a sentence, and drawn as the caps of keys.
//!
//! They are the keys in use ([`crate::shortcuts`]), so no text names one that a person has given another command in
//! Settings.

use crate::kit::prelude::*;
use crate::{i18n, shortcuts, theme};
use glint_model::keys::{Keys, name_of};

/// `keys` as menus word them: "Ctrl+Shift+C", and "Del" as File Explorer's menu has it.
#[must_use]
pub fn key_text(keys: &Keys) -> String {
    renamed(keys, |key| (key == "delete").then_some("Del"))
}

/// `keys` as a list of shortcuts words them, with the arrows that are on the keys: "Ctrl+Shift+R", "Alt+←".
#[must_use]
pub fn key_label(keys: &Keys) -> String {
    renamed(keys, |key| match key {
        "left" => Some("←"),
        "right" => Some("→"),
        "up" => Some("↑"),
        "down" => Some("↓"),
        "escape" => Some("Esc"),
        _ => None,
    })
}

/// `keys` with another name for the key itself, where `other` has one.
fn renamed(keys: &Keys, other: fn(&str) -> Option<&'static str>) -> String {
    let text = keys.to_string();
    let held = text.strip_suffix(&name_of(&keys.key));
    match held.zip(other(&keys.key)) {
        Some((held, key)) => format!("{held}{key}"),
        None => text,
    }
}

/// The keys to show for the command that `action` runs, as menus word them. None when it has none.
#[must_use]
pub fn keys_of(action: &dyn Action) -> Option<SharedString> {
    shortcuts::key_of(action).map(|keys| key_text(&keys).into())
}

/// A text with the keys of commands in it, such as a tooltip: `template` translated ("Cut ({0})" is a catalog's text, so
/// the keys can stand where the language puts them), then `{0}`, `{1}`… replaced by those of the commands that `actions`
/// run. What it says about a command without keys goes, or it says the command's name in their place
/// ([`glint_model::i18n::with_keys`]).
pub fn keyed(template: &'static str, actions: &[&dyn Action]) -> SharedString {
    keyed_with(template, actions, &[])
}

/// [`keyed`] with `{name}` placeholders (a count, a file's name) too. Keys and values are filled in one pass, as `t!`
/// fills them, so a value with braces in it (a file named `x{b}.txt`) is never filled in again.
pub fn keyed_with(template: &'static str, actions: &[&dyn Action], vars: &[(&str, &str)]) -> SharedString {
    let keys = actions.iter().map(|action| match shortcuts::key_of(*action) {
        Some(keys) => Ok(key_text(&keys)),
        None => Err(shortcuts::command_of(*action)
            .map(|command| i18n::quoted(&command.label()))
            .unwrap_or_default()),
    });
    glint_model::i18n::with_keys(i18n::language(), template, &keys.collect::<Vec<_>>(), vars).into()
}

/// Whether a command is about every one of these `words`, which are in lower case: what it does has a word that starts
/// with it, as it is `shown` or in `english`, or it is one of its `keys` ("k", "shift") or a part of a combination
/// ("ctrl+s").
#[must_use]
pub fn is_about(words: &[String], shown: &str, english: &str, keys: &[String]) -> bool {
    let (shown, english) = (shown.to_lowercase(), english.to_lowercase());
    let starts = |text: &str, word: &str| text.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(word));
    let keys: Vec<String> = keys.iter().map(|label| label.to_lowercase()).collect();
    words.iter().all(|word| {
        // Chinese puts no spaces between its words, and Arabic puts the article on them.
        let said = starts(&english, word) || (shown != english && shown.contains(word.as_str()));
        let pressed = keys.iter().any(|label| {
            parts(label).any(|key| key == word) || (word.chars().count() > 1 && label.contains(word.as_str()))
        });
        said || pressed
    })
}

/// The keys of a combination, one at a time: "Ctrl", "Shift" and "R" of "Ctrl+Shift+R". The plus itself can be the last.
fn parts(label: &str) -> impl Iterator<Item = &str> {
    let (rest, plus) = match label.strip_suffix("++") {
        Some(rest) => (rest, Some("+")),
        None => (label, None),
    };
    rest.split('+').chain(plus)
}

/// One key, drawn as the cap of a key.
fn key_cap(key: &str, t: &theme::Tokens) -> Div {
    row()
        .flex_none()
        .justify_center()
        .h(space(5.5))
        .min_w(space(5.5))
        .px(space(1.5))
        .rounded(theme::size::RADIUS_SM)
        .border_1()
        .border_b_2()
        .border_color(t.border)
        .bg(t.muted.opacity(0.5))
        .text_size(theme::size::XS)
        .text_color(t.foreground)
        .child(key.to_string())
}

/// Keys pressed together. They stand left to right in Arabic too, as "Ctrl+Shift+R" is said.
#[must_use]
pub fn combination(label: &str, t: &theme::Tokens) -> Div {
    row()
        .flex_none()
        .gap(space(1.))
        .children(parts(label).map(|key| key_cap(key, t)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{actions, testing};
    use gpui_kit::TestAppContext;

    #[test]
    fn keys_read_the_way_menus_and_the_list_of_shortcuts_word_them() {
        for (stroke, in_a_menu, in_the_list) in [
            ("ctrl-shift-c", "Ctrl+Shift+C", "Ctrl+Shift+C"),
            ("delete", "Del", "Delete"),
            ("shift-delete", "Shift+Del", "Shift+Delete"),
            ("f2", "F2", "F2"),
            ("alt-enter", "Alt+Enter", "Alt+Enter"),
            ("ctrl--", "Ctrl+-", "Ctrl+-"),
            ("ctrl-=", "Ctrl+=", "Ctrl+="),
            ("ctrl-`", "Ctrl+`", "Ctrl+`"),
            ("space", "Space", "Space"),
            ("alt-left", "Alt+Left", "Alt+←"),
            ("ctrl-alt-shift-up", "Ctrl+Alt+Shift+Up", "Ctrl+Alt+Shift+↑"),
            ("ctrl-pagedown", "Ctrl+PageDown", "Ctrl+PageDown"),
            ("escape", "Escape", "Esc"),
        ] {
            let keys = Keys::of_stroke(stroke);
            assert_eq!(
                (key_text(&keys).as_str(), key_label(&keys).as_str()),
                (in_a_menu, in_the_list)
            );
        }
    }

    #[test]
    fn a_combination_is_drawn_key_by_key() {
        let keys = |label: &'static str| parts(label).collect::<Vec<_>>();
        assert_eq!(keys("Ctrl+Shift+R"), ["Ctrl", "Shift", "R"]);
        assert_eq!(keys("F5"), ["F5"]);
        assert_eq!(keys("Ctrl+-"), ["Ctrl", "-"]);
        assert_eq!(keys("Ctrl++"), ["Ctrl", "+"]);
        assert_eq!(keys("Ctrl+Alt+← → ↑ ↓"), ["Ctrl", "Alt", "← → ↑ ↓"]);
    }

    #[gpui_kit::test]
    fn a_text_says_the_keys_in_use_and_nothing_of_a_command_without_any(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(|cx| {
            testing::init(cx);
            let tip = || keyed("Cut ({0})", &[&actions::Cut]);
            let line = || {
                keyed_with(
                    "Copy {n} with {0}, {1} pastes it",
                    &[&actions::Copy, &actions::Paste],
                    &[("n", "{0}")],
                )
            };
            assert_eq!(
                (tip(), line()),
                ("Cut (Ctrl+X)".into(), "Copy {0} with Ctrl+C, Ctrl+V pastes it".into())
            );
            testing::choose_keys(cx, r#"{"Cut":[],"Copy":["Alt+C","F9"],"Paste":[]}"#);
            assert_eq!(
                (tip(), line()),
                ("Cut".into(), "Copy {0} with Alt+C, “Paste” pastes it".into())
            );
            assert_eq!(keys_of(&actions::Cut), None);
            assert_eq!(keys_of(&actions::Copy).as_deref(), Some("Alt+C"));
        });
    }
}
