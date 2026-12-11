//! Translated text and reading direction: `t!("English text")`.
//!
//! The text is glint-model's catalogs (`glint_model::i18n`, built from `locales/*.po`). English is the key, and the
//! English shows where the catalog lacks a translation. Every user-visible string in a view goes through `t!`;
//! a table's names go through [`translate`] where they're drawn and are marked `english!("…")` where they're
//! written, so `node scripts/i18n.mjs` finds them.
//!
//! The language is the first of Windows' display languages Glint has a catalog for, else English. `GLINT_LANGUAGE`
//! overrides it ([`init`]): a language tag, `qps-ploc`, or the path of a catalog file. Views ask [`is_rtl`] where the
//! start and end helpers are not enough; the tests turn the mirror on (`set_mirror`) to keep layouts direction-neutral.

use glint_model::format::format_count;
use glint_model::i18n::{self as model, Language};
use gpui_kit::SharedString;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};

// glint-core sets its own lines apart too, so the join is glint-model's.
pub use glint_model::i18n::{Separator, join};

/// The layout mirrored as for a right-to-left language whatever the language: only ever set by tests.
static MIRROR: AtomicBool = AtomicBool::new(false);

/// Start-up, before the theme: picks the language (`GLINT_LANGUAGE`, else Windows' display languages).
pub fn init() {
    let asked = std::env::var("GLINT_LANGUAGE").ok();
    model::set_current(chosen(asked.as_deref(), os_languages));
}

/// The language `GLINT_LANGUAGE` asks for (`asked`), else the first of Windows' display languages Glint has a
/// catalog for. What it can't use it says on stderr and passes over.
fn chosen(asked: Option<&str>, os: impl FnOnce() -> Vec<String>) -> Language {
    let asked = asked.map(str::trim).filter(|value| !value.is_empty());
    if let Some(value) = asked {
        if value.to_ascii_lowercase().ends_with(".po") {
            match model::use_catalog_file(std::path::Path::new(value)) {
                Ok(read) => {
                    eprintln!("GLINT_LANGUAGE: {} translations from {value}", read.translated);
                    for line in &read.left_out {
                        eprintln!("GLINT_LANGUAGE: left out, {line}");
                    }
                    return read.language;
                }
                Err(e) => eprintln!("GLINT_LANGUAGE: {e}; Windows' language instead"),
            }
        } else if let Some(language) = Language::from_code(value) {
            return language;
        } else {
            eprintln!("GLINT_LANGUAGE={value}: Glint has no such language; Windows' language instead");
        }
    }
    let os = os();
    let names: Vec<&str> = os.iter().map(String::as_str).collect();
    model::language_of(&names)
}

/// Windows' display languages in order of preference ("zh-CN", "en-US"). Empty if Windows doesn't answer.
/// One Win32 call: start-up only.
fn os_languages() -> Vec<String> {
    glint_win::process::user_languages().unwrap_or_default()
}

/// The language in use.
#[must_use]
pub fn language() -> Language {
    model::current()
}

/// Whether views mirror themselves now: the language is written right to left (Arabic), or a test set the
/// mirror (`set_mirror`). Two atomic loads, so views ask it every frame.
pub fn is_rtl() -> bool {
    MIRROR.load(Ordering::Relaxed) || model::is_rtl(language())
}

/// Mirrors the layout (tests that check a view is direction-neutral).
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn set_mirror(rtl: bool) {
    MIRROR.store(rtl, Ordering::Relaxed);
}

/// `text` in the current language. The result borrows static data (the English, or the catalog's text) and
/// costs no allocation.
#[must_use]
pub fn translate(text: &'static str) -> SharedString {
    SharedString::new_static(model::translate(language(), text))
}

/// [`translate`] with `{name}` placeholders filled in.
#[must_use]
pub fn translate_with(text: &'static str, vars: &[(&str, String)]) -> SharedString {
    let vars: Vec<(&str, &str)> = vars.iter().map(|(name, value)| (*name, value.as_str())).collect();
    model::t(language(), text, &vars).into_owned().into()
}

/// Translated text: `t!("Text")`, or `t!("Delete {name}?", name = value)`. The values need only `ToString`.
/// English is the key; see the module notes.
#[macro_export]
macro_rules! t {
    ($text:expr) => {
        $crate::i18n::translate($text)
    };
    ($text:expr, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::i18n::translate_with($text, &[$((stringify!($name), ($value).to_string())),+])
    };
}

