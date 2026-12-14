//! What a Markdown document begins with when its first line is `---`: its properties, such as a title, a date and tags,
//! which sites, wikis and note-taking apps keep there in YAML.
//!
//! This is no YAML parser, and nothing in it calls itself. It reads what people write there: names with texts, numbers,
//! dates and lists, also where YAML is stricter, as about a text with `: ` in it. What is nested deeper stays as it is
//! written.

use crate::cut::Cut;
use std::iter::once;
use std::str::Chars;

/// What YAML takes for the space between two words.
const BLANKS: [char; 2] = [' ', '\t'];

/// What begins a line that has no name at its start, in YAML or in Markdown.
const SIGNS: &str = "-?:,[]{}#&*!|>'\"%@`";

/// One property of a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Property {
    /// What it is called.
    pub name: String,
    /// What it is.
    pub value: Value,
}

/// The value of a [`Property`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// A text, a number, a date or the like, as it reads, or nothing. What is nested is the lines it is written on.
    Text(String),
    /// A list, each of its items as a text.
    List(Vec<String>),
}

/// A document apart from what stands before its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontMatter<'a> {
    /// The properties, in their order. There are none of a document that has only the marks, or TOML, which isn't
    /// read.
    pub properties: Vec<Property>,
    /// The document's text: what comes after the line of the closing mark.
    pub text: &'a str,
}

impl FrontMatter<'_> {
    /// The document's title, when its properties have one.
    #[must_use]
    pub fn title(&self) -> Option<&str> {
        self.properties.iter().find_map(|property| match &property.value {
            Value::Text(title) if property.name.eq_ignore_ascii_case("title") => {
                Some(title.trim()).filter(|title| !title.is_empty())
            }
            _ => None,
        })
    }
}

/// Tells a Markdown document's text from the properties before it. `None` when it begins with its text.
///
/// The properties are between two lines of `---`. That is also how Markdown writes a line across the page, so what is
/// between them has to read as properties. Some sites keep TOML there instead, between two lines of `+++`.
#[must_use]
pub fn front_matter(source: &str) -> Option<FrontMatter<'_>> {
    let (first, body) = source.split_once('\n')?;
    let mark = without_end(first);
    if !matches!(mark, "---" | "+++") {
        return None;
    }
    let mut at = 0;
    for line in body.split_inclusive('\n') {
        let next = at + line.len();
        if without_end(line) == mark {
            let properties = match mark {
                "---" => properties(body.cut(..at))?,
                _ => Vec::new(),
            };
            return Some(FrontMatter {
                properties,
                text: body.cut(next..),
            });
        }
        at = next;
    }
    None
}

/// `line` without its line end and the blanks before it.
fn without_end(line: &str) -> &str {
    line.trim_end_matches([' ', '\t', '\r', '\n'])
}

/// The properties written in `yaml`, or `None` when a line of it is something else.
fn properties(yaml: &str) -> Option<Vec<Property>> {
    let mut lines = yaml.lines().skip_while(|line| says_nothing(line)).peekable();
    let mut properties = Vec::new();
    while let Some(line) = lines.next() {
        let (name, inline) = named(line)?;
        let mut below = Vec::new();
        while let Some(line) = lines.next_if(|line| goes_on(line)) {
            below.push(line);
        }
        let value = value_of(inline, &below);
        properties.push(Property { name, value });
    }
    Some(properties)
}

/// Whether `line` is blank or a comment.
fn says_nothing(line: &str) -> bool {
    let line = line.trim_start();
    line.is_empty() || line.starts_with('#')
}

/// Whether `line` goes on with the property above it. What belongs to a name is indented, except the items of a list,
/// which may start below the name itself, and the end of what is in brackets.
fn goes_on(line: &str) -> bool {
    says_nothing(line) || line.starts_with([' ', '\t', ']', '}']) || is_item(line)
}

