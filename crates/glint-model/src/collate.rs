//! Comparing text the way people expect in their language (artists, albums): Windows' own `CompareStringEx`, case and
//! accents ignored, digits read as numbers. File names don't come through here: they use `entries`' natural order,
//! which matches the core's.

use glint_win::locale::Locale;
use std::cmp::Ordering;

/// `a.localeCompare(b, undefined, { sensitivity: "base", numeric: true })` in the user's own locale.
#[must_use]
pub fn compare_base_numeric(a: &str, b: &str) -> Ordering {
    compare_base_numeric_in(None, a, b)
}

/// What [`compare_base_numeric`] goes by, made once for a text: two texts' keys compare as plain bytes the way the
/// texts compare there. A sort makes one key a row with it, instead of asking Windows about two texts at every
/// comparison.
#[must_use]
pub fn sort_key(text: &str) -> Vec<u8> {
    // Plain order when Windows can't make the key, as `compare_base_numeric` falls back to.
    Locale::default()
        .sort_key(text)
        .unwrap_or_else(|_| text.to_lowercase().into_bytes())
}

/// The same in a named locale ("en-US", "ar-SA"), for tests and callers that pick one.
#[must_use]
pub fn compare_base_numeric_in(locale: Option<&str>, a: &str, b: &str) -> Ordering {
    // The same text needs no asking (a sort by a column most rows have nothing in compares "" with "").
    if a == b {
        return Ordering::Equal;
    }
    // The call failed (an unknown locale name, say): fall back to plain order, never panic.
    Locale::new(locale)
        .compare_base_numeric(a, b)
        .unwrap_or_else(|_| a.to_lowercase().cmp(&b.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_accents_and_numbers_compare_as_people_read_them() {
        let en = Some("en-US");
        assert_eq!(compare_base_numeric_in(en, "abba", "ABBA"), Ordering::Equal);
        assert_eq!(compare_base_numeric_in(en, "Beyoncé", "Beyonce"), Ordering::Equal);
        assert_eq!(compare_base_numeric_in(en, "Track 9", "Track 10"), Ordering::Less);
        assert_eq!(compare_base_numeric_in(en, "b", "a"), Ordering::Greater);
    }

    #[test]
    fn sort_keys_order_texts_as_comparing_them_does() {
        let texts = [
            "",
            "a",
            "b",
            "abba",
            "ABBA",
            "Abba",
            "Beyoncé",
            "Beyonce",
            "beyond",
            "Track 9",
            "Track 10",
            "track 2",
            "9",
            "10",
            "a b",
            "a-b",
            "Über",
            "uber",
            "أحمد",
            "محمد",
            "work, urgent",
            "Work",
            "日本",
            "z",
        ];
        for a in texts {
            for b in texts {
                assert_eq!(
                    sort_key(a).cmp(&sort_key(b)),
                    compare_base_numeric(a, b),
                    "{a:?} and {b:?}"
                );
            }
        }
    }

    #[test]
    fn arabic_text_compares_without_panicking() {
        assert_ne!(compare_base_numeric_in(Some("ar-SA"), "أحمد", "محمد"), Ordering::Equal);
        // An unknown locale falls back instead of failing.
        assert_eq!(compare_base_numeric_in(Some("xx-NOPE-1"), "a", "b"), Ordering::Less);
    }
}
