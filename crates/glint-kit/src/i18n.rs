//! Translated text and reading direction: `t!("English text")`.
//!
//! The text is glint-model's catalogs (`glint_model::i18n`, built from `locales/*.po`). English is the key, and the
//! English shows where the catalog lacks a translation. Every user-visible string in a view goes through `t!`;
//! a table's names go through [`translate`] where they're drawn and are marked `english!("…")` where they're
//! written, so `node scripts/i18n.mjs` finds them.
//!
//! The language is the one chosen in Settings ([`choose`]), and every text is in it from the next frame on. Until one is
//! chosen it is what `GLINT_LANGUAGE` names (a language tag, `qps-ploc`, or the path of a catalog file), else the first
//! of Windows' display languages Glint has a catalog for, else English ([`init`]). A view that keeps a text words it
//! again when another language is chosen, which [`Spoken`] tells it. Views ask [`is_rtl`] where the start and end helpers
//! are not enough; the tests turn the mirror on (`set_mirror`) to keep layouts direction-neutral.

use glint_model::i18n::{self as model, Language};
use gpui_kit::{App, Global, SharedString};
use std::borrow::Cow;
use std::ops::Range;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

// glint-core sets its own lines apart and lists too, so the joins are glint-model's.
pub use glint_model::i18n::{Separator, join, list, list_with_more};

/// The layout mirrored as for a right-to-left language whatever the language: only ever set by tests.
static MIRROR: AtomicBool = AtomicBool::new(false);

/// The language of a Glint in which none was chosen, as [`init`] found it.
static UNCHOSEN: OnceLock<Language> = OnceLock::new();

/// Start-up, before the theme and the saved settings: finds the language there is until one is chosen (`GLINT_LANGUAGE`,
/// else Windows' display languages), and has numbers written as Windows' region settings say. The tests do neither, so
/// they read English on every PC.
pub fn init() {
    let asked = std::env::var("GLINT_LANGUAGE").ok();
    let found = UNCHOSEN.get_or_init(|| asked_or_windows(asked.as_deref(), os_languages));
    model::set_current(*found);
    glint_model::format::use_windows_numbers();
}

/// The language there is while none is chosen: English until [`init`] has asked Windows, as in the tests.
#[must_use]
pub fn unchosen() -> Language {
    UNCHOSEN.get().copied().unwrap_or(Language::En)
}

/// Set anew each time another language is chosen ([`choose`]): what keeps a text that was worded once observes it.
pub struct Spoken;

impl Global for Spoken {}

/// Speaks `language` from the next frame on, or for `None` the one there is without a choice. The kit's own parts have
/// their direction from the theme: `theme::apply` comes after this.
pub fn choose(language: Option<Language>, cx: &mut App) {
    let language = language.unwrap_or_else(unchosen);
    // The tests of a process read its language side by side: one that chooses another does so for its own thread.
    if cfg!(any(test, feature = "test-support")) {
        model::speak(Some(language));
    } else {
        model::set_current(language);
    }
    cx.set_global(Spoken);
}

