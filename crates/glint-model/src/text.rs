//! Find and replace in text. `to_reg_exp` builds the search's regular expression, `replace_text` does Replace All
//! in a file's text, and `segments` splits a match line into plain and hit parts for the results list.
//!
//! rg reports hits as UTF-8 byte offsets, so `segments` works on bytes. The text it returns is split on char
//! boundaries, so the UI can use it directly.

use crate::chardiff::{clusters, sticks};
use crate::cut::Cut;
use regex::{NoExpand, Regex, RegexBuilder};

use crate::store::SearchOptions;
use std::borrow::Cow;

pub use glint_query::{fold, fold_lower, places};

/// Whether `c` is white space as [`char::is_whitespace`] defines it, except that the byte order mark (U+FEFF)
/// counts and the next line character (U+0085) doesn't.
#[must_use]
pub fn is_space(c: char) -> bool {
    c == '\u{feff}' || (c != '\u{85}' && c.is_whitespace())
}

/// `text` without the white space at its ends ([`is_space`]).
pub fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// Whether `c` is a letter of a script written from right to left: Hebrew, Arabic, Syriac, Thaana, N'Ko and their
/// presentation forms.
#[must_use]
pub fn is_rtl_letter(c: char) -> bool {
    matches!(c, '\u{590}'..='\u{8FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}'
        | '\u{10800}'..='\u{10FFF}' | '\u{1E800}'..='\u{1EFFF}')
        && c.is_alphabetic()
}

/// Whether `c` is as wide as two letters where all letters are as wide: a Chinese, Japanese or Korean character.
#[must_use]
pub const fn is_wide_letter(c: char) -> bool {
    matches!(c,
        '\u{1100}'..='\u{115F}' | '\u{2E80}'..='\u{A4CF}' | '\u{AC00}'..='\u{D7A3}' | '\u{F900}'..='\u{FAFF}'
        | '\u{FE30}'..='\u{FE6F}' | '\u{FF00}'..='\u{FF60}' | '\u{FFE0}'..='\u{FFE6}'
        | '\u{20000}'..='\u{3FFFD}')
}

/// Whether `c` is one of the marks that set the direction of a line, or of the embeddings, overrides and isolates that
/// set the one of the text they enclose. None of them is ever seen.
#[must_use]
pub fn is_direction_control(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// `name` in at most `most` characters, for a line of words that it stands in. A longer one keeps its beginning and its
/// end, where a file's extension is, around "…". A character and the marks on it stay together.
#[must_use]
pub fn shortened(name: &str, most: usize) -> Cow<'_, str> {
    let characters = clusters(name);
    if characters.len() <= most {
        return name.into();
    }
    let kept = most.saturating_sub(1);
    let end = kept * 2 / 5;
    let (begins, ends) = (
        characters[..kept - end].concat(),
        characters[characters.len() - end..].concat(),
    );
    format!("{}…{}", begins.trim_end(), ends.trim_start()).into()
}

/// The fewest characters at the beginning of a name that are worth an "…" in their place.
const WORTH_LEAVING_OUT: usize = 12;

/// Where in `name` the part begins that tells it apart from the names `beside` it: in "Report 2026-03 final.pdf" beside
/// "Report 2026-02 final.pdf" that is "03 final.pdf", and a line with no room for all of it can leave out some of what
/// is before. The part begins with a word or a number, whole in both names. `None` when none of them is alike: they share
/// fewer than twelve characters, in any case, or are the same.
///
/// It can be another part beside each of them, as where the reports of the next customer begin. Then it is the one that
/// tells `name` apart from the most of them: `fits` says whether there is room for all of the name from a place on, and
/// where there isn't, a part that begins later is out of sight.
#[must_use]
pub fn own_part<'a>(
    name: &str,
    beside: impl IntoIterator<Item = &'a str>,
    fits: impl Fn(usize) -> bool,
) -> Option<usize> {
    let parts: Vec<usize> = beside
        .into_iter()
        .filter_map(|other| differs_from(name, other))
        .collect();
    parts.iter().copied().max_by_key(|&own| {
        let whole = fits(own);
        let told_apart = parts.iter().filter(|&&part| part == own || (whole && part > own));
        // Of two as good, the later one: it leaves more room for the beginning.
        (told_apart.count(), own)
    })
}

/// [`own_part`] with one name beside it.
fn differs_from(name: &str, other: &str) -> Option<usize> {
    let mut others = other.chars();
    let (mut before, mut shared, mut own) = (' ', 0, None);
    for (at, c) in name.char_indices() {
        let beside = others.next();
        let same = beside.is_some_and(|beside| c == beside || c.to_lowercase().eq(beside.to_lowercase()));
        // The number that ends here may go on in the other name, as in "1.pdf" beside "10.pdf": it is told apart whole.
        let ends_there = same || beside.is_none_or(|beside| begins(before, beside));
        if shared >= WORTH_LEAVING_OUT && ends_there && begins(before, c) {
            own = Some(at);
        }
        if !same {
            return own;
        }
        (before, shared) = (c, shared + 1);
    }
    // All of it is the beginning of the other one, unless they are the same.
    others.next().and(own)
}

