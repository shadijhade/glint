//! Type-ahead: letters typed in the list or the grid jump to the next name that starts with them.
//!
//! What was typed is kept for 900 ms; one key pressed again and again cycles through the names that start with its
//! letter; several different letters search from the focused item itself. When no name starts with them, the same keys
//! are read as the person's other keyboards type them: R finds Report.pdf with the Arabic one on too. The time and the
//! keyboards are given to it, so it is tested without a window.

use crate::explorer::Rows;
use crate::kit::prelude::Keystroke;
use glint_model::keyboard::readings_of_keys;
use std::time::{Duration, Instant};

/// How long what was typed counts as one word.
const KEEP: Duration = Duration::from_millis(900);

/// What has been typed lately.
pub(crate) struct TypeAhead {
    /// What each key typed, in the order they were pressed.
    keys: Vec<String>,
    at: Option<Instant>,
    /// What the keys type on each of the person's keyboards.
    keyboards: fn() -> Vec<Vec<String>>,
}

/// What a key types, in lower case, when it is one for type-ahead: not Space, which previews. It can be two letters, as
/// the Arabic لا is.
pub(crate) fn letter(keystroke: &Keystroke) -> Option<String> {
    let typed = keystroke.key_char.as_deref().filter(|_| keystroke.key != "space");
    typed.map(str::to_lowercase)
}

impl TypeAhead {
    /// Nothing typed yet, for a person with these `keyboards`.
    pub(crate) fn new(keyboards: fn() -> Vec<Vec<String>>) -> Self {
        Self {
            keys: Vec::new(),
            at: None,
            keyboards,
        }
    }

    /// The key that types `key` ([`letter`]) was pressed at `now`, with the row `focus` focused: the row to jump to, if
    /// any name starts with what's typed.
    pub(crate) fn press(&mut self, key: &str, now: Instant, focus: Option<usize>, rows: &Rows) -> Option<usize> {
        if self.at.is_none_or(|at| now.saturating_duration_since(at) > KEEP) {
            self.keys.clear();
        }
        self.keys.push(key.to_owned());
        self.at = Some(now);
        // The same key repeated is a cycle through its names, from the one after the focused.
        let repeated = self.keys.iter().all(|pressed| pressed == key);
        let (typed, first) = if repeated {
            (&self.keys[..1], focus.map_or(0, |at| at + 1))
        } else {
            (self.keys.as_slice(), focus.unwrap_or(0))
        };
        let next = |start: &str| {
            (0..rows.len())
                .map(|k| (first + k) % rows.len())
                .find(|&i| rows.get(i).is_some_and(|entry| entry.lower.starts_with(start)))
        };
        next(&typed.concat()).or_else(|| {
            let readings = readings_of_keys(typed, &(self.keyboards)());
            readings.iter().find_map(|read| next(&read.to_lowercase()))
        })
    }

