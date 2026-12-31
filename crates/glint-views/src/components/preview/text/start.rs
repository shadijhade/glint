//! The start of a text file: how much of it is read, and what was read, ready to show.

use crate::components::preview::sources::TEXT_BYTES;
use glint_core::fsx::{MOST_TEXT, TextPreview as TextRead};
use glint_model::lines::{FirstLines, LineEnds};
use gpui_kit::SharedString;
use std::borrow::Cow;
use std::iter::successors;

/// How much of a file is read, and how many of its lines are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent {
    pub(super) bytes: usize,
    pub(super) lines: usize,
}

impl Extent {
    /// What is read at first.
    pub const START: Self = Self {
        bytes: TEXT_BYTES,
        lines: 2_000,
    };
    /// The most that is shown. Past it, a file is one for an editor.
    pub(super) const MOST: Self = Self {
        bytes: MOST_TEXT,
        lines: 128_000,
    };

    /// Twice as much, within [`Extent::MOST`]. None for that itself.
    fn doubled(self) -> Option<Self> {
        let doubled = Self {
            bytes: (self.bytes * 2).min(Self::MOST.bytes),
            lines: (self.lines * 2).min(Self::MOST.lines),
        };
        (doubled != self).then_some(doubled)
    }

    /// Doubled until there is room for `lines` lines in it.
    pub(super) fn with_room_for(self, lines: usize) -> Self {
        successors(Some(self), |extent| extent.doubled())
            .find(|extent| extent.lines >= lines)
            .unwrap_or(Self::MOST)
    }
}

/// What a text was read as, when that isn't plain UTF-8.
pub(super) struct ReadAs {
    /// `encoding_rs`'s name for the encoding.
    pub(super) label: String,
    /// Nothing in the file says so: it was guessed, and can be wrong.
    pub(super) guessed: bool,
}

/// The start of a text file, ready to show.
pub struct Start {
    /// All that was read, for Copy.
    pub(super) text: SharedString,
    /// That is all there is in the file.
    pub(super) whole: bool,
    /// What the editor holds: the first lines of it, each ended by `\n` alone.
    pub(super) lines: SharedString,
    /// How many lines those are.
    pub(super) count: usize,
    /// How they end in the file. None for one line that nothing ends.
    pub(super) ends: Option<LineEnds>,
    /// The file goes on after `lines`.
    pub(super) more: bool,
    /// One of `lines` is too long to be shown whole.
    pub(super) cut: bool,
    pub(super) read_as: Option<ReadAs>,
    /// How much was asked for.
    pub(super) extent: Extent,
}

impl Start {
    /// Readies what was read, `extent` of the file. It goes over the whole text, which isn't work for the UI thread.
    #[must_use]
    pub fn of(read: TextRead, extent: Extent) -> Self {
        let text = SharedString::from(read.text);
        let first = FirstLines::of(&text, extent.lines, read.truncated);
        let (count, ends, more, cut) = (first.count, first.ends, first.more, first.cut);
        let lines = match first.text {
            // All of the text, as it is.
            Cow::Borrowed(lines) if lines.len() == text.len() => text.clone(),
            lines => lines.into_owned().into(),
        };
        let guessed = read.guessed;
        Self {
            text,
            whole: !read.truncated,
            lines,
            count,
            ends,
            more,
            cut,
            read_as: read.encoding.map(|label| ReadAs { label, guessed }),
            extent,
        }
    }

    /// How much of the file to read to show more of it. None when it is all here, or the most that is shown.
    pub(super) fn further(&self) -> Option<Extent> {
        self.extent.doubled().filter(|_| self.more)
    }

    /// Whether the file has something that isn't shown.
    pub(super) fn is_part(&self) -> bool {
        self.more || self.cut
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::read_of;

    #[test]
    fn it_grows_by_doubling_to_the_most() {
        let extents: Vec<_> = successors(Some(Extent::START), |extent| extent.doubled()).collect();
        for pair in extents.windows(2) {
            let (bytes, lines) = (pair[1].bytes, pair[1].lines);
            assert!(bytes == pair[0].bytes * 2 || bytes == MOST_TEXT, "{pair:?}");
            assert!(lines == pair[0].lines * 2 || lines == Extent::MOST.lines, "{pair:?}");
        }
        assert_eq!(extents.last(), Some(&Extent::MOST));
        assert_eq!(Extent::START.with_room_for(2_000), Extent::START);
        assert_eq!(Extent::START.with_room_for(2_001), extents[1]);
        assert_eq!(Extent::START.with_room_for(9_000).lines, 16_000);
        assert_eq!(Extent::START.with_room_for(usize::MAX), Extent::MOST);
    }

    #[test]
    fn what_is_copied_is_the_text_as_the_file_has_it() {
        let start = Start::of(read_of("one\r\ntwo\r\n"), Extent::START);
        assert_eq!((&*start.text, &*start.lines), ("one\r\ntwo\r\n", "one\ntwo\n"));
        assert_eq!((start.count, start.ends), (2, Some(LineEnds::CrLf)));
        assert!(start.whole && !start.is_part());
        assert_eq!(start.further(), None, "there is no more of it");
    }

    #[test]
    fn a_part_of_a_file_is_read_further_until_the_most_is() {
        let cut = || TextRead {
            truncated: true,
            ..read_of("one\ntwo\nthr")
        };
        let start = Start::of(cut(), Extent::START);
        assert_eq!((start.whole, start.is_part()), (false, true));
        assert_eq!(start.further(), Extent::START.doubled());
        let most = Start::of(cut(), Extent::MOST);
        assert!(most.is_part());
        assert_eq!(most.further(), None);
    }
}