/// `items` as one phrase in the interface's language: "a", "a and b", "a, b and c". The catalog words both joins,
/// "{list}, {item}" between the first items and "{list} and {last}" before the last one, so each language uses its
/// own comma (Chinese "、", Arabic "،") and its own "and".
#[must_use]
pub fn list<S: AsRef<str>>(items: &[S]) -> String {
    let Some((last, rest)) = items.split_last() else {
        return String::new();
    };
    if rest.is_empty() {
        return last.as_ref().to_owned();
    }
    t!("{list} and {last}", list = commas(rest), last = last.as_ref()).to_string()
}

/// The first `shown` of a list of `total` as one phrase: [`list`]'s when that is all of them, else joined by the
/// catalog's comma with how many more after them, "a, b, c and 2 more".
#[must_use]
pub fn list_with_more<S: AsRef<str>>(shown: &[S], total: usize) -> String {
    match total.saturating_sub(shown.len()) {
        0 => list(shown),
        more => t!("{names} and {n} more", names = commas(shown), n = format_count(more)).to_string(),
    }
}

/// `items` joined by the catalog's comma, "{list}, {item}".
fn commas<S: AsRef<str>>(items: &[S]) -> String {
    let Some((first, rest)) = items.split_first() else {
        return String::new();
    };
    rest.iter().fold(first.as_ref().to_owned(), |list, item| {
        t!("{list}, {item}", list = list, item = item.as_ref()).to_string()
    })
}

/// `parts` with `separator`'s words around them as [`join`] puts them, each word made into a `T` by `words` or left
/// out, so that parts drawn apart read as their joined line.
pub(crate) fn set_apart<T>(
    parts: Vec<T>,
    separator: Separator,
    mut words: impl FnMut(&'static str) -> Option<T>,
) -> Vec<T> {
    let (before, between, after) = separator.words();
    let later = parts.len().saturating_sub(1);
    let mut set = Vec::with_capacity(parts.len() + 3 * later);
    let mut put = |set: &mut Vec<T>, text: &'static str| {
        if !text.is_empty() {
            set.extend(words(text));
        }
    };
    for _ in 0..later {
        put(&mut set, before);
    }
    for (at, part) in parts.into_iter().enumerate() {
        if at > 0 {
            put(&mut set, between);
        }
        set.push(part);
        if at > 0 {
            put(&mut set, after);
        }
    }
    set
}

/// Stands for the part of a sentence drawn apart from the rest (in bold, say) while the sentence is worded, as in
/// `t!("Results for {query}", query = PART)`; [`put_part`] then puts the part where the language put it.
pub const PART: char = '\u{E000}';