/// Whether a word, a number or a sign begins with `c`, which comes after `before`.
fn begins(before: char, c: char) -> bool {
    let between = |c: char| c.is_whitespace() || c.is_ascii_punctuation();
    // Chinese and Japanese are written without blanks: each of their characters counts as a word.
    let a_word = |c: char| matches!(c, '\u{2E80}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..='\u{3FFFF}');
    let first = between(before)
        || between(c)
        || before.is_numeric() != c.is_numeric()
        || (before.is_lowercase() && c.is_uppercase())
        || a_word(c);
    first && !sticks(c)
}

/// How far the stops of tabs are apart, in letters.
const TAB: usize = 4;

/// `code` with blanks for its tabs, as many as there are to the next stop. In a font that has all letters as wide its
/// lines stand under one another as in an editor.
#[must_use]
pub fn without_tabs(code: &str) -> Cow<'_, str> {
    if !code.contains('\t') {
        return code.into();
    }
    let mut spread = String::with_capacity(code.len() + TAB);
    let mut column = 0;
    for c in code.chars() {
        if c == '\t' {
            let blanks = TAB - column % TAB;
            spread.extend(std::iter::repeat_n(' ', blanks));
            column += blanks;
        } else {
            spread.push(c);
            column = if is_line_break(c) { 0 } else { column + 1 };
        }
    }
    spread.into()
}

/// Whether `c` ends a line.
#[must_use]
pub fn is_line_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// The lines of `text`, of which there is at least one, without the breaks between them. Windows' carriage return and
/// line feed are one break, and the breaks at the ends of `text` don't count.
pub fn lines(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(text.trim_matches(is_line_break));
    std::iter::from_fn(move || {
        let text = rest?;
        let Some((line, after)) = text.split_once(is_line_break) else {
            return rest.take();
        };
        rest = text.cut(line.len()..).strip_prefix("\r\n").or(Some(after));
        Some(line)
    })
}

/// The first `most` [`lines`] of `text`. The last of them ends in "…" when `text` has more.
pub fn first_lines(text: &str, most: usize) -> impl Iterator<Item = Cow<'_, str>> {
    let mut lines = lines(text).peekable();
    (1..=most).map_while(move |at| {
        let line = lines.next()?;
        let goes_on = at == most && lines.peek().is_some();
        Some(if goes_on {
            format!("{line}…").into()
        } else {
            line.into()
        })
    })
}

/// The number somebody typed, in European, Arabic, Persian or full-width digits, with or without signs and blanks that
/// group them. `None` when it is something else. One past what a `usize` holds is the largest.
#[must_use]
pub fn typed_number(text: &str) -> Option<usize> {
    const ZEROS: [char; 4] = ['0', '\u{660}', '\u{6F0}', '\u{FF10}'];
    let mut number = None;
    for c in text.chars() {
        if let Some(digit) = ZEROS
            .iter()
            .find_map(|zero| (*zero..).take(10).position(|digit| digit == c))
        {
            let tens = number.unwrap_or(0_usize).saturating_mul(10);
            number = Some(tens.saturating_add(digit));
        } else if !c.is_whitespace() && !",.'’٬".contains(c) {
            return None;
        }
    }
    number
}

// RgMatch has only the fields `segments()` reads. Offsets are `usize`, so a caller building it from rg's JSON
// must convert the numbers without `as` truncation and reject values that do not fit.

/// One hit inside a match line: the byte range rg reported for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Submatch {
    /// The byte offset of the hit's first byte in the line.
    pub start: usize,
    /// The byte offset just past the hit's last byte in the line.
    pub end: usize,
}

/// A match line from rg's JSON output, as far as [`segments`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RgMatch {
    /// The line's text (`data.lines.text`), or None when rg sent none.
    pub lines_text: Option<String>,
    /// The hits in the line (`data.submatches`).
    pub submatches: Vec<Submatch>,
}

/// A piece of a match line: plain text, or a hit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    /// The piece's text.
    pub text: String,
    /// Whether the piece is a hit rather than plain text.
    pub hit: bool,
}

/// Longest stretch of a line that `segments()` renders, in UTF-16 units.
const RENDER_LIMIT: usize = 2000;
/// A line longer than this, with a hit, is shortened to its last `TAIL_KEEP` units so the hit stays visible.
const LONG_LEAD: usize = 40;
const TAIL_KEEP: usize = 30;

