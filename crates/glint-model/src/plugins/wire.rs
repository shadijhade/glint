//! What Glint and the process of a plugin's code say to each other: JSON-RPC 2.0 over the process's standard input and
//! output, one message a line. One thing is added to it: a line with `"bytes": 1024` has that many bytes after it, as
//! they are, so that no picture travels as text.
//!
//! Either side can call the other and be told something without an answer: [`super::ask`] has what the code asks for and
//! tells. Neither trusts what comes: a line or bytes over the limits, or a line that is no message, end the conversation,
//! as nobody can tell where the next message begins.

use super::form::Held;
use super::line_of;
use super::page::By;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json, json};
use std::collections::BTreeMap;
use std::fmt;
use std::io::{self, BufRead, Read as _, Write};
use std::sync::Arc;

/// Which version of all this a plugin's code is told that Glint speaks.
pub const PROTOCOL: u32 = 1;

/// What the process writes, on a line of its own, before its first message. Whatever the program that runs the code has
/// to say before that is no part of the conversation.
pub const GREETING: &str = "glint-plugin";

/// The most bytes of a line.
const MOST_LINE: u64 = 8 << 20;

/// The most bytes that come after a line.
pub const MOST_BYTES: u64 = 64 << 20;

/// What the code of a [`Failure`] is in a message. JSON-RPC keeps those below -32,000 to itself, for what is wrong in the
/// calls themselves.
const SAID: i64 = 1;
const REFUSED: i64 = 2;
const CANCELLED: i64 = 3;
const FULL: i64 = 4;
const BROKEN: i64 = -32_000;

/// The most characters of the path of a file in a plugin's folder.
const LONGEST_PATH: usize = 260;

/// A message.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// What it says.
    pub said: Said,
    /// The bytes that came with it.
    pub bytes: Arc<[u8]>,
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
    /// Answers a call.
    Answer {
        /// The number of the call.
        id: u64,
        /// What was asked for.
        answer: Result<Json, Failure>,
    },
}

/// Why a call came to nothing.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    /// For the reason that the person reads.
    #[error("{0}")]
    Said(String),
    /// The plugin isn't permitted what it asked for.
    #[error("{0}")]
    Refused(String),
    /// Whoever asked doesn't wait for it any more.
    #[error("cancelled")]
    Cancelled,
    /// There isn't enough memory for something large.
    #[error("out of memory")]
    Full,
    /// Something is wrong in the code that asked or that was asked. It says what in words for who wrote it.
    #[error("{0}")]
    Broken(String),
    /// That, with where it is.
    #[error("{1} ({0})")]
    BrokenAt(Spot, String),
}

/// A place in one of a plugin's own files.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Spot {
    /// The file's path from the plugin's folder on, with `/`. The plugin says so itself, so it can lead anywhere.
    pub file: String,
    /// The number of the line, from 1 on.
    pub line: u32,
    /// The number of the character in it.
    pub column: u32,
}

impl Spot {
    /// The place that `written` names, if it can be shown.
    fn read(written: Json) -> Option<Self> {
        let spot: Self = serde_json::from_value(written).ok()?;
        line_of(&spot.file, LONGEST_PATH)
            .is_some_and(|line| line == spot.file)
            .then_some(spot)
    }
}

impl fmt::Display for Spot {
    /// As who writes code reads it anywhere: `src/tables.ts:12:5`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}", self.file, self.line, self.column)
    }
}

