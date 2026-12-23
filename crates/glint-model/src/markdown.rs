//! Markdown helpers for a document's title, used by the folded README card, and for deciding which links a preview
//! may follow. The patterns are written by hand and use JavaScript's meaning of `\s`, `.` and `trim` where Rust's
//! differ. No function returns an index. Everything takes and returns whole strings.

use crate::front_matter::front_matter;
use crate::text::trim;
use regex::{Captures, Regex};
use std::sync::LazyLock;

/// JavaScript's `\s`, as a regex class body: tab, line feed, vertical tab, form feed, carriage return,
/// the space characters (no-break and the Unicode space separators), U+FEFF and the two line separators.
/// Rust's `char::is_whitespace` differs (it accepts U+0085 and not U+FEFF), so the set is listed.
const JS_SPACE: &str =
    r"\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";

/// JavaScript's `.` (without the `s` flag): any character except the line terminators.
const JS_DOT: &str = r"[^\n\r\x{2028}\x{2029}]";

/// Compiles one of this file's patterns. The patterns are constants written in this file, so a failure
/// to compile would be a bug here, not something the input can cause. Each one is compiled once, on
/// first use, and kept in a `static`.
///
/// # Panics
///
/// If `source` isn't a valid pattern.
fn compile(source: &str) -> Regex {
    Regex::new(source).expect("markdown.rs patterns are constants and always compile")
}

/// Whether `s` starts with `prefix`, ignoring ASCII case.
fn has_prefix_ignore_case(s: &str, prefix: &str) -> bool {
    s.as_bytes()
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
}

/// `/^[a-z][a-z\d+.-]*:/i`: a URL scheme, such as `javascript:` or `file:`.
fn has_scheme(s: &str) -> bool {
    let bytes = s.as_bytes();
    match bytes.split_first() {
        Some((first, rest)) if first.is_ascii_alphabetic() => {
            let end = rest
                .iter()
                .position(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-')))
                .unwrap_or(rest.len());
            rest.get(end) == Some(&b':')
        }
        _ => false,
    }
}

/// `/^[a-z]:[\\/]/i`: a Windows drive path such as `C:\notes` or `C:/notes`.
fn has_drive_letter(s: &str) -> bool {
    matches!(s.as_bytes(), [drive, b':', sep, ..] if drive.is_ascii_alphabetic() && matches!(sep, b'\\' | b'/'))
}

/// Links a Markdown preview may follow: anchors within the file, web and e-mail addresses, and paths.
/// Returns the link trimmed, or `None` when it goes nowhere (a script, data or file URL, or nothing at all).
#[must_use]
pub fn safe_href(href: &str) -> Option<&str> {
    let value = trim(href);
    // A browser drops leading control characters before reading the scheme, so a link that starts with one
    // could still be a script URL: it goes nowhere.
    if value.is_empty() || value.starts_with(char::is_control) {
        return None;
    }
    if ["http:", "https:", "mailto:"]
        .iter()
        .any(|prefix| has_prefix_ignore_case(value, prefix))
        || value.starts_with('#')
    {
        return Some(value);
    }
    // Any other scheme (javascript:, data:, file:...) goes nowhere; C:\... is a path.
    if has_scheme(value) && !has_drive_letter(value) {
        return None;
    }
    Some(value)
}

/// A line of Markdown as plain text: links as their text, without pictures, emphasis, code marks or HTML tags, and a
/// blank for `<br>`. A sign after a backslash is only itself: `\*` begins no emphasis.
fn plain(line: &str) -> String {
    // Patterns are compiled once, because every line shares them. The first part of each is a sign after a backslash,
    // which it leaves as it is, and the last one takes the backslash away.
    static IMAGE: LazyLock<Regex> = LazyLock::new(|| compile(r"(\\[[:punct:]])|!\[(?:\\.|[^\]\\])*\]\([^)]*\)"));
    static LINK: LazyLock<Regex> = LazyLock::new(|| compile(r"(\\[[:punct:]])|\[((?:\\.|[^\]\\])*)\]\([^)]*\)"));
    static TAG: LazyLock<Regex> = LazyLock::new(|| compile(r"(\\[[:punct:]])|<[^>]*>"));
    static CLOSING_HASHES: LazyLock<Regex> = LazyLock::new(|| compile(&format!("[{JS_SPACE}]+#+[{JS_SPACE}]*$")));
    static EMPHASIS: LazyLock<Regex> = LazyLock::new(|| compile(r"\\([[:punct:]])|[*_`~]+"));

    let s = IMAGE.replace_all(line, "${1}");
    let s = LINK.replace_all(&s, "${1}${2}");
    let s = TAG.replace_all(&s, |tag: &Captures<'_>| match (tag.get(0), tag.get(1)) {
        (_, Some(sign)) => sign.as_str().to_owned(),
        (Some(tag), None) if has_prefix_ignore_case(tag.as_str(), "<br") => " ".to_owned(),
        _ => String::new(),
    });
    let s = CLOSING_HASHES.replace(&s, "");
    let s = EMPHASIS.replace_all(&s, "${1}");
    let s: String = s.replace("&nbsp;", " ");
    trim(&s).to_string()
}

