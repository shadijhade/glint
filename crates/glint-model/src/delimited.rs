//! Delimited text, such as CSV: records of fields with a comma, a semicolon, a tab or a bar between them.
//!
//! It is read as RFC 4180 has it, where a field in quotes can hold line breaks, the delimiter, and quotes written twice,
//! and as programs write it besides: with line ends of any kind, blanks around a field, and quotes that nothing closes.

use crate::cut::Cut;
use std::borrow::Cow;

/// How many records are looked at to tell what stands between the fields.
const SAMPLE: usize = 20;

/// The most lines a field in quotes goes on for where the text is cut within it. When more follow they are records, and
/// the quote is a character like any other.
const LONGEST_FIELD: usize = 100;

/// The characters around a field that don't belong to it.
const BLANKS: [char; 2] = [' ', '\t'];

/// What stands between the fields of a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delimiter {
    /// A tab.
    Tab,
    /// `|`
    Bar,
    /// `;`, where a comma is the decimal point.
    Semicolon,
    /// `,`
    Comma,
}

impl Delimiter {
    /// Each of them, those first that are rarer in what people write.
    pub const ALL: [Self; 4] = [Self::Tab, Self::Bar, Self::Semicolon, Self::Comma];

    /// The character itself.
    #[must_use]
    pub const fn as_char(self) -> char {
        match self {
            Self::Tab => '\t',
            Self::Bar => '|',
            Self::Semicolon => ';',
            Self::Comma => ',',
        }
    }

    /// The one that splits the most of the first records of `text` alike. None when none of them is in those.
    fn likeliest(text: &str, cut: bool) -> Option<Self> {
        let alike = |delimiter| {
            let records = Records::new(text, delimiter, cut).take(SAMPLE);
            // A line of nothing but tabs says as little as a blank one.
            let said = records.filter(|record| record.fields.iter().any(|field| !field.is_empty()));
            let widths: Vec<usize> = said.map(|record| record.fields.len()).filter(|n| *n > 1).collect();
            let as_wide = |width: &usize| widths.iter().filter(|other| *other == width).count();
            widths.iter().map(as_wide).max()
        };
        // Of equals, `max_by_key` takes the last: the rarer one, as decimals and prose have the others in them too.
        let found = Self::ALL.into_iter().rev().filter_map(|it| Some((alike(it)?, it)));
        found.max_by_key(|(alike, _)| *alike).map(|(_, it)| it)
    }
}

/// A delimited text.
#[derive(Clone, Copy, Debug)]
pub struct Delimited<'a> {
    text: &'a str,
    delimiter: Delimiter,
    cut: bool,
}

impl<'a> Delimited<'a> {
    /// `text`, which is itself only the start of a longer one when it is `cut`, with `delimiter` between its fields.
    /// Without one, it is what the first line names the way Excel does (`sep=;`), or else what splits the records best.
    #[must_use]
    pub fn of(text: &'a str, delimiter: Option<Delimiter>, cut: bool) -> Self {
        let (named, text) = match named(text) {
            Some((named, rest)) => (Some(named), rest),
            None => (None, text),
        };
        let delimiter = delimiter
            .or(named)
            .or_else(|| Delimiter::likeliest(text, cut))
            .unwrap_or(Delimiter::Comma);
        Self { text, delimiter, cut }
    }

    /// What stands between its fields.
    #[must_use]
    pub const fn delimiter(&self) -> Delimiter {
        self.delimiter
    }

    /// Its records, in order. A blank line is none.
    #[must_use]
    pub const fn records(&self) -> Records<'a> {
        Records::new(self.text, self.delimiter, self.cut)
    }
}

/// The delimiter that the first line of `text` names for Excel, which isn't a record, and the text after that line.
fn named(text: &str) -> Option<(Delimiter, &str)> {
    let (line, rest) = text.split_once('\n')?;
    let name = line.strip_suffix('\r').unwrap_or(line).strip_prefix("sep=")?;
    let delimiter = Delimiter::ALL.into_iter().find(|it| name.chars().eq([it.as_char()]))?;
    Some((delimiter, rest))
}

