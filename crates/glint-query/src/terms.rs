//! Splitting a query into terms, and the terms that name a path.

/// Splits a query into terms; "double quotes" keep spaces in one term.
///
/// `tests/fixtures/filter-syntax.txt` guards this, `range` and `Range::holds` against glint-model's copies.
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

/// The lowercase form names and terms are compared in.
#[must_use]
pub fn fold(text: &str) -> String {
    text.to_lowercase()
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
