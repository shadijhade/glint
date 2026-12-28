//! Type-ahead: letters typed in the list or the grid jump to the next name that starts with them, else to the next with
//! a later word that does.
//!
//! What was typed is kept for 900 ms; one key pressed again and again cycles through the names of its letter; several
//! different letters search from the focused item itself. When no name has them, the same keys are read as the person's
//! other keyboards type them: R finds Report.pdf with the Arabic one on too. What nothing matches is said at the foot
//! of the files. The keyboards are given to it, so it is tested without the PC's own.

use super::whereabouts::remark;
use crate::explorer::Rows;
use crate::kit::prelude::*;
use crate::kit::{Arrival, arrives, leaves, one_line};
use crate::{actions, shortcuts, t};
use glint_model::entries::FileEntry;
use glint_model::keyboard::readings_of_keys;
use glint_model::keys::Keys;
use glint_model::paths::extension_start;
use glint_model::text::{fold, fold_lower};
use glint_win::locale::decomposed;
use std::time::{Duration, Instant};

/// How long what was typed counts as one word.
const KEEP: Duration = Duration::from_millis(900);

/// How long it is said that nothing matches.
const SAID: Duration = Duration::from_secs(2);

/// What has been typed lately. It draws the line that says when nothing matches.
pub(crate) struct TypeAhead {
    /// What each key typed, in the order they were pressed.
    keys: Vec<String>,
    at: Option<Instant>,
    /// What the keys type on each of the person's keyboards.
    keyboards: fn() -> Vec<Vec<String>>,
    /// What was typed last and no name has, for as long as that is said.
    missed: Option<SharedString>,
    /// Ends that.
    quiet: Option<Task<()>>,
    /// The rows that were searched last ([`Rows::id`]).
    rows: u64,
}

/// Whether a later word of the item's name starts with `typed`, as in "2024 Budget.xlsx" for "budget". The extension is
/// no word.
fn has_word(item: &FileEntry, typed: &str) -> bool {
    let name = fold_lower(&item.lower);
    let end = extension_start(&name, item.dir).unwrap_or(name.len());
    name.match_indices(typed).any(|(at, _)| {
        let before = name
            .split_at_checked(at)
            .and_then(|(before, _)| before.chars().next_back());
        at < end && before.is_some_and(|sign| !sign.is_alphanumeric())
    })
}

/// What a key types, in lower case, when it is one for type-ahead: not Space, which has a binding of its own
/// ([`TypeAhead::takes_space`]), and not an accent that the next letter gets. It can be two letters, as the Arabic لا is.
///
/// The key has to go on to Windows, which only then puts the two together, and has no accent left for the letter after.
pub(crate) fn letter(event: &KeyDownEvent) -> Option<String> {
    let key = &event.keystroke;
    let typed = key.key_char.as_deref();
    let typed = typed.filter(|_| key.key != "space" && !event.prefer_character_input);
    typed.map(str::to_lowercase)
}

/// Whether Space alone shows Quick Look, as it does until a person gives that other keys. An action isn't told which of its
/// keys was pressed, and only a space goes on with a name that is being typed.
pub(crate) fn space_looks() -> bool {
    shortcuts::keys_of(&actions::QuickLook).contains(&Keys::of_stroke("space"))
}

impl TypeAhead {
    /// Nothing typed yet, for a person with these `keyboards`.
    pub(crate) fn new(keyboards: fn() -> Vec<Vec<String>>) -> Self {
        Self {
            keys: Vec::new(),
            at: None,
            keyboards,
            missed: None,
            quiet: None,
            rows: 0,
        }
    }

