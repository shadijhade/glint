//! Text cut at byte offsets, without a panic.

use std::fmt::Debug;
use std::slice::SliceIndex;

/// What `&text[range]` is for, where the offsets were worked out by hand.
pub trait Cut {
    /// The text in `range`. A range that is past the text's end, or that begins or ends inside a character, is a
    /// mistake where it was worked out. It fails the tests and stops a debug build. In a release it gives no text,
    /// where `&text[range]` would panic and end the app.
    fn cut<R: SliceIndex<str, Output = str> + Clone + Debug>(&self, range: R) -> &str;
}

impl Cut for str {
    #[track_caller]
    fn cut<R: SliceIndex<str, Output = str> + Clone + Debug>(&self, range: R) -> &str {
        let part = self.get(range.clone());
        debug_assert!(part.is_some(), "{range:?} doesn't cut {self:?}");
        part.unwrap_or_default()
    }
}

/// What follows `prefix` in `text`, when it starts with it in any ASCII case.
#[must_use]
pub fn after_prefix<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let (start, rest) = text.split_at_checked(prefix.len())?;
    start.eq_ignore_ascii_case(prefix).then_some(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_on_characters() {
        let text = "a公b";
        assert_eq!((text.cut(..1), text.cut(1..4), text.cut(4..)), ("a", "公", "b"));
        assert_eq!((text.cut(..), text.cut(5..), text.cut(1..=3)), (text, "", "公"));
    }

    #[test]
    #[cfg(debug_assertions)]
    fn a_cut_inside_a_character_or_past_the_end_stops_a_debug_build() {
        for range in [0..2, 2..4, 0..6] {
            assert!(std::panic::catch_unwind(|| "a公b".cut(range)).is_err());
        }
    }

    #[test]
    fn finds_what_follows_a_prefix_in_any_case() {
        assert_eq!(after_prefix("SMB://nas/a", "smb://"), Some("nas/a"));
        assert_eq!(after_prefix("smb:/", "smb://"), None);
        assert_eq!(after_prefix("", ""), Some(""));
        // The prefix's length is inside a character.
        assert_eq!(
            after_prefix(r"\\192.168.1.6\share\公司", r"\\192.168.1.6\share\ab"),
            None
        );
    }
}
