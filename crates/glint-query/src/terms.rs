//! Splitting a query into terms, and the terms that name a path.

use std::borrow::Cow;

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
    const DOT: char = '\u{307}';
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
