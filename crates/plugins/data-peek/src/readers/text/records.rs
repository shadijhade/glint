//! Cuts a text into the rows of a table. Their values have a separator between them, and can stand in quotes.

use super::decode::{LONGEST_ROW, Texts};
use crate::data::broken::too_large;
use crate::data::piece::PIECE;
use glint_plugin::fault::Done;
use memchr::memchr;
use std::borrow::Cow;

/// How a table is written as a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dialect {
    /// What stands between two values: "," or, if there is always a space behind it, ", ".
    pub separator: String,
    /// The sign around values: `"` or `'`.
    pub quote: u8,
    /// Whether a \ stands before a quote in a value. Else there are two quotes for one.
    pub has_escapes: bool,
    /// What stands at the end of a line. Before a line feed there can be a carriage return, too.
    pub end: u8,
}

/// A value of a row. Where nothing is, there is none, and where only quotes are, it is an empty text.
pub type Value<'a> = Option<Cow<'a, str>>;

/// With more bytes than this behind it, a quote is one that somebody has typed, and doesn't begin a value.
const LONGEST: usize = 1 << 23;

/// Goes through a text row by row.
pub struct Scan<'a> {
    text: &'a str,
    dialect: &'a Dialect,
    /// Whether the text ends with the file.
    is_last: bool,
    at: Place,
}

/// How far it is.
#[derive(Debug, Clone, Copy, Default)]
struct Place {
    at: usize,
    /// The next quote, once one was looked for. It is the end of the text when there is none.
    quote: Option<usize>,
    /// Before this place, no quote ends a value, but for one that stands at the value's own beginning.
    seen: usize,
}

impl<'a> Scan<'a> {
    /// Begins at the beginning of a text.
    #[must_use]
    pub fn new(text: &'a str, dialect: &'a Dialect, is_last: bool) -> Self {
        Self {
            text,
            dialect,
            is_last,
            at: Place::default(),
        }
    }

