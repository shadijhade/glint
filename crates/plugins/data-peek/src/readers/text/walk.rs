//! Finds the values in a JSON file that are rows of a table. Only the one that it is at has to be in memory.

use super::decode::{LONGEST_ROW, Texts};
use crate::data::broken::{broken, too_large};
use crate::data::json::{end_of_value, is_json, skip_space, text_from};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::{letters, say};
use std::borrow::Cow;
use std::rc::Rc;

/// How the values stand in the file that are rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Walk {
    /// Each line is a value of its own, so that a broken one leaves the others as they are.
    Lines,
    /// One value stands behind the other, with any spaces and lines between them and in them.
    Values,
    /// The file is one array, or an object with arrays in it, and their elements are the rows.
    Elements,
}

/// What was found.
pub enum Found<'a> {
    /// A value.
    Value {
        /// The names that lead to the array in which it is.
        path: &'a str,
        /// The value as it stands in the file.
        json: &'a str,
    },
    /// The number of a line that isn't JSON.
    BadLine(usize),
}

/// Stands between the names of a path.
pub const BELOW: char = '\0';

/// An object or an array that the reading is in.
struct Level {
    is_list: bool,
    path: Rc<str>,
}

/// What comes next in an object with arrays in it.
enum Next {
    /// A value, whatever it is.
    Value(Rc<str>),
    /// What stands in the innermost object or array.
    Inside,
    /// The colon behind this name.
    Colon(String),
}

/// How far the reading has come at the end of what is there.
enum Step {
    Found {
        path: Rc<str>,
        from: usize,
        to: usize,
        is_odd: bool,
    },
    BadLine(usize),
    /// It takes more of the text to go on.
    More,
    End,
}

/// Goes through a file.
pub struct Walker {
    walk: Walk,
    texts: Texts,
    has_more: bool,
    /// The part of the file that is in memory, where in it the reading is, and how many lines there were before it.
    text: String,
    at: usize,
    lines_before: usize,
    open: Vec<Level>,
    next: Next,
    is_over: bool,
}

/// How many values are looked at before somebody can stop it.
const PIECE: usize = 2048;

impl Walker {
    /// Begins at the beginning of the texts.
    #[must_use]
    pub fn new(walk: Walk, texts: Texts) -> Self {
        Self {
            walk,
            texts,
            has_more: true,
            text: String::new(),
            at: 0,
            lines_before: 0,
            open: Vec::new(),
            next: Next::Value("".into()),
            is_over: false,
        }
    }

