//! What Glint and the program that is an agent's MCP server (`worker`) say to each other: lines of JSON over a named pipe,
//! which only the user's own programs open.

use super::lines::{Line, Lines};
use crate::host::PathResolver;
use crate::host::async_runtime::Receiver;
use glint_model::plugins::agents::{Kind, Offer};
use glint_win::security::user_sid;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::time::timeout;

/// How much is read at once.
const PIECE: usize = 64 << 10;

/// How long whoever is at the other end may take to read one message.
const TO_READ: Duration = Duration::from_secs(30);

/// What the agent's program tells Glint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum ToGlint {
    /// It is there, for an agent that calls itself so. This comes first.
    Hello {
        /// What it calls itself.
        name: String,
    },
    /// The agent uses a tool.
    Call {
        /// A number for it, which no other call has that comes over this pipe.
        id: u64,
        /// What the tool is called.
        tool: String,
        /// What the agent gives it.
        input: Map<String, Json>,
    },
    /// The agent doesn't wait for that any more.
    Stop {
        /// The number of the call.
        id: u64,
    },
}

/// What Glint tells the agent's program.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum ToAgent {
    /// What there is for the agent from now on.
    Offer {
        /// What the plugin is called.
        plugin: String,
        /// What its page has.
        offer: Offer,
    },
    /// What has come of a call.
    Answer {
        /// The number of the call.
        id: u64,
        /// What the tool tells the agent.
        answer: Answered,
    },
}

/// What a tool tells an agent.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(super) struct Answered {
    pub(super) text: String,
    /// The pictures to look at: what each is, and its bytes in base64.
    pub(super) pictures: Vec<(Kind, String)>,
    /// Whether nothing came of it, for the reason that the text says.
    pub(super) fails: bool,
}

impl Answered {
    /// That nothing came of it, and `why`.
    pub(super) fn failed(why: impl Into<String>) -> Self {
        Self {
            text: why.into(),
            pictures: Vec::new(),
            fails: true,
        }
    }
}

/// The name of the pipe at which this Glint waits for the agents that work with the plugin called `id`, or for the one that
/// has the `ticket`, as each has that Glint starts itself. `None` when Windows doesn't say who the user is.
pub(super) fn name(id: &str, ticket: Option<&str>) -> Option<String> {
    let user = user_sid().ok()?;
    // Another Glint of the same user has its own things elsewhere, as a portable copy does.
    let data = PathResolver.app_data_dir().ok()?;
    let data = data.as_os_str().as_encoded_bytes().to_ascii_lowercase();
    let mut hash = blake3::Hasher::new();
    for part in [
        user.as_bytes(),
        &data,
        id.to_lowercase().as_bytes(),
        ticket.unwrap_or_default().as_bytes(),
    ] {
        // With its length before it, one can't be taken for a piece of the next.
        hash.update(&part.len().to_le_bytes());
        hash.update(part);
    }
    Some(format!(r"\\.\pipe\glint-agents-{}", hash.finalize().to_hex()))
}

/// The messages that come over a pipe.
#[derive(Debug)]
pub(super) struct Messages<R> {
    from: R,
    lines: Lines,
    /// Those that are here and nobody has asked for yet.
    ended: VecDeque<Line>,
    piece: Vec<u8>,
}

impl<R: AsyncRead + Unpin> Messages<R> {
    pub(super) fn from(from: R) -> Self {
        Self {
            from,
            lines: Lines::default(),
            ended: VecDeque::new(),
            piece: vec![0; PIECE],
        }
    }

    /// The next one, once it is here. `None` when no more come, or something else than a message did.
    pub(super) async fn next<M: DeserializeOwned>(&mut self) -> Option<M> {
        loop {
            match self.ended.pop_front() {
                Some(Line::Whole(line)) => return serde_json::from_slice(&line).ok(),
                Some(Line::TooLong) => return None,
                None => {}
            }
            let read = self.from.read(&mut self.piece).await.ok().filter(|read| *read > 0)?;
            self.ended.extend(self.lines.ended_by(self.piece.get(..read)?));
        }
    }
}

/// Writes the lines that come from `told` to a pipe, until there are no more or nobody reads them.
pub(super) async fn write_out(mut to: impl AsyncWrite + Unpin, mut told: Receiver<Arc<[u8]>>) {
    while let Some(line) = told.recv().await {
        if !matches!(timeout(TO_READ, to.write_all(&line)).await, Ok(Ok(()))) {
            return;
        }
    }
}

/// `message` as a line, with its end.
pub(super) fn line_of(message: &impl Serialize) -> Vec<u8> {
    // JSON has no line break in it: one in a text is written `\n`.
    let mut line = serde_json::to_vec(message).unwrap_or_default();
    line.push(b'\n');
    line
}

/// `bytes` in base64, in which JSON takes a picture.
pub(in crate::plugins) fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let mut whole = [0; 4];
        whole.iter_mut().skip(1).zip(three).for_each(|(to, from)| *to = *from);
        let bits = u32::from_be_bytes(whole);
        for nth in 0..4 {
            // Each digit has six bits. Those that no byte has are a `=`.
            let digit = usize::try_from((bits >> (18 - 6 * nth)) & 63).ok();
            let digit = digit.filter(|_| nth <= three.len()).and_then(|digit| DIGITS.get(digit));
            text.push(digit.copied().map_or('=', char::from));
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_pipe_is_that_of_one_plugin_and_of_one_agent() {
        let name = |id, ticket| name(id, ticket).expect("Windows knows the user");
        let studio = name("theme-studio", None);
        assert!(
            studio.starts_with(r"\\.\pipe\glint-agents-") && studio.len() < 256,
            "{studio}"
        );
        assert_eq!(name("Theme-Studio", None), studio, "it is one folder");
        for other in [
            name("theme-studi", Some("o")),
            name("theme-studio", Some("a")),
            name("theme", None),
        ] {
            assert_ne!(other, studio);
        }
    }

    #[test]
    fn each_message_is_a_line() {
        let call = ToGlint::Call {
            id: 3,
            tool: "see".into(),
            input: Map::from_iter([("of".to_owned(), json!("two\nlines"))]),
        };
        let line = line_of(&call);
        assert_eq!(
            line,
            b"{\"call\":{\"id\":3,\"tool\":\"see\",\"input\":{\"of\":\"two\\nlines\"}}}\n"
        );
        assert_eq!(serde_json::from_slice::<ToGlint>(&line).expect("a message"), call);
        let answer = ToAgent::Answer {
            id: 3,
            answer: Answered {
                text: "Look".into(),
                pictures: vec![(Kind::Png, "aGk=".into())],
                fails: false,
            },
        };
        let line = line_of(&answer);
        assert_eq!(serde_json::from_slice::<ToAgent>(&line).expect("a message"), answer);
        for wrong in ["{}", "[]", "\"hello\"", "{\"hello\":{}}", "{\"steal\":{\"id\":1}}"] {
            assert!(serde_json::from_str::<ToGlint>(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn bytes_are_written_as_everybody_reads_them() {
        // Those of the standard (RFC 4648).
        for (bytes, text) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(bytes.as_bytes()), text);
        }
        assert_eq!(base64(&[0xFB, 0xFF, 0xBF]), "+/+/");
        assert_eq!(base64(&[0; 5]), "AAAAAAA=");
    }
}