    fn bytes(&self) -> &'a [u8] {
        self.text.as_bytes()
    }

    fn part(&self, from: usize, to: usize) -> &'a str {
        self.text.get(from..to).unwrap_or_default()
    }

    /// Where a byte stands from `from` on.
    fn find(&self, byte: u8, from: usize) -> Option<usize> {
        memchr(byte, self.bytes().get(from..)?).map(|found| from + found)
    }

    /// Puts the values of the next row into `values`. Whether there is one that is complete.
    pub fn next(&mut self, values: &mut Vec<Value<'a>>) -> bool {
        let length = self.text.len();
        values.clear();
        while self.at.at < length {
            let at = self.at.at;
            let found = self.find(self.dialect.end, at);
            if found.is_none() && !self.is_last {
                return false;
            }
            let end = found.unwrap_or(length);
            let quote = match self.at.quote.filter(|quote| *quote >= at) {
                Some(quote) => quote,
                None => self.find(self.dialect.quote, at).unwrap_or(length),
            };
            self.at.quote = Some(quote);
            if quote < end {
                return self.next_quoted(values);
            }
            let is_return = end > at && self.bytes().get(end - 1) == Some(&b'\r');
            let line = self.part(at, if is_return { end - 1 } else { end });
            self.at.at = end + 1;
            // An empty line isn't a row.
            if !line.is_empty() {
                let value = |value: &'a str| (!value.is_empty()).then_some(Cow::Borrowed(value));
                match *self.dialect.separator.as_bytes() {
                    [separator] => {
                        let mut from = 0;
                        for to in memchr::memchr_iter(separator, line.as_bytes()) {
                            values.push(value(line.get(from..to).unwrap_or_default()));
                            from = to + 1;
                        }
                        values.push(value(line.get(from..).unwrap_or_default()));
                    }
                    _ => values.extend(line.split(&*self.dialect.separator).map(value)),
                }
                return true;
            }
        }
        false
    }

    /// The same for a row in which there are quotes. The text can end within it and go on elsewhere.
    fn next_quoted(&mut self, values: &mut Vec<Value<'a>>) -> bool {
        let length = self.text.len();
        let mut at = self.at.at;
        loop {
            let start = self.end_of_beginning(at);
            let close = start.and_then(|start| self.close_of(start));
            if let (Some(start), None, false) = (start, close, self.is_last)
                && length - start < LONGEST
            {
                return false;
            }
            let next = if let (Some(start), Some((close, next))) = (start, close) {
                values.push(Some(self.plain(self.part(start, close))));
                next
            } else {
                let next = self.next_stop(at);
                values.push(
                    Some(self.part(at, next))
                        .filter(|value| !value.is_empty())
                        .map(Cow::Borrowed),
                );
                next
            };
            if next >= length {
                if self.is_last {
                    self.at.at = length;
                }
                return self.is_last;
            }
            if !self.part(next, length).starts_with(&*self.dialect.separator) {
                self.at.at = self.find(self.dialect.end, next).unwrap_or(length) + 1;
                return true;
            }
            at = next + self.dialect.separator.len();
        }
    }

    /// Whether a value can end here: before a separator, at the end of a line, or at that of the text.
    fn is_stop(&self, at: usize) -> bool {
        let Some(rest) = self.bytes().get(at..).filter(|rest| !rest.is_empty()) else {
            return true;
        };
        let end = self.dialect.end;
        rest.starts_with(self.dialect.separator.as_bytes())
            || rest[0] == end
            || (rest[0] == b'\r' && rest.get(1) == Some(&end))
    }

    /// The next place from `from` on where a value can end.
    fn next_stop(&self, from: usize) -> usize {
        let first = self
            .dialect
            .separator
            .as_bytes()
            .first()
            .copied()
            .unwrap_or(self.dialect.end);
        let mut at = from;
        while let Some(rest) = self.bytes().get(at..) {
            let Some(found) = memchr::memchr3(first, self.dialect.end, b'\r', rest) else {
                break;
            };
            at += found;
            if self.is_stop(at) {
                return at;
            }
            at += 1;
        }
        self.text.len()
    }

    /// Where the spaces end that stand from `from` on.
    fn skip_spaces(&self, from: usize) -> usize {
        let rest = self.bytes().get(from..).unwrap_or_default();
        from + rest.iter().take_while(|byte| **byte == b' ').count()
    }

    /// Where a value in quotes begins whose place begins at `at`. There can be spaces before it.
    fn end_of_beginning(&self, at: usize) -> Option<usize> {
        let quote = self.skip_spaces(at);
        (self.bytes().get(quote) == Some(&self.dialect.quote)).then_some(quote + 1)
    }

    /// The quote that ends a value, and where the value's place ends. A quote in the middle of a text is only a quote.
    fn close_of(&mut self, start: usize) -> Option<(usize, usize)> {
        let quote = self.dialect.quote;
        let mut close = self.find(quote, start);
        while let Some(at) = close.filter(|close| close - start < LONGEST) {
            let is_at_beginning = at == start || self.bytes().get(at - 1) == Some(&quote);
            if at < self.at.seen && !is_at_beginning {
                close = Some(self.at.seen).filter(|seen| *seen < self.text.len());
                continue;
            }
            let is_part = self.dialect.has_escapes && self.is_escaped(at);
            let is_double = !is_part && self.bytes().get(at + 1) == Some(&quote);
            if !is_part
                && !is_double
                && let Some(next) = self.end_of_ending(at + 1)
            {
                return Some((at, next));
            }
            close = self.find(quote, at + if is_double { 2 } else { 1 });
        }
        self.at.seen = close.unwrap_or(usize::MAX);
        None
    }

    /// Where a value's place ends behind its last quote. There can be spaces between them.
    fn end_of_ending(&self, at: usize) -> Option<usize> {
        (at..=self.skip_spaces(at)).rev().find(|end| self.is_stop(*end))
    }

    /// Whether an odd number of \ stands before this place.
    fn is_escaped(&self, at: usize) -> bool {
        let before = self.bytes().get(..at).unwrap_or_default();
        before.iter().rev().take_while(|byte| **byte == b'\\').count() % 2 == 1
    }

    /// What a value says that stands between quotes.
    fn plain(&self, value: &'a str) -> Cow<'a, str> {
        let quote = char::from(self.dialect.quote);
        let all = if value.contains(quote) {
            Cow::Owned(value.replace(&format!("{quote}{quote}"), quote.encode_utf8(&mut [0; 4])))
        } else {
            Cow::Borrowed(value)
        };
        if !self.dialect.has_escapes || !all.contains('\\') {
            return all;
        }
        let mut text = String::with_capacity(all.len());
        let mut letters = all.chars().peekable();
        while let Some(letter) = letters.next() {
            let escaped = letters.next_if(|next| letter == '\\' && matches!(next, '"' | '\'' | '\\'));
            text.push(escaped.unwrap_or(letter));
        }
        Cow::Owned(text)
    }
}

/// The rows of a file, one after another.
pub struct Records {
    texts: Texts,
    dialect: Dialect,
    /// What was read of the file and isn't used yet.
    rest: String,
    at: Place,
    has_more: bool,
    /// How much has to be there before another look is worth it.
    least: usize,
}

impl Records {
    /// Begins at the beginning of the texts.
    #[must_use]
    pub const fn new(texts: Texts, dialect: Dialect) -> Self {
        Self {
            texts,
            dialect,
            rest: String::new(),
            at: Place {
                at: 0,
                quote: None,
                seen: 0,
            },
            has_more: true,
            least: 1,
        }
    }

