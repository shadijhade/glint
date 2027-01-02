//! The addresses of the web as browsers read them (<https://url.spec.whatwg.org>). A person leaves out parts of one, and a
//! server sends one that holds only from where it was asked.

use super::js::from_utf8;
use glint_win::domains;
use std::fmt::{self, Write as _};
use std::net::{Ipv4Addr, Ipv6Addr};

/// An address in its parts, each as it is written in it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Url {
    /// `https`.
    pub scheme: String,
    /// Who signs in there. Mostly it is empty.
    pub user: String,
    /// The password for that.
    pub password: String,
    /// The name of the server: `files.example.com`, `[::1]`. It is empty where an address has none.
    pub host: String,
    /// The port, unless it is the usual one.
    pub port: Option<u16>,
    /// What stands behind the server, up to a question: `/photos/cat.jpg`.
    pub path: String,
    /// The question, without its `?`.
    pub query: Option<String>,
    /// The place on the page, without its `#`.
    pub fragment: Option<String>,
    /// Whether it says a server, be that one without a name: `ssh:///a`.
    has_server: bool,
}

/// What has to be written as `%20` in which part of an address, beside all but ASCII.
#[derive(Clone, Copy)]
enum Part {
    Control,
    Fragment,
    Query { is_special: bool },
    Path,
    User,
}

impl Part {
    fn has(self, byte: u8) -> bool {
        let others: &[u8] = match self {
            Self::Control => b"",
            Self::Fragment => b" \"<>`",
            Self::Query { is_special: false } => b" \"#<>",
            Self::Query { is_special: true } => b" \"#<>'",
            Self::Path => b" \"#<>?^`{}",
            Self::User => b" \"#<>?^`{}/:;=@[\\]|",
        };
        !(b' '..=b'~').contains(&byte) || others.contains(&byte)
    }

    fn write(self, text: &str) -> String {
        escaped(text, |byte| self.has(byte))
    }
}

/// `text` with each byte that `is_escaped` as `%20`.
pub(crate) fn escaped(text: &str, is_escaped: impl Fn(u8) -> bool) -> String {
    let mut written = String::with_capacity(text.len());
    for letter in text.chars() {
        let mut bytes = [0; 4];
        for byte in letter.encode_utf8(&mut bytes).bytes() {
            if is_escaped(byte) {
                let _ = write!(written, "%{byte:02X}");
            } else {
                // Only ASCII is left as it is.
                written.push(char::from(byte));
            }
        }
    }
    written
}

/// The bytes that `text` has once each `%20` in it is one.
pub(crate) fn unescaped(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let digit = |at: usize| char::from(*bytes.get(at)?).to_digit(16);
    let (mut made, mut at) = (Vec::with_capacity(bytes.len()), 0);
    while let Some(&byte) = bytes.get(at) {
        let code = (byte == b'%')
            .then(|| Some(digit(at + 1)? * 16 + digit(at + 2)?))
            .flatten();
        if let Some(code) = code.and_then(|code| u8::try_from(code).ok()) {
            made.push(code);
            at += 3;
        } else {
            made.push(byte);
            at += 1;
        }
    }
    made
}

/// The port that a scheme has unless an address says another. Those that have one are special: their addresses have a
/// server, and `\` is as good as `/` in them.
fn usual_port(scheme: &str) -> Option<u16> {
    match scheme {
        "http" | "ws" => Some(80),
        "https" | "wss" => Some(443),
        "ftp" => Some(21),
        _ => None,
    }
}

