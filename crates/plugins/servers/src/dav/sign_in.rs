//! The two ways to sign in that WebDAV servers ask for: Basic, which sends the password, and Digest, which proves that one
//! knows it. <https://www.rfc-editor.org/rfc/rfc7617> and <https://www.rfc-editor.org/rfc/rfc7616>.

use crate::bytes::{chance, hash, hex};
use crate::reasons::{Came, Wrong};
use glint_plugin::fault::Done;
use glint_plugin::js::{encode_uri, to_base64};
use glint_plugin::letters::{is_space, is_word};
use glint_plugin::say;
use glint_win::security::cryptography::Algorithm;
use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::Write as _;

/// What makes the `Authorization` of a request.
pub enum SignIn {
    /// The same for all: the user and the password.
    Basic(String),
    /// One for each request.
    Digest(Digest),
}

/// What a server says to a way to sign in, by what it calls that.
type Details = HashMap<String, String>;

/// The proof that somebody knows the password.
pub struct Digest {
    asked: Details,
    algorithm: Algorithm,
    user: String,
    password: String,
    count: Cell<u32>,
}

impl SignIn {
    /// Signs in as the server asks for it in `WWW-Authenticate`. Where it takes both ways, the password stays here.
    ///
    /// # Errors
    ///
    /// When it asks for no way that is known here.
    pub fn for_what(asked: &str, user: &str, password: &str) -> Came<Self> {
        let ways = ways_in(asked);
        for (name, details) in &ways {
            if name == "digest"
                && takes_auth(details)
                && let Some(algorithm) = algorithm_of(details)
            {
                return Ok(Self::Digest(Digest {
                    asked: details.clone(),
                    algorithm,
                    user: user.to_owned(),
                    password: password.to_owned(),
                    count: Cell::new(0),
                }));
            }
        }
        if ways.iter().any(|(name, _)| name == "basic") {
            let both = to_base64(format!("{user}:{password}").as_bytes());
            return Ok(Self::Basic(format!("Basic {both}")));
        }
        Err(Wrong::said(say!(
            "The server wants a way to sign in that this plugin doesn't have"
        )))
    }

    /// The `Authorization` of a request: its `method`, and its address without the server.
    ///
    /// # Errors
    ///
    /// When Windows has no random numbers or no hash.
    pub fn authorization(&self, method: &str, uri: &str) -> Done<String> {
        match self {
            Self::Basic(all) => Ok(all.clone()),
            Self::Digest(digest) => digest.authorization(method, uri, &chance::<8>()?),
        }
    }
}

/// What a header says, from a place in it on.
struct Said<'a>(&'a str);

impl<'a> Said<'a> {
    fn skips_blanks(&mut self) {
        self.0 = self.0.trim_start_matches(is_space);
    }

    fn takes(&mut self, letter: char) -> bool {
        let rest = self.0.strip_prefix(letter);
        self.0 = rest.unwrap_or(self.0);
        rest.is_some()
    }

    /// A name: `auth-param`.
    fn name(&mut self) -> Option<&'a str> {
        let is_end = |letter: char| !(is_word(letter) || letter == '-');
        let (name, rest) = self.0.split_at(self.0.find(is_end).unwrap_or(self.0.len()));
        self.0 = rest;
        (!name.is_empty()).then_some(name)
    }

    /// What is said of something: a text between quotes as it is written there, or a word.
    fn value(&mut self) -> Option<&'a str> {
        if self.takes('"') {
            let mut is_escaped = false;
            let end = self.0.find(|letter: char| {
                let is_end = letter == '"' && !is_escaped;
                is_escaped = letter == '\\' && !is_escaped;
                is_end
            })?;
            let (value, rest) = self.0.split_at(end);
            self.0 = rest.strip_prefix('"')?;
            return Some(value);
        }
        let is_end = |letter: char| is_space(letter) || matches!(letter, ',' | '"');
        let (value, rest) = self.0.split_at(self.0.find(is_end).unwrap_or(self.0.len()));
        self.0 = rest;
        (!value.is_empty()).then_some(value)
    }

    /// Something that is said of a way: `realm="Cloud"`. Nothing is taken when what comes next is none.
    fn detail(&mut self) -> Option<(String, String)> {
        let before = self.0;
        let read = self.name().and_then(|name| {
            self.skips_blanks();
            self.takes('=').then_some(())?;
            self.skips_blanks();
            Some((name.to_ascii_lowercase(), self.value()?.to_owned()))
        });
        if read.is_none() {
            self.0 = before;
        }
        read
    }
}