    /// Has `take` look at the next rows, as many as make a piece. Whether there can be more of them.
    ///
    /// # Errors
    ///
    /// When the file can't be read, a row is too long, or `take` fails.
    pub fn read(&mut self, mut take: impl FnMut(&[Value<'_>]) -> Done) -> Done<bool> {
        let mut count = 0;
        loop {
            let mut values = Vec::new();
            let mut scan = Scan {
                text: &self.rest,
                dialect: &self.dialect,
                is_last: !self.has_more,
                at: self.at,
            };
            while scan.next(&mut values) {
                take(&values)?;
                count += 1;
                if count == PIECE {
                    self.at = scan.at;
                    return Ok(true);
                }
            }
            let end = scan.at.at;
            drop(values);
            if !self.has_more {
                return Ok(false);
            }
            self.rest.drain(..end.min(self.rest.len()));
            self.at = Place::default();
            if self.rest.len() > LONGEST_ROW {
                return Err(too_large());
            }
            // Where a row is longer than a part, only twice as much of it is worth another look.
            self.least = (2 * self.rest.len()).min(LONGEST_ROW);
            while self.has_more && self.rest.len() <= self.least {
                self.has_more = self.texts.read(&mut self.rest)?;
            }
            if count > 0 {
                return Ok(true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dialect(separator: &str, quote: u8, has_escapes: bool) -> Dialect {
        Dialect {
            separator: separator.into(),
            quote,
            has_escapes,
            end: b'\n',
        }
    }

    /// The rows of a text, with "-" for what is missing.
    fn rows(text: &str, dialect: &Dialect, is_last: bool) -> Vec<Vec<String>> {
        let mut scan = Scan::new(text, dialect, is_last);
        let (mut rows, mut values) = (Vec::new(), Vec::new());
        while scan.next(&mut values) {
            rows.push(
                values
                    .iter()
                    .map(|value| value.as_deref().unwrap_or("-").to_owned())
                    .collect(),
            );
        }
        rows
    }

    #[test]
    fn values_stand_between_separators_and_in_quotes() {
        let usual = dialect(",", b'"', false);
        for (text, is) in [
            ("a,b\r\n\n1,,3\n", vec![vec!["a", "b"], vec!["1", "-", "3"]]),
            ("\"a,\"\"b\"\"\n\",  \"c\" ,\"\"\n", vec![vec!["a,\"b\"\n", "c", ""]]),
            // A quote in the middle of a text is only a quote.
            (
                "5\" pipe,\"say \"hi\" now\"\n1,2",
                vec![vec!["5\" pipe", "say \"hi\" now"], vec!["1", "2"]],
            ),
            // One that nobody has closed belongs to the text.
            ("\"open,1\n2,3", vec![vec!["\"open", "1"], vec!["2", "3"]]),
            ("\"a\"\r\n\"b\"", vec![vec!["a"], vec!["b"]]),
        ] {
            assert_eq!(rows(text, &usual, true), is, "{text}");
        }
    }

    #[test]
    fn a_row_that_goes_on_elsewhere_is_left_for_later() {
        let usual = dialect(",", b'"', false);
        assert_eq!(rows("1,2\n3,4", &usual, false), [["1", "2"]]);
        assert_eq!(rows("1,2\n\"3\n", &usual, false), [["1", "2"]]);
        assert_eq!(rows("1,2\n\"3\"", &usual, false), [["1", "2"]]);
        assert_eq!(rows("1,2\n\"3\",", &usual, true), [["1", "2"], ["3", "-"]]);
    }

    #[test]
    fn a_dialect_has_its_own_signs() {
        assert_eq!(rows("'a''b'; 'c'\n", &dialect(";", b'\'', false), true), [["a'b", "c"]]);
        assert_eq!(
            rows("\"a\\\"b\\\\\",\"c\"\n", &dialect(",", b'"', true), true),
            [["a\"b\\", "c"]]
        );
        assert_eq!(
            rows("a, \"b\", c\n", &dialect(", ", b'"', false), true),
            [["a", "b", "c"]]
        );
        assert_eq!(
            rows("a§\"b§\"§c\n", &dialect("§", b'"', false), true),
            [["a", "b§", "c"]]
        );
        let old = Dialect {
            end: b'\r',
            ..dialect(",", b'"', false)
        };
        assert_eq!(rows("a,\"b\"\rc,d\r", &old, true), [["a", "b"], ["c", "d"]]);
    }

    #[test]
    fn quotes_that_nobody_closes_take_no_time() {
        // Each of them could begin a value that ends nowhere.
        let text = "\"a b\" c,".repeat(40_000);
        assert_eq!(rows(&text, &dialect(",", b'"', false), true)[0].len(), 40_001);
        let text = "\"a\n".repeat(40_000);
        assert_eq!(rows(&text, &dialect(",", b'"', false), true).len(), 40_000);
    }
}