impl Url {
    /// Reads a whole address. `None` when it is none.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::read(text, None)
    }

    /// Reads an address that holds from this one: `../cat.jpg`. `None` when it is none.
    #[must_use]
    pub fn join(&self, text: &str) -> Option<Self> {
        Self::read(text, Some(self))
    }

    /// Its server as the web has it: `https://example.com:8443`. `None` for an address that isn't one of the web.
    #[must_use]
    pub fn origin(&self) -> Option<String> {
        let is_web = matches!(self.scheme.as_str(), "http" | "https");
        is_web.then(|| format!("{}://{}", self.scheme, self.server()))
    }

    /// The name of the server with its port: `example.com:8443`.
    #[must_use]
    pub fn server(&self) -> String {
        self.port
            .map_or_else(|| self.host.clone(), |port| format!("{}:{port}", self.host))
    }

    fn read(text: &str, base: Option<&Self>) -> Option<Self> {
        let text = text.trim_matches(|letter: char| letter <= ' ');
        let text: String = text
            .chars()
            .filter(|letter| !matches!(letter, '\t' | '\n' | '\r'))
            .collect();
        let (text, fragment) = match text.split_once('#') {
            Some((text, fragment)) => (text, Some(Part::Fragment.write(fragment))),
            None => (text.as_str(), None),
        };
        let mut url = match scheme_of(text) {
            Some((scheme, rest)) => Self::after_scheme(scheme, rest, base)?,
            None => base?.relative(text)?,
        };
        url.fragment = fragment;
        Some(url)
    }

    /// Reads what stands behind `https:`.
    fn after_scheme(scheme: String, rest: &str, base: Option<&Self>) -> Option<Self> {
        let is_special = usual_port(&scheme).is_some();
        let url = Self {
            scheme,
            ..Self::default()
        };
        if is_special {
            // Any number of them goes, and with none it can be a part of the address that it is in.
            return match base.filter(|base| base.scheme == url.scheme && !rest.starts_with("//")) {
                Some(base) => base.relative(rest),
                None => url.with_server(rest.trim_start_matches(['/', '\\'])),
            };
        }
        if let Some(rest) = rest.strip_prefix("//") {
            return url.with_server(rest);
        }
        let (path, query) = url.question_in(rest);
        let path = if path.starts_with('/') {
            in_order(&path, false, "")
        } else {
            Part::Control.write(&path)
        };
        Some(Self { path, query, ..url })
    }

    /// Takes the question off what stands behind a server.
    fn question_in(&self, text: &str) -> (String, Option<String>) {
        let is_special = usual_port(&self.scheme).is_some();
        match text.split_once('?') {
            Some((path, query)) => (path.to_owned(), Some(Part::Query { is_special }.write(query))),
            None => (text.to_owned(), None),
        }
    }

    /// Reads what stands behind `https://`.
    fn with_server(self, text: &str) -> Option<Self> {
        let usual = usual_port(&self.scheme);
        let is_special = usual.is_some();
        let is_end = |letter: char| matches!(letter, '/' | '?') || (is_special && letter == '\\');
        let (server, rest) = text.split_at(text.find(is_end).unwrap_or(text.len()));
        let (who, server) = match server.rsplit_once('@') {
            Some((who, server)) => (Some(who), server),
            None => (None, server),
        };
        let (user, password) = who.map_or(("", ""), |who| who.split_once(':').unwrap_or((who, "")));
        // The colons of an address in the newer protocol stand in brackets.
        let begin = server.rfind(']').unwrap_or(0);
        let (host, port) = match server.get(begin..)?.split_once(':') {
            Some((end, port)) => (server.get(..begin + end.len())?, port),
            None => (server, ""),
        };
        let port = match port {
            "" => None,
            port if port.bytes().all(|byte| byte.is_ascii_digit()) => Some(port.parse().ok()?),
            _ => return None,
        };
        let host = host_in(host, is_special)?;
        if host.is_empty() && (is_special || who.is_some() || server.contains(':')) {
            return None;
        }
        let (path, query) = self.question_in(rest);
        Some(Self {
            user: Part::User.write(user),
            password: Part::User.write(password),
            host,
            port: port.filter(|port| Some(*port) != usual),
            path: if path.is_empty() && !is_special {
                path
            } else {
                in_order(&path, is_special, "")
            },
            query,
            has_server: true,
            ..self
        })
    }

    /// Reads an address without a scheme, which holds from this one.
    fn relative(&self, text: &str) -> Option<Self> {
        let is_special = usual_port(&self.scheme).is_some();
        // "mailto:me" has no parts that another one could go by.
        if !self.path.starts_with('/') && !self.has_server {
            return None;
        }
        let is_slash = |letter: char| letter == '/' || (is_special && letter == '\\');
        let mut letters = text.chars();
        let (first, second) = (letters.next(), letters.next());
        if first.is_some_and(is_slash) && second.is_some_and(is_slash) {
            let url = Self {
                scheme: self.scheme.clone(),
                ..Self::default()
            };
            let rest = letters.as_str();
            return url.with_server(if is_special {
                rest.trim_start_matches(['/', '\\'])
            } else {
                rest
            });
        }
        let (path, query) = self.question_in(text);
        let (path, query) = if first.is_some_and(is_slash) {
            (in_order(&path, is_special, ""), query)
        } else if path.is_empty() {
            (self.path.clone(), query.or_else(|| self.query.clone()))
        } else {
            let (folder, _) = self.path.rsplit_once('/').unwrap_or_default();
            (in_order(&format!("/{path}"), is_special, folder), query)
        };
        Some(Self {
            path,
            query,
            fragment: None,
            ..self.clone()
        })
    }
}