/// The language `GLINT_LANGUAGE` asks for (`asked`), else the first of Windows' display languages Glint has a
/// catalog for. What it can't use it says on stderr and passes over.
fn asked_or_windows(asked: Option<&str>, os: impl FnOnce() -> Vec<String>) -> Language {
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

/// Whether views mirror themselves now: the language is written right to left (Arabic or Hebrew), or a test set the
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
/// costs no allocation, except for an Arabic text that begins with a Latin word ([`model::from_its_side`]).
#[must_use]
pub fn translate(text: &'static str) -> SharedString {
    match model::t(language(), text, &[]) {
        Cow::Borrowed(text) => SharedString::new_static(text),
        Cow::Owned(text) => text.into(),
    }
}

/// [`translate`] with `{name}` placeholders filled in.
#[must_use]
pub fn translate_with(text: &'static str, vars: &[(&str, String)]) -> SharedString {
    let vars: Vec<(&str, &str)> = vars.iter().map(|(name, value)| (*name, value.as_str())).collect();
    model::t(language(), text, &vars).into_owned().into()
}

/// `name` between the language's own quotation marks.
#[must_use]
pub fn quoted(name: &str) -> String {
    // For translators: a name, or the words of a search, by itself between your language's quotation marks.
    crate::t!("“{name}”", name = name).to_string()
}

/// Windows' words for the call that failed under `error`, which come in Windows' display language; none when no
/// Windows call failed.
#[must_use]
pub fn os_reason(error: &(dyn std::error::Error + 'static)) -> Option<String> {
    std::iter::successors(Some(error), |&error| error.source())
        .filter_map(|error| error.downcast_ref::<std::io::Error>())
        .find(|error| error.raw_os_error().is_some())
        .map(ToString::to_string)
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
    let Some((before, after)) = worded.split_once(PART) else {
        return (worded.to_owned(), 0..0);
    };
    let language = language();
    let mut line = String::with_capacity(worded.len() + part.len());
    line.push_str(before);
    let at = model::put(language, &mut line, part);
    line.push_str(after);
    let unmarked = line.len();
    // The part may be a name that begins the line. A mark in front moves it along.
    let line = model::from_its_side(language, line.into()).into_owned();
    let moved = line.len() - unmarked;
    (line, at.start + moved..at.end + moved)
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
        assert_eq!(in_(Language::Ar, &["a", "b", "c"]), "\u{200F}a\u{200F}، b وc");
        assert_eq!(in_(Language::Ru, &["a", "b", "c"]), "a, b и c");
        assert_eq!(in_(Language::Es, &["a", "b", "c"]), "a, b y c");
        assert_eq!(in_(Language::Pl, &["a", "b", "c"]), "a, b i c");
        assert_eq!(in_(Language::PtBr, &["a", "b", "c"]), "a, b e c");
        assert_eq!(in_(Language::He, &["a", "b", "c"]), "\u{200F}a\u{200F}, b ו-c");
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
            Language::Ru,
            Language::Es,
            Language::Pl,
            Language::PtBr,
            Language::He,
            Language::Vi,
            Language::Uk,
            Language::Pseudo,
        ] {
            for separator in [Separator::Comma, Separator::Dot, Separator::Sentence, Separator::Slash] {
                let (drawn, joined) = model::speaking(language, || {
                    (apart(separator).concat(), join(&["a", "b", "c"], separator))
                });
                // The marks of a joined line have no part to stand in: a row of parts goes the window's way.
                assert_eq!(drawn, joined.replace('\u{200F}', ""), "{language:?}, {separator:?}");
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

    /// An Arabic line is read from the right whatever name is put at its start, and the name is still found in it.
    #[test]
    fn a_part_that_begins_an_arabic_line_is_found_after_its_mark() {
        let put = |worded: &str, part| {
            let (text, at) = model::speaking(Language::Ar, || put_part(worded, part));
            (text.get(at).map(str::to_owned), text)
        };
        let marked = |name: &str, line: &str| (Some(name.to_owned()), line.to_owned());
        let worded = format!("«{PART}» موجود بالفعل.");
        assert_eq!(put(&worded, "a.txt"), marked("a.txt", "\u{200F}«a.txt» موجود بالفعل."));
        assert_eq!(put(&worded, "تقرير"), marked("تقرير", "«تقرير» موجود بالفعل."));
        // A sign at its edge is held there, and isn't of the part.
        assert_eq!(
            put(&worded, "Report (2)"),
            marked("Report (2)", "\u{200F}«Report (2)\u{200E}» موجود بالفعل.")
        );
        // Words that are marked for what begins them stay so.
        let worded = format!("\u{200F}Glint يفتح {PART}");
        assert_eq!(put(&worded, "a.txt"), marked("a.txt", "\u{200F}Glint يفتح a.txt"));
    }

    #[test]
    fn an_arabic_text_that_begins_with_a_latin_word_is_marked_to_read_from_the_right() {
        let said = |text| model::speaking(Language::Ar, || translate(text));
        assert_eq!(said("Glint: settings and more"), "\u{200F}Glint: الإعدادات والمزيد");
        assert_eq!(said("Settings"), "الإعدادات");
        assert_eq!(said("7-Zip"), "7-Zip");
        assert_eq!(translate("Glint: settings and more"), "Glint: settings and more");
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
    fn without_a_choice_the_language_is_glint_language_else_windows() {
        let windows = |names: &[&str]| {
            let names: Vec<String> = names.iter().map(ToString::to_string).collect();
            move || names
        };
        assert_eq!(asked_or_windows(None, windows(&["zh-CN", "en-US"])), Language::ZhHans);
        assert_eq!(asked_or_windows(None, windows(&["en-US", "zh-CN"])), Language::En);
        assert_eq!(asked_or_windows(None, windows(&["de-DE", "en-US"])), Language::De);
        assert_eq!(asked_or_windows(None, windows(&["ar-SA"])), Language::Ar);
        assert_eq!(asked_or_windows(Some("ar"), windows(&["en-US"])), Language::Ar);
        assert_eq!(asked_or_windows(None, windows(&["ru-RU", "en-US"])), Language::Ru);
        assert_eq!(asked_or_windows(None, windows(&["es-CL", "en-US"])), Language::Es);
        assert_eq!(asked_or_windows(None, windows(&["pl-PL", "en-US"])), Language::Pl);
        assert_eq!(asked_or_windows(None, windows(&["pt-BR", "en-US"])), Language::PtBr);
        assert_eq!(asked_or_windows(None, windows(&["he-IL", "en-US"])), Language::He);
        assert_eq!(asked_or_windows(None, windows(&["vi-VN", "en-US"])), Language::Vi);
        assert_eq!(asked_or_windows(None, windows(&["uk-UA", "en-US"])), Language::Uk);
        assert_eq!(asked_or_windows(None, windows(&[])), Language::En);
        assert_eq!(asked_or_windows(Some("en"), windows(&["zh-CN"])), Language::En);
        assert_eq!(asked_or_windows(Some(" zh-CN "), windows(&["en-US"])), Language::ZhHans);
        assert_eq!(
            asked_or_windows(Some("qps-ploc"), windows(&["en-US"])),
            Language::Pseudo
        );
        assert_eq!(
            asked_or_windows(Some(""), windows(&["zh-CN"])),
            Language::ZhHans,
            "empty is not set"
        );
        assert_eq!(
            asked_or_windows(Some("klingon"), windows(&["zh-CN"])),
            Language::ZhHans,
            "unknown: Windows'"
        );
        // A file that isn't there: said on stderr, and Windows' language instead.
        assert_eq!(
            asked_or_windows(Some(r"Z:\nowhere\zh-CN.po"), windows(&["en-US"])),
            Language::En
        );
    }
}