/// Whether `line` starts an item of a list.
fn is_item(line: &str) -> bool {
    let item = line.strip_prefix('-');
    item.is_some_and(|rest| rest.is_empty() || rest.starts_with(BLANKS))
}

/// The name `line` starts with and what comes after its colon, as in `title: My page`.
fn named(line: &str) -> Option<(String, &str)> {
    let ends_a_name = |value: &str| value.is_empty() || value.starts_with(BLANKS);
    if let Some((name, rest)) = quoted(line) {
        let value = rest.trim_start_matches(BLANKS).strip_prefix(':')?;
        return ends_a_name(value).then_some((name, value));
    }
    if line.starts_with(|c: char| c.is_whitespace() || SIGNS.contains(c)) {
        return None;
    }
    let colon = line.match_indices(':').map(|(at, _)| at);
    let at = colon.into_iter().find(|at| ends_a_name(line.cut(at + 1..)))?;
    Some((line.cut(..at).trim_end().to_owned(), line.cut(at + 1..)))
}

/// The value that starts after a name's colon with `inline` and goes on with the lines `below`.
fn value_of(inline: &str, below: &[&str]) -> Value {
    let inline = without_comment(inline).trim();
    if let Some(wraps) = announces_lines(inline) {
        return Value::Text(if wraps { wrapped(below) } else { kept(below) });
    }
    if !inline.is_empty() {
        return on_one_line(once(inline).chain(below.iter().copied()));
    }
    let lines = told(below);
    match lines.first() {
        Some(first) if is_item(first) => Value::List(items(&lines)),
        Some(first) if named(first).is_some() => Value::Text(lines.join("\n")),
        _ => on_one_line(lines.into_iter()),
    }
}

/// What stands on `lines`, as if it were written on a single one: a list in brackets or a text.
fn on_one_line<'a>(lines: impl Iterator<Item = &'a str>) -> Value {
    let text = joined(lines);
    listed(&text).map_or_else(|| Value::Text(unquoted(text)), Value::List)
}

/// `lines` as one, without their comments.
fn joined<'a>(lines: impl Iterator<Item = &'a str>) -> String {
    let parts = lines.map(|line| without_comment(line).trim());
    parts.filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
}

/// The items of a list written on `lines`, which start with one of them.
fn items(lines: &[&str]) -> Vec<String> {
    let mut items: Vec<Vec<String>> = Vec::new();
    for line in lines {
        match items.last_mut() {
            Some(item) if !is_item(line) => item.push((*line).to_owned()),
            // What is in an item starts after its dash.
            _ => items.push(vec![line.replacen('-', " ", 1)]),
        }
    }
    let text_of = |item: Vec<String>| {
        let item: Vec<&str> = item.iter().map(String::as_str).collect();
        let lines = told(&item);
        match lines.first() {
            Some(first) if is_item(first) || named(first).is_some() => lines.join("\n"),
            _ => unquoted(joined(lines.into_iter())),
        }
    };
    items.into_iter().map(text_of).collect()
}

/// The lines that say something, moved to the left as far as the one that is furthest there.
fn told<'a>(lines: &[&'a str]) -> Vec<&'a str> {
    let told = lines.iter().copied().filter(|line| !says_nothing(line));
    let indent = told.clone().map(indent_of).min().unwrap_or_default();
    told.map(|line| line.cut(indent..)).collect()
}

/// How many blanks `line` starts with. Each is one byte.
fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches(BLANKS).len()
}

/// Whether `inline` says that the value is on the lines below, for a text of several lines: `|` when they stay as they
/// are, which gives `false`, or `>` when they wrap, which gives `true`.
fn announces_lines(inline: &str) -> Option<bool> {
    let details = inline.strip_prefix(['|', '>'])?;
    let only_details = details.chars().all(|c| matches!(c, '+' | '-' | '1'..='9'));
    only_details.then(|| inline.starts_with('>'))
}