impl fmt::Display for Url {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:", self.scheme)?;
        if self.has_server {
            f.write_str("//")?;
            if !(self.user.is_empty() && self.password.is_empty()) {
                f.write_str(&self.user)?;
                if !self.password.is_empty() {
                    write!(f, ":{}", self.password)?;
                }
                f.write_char('@')?;
            }
            f.write_str(&self.server())?;
        } else if self.path.starts_with("//") {
            // It would be taken for a server.
            f.write_str("/.")?;
        }
        f.write_str(&self.path)?;
        if let Some(query) = &self.query {
            write!(f, "?{query}")?;
        }
        if let Some(fragment) = &self.fragment {
            write!(f, "#{fragment}")?;
        }
        Ok(())
    }
}

/// The scheme with which an address begins, and the rest of it.
fn scheme_of(text: &str) -> Option<(String, &str)> {
    let (scheme, rest) = text.split_once(':')?;
    let is_letter = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '+' | '-' | '.');
    let is_one = scheme.starts_with(|letter: char| letter.is_ascii_alphabetic()) && scheme.chars().all(is_letter);
    is_one.then(|| (scheme.to_ascii_lowercase(), rest))
}

/// A path as it is written in an address, below `folder`: without the folders `.` and `..`, which are followed.
fn in_order(path: &str, is_special: bool, folder: &str) -> String {
    let is_slash = |letter: char| letter == '/' || (is_special && letter == '\\');
    let path = path.strip_prefix(is_slash).unwrap_or(path);
    let mut names: Vec<String> = folder.split('/').skip(1).map(str::to_owned).collect();
    let mut parts = path.split(is_slash).peekable();
    while let Some(part) = parts.next() {
        let is_last = parts.peek().is_none();
        let dots = part.to_ascii_lowercase().replace("%2e", ".");
        match dots.as_str() {
            ".." => {
                names.pop();
                if is_last {
                    names.push(String::new());
                }
            }
            "." if is_last => names.push(String::new()),
            "." => {}
            _ => names.push(Part::Path.write(part)),
        }
    }
    let mut path = String::new();
    for name in &names {
        path.push('/');
        path.push_str(name);
    }
    path
}

