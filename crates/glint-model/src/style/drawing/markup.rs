//! The tags of a text in XML, one after another: as much of XML as a drawing has.

use super::DrawingError;
use crate::cut::after_prefix;
use std::borrow::Cow;

/// How far after an `&` its `;` is looked for. `#x10FFFF` is the longest name of a character, but for zeros before it.
const LONGEST_ENTITY: usize = 12;

/// What the walk through a text comes to.
#[derive(Debug)]
pub(super) enum Piece<'a> {
    /// The start of an element.
    Open(Tag<'a>),
    /// The end of the innermost element that is open.
    Close,
    /// What is written between two tags, just as it is written.
    Words(&'a str),
}

/// The start of an element.
#[derive(Debug)]
pub(super) struct Tag<'a> {
    /// Its name, with the prefix it has.
    pub(super) name: &'a str,
    /// Its attributes: their names, and what they say.
    pub(super) attributes: Vec<(&'a str, Cow<'a, str>)>,
}

/// A walk through the tags of a text.
#[derive(Debug)]
pub(super) struct Markup<'a> {
    /// What is still ahead.
    rest: &'a str,
    /// The names of the elements that are open, the innermost last.
    open: Vec<&'a str>,
    /// Whether the last tag was both the start and the end of its element.
    whole: bool,
    /// Whether the outermost element has begun. There is only one.
    begun: bool,
}

impl<'a> Markup<'a> {
    /// A walk through `text` from its start.
    pub(super) fn new(text: &'a str) -> Self {
        Self {
            rest: text.strip_prefix('\u{feff}').unwrap_or(text),
            open: Vec::new(),
            whole: false,
            begun: false,
        }
    }

    /// What is next, `None` at the end. Comments and what is written for other programs are passed over.
    ///
    /// # Errors
    ///
    /// [`DrawingError::NotSvg`] where the text isn't XML, and where it makes entities of its own: those can stand for
    /// more text than there is room for, or for a file.
    pub(super) fn step(&mut self) -> Result<Option<Piece<'a>>, DrawingError> {
        if std::mem::take(&mut self.whole) {
            self.open.pop();
            return Ok(Some(Piece::Close));
        }
        loop {
            if let Some(rest) = self.rest.strip_prefix("<!--") {
                self.rest = split(rest, "-->")?.1;
            } else if let Some(rest) = self.rest.strip_prefix("<?") {
                self.rest = split(rest, "?>")?.1;
            } else if let Some(rest) = self.rest.strip_prefix("<![CDATA[") {
                let (words, rest) = split(rest, "]]>")?;
                self.rest = rest;
                return Ok(Some(Piece::Words(words)));
            } else if let Some(rest) = after_prefix(self.rest, "<!DOCTYPE") {
                let (declared, rest) = split(rest, ">")?;
                if self.begun || declared.contains('[') {
                    return Err(DrawingError::NotSvg);
                }
                self.rest = rest;
            } else if let Some(rest) = self.rest.strip_prefix("</") {
                return self.close(rest).map(Some);
            } else if let Some(rest) = self.rest.strip_prefix('<') {
                return self.open(rest).map(Some);
            } else if self.rest.is_empty() {
                return if self.open.is_empty() {
                    Ok(None)
                } else {
                    Err(DrawingError::NotSvg)
                };
            } else {
                let (words, rest) = self.rest.split_at(self.rest.find('<').unwrap_or(self.rest.len()));
                self.rest = rest;
                return Ok(Some(Piece::Words(words)));
            }
        }
    }

    /// The start of the element `rest` tells of, from its name on.
    ///
    /// # Errors
    ///
    /// [`DrawingError::NotSvg`] where it isn't one, or a second outermost one.
    fn open(&mut self, rest: &'a str) -> Result<Piece<'a>, DrawingError> {
        let (name, mut rest) = split_name(rest)?;
        if self.open.is_empty() && std::mem::replace(&mut self.begun, true) {
            return Err(DrawingError::NotSvg);
        }
        let mut attributes = Vec::new();
        loop {
            rest = rest.trim_start();
            if let Some(after) = rest.strip_prefix('>') {
                self.rest = after;
                break;
            }
            if let Some(after) = rest.strip_prefix("/>") {
                self.rest = after;
                self.whole = true;
                break;
            }
            let (attribute, after) = split_name(rest)?;
            let (value, after) = split_value(after).ok_or(DrawingError::NotSvg)?;
            attributes.push((attribute, decoded(value)));
            rest = after;
        }
        self.open.push(name);
        Ok(Piece::Open(Tag { name, attributes }))
    }

    /// The end of the element `rest` names.
    ///
    /// # Errors
    ///
    /// [`DrawingError::NotSvg`] where that isn't the innermost one.
    fn close(&mut self, rest: &'a str) -> Result<Piece<'a>, DrawingError> {
        let (name, rest) = split_name(rest)?;
        let rest = rest.trim_start().strip_prefix('>');
        if self.open.pop() != Some(name) {
            return Err(DrawingError::NotSvg);
        }
        self.rest = rest.ok_or(DrawingError::NotSvg)?;
        Ok(Piece::Close)
    }
}

/// What is before `end` in `text`, and what is after it.
///
/// # Errors
///
/// [`DrawingError::NotSvg`] when it isn't there.
fn split<'a>(text: &'a str, end: &str) -> Result<(&'a str, &'a str), DrawingError> {
    text.split_once(end).ok_or(DrawingError::NotSvg)
}

/// The name `text` starts with, and what is after it.
///
/// # Errors
///
/// [`DrawingError::NotSvg`] when it starts with none.
fn split_name(text: &str) -> Result<(&str, &str), DrawingError> {
    let named = |c: char| c.is_alphanumeric() || matches!(c, '_' | ':' | '-' | '.');
    match text.find(|c: char| !named(c)) {
        Some(end) if end > 0 => Ok(text.split_at(end)),
        _ => Err(DrawingError::NotSvg),
    }
}

/// The value after an attribute's name, without its quotes, and what is after it.
fn split_value(text: &str) -> Option<(&str, &str)> {
    let text = text.trim_start().strip_prefix('=')?.trim_start();
    let quote = text.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let (value, rest) = text.strip_prefix(quote)?.split_once(quote)?;
    // XML has none in a value: a quote was left open.
    (!value.contains('<')).then_some((value, rest))
}

/// `text` with the characters that its entities stand for: the five that XML has, and those that are the number of a
/// character. Any other is left as it is written.
fn decoded(text: &str) -> Cow<'_, str> {
    if !text.contains('&') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        let end = after.bytes().take(LONGEST_ENTITY).position(|byte| byte == b';');
        let entity = end.and_then(|end| after.split_at_checked(end));
        if let Some((name, after)) = entity
            && let Some(character) = character(name)
        {
            out.push(character);
            rest = after.strip_prefix(';').unwrap_or(after);
        } else {
            out.push('&');
            rest = after;
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// The character the entity called `name` stands for.
fn character(name: &str) -> Option<char> {
    let number = match name {
        "amp" => return Some('&'),
        "lt" => return Some('<'),
        "gt" => return Some('>'),
        "quot" => return Some('"'),
        "apos" => return Some('\''),
        _ => name.strip_prefix('#')?,
    };
    let number = match number.strip_prefix(['x', 'X']) {
        Some(digits) => u32::from_str_radix(digits, 16),
        None => number.parse(),
    };
    char::from_u32(number.ok()?).filter(|c| *c != '\0')
}