/// A record of a delimited text: a row of its table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record<'a> {
    /// Its fields, in order, at least one. The blanks around one that isn't in quotes are left out.
    pub fields: Vec<Cow<'a, str>>,
    /// The text it is from was cut within it, so it isn't all there.
    pub cut: bool,
}

/// The records of a delimited text.
#[derive(Clone, Debug)]
pub struct Records<'a> {
    rest: &'a str,
    delimiter: Delimiter,
    cut: bool,
}

/// What comes after a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum After {
    Field,
    /// The end of its line.
    Line,
    /// The end of the text.
    Nothing,
}

impl<'a> Records<'a> {
    const fn new(text: &'a str, delimiter: Delimiter, cut: bool) -> Self {
        Self {
            rest: text,
            delimiter,
            cut,
        }
    }

    /// What comes next, without the blanks before it. A tab that ends a field is none.
    fn past_blanks(&self) -> &'a str {
        let delimiter = self.delimiter.as_char();
        self.rest.trim_start_matches(|c| BLANKS.contains(&c) && c != delimiter)
    }

    /// Goes past the blank lines that come next.
    fn skip_blank_lines(&mut self) {
        loop {
            let line = self.past_blanks();
            match line.strip_prefix(['\n', '\r']) {
                Some(next) => self.rest = next,
                None if line.is_empty() => {
                    self.rest = line;
                    return;
                }
                None => return,
            }
        }
    }

    /// Takes the field that comes next, and says what is after it.
    fn take_field(&mut self) -> (Cow<'a, str>, After) {
        let text = self.rest;
        let quoted = self.quoted();
        let from = quoted.as_ref().map_or(0, |(_, end)| *end);
        let ends = |c: char| matches!(c, '\n' | '\r') || c == self.delimiter.as_char();
        let end = text.cut(from..).find(ends).map_or(text.len(), |at| from + at);
        let outside = text.cut(from..end);
        let field = match quoted {
            None => Cow::Borrowed(outside.trim_matches(BLANKS)),
            Some((inside, _)) => match outside.trim_end_matches(BLANKS) {
                "" => inside,
                // Nothing should stand between the closing quote and the delimiter. What does is kept.
                after => Cow::Owned(format!("{inside}{after}")),
            },
        };
        let mut rest = text.cut(end..).chars();
        let after = match rest.next() {
            None => After::Nothing,
            Some('\n') => After::Line,
            Some('\r') => {
                let line_end = rest.as_str();
                rest = line_end.strip_prefix('\n').unwrap_or(line_end).chars();
                After::Line
            }
            Some(_) => After::Field,
        };
        self.rest = rest.as_str();
        (field, after)
    }

    /// What the next field has in quotes, and where its closing quote ends. None for a field that isn't in quotes, and
    /// for one with a stray quote, which nothing closes.
    fn quoted(&self) -> Option<(Cow<'a, str>, usize)> {
        let inside = self.past_blanks().strip_prefix('"')?;
        let start = self.rest.len() - inside.len();
        let mut doubled = false;
        let mut from = 0;
        let end = loop {
            let Some(at) = inside.cut(from..).find('"') else {
                break None;
            };
            let quote = from + at;
            if !inside.cut(quote + 1..).starts_with('"') {
                break Some(quote);
            }
            doubled = true;
            from = quote + 2;
        };
        let (inside, end) = match end {
            Some(end) => (inside.cut(..end), start + end + 1),
            None if self.cut && inside.lines().nth(LONGEST_FIELD).is_none() => (inside, self.rest.len()),
            None => return None,
        };
        let inside = if doubled {
            Cow::Owned(inside.replace("\"\"", "\""))
        } else {
            Cow::Borrowed(inside)
        };
        Some((inside, end))
    }
}

impl<'a> Iterator for Records<'a> {
    type Item = Record<'a>;

    fn next(&mut self) -> Option<Record<'a>> {
        self.skip_blank_lines();
        if self.rest.is_empty() {
            return None;
        }
        let mut fields = Vec::new();
        loop {
            let (field, after) = self.take_field();
            fields.push(field);
            if after != After::Field {
                let cut = self.cut && after == After::Nothing;
                return Some(Record { fields, cut });
            }
        }
    }
}