/// An ATX heading of level one, `# Title`, with up to three spaces before the mark (`^ {0,3}#\s+(.*)$`).
/// Returns the text after the mark, untrimmed.
fn atx_h1(line: &str) -> Option<&str> {
    // Compiled once, because every line shares the pattern.
    static ATX_H1: LazyLock<Regex> = LazyLock::new(|| compile(&format!("^ {{0,3}}#[{JS_SPACE}]+({JS_DOT}*)$")));
    ATX_H1.captures(line)?.get(1).map(|m| m.as_str())
}

/// A level-one heading written as HTML: `<h1 ...>Title</h1>`. The close tag may be missing at the end of
/// the line, and the `\b` after `h1` keeps `<h10>` from matching. Returns the text inside the tags.
fn html_h1(line: &str) -> Option<&str> {
    // Compiled once, because every line shares the pattern.
    static HTML_H1: LazyLock<Regex> =
        LazyLock::new(|| compile(&format!(r"(?i)<h1(?-u:\b)[^>]*>({JS_DOT}*?)(?:</h1>|$)")));
    HTML_H1.captures(line)?.get(1).map(|m| m.as_str())
}

/// A setext underline under a title: up to three spaces, then one or more `=` (`^ {0,3}=+\s*$`).
fn is_setext_underline(line: &str) -> bool {
    // Compiled once, because every line shares the pattern.
    static SETEXT: LazyLock<Regex> = LazyLock::new(|| compile(&format!("^ {{0,3}}=+[{JS_SPACE}]*$")));
    SETEXT.is_match(line)
}

/// Removes a leading block marker (a heading mark, `>`, a bullet or a number) and the space after it,
/// so the text of a list item or quote can be a title too.
fn strip_block_marker(line: &str) -> String {
    // Compiled once, because every line shares the pattern.
    static BLOCK_MARKER: LazyLock<Regex> =
        LazyLock::new(|| compile(&format!("^ {{0,3}}(?:#{{1,6}}|>|[-*+]|[0-9]+[.)])[{JS_SPACE}]+")));
    BLOCK_MARKER.replace(line, "").into_owned()
}

