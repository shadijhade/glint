//! Finds out how a table is written as a text, as nothing in such a file says it.

use super::records::{Dialect, Scan};
use glint_num::nearest_f64;

/// What can stand between values. The first ones go before the others: nobody has a tab in each line by chance.
const SEPARATORS: [&str; 4] = ["\t", ";", "|", ","];

const fn is_separator(byte: u8) -> bool {
    matches!(byte, b'\t' | b';' | b'|' | b',')
}

const fn is_line_end(byte: u8) -> bool {
    matches!(byte, b'\n' | b'\r')
}

/// How many values most rows have, and which part of all rows that are.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Usual {
    /// How many values.
    pub length: usize,
    /// From 0 to 1.
    pub share: f64,
}

/// The dialect of a file by its first lines. `is_all` says that there are no others, and `kind` how the file's name ends.
#[must_use]
pub fn dialect_of(lines: &str, is_all: bool, kind: &str) -> Dialect {
    let bytes = lines.as_bytes();
    let quote = if has_single_quotes(bytes) && !has_double_quotes(bytes) {
        b'\''
    } else {
        b'"'
    };
    let end = if lines.contains('\r') && !lines.contains('\n') {
        b'\r'
    } else {
        b'\n'
    };
    // A \ before the last quote of a value mostly belongs to a path, as in "C:\Data\".
    let is_likely = bytes
        .windows(3)
        .any(|three| three.starts_with(&[b'\\', quote]) && !is_separator(three[2]) && !is_line_end(three[2]));
    let has_any = bytes.windows(2).any(|two| two == [b'\\', quote]);
    let escapes: &[bool] = if has_any { &[is_likely, !is_likely] } else { &[false] };
    let tried = |separator: &str, has_escapes: bool| {
        let dialect = Dialect {
            separator: separator.to_owned(),
            quote,
            has_escapes,
            end,
        };
        let usual = usual_in(&lengths_of(lines, &dialect, is_all));
        (dialect, usual)
    };

    // The best one has the same number of values in most rows. Where two are as good, the first one is.
    let mut best: Option<(Dialect, Usual)> = None;
    for has_escapes in escapes {
        for separator in SEPARATORS {
            let (dialect, usual) = tried(separator, *has_escapes);
            if usual.length > 1 && best.as_ref().is_none_or(|(_, best)| usual.share > best.share) {
                best = Some((dialect, usual));
            }
        }
    }
    let Some((dialect, usual)) = best else {
        return Dialect {
            separator: if kind == "tsv" { "\t" } else { "," }.into(),
            quote,
            has_escapes: is_likely,
            end,
        };
    };
    // Some people write a space after each comma.
    let (spaced, other) = tried(&format!("{} ", dialect.separator), dialect.has_escapes);
    if other == usual { spaced } else { dialect }
}

/// Whether a `"` begins a value: at the beginning of a line or behind a separator, perhaps with spaces before it.
fn has_double_quotes(lines: &[u8]) -> bool {
    memchr::memchr_iter(b'"', lines).any(|at| {
        let before = lines
            .get(..at)
            .unwrap_or_default()
            .iter()
            .rev()
            .find(|byte| **byte != b' ');
        before.is_none_or(|byte| is_separator(*byte) || is_line_end(*byte))
    })
}

/// Whether values stand between single quotes: there is a separator in one, or a line has no others. A single one can be a
/// name.
fn has_single_quotes(lines: &[u8]) -> bool {
    let has_separator_inside = memchr::memchr_iter(b'\'', lines).any(|at| {
        let is_begin = at == 0
            || lines
                .get(at - 1)
                .is_some_and(|byte| is_separator(*byte) || is_line_end(*byte));
        let rest = lines.get(at + 1..).unwrap_or_default();
        let Some(end) = rest
            .iter()
            .position(|byte| *byte == b'\'' || is_line_end(*byte))
            .filter(|_| is_begin)
        else {
            return false;
        };
        let is_end = rest.get(end) == Some(&b'\'')
            && rest
                .get(end + 1)
                .is_none_or(|byte| is_separator(*byte) || is_line_end(*byte));
        is_end
            && rest
                .get(..end)
                .unwrap_or_default()
                .iter()
                .any(|byte| is_separator(*byte))
    });
    has_separator_inside || lines.split(|byte| is_line_end(*byte)).any(is_all_in_single_quotes)
}

/// Whether a line has several values, and all of them stand between single quotes.
fn is_all_in_single_quotes(line: &[u8]) -> bool {
    let mut rest = line;
    let mut count = 0;
    loop {
        let Some(inside) = rest.strip_prefix(b"'") else {
            return false;
        };
        let Some(end) = inside.iter().position(|byte| *byte == b'\'') else {
            return false;
        };
        count += 1;
        rest = inside.get(end + 1..).unwrap_or_default();
        match rest.split_first() {
            None => return count > 1,
            Some((separator, others)) if is_separator(*separator) => rest = others,
            Some(_) => return false,
        }
    }
}

/// How many values each row of a text has. If the file goes on behind it, the last one is left out, unless it is the only
/// one.
fn lengths_of(text: &str, dialect: &Dialect, is_all: bool) -> Vec<usize> {
    let mut scan = Scan::new(text, dialect, is_all);
    let (mut lengths, mut values) = (Vec::new(), Vec::new());
    while scan.next(&mut values) {
        lengths.push(values.len());
    }
    if lengths.is_empty() && !is_all {
        return lengths_of(text, dialect, true);
    }
    lengths
}

/// How many values most of the rows have that are so long.
#[must_use]
pub fn usual_in(lengths: &[usize]) -> Usual {
    let mut counts: Vec<(usize, usize)> = Vec::new();
    for length in lengths {
        match counts.iter_mut().find(|(own, _)| own == length) {
            Some((_, count)) => *count += 1,
            None => counts.push((*length, 1)),
        }
    }
    let mut usual = Usual::default();
    for (length, count) in counts {
        let share = nearest_f64(count) / nearest_f64(lengths.len());
        if share > usual.share {
            usual = Usual { length, share };
        }
    }
    usual
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_say_how_the_table_is_written() {
        let of = |lines: &str| {
            let Dialect {
                separator,
                quote,
                has_escapes,
                end,
            } = dialect_of(lines, true, "csv");
            (separator, char::from(quote), has_escapes, end == b'\r')
        };
        for (lines, separator, quote, has_escapes, is_old) in [
            ("a,b\n1,2\n", ",", '"', false, false),
            ("a;b,c\n1;2\n3;4,5\n", ";", '"', false, false),
            ("a\tb\n1\t2\n", "\t", '"', false, false),
            ("a|b\r1|2\r", "|", '"', false, true),
            ("a, b\n1, 2\n", ", ", '"', false, false),
            ("'a,b',1\n'c',2\n", ",", '\'', false, false),
            ("'a';'b'\n'c';'d'\n", ";", '\'', false, false),
            ("O'Neill,1\nD'Arcy,2\n", ",", '"', false, false),
            ("\"a\\\"b\",1\n\"c\",2\n", ",", '"', true, false),
            ("\"C:\\Data\\\",1\n\"D:\\\",2\n", ",", '"', false, false),
            ("alone\n", ",", '"', false, false),
        ] {
            assert_eq!(
                of(lines),
                (separator.to_owned(), quote, has_escapes, is_old),
                "{lines:?}"
            );
        }
        assert_eq!(dialect_of("alone", true, "tsv").separator, "\t");
    }
}