/// The name of a server as it is written in an address. `None` when it can be none.
fn host_in(text: &str, is_special: bool) -> Option<String> {
    /// What no name has in it.
    const FORBIDDEN: &str = "\0\t\n\r #/:<>?@[\\]^|";
    if let Some(inner) = text.strip_prefix('[') {
        return Some(format!("[{}]", newer_address(inner.strip_suffix(']')?)?));
    }
    if !is_special {
        let is_one = !text.contains(|letter| FORBIDDEN.contains(letter));
        return is_one.then(|| Part::Control.write(text));
    }
    let name = from_utf8(&unescaped(text));
    // That is what nearly all of them are.
    let is_plain = name.is_ascii() && !name.to_ascii_lowercase().contains("xn--");
    let name = if is_plain {
        name.to_ascii_lowercase()
    } else {
        domains::to_ascii(&name)?
    };
    let is_forbidden = |letter: char| FORBIDDEN.contains(letter) || letter == '%' || letter.is_ascii_control();
    if name.is_empty() || name.contains(is_forbidden) {
        return None;
    }
    if ends_in_number(&name) {
        return older_address(&name).map(|address| address.to_string());
    }
    Some(name)
}

/// Whether the last part of a name is a number, so that all of it has to be an address of the older protocol.
fn ends_in_number(name: &str) -> bool {
    let name = name.strip_suffix('.').unwrap_or(name);
    let last = name.rsplit('.').next().unwrap_or_default();
    let is_decimal = !last.is_empty() && last.bytes().all(|byte| byte.is_ascii_digit());
    is_decimal || part_of_address(last).is_some()
}

/// A part of an address of the older protocol: "127", "0x7f" or "0177".
fn part_of_address(text: &str) -> Option<u64> {
    if text.is_empty() {
        return None;
    }
    let (digits, radix) = match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(digits) => (digits, 16),
        None if text.len() > 1 && text.starts_with('0') => (text, 8),
        None => (text, 10),
    };
    if !digits.chars().all(|digit| digit.is_digit(radix)) {
        return None;
    }
    // One that is too long for this is too large as well.
    Some(if digits.is_empty() {
        0
    } else {
        u64::from_str_radix(digits, radix).unwrap_or(u64::MAX)
    })
}

/// "127.0.0.1", also as "127.1" or "0x7f000001".
fn older_address(name: &str) -> Option<Ipv4Addr> {
    let parts: Vec<&str> = name.strip_suffix('.').unwrap_or(name).split('.').collect();
    if parts.len() > 4 {
        return None;
    }
    let numbers: Vec<u64> = parts.iter().map(|part| part_of_address(part)).collect::<Option<_>>()?;
    let (last, others) = numbers.split_last()?;
    if others.iter().any(|number| *number > 255) {
        return None;
    }
    // The last one stands for all that are left.
    let room = 8 * (4 - others.len());
    if last.checked_shr(u32::try_from(room).ok()?).is_some_and(|rest| rest > 0) {
        return None;
    }
    let begin = others
        .iter()
        .zip([24, 16, 8])
        .fold(0, |all, (number, by)| all | (number << by));
    u32::try_from(begin | last).ok().map(Ipv4Addr::from)
}

