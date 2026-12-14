//! The first lines of a text file, as its preview shows them: each ended by `\n` alone, and none longer than can be
//! drawn.

use crate::cut::Cut;
use std::borrow::Cow;

/// The longest line shown whole, in bytes. An editor lays a line out as a whole, however little of it is in view.
const LONGEST: usize = 64 << 10;

/// What a line ends in that goes on.
const GOES_ON: char = '…';

/// How the lines of a text end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnds {
    /// `\n`, as everywhere but in Windows.
    Lf,
    /// `\r\n`, as in Windows.
    CrLf,
    /// `\r`, as on the Macs of the last century.
    Cr,
    /// Some `\n`, some `\r\n`.
    Mixed,
}

/// The first lines of a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirstLines<'a> {
    /// The lines, each ended by `\n` alone. Nothing ends the last one when more follows it.
    pub text: Cow<'a, str>,
    /// How many they are.
    pub count: usize,
    /// How they end in the text they are from. `None` when nothing ends its only line.
    pub ends: Option<LineEnds>,
    /// The text goes on after them.
    pub more: bool,
    /// One of them is too long to be shown whole.
    pub cut: bool,
}

impl<'a> FirstLines<'a> {
    /// The first `most` lines of `text`, which is itself only the start of a longer one when it is `truncated`.
    #[must_use]
    pub fn of(text: &'a str, most: usize, truncated: bool) -> Self {
        Self::within(text, most, LONGEST, truncated)
    }

    /// The same, where a line of more than `longest` bytes is cut.
    pub(crate) fn within(text: &'a str, most: usize, longest: usize, truncated: bool) -> Self {
        // A `\r` that the text was cut after ends its line, whatever comes next.
        let ended = text.strip_suffix('\r').filter(|_| truncated);
        let (text, broken_off) = ended.map_or((text, truncated), |text| (text, false));
        // Where no line ends in `\n`, `\r` ends them. Elsewhere it is a character like the rest.
        let end = if text.contains('\n') || !text.contains('\r') {
            '\n'
        } else {
            '\r'
        };
        let mut first = Self {
            text: Cow::Borrowed(""),
            count: 0,
            ends: None,
            more: truncated,
            cut: false,
        };
        let mut at = 0;
        let mut pieces = text.split_inclusive(end);
        for piece in pieces.by_ref().take(most) {
            at += piece.len();
            let (line, ends) = apart(piece, end);
            first.count += 1;
            first.ends = match (first.ends, ends) {
                (Some(before), Some(ends)) if before != ends => Some(LineEnds::Mixed),
                (before, ends) => ends.or(before),
            };
            let is_long = line.len() > longest;
            first.cut |= is_long;
            // Only the last piece can have no end.
            let goes_on = is_long || broken_off && ends.is_none();
            if let Cow::Borrowed(lines) = &mut first.text
                && !goes_on
                && matches!(ends, None | Some(LineEnds::Lf))
            {
                // The lines so far are the start of the text as it is written.
                *lines = text.cut(..at);
                continue;
            }
            let lines = first.text.to_mut();
            lines.push_str(if goes_on { start_of(line, longest) } else { line });
            lines.extend(goes_on.then_some(GOES_ON));
            lines.extend(ends.map(|_| '\n'));
        }
        first.more |= pieces.next().is_some();
        if first.more && first.text.ends_with('\n') {
            match &mut first.text {
                Cow::Borrowed(lines) => *lines = lines.cut(..lines.len() - 1),
                Cow::Owned(lines) => lines.truncate(lines.len() - 1),
            }
        }
        first
    }
}

/// As much of `line` as fits in `longest` bytes with [`GOES_ON`] after it.
fn start_of(line: &str, longest: usize) -> &str {
    let room = longest.saturating_sub(GOES_ON.len_utf8());
    line.cut(..line.floor_char_boundary(room))
}

