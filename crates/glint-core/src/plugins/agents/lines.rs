//! The lines that another program writes. Nobody knows how long one gets, so there is an end to what is kept of it.

use memchr::memchr;

/// The most bytes of a line, without its end.
pub(super) const MOST_LINE: usize = 8 << 20;

/// What comes in pieces, wherever these end, made into lines.
#[derive(Debug, Default)]
pub(super) struct Lines {
    /// What there is of the line that hasn't ended.
    begun: Vec<u8>,
    is_long: bool,
}

/// A line without its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Line {
    /// All of it.
    Whole(Vec<u8>),
    /// One of over [`MOST_LINE`] bytes, of which nothing is left.
    TooLong,
}

impl Lines {
    /// The lines that end in `piece`, which is the next of what comes.
    pub(super) fn ended_by(&mut self, mut piece: &[u8]) -> Vec<Line> {
        let mut ended = Vec::new();
        while let Some((line, rest)) = memchr(b'\n', piece).and_then(|at| piece.split_at_checked(at)) {
            self.add(line);
            ended.push(self.end());
            piece = rest.get(1..).unwrap_or_default();
        }
        self.add(piece);
        ended
    }

    /// What is left at the end of all, where the last line has none of its own.
    pub(super) fn last(mut self) -> Option<Line> {
        (self.is_long || !self.begun.is_empty()).then(|| self.end())
    }

    fn add(&mut self, bytes: &[u8]) {
        self.is_long |= self.begun.len() + bytes.len() > MOST_LINE;
        if self.is_long {
            // It gives back the memory too.
            drop(std::mem::take(&mut self.begun));
        } else {
            self.begun.extend_from_slice(bytes);
        }
    }

    fn end(&mut self) -> Line {
        let line = std::mem::take(&mut self.begun);
        if std::mem::take(&mut self.is_long) {
            Line::TooLong
        } else {
            Line::Whole(line)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(line: &str) -> Line {
        Line::Whole(line.into())
    }

    #[test]
    fn lines_are_whole_wherever_a_piece_ends() {
        let mut lines = Lines::default();
        assert_eq!(lines.ended_by(b"one\ntw"), [whole("one")]);
        assert_eq!(lines.ended_by(b""), []);
        assert_eq!(lines.ended_by(b"o"), []);
        assert_eq!(
            lines.ended_by(b"\n\nthree\r\nfo"),
            [whole("two"), whole(""), whole("three\r")]
        );
        assert_eq!(lines.last(), Some(whole("fo")));
        let mut lines = Lines::default();
        assert_eq!(lines.ended_by(b"one\n"), [whole("one")]);
        assert_eq!(lines.last(), None);
    }

    #[test]
    fn a_line_without_an_end_is_not_kept() {
        let mut lines = Lines::default();
        let piece = vec![b'a'; MOST_LINE / 2];
        assert_eq!(lines.ended_by(&piece), []);
        assert_eq!(lines.ended_by(&piece), []);
        assert_eq!(lines.begun.len(), MOST_LINE, "so long a line can be");
        for _ in 0..3 {
            assert_eq!(lines.ended_by(&piece), []);
            assert_eq!(lines.begun.capacity(), 0);
        }
        // The next one is a line again.
        assert_eq!(lines.ended_by(b"a\nb\n"), [Line::TooLong, whole("b")]);
        lines.ended_by(&piece);
        lines.ended_by(&piece);
        lines.ended_by(b"a");
        assert_eq!(lines.last(), Some(Line::TooLong));
    }
}
