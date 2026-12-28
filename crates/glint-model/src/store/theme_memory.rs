//! What is remembered of the themes somebody liked, wore and sent to the gallery.

use super::Theme;
use serde::{Deserialize, Deserializer, Serialize};

/// The most favorites. The one chosen longest ago goes first.
const MOST_FAVORITES: usize = 200;
/// The most themes that were worn lately.
const MOST_WORN: usize = 12;
/// The most themes that were sent. The one sent longest ago goes first.
const MOST_SENT: usize = 100;

/// What the theme gallery remembers. Saved as `themeMemory`, and only once there is something.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeMemory {
    /// The favorites, each by the name of its file in the community's list: the one chosen last is first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub favorites: Vec<String>,
    /// The themes that were worn, the one worn last first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub worn: Vec<Worn>,
    /// The day the newest theme was added that the gallery has shown, as `2026-12-23`: what was added later is new. Empty
    /// before it was open once.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub seen: String,
    /// The mode that the theme which is on brought with it, where it is for one alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<Brought>,
    /// The mode that the title bar's button turned Glint to while it went with Windows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turned: Option<Theme>,
    /// What this Glint sends its themes to the gallery with, once it has sent one. Whoever has it can change those.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub key: String,
    /// The themes that were sent to the gallery, the one sent last first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sent: Vec<Sent>,
}

/// A theme that was sent to the community's gallery.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sent {
    /// What it was called.
    pub name: String,
    /// The number of the pull request that it is in.
    pub number: u64,
}

/// A mode that came with a theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Brought {
    /// The one that is on since.
    pub to: Theme,
    /// The one that the person had chosen, which comes back with a theme for both.
    pub from: Theme,
}

/// A theme that was worn, and since when.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Worn {
    /// What it is called.
    pub name: String,
    /// The day it was put on, in days since 1970-01-01 where the person is.
    pub since: i64,
}

lenient_deserialize!(ThemeMemory {
    "favorites" => favorites,
    "worn" => worn,
    "seen" => seen,
    "mode" => mode,
    "turned" => turned,
    "key" => key,
    "sent" => sent,
});
lenient_deserialize!(Worn { "name" => name, "since" => since });
lenient_deserialize!(Sent { "name" => name, "number" => number });

impl ThemeMemory {
    /// The mode that the person has chosen, where Glint is in the mode `now`: that one, unless a theme brought it.
    #[must_use]
    pub fn own_mode(&self, now: Theme) -> Theme {
        self.mode
            .filter(|brought| brought.to == now)
            .map_or(now, |brought| brought.from)
    }

    /// Remembers that a theme was put on where Glint was in the mode `now`. `only`: the one mode that it is for.
    pub fn brought(&mut self, only: Option<Theme>, now: Theme) {
        let from = self.own_mode(now);
        self.mode = only.filter(|to| *to != from).map(|to| Brought { to, from });
    }

    /// Remembers that somebody chose a mode: no theme brought it, whichever it is.
    pub fn chose_mode(&mut self) {
        (self.mode, self.turned) = (None, None);
    }

    /// Remembers that somebody turned Glint to its other side from the mode `now`, and gives the mode that it is in then.
    /// They have chosen that one. But where Glint went with Windows it does so again once it is turned back to the side
    /// that Windows has: to its dark one while `windows_is_dark`.
    pub fn turn_over(&mut self, now: Theme, windows_is_dark: bool) -> Theme {
        let is_dark = match now {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::System => windows_is_dark,
        };
        let own = self.own_mode(now);
        let goes_with_windows = own == Theme::System || self.turned == Some(own);
        self.chose_mode();
        if goes_with_windows && windows_is_dark != is_dark {
            return Theme::System;
        }
        let other = if is_dark { Theme::Light } else { Theme::Dark };
        self.turned = goes_with_windows.then_some(other);
        other
    }

    /// Whether the theme in `file` is a favorite.
    #[must_use]
    pub fn is_favorite(&self, file: &str) -> bool {
        self.favorites.iter().any(|favorite| favorite == file)
    }

