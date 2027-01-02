//! The messages that Glint and a program say to each other: JSON-RPC 2.0 over the program's standard input and output, one
//! message a line. A line with `"bytes": 1024` has that many bytes after it, as they are.
//!
//! Glint's side of it is `glint_model::plugins::wire`, which a test here holds against this. It isn't used itself: it brings
//! all of Glint's sentences and the regex engine along, which is more than most programs are.

use super::files::Item;
use super::listing;
use serde_json::{Map, Value as Json, json};
use std::fmt;
use std::io::{self, BufRead, Read as _, Write};
use std::sync::Arc;

/// What a program writes, on a line of its own, before its first message.
pub const GREETING: &str = "glint-plugin";

/// The most bytes of a line. Glint hangs up when there are more.
pub const MOST_LINE: usize = 8 << 20;

/// The most bytes that come after a line.
pub const MOST_BYTES: u64 = 64 << 20;

/// What the code of a [`Failure`] is in a message.
const SAID: i64 = 1;
const REFUSED: i64 = 2;
const CANCELLED: i64 = 3;
const FULL: i64 = 4;
const BROKEN: i64 = -32_000;

/// A message.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// What it says.
    pub said: Said,
    /// The bytes that came with it.
    pub bytes: Arc<[u8]>,
    /// The files in an answer, where they were read at once. The answer has what there is beside them.
    pub items: Option<Vec<Item>>,
}

/// What a message says.
#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    /// Asks for something. The answer has the same number.
    Call {
        /// A number that no other call of this side has.
        id: u64,
        /// What is asked for.
        method: String,
        /// What for, or of what.
        params: Json,
    },
    /// Tells something, which nobody answers.
    Tell {
        /// What it is about.
        method: String,
        /// What there is to it.
        params: Json,
    },
    /// Tells something that is large, and written already.
    Written {
        /// What it is about.
        method: String,
        /// What there is to it, as JSON.
        params: Vec<u8>,
    },
    /// Answers a call.
    Answer {
        /// The number of the call.
        id: u64,
        /// What was asked for.
        answer: Result<Json, Failure>,
    },
}

impl Said {
    /// The same, for whoever reads what there is to it.
    #[must_use]
    pub fn read(self) -> Self {
        match self {
            Self::Written { method, params } => Self::Tell {
                method,
                params: serde_json::from_slice(&params).unwrap_or_default(),
            },
            said => said,
        }
    }
}

/// Why a call came to nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// For the reason that the person reads.
    Said(String),
    /// The plugin isn't permitted what it asked for.
    Refused(String),
    /// Whoever asked doesn't wait for it any more.
    Cancelled,
    /// There isn't enough memory for something large.
    Full,
    /// Something is wrong in the code that asked or that was asked. It says what in words for who wrote it.
    Broken(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Said(why) | Self::Refused(why) | Self::Broken(why) => f.write_str(why),
            Self::Cancelled => f.write_str("cancelled"),
            Self::Full => f.write_str("out of memory"),
        }
    }
}

impl Failure {
    /// The failure that is written as `error`.
    fn read(error: &Json) -> Self {
        let message = error.get("message").and_then(Json::as_str).unwrap_or_default();
        match error.get("code").and_then(Json::as_i64) {
            Some(SAID) => Self::Said(message.to_owned()),
            Some(REFUSED) => Self::Refused(message.to_owned()),
            Some(CANCELLED) => Self::Cancelled,
            Some(FULL) => Self::Full,
            _ => Self::Broken(message.to_owned()),
        }
    }

    fn written(&self) -> Json {
        let code = match self {
            Self::Said(_) => SAID,
            Self::Refused(_) => REFUSED,
            Self::Cancelled => CANCELLED,
            Self::Full => FULL,
            Self::Broken(_) => BROKEN,
        };
        json!({ "code": code, "message": self.to_string() })
    }
}

impl Message {
    /// A message without bytes.
    #[must_use]
    pub fn new(said: Said) -> Self {
        Self::with_bytes(said, Arc::from([]))
    }