/// A Markdown document's title: its first top heading (`# Title`, `Title` over `===`, or `<h1>`), else the title among
/// its properties ([`front_matter`]), else the first line of text that has a letter in it. Only the first 300 lines of
/// the text are read.
pub fn markdown_title(source: &str) -> String {
    // Patterns are compiled once, because every line shares them.
    static LETTER: LazyLock<Regex> = LazyLock::new(|| compile(r"\p{L}"));
    static ONLY_SEPARATORS: LazyLock<Regex> = LazyLock::new(|| compile(&format!("^[-=|:{JS_SPACE}]+$")));

    // At most 300 lines are read. A carriage return is only dropped when a line feed follows it, so a lone trailing
    // "\r" stays.
    let front = front_matter(source);
    let mut lines: Vec<&str> = Vec::new();
    let mut rest = front.as_ref().map_or(source, |front| front.text);
    while lines.len() < 300 {
        if let Some((line, after)) = rest.split_once('\n') {
            lines.push(line.strip_suffix('\r').unwrap_or(line));
            rest = after;
        } else {
            lines.push(rest);
            break;
        }
    }

    for (i, line) in lines.iter().enumerate() {
        let heading = atx_h1(line).or_else(|| html_h1(line));
        let title = match heading {
            Some(text) => plain(text),
            None if lines.get(i + 1).is_some_and(|next| is_setext_underline(next)) => plain(line),
            None => String::new(),
        };
        if !title.is_empty() {
            return title;
        }
    }

    if let Some(title) = front.as_ref().and_then(|front| front.title()) {
        return title.to_owned();
    }

    for line in &lines {
        let title = plain(&strip_block_marker(line));
        let has_letter = LETTER.is_match(&title);
        let only_separators = ONLY_SEPARATORS.is_match(&title);
        if has_letter && !only_separators {
            return title;
        }
    }
    String::new()
}