/// Escapes the characters that mean something in a regular expression (the set `.*+?^${}()|[]\`).
#[must_use]
pub fn escape_regex(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(
            c,
            '.' | '*' | '+' | '?' | '^' | '$' | '{' | '}' | '(' | ')' | '|' | '[' | ']' | '\\'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The text JavaScript's `.` matches, without its `s` flag: every character but `\n`, `\r`, U+2028 and U+2029.
const JS_DOT: &str = "[^\\n\\r\\u{2028}\\u{2029}]";

/// Rewrites the unescaped `.` outside a character class to [`JS_DOT`], so a single-line regex search matches what
/// JavaScript's `.` matches. An escaped `\.` and a `.` inside `[...]` are left as they are.
fn js_dot(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len() + 16);
    let mut chars = pattern.chars();
    // Whether a character class is open. A `.` is rewritten only outside one, and a `[` inside one is literal.
    let mut in_class = false;
    while let Some(c) = chars.next() {
        match c {
            // An escape is copied with the character it escapes, so `\.` and `\\` keep their meaning.
            '\\' => {
                out.push(c);
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            }
            '[' if !in_class => {
                in_class = true;
                out.push(c);
                // A `^` negates the class, and a `]` right after the `[` or `[^` is a literal, not the end.
                let mut rest = chars.clone();
                if rest.clone().next() == Some('^') {
                    rest.next();
                    out.push('^');
                }
                if rest.clone().next() == Some(']') {
                    rest.next();
                    out.push(']');
                }
                chars = rest;
            }
            ']' if in_class => {
                in_class = false;
                out.push(c);
            }
            '.' if !in_class => out.push_str(JS_DOT),
            _ => out.push(c),
        }
    }
    out
}

/// JS `RegExp` for the search, built with the regex crate. The same semantics where that crate can express
/// them: smart case (rg's `--smart-case`), whole words, literal or pattern queries, and `^`, `$` and `.`
/// reading line by line when the query spans lines.
///
/// Differences from JS: `\b`, `\w`, `\d` and `\s` are Unicode-aware (as rg's default is). A `.` in a single-line
/// pattern matches what JS's `.` matches: any character but `\n`, `\r`, U+2028 and U+2029. Over several lines the `.`
/// matches every character, as with JS's `s` flag.
///
/// # Errors
///
/// When `query` isn't a valid pattern, or uses JS syntax the regex crate doesn't support (lookaround,
/// backreferences). The caller shows the error instead of replacing anything.
pub fn to_reg_exp(query: &str, options: &SearchOptions) -> Result<Regex, regex::Error> {
    // Over several lines, ^ and $ still mean a line's start and end, as they do in rg.
    let multi_line = query.contains('\n');
    let mut source = if options.matching.regex {
        // The regex crate's `.` excludes only `\n`, so a single-line pattern gets JavaScript's exclusions.
        if multi_line { query.to_string() } else { js_dot(query) }
    } else {
        // A multi-line literal also matches CRLF files, as rg does.
        escape_regex(query).replace('\n', "\\r?\\n")
    };
    if options.matching.whole_word {
        source = format!("\\b(?:{source})\\b");
    }
    // Smart case: a query with no capitals ignores case; any capital makes the match exact.
    let ignore_case = !options.matching.case_sensitive && query == query.to_lowercase();
    RegexBuilder::new(&source)
        .case_insensitive(ignore_case)
        .multi_line(multi_line)
        .dot_matches_new_line(multi_line)
        .build()
}

/// Replace All in one file's text, the way rg found the matches: line by line, so ^, $ and \s stay
/// within a line and line ends never change, unless the query itself spans lines.
///
/// A literal search inserts the replacement verbatim. A regex search reads the replacement the JS way
/// (`$1`, `$&`, `$$`, `` $` ``, `$'`, `$<name>`). See `expand_js_template`.
///
/// # Errors
///
/// When `query` isn't a valid pattern: see [`to_reg_exp`].
pub fn replace_text(
    content: &str,
    query: &str,
    options: &SearchOptions,
    replacement: &str,
) -> Result<String, regex::Error> {
    let pattern = to_reg_exp(query, options)?;
    let replace = |text: &str| -> String {
        if options.matching.regex {
            replace_all_expanded(&pattern, text, replacement)
        } else {
            pattern.replace_all(text, NoExpand(replacement)).into_owned()
        }
    };
    if query.contains('\n') {
        return Ok(replace(content));
    }
    // Same split as JS's `content.split(/(\r?\n)/)`. Every line is replaced and separators are kept.
    let mut out = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(nl) = rest.find('\n') {
        let line_end = if nl > 0 && rest.as_bytes()[nl - 1] == b'\r' {
            nl - 1
        } else {
            nl
        };
        out.push_str(&replace(rest.cut(..line_end)));
        out.push_str(rest.cut(line_end..=nl));
        rest = rest.cut(nl + 1..);
    }
    out.push_str(&replace(rest));
    Ok(out)
}

/// Replaces every match in `text`, reading each replacement the JS way.
fn replace_all_expanded(pattern: &Regex, text: &str, template: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for caps in pattern.captures_iter(text) {
        let Some(whole) = caps.get(0) else { continue };
        out.push_str(text.cut(last..whole.start()));
        out.push_str(&expand_js_template(template, text, &caps, pattern));
        last = whole.end();
    }
    out.push_str(text.cut(last..));
    out
}

/// JS's replacement-string rules (`GetSubstitution`): `$$`, `$&`, `` $` ``, `$'`, `$n` and `$nn` for groups, and
/// `$<name>` for named groups. Anything else after a `$` is kept as written.
fn expand_js_template(template: &str, input: &str, caps: &regex::Captures<'_>, pattern: &Regex) -> String {
    let Some(whole) = caps.get(0) else { return String::new() };
    let groups = caps.len().saturating_sub(1);
    let has_named = pattern.capture_names().any(|n| n.is_some());
    let t: Vec<char> = template.chars().collect();
    let mut out = String::with_capacity(template.len());
    let mut i = 0;
    while i < t.len() {
        let c = t[i];
        if c != '$' || i + 1 >= t.len() {
            out.push(c);
            i += 1;
            continue;
        }
        match t[i + 1] {
            '$' => {
                out.push('$');
                i += 2;
            }
            '&' => {
                out.push_str(whole.as_str());
                i += 2;
            }
            '`' => {
                out.push_str(input.cut(..whole.start()));
                i += 2;
            }
            '\'' => {
                out.push_str(input.cut(whole.end()..));
                i += 2;
            }
            d @ '0'..='9' => {
                let d1 = d.to_digit(10).unwrap_or(0) as usize;
                // Two digits win when they name a real group; otherwise one digit, if it names one.
                let two = t
                    .get(i + 2)
                    .and_then(|c| c.to_digit(10))
                    .map(|d2| d1 * 10 + d2 as usize);
                if let Some(n) = two.filter(|n| (1..=groups).contains(n)) {
                    out.push_str(caps.get(n).map_or("", |m| m.as_str()));
                    i += 3;
                } else if (1..=groups).contains(&d1) {
                    out.push_str(caps.get(d1).map_or("", |m| m.as_str()));
                    i += 2;
                } else {
                    out.push('$');
                    i += 1;
                }
            }
            '<' => {
                // Without named groups, or without a closing '>', "$<" is literal text.
                let close = t[i + 2..].iter().position(|&c| c == '>').map(|p| p + i + 2);
                match close {
                    Some(end) if has_named => {
                        let name: String = t[i + 2..end].iter().collect();
                        out.push_str(caps.name(&name).map_or("", |m| m.as_str()));
                        i = end + 1;
                    }
                    _ => {
                        out.push('$');
                        i += 1;
                    }
                }
            }
            _ => {
                out.push('$');
                i += 1;
            }
        }
    }
    out
}

/// Length of a string in UTF-16 code units, as JavaScript's `.length` counts it.
pub(crate) fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// `text.slice(0, units)` as JavaScript counts. A surrogate pair cut in half leaves a lone surrogate in
/// JS, which `TextEncoder` writes as U+FFFD; that is what is written here too.
fn js_slice_front(text: &str, units: usize) -> String {
    let mut out = String::with_capacity(text.len().min(units * 4));
    let mut used = 0;
    for c in text.chars() {
        let w = c.len_utf16();
        if used + w > units {
            if used < units {
                out.push('\u{FFFD}');
            }
            break;
        }
        used += w;
        out.push(c);
    }
    out
}

/// `text.slice(-units)` as JavaScript counts. A surrogate pair cut in half leaves a lone surrogate, shown
/// here as U+FFFD.
fn js_slice_back(text: &str, units: usize) -> String {
    let mut rev = String::new();
    let mut used = 0;
    for c in text.chars().rev() {
        let w = c.len_utf16();
        if used + w > units {
            if used < units {
                rev.push('\u{FFFD}');
            }
            break;
        }
        used += w;
        rev.push(c);
    }
    rev.chars().rev().collect()
}

/// Decodes a piece of the line: invalid bytes become U+FFFD.
fn decode_piece(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// `bytes.subarray(from, to)`: clamped to the array, and empty when `to` is not after `from`.
fn sub(bytes: &[u8], from: usize, to: usize) -> &[u8] {
    let from = from.min(bytes.len());
    let to = to.min(bytes.len());
    if from >= to { &[] } else { &bytes[from..to] }
}

/// Splits a match line into plain and hit parts, using rg's UTF-8 byte offsets. Only the first 2000 UTF-16
/// units are rendered; hits beyond that in a minified line are not shown. The first part is trimmed for a
/// single-line row, and on a long line with a hit it is shortened to "…" plus its last 30 units, so the hit
/// stays visible.
///
/// Always returns at least one segment. The offsets are trusted as rg wrote them: out-of-order or overlapping ones give
/// odd text, and a hit past the end stops the split.
pub fn segments(m: &RgMatch) -> Vec<Segment> {
    let line = m.lines_text.as_deref().unwrap_or("");
    let bytes = js_slice_front(line, RENDER_LIMIT).into_bytes();
    let mut parts: Vec<Segment> = Vec::new();
    let mut pos = 0;
    for hit in &m.submatches {
        if hit.end > bytes.len() {
            break;
        }
        parts.push(Segment {
            text: decode_piece(sub(&bytes, pos, hit.start)),
            hit: false,
        });
        parts.push(Segment {
            text: decode_piece(sub(&bytes, hit.start, hit.end)),
            hit: true,
        });
        pos = hit.end;
    }
    let tail = decode_piece(sub(&bytes, pos, bytes.len()));
    parts.push(Segment {
        text: tail.trim_end_matches(is_space).to_string(),
        hit: false,
    });

    // Drop the indentation, and keep the first hit visible on a long line.
    let lead = parts[0].text.trim_start_matches(is_space).to_string();
    parts[0].text = if parts.len() > 1 && utf16_len(&lead) > LONG_LEAD {
        format!("…{}", js_slice_back(&lead, TAIL_KEEP))
    } else {
        lead
    };
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_space_has_the_byte_order_mark_and_not_the_next_line_character() {
        assert!(is_space('\u{a0}') && is_space('\u{3000}') && is_space('\u{feff}'));
        assert!(!is_space('\u{85}') && !is_space('\u{200b}') && !is_space('x'));
        assert_eq!(trim("\u{a0} hi \u{2028}"), "hi");
    }

    #[test]
    fn a_long_name_keeps_its_beginning_and_its_extension() {
        assert_eq!(shortened("short.txt", 12), "short.txt");
        assert_eq!(shortened("twelve12.txt", 12), "twelve12.txt");
        let long = "Northern Lights (theme) final mix 3.mp3";
        assert_eq!(shortened(long, 20), "Northern Lig…x 3.mp3");
        assert_eq!(shortened(long, 13), "Northern….mp3", "no blank beside the dots");
        assert_eq!(shortened(long, 13).chars().count(), 13);
        // A letter keeps its marks, and they don't count: "é" as two characters.
        let marked = "e\u{301}".repeat(30);
        let short = shortened(&marked, 11);
        assert_eq!(short.matches("e\u{301}").count(), 10);
        assert!(!short.contains("…\u{301}"));
        assert_eq!(shortened("تقرير الربع الأول من السنة.pdf", 14), "تقرير ال…ة.pdf");
        for most in 0..4 {
            assert!(shortened(long, most).chars().count() <= most.max(1));
        }
    }

    /// The part of `name` that tells it apart from the names `beside` it, in a line with room for `most` of its bytes.
    fn own_in<'a>(name: &'a str, beside: &[&str], most: usize) -> Option<&'a str> {
        let own = own_part(name, beside.iter().copied(), |at| name.len() - at <= most);
        own.map(|at| name.cut(at..))
    }

    /// [`own_in`] with room for all of it.
    fn own<'a>(name: &'a str, beside: &[&str]) -> Option<&'a str> {
        own_in(name, beside, name.len())
    }

    #[test]
    fn a_name_is_told_apart_from_one_that_begins_alike_by_its_end() {
        for (name, beside, tells) in [
            // The date, the time or the number that differs is whole.
            (
                "Report Acme 2026-03 final.pdf",
                "Report Acme 2026-04 final.pdf",
                "03 final.pdf",
            ),
            ("IMG_20260311_142233.jpg", "IMG_20260311_142241.jpg", "142233.jpg"),
            ("Holiday in Rome 9.jpg", "Holiday in Rome 10.jpg", "9.jpg"),
            ("Holiday in Rome 10.jpg", "Holiday in Rome 11.jpg", "10.jpg"),
            // The number in one of them is the beginning of the other's.
            ("Holiday in Rome 1.jpg", "Holiday in Rome 10.jpg", "1.jpg"),
            ("Holiday in Rome 10.jpg", "Holiday in Rome 1.jpg", "10.jpg"),
            // The word is whole, and one that begins with a capital in a longer one is a word.
            ("Letter to the bank.docx", "Letter to the baker.docx", "bank.docx"),
            ("CustomerInvoicesTest.cs", "CustomerInvoices.cs", "Test.cs"),
            // In any case, as the list sorts them.
            ("Quarterly Report 2.pdf", "QUARTERLY REPORT 3.PDF", "2.pdf"),
            // One is the beginning of the other.
            ("Quarterly report.pdf", "Quarterly report.pdf.bak", "pdf"),
            ("Quarterly report.pdf.bak", "Quarterly report.pdf", ".bak"),
            // Read from the right.
            ("تقرير الربع الأول 2026-03.pdf", "تقرير الربع الأول 2026-04.pdf", "03.pdf"),
            ("דוח רבעוני לשנת 2026.pdf", "דוח רבעוני לשנת 2027.pdf", "2026.pdf"),
            // Without blanks between the words.
            (
                "公司二零二六年度财务报告第一季度.pdf",
                "公司二零二六年度财务报告第二季度.pdf",
                "一季度.pdf",
            ),
            // A letter and its accent, and the signs that make one picture, stay together.
            (
                "Une autre longue soire\u{301}e.txt",
                "Une autre longue soiree.txt",
                "soire\u{301}e.txt",
            ),
            (
                "とても長い名前のファイルか\u{3099}.txt",
                "とても長い名前のファイルか.txt",
                "か\u{3099}.txt",
            ),
            (
                "Photos of the \u{1F469}\u{1F3FD}\u{200D}\u{1F680}.jpg",
                "Photos of the \u{1F469}\u{1F3FB}\u{200D}\u{1F680}.jpg",
                "\u{1F469}\u{1F3FD}\u{200D}\u{1F680}.jpg",
            ),
        ] {
            assert_eq!(own(name, &[beside]), Some(tells), "{name:?} beside {beside:?}");
        }
    }

    #[test]
    fn a_name_is_told_apart_from_every_one_beside_it_that_is_alike() {
        // The photo's raw file shares all but the ending with it, and the next photo doesn't share its time.
        let (raw, next) = ("IMG_20260311_142233.dng", "IMG_20260311_142241.jpg");
        let photo = "IMG_20260311_142233.jpg";
        assert_eq!(own(photo, &[raw]), Some("jpg"));
        assert_eq!(own(photo, &[raw, next]), Some("142233.jpg"));
        assert_eq!(own(photo, &[next, raw]), Some("142233.jpg"));
        assert_eq!(own(photo, &["Holiday in Rome 9.jpg", next]), Some("142233.jpg"));
    }

    #[test]
    fn with_no_room_for_every_part_a_name_is_told_apart_from_the_most_of_those_beside_it() {
        // Where one customer's reports end, the month tells apart as many as the name of the next one does.
        let report = "Quarterly report Acme Corporation 2026-05 final.pdf";
        let beside = [
            "Quarterly report Acme Corporation 2026-03 final.pdf",
            "Quarterly report Acme Corporation 2026-04 final.pdf",
            "Quarterly report Globex Industries 2026-01 final.pdf",
            "Quarterly report Globex Industries 2026-02 final.pdf",
        ];
        let customer = "Acme Corporation 2026-05 final.pdf";
        assert_eq!(own_in(report, &beside, 34), Some(customer));
        assert_eq!(own_in(report, &beside, 33), Some("05 final.pdf"));
        // A line without room for the month either cuts that.
        assert_eq!(own_in(report, &beside, 0), Some("05 final.pdf"));
        // An episode and its subtitles are two of many: the episode's number comes first.
        let episode = "The Northern Line S01E02 The long way home.mkv";
        let beside = [
            "The Northern Line S01E01 Departures.srt",
            "The Northern Line S01E02 The long way home.srt",
            "The Northern Line S01E03 Snow.mkv",
        ];
        assert_eq!(own_in(episode, &beside, 20), Some("02 The long way home.mkv"));
        assert_eq!(own_in(episode, &beside[1..2], 20), Some("mkv"));
    }

    #[test]
    fn a_name_like_none_beside_it_has_no_part_of_its_own() {
        for beside in [
            &[][..],
            &["Letters.pdf", "Zoo.png"],
            // Too little is shared to leave out.
            &["Report 2025.pdf"],
            // The very same, as a search finds it in several folders.
            &["Report 2026.pdf"],
            &["REPORT 2026.PDF"],
        ] {
            assert_eq!(own("Report 2026.pdf", beside), None, "{beside:?}");
        }
        assert_eq!(own("", &["", "a"]), None);
    }

    #[test]
    fn a_text_has_the_lines_between_its_breaks() {
        for (text, between) in [
            ("one", &["one"][..]),
            ("one\ntwo", &["one", "two"]),
            (
                "公司\r\n名称\r地址\u{2028}电话\u{2029}",
                &["公司", "名称", "地址", "电话"],
            ),
            ("one\n\ntwo", &["one", "", "two"]),
            ("one\r\n\r\ntwo", &["one", "", "two"]),
            ("one\n\rtwo", &["one", "", "two"]),
            ("\r\none\n\n", &["one"]),
            ("", &[""]),
            ("\r\n", &[""]),
        ] {
            assert_eq!(Vec::from_iter(lines(text)), between, "{text:?}");
        }
    }

    #[test]
    fn the_last_of_the_first_lines_says_that_there_are_more() {
        let first = |text, most| Vec::from_iter(first_lines(text, most));
        assert_eq!(first("one\ntwo\nthree", 2), ["one", "two…"]);
        assert_eq!(first("one\ntwo\n", 2), ["one", "two"]);
        assert_eq!(first("one\n\nthree", 2), ["one", "…"]);
        assert_eq!(first("one", 2), ["one"]);
        assert_eq!(first("", 2), [""]);
    }

    #[test]
    fn a_tab_goes_on_to_the_next_stop() {
        assert_eq!(without_tabs("\tlet a;"), "    let a;");
        assert_eq!(without_tabs("a\tb\t\tc"), "a   b       c");
        assert_eq!(without_tabs("four\tmore"), "four    more");
        assert_eq!(without_tabs("one\n\ttwo"), "one\n    two");
        assert!(matches!(without_tabs("  none"), Cow::Borrowed("  none")));
    }

    #[test]
    fn a_number_is_read_in_the_digits_it_was_typed_in() {
        for (text, number) in [
            ("1200", Some(1200)),
            (" 1,200 ", Some(1200)),
            ("1.200", Some(1200)),
            ("1\u{202f}200", Some(1200)),
            ("١٬٢٠٠", Some(1200)),
            ("۱۲۰۰", Some(1200)),
            ("１２００", Some(1200)),
            ("0", Some(0)),
            ("99999999999999999999999999", Some(usize::MAX)),
            ("", None),
            (" ", None),
            (",", None),
            ("-5", None),
            ("12a", None),
            ("½", None),
        ] {
            assert_eq!(typed_number(text), number, "{text:?}");
        }
    }

    fn opts() -> SearchOptions {
        SearchOptions::default()
    }

    fn with(f: impl FnOnce(&mut SearchOptions)) -> SearchOptions {
        let mut o = SearchOptions::default();
        f(&mut o);
        o
    }

    /// Every match of `query` in `text` replaced by "X".
    fn replace(text: &str, query: &str, o: SearchOptions) -> String {
        to_reg_exp(query, &o)
            .map(|re| re.replace_all(text, "X").into_owned())
            .unwrap_or_default()
    }

    fn parts(m: &RgMatch) -> String {
        segments(m)
            .iter()
            .map(|p| if p.hit { format!("[{}]", p.text) } else { p.text.clone() })
            .collect()
    }

    fn match_line(text: &str, spans: &[(usize, usize)]) -> RgMatch {
        RgMatch {
            lines_text: Some(text.to_string()),
            submatches: spans.iter().map(|&(start, end)| Submatch { start, end }).collect(),
        }
    }

    #[test]
    fn escape_regex_escapes_only_pattern_characters() {
        assert_eq!(escape_regex("a.b*c"), "a\\.b\\*c");
        assert_eq!(
            escape_regex("(x)[y]{z}|^$?+\\"),
            "\\(x\\)\\[y\\]\\{z\\}\\|\\^\\$\\?\\+\\\\"
        );
        assert_eq!(escape_regex("plain/-text"), "plain/-text");
    }

    #[test]
    fn smart_case_follows_rg() {
        // Lowercase ignores case; any uppercase matches exactly.
        assert_eq!(replace("foo Foo FOO", "foo", opts()), "X X X");
        assert_eq!(replace("foo Foo FOO", "Foo", opts()), "foo X FOO");
        assert_eq!(
            replace("foo Foo", "foo", with(|o| o.matching.case_sensitive = true)),
            "X Foo"
        );
    }

    #[test]
    fn literal_queries_are_escaped_and_whole_word_respects_boundaries() {
        assert_eq!(replace("a.b axb", "a.b", opts()), "X axb");
        assert_eq!(replace("a.b axb", "a.b", with(|o| o.matching.regex = true)), "X X");
        assert_eq!(
            replace("cat concat", "cat", with(|o| o.matching.whole_word = true)),
            "X concat"
        );
    }

    #[test]
    fn multi_line_literal_matches_crlf_files() {
        assert_eq!(replace("one\r\ntwo", "one\ntwo", opts()), "X");
    }

    #[test]
    fn replace_all_works_line_by_line() {
        let re = with(|o| o.matching.regex = true);
        // $ ends each line, and \s never eats a line end.
        assert_eq!(
            replace_text("a  \r\n\r\nb \n", "\\s+$", &re, "").as_deref(),
            Ok("a\r\n\r\nb\n")
        );
        assert_eq!(replace_text("x1\nx2", "^x", &re, "y").as_deref(), Ok("y1\ny2"));
        // A literal replacement is inserted verbatim, even with JS replacement syntax in it.
        assert_eq!(replace_text("a$1b", "$1", &opts(), "[$&]").as_deref(), Ok("a[$&]b"));
    }

    #[test]
    fn regex_replacements_read_js_substitutions() {
        let re = with(|o| o.matching.regex = true);
        assert_eq!(replace_text("ab cd", "(\\w)(\\w)", &re, "$2$1").as_deref(), Ok("ba dc"));
        assert_eq!(replace_text("ab", "a", &re, "[$&$$]").as_deref(), Ok("[a$]b"));
        assert_eq!(replace_text("ab", "a", &re, "$3x").as_deref(), Ok("$3xb"));
        assert_eq!(replace_text("xay", "a", &re, "<$`|$'>").as_deref(), Ok("x<x|y>y"));
        assert_eq!(
            replace_text("2024-05", "(?<y>\\d+)-(?<m>\\d+)", &re, "$<m>/$<y>").as_deref(),
            Ok("05/2024")
        );
        assert_eq!(
            replace_text("2024-05", "(\\d+)-(\\d+)", &re, "$<m>").as_deref(),
            Ok("$<m>")
        );
    }

    #[test]
    fn unsupported_or_invalid_patterns_are_errors_not_panics() {
        let re = with(|o| o.matching.regex = true);
        assert!(to_reg_exp("(", &re).is_err());
        assert!(to_reg_exp("foo(?=bar)", &re).is_err());
        assert!(to_reg_exp("(a)\\1", &re).is_err());
        assert!(replace_text("x", "(?<!a)x", &re, "y").is_err());
    }

    #[test]
    fn a_single_line_dot_does_not_cross_a_carriage_return_or_a_line_separator() {
        // JavaScript's `.` skips \r, U+2028 and U+2029 as well as \n, so the match stops at them.
        let re = with(|o| o.matching.regex = true);
        assert_eq!(replace("a\rb axb", "a.b", re), "a\rb X");
        assert_eq!(replace("a\u{2028}b axb", "a.b", re), "a\u{2028}b X");
        assert_eq!(replace("a\u{2029}b axb", "a.b", re), "a\u{2029}b X");
        // An ordinary character still matches the dot.
        assert_eq!(replace("a.b axb", "a.b", re), "X X");
        // The escaped dot and a dot inside a class keep their literal meaning.
        assert_eq!(replace("a.b axb", "a\\.b", re), "X axb");
        assert_eq!(replace("a.b a\rb", "a[.]b", re), "X a\rb");
    }

    #[test]
    fn a_multi_line_dot_matches_every_character_as_the_s_flag_does() {
        // Over several lines the dot crosses \r, U+2028 and \n.
        let re = with(|o| o.matching.regex = true);
        assert_eq!(replace("a\rb\nz", "a.b\n", re), "Xz");
        assert_eq!(replace("a\u{2028}b\n", "a.b\n", re), "X");
    }

    #[test]
    fn js_dot_rewrites_only_the_dots_outside_classes_and_escapes() {
        assert_eq!(js_dot("a.b\\.c[.]"), "a[^\\n\\r\\u{2028}\\u{2029}]b\\.c[.]");
        // A `]` right after `[` or `[^` is a literal, so the class runs on to the next `]`.
        assert_eq!(
            js_dot("[]a.]x.[^]y.]z."),
            "[]a.]x[^\\n\\r\\u{2028}\\u{2029}][^]y.]z[^\\n\\r\\u{2028}\\u{2029}]"
        );
        assert_eq!(js_dot("\\\\."), "\\\\[^\\n\\r\\u{2028}\\u{2029}]");
        // A `[` inside an open class is a literal, not another class.
        assert_eq!(js_dot("[a[b]."), "[a[b][^\\n\\r\\u{2028}\\u{2029}]");
    }

    #[test]
    fn segments_use_utf8_byte_offsets() {
        // "é" is 2 bytes, so "foo" sits at bytes 9..12.
        assert_eq!(
            parts(&match_line("  héllo foo wörld\n", &[(9, 12)])),
            "héllo [foo] wörld"
        );
        assert_eq!(parts(&match_line("plain line\r\n", &[])), "plain line");
        let long = format!("{}foo", "x".repeat(100));
        assert_eq!(
            parts(&match_line(&long, &[(100, 103)])),
            format!("…{}[foo]", "x".repeat(30))
        );
    }

    #[test]
    fn only_the_lines_own_byte_order_mark_goes() {
        // The BOM before the line's text is white space and is trimmed; one inside the line stays.
        assert_eq!(parts(&match_line("\u{feff}a\u{feff}b", &[(4, 7)])), "a[\u{feff}]b");
        assert_eq!(parts(&match_line("a\u{feff}b", &[(0, 1)])), "[a]\u{feff}b");
    }

    #[test]
    fn segments_drop_offsets_past_the_end_and_keep_the_rest() {
        let m = match_line("abc", &[(0, 1), (2, 99)]);
        let got = segments(&m);
        assert_eq!(got.len(), 3);
        assert!(got[1].hit);
        assert_eq!(got[2].text, "bc");
        assert_eq!(segments(&RgMatch::default())[0].text, "");
    }
}