    /// A message with `bytes`.
    #[must_use]
    pub fn with_bytes(said: Said, bytes: Arc<[u8]>) -> Self {
        Self {
            said,
            bytes,
            items: None,
        }
    }

    /// The next message of `from`, and `None` at its end.
    ///
    /// # Errors
    ///
    /// When what comes is none, or too much, or stops in the middle of one: nobody can tell then where the next begins.
    pub fn read(from: &mut impl BufRead) -> io::Result<Option<Self>> {
        Self::read_with(from, |_| false)
    }

    /// The same, and the files in the answer to a call that `is_list` knows to ask for some are read at once.
    ///
    /// # Errors
    ///
    /// As [`Self::read`].
    pub fn read_with(from: &mut impl BufRead, is_list: impl Fn(u64) -> bool) -> io::Result<Option<Self>> {
        let wrong = |why: String| io::Error::new(io::ErrorKind::InvalidData, why);
        let mut line = Vec::new();
        from.by_ref().take(MOST_LINE as u64 + 1).read_until(b'\n', &mut line)?;
        if line.is_empty() {
            return Ok(None);
        }
        if line.pop_if(|last| *last == b'\n').is_none() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        if let Some(listing::Listed { id, items, more }) = listing::read(&line, is_list) {
            return Ok(Some(Self {
                items: Some(items),
                ..Self::new(Said::Answer { id, answer: Ok(more) })
            }));
        }
        let Json::Object(mut line) = serde_json::from_slice(&line)? else {
            return Err(wrong("a line that is no message".into()));
        };
        let length = line.get("bytes").and_then(Json::as_u64).unwrap_or(0);
        if length > MOST_BYTES {
            return Err(wrong(format!("a message with {length} bytes")));
        }
        let mut bytes = Vec::with_capacity(usize::try_from(length).unwrap_or(0));
        from.by_ref().take(length).read_to_end(&mut bytes)?;
        if (bytes.len() as u64) < length {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let id = line.get("id").and_then(Json::as_u64);
        let mut taken = |key: &str| line.get_mut(key).map_or(Json::Null, Json::take);
        let method = match taken("method") {
            Json::String(method) => Some(method),
            _ => None,
        };
        let said = match (id, method) {
            (Some(id), Some(method)) => Said::Call {
                id,
                method,
                params: taken("params"),
            },
            (None, Some(method)) => Said::Tell {
                method,
                params: taken("params"),
            },
            (Some(id), None) => {
                let error = taken("error");
                let answer = if error.is_null() {
                    Ok(taken("result"))
                } else {
                    Err(Failure::read(&error))
                };
                Said::Answer { id, answer }
            }
            (None, None) => return Err(wrong("a message with neither a method nor an id".into())),
        };
        Ok(Some(Self::with_bytes(said, bytes.into())))
    }

    /// Writes it to `to`.
    ///
    /// # Errors
    ///
    /// When nobody reads there any more.
    pub fn write(self, to: &mut impl Write) -> io::Result<()> {
        let mut line = Map::new();
        line.insert("jsonrpc".into(), "2.0".into());
        let mut ready = None;
        let mut put = |key: &str, value: Json| line.insert(key.to_owned(), value);
        match self.said {
            Said::Call { id, method, params } => {
                put("id", id.into());
                put("method", method.into());
                put("params", params);
            }
            Said::Tell { method, params } => {
                put("method", method.into());
                put("params", params);
            }
            Said::Written { method, params } => {
                put("method", method.into());
                ready = Some(params);
            }
            Said::Answer { id, answer } => {
                put("id", id.into());
                match answer {
                    Ok(result) => put("result", result),
                    Err(failure) => put("error", failure.written()),
                };
            }
        }
        if !self.bytes.is_empty() {
            line.insert("bytes".into(), self.bytes.len().into());
        }
        // JSON has no line break in it: one in a text is written `\n`.
        let mut line = match &ready {
            Some(params) => written_with(&line, &[("params", params)]),
            None => serde_json::to_vec(&line)?,
        };
        line.push(b'\n');
        to.write_all(&line)?;
        to.write_all(&self.bytes)?;
        to.flush()
    }
}

/// `object` as JSON, with more in it that is written already: each of `ready` is a key and what there is to it.
pub(crate) fn written_with(object: &Map<String, Json>, ready: &[(&str, &[u8])]) -> Vec<u8> {
    let room: usize = ready.iter().map(|(key, text)| key.len() + text.len() + 4).sum();
    let mut text = Vec::with_capacity(room + 256);
    // Nothing can go wrong with that: only what isn't JSON can't be written, and a file that is full.
    let _ = serde_json::to_writer(&mut text, object);
    text.pop();
    for (key, value) in ready {
        if text.len() > 1 {
            text.push(b',');
        }
        let _ = serde_json::to_writer(&mut text, key);
        text.push(b':');
        text.extend_from_slice(value);
    }
    text.push(b'}');
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::plugins::wire as glint;

    /// Messages of every kind, as this side has them and as Glint does.
    fn messages() -> Vec<(Message, glint::Message)> {
        let params = json!({ "name": "Two\nlines", "of": [1, 2.5, null] });
        let answers = [
            (Ok(json!([1, 2])), Ok(json!([1, 2]))),
            (Ok(Json::Null), Ok(Json::Null)),
            (
                Err(Failure::Said("No tables".into())),
                Err(glint::Failure::Said("No tables".into())),
            ),
            (
                Err(Failure::Refused("read".into())),
                Err(glint::Failure::Refused("read".into())),
            ),
            (Err(Failure::Cancelled), Err(glint::Failure::Cancelled)),
            (Err(Failure::Full), Err(glint::Failure::Full)),
            (
                Err(Failure::Broken("no such tab".into())),
                Err(glint::Failure::Broken("no such tab".into())),
            ),
        ];
        let call = (
            Said::Call {
                id: 1,
                method: "command".into(),
                params: params.clone(),
            },
            glint::Said::Call {
                id: 1,
                method: "command".into(),
                params: params.clone(),
            },
        );
        let tell = (
            Said::Tell {
                method: "show".into(),
                params: params.clone(),
            },
            glint::Said::Tell {
                method: "show".into(),
                params,
            },
        );
        let answers = answers.into_iter().zip(2..).map(|((ours, theirs), id)| {
            (
                Said::Answer { id, answer: ours },
                glint::Said::Answer { id, answer: theirs },
            )
        });
        let bytes: [Arc<[u8]>; 2] = [Arc::from([]), Arc::from(*b"{\n\"\0")];
        [call, tell]
            .into_iter()
            .chain(answers)
            .zip(bytes.iter().cycle())
            .map(|((ours, theirs), bytes)| {
                (
                    Message::with_bytes(ours, Arc::clone(bytes)),
                    glint::Message::with_bytes(theirs, Arc::clone(bytes)),
                )
            })
            .collect()
    }

    #[test]
    fn glint_reads_what_is_written_here_and_writes_what_is_read_here() {
        assert_eq!(GREETING, glint::GREETING);
        assert_eq!(MOST_BYTES, glint::MOST_BYTES);
        let (mut ours, mut theirs) = (Vec::new(), Vec::new());
        for (our, their) in messages() {
            our.write(&mut ours).expect("a vector takes it all");
            their.write(&mut theirs).expect("a vector takes it all");
        }
        let (mut ours, mut theirs) = (ours.as_slice(), theirs.as_slice());
        for (our, their) in messages() {
            assert_eq!(glint::Message::read(&mut ours).expect("a message"), Some(their));
            assert_eq!(Message::read(&mut theirs).expect("a message"), Some(our));
        }
        assert!(matches!(Message::read(&mut theirs), Ok(None)));
    }

    #[test]
    fn what_is_no_message_ends_the_conversation() {
        let many = format!("{{\"id\":7,\"bytes\":{}}}\n", MOST_BYTES + 1);
        for broken in [
            "Hello\n",
            "[]\n",
            "{}\n",
            "{\"id\":7}",
            "{\"id\":7,\"bytes\":3}\nab",
            &many,
        ] {
            assert!(Message::read(&mut broken.as_bytes()).is_err(), "{broken}");
        }
    }
}