/// `::1`, with the longest run of zeros left out.
fn newer_address(text: &str) -> Option<String> {
    let parts = text.parse::<Ipv6Addr>().ok()?.segments();
    let (mut longest, mut begin) = (0..0, 0);
    for at in 0..=parts.len() {
        if parts.get(at) == Some(&0) {
            continue;
        }
        if at - begin > longest.len().max(1) {
            longest = begin..at;
        }
        begin = at + 1;
    }
    let written = |parts: &[u16]| {
        parts
            .iter()
            .map(|part| format!("{part:x}"))
            .collect::<Vec<_>>()
            .join(":")
    };
    if longest.is_empty() {
        return Some(written(&parts));
    }
    let (before, after) = (parts.get(..longest.start)?, parts.get(longest.end..)?);
    Some(format!("{}::{}", written(before), written(after)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How Deno writes each of them, and "-" where it has none.
    #[test]
    fn an_address_is_read_as_browsers_read_it() {
        for (text, address) in [
            ("https://example.com", "https://example.com/"),
            (
                "  HTTPS://Me:p%40ss@Example.COM:443/a b?q=ü'#é ",
                "https://Me:p%40ss@example.com/a%20b?q=%C3%BC%27#%C3%A9",
            ),
            ("https://München.example/ä", "https://xn--mnchen-3ya.example/%C3%A4"),
            ("http://nas:8080/a/../b/./c//d/", "http://nas:8080/b/c//d/"),
            ("https:/\\host\\x", "https://host/x"),
            ("https://ex%61mple.com/%zz/%2E%2e/y", "https://example.com/y"),
            ("https://h/..", "https://h/"),
            ("https://h/a/..", "https://h/"),
            ("https://h/a/.", "https://h/a/"),
            ("https://h/a^|'`{}[]", "https://h/a%5E|'%60%7B%7D[]"),
            ("https://a@b@h/", "https://a%40b@h/"),
            ("https://:pw@h/", "https://:pw@h/"),
            ("http://0x7f.1/", "http://127.0.0.1/"),
            ("http://4294967295", "http://255.255.255.255/"),
            ("http://[::1]:80/", "http://[::1]/"),
            ("http://[2001:DB8:0:0:1:0:0:1]:81/", "http://[2001:db8::1:0:0:1]:81/"),
            ("http://[::ffff:1.2.3.4]/", "http://[::ffff:102:304]/"),
            ("sftp://me@Example.com:22/a b", "sftp://me@Example.com:22/a%20b"),
            ("ssh://h", "ssh://h"),
            ("ssh:///a", "ssh:///a"),
            ("ssh://h/%2e%2e/x", "ssh://h/x"),
            ("sftp://ÄÖ/x\\y", "sftp://%C3%84%C3%96/x\\y"),
            ("mailto:me@example.com", "mailto:me@example.com"),
            ("h\tt\ntp://a\r.b", "http://a.b/"),
        ] {
            let read = Url::parse(text);
            assert_eq!(
                read.map(|url| url.to_string()).as_deref().unwrap_or("-"),
                address,
                "{text}"
            );
        }
        for text in [
            "",
            "example.com",
            "//h/x",
            "https://",
            "https://a b/",
            "https://a<b/",
            "https://a%b/",
            "https://h:99999/",
            "https://h:8x/",
            "https://1.2.3.4.5/",
            "https://x.0x1/",
            "https://256.1.1.1/",
            "http://[::1/",
            "http://[::1]x/",
            "sftp://ex ample/x",
            "sftp://me@/x",
            "1a://h",
        ] {
            assert_eq!(Url::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn an_address_holds_from_where_it_stands() {
        let base = Url::parse("https://me@example.com:8443/files/a/b.txt?q#f").expect("an address");
        for (text, address) in [
            ("c.txt", "https://me@example.com:8443/files/a/c.txt"),
            ("../c/", "https://me@example.com:8443/files/c/"),
            ("../../../..", "https://me@example.com:8443/"),
            ("/c d", "https://me@example.com:8443/c%20d"),
            ("//other/c", "https://other/c"),
            ("http://other", "http://other/"),
            ("?r", "https://me@example.com:8443/files/a/b.txt?r"),
            ("", "https://me@example.com:8443/files/a/b.txt?q"),
            ("#g", "https://me@example.com:8443/files/a/b.txt?q#g"),
            ("https:c", "https://me@example.com:8443/files/a/c"),
            ("\\\\other\\c", "https://other/c"),
        ] {
            assert_eq!(base.join(text).expect(text).to_string(), address, "{text}");
        }
        assert_eq!(base.origin().as_deref(), Some("https://example.com:8443"));
        assert_eq!(base.server(), "example.com:8443");
        assert_eq!(Url::parse("sftp://h:22/").and_then(|url| url.origin()), None);
    }
}
