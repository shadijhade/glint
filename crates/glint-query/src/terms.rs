//! Splitting a query into terms, the form they are compared in, and the terms that name a path.

use std::borrow::Cow;
use std::ops::Range;

/// The dot of an i where it is a character of its own.
const DOT: char = '\u{307}';

/// The letters that [`fold`] makes an i. To what only ignores case, i and I are one letter, and İ and ı two others.
pub const AN_I: [char; 4] = ['i', 'I', 'ı', 'İ'];

/// Splits a query into terms; "double quotes" keep spaces in one term.
#[must_use]
pub fn terms(query: &str) -> Vec<String> {
    let mut terms = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for c in query.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !current.is_empty() {
                    terms.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        terms.push(current);
    }
    terms
}

/// The form a search compares names and terms in: lowercase, with İ and ı as i ([`fold_lower`]). Texts that are alike in
/// it can be two names to Windows, so it finds names and never tells whether two are the same.
#[must_use]
pub fn fold(text: &str) -> String {
    let lower = text.to_lowercase();
    match fold_lower(&lower) {
        Cow::Owned(folded) => folded,
        Cow::Borrowed(_) => lower,
    }
}

/// What [`fold`] makes of a text that is lowercase already. Turkish writes i in capitals as İ, which is an i and a
/// combining dot in lowercase, and ı as I, which is i in lowercase: without the dot, and with ı as i, each is found by
/// the other. Never longer than `lower`.
#[must_use]
pub fn fold_lower(lower: &str) -> Cow<'_, str> {
    if lower.is_ascii() || !lower.contains(['ı', DOT]) {
        return Cow::Borrowed(lower);
    }
    let mut out = String::with_capacity(lower.len());
    for c in lower.chars() {
        match c {
            'ı' => out.push('i'),
            DOT if out.ends_with('i') => {}
            c => out.push(c),
        }
    }
    Cow::Owned(out)
}

/// The characters of `text` that those of `fold(text)` are made of, in the same order and each with the byte it
/// begins at: all but the dots that [`fold`] leaves out.
pub fn unfolded(text: &str) -> impl Iterator<Item = (usize, char)> {
    let mut after_i = false;
    text.char_indices().filter(move |&(_, c)| {
        let left_out = c == DOT && after_i;
        after_i = left_out || AN_I.contains(&c);
        !left_out
    })
}

/// Where `text` has `words`, each as [`fold`] makes it: what to mark in a text that a search found. In bytes of `text`,
/// every place of the first word before those of the second.
#[must_use]
pub fn places(text: &str, words: &[String]) -> Vec<Range<usize>> {
    let folded = fold(text);
    // Where each character begins in `folded`, and where the one it is made of does in `text`.
    let starts: Vec<(usize, usize)> = folded
        .char_indices()
        .zip(unfolded(text))
        .map(|((at, _), (written, _))| (at, written))
        .chain([(folded.len(), text.len())])
        .collect();
    let written = |at: usize| {
        let found = starts.binary_search_by_key(&at, |&(at, _)| at).ok()?;
        starts.get(found).map(|&(_, written)| written)
    };
    words
        .iter()
        .filter(|word| !word.is_empty())
        .flat_map(|word| folded.match_indices(word.as_str()))
        .filter_map(|(at, word)| Some(written(at)?..written(at + word.len())?))
        .collect()
}

/// Whether a query term matches against the item's path rather than its base name alone: any term
/// containing a path separator (`\` or `/`) or starting with `path:`.
#[must_use]
pub fn is_path_term(term: &str) -> bool {
    term.contains(['\\', '/']) || after_path_key(term).is_some()
}

/// The text after a leading `path:` (any case), if the term starts with it.
fn after_path_key(term: &str) -> Option<&str> {
    let (key, rest) = term.split_at_checked(5)?;
    key.eq_ignore_ascii_case("path:").then_some(rest)
}

/// Normalizes a path term. It turns `/` into `\`, strips `path:` and `\\?\`, collapses duplicate slashes and
/// trims a trailing backslash below the root. Plain name terms are unchanged.
#[must_use]
pub fn clean_term(term: &str) -> String {
    if !is_path_term(term) {
        return term.to_string();
    }
    let rest = after_path_key(term).unwrap_or(term);
    let rest = rest.strip_prefix(r"\\?\").unwrap_or(rest);
    let mut out = String::with_capacity(rest.len());
    let mut prev_slash = false;
    for (i, c) in rest.chars().enumerate() {
        let c = if c == '/' { '\\' } else { c };
        if c == '\\' {
            if prev_slash && i > 1 {
                continue;
            }
            prev_slash = true;
        } else {
            prev_slash = false;
        }
        out.push(c);
    }
    while out.len() > 1 && out.ends_with('\\') && !(out.len() == 3 && out.as_bytes()[1] == b':') {
        out.pop();
    }
    out
}

/// Splits a drive prefix (`C:` or `C:\Users\me`) into the uppercase drive letter and the path below the root.
pub fn split_drive_term(term: &str) -> Option<(char, &str)> {
    let (drive, rest) = term.split_once(':')?;
    let letter = drive.parse::<char>().ok().filter(char::is_ascii_alphabetic)?;
    if !(rest.is_empty() || rest.starts_with(['\\', '/'])) {
        return None;
    }
    Some((letter.to_ascii_uppercase(), rest.trim_start_matches(['\\', '/'])))
}