    /// Makes the theme in `file` a favorite, or no longer one.
    pub fn toggle_favorite(&mut self, file: &str) {
        if self.is_favorite(file) {
            self.favorites.retain(|favorite| favorite != file);
        } else if !file.is_empty() {
            self.favorites.insert(0, file.to_owned());
            self.favorites.truncate(MOST_FAVORITES);
        }
    }

    /// Remembers that the theme called `name` was put on that `day`. One that was worn for less than a day before is
    /// forgotten: it was only tried.
    pub fn wore(&mut self, name: &str, day: i64) {
        let last = self.worn.first();
        if name.is_empty() || last.is_some_and(|last| last.name == name) {
            return;
        }
        if last.is_some_and(|last| last.since >= day) {
            self.worn.remove(0);
        }
        // It goes on where the theme before that was the same one.
        if self.worn.first().is_some_and(|last| last.name == name) {
            return;
        }
        self.worn.insert(
            0,
            Worn {
                name: name.to_owned(),
                since: day,
            },
        );
        self.worn.truncate(MOST_WORN);
    }

    /// The theme called `name` as it was sent last, whatever the case.
    #[must_use]
    pub fn sent_as(&self, name: &str) -> Option<&Sent> {
        let name = name.to_lowercase();
        self.sent.iter().find(|sent| sent.name.to_lowercase() == name)
    }