/// The lines of a text of several, without what they are indented by and the blank ones at the end.
fn kept(lines: &[&str]) -> String {
    let full = lines.iter().filter(|line| !line.trim().is_empty());
    let indent = full.map(|line| indent_of(line)).min().unwrap_or_default();
    let lines: Vec<&str> = lines
        .iter()
        .map(|line| line.get(indent..).unwrap_or_default())
        .collect();
    lines.join("\n").trim_end().to_owned()
}

/// A text that wraps onto `lines`: each blank one among them ends a line of the text.
fn wrapped(lines: &[&str]) -> String {
    let mut text = String::new();
    for line in lines.iter().map(|line| line.trim()) {
        if line.is_empty() {
            text.push('\n');
        } else {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push(' ');
            }
            text.push_str(line);
        }
    }
    text.trim().to_owned()
}

/// `line` up to the comment at its end: a `#` after a blank or at the start, outside quotes.
fn without_comment(line: &str) -> &str {
    let mut quote = None;
    let mut before = ' ';
    let mut chars = line.char_indices();
    while let Some((at, c)) = chars.next() {
        match quote {
            Some('"') if c == '\\' => {
                chars.next();
            }
            Some(open) if c == open => quote = None,
            Some(_) => {}
            None if c == '#' && BLANKS.contains(&before) => return line.cut(..at),
            // Not the apostrophe in a word, but the second of the two that are one in single quotes.
            None if matches!((before, c), (' ' | '\t' | '[' | '{' | ',', '"' | '\'') | ('\'', '\'')) => {
                quote = Some(c);
            }
            None => {}
        }
        before = c;
    }
    line
}

/// `text` as it reads when all of it is in quotes, or as it is.
fn unquoted(text: String) -> String {
    match quoted(&text) {
        Some((read, rest)) if rest.trim().is_empty() => read,
        _ => text,
    }
}

/// What is in the quotes `text` starts with, as it reads, and what comes after them.
fn quoted(text: &str) -> Option<(String, &str)> {
    let mut rest = text.chars();
    let quote = rest.next().filter(|c| matches!(c, '"' | '\''))?;
    let mut read = String::new();
    loop {
        match rest.next()? {
            '\\' if quote == '"' => read.push(escaped(&mut rest)?),
            c if c != quote => read.push(c),
            // Two single quotes are one in the text.
            '\'' if rest.as_str().starts_with('\'') => {
                rest.next();
                read.push('\'');
            }
            _ => return Some((read, rest.as_str())),
        }
    }
}

/// The character written after a backslash, which is read from `rest`.
fn escaped(rest: &mut Chars<'_>) -> Option<char> {
    let digits = match rest.next()? {
        'n' => return Some('\n'),
        't' => return Some('\t'),
        'x' => 2,
        'u' => 4,
        'U' => 8,
        // A quote, a backslash, a slash.
        itself => return Some(itself),
    };
    let (code, after) = rest.as_str().split_at_checked(digits)?;
    *rest = after.chars();
    char::from_u32(u32::from_str_radix(code, 16).ok()?)
}

/// The items of a list written in brackets, `[a, "b, c"]`, when `text` is one.
fn listed(text: &str) -> Option<Vec<String>> {
    let mut rest = text.strip_prefix('[')?;
    let mut items = Vec::new();
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix(']') {
            return after.trim().is_empty().then_some(items);
        }
        let (item, after) = quoted(rest).or_else(|| up_to_separator(rest))?;
        items.push(item);
        let after = after.trim_start();
        rest = match after.strip_prefix(',') {
            Some(next) => next,
            None if after.starts_with(']') => after,
            None => return None,
        };
    }
}