    /// The key that types `key` ([`letter`]) was pressed, with the row `focus` focused: the row to jump to. Where there
    /// is none, the view says so for a moment.
    pub(crate) fn typed(
        &mut self,
        key: &str,
        focus: Option<usize>,
        rows: &Rows,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let before = self.missed.clone();
        let found = self.press(key, cx.background_executor().now(), focus, rows);
        self.quiet = self.missed.is_some().then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SAID).await;
                this.update(cx, |this, cx| {
                    this.missed = None;
                    cx.notify();
                })
                .ok();
            })
        });
        if before != self.missed {
            cx.notify();
        }
        found
    }

    /// The key that types `key` was pressed at `now`, with the row `focus` focused: the row to jump to, if any name has
    /// what's typed.
    fn press(&mut self, key: &str, now: Instant, focus: Option<usize>, rows: &Rows) -> Option<usize> {
        if self.at.is_none_or(|at| now.saturating_duration_since(at) > KEEP) {
            self.keys.clear();
        }
        // What no name has, none has with more letters either, and there can be 100,000 names to look at.
        let still_none = !self.keys.is_empty() && self.missed.is_some() && self.rows == rows.id();
        self.rows = rows.id();
        self.keys.push(key.to_owned());
        self.at = Some(now);
        // The same key repeated is a cycle through its names, from the one after the focused.
        let repeated = self.keys.iter().all(|pressed| pressed == key);
        let (typed, first) = if repeated {
            (&self.keys[..1], focus.map_or(0, |at| at + 1))
        } else {
            (self.keys.as_slice(), focus.unwrap_or(0))
        };
        let found = if still_none {
            None
        } else {
            self.find(typed, first, rows)
        };
        self.missed = (found.is_none() && !rows.is_empty()).then(|| typed.concat().into());
        found
    }

    /// The next row, from `first` on and round the end, whose name has what the keys `typed`.
    fn find(&self, typed: &[String], first: usize, rows: &Rows) -> Option<usize> {
        let find = |fits: &dyn Fn(&FileEntry) -> bool| {
            (0..rows.len())
                .map(|k| (first + k) % rows.len())
                .find(|&i| rows.get(i).is_some_and(fits))
        };
        // An i finds İ and ı, as a search's does.
        let next = |typed: &str| {
            let typed = &*fold(typed);
            find(&|item| fold_lower(&item.lower).starts_with(typed)).or_else(|| find(&|item| has_word(item, typed)))
        };
        let word = typed.concat();
        // A Mac writes a letter and its mark as two characters, which look the same.
        let as_a_mac = || decomposed(&word).and_then(|word| next(&word));
        next(&word).or_else(as_a_mac).or_else(|| {
            let readings = readings_of_keys(typed, &(self.keyboards)());
            readings.iter().find_map(|read| next(read))
        })
    }

    /// Whether Space is a part of the name being typed: a name goes on with it. At any other time Space does what
    /// it does in the view.
    pub(crate) fn takes_space(&self, rows: &Rows, cx: &App) -> bool {
        let now = cx.background_executor().now();
        let is_typing = self.at.is_some_and(|at| now.saturating_duration_since(at) <= KEEP) && !self.keys.is_empty();
        if !is_typing || self.missed.is_some() {
            return false;
        }
        let typed: Vec<String> = self.keys.iter().cloned().chain([" ".to_owned()]).collect();
        self.find(&typed, 0, rows).is_some()
    }

    /// Forgets what was typed (another folder is shown).
    pub(crate) fn clear(&mut self) {
        self.keys.clear();
        self.at = None;
        self.missed = None;
    }
}

impl Render for TypeAhead {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let line = self.missed.clone().map(|typed| {
            let said = t!("Nothing matches “{query}”", query = typed);
            let line = remark("type-ahead-missed", said.clone(), cx)
                .max_w(relative(0.9))
                .child(one_line("type-ahead-words", said))
                .test_support();
            leaves("type-ahead-leaves", arrives("type-ahead-in", line, Arrival::fade()))
        });
        row_start()
            .absolute()
            .bottom(space(3.))
            .left_0()
            .right_0()
            .justify_center()
            .children(line)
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