/// Why no message came.
#[derive(Debug, thiserror::Error)]
pub enum NoMessage {
    /// The pipe says this.
    #[error(transparent)]
    Pipe(#[from] io::Error),
    /// There is more in a line than a message can have.
    #[error("a line of over {MOST_LINE} bytes")]
    LongLine,
    /// More bytes were to come after a line than there can be.
    #[error("a message with {0} bytes")]
    ManyBytes(u64),
    /// A line is no message. Something else than the messages was written to the standard output, most likely.
    #[error("no message: {0}")]
    Other(String),
}

/// A line as it is written.
#[derive(Deserialize)]
struct Line {
    id: Option<u64>,
    method: Option<String>,
    #[serde(default)]
    params: Json,
    /// Not there, or null, when there is nothing to say but that it is done.
    #[serde(default)]
    result: Json,
    error: Option<WrittenFailure>,
    #[serde(default)]
    bytes: u64,
}

/// A [`Failure`] as it is written.
#[derive(Deserialize)]
struct WrittenFailure {
    code: i64,
    #[serde(default)]
    message: String,
    /// The [`Spot`] of a fault.
    #[serde(default)]
    data: Json,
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
        Self { said, bytes }
    }

    /// Reads `from` up to where the messages begin, with the [`GREETING`].
    ///
    /// # Errors
    ///
    /// When it doesn't come.
    pub fn begin(from: &mut impl BufRead) -> Result<(), NoMessage> {
        let mut from = from.by_ref().take(MOST_LINE);
        let mut line = Vec::new();
        while line.trim_ascii_end() != GREETING.as_bytes() {
            line.clear();
            if from.read_until(b'\n', &mut line)? == 0 {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
            }
        }
        Ok(())
    }

    /// The next message of `from`, and `None` at its end.
    ///
    /// # Errors
    ///
    /// When what comes is none, or too much, or stops in the middle of one.
    pub fn read(from: &mut impl BufRead) -> Result<Option<Self>, NoMessage> {
        let mut line = Vec::new();
        from.by_ref().take(MOST_LINE + 1).read_until(b'\n', &mut line)?;
        if line.is_empty() {
            return Ok(None);
        }
        if line.pop_if(|last| *last == b'\n').is_none() {
            return Err(if line.len() as u64 > MOST_LINE {
                NoMessage::LongLine
            } else {
                io::Error::from(io::ErrorKind::UnexpectedEof).into()
            });
        }
        let line: Line = serde_json::from_slice(&line).map_err(|error| NoMessage::Other(error.to_string()))?;
        if line.bytes > MOST_BYTES {
            return Err(NoMessage::ManyBytes(line.bytes));
        }
        let mut bytes = Vec::new();
        from.by_ref().take(line.bytes).read_to_end(&mut bytes)?;
        if (bytes.len() as u64) < line.bytes {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
        }
        let said = match (line.id, line.method) {
            (Some(id), Some(method)) => Said::Call {
                id,
                method,
                params: line.params,
            },
            (None, Some(method)) => Said::Tell {
                method,
                params: line.params,
            },
            (Some(id), None) => Said::Answer {
                id,
                answer: match line.error {
                    Some(error) => Err(error.into()),
                    None => Ok(line.result),
                },
            },
            (None, None) => return Err(NoMessage::Other("it has neither a method nor an id".into())),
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
        let rest = match self.said {
            Said::Call { id, method, params } => vec![("id", id.into()), ("method", method.into()), ("params", params)],
            Said::Tell { method, params } => vec![("method", method.into()), ("params", params)],
            Said::Answer { id, answer: Ok(result) } => vec![("id", id.into()), ("result", result)],
            Said::Answer { id, answer: Err(error) } => vec![("id", id.into()), ("error", error.into())],
        };
        line.extend(rest.into_iter().map(|(key, value)| (key.to_owned(), value)));
        if !self.bytes.is_empty() {
            line.insert("bytes".into(), self.bytes.len().into());
        }
        // JSON has no line break in it: one in a text is written `\n`.
        let mut line = serde_json::to_vec(&line)?;
        line.push(b'\n');
        to.write_all(&line)?;
        to.write_all(&self.bytes)?;
        to.flush()
    }
}

impl From<WrittenFailure> for Failure {
    fn from(written: WrittenFailure) -> Self {
        match (written.code, Spot::read(written.data)) {
            (SAID, _) => Self::Said(written.message),
            (CANCELLED, _) => Self::Cancelled,
            (FULL, _) => Self::Full,
            // What code was refused and hasn't reckoned with is its fault too.
            (_, Some(spot)) => Self::BrokenAt(spot, written.message),
            (REFUSED, None) => Self::Refused(written.message),
            (_, None) => Self::Broken(written.message),
        }
    }
}

impl From<Failure> for Json {
    fn from(failure: Failure) -> Self {
        let code = match failure {
            Failure::Said(_) => SAID,
            Failure::Refused(_) => REFUSED,
            Failure::Cancelled => CANCELLED,
            Failure::Full => FULL,
            Failure::Broken(_) => BROKEN,
            Failure::BrokenAt(spot, why) => return json!({ "code": BROKEN, "message": why, "data": spot }),
        };
        json!({ "code": code, "message": failure.to_string() })
    }
}

/// What the code is told of Glint before anything else: the params of `start`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Start {
    /// [`PROTOCOL`].
    pub protocol: u32,
    /// Glint's version.
    pub glint: String,
    /// The code of the interface's language: "en", "pt-BR".
    pub language: String,
    /// Whether that language is read from the right.
    pub is_right_to_left: bool,
    /// The region whose dates and numbers Glint writes: "de-DE".
    pub region: String,
    /// The calendar that the person has there, if JavaScript knows it too: [`super::region::calendar_called`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calendar: Option<&'static str>,
    /// Whether their clock goes on after noon with 13 or with 1: [`super::region::hour_cycle_of`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hour_cycle: Option<&'static str>,
    /// What stands before the decimals of a number there.
    pub decimal: String,
    /// What stands between its groups of digits, if anything does.
    pub group: String,
}