/// An item of a list in brackets that isn't in quotes, and what comes after it from its separator on. What has brackets
/// of its own is one item, as it is written.
fn up_to_separator(text: &str) -> Option<(String, &str)> {
    let mut inside = 0_usize;
    for (at, c) in text.char_indices() {
        match c {
            ',' | ']' if inside == 0 => return Some((text.cut(..at).trim().to_owned(), text.cut(at..))),
            '[' | '{' => inside += 1,
            ']' | '}' => inside = inside.saturating_sub(1),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &str) -> Value {
        Value::Text(value.to_owned())
    }

    fn list(items: &[&str]) -> Value {
        Value::List(items.iter().map(|&item| item.to_owned()).collect())
    }

    /// The properties of a document that has `yaml` before its text.
    fn read(yaml: &str) -> Vec<(String, Value)> {
        let source = format!("---\n{yaml}\n---\nText");
        let front = front_matter(&source).unwrap_or_else(|| panic!("no properties in {yaml:?}"));
        assert_eq!(front.text, "Text");
        let properties = front.properties.into_iter();
        properties.map(|property| (property.name, property.value)).collect()
    }

    /// The value of the only property in `yaml`.
    #[track_caller]
    fn value(yaml: &str) -> Value {
        let mut properties = read(yaml);
        assert_eq!(properties.len(), 1, "{properties:?}");
        properties.remove(0).1
    }

    #[test]
    fn reads_what_a_post_begins_with() {
        let post = concat!(
            "# How it is shown\n",
            "layout: post\n",
            "title:  \"Welcome: a *tour*\"   # shown in the list\n",
            "date:   2026-12-14 16:16:01 +0300\n",
            "\n",
            "categories: [news, \"tips, tricks\", 'it''s']\n",
            "tags:\n",
            "  - rust\n",
            "  - \"c#\"\n",
            "draft: false\n",
            "link: https://example.com/a#top\n",
            "cover:",
        );
        let expected = [
            ("layout", text("post")),
            ("title", text("Welcome: a *tour*")),
            ("date", text("2026-12-14 16:16:01 +0300")),
            ("categories", list(&["news", "tips, tricks", "it's"])),
            ("tags", list(&["rust", "c#"])),
            ("draft", text("false")),
            ("link", text("https://example.com/a#top")),
            ("cover", text("")),
        ];
        assert_eq!(read(post), expected.map(|(name, value)| (name.to_owned(), value)));
    }

    #[test]
    fn the_marks_are_the_first_line_and_the_next_one_like_it() {
        let text_of = |source| front_matter(source).map(|front| front.text);
        assert_eq!(text_of("---\na: 1\n---\n# Title\n"), Some("# Title\n"));
        assert_eq!(text_of("---  \r\na: 1\r\n---\t\r\n\r\nText"), Some("\r\nText"));
        assert_eq!(text_of("---\na: 1\n---"), Some(""), "nothing after them");
        assert_eq!(text_of("---\n---\nText"), Some("Text"), "nothing between them");
        assert_eq!(
            text_of("---\na: 1\n ---\n----\n---\nText"),
            None,
            "a line that isn't a property"
        );
        for source in [
            "",
            "---",
            "Text\n---\na: 1\n---\n",
            "\n---\na: 1\n---\n",
            " ---\na: 1\n---\n",
            "----\na: 1\n----\n",
            "---\na: 1\n",
            "---\na: 1\n+++\n",
        ] {
            assert_eq!(text_of(source), None, "{source:?}");
        }
    }

    #[test]
    fn a_text_between_two_lines_across_the_page_is_the_documents() {
        for text in [
            "\n# Title\n\nSome text.\n",
            "Some text.",
            "**Date:** today",
            "[home]: https://example.com",
            "- one\n- two",
            "> Note: quoted",
            "| a: | b: |",
            "title: A page\nand a line of text",
        ] {
            assert_eq!(front_matter(&format!("---\n{text}\n---\n")), None, "{text:?}");
        }
    }

    #[test]
    fn toml_is_before_the_text_but_not_read() {
        let front = front_matter("+++\ntitle = \"a: b\"\n+++\nText").expect("TOML's marks");
        assert_eq!((front.properties.len(), front.text), (0, "Text"));
    }

    #[test]
    fn a_text_is_read_however_it_is_written() {
        for (yaml, expected) in [
            ("a: one: two", "one: two"),
            ("a: don't # stop", "don't"),
            ("a: #not a comment, but nothing", ""),
            ("a: b#c", "b#c"),
            ("a: 'it''s # 1'  # but this is", "it's # 1"),
            (
                r#"a: "tab\there \"and\" C:\\ \u00e9\x41 # 1" # but this is"#,
                "tab\there \"and\" C:\\ éA # 1",
            ),
            // What isn't all in quotes, or isn't right in them, stays as it is.
            (r#"a: "one" and "two""#, r#""one" and "two""#),
            (r#"a: "\ud83d""#, r#""\ud83d""#),
            ("a: 'never closed", "'never closed"),
            ("a: one\n  two # and\n\n  three", "one two three"),
            ("a: \"one\n  two\"", "one two"),
            ("a:\n  one\n  two", "one two"),
            (
                "a: |\n  one\n    two # kept\n\n  three\n\n",
                "one\n  two # kept\n\nthree",
            ),
            ("a: >-\n  one\n  two\n\n  three\n", "one two\nthree"),
            ("a: |2+ # a comment\n    one", "one"),
            ("a: > one", "> one"),
            ("a: {b: 1, c: [2]}", "{b: 1, c: [2]}"),
            ("\"a b\" : c", "c"),
        ] {
            assert_eq!(value(yaml), text(expected), "{yaml:?}");
        }
    }

    #[test]
    fn a_list_is_read_however_it_is_written() {
        for (yaml, expected) in [
            ("a: []", &[][..]),
            ("a: [one, two,]", &["one", "two"]),
            ("a: [\n  one, # the first\n  \"two\"\n]", &["one", "two"]),
            ("a:\n  [one, {b: [1, 2]}, [3, 4]]", &["one", "{b: [1, 2]}", "[3, 4]"]),
            ("a:\n- one\n# a comment\n- 'two' # and\n-", &["one", "two", ""]),
            ("a:\n  - one\n    more\n\n  - \"two\"", &["one more", "two"]),
            ("a:\n  - b: 1\n    c: 2\n  - - 3\n    - 4", &["b: 1\nc: 2", "- 3\n- 4"]),
        ] {
            assert_eq!(value(yaml), list(expected), "{yaml:?}");
        }
        // These only look like one.
        assert_eq!(value("a: [x] done"), text("[x] done"));
        assert_eq!(value("a: [one, two"), text("[one, two"));
        assert_eq!(value("a: [\"one\" two]"), text("[\"one\" two]"));
    }

    #[test]
    fn what_is_nested_is_the_lines_it_is_written_on() {
        let nested = "author:\n  name: Jane # the first\n  sites:\n    - a\n\n    - b\nversion: 2";
        let expected = [
            ("author", text("name: Jane # the first\nsites:\n  - a\n  - b")),
            ("version", text("2")),
        ];
        assert_eq!(read(nested), expected.map(|(name, value)| (name.to_owned(), value)));
    }

    #[test]
    fn the_title_is_a_text_that_says_something() {
        let title = |yaml: &str| {
            let source = format!("---\n{yaml}\n---\n");
            front_matter(&source).and_then(|front| front.title().map(str::to_owned))
        };
        assert_eq!(title("tags: [a]\nTitle: ' My page '"), Some("My page".to_owned()));
        assert_eq!(title("title:\nname: x"), None);
        assert_eq!(title("title: [a, b]"), None);
    }

    #[test]
    fn a_great_many_dashes_and_brackets_are_read_without_running_out_of_stack() {
        for sign in ["- ", "[", "{", "a: "] {
            let yaml = format!("a:\n  {}x", sign.repeat(100_000));
            assert_eq!(read(&yaml).len(), 1, "{sign:?}");
        }
    }
}