    /// Remembers that the theme called `name` was sent, and is in the pull request with this `number`.
    pub fn has_sent(&mut self, name: &str, number: u64) {
        let known = name.to_lowercase();
        self.sent.retain(|sent| sent.name.to_lowercase() != known);
        let name = name.to_owned();
        self.sent.insert(0, Sent { name, number });
        self.sent.truncate(MOST_SENT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worn(memory: &ThemeMemory) -> Vec<(&str, i64)> {
        memory
            .worn
            .iter()
            .map(|worn| (worn.name.as_str(), worn.since))
            .collect()
    }

    #[test]
    fn a_theme_worn_for_a_day_is_remembered_and_one_tried_is_not() {
        let mut memory = ThemeMemory::default();
        memory.wore("Metro", 10);
        memory.wore("Sumi", 12);
        memory.wore("Loud", 12);
        assert_eq!(worn(&memory), [("Loud", 12), ("Metro", 10)]);
        memory.wore("Loud", 13);
        assert_eq!(worn(&memory), [("Loud", 12), ("Metro", 10)], "it is the same time");
        memory.wore("Sumi", 14);
        memory.wore("Loud", 14);
        assert_eq!(worn(&memory), [("Loud", 12), ("Metro", 10)], "back on the same day");
        for day in 20..60 {
            memory.wore(&format!("Theme {day}"), day);
        }
        assert_eq!(memory.worn.len(), MOST_WORN);
        assert_eq!(worn(&memory)[0], ("Theme 59", 59));
    }

    #[test]
    fn the_mode_a_theme_brought_goes_with_it() {
        let mut memory = ThemeMemory::default();
        assert_eq!(memory.own_mode(Theme::System), Theme::System);
        // One for the light, one for the dark, and then one for both.
        memory.brought(Some(Theme::Light), Theme::System);
        assert_eq!(memory.own_mode(Theme::Light), Theme::System);
        memory.brought(Some(Theme::Dark), Theme::Light);
        assert_eq!(memory.own_mode(Theme::Dark), Theme::System);
        assert_eq!(memory.own_mode(Theme::Light), Theme::Light, "it was chosen since");
        let saved = serde_json::to_string(&memory).unwrap();
        assert_eq!(saved, r#"{"mode":{"to":"dark","from":"system"}}"#);
        assert_eq!(serde_json::from_str::<ThemeMemory>(&saved).unwrap(), memory);
        memory.brought(None, Theme::Dark);
        assert_eq!(memory, ThemeMemory::default());
        // Whoever has it dark already has nothing brought.
        memory.brought(Some(Theme::Dark), Theme::Dark);
        assert_eq!(memory.mode, None);
        // Nor has whoever chose it after a theme had brought it.
        memory.brought(Some(Theme::Dark), Theme::Light);
        memory.chose_mode();
        assert_eq!(memory.own_mode(Theme::Dark), Theme::Dark);
    }

    #[test]
    fn a_glint_that_went_with_windows_does_so_again_once_it_is_turned_back() {
        let mut memory = ThemeMemory::default();
        for windows_is_dark in [false, true] {
            let other = if windows_is_dark { Theme::Light } else { Theme::Dark };
            assert_eq!(memory.turn_over(Theme::System, windows_is_dark), other);
            let saved = serde_json::to_string(&memory).unwrap();
            assert_eq!(serde_json::from_str::<ThemeMemory>(&saved).unwrap(), memory, "{saved}");
            assert_eq!(memory.turn_over(other, windows_is_dark), Theme::System);
            assert_eq!(memory, ThemeMemory::default());
        }
        // Windows turned dark meanwhile: Glint is on that side already.
        assert_eq!(memory.turn_over(Theme::System, false), Theme::Dark);
        assert_eq!(memory.turn_over(Theme::Dark, true), Theme::Light);
        assert_eq!(memory.turn_over(Theme::Light, true), Theme::System);
        // Whoever has chosen one of the two has the other one then, and never what Windows has.
        assert_eq!(memory.turn_over(Theme::Light, true), Theme::Dark);
        assert_eq!(memory.turn_over(Theme::Dark, false), Theme::Light);
        assert_eq!(memory.turn_over(Theme::System, false), Theme::Dark);
        memory.chose_mode();
        assert_eq!(
            memory.turn_over(Theme::Dark, false),
            Theme::Light,
            "it was chosen since"
        );
    }

    #[test]
    fn a_mode_that_a_theme_brought_is_turned_back_to_the_one_that_was_chosen() {
        let mut memory = ThemeMemory::default();
        memory.brought(Some(Theme::Dark), Theme::System);
        assert_eq!(memory.turn_over(Theme::Dark, false), Theme::System);
        assert_eq!(memory.mode, None, "it is what they want now");
        // The other way around: a theme comes after it.
        assert_eq!(memory.turn_over(Theme::System, false), Theme::Dark);
        memory.brought(Some(Theme::Light), Theme::Dark);
        assert_eq!(memory.own_mode(Theme::Light), Theme::Dark);
        assert_eq!(memory.turn_over(Theme::Light, false), Theme::Dark);
        assert_eq!(memory.turn_over(Theme::Dark, false), Theme::System);
    }

    #[test]
    fn a_favorite_is_one_until_it_is_pressed_again() {
        let mut memory = ThemeMemory::default();
        memory.toggle_favorite("metro.json");
        memory.toggle_favorite("sumi.json");
        memory.toggle_favorite("");
        assert_eq!(memory.favorites, ["sumi.json", "metro.json"]);
        assert!(memory.is_favorite("metro.json"));
        memory.toggle_favorite("metro.json");
        assert_eq!(memory.favorites, ["sumi.json"]);
    }

    #[test]
    fn a_theme_that_was_sent_is_known_by_its_name() {
        let mut memory = ThemeMemory::default();
        assert_eq!(memory.sent_as("Harbor"), None);
        memory.has_sent("Harbor", 4);
        memory.has_sent("Metro", 5);
        // It was sent once more, after the first was closed.
        memory.has_sent("HARBOR", 9);
        assert_eq!(memory.sent_as("harbor").map(|sent| sent.number), Some(9));
        let saved = serde_json::to_string(&memory).unwrap();
        assert_eq!(
            saved,
            r#"{"sent":[{"name":"HARBOR","number":9},{"name":"Metro","number":5}]}"#
        );
        assert_eq!(serde_json::from_str::<ThemeMemory>(&saved).unwrap(), memory);
        for number in 10..500 {
            memory.has_sent(&format!("Theme {number}"), number);
        }
        assert_eq!((memory.sent.len(), memory.sent[0].number), (MOST_SENT, 499));
    }

    #[test]
    fn what_cannot_be_read_costs_only_itself() {
        let saved = r#"{"favorites":["a.json"],"worn":[{"name":"Metro","since":"Monday"}],"seen":7}"#;
        let memory: ThemeMemory = serde_json::from_str(saved).unwrap();
        assert_eq!(memory.favorites, ["a.json"]);
        assert_eq!(worn(&memory), [("Metro", 0)]);
        assert_eq!(memory.seen, "");
        assert_eq!(serde_json::to_string(&ThemeMemory::default()).unwrap(), "{}");
    }
}