/// What the person did on a page: the params of `press`, beside the page's number.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Press {
    /// The function that is called for it.
    pub press: String,
    /// Which state of its page it was done on: [`super::page::Page::version`].
    pub version: u64,
    /// What is in the page's fields, by their ids.
    pub fields: BTreeMap<String, Held>,
    /// What is ticked in each of its tables and among its tiles, by the block's id and by their numbers.
    pub picked: BTreeMap<String, Vec<usize>>,
    /// The number of the row that was opened, if that is what was done.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<usize>,
    /// The numbers that the tiles of a block had, in the order they were put in, if that is what was done.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<usize>>,
    /// How what is in a picture was moved, if that is what was done.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<By>,
    /// Whether the person pressed nothing for it: they wrote, ticked or moved something, or the window looks different
    /// now. That is for Glint to know, which lets such a function do less.
    #[serde(skip)]
    pub in_passing: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(id: u64, params: Json) -> Said {
        Said::Call {
            id,
            method: "command".into(),
            params,
        }
    }

    /// The first message of `from`.
    ///
    /// # Errors
    ///
    /// As [`Message::read`].
    fn read(mut from: &[u8]) -> Result<Option<Message>, NoMessage> {
        Message::read(&mut from)
    }

    #[test]
    fn messages_arrive_as_they_were_sent() {
        let messages = [
            Message::new(call(1, json!({"name": "Two\nlines"}))),
            Message::with_bytes(call(2, json!(null)), Arc::from(*b"{\n\"\0")),
            Message::new(Said::Tell {
                method: "cancel".into(),
                params: json!({"id": 1}),
            }),
            Message::new(Said::Answer {
                id: 1,
                answer: Ok(json!([1, 2])),
            }),
            Message::with_bytes(
                Said::Answer {
                    id: 2,
                    answer: Ok(json!(null)),
                },
                Arc::from(vec![7; 100_000]),
            ),
            Message::new(Said::Answer {
                id: 3,
                answer: Err(Failure::Said("There are no tables in it".into())),
            }),
            Message::new(Said::Answer {
                id: 4,
                answer: Err(Failure::Refused("read".into())),
            }),
            Message::new(Said::Answer {
                id: 5,
                answer: Err(Failure::Cancelled),
            }),
            Message::new(Said::Answer {
                id: 6,
                answer: Err(Failure::Broken("x is not defined".into())),
            }),
            Message::new(Said::Answer {
                id: 7,
                answer: Err(Failure::BrokenAt(
                    Spot {
                        file: "src/main.ts".into(),
                        line: 12,
                        column: 5,
                    },
                    "x is not defined".into(),
                )),
            }),
            Message::new(Said::Answer {
                id: 8,
                answer: Err(Failure::Full),
            }),
        ];
        let mut pipe = Vec::new();
        for message in messages.clone() {
            message.write(&mut pipe).expect("a vector takes it all");
        }
        // A pipe hands over what it has, wherever that ends.
        let mut pipe = io::BufReader::with_capacity(7, pipe.as_slice());
        for message in messages {
            assert_eq!(Message::read(&mut pipe).expect("a message"), Some(message));
        }
        assert!(matches!(Message::read(&mut pipe), Ok(None)));
    }

    #[test]
    fn what_comes_before_the_greeting_is_no_message() {
        let mut from = &b"\nrunning 1 test\nglint-plugin\r\n{\"id\":7}\n"[..];
        Message::begin(&mut from).expect("it greets");
        assert!(matches!(Message::read(&mut from), Ok(Some(_))));
        for silent in [&b""[..], b"glint-plugi", b"{\"id\":7}\n"] {
            let begun = Message::begin(&mut &*silent);
            assert!(matches!(begun, Err(NoMessage::Pipe(_))), "{begun:?}");
        }
        let endless = Message::begin(&mut io::BufReader::new(io::repeat(b' ')));
        assert!(matches!(endless, Err(NoMessage::Pipe(_))));
    }

    #[test]
    fn an_answer_says_that_it_is_done_with_as_little_as_there_is() {
        let done = Message::new(Said::Answer {
            id: 7,
            answer: Ok(json!(null)),
        });
        for line in [&b"{\"id\":7}\n"[..], b"{\"id\":7,\"result\":null}\r\n"] {
            assert_eq!(read(line).expect("a message"), Some(done.clone()));
        }
    }

    #[test]
    fn a_fault_without_a_place_that_can_be_shown_is_one_all_the_same() {
        for data in [
            "null",
            r#""main.ts""#,
            r#"{"file": "main.ts"}"#,
            r#"{"file": "main.ts", "line": -1, "column": 1}"#,
            r#"{"file": "main.ts\nand more", "line": 1, "column": 1}"#,
        ] {
            let line = format!(r#"{{"id": 7, "error": {{"code": -32000, "message": "a", "data": {data}}}}}"#);
            let read = read(format!("{line}\n").as_bytes()).expect("a message");
            let broken = Message::new(Said::Answer {
                id: 7,
                answer: Err(Failure::Broken("a".into())),
            });
            assert_eq!(read, Some(broken), "{data}");
        }
    }

    #[test]
    fn what_is_no_message_ends_the_conversation() {
        assert!(matches!(read(b"Hello\n"), Err(NoMessage::Other(_))));
        assert!(matches!(read(b"\n"), Err(NoMessage::Other(_))));
        assert!(matches!(read(b"{}\n"), Err(NoMessage::Other(_))));
        assert!(matches!(read(b"{\"id\":-1}\n"), Err(NoMessage::Other(_))));
        let cut =
            |result| matches!(result, Err(NoMessage::Pipe(error)) if error.kind() == io::ErrorKind::UnexpectedEof);
        assert!(cut(read(b"{\"id\":7}")), "it stops before the line's end");
        assert!(cut(read(b"{\"id\":7,\"bytes\":3}\nab")), "or before the bytes' end");
        assert!(matches!(
            read(format!("{{\"id\":7,\"bytes\":{}}}\n", MOST_BYTES + 1).as_bytes()),
            Err(NoMessage::ManyBytes(_))
        ));
        // Without an end it isn't read for ever.
        let mut endless = io::BufReader::new(io::repeat(b' '));
        assert!(matches!(Message::read(&mut endless), Err(NoMessage::LongLine)));
    }
}