/// The ways to sign in that a server names, each with what it says of it.
fn ways_in(asked: &str) -> Vec<(String, Details)> {
    let (mut said, mut ways) = (Said(asked), Vec::new());
    while !said.0.is_empty() {
        let Some(name) = said.name() else {
            // Whatever it is, it is no name.
            let mut letters = said.0.chars();
            letters.next();
            said.0 = letters.as_str();
            continue;
        };
        let mut details = Details::new();
        loop {
            let before = said.0;
            said.skips_blanks();
            let has_comma = said.takes(',');
            said.skips_blanks();
            let is_apart = has_comma || said.0.len() < before.len();
            let Some((name, value)) = said.detail().filter(|_| is_apart) else {
                said.0 = before;
                break;
            };
            details.insert(name, value);
        }
        ways.push((name.to_ascii_lowercase(), details));
    }
    ways
}

/// The hash that a Digest is made with.
fn algorithm_of(details: &Details) -> Option<Algorithm> {
    let name = details
        .get("algorithm")
        .map_or("md5", String::as_str)
        .to_ascii_lowercase();
    match name.strip_suffix("-sess").unwrap_or(&name) {
        "md5" => Some(Algorithm::Md5),
        "sha-256" => Some(Algorithm::Sha256),
        _ => None,
    }
}

/// Whether a Digest is for the request alone. With `auth-int` it is for all that is sent along, too.
fn takes_auth(details: &Details) -> bool {
    let Some(qop) = details.get("qop").filter(|qop| !qop.is_empty()) else {
        return true;
    };
    let mut kinds = qop.split(|letter| is_space(letter) || letter == ',');
    kinds.any(|kind| kind.eq_ignore_ascii_case("auth"))
}

/// What a text between quotes stands for. A `\` before any other sign is one itself, which the server didn't escape.
fn unquoted(text: &str) -> String {
    let (mut plain, mut letters) = (String::with_capacity(text.len()), text.chars().peekable());
    while let Some(letter) = letters.next() {
        let escaped = if letter == '\\' {
            letters.next_if(|next| matches!(next, '"' | '\\'))
        } else {
            None
        };
        plain.push(escaped.unwrap_or(letter));
    }
    plain
}

/// The bytes of a text of a header, in which each letter is a byte.
fn bytes_of_header(text: &str) -> Vec<u8> {
    text.chars()
        .map(|letter| u32::from(letter).to_le_bytes())
        .map(|[byte, ..]| byte)
        .collect()
}

impl Digest {
    fn authorization(&self, method: &str, uri: &str, cnonce: &str) -> Done<String> {
        let count = self.count.get() + 1;
        self.count.set(count);
        let nc = format!("{count:08x}");
        let said = |name: &str| self.asked.get(name).map_or("", String::as_str);
        let (realm, nonce, qop) = (said("realm"), said("nonce"), said("qop"));
        let once = bytes_of_header(&unquoted(nonce));
        let digest = |parts: &[&[u8]]| hash(self.algorithm, &parts.join(&b':')).map(|hash| hex(&hash));
        let realm_bytes = bytes_of_header(&unquoted(realm));
        let own = digest(&[self.user.as_bytes(), &realm_bytes, self.password.as_bytes()])?;
        let algorithm = self.asked.get("algorithm").filter(|algorithm| !algorithm.is_empty());
        let is_for_session = algorithm.is_some_and(|name| name.to_ascii_lowercase().ends_with("-sess"));
        let secret = if is_for_session {
            digest(&[own.as_bytes(), &once, cnonce.as_bytes()])?
        } else {
            own
        };
        let what = digest(&[method.as_bytes(), uri.as_bytes()])?;
        // Old servers know no `qop`, and count nothing.
        let response = if qop.is_empty() {
            digest(&[secret.as_bytes(), &once, what.as_bytes()])?
        } else {
            let parts = [
                secret.as_bytes(),
                &once,
                nc.as_bytes(),
                cnonce.as_bytes(),
                b"auth",
                what.as_bytes(),
            ];
            digest(&parts)?
        };
        let user = name_of(&self.user);
        let mut all =
            format!("Digest {user}, realm=\"{realm}\", nonce=\"{nonce}\", uri=\"{uri}\", response=\"{response}\"");
        if let Some(algorithm) = algorithm {
            let _ = write!(all, ", algorithm={algorithm}");
        }
        if let Some(opaque) = self.asked.get("opaque") {
            let _ = write!(all, ", opaque=\"{opaque}\"");
        }
        if !qop.is_empty() {
            let _ = write!(all, ", qop=auth, nc={nc}, cnonce=\"{cnonce}\"");
        }
        Ok(all)
    }
}

