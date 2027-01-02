//! Takes HTML apart into tags and texts. It goes from the start to the end once, whatever a stranger has written there.

use super::entities::named;
use glint_plugin::letters::is_space;
use std::borrow::Cow;

/// What is said about a tag, by names in small letters.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Attributes(Vec<(String, String)>);

impl Attributes {
    /// None at all.
    pub const NONE: Self = Self(Vec::new());

    /// What is said under this `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        self.iter().find(|(own, _)| *own == name).map(|(_, value)| value)
    }

    /// All of them, in their order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(name, value)| (name.as_str(), value.as_str()))
    }
}

/// A part of HTML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Token<'a> {
    /// What stands between two tags.
    Text(Cow<'a, str>),
    /// A tag that begins something.
    Open {
        /// In small letters: "table".
        name: String,
        /// What is said about it.
        attributes: Attributes,
        /// Whether it ends right there: `<br/>`.
        is_closed: bool,
    },
    /// One that ends it, by its name.
    Close(String),
}

/// What stands in these is no text for a person, and no HTML.
const RAW: [&str; 7] = ["script", "style", "title", "textarea", "xmp", "noembed", "noframes"];

/// The most attributes that are kept of a tag.
const MOST_ATTRIBUTES: usize = 64;

/// The parts of a text in HTML, one after another.
#[derive(Debug, Clone)]
pub struct Tokens<'a> {
    html: &'a str,
    at: usize,
}

impl<'a> Tokens<'a> {
    /// Those of this text.
    #[must_use]
    pub const fn of(html: &'a str) -> Self {
        Self { html, at: 0 }
    }

    fn rest(&self, from: usize) -> &'a str {
        self.html.get(from..).unwrap_or_default()
    }

    /// Where the text goes on behind the next `sign`, or its end.
    fn behind(&self, sign: &str, from: usize) -> usize {
        self.rest(from)
            .find(sign)
            .map_or(self.html.len(), |at| from + at + sign.len())
    }

    /// Where the tag begins that ends the raw text which begins at `from`.
    fn end_of_raw(&self, name: &str, from: usize) -> usize {
        let mut at = from;
        while let Some(found) = self.rest(at).find("</") {
            at += found;
            let rest = self.rest(at + 2);
            let is_it = rest.get(..name.len()).is_some_and(|own| own.eq_ignore_ascii_case(name));
            if is_it
                && rest
                    .get(name.len()..)
                    .is_some_and(|rest| rest.starts_with(|sign| is_space(sign) || matches!(sign, '/' | '>')))
            {
                return at;
            }
            at += 2;
        }
        self.html.len()
    }

    /// The tag whose name begins at `from`. The text goes on behind it.
    fn tag_at(&mut self, from: usize) -> Token<'a> {
        let mut attributes: Vec<(String, String)> = Vec::new();
        let ends_name = |sign: char| is_space(sign) || matches!(sign, '/' | '>');
        let mut at = self.end_of_word(from, ends_name);
        let name = self.html.get(from..at).unwrap_or_default().to_lowercase();
        let mut is_closed = false;
        while let Some(sign) = self.rest(at).chars().next().filter(|sign| *sign != '>') {
            if is_space(sign) || sign == '/' {
                is_closed = self.rest(at).starts_with("/>");
                at += sign.len_utf8();
                continue;
            }
            // A "=" at the start belongs to the name, however strange that is.
            let end = self.end_of_word(at + sign.len_utf8(), |sign| ends_name(sign) || sign == '=');
            let key = self.html.get(at..end).unwrap_or_default().to_lowercase();
            let (value, next) = self.value_at(end);
            if attributes.len() < MOST_ATTRIBUTES && !attributes.iter().any(|(own, _)| *own == key) {
                attributes.push((key, named(value).into_owned()));
            }
            at = next;
        }
        self.at = if RAW.contains(&name.as_str()) {
            self.end_of_raw(&name, at + 1)
        } else {
            at + 1
        };
        Token::Open {
            name,
            attributes: Attributes(attributes),
            is_closed,
        }
    }

    /// What stands behind the "=" of an attribute, if there is one, and where the tag goes on.
    fn value_at(&self, from: usize) -> (&'a str, usize) {
        let equals = self.skip_spaces(from);
        if !self.rest(equals).starts_with('=') {
            return ("", from);
        }
        let at = self.skip_spaces(equals + 1);
        let quote = self.rest(at).chars().next().filter(|sign| matches!(sign, '"' | '\''));
        let Some(quote) = quote else {
            let end = self.end_of_word(at, |sign| is_space(sign) || sign == '>');
            return (self.html.get(at..end).unwrap_or_default(), end);
        };
        let end = self.rest(at + 1).find(quote).map(|end| at + 1 + end);
        // Where the second quote is missing, the tag still ends somewhere.
        let last = end.unwrap_or_else(|| self.end_of_word(at, |sign| sign == '>'));
        let inside = self.html.get(at + 1..last).unwrap_or_default();
        (inside, end.map_or(last, |end| end + 1))
    }

    fn end_of_word(&self, from: usize, ends: impl Fn(char) -> bool) -> usize {
        self.rest(from).find(ends).map_or(self.html.len(), |at| from + at)
    }

    fn skip_spaces(&self, from: usize) -> usize {
        let rest = self.rest(from);
        from + rest.len() - rest.trim_start_matches(is_space).len()
    }
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        loop {
            let (html, at) = (self.html, self.at);
            if at >= html.len() {
                return None;
            }
            let open = self.rest(at).find('<').map(|open| at + open);
            let end = open.unwrap_or(html.len());
            if end > at {
                self.at = end;
                return Some(Token::Text(named(html.get(at..end).unwrap_or_default())));
            }
            let next = self.rest(at + 1).chars().next();
            match next {
                Some(first) if first.is_ascii_alphabetic() => return Some(self.tag_at(at + 1)),
                Some('/') => {
                    let begin = self.rest(at + 2);
                    self.at = self.behind(">", at);
                    if begin.starts_with(|first: char| first.is_ascii_alphabetic()) {
                        let name = begin
                            .chars()
                            .take_while(|sign| !is_space(*sign) && !matches!(sign, '/' | '>'))
                            .take(41);
                        return Some(Token::Close(name.collect::<String>().to_lowercase()));
                    }
                }
                Some('!' | '?') => {
                    let is_comment = self.rest(at).starts_with("<!--");
                    self.at = if is_comment {
                        self.behind("-->", at + 2)
                    } else {
                        self.behind(">", at)
                    };
                }
                _ => {
                    self.at = at + 1;
                    return Some(Token::Text(Cow::Borrowed("<")));
                }
            }
        }
    }
}