/// Adds a record of `fields` to `out` with `delimiter` between them, without the end of its line. A field that would be
/// read as something else otherwise is put in quotes.
pub fn push_record<'a>(out: &mut String, fields: impl IntoIterator<Item = &'a str>, delimiter: Delimiter) {
    let start = out.len();
    let special = |c| matches!(c, '"' | '\n' | '\r') || c == delimiter.as_char();
    for (n, field) in fields.into_iter().enumerate() {
        if n > 0 {
            out.push(delimiter.as_char());
        }
        if field.contains(special) || field.starts_with(BLANKS) || field.ends_with(BLANKS) {
            out.push('"');
            out.push_str(&field.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(field);
        }
    }
    if out.len() == start {
        // A blank line would be no record.
        out.push_str("\"\"");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write as _;

    /// The records of `text`, each with whether it was cut, and the delimiter found.
    fn read(text: &str, cut: bool) -> (Delimiter, Vec<(Vec<String>, bool)>) {
        let text = Delimited::of(text, None, cut);
        let records = text.records().map(|record| {
            let fields = record.fields.into_iter().map(Cow::into_owned);
            (fields.collect(), record.cut)
        });
        (text.delimiter(), records.collect())
    }

    /// The records of a whole `text`.
    fn rows(text: &str) -> Vec<Vec<String>> {
        read(text, false).1.into_iter().map(|(fields, _)| fields).collect()
    }

    #[test]
    fn a_field_in_quotes_holds_line_breaks_delimiters_and_quotes() {
        assert_eq!(
            rows("name,says\r\nAda,\"two\r\nlines, and \"\"quotes\"\"\"\r\nBob,nothing\r\n"),
            [
                vec!["name", "says"],
                vec!["Ada", "two\r\nlines, and \"quotes\""],
                vec!["Bob", "nothing"]
            ]
        );
        assert_eq!(rows("\"\",\"\"\"\"\n"), [["", "\""]]);
        assert_eq!(rows("\"a\nb\""), [["a\nb"]], "the text ends at its closing quote");
    }

    #[test]
    fn line_ends_of_any_kind_end_a_record_and_blank_lines_are_none() {
        for text in ["a,b\n1,2\n", "a,b\r\n1,2", "a,b\r1,2\r", "\n\r\n a,b\n  \n\t\n1,2\n\n"] {
            assert_eq!(rows(text), [["a", "b"], ["1", "2"]], "{text:?}");
        }
        assert_eq!(rows(" \r\n\t\n  "), Vec::<Vec<String>>::new());
        assert_eq!(
            rows("a,\n,b\n,\n"),
            [["a", ""], ["", "b"], ["", ""]],
            "empty fields are fields"
        );
    }

    #[test]
    fn a_line_of_nothing_but_tabs_is_an_empty_row_of_a_table_that_has_tabs() {
        assert_eq!(rows("a\tb\n\t\n1\t2\n"), [["a", "b"], ["", ""], ["1", "2"]]);
    }

    #[test]
    fn blanks_are_kept_only_in_quotes() {
        assert_eq!(rows("1,2,3\na , \" b \" ,\tc\n"), [["1", "2", "3"], ["a", " b ", "c"]]);
        assert_eq!(rows("x\t y \t\" z\"\n"), [["x", "y", " z"]]);
    }

    /// Programs that put quotes around a field without doubling those in it, and people, leave quotes where none should
    /// be. What they wrote is all shown.
    #[test]
    fn stray_quotes_lose_nothing() {
        assert_eq!(
            rows("pipe 5\",2\n"),
            [["pipe 5\"", "2"]],
            "a quote within a field opens nothing"
        );
        assert_eq!(rows("\"a\"b,c\n"), [["ab", "c"]]);
        assert_eq!(rows("\"a\" b ,c\n"), [["a b", "c"]]);
        assert_eq!(
            rows("1,\"never closed\n2,x\n3,\"\"\n"),
            [["1", "\"never closed"], ["2", "x"], ["3", ""]],
            "the records after it aren't a part of it"
        );
    }

    #[test]
    fn the_delimiter_is_the_one_that_splits_the_records_alike() {
        let cases = [
            ("a,b,c\n1,2,3\n", Delimiter::Comma),
            ("a;b\n1,5;2,5\n3,5;4,5\n", Delimiter::Semicolon),
            ("1,5;2,5\n3,5;4,5\n", Delimiter::Semicolon),
            ("id\tsays\n1\thello, you\n2\tyes; no\n", Delimiter::Tab),
            ("a|b|c\n1|2, 3|4\n", Delimiter::Bar),
            (
                "The sales of 2026\n\nmonth,sold\nJanuary,10\nFebruary,12\n",
                Delimiter::Comma,
            ),
            ("name,says\nAda,\"a;b;c\"\nBob,\"d;e;f\"\n", Delimiter::Comma),
            ("المدينة;السكان\nعمّان;4,5\nإربد;2,0\n", Delimiter::Semicolon),
            ("just one column\nof words\n", Delimiter::Comma),
            ("", Delimiter::Comma),
        ];
        for (text, delimiter) in cases {
            assert_eq!(read(text, false).0, delimiter, "{text:?}");
        }
    }

    /// Excel reads the delimiter from such a line, and writes one for others to read.
    #[test]
    fn the_line_that_names_the_delimiter_is_no_record() {
        assert_eq!(
            read("sep=;\r\na,b;c\r\n", false),
            (
                Delimiter::Semicolon,
                vec![(vec!["a,b".to_owned(), "c".to_owned()], false)]
            )
        );
        assert_eq!(read("sep=\t\na,b\tc\n", false).0, Delimiter::Tab);
        let chosen = Delimited::of("sep=;\na,b;c\n", Some(Delimiter::Comma), false);
        let first: Vec<_> = chosen.records().next().map(|record| record.fields).unwrap_or_default();
        assert_eq!(first, ["a", "b;c"], "a person knows better");
        assert_eq!(rows("sep=x\na,b\n").len(), 2, "no delimiter there is");
    }

    #[test]
    fn the_record_a_text_was_cut_within_says_so() {
        let one = |text| {
            let (_, records) = read(text, true);
            records.into_iter().next_back().expect("a record")
        };
        assert_eq!(one("a,b\n1,"), (vec!["1".to_owned(), String::new()], true));
        assert_eq!(one("a,b\n1,2\n"), (vec!["1".to_owned(), "2".to_owned()], false));
        assert_eq!(one("a,b\n1,2\r"), (vec!["1".to_owned(), "2".to_owned()], false));
        assert_eq!(
            one("a,b\n1,\"two\nlines"),
            (vec!["1".to_owned(), "two\nlines".to_owned()], true),
            "its closing quote may have been cut off"
        );
    }

    /// A quote that nothing closes takes no more than a page of records with it, however long the text is.
    #[test]
    fn a_stray_quote_in_a_cut_text_opens_no_field_that_is_longer_than_any() {
        let lines = |count: usize| {
            let mut text = "a,b\n1,\"stray\n".to_owned();
            for n in 2..=count {
                writeln!(text, "{n},x").expect("a string takes any text");
            }
            read(&text, true).1
        };
        let within = lines(LONGEST_FIELD);
        assert_eq!((within.len(), within[1].1), (2, true), "it may be one long field");
        let past = lines(LONGEST_FIELD + 1);
        assert_eq!(past.len(), LONGEST_FIELD + 2);
        assert_eq!(past[1], (vec!["1".to_owned(), "\"stray".to_owned()], false));
    }

    #[test]
    fn a_record_is_written_with_quotes_only_where_it_needs_them() {
        let written = |fields: &[&str], delimiter| {
            let mut out = String::new();
            push_record(&mut out, fields.iter().copied(), delimiter);
            out
        };
        let fields = ["plain", "a,b", "say \"hi\"", "two\nlines", " blank", ""];
        assert_eq!(
            written(&fields, Delimiter::Comma),
            "plain,\"a,b\",\"say \"\"hi\"\"\",\"two\nlines\",\" blank\","
        );
        assert_eq!(written(&["a,b", "c\td"], Delimiter::Tab), "a,b\t\"c\td\"");
        assert_eq!(written(&[""], Delimiter::Comma), "\"\"", "a blank line is no record");
    }
}