/// A Markdown document without the top heading it begins with (`# Title`, or `Title` over `===`): for where its title
/// stands over it already.
#[must_use]
pub fn without_title(source: &str) -> &str {
    let text = source.trim_start_matches(['\u{FEFF}', '\r', '\n']);
    let mut lines = text.split_inclusive('\n');
    let (first, second) = (lines.next().unwrap_or_default(), lines.next().unwrap_or_default());
    let rest = text.strip_prefix(first).unwrap_or_default();
    if atx_h1(first.trim_end()).is_some() {
        return rest;
    }
    if !first.trim().is_empty() && is_setext_underline(second.trim_end()) {
        return rest.strip_prefix(second).unwrap_or_default();
    }
    source
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_title_leaves_out_the_top_heading_it_begins_with() {
        for (source, left) in [
            ("# Glint\n\nA file explorer", "\nA file explorer"),
            ("\u{FEFF}\r\n# Glint\r\nA file explorer", "A file explorer"),
            ("Glint\n=====\nA file explorer", "A file explorer"),
            ("# Glint", ""),
            // One further down is a part of the text, and so is a smaller one.
            ("A file explorer\n\n# Glint", "A file explorer\n\n# Glint"),
            ("## Glint\nA file explorer", "## Glint\nA file explorer"),
            ("\n=====\nA", "\n=====\nA"),
            ("", ""),
        ] {
            assert_eq!(without_title(source), left, "{source:?}");
        }
    }

    #[test]
    fn safe_href_refuses_script_data_and_file_urls() {
        assert_eq!(safe_href("javascript:alert(1)"), None);
        assert_eq!(safe_href(" JavaScript:alert(1)"), None);
        assert_eq!(safe_href("data:text/html,<b>"), None);
        assert_eq!(safe_href("file:///C:/x"), None);
    }

    #[test]
    fn safe_href_refuses_a_scheme_hidden_behind_a_control_character() {
        // A browser drops leading control characters before reading the scheme, so the link must not pass.
        assert_eq!(safe_href("\u{1}javascript:alert(1)"), None);
        assert_eq!(safe_href("\u{85}javascript:alert(1)"), None);
    }

    #[test]
    fn safe_href_keeps_web_mail_anchor_and_path_links() {
        assert_eq!(safe_href("https://example.com"), Some("https://example.com"));
        assert_eq!(safe_href("#install"), Some("#install"));
        assert_eq!(safe_href("docs/a.md"), Some("docs/a.md"));
        assert_eq!(safe_href("C:\\notes\\a.md"), Some("C:\\notes\\a.md"));
    }

    #[test]
    fn safe_href_refuses_an_empty_link() {
        assert_eq!(safe_href(""), None);
    }

    // Not in the check file: the mail scheme, a no-break space around a link, and a bare drive letter.
    #[test]
    fn safe_href_allows_mail_and_trims_js_whitespace() {
        assert_eq!(safe_href("MAILTO:a@example.com"), Some("MAILTO:a@example.com"));
        assert_eq!(
            safe_href("\u{A0}https://example.com\u{FEFF}"),
            Some("https://example.com")
        );
        assert_eq!(safe_href("C:"), None);
    }

    #[test]
    fn markdown_title_reads_the_first_heading_after_html() {
        assert_eq!(
            markdown_title(
                "<div align=\"center\">\n\n<img src=\"logo.svg\" width=\"96\" alt=\"Glint logo\">\n\n# Glint\n\n**A file explorer**"
            ),
            "Glint"
        );
    }

    #[test]
    fn markdown_title_reads_a_setext_heading_with_emphasis_removed() {
        assert_eq!(markdown_title("Project *Name*\n=====\n\nText"), "Project Name");
    }

    #[test]
    fn markdown_title_reads_an_html_h1_and_drops_its_tags() {
        assert_eq!(markdown_title("<h1 align=\"center\">My <b>App</b></h1>"), "My App");
    }

    #[test]
    fn markdown_title_skips_badges_and_takes_the_first_text_line() {
        assert_eq!(
            markdown_title("[![build](https://x/badge.svg)](https://x)\n\nA tool that does `things`.\n\n## Install"),
            "A tool that does things."
        );
    }

    #[test]
    fn markdown_title_drops_closing_hashes_and_link_targets() {
        assert_eq!(markdown_title("# [Docs](https://example.com) #\n"), "Docs");
    }

    #[test]
    fn markdown_title_keeps_the_signs_after_a_backslash() {
        assert_eq!(markdown_title(r"# R\&D budget \#4"), "R&D budget #4");
        assert_eq!(
            markdown_title(r"# a \< b \> c, snake\_case and *more*"),
            "a < b > c, snake_case and more"
        );
        assert_eq!(
            markdown_title(r"# [The \[old\] plan](x) in C:\Work"),
            r"The [old] plan in C:\Work"
        );
    }

    #[test]
    fn markdown_title_tells_the_properties_from_the_text() {
        // A comment among them isn't a heading, and neither is the last of them, over its line of `---`.
        let with = |text| {
            markdown_title(&format!(
                "---\n# shown in the list\ntitle: A *page*\ntags: [a]\n---\n{text}"
            ))
        };
        assert_eq!(with("Text.\n\n# Heading\n"), "Heading");
        assert_eq!(with("Text.\n"), "A *page*");
        assert_eq!(markdown_title("---\ntags: [a]\n---\nText.\n"), "Text.");
    }

    #[test]
    fn markdown_title_is_empty_without_any_text() {
        assert_eq!(markdown_title("\n\n"), "");
    }

    #[test]
    fn markdown_title_reads_only_the_first_300_lines() {
        // At most 300 lines are read, so a heading after line 300 is never seen.
        let late = format!("{}# Late", "\n".repeat(300));
        assert_eq!(markdown_title(&late), "");
        let just_in = format!("{}# Late", "\n".repeat(299));
        assert_eq!(markdown_title(&just_in), "Late");
    }

    #[test]
    fn repeated_calls_give_the_same_answers() {
        // The patterns are compiled on first use and reused; a second call must not see different text.
        let text = "# Glint\n\nText";
        assert_eq!(markdown_title(text), "Glint");
        assert_eq!(markdown_title(text), "Glint");
        assert_eq!(markdown_title("<h1>Glint</h1>"), "Glint");
        assert_eq!(safe_href(" https://a.example "), Some("https://a.example"));
    }
}
