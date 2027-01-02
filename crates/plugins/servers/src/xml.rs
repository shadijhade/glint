//! Reads XML, as far as servers write it in their answers. What isn't in order is an error, and so is a page in HTML.

use crate::reasons::{Came, Wrong};
use glint_plugin::letters::{is_space, trimmed};
use glint_plugin::say;
use std::borrow::Cow;

/// How many elements can be in one another. No server has more than ten.
const DEEPEST: usize = 200;

/// An element. Its name is without the prefix: what the servers are asked for has no two things of one name.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Element<'a> {
    /// What it is called.
    pub name: &'a str,
    /// The elements right in it.
    pub children: Vec<Self>,
    /// The text right in it.
    pub text: Cow<'a, str>,
}

impl<'a> Element<'a> {
    /// The elements of this `name` that are right in it.
    pub fn all<'b>(&'b self, name: &'b str) -> impl Iterator<Item = &'b Self> {
        self.children.iter().filter(move |child| child.name == name)
    }

    /// The text at the end of a way of `names` below it. It is empty where there is none.
    #[must_use]
    pub fn text_at(&self, names: &[&str]) -> &str {
        let last = names.iter().try_fold(self, |found, name| {
            found.children.iter().find(|child| child.name == *name)
        });
        last.map_or("", |last| trimmed(&last.text))
    }

    fn adds(&mut self, text: Cow<'a, str>) {
        if self.text.is_empty() {
            self.text = text;
        } else {
            self.text.to_mut().push_str(&text);
        }
    }
}

fn broken() -> Wrong {
    Wrong::said(say!("The server's answer can't be read"))
}

/// The outermost element of a `text`.
///
/// # Errors
///
/// When it isn't in order.
pub fn read(text: &str) -> Came<Element<'_>> {
    parse(text).ok_or_else(broken)
}

/// A part of a text.
enum Part<'a> {
    /// A comment, or something for a program.
    Aside,
    /// A text as it is.
    AsItIs(&'a str),
    /// An element begins, and can have nothing in it.
    Begins {
        name: &'a str,
        is_empty: bool,
    },
    Ends(&'a str),
    Text(&'a str),
}

/// Takes the next part off `rest`.
fn next<'a>(rest: &mut &'a str) -> Option<Part<'a>> {
    /// What is before `end`, and takes both off `rest`.
    fn until<'a>(rest: &mut &'a str, end: &str) -> Option<&'a str> {
        let (before, after) = rest.split_once(end)?;
        *rest = after;
        Some(before)
    }
    let text = *rest;
    if let Some(after) = text.strip_prefix("<!--") {
        *rest = after;
        return until(rest, "-->").map(|_| Part::Aside);
    }
    if let Some(after) = text.strip_prefix("<?") {
        *rest = after;
        return until(rest, "?>").map(|_| Part::Aside);
    }
    if let Some(after) = text.strip_prefix("<![CDATA[") {
        *rest = after;
        return until(rest, "]]>").map(Part::AsItIs);
    }
    if let Some(after) = text.strip_prefix("</") {
        let (name, after) = word(after, "<>/")?;
        *rest = after.trim_start_matches(is_space).strip_prefix('>')?;
        return Some(Part::Ends(name));
    }
    if let Some(after) = text.strip_prefix('<') {
        let (name, mut after) = word(after, "<>/!?")?;
        while let Some(more) = attribute(after) {
            after = more;
        }
        after = after.trim_start_matches(is_space);
        let is_empty = after.starts_with('/');
        *rest = after.strip_prefix('/').unwrap_or(after).strip_prefix('>')?;
        return Some(Part::Begins { name, is_empty });
    }
    let (words, after) = text.split_at(text.find('<').unwrap_or(text.len()));
    *rest = after;
    Some(Part::Text(words))
}

/// What is before the first blank and the first of these `ends`, which isn't nothing, and the rest.
fn word<'a>(text: &'a str, ends: &str) -> Option<(&'a str, &'a str)> {
    let end = text.find(|letter: char| is_space(letter) || ends.contains(letter));
    let (word, rest) = text.split_at(end.unwrap_or(text.len()));
    (!word.is_empty()).then_some((word, rest))
}