/// A line of a text whose lines end in `end`, and what it ended in, if it did.
fn apart(piece: &str, end: char) -> (&str, Option<LineEnds>) {
    let Some(line) = piece.strip_suffix(end) else {
        return (piece, None);
    };
    if end == '\r' {
        return (line, Some(LineEnds::Cr));
    }
    line.strip_suffix('\r')
        .map_or((line, Some(LineEnds::Lf)), |line| (line, Some(LineEnds::CrLf)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(text: &str, most: usize) -> FirstLines<'_> {
        FirstLines::of(text, most, false)
    }

    #[test]
    fn a_text_shown_whole_is_the_text_itself() {
        for (text, count) in [("", 0), ("a", 1), ("a\n", 1), ("a\nb", 2), ("\n\n", 2), ("a\rb\n", 1)] {
            let first = first(text, 2);
            assert!(matches!(first.text, Cow::Borrowed(same) if same == text), "{text:?}");
            assert_eq!((first.count, first.more, first.cut), (count, false, false), "{text:?}");
        }
    }

    #[test]
    fn only_lines_that_are_left_out_are_more() {
        // However short they are.
        for next in ["c", "\n", "c\nd\n"] {
            let text = format!("a\nb\n{next}");
            let first = first(&text, 2);
            assert_eq!(
                (first.text.as_ref(), first.count, first.more),
                ("a\nb", 2, true),
                "{next:?}"
            );
        }
        // An empty line that is left out, and one that is the last shown.
        assert_eq!(first("a\n\nb", 2).text, "a\n");
        assert_eq!(first("a\n\nb", 1).text, "a");
    }

    #[test]
    fn every_kind_of_line_end_is_told_and_shown_as_one() {
        for (text, shown, ends) in [
            ("a\r\nb\r\n", "a\nb\n", Some(LineEnds::CrLf)),
            ("a\nb", "a\nb", Some(LineEnds::Lf)),
            ("a\rb\r", "a\nb\n", Some(LineEnds::Cr)),
            ("a\r\nb\nc", "a\nb\nc", Some(LineEnds::Mixed)),
            ("a\nb\r\nc\n", "a\nb\nc\n", Some(LineEnds::Mixed)),
            ("a", "a", None),
            // A `\r` that ends no line where `\n` ends them.
            ("a\rb\r\n", "a\rb\n", Some(LineEnds::CrLf)),
        ] {
            let first = first(text, 9);
            assert_eq!((first.text.as_ref(), first.ends), (shown, ends), "{text:?}");
        }
    }

    #[test]
    fn a_line_that_was_read_in_part_goes_on() {
        let read = |text| {
            let first = FirstLines::of(text, 9, true);
            assert!(first.more && !first.cut, "{text:?}");
            (first.text.into_owned(), first.count, first.ends)
        };
        assert_eq!(read("a\nb"), ("a\nb…".into(), 2, Some(LineEnds::Lf)));
        assert_eq!(read("a"), ("a…".into(), 1, None));
        assert_eq!(read("a\nb\n"), ("a\nb".into(), 2, Some(LineEnds::Lf)));
        // A line end that was cut in two is one, and what kind can't be told yet.
        assert_eq!(read("a\r\nb\r"), ("a\nb".into(), 2, Some(LineEnds::CrLf)));
        assert_eq!(read("a\r"), ("a".into(), 1, None));
        // The line that was read in part is left out with those before it.
        assert_eq!(FirstLines::of("a\nb\nc", 2, true).text, "a\nb");
    }

    #[test]
    fn a_line_too_long_to_draw_is_cut_between_characters() {
        let within = |text: &'static str, longest| FirstLines::within(text, 9, longest, false);
        assert_eq!(within("abcdefgh", 8).text, "abcdefgh");
        let cut = within("a\nabcdefghi\nb", 8);
        assert_eq!((cut.text.as_ref(), cut.count), ("a\nabcde…\nb", 3));
        assert!(cut.cut && !cut.more, "what is left out is of a line, not after them");
        // The second é would be cut in two.
        assert_eq!(within("aééééé", 7).text, "aé…");
        // Today's limit.
        let long = "x".repeat(LONGEST + 1);
        assert_eq!(first(&long, 1).text.len(), LONGEST);
        assert_eq!(first(long.cut(1..), 1).text.len(), LONGEST);
        assert!(!first(long.cut(1..), 1).cut);
    }
}
