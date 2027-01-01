//! Offering a theme to the community's gallery.
//!
//! This sends something of the person's, so it is only done when they ask for it. What goes out is the theme's file, which
//! is for everyone to see, and a key that Glint has made up ([`new_key`]). The repository's own server takes both: it looks
//! at the theme as the repository does and opens a pull request with it, so nobody needs an account at GitHub for that. The
//! key is written down nowhere there. A theme that is sent with the same key again takes the place of the one before, and
//! nobody else can change that.

use super::PREFER_IPV4;
use crate::host::async_runtime::JoinError;
use crate::plugins::ticket;
use crate::said;
use crate::tools::client_builder;
use glint_model::english;
use reqwest::header;
use serde::Deserialize;
use std::sync::atomic::Ordering;
use std::time::Duration;

/// Where the server is that takes themes.
const SERVER: &str = "https://glint-themes.rafd.tech";
/// In a debug build, the address of another one: `glint-themes`' own `server`, run on this PC.
const ELSEWHERE: &str = "GLINT_THEMES_SERVER";
/// The header that the key is sent in.
const KEY: &str = "Glint-Key";
/// Where the pull requests are, each by its number.
const OFFERS: &str = "https://github.com/shadijhade/glint-themes/pull";
/// The most bytes of an answer that are read. What has to be changed is a sentence each.
const MOST_OF_AN_ANSWER: usize = 256 << 10;
/// How long the server may take to look at a theme and hand it on to GitHub.
const LOOKS: Duration = Duration::from_secs(30);
/// The slowest that a theme can go out, in bytes a second. What is slower counts as broken off.
const SLOWEST: u64 = 8 << 10;