/// What is behind an attribute, if the `text` begins with one: ` a="b"`.
fn attribute(text: &str) -> Option<&str> {
    let begin = text.trim_start_matches(is_space);
    if begin.len() == text.len() {
        return None;
    }
    let (_, rest) = word(begin, "<>/=")?;
    let rest = rest.trim_start_matches(is_space).strip_prefix('=')?;
    let rest = rest.trim_start_matches(is_space);
    let quote = rest.chars().next().filter(|quote| matches!(quote, '"' | '\''))?;
    let (value, rest) = rest.strip_prefix(quote)?.split_once(quote)?;
    (!value.contains('<')).then_some(rest)
}

fn parse(text: &str) -> Option<Element<'_>> {
    let mut rest = text;
    // The elements that have begun and not ended yet, with their names as they are written. The first is the document.
    let mut open = vec![("", Element::default())];
    while !rest.is_empty() {
        match next(&mut rest)? {
            Part::Aside => {}
            Part::AsItIs(words) => open.last_mut()?.1.adds(words.into()),
            Part::Text(words) => open.last_mut()?.1.adds(plain(words)?),
            Part::Begins {
                name: written,
                is_empty,
            } => {
                let element = Element {
                    name: written.split_once(':').map_or(written, |(_, name)| name),
                    ..Element::default()
                };
                if is_empty {
                    open.last_mut()?.1.children.push(element);
                } else if open.len() > DEEPEST {
                    return None;
                } else {
                    open.push((written, element));
                }
            }
            Part::Ends(name) => {
                let (written, element) = open.pop()?;
                if written != name {
                    return None;
                }
                open.last_mut()?.1.children.push(element);
            }
        }
    }
    let (_, mut document) = open.pop()?;
    let is_alone = open.is_empty() && document.children.len() == 1 && trimmed(&document.text).is_empty();
    document.children.pop().filter(|_| is_alone)
}

/// A text with the letters that its entities stand for.
fn plain(text: &str) -> Option<Cow<'_, str>> {
    let Some((before, rest)) = text.split_once('&') else {
        return Some(text.into());
    };
    let mut plain = before.to_owned();
    for part in rest.split('&') {
        let (name, after) = part.split_once(';')?;
        plain.push(letter(name)?);
        plain.push_str(after);
    }
    Some(plain.into())
}

fn letter(name: &str) -> Option<char> {
    let Some(code) = name.strip_prefix('#') else {
        return match name {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => None,
        };
    };
    let (digits, radix) = match code.strip_prefix(['x', 'X']) {
        Some(digits) => (digits, 16),
        None => (code, 10),
    };
    if digits.is_empty() || !digits.chars().all(|digit| digit.is_digit(radix)) {
        return None;
    }
    let code = u32::from_str_radix(digits, radix)
        .ok()
        .filter(|code| *code <= 0x0010_ffff)?;
    Some(char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_server_writes_is_read_without_its_prefixes() {
        let text = "\u{feff}<?xml version=\"1.0\"?>\n<!-- <a> --><D:all xmlns:D='DAV:' a = \"b>c\">\n<D:one>1 &lt; 2 &#x41;&#66;\
                    <![CDATA[ <&amp; ]]></D:one><two/><D:one >x<b/>y</D:one></D:all>\n";
        let all = read(text).expect("it is in order");
        assert_eq!((all.name, all.children.len()), ("all", 3));
        let ones: Vec<&str> = all.all("one").map(|one| one.text.as_ref()).collect();
        assert_eq!(ones, ["1 < 2 AB <&amp; ", "xy"]);
        assert_eq!(all.text_at(&["one"]), "1 < 2 AB <&amp;");
        assert_eq!((all.text_at(&["two"]), all.text_at(&["three", "four"])), ("", ""));
    }

    #[test]
    fn what_is_not_in_order_is_no_answer() {
        for text in [
            "",
            "plain",
            "<a>",
            "<a></b>",
            "<a/><b/>",
            "<a/>x",
            "<a b></a>",
            "<a b=c></a>",
            "<a b=\"<\"/>",
            "<a b='1'c='2'/>",
            "<a>&nbsp;</a>",
            "<a>& </a>",
            "<a>&#x110000;</a>",
            "<a>&#;</a>",
            "<a><!-- </a>",
            "<!DOCTYPE html><html></html>",
            "<a/ >",
            "< a/>",
            "</a>",
        ] {
            assert!(read(text).is_err(), "{text}");
        }
        let deep = "<a>".repeat(100_000);
        assert!(read(&deep).is_err());
    }
}