/// The user's name as a header can have it, though there are other letters in it than those of ASCII.
fn name_of(user: &str) -> String {
    if user.chars().all(|letter| matches!(letter, ' '..='~')) {
        let escaped = user.replace('\\', "\\\\").replace('"', "\\\"");
        return format!("username=\"{escaped}\"");
    }
    format!("username*=UTF-8''{}", encode_uri(user))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest(asked: &str, user: &str, password: &str) -> Digest {
        match SignIn::for_what(asked, user, password) {
            Ok(SignIn::Digest(digest)) => digest,
            _ => panic!("it is no Digest: {asked}"),
        }
    }

    /// The examples of RFC 7616, 3.9.1.
    #[test]
    fn a_digest_is_the_one_that_the_standard_has() {
        let cnonce = "f2/wE4q74E6zIJEtWaHKaf5wv/H5QzzpXusqGemxURZJ";
        for (algorithm, response) in [
            (
                "SHA-256",
                "753927fa0e85d155564e2e272a28d1802ca10daf4496794697cf8db5856cb6c1",
            ),
            ("MD5", "8ca523f5e9506fed4657c9700eebdbec"),
        ] {
            let asked = format!(
                "Digest realm=\"http-auth@example.org\", qop=\"auth, auth-int\", algorithm={algorithm}, \
                 nonce=\"7ypf/xlj9XXwfDPEoM4URrv/xwf94BcCAzFZH4GiTo0v\", opaque=\"FQhe/qaU925kfnzjCev0ciny7QMkPqMAFRtzCUYo5tdS\""
            );
            let digest = digest(&asked, "Mufasa", "Circle of Life");
            let said = digest.authorization("GET", "/dir/index.html", cnonce).expect("a hash");
            assert!(said.contains(&format!("response=\"{response}\"")), "{said}");
            assert!(
                said.ends_with(&format!("qop=auth, nc=00000001, cnonce=\"{cnonce}\"")),
                "{said}"
            );
            assert!(
                said.contains(&format!("algorithm={algorithm}, opaque=\"FQhe")),
                "{said}"
            );
            assert!(
                digest
                    .authorization("GET", "/", "x")
                    .expect("a hash")
                    .contains("nc=00000002")
            );
        }
    }

    #[test]
    fn a_name_beyond_ascii_and_one_with_quotes_are_written_as_headers_have_them() {
        assert_eq!(name_of("a\"b\\c"), "username=\"a\\\"b\\\\c\"");
        assert_eq!(name_of("Jürgen"), "username*=UTF-8''J%C3%BCrgen");
    }

    #[test]
    fn of_several_ways_the_one_is_taken_that_keeps_the_password_here() {
        let way = |asked: &str| match SignIn::for_what(asked, "me", "pw") {
            Ok(SignIn::Basic(all)) => all,
            Ok(SignIn::Digest(digest)) => format!("{:?} {}", digest.algorithm, digest.asked["realm"]),
            Err(wrong) => format!("{wrong:?}"),
        };
        assert_eq!(way("Basic realm=\"x\", Digest realm=\"a, b\", nonce=\"n\""), "Md5 a, b");
        assert_eq!(
            way("Digest realm=\"r\\\"s\", algorithm=SHA-512, Digest realm=q, algorithm=sha-256-sess"),
            "Sha256 q"
        );
        assert_eq!(
            way("Digest realm=\"r\", qop=\"auth-int\", Basic realm=\"b\""),
            "Basic bWU6cHc="
        );
        assert_eq!(way("basic"), "Basic bWU6cHc=");
        assert!(way("Bearer realm=\"x\"").contains("doesn't have"));
        assert!(way("Negotiate, NTLM").contains("doesn't have"));
    }
}