    /// Has `take` look at the next values, as many as make a piece. How many there were, until there are none.
    ///
    /// # Errors
    ///
    /// When the file can't be read, it isn't JSON, a value is too long, or `take` fails.
    pub fn read(&mut self, mut take: impl FnMut(Found<'_>) -> Done) -> Done<Option<usize>> {
        let mut count = 0;
        while !self.is_over {
            let step = match self.walk {
                Walk::Lines => self.line(),
                Walk::Values => self.value()?,
                Walk::Elements => self.element()?,
            };
            match step {
                Step::Found { path, from, to, is_odd } => {
                    let json = self.text.get(from..to).unwrap_or_default();
                    let known = if is_odd {
                        without_odd_words(json)
                    } else {
                        Cow::Borrowed(json)
                    };
                    take(Found::Value {
                        path: &path,
                        json: &known,
                    })?;
                }
                Step::BadLine(line) => take(Found::BadLine(line))?,
                Step::End => {
                    self.is_over = true;
                    break;
                }
                Step::More => {
                    self.go_on()?;
                    if count > 0 {
                        break;
                    }
                    continue;
                }
            }
            count += 1;
            if count == PIECE {
                break;
            }
        }
        Ok((count > 0 || !self.is_over).then_some(count))
    }

    /// Reads more of the file, and lets go of what was looked at.
    fn go_on(&mut self) -> Done {
        self.lines_before = self.line_number() - 1;
        self.text.drain(..self.at.min(self.text.len()));
        self.at = 0;
        if self.text.len() > LONGEST_ROW {
            return Err(too_large());
        }
        // Where a value is longer than a part, only twice as much of it is worth another look.
        let least = (2 * self.text.len()).min(LONGEST_ROW);
        while self.has_more && self.text.len() <= least {
            self.has_more = self.texts.read(&mut self.text)?;
        }
        Ok(())
    }

    /// The number of the line that the reading is at.
    fn line_number(&self) -> usize {
        let before = self.text.as_bytes().get(..self.at).unwrap_or(self.text.as_bytes());
        self.lines_before + memchr::memchr_iter(b'\n', before).count() + 1
    }

    fn line(&mut self) -> Step {
        loop {
            let rest = self.text.get(self.at..).unwrap_or_default();
            let end = memchr::memchr(b'\n', rest.as_bytes());
            if end.is_none() && self.has_more {
                return Step::More;
            }
            if end.is_none() && rest.is_empty() {
                return Step::End;
            }
            let line = rest.get(..end.unwrap_or(rest.len())).unwrap_or_default();
            let value = letters::trimmed(line);
            let from = self.at + (value.as_ptr() as usize - line.as_ptr() as usize);
            let number = self.at;
            let next = self.at + line.len() + 1;
            if value.is_empty() {
                self.at = next.min(self.text.len());
                continue;
            }
            let is_right = is_json(value);
            let is_odd = !is_right && is_json(&without_odd_words(value));
            let step = if is_right || is_odd {
                Step::Found {
                    path: "".into(),
                    from,
                    to: from + value.len(),
                    is_odd,
                }
            } else {
                debug_assert_eq!(number, self.at);
                Step::BadLine(self.line_number())
            };
            self.at = next.min(self.text.len());
            return step;
        }
    }

    fn value(&mut self) -> Done<Step> {
        Ok(match self.sign() {
            None => Step::More,
            Some(None) => Step::End,
            Some(_) => match self.take()? {
                None => Step::More,
                Some((from, to, is_odd)) => Step::Found {
                    path: "".into(),
                    from,
                    to,
                    is_odd,
                },
            },
        })
    }

    fn element(&mut self) -> Done<Step> {
        loop {
            let Some(sign) = self.sign() else { return Ok(Step::More) };
            match &self.next {
                Next::Value(path) => {
                    if let Some(b'{' | b'[') = sign {
                        self.at += 1;
                        self.open.push(Level {
                            is_list: sign == Some(b'['),
                            path: Rc::clone(path),
                        });
                    } else if self.take()?.is_none() {
                        return Ok(Step::More);
                    }
                    self.next = Next::Inside;
                }
                Next::Colon(name) => {
                    if sign != Some(b':') {
                        return Err(self.not_json());
                    }
                    self.at += 1;
                    let above = self.open.last().map_or("", |level| &*level.path);
                    let is_outermost = self.open.len() == 1;
                    let path = if is_outermost {
                        name.clone()
                    } else {
                        format!("{above}{BELOW}{name}")
                    };
                    self.next = Next::Value(path.into());
                }
                Next::Inside => {
                    let Some(level) = self.open.last() else {
                        return Ok(Step::End);
                    };
                    let (is_list, path) = (level.is_list, Rc::clone(&level.path));
                    if sign == Some(if is_list { b']' } else { b'}' }) {
                        self.at += 1;
                        self.open.pop();
                    } else if sign == Some(b',') {
                        self.at += 1;
                    } else {
                        let Some((from, to, is_odd)) = self.take()? else {
                            return Ok(Step::More);
                        };
                        if is_list {
                            return Ok(Step::Found { path, from, to, is_odd });
                        }
                        let name = text_from(self.text.get(from..to).unwrap_or_default()).into_owned();
                        self.next = Next::Colon(name);
                    }
                }
            }
        }
    }

    /// The next sign that isn't a space, which is none at the end of the file. Nothing when it takes more of the text.
    #[expect(
        clippy::option_option,
        reason = "the end of the file is another thing than the end of what is there"
    )]
    fn sign(&mut self) -> Option<Option<u8>> {
        self.at = skip_space(self.text.as_bytes(), self.at);
        let sign = self.text.as_bytes().get(self.at).copied();
        (sign.is_some() || !self.has_more).then_some(sign)
    }

    /// Where the value stands that begins here, and whether there are words in it that only Python writes. Nothing when it
    /// takes more of the text.
    fn take(&mut self) -> Done<Option<(usize, usize, bool)>> {
        let (from, to) = (self.at, end_of_value(self.text.as_bytes(), self.at));
        if to >= self.text.len() && self.has_more {
            return Ok(None);
        }
        if from >= self.text.len() {
            return Err(broken());
        }
        let json = self.text.get(from..to).unwrap_or_default();
        let is_odd = !is_json(json);
        if is_odd && !is_json(&without_odd_words(json)) {
            return Err(self.not_json());
        }
        self.at = to;
        Ok(Some((from, to, is_odd)))
    }

    fn not_json(&self) -> Fault {
        Fault::said(say!("Line {line} isn't JSON", line = self.line_number()))
    }
}

/// A value without the words `NaN` and `Infinity`, which Python writes too, and which are nothing here.
fn without_odd_words(json: &str) -> Cow<'_, str> {
    let bytes = json.as_bytes();
    let is_word = |byte: Option<&u8>| byte.is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_');
    let mut known = String::new();
    let (mut from, mut at) = (0, 0);
    while let Some(byte) = bytes.get(at) {
        if *byte == b'"' {
            at = end_of_value(bytes, at);
            continue;
        }
        let rest = bytes.get(at..).unwrap_or_default();
        let word = [&b"NaN"[..], b"Infinity"]
            .into_iter()
            .find(|word| rest.starts_with(word));
        let is_alone = |word: &[u8]| {
            !is_word(at.checked_sub(1).and_then(|before| bytes.get(before))) && !is_word(bytes.get(at + word.len()))
        };
        if let Some(word) = word.filter(|word| is_alone(word)) {
            let begin = if at > from && bytes.get(at - 1) == Some(&b'-') {
                at - 1
            } else {
                at
            };
            known.push_str(json.get(from..begin).unwrap_or_default());
            known.push_str("null");
            at += word.len();
            from = at;
        } else {
            at += 1;
        }
    }
    if from == 0 {
        return Cow::Borrowed(json);
    }
    known.push_str(json.get(from..).unwrap_or_default());
    Cow::Owned(known)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_that_only_python_writes_are_nothing() {
        for (json, known) in [
            ("[NaN, -Infinity,1]", "[null, null,1]"),
            ("{\"NaN\": \"Infinity\"}", "{\"NaN\": \"Infinity\"}"),
            ("NaN", "null"),
            ("[NaNs, xNaN]", "[NaNs, xNaN]"),
        ] {
            assert_eq!(without_odd_words(json), known);
        }
    }
}