/// `worded` with `part` in [`PART`]'s place, and the byte range `part` has in it: empty when the words have no place
/// for it.
#[must_use]
pub fn put_part(worded: &str, part: &str) -> (String, Range<usize>) {
    match worded.find(PART) {
        Some(at) => (worded.replacen(PART, part, 1), at..at + part.len()),
        None => (worded.to_owned(), 0..0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_joined_with_the_catalogs_comma_and_and() {
        let _guard = crate::testing::lock();
        assert_eq!(list::<&str>(&[]), "");
        assert_eq!(list(&["a"]), "a");
        assert_eq!(list(&["a", "b"]), "a and b");
        assert_eq!(list(&["a", "b", "c", "d"]), "a, b, c and d");
        assert_eq!(list(&[String::from("x"), String::from("y")]), "x and y");
        let in_ = |language, items: &[&str]| model::speaking(language, || list(items));
        assert_eq!(in_(Language::De, &["a", "b", "c"]), "a, b und c");
        assert_eq!(in_(Language::ZhHans, &["a", "b", "c"]), "a、b 和 c");
        assert_eq!(in_(Language::Ar, &["a", "b", "c"]), "a، b وc");
    }

    #[test]
    fn a_long_list_names_its_first_items_and_counts_the_rest() {
        let _guard = crate::testing::lock();
        assert_eq!(list_with_more(&["a", "b"], 2), "a and b");
        assert_eq!(list_with_more(&["a", "b", "c"], 5), "a, b, c and 2 more");
        assert_eq!(list_with_more(&["a"], 1_001), "a and 1,000 more");
        let in_ = |language, shown: &[&str], total| model::speaking(language, || list_with_more(shown, total));
        assert_eq!(in_(Language::De, &["a", "b"], 4), "a, b und 2 weitere");
        assert_eq!(in_(Language::ZhHans, &["a", "b"], 3), "a、b 以及另外 1 个");
    }

    #[test]
    fn parts_drawn_apart_read_as_their_joined_line() {
        let _guard = crate::testing::lock();
        let apart = |separator| {
            set_apart(["a", "b", "c"].map(String::from).to_vec(), separator, |words| {
                Some(words.to_owned())
            })
        };
        assert_eq!(apart(Separator::Dot), ["a", " · ", "b", " · ", "c"]);
        // The pseudo-language's brackets open before the first part, once for each later part, and close after each.
        assert_eq!(
            model::speaking(Language::Pseudo, || apart(Separator::Dot)),
            ["[", "[", "a", " · ", "b", " ·]", " · ", "c", " ·]"]
        );
        for language in [
            Language::En,
            Language::De,
            Language::Ar,
            Language::ZhHans,
            Language::Pseudo,
        ] {
            for separator in [Separator::Comma, Separator::Dot, Separator::Sentence, Separator::Slash] {
                let (drawn, joined) = model::speaking(language, || {
                    (apart(separator).concat(), join(&["a", "b", "c"], separator))
                });
                assert_eq!(drawn, joined, "{language:?}, {separator:?}");
            }
        }
        // Words the caller leaves out are left out, and a part alone has none.
        let two = vec![String::from("a"), String::from("b")];
        assert_eq!(set_apart(two, Separator::Dot, |_| None), ["a", "b"]);
        assert_eq!(
            set_apart(vec![String::from("a")], Separator::Dot, |words| Some(words.to_owned())),
            ["a"]
        );
    }

    #[test]
    fn a_part_goes_where_the_words_put_it() {
        let worded = format!("Results for {PART} in Downloads");
        let (text, at) = put_part(&worded, "“report”");
        assert_eq!(text, "Results for “report” in Downloads");
        assert_eq!(text.get(at), Some("“report”"));
        // Words that lost their place for it keep the part out.
        assert_eq!(put_part("Results", "“report”"), ("Results".to_string(), 0..0));
    }

    #[test]
    fn t_fills_placeholders_and_keeps_the_text_as_written() {
        // The mirror is process-wide: tests that change it hold the test lock, as the view tests do.
        let _guard = crate::testing::lock();
        assert_eq!(t!("Settings"), "Settings");
        assert_eq!(t!("Delete {name}?", name = "a.txt"), "Delete a.txt?");
        assert_eq!(t!("{n} of {total}", n = 3, total = 10), "3 of 10");
        assert!(!is_rtl(), "English doesn't mirror the layout");
        set_mirror(true);
        assert!(is_rtl());
        set_mirror(false);
        assert_eq!(language(), Language::En);
    }

    #[test]
    fn the_language_is_glint_language_else_windows() {
        let windows = |names: &[&str]| {
            let names: Vec<String> = names.iter().map(ToString::to_string).collect();
            move || names
        };
        assert_eq!(chosen(None, windows(&["zh-CN", "en-US"])), Language::ZhHans);
        assert_eq!(chosen(None, windows(&["en-US", "zh-CN"])), Language::En);
        assert_eq!(chosen(None, windows(&["de-DE", "en-US"])), Language::De);
        assert_eq!(chosen(None, windows(&["ar-SA"])), Language::Ar);
        assert_eq!(chosen(Some("ar"), windows(&["en-US"])), Language::Ar);
        assert_eq!(chosen(None, windows(&[])), Language::En);
        assert_eq!(chosen(Some("en"), windows(&["zh-CN"])), Language::En);
        assert_eq!(chosen(Some(" zh-CN "), windows(&["en-US"])), Language::ZhHans);
        assert_eq!(chosen(Some("qps-ploc"), windows(&["en-US"])), Language::Pseudo);
        assert_eq!(
            chosen(Some(""), windows(&["zh-CN"])),
            Language::ZhHans,
            "empty is not set"
        );
        assert_eq!(
            chosen(Some("klingon"), windows(&["zh-CN"])),
            Language::ZhHans,
            "unknown: Windows'"
        );
        // A file that isn't there: said on stderr, and Windows' language instead.
        assert_eq!(chosen(Some(r"Z:\nowhere\zh-CN.po"), windows(&["en-US"])), Language::En);
    }
}
