//! JSON as people write it in the settings of their programs: with comments, and with a comma after the last item.

use serde_json::Value;
use std::iter::Peekable;
use std::str::Chars;

/// What `text` holds, which may have comments and a comma after the last item of a list or an object.
///
/// # Errors
///
/// When it isn't JSON without those either. The error says the line.
pub fn read(text: &str) -> serde_json::Result<Value> {
    serde_json::from_str(&strict(text))
}

/// `text` with blanks in place of its comments and of each comma after a last item. Its lines stay the same.
fn strict(text: &str) -> String {
    let mut strict = String::with_capacity(text.len());
    // The blanks after a comma, until what comes next says whether it was one too many.
    let mut held: Option<String> = None;
    let mut rest = text.strip_prefix('\u{feff}').unwrap_or(text).chars().peekable();
    while let Some(c) = rest.next() {
        if let Some(blank) = blank(c, &mut rest) {
            held.as_mut().unwrap_or(&mut strict).push_str(&blank);
            continue;
        }
        if let Some(blanks) = held.take() {
            strict.push(if matches!(c, ']' | '}') { ' ' } else { ',' });
            strict.push_str(&blanks);
        }
        match c {
            ',' => held = Some(String::new()),
            '"' => {
                strict.push(c);
                rest_of_text(&mut rest, &mut strict);
            }
            _ => strict.push(c),
        }
    }
    if held.is_some() {
        strict.push(',');
    }
    strict
}

/// The blank that `c` is, or that stands in for the comment that `c` begins, with the breaks of the lines in it. `rest`
/// goes on after it. `None` when `c` is neither.
fn blank(c: char, rest: &mut Peekable<Chars<'_>>) -> Option<String> {
    if c != '/' {
        return c.is_ascii_whitespace().then(|| c.into());
    }
    let mut blank = String::from(" ");
    if rest.next_if_eq(&'/').is_some() {
        while rest.next_if(|c| !matches!(c, '\r' | '\n')).is_some() {}
        return Some(blank);
    }
    rest.next_if_eq(&'*')?;
    let mut last = ' ';
    for c in rest {
        match (last, c) {
            ('*', '/') => break,
            (_, '\n') => blank.push(c),
            _ => {}
        }
        last = c;
    }
    Some(blank)
}

/// Moves what is left of a text in quotes from `rest` to `strict`, with the quote that ends it.
fn rest_of_text(rest: &mut Peekable<Chars<'_>>, strict: &mut String) {
    while let Some(c) = rest.next() {
        strict.push(c);
        match c {
            '\\' => strict.extend(rest.next()),
            '"' => break,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn comments_and_a_comma_after_the_last_item_do_no_harm() {
        let text = "\u{feff}// Mine\r\n{\r\n  /* which\n  one **/ \"model\": \"a/b\", // this\r\n  \"list\": [1, [], 2 , /*,*/ ],\n  \"none\": {/**/},\n}\n//";
        assert_eq!(
            read(text).unwrap(),
            json!({ "model": "a/b", "list": [1, [], 2], "none": {} })
        );
    }

    #[test]
    fn a_text_keeps_what_looks_like_a_comment_or_a_comma_too_many() {
        let text = r#"{ "url": "https://a.b/c", "glob": "/*,]", "said": "a \" // ,} b", "folder": "C:\\", "//": 1, }"#;
        let read = read(text).unwrap();
        assert_eq!(
            read,
            json!({ "url": "https://a.b/c", "glob": "/*,]", "said": "a \" // ,} b", "folder": r"C:\", "//": 1 })
        );
    }

    #[test]
    fn what_is_no_json_without_them_either_is_refused_at_its_line() {
        let cases = [
            ("{\n  /* one\n  two */\n  \"a\": 1\n  \"b\": 2\n}", 5),
            ("{\n  \"a\": 1, /* open\n}", 2),
            ("{ \"a\": \"open }", 1),
            ("[1,,]", 1),
            ("{ \"a\": 1 },", 1),
            ("{ \"a\": 1 / 2 }", 1),
            ("// nothing", 1),
        ];
        for (text, line) in cases {
            assert_eq!(read(text).unwrap_err().line(), line, "{text}");
        }
    }
}