    /// Forgets what was typed (another folder is shown).
    pub(crate) fn clear(&mut self) {
        self.keys.clear();
        self.at = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::file;
    use crate::testing::english_and_arabic;

    const NAMES: [&str; 6] = ["alpha", "Apple", "banana", "berry", "cherry", "apricot"];

    fn rows(names: &[&str]) -> Rows {
        Rows::identity(names.iter().map(|name| file("C:\\x", name, 1, 1)).collect())
    }

    /// Nothing typed yet, on an English and an Arabic keyboard.
    fn fresh() -> TypeAhead {
        TypeAhead::new(english_and_arabic)
    }

    #[test]
    fn a_letter_jumps_to_the_next_name_that_starts_with_it() {
        let (mut t, rows) = (fresh(), rows(&NAMES));
        let now = Instant::now();
        // From nothing: the first match.
        assert_eq!(t.press("b", now, None, &rows), Some(2));
        // Typed again after a pause, from "banana": the next one.
        let later = now + Duration::from_secs(2);
        assert_eq!(t.press("b", later, Some(2), &rows), Some(3));
    }

    #[test]
    fn the_same_letter_pressed_again_cycles_and_wraps() {
        let (mut t, rows) = (fresh(), rows(&NAMES));
        let now = Instant::now();
        assert_eq!(t.press("a", now, Some(0), &rows), Some(1));
        // Quickly again: "aa" is one letter still, and cycles from the focus.
        assert_eq!(t.press("a", now + Duration::from_millis(100), Some(1), &rows), Some(5));
        // Wraps round to the first.
        assert_eq!(t.press("a", now + Duration::from_millis(200), Some(5), &rows), Some(0));
    }

    #[test]
    fn several_letters_search_from_the_focused_item_itself() {
        let (mut t, rows) = (fresh(), rows(&NAMES));
        let now = Instant::now();
        assert_eq!(t.press("a", now, None, &rows), Some(0));
        // "ap" from "alpha" (index 0): "Apple" is next, and it is also found from itself.
        assert_eq!(t.press("p", now + Duration::from_millis(300), Some(0), &rows), Some(1));
        assert_eq!(
            t.press("r", now + Duration::from_millis(500), Some(1), &rows),
            Some(5),
            "ap + r: apricot"
        );
        assert_eq!(t.press("x", now + Duration::from_millis(600), Some(5), &rows), None);
    }

    #[test]
    fn nothing_matches_and_an_empty_list_both_give_none() {
        let mut t = fresh();
        let now = Instant::now();
        assert_eq!(t.press("z", now, Some(1), &rows(&NAMES)), None);
        assert_eq!(t.press("a", now + Duration::from_secs(5), None, &Rows::empty()), None);
    }

    #[test]
    fn what_was_typed_is_forgotten_after_900_ms_and_with_the_folder() {
        let (mut t, rows) = (fresh(), rows(&NAMES));
        let now = Instant::now();
        t.press("c", now, None, &rows);
        // 901 ms later "b" starts a new word rather than making "cb".
        assert_eq!(t.press("b", now + Duration::from_millis(901), Some(4), &rows), Some(2));
        t.clear();
        assert_eq!(t.press("c", now + Duration::from_millis(902), None, &rows), Some(4));
    }

    #[test]
    fn arabic_names_match_by_their_first_letters() {
        let rows = rows(&["تقرير.pdf", "Report.txt", "صورة.jpg"]);
        assert_eq!(fresh().press("ص", Instant::now(), None, &rows), Some(2));
    }

    #[test]
    fn a_key_counts_in_any_case_and_space_is_not_for_type_ahead() {
        let typed = |keys| letter(&Keystroke::parse(keys).expect("a key"));
        assert_eq!(typed("shift-b->B").as_deref(), Some("b"));
        assert_eq!(typed("b->لا").as_deref(), Some("لا"));
        assert_eq!(typed("space-> "), None);
        assert_eq!(typed("f5"), None);
    }

    #[test]
    fn a_key_of_the_wrong_keyboard_jumps_and_goes_on_to_the_next() {
        let rows = rows(&["تقرير.pdf", "notes.txt", "Report.pdf", "Results.xlsx", "تعليمات.txt"]);
        let now = Instant::now();
        // The Arabic one is on, and R pressed; then the English one, and J.
        for (key, first, second) in [("ق", 2, 3), ("j", 0, 4)] {
            let mut t = fresh();
            assert_eq!(t.press(key, now, None, &rows), Some(first), "{key}");
            assert_eq!(t.press(key, now, Some(first), &rows), Some(second), "{key}");
            assert_eq!(t.press(key, now, Some(second), &rows), Some(first), "{key} wraps");
        }
        // Several make a word: "res".
        let mut t = fresh();
        assert_eq!(t.press("ق", now, None, &rows), Some(2));
        assert_eq!(t.press("ث", now, Some(2), &rows), Some(2));
        assert_eq!(t.press("س", now, Some(2), &rows), Some(3));
        // Nobody has another keyboard to have meant.
        assert_eq!(TypeAhead::new(Vec::new).press("ق", now, None, &rows), None);
    }

    #[test]
    fn a_name_that_starts_with_what_was_typed_wins() {
        let rows = rows(&["Report.pdf", "قائمة.txt"]);
        let now = Instant::now();
        let mut t = fresh();
        assert_eq!(t.press("ق", now, None, &rows), Some(1));
        assert_eq!(t.press("ق", now, Some(1), &rows), Some(1), "and it alone");
        assert_eq!(t.press("ث", now, Some(1), &rows), None);
    }

    #[test]
    fn a_key_that_types_two_letters_is_one_key() {
        let rows = rows(&["لائحة.txt", "banana", "لاعب.jpg", "berry"]);
        let now = Instant::now();
        let mut t = fresh();
        assert_eq!(t.press("لا", now, None, &rows), Some(0));
        assert_eq!(t.press("لا", now, Some(0), &rows), Some(2));
        // B with the English keyboard on finds its own names first.
        assert_eq!(fresh().press("b", now, None, &rows), Some(1));
        // The same two letters typed with two keys are G and H, not B.
        let rows = self::rows(&["banana", "ghost", "hibernate", "high"]);
        for (keys, found) in [(["ل", "ا"].as_slice(), 1), (&["ا", "ه", "ل", "ا"], 3)] {
            let mut t = fresh();
            let jumps = keys.iter().map(|key| t.press(key, now, None, &rows));
            assert_eq!(jumps.last(), Some(Some(found)), "{keys:?}");
        }
        assert_eq!(fresh().press("لا", now, None, &rows), Some(0));
    }

    #[test]
    fn a_key_is_read_on_every_other_keyboard_and_with_shift() {
        let now = Instant::now();
        let mut t = TypeAhead::new(|| ["r", "ق", "к"].map(|key| vec![key.to_owned()]).to_vec());
        assert_eq!(t.press("r", now, None, &rows(&["notes.txt", "кот.txt"])), Some(1));
        // G with Shift types two letters on the Arabic keyboard, and a capital on the English one.
        assert_eq!(fresh().press("لأ", now, None, &rows(&["notes.txt", "Games"])), Some(1));
    }

    #[test]
    fn a_sign_is_not_taken_for_a_letter_of_the_keyboard_that_is_on() {
        // On the Arabic keyboard these are L and F with Shift, but the English one is on and has keys for them.
        let names = rows(&["fonts", "Library.txt"]);
        for sign in ["/", "["] {
            assert_eq!(fresh().press(sign, Instant::now(), None, &names), None, "{sign}");
        }
    }
}