/// Why a theme wasn't taken.
#[derive(Debug, thiserror::Error)]
pub enum OfferError {
    /// The server couldn't be reached, or broke off.
    #[error("{}", said(english!("Couldn't send the theme: {error}"), &[("error", &.0.to_string())]))]
    Request(#[from] reqwest::Error),
    /// The repository's rules have something against it: a sentence for each thing, in English.
    #[error("{}", said(english!("Something in the theme has to be changed first:"), &[]))]
    Rules(Vec<String>),
    /// Somebody else has sent one with its name, which waits to be looked at.
    #[error("{}", said(english!("Somebody has sent a theme with this name already. Give yours another one."), &[]))]
    Waits,
    /// The gallery has one with its name, which wasn't sent from here.
    #[error("{}", said(english!("The gallery has a theme with this name already. Give yours another one."), &[]))]
    Taken,
    /// The gallery has this very theme.
    #[error("{}", said(english!("The gallery has this theme already, just as it is."), &[]))]
    Same,
    /// So many wait to be looked at that no other is taken.
    #[error("{}", said(english!("So many themes wait to be looked at that there is no room for another. Try again in a few days."), &[]))]
    Full,
    /// So many came from this network today that no other is taken.
    #[error("{}", said(english!("Many themes were sent from here today. Try again tomorrow."), &[]))]
    Often,
    /// The server says something else, in English.
    #[error("{}", said(english!("The theme wasn't taken: {error}"), &[("error", .0)]))]
    Other(String),
    /// The task that sends it panicked or was cancelled.
    #[error(transparent)]
    Task(#[from] JoinError),
}

impl OfferError {
    /// Whether the theme would be taken under another name.
    #[must_use]
    pub const fn is_about_the_name(&self) -> bool {
        matches!(self, Self::Waits | Self::Taken)
    }

    /// Whether nothing is wrong with the theme: it could go another way, or this one later.
    #[must_use]
    pub const fn is_about_the_way(&self) -> bool {
        matches!(
            self,
            Self::Request(_) | Self::Full | Self::Often | Self::Other(_) | Self::Task(_)
        )
    }
}

/// What the server says of a theme.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Told {
    /// The number of the pull request that the theme is in.
    number: Option<u64>,
    /// Why it isn't in one, in a word.
    why: String,
    /// The same as a sentence.
    said: String,
    /// What has to be changed in it.
    problems: Vec<Problem>,
}

/// One thing that has to be changed.
#[derive(Debug, Deserialize)]
struct Problem {
    said: String,
}

impl Told {
    /// What comes of it. `status`: what the server's answer begins with, for one that says nothing else.
    ///
    /// # Errors
    ///
    /// When the theme wasn't taken.
    fn number(self, status: &str) -> Result<u64, OfferError> {
        if let Some(number) = self.number {
            return Ok(number);
        }
        Err(match self.why.as_str() {
            "rules" => OfferError::Rules(self.problems.into_iter().map(|problem| problem.said).collect()),
            "waits" => OfferError::Waits,
            "taken" => OfferError::Taken,
            "same" => OfferError::Same,
            "full" => OfferError::Full,
            "often" => OfferError::Often,
            _ if self.said.is_empty() => OfferError::Other(status.to_owned()),
            _ => OfferError::Other(self.said),
        })
    }
}

/// A new key for a Glint to send its themes with. Nobody can guess it, and nothing is said of the person or the PC in it.
#[must_use]
pub fn new_key() -> String {
    format!("{}{}", ticket(), ticket())
}

/// The page at GitHub of the pull request with this `number`, which says what becomes of the theme in it.
#[must_use]
pub fn sent_address(number: u64) -> String {
    format!("{OFFERS}/{number}")
}

/// Offers the theme whose file says `text` to everyone, from the Glint that has this `key`. Gives the number of the pull
/// request that it is in from now on.
///
/// # Errors
///
/// When the server can't be reached, or doesn't take the theme.
pub async fn offer(text: String, key: String) -> Result<u64, OfferError> {
    let told = cfg!(debug_assertions).then(|| std::env::var(ELSEWHERE).ok()).flatten();
    let server = format!("{}/themes", told.as_deref().unwrap_or(SERVER));
    let over_ipv4 = PREFER_IPV4.load(Ordering::Relaxed);
    let wait = patience(text.len());
    match sent(&server, &text, &key, over_ipv4, wait).await {
        // It hasn't come that far, where the network says that it has IPv6 and has none.
        Err(OfferError::Request(error)) if error.is_connect() => sent(&server, &text, &key, !over_ipv4, wait).await,
        answer => answer,
    }
}

/// How long to wait for the answer to a theme of `size` bytes. That begins when the theme begins to go out, and a large one
/// is on its way for minutes where the connection is slow.
const fn patience(size: usize) -> Duration {
    LOOKS.saturating_add(Duration::from_secs(size as u64 / SLOWEST))
}

/// Sends `text` with the `key` to the `server`, over IPv4 alone where that is asked for, and gives up when no answer came
/// within `wait`.
///
/// # Errors
///
/// As [`offer`].
async fn sent(server: &str, text: &str, key: &str, ipv4: bool, wait: Duration) -> Result<u64, OfferError> {
    let client = client_builder(ipv4).read_timeout(wait).build()?;
    let request = client
        .post(server)
        .header(header::CONTENT_TYPE, "application/json")
        .header(KEY, key)
        .body(text.to_owned());
    let mut answer = request.send().await?;
    let status = answer.status().to_string();
    let mut says = Vec::new();
    while let Some(part) = answer.chunk().await? {
        if says.len() + part.len() > MOST_OF_AN_ANSWER {
            break;
        }
        says.extend_from_slice(&part);
    }
    // What stands in the way of the server may answer in its place, with a page.
    let told: Told = serde_json::from_slice(&says).unwrap_or_default();
    told.number(&status)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::async_runtime;
    use glint_model::style::MOST_BYTES;
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;
    use std::thread;
    use std::time::Instant;

    /// What a server that answers with `status` and `says` hears, and what comes of its answer.
    fn answered(status: &str, says: &str) -> (String, Result<u64, OfferError>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = format!("http://{}/themes", listener.local_addr().unwrap());
        let answer = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n{says}", says.len());
        let hears = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let (mut heard, mut part) = (String::new(), [0_u8; 1024]);
            while !heard.ends_with("the end") {
                let length = stream.read(&mut part).unwrap();
                assert!(length > 0, "it breaks off after {heard}");
                heard.push_str(std::str::from_utf8(&part[..length]).unwrap());
            }
            stream.write_all(answer.as_bytes()).unwrap();
            heard
        });
        let sends = async move { sent(&server, "a theme, to the end", "0123abcd", false, LOOKS).await };
        let came = async_runtime::block_on(sends);
        (hears.join().unwrap(), came)
    }

    #[test]
    fn a_theme_goes_out_with_its_key_and_comes_to_be_in_a_pull_request() {
        let (request, came) = answered("201 Created", r#"{"number":42,"page":"https://elsewhere.test/42"}"#);
        assert_eq!(came.unwrap(), 42);
        let (head, body) = request.split_once("\r\n\r\n").unwrap();
        assert_eq!(body, "a theme, to the end");
        assert!(head.starts_with("POST /themes HTTP/1.1\r\n"), "{head}");
        assert!(head.to_lowercase().contains("\r\nglint-key: 0123abcd"), "{head}");
        // Wherever the server says that it is, the page is one of the repository's.
        assert_eq!(sent_address(42), "https://github.com/shadijhade/glint-themes/pull/42");
    }

    #[test]
    fn a_large_theme_has_the_time_to_go_out_on_a_slow_connection() {
        assert_eq!(patience(0), LOOKS);
        assert_eq!(patience(MOST_BYTES), LOOKS + Duration::from_secs(128));

        // A server that never answers is waited for just as long as is asked for.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = format!("http://{}/themes", listener.local_addr().unwrap());
        let (begun, wait) = (Instant::now(), Duration::from_millis(200));
        let came = async_runtime::block_on(async move { sent(&server, "a theme", "0123abcd", false, wait).await });
        assert!(
            matches!(&came, Err(OfferError::Request(error)) if error.is_timeout()),
            "{came:?}"
        );
        assert!(begun.elapsed() < LOOKS);
    }

    #[test]
    fn why_a_theme_is_not_taken_is_known_or_said_as_it_comes() {
        let why = |status: &str, says: &str| answered(status, says).1.unwrap_err();
        let rules =
            r#"{"why":"rules","said":"No.","problems":[{"level":"error","line":3,"said":"This."},{"said":"That."}]}"#;
        assert!(
            matches!(why("422 Unprocessable Entity", rules), OfferError::Rules(said) if said == ["This.", "That."])
        );
        assert!(matches!(why("409 Conflict", r#"{"why":"waits"}"#), OfferError::Waits));
        assert!(matches!(why("409 Conflict", r#"{"why":"taken"}"#), OfferError::Taken));
        assert!(matches!(why("409 Conflict", r#"{"why":"same"}"#), OfferError::Same));
        assert!(matches!(
            why("503 Service Unavailable", r#"{"why":"full"}"#),
            OfferError::Full
        ));
        assert!(matches!(
            why("429 Too Many Requests", r#"{"why":"often"}"#),
            OfferError::Often
        ));
        let other = why("503 Service Unavailable", r#"{"why":"closed","said":"Not this week."}"#);
        assert_eq!(other.to_string(), "The theme wasn't taken: Not this week.");
        let page = why("502 Bad Gateway", "<html>Bad gateway</html>");
        assert_eq!(page.to_string(), "The theme wasn't taken: 502 Bad Gateway");
    }

    #[test]
    fn a_key_is_sixty_four_digits_and_never_the_same() {
        let (one, other) = (new_key(), new_key());
        let is_digit = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
        assert!(one.len() == 64 && one.bytes().all(is_digit), "{one}");
        assert_ne!(one, other);
        let (first, second) = one.split_at_checked(32).unwrap();
        assert_ne!(first, second);
    }
}