    fn down(keys: &'static str) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: Keystroke::parse(keys).expect("a key"),
            is_held: false,
            prefer_character_input: false,
        }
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
        assert_eq!(t.missed.as_deref(), Some("z"));
        assert_eq!(t.press("a", now + Duration::from_secs(5), None, &Rows::empty()), None);
        assert_eq!(t.missed, None, "an empty folder says so itself");
    }

    #[test]
    fn a_word_that_no_name_has_goes_on_until_the_rows_are_others() {
        let (mut t, few) = (fresh(), rows(&NAMES));
        let now = Instant::now();
        assert_eq!(t.press("x", now, None, &few), None);
        assert_eq!(t.press("a", now, None, &few), None);
        assert_eq!(t.missed.as_deref(), Some("xa"), "no a is looked for");
        let more = rows(&["alpha", "xavier"]);
        assert_eq!(t.press("v", now, None, &more), Some(1));
        assert_eq!(t.press("v", now + KEEP * 2, None, &few), None);
        assert_eq!(t.press("b", now + KEEP * 4, None, &few), Some(2), "another word");
    }

    #[test]
    fn a_later_word_is_found_where_no_name_starts_with_it() {
        let names = [
            "2024 Budget.xlsx",
            "Notes_budget-old.txt",
            "Big plans",
            "debug.log",
            "scan.bud",
            "(b) list",
        ];
        let (mut t, rows) = (fresh(), rows(&names));
        let now = Instant::now();
        // Names that start with it come first, and then only a word's start counts, of the name without its extension.
        assert_eq!(t.press("b", now, None, &rows), Some(2));
        assert_eq!(t.press("u", now, Some(2), &rows), Some(0));
        assert_eq!(t.press("d", now, Some(0), &rows), Some(0), "found from itself");
        let word = |typed: &str, focus| {
            let mut t = fresh();
            let jumps = typed.chars().map(|key| t.press(&key.to_string(), now, focus, &rows));
            jumps.last().flatten()
        };
        assert_eq!(word("bud", Some(1)), Some(1));
        assert_eq!(word("bud", Some(2)), Some(0), "the next one, round the end");
        assert_eq!(word("budget.x", None), Some(0), "typed on into the extension");
        assert_eq!(word("bug", None), None);
        // One key goes from one to the next.
        assert_eq!(t.press("o", now + KEEP * 2, None, &rows), Some(1));
        assert_eq!(t.press("p", now + KEEP * 4, None, &rows), Some(2));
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
    fn a_name_is_found_by_an_i_with_or_without_its_dot() {
        let rows = rows(&["alpha", "IŞIK.txt", "İstanbul.txt", "eski ILIK.txt"]);
        let word = |typed: &str| {
            let mut t = fresh();
            let jumps = typed
                .chars()
                .map(|key| t.press(&key.to_string(), Instant::now(), None, &rows));
            jumps.last().flatten()
        };
        assert_eq!([word("ış"), word("is"), word("ılı")], [Some(1), Some(2), Some(3)]);
    }

    #[test]
    fn a_letter_with_a_mark_finds_a_name_that_a_mac_wrote() {
        let rows = rows(&["alpha", "ultra", "U\u{0308}bersicht.pdf"]);
        assert_eq!(fresh().press("ü", Instant::now(), None, &rows), Some(2));
    }

    #[test]
    fn a_key_counts_in_any_case_and_space_is_not_for_type_ahead() {
        let typed = |keys| letter(&down(keys));
        assert_eq!(typed("shift-b->B").as_deref(), Some("b"));
        assert_eq!(typed("b->لا").as_deref(), Some("لا"));
        assert_eq!(typed("space-> "), None);
        assert_eq!(typed("f5"), None);
    }

    #[test]
    fn an_accent_is_typed_with_its_letter() {
        // Windows gives the accent key by itself first, and then the letter with it.
        let accent = KeyDownEvent {
            prefer_character_input: true,
            ..down("´->´")
        };
        assert_eq!(letter(&accent), None);
        let (mut t, rows) = (fresh(), rows(&["alba.txt", "árbol.txt"]));
        let now = Instant::now();
        for keys in ["a->á", "r->r", "b->b"] {
            let typed = letter(&down(keys)).expect("a letter");
            assert_eq!(t.press(&typed, now, None, &rows), Some(1), "{keys}");
        }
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
