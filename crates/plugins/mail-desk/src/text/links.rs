//! The links in a text, and where they lead.

use super::blocks::{Look, Span};
use super::hosts::{have_same_owner, host_of};
use glint_plugin::js;
use glint_plugin::letters::{is_space, is_word, trimmed};
use glint_plugin::url::Url;

/// The address of a page on the web or of somebody's mail, as it can stand in a link. For all others there is nothing.
#[must_use]
pub fn link_to(address: &str) -> Option<String> {
    let url = Url::parse(trimmed(address))?;
    let is_link = matches!(url.scheme.as_str(), "http" | "https" | "mailto");
    is_link.then(|| url.to_string().replace('\\', "%5C"))
}

/// Where the next address of a page begins in a text, from `at` on.
fn page_from(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut from = at;
    loop {
        let colon = from + text.get(from..)?.find("://")?;
        from = colon + 3;
        let begin = [5, 4]
            .into_iter()
            .filter_map(|length| colon.checked_sub(length))
            .find(|begin| {
                let scheme = bytes.get(*begin..colon).unwrap_or_default();
                scheme.eq_ignore_ascii_case(b"https") || scheme.eq_ignore_ascii_case(b"http")
            });
        let Some(begin) = begin.filter(|begin| *begin >= at) else {
            continue;
        };
        let is_start = text.get(..begin).is_some_and(|before| !before.ends_with(is_word));
        if is_start && text.get(from..).is_some_and(|rest| rest.starts_with(is_of_address)) {
            return Some(begin);
        }
    }
}

fn is_of_address(sign: char) -> bool {
    !is_space(sign) && !matches!(sign, '<' | '>' | '"')
}

/// A plain text with the addresses in it as links.
#[must_use]
pub fn with_links(text: &str) -> Vec<Span> {
    let (mut spans, mut done, mut from) = (Vec::new(), 0, 0);
    while let Some(begin) = page_from(text, from) {
        let rest = text.get(begin..).unwrap_or_default();
        let found = rest.split(|sign| !is_of_address(sign)).next().unwrap_or_default();
        from = begin + found.len();
        let address = without_ending(found);
        let Some(link) = link_to(address) else { continue };
        if begin > done {
            spans.push(Span::plain(text.get(done..begin).unwrap_or_default()));
        }
        let look = Look {
            link: Some(link),
            ..Look::default()
        };
        spans.push(Span {
            text: address.to_owned(),
            look,
        });
        done = begin + address.len();
    }
    if done < text.len() {
        spans.push(Span::plain(text.get(done..).unwrap_or_default()));
    }
    spans
}

/// What ends the sentence doesn't belong to the address, and neither does the second one of the brackets around it.
fn without_ending(found: &str) -> &str {
    const ENDS: [char; 8] = ['.', ',', ';', ':', '!', '?', '\'', '*'];
    let address = found.trim_end_matches(ENDS);
    let count = |sign: char| address.matches(sign).count();
    match address.strip_suffix(')') {
        Some(inside) if count('(') < count(')') => inside.trim_end_matches(ENDS),
        _ => address,
    }
}

/// A link that shows the address of one server and leads to another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Misleading {
    /// The server that somebody expects.
    pub shown: String,
    /// The one that it is.
    pub leads_to: String,
}

/// The links that deceive, each pair of servers once.
#[must_use]
pub fn misleading_in(spans: &[Span]) -> Vec<Misleading> {
    let mut found: Vec<Misleading> = Vec::new();
    for Span { text, look } in spans {
        let Some(link) = look.link.as_deref().filter(|link| !link.is_empty()) else {
            continue;
        };
        let Some(shown) = host_shown_in(text).filter(|shown| !shown.is_empty()) else {
            continue;
        };
        let leads_to = host_of(link);
        let one = Misleading { shown, leads_to };
        if !have_same_owner(&one.shown, &one.leads_to) && !found.contains(&one) {
            found.push(one);
        }
    }
    found
}

/// How the names of many files end, which can be the text of a link as well.
const FILES: [&str; 11] = ["cs", "gz", "js", "md", "py", "rb", "rs", "sh", "so", "ts", "vb"];

/// Whether it ends as the name of a server does, and hardly ever that of a file.
fn ends_a_host(name: &str) -> bool {
    let Some((_, end)) = name.rsplit_once('.') else {
        return false;
    };
    let end = end.to_ascii_lowercase();
    let is_country =
        end.len() == 2 && end.bytes().all(|sign| sign.is_ascii_lowercase()) && !FILES.contains(&end.as_str());
    is_country || matches!(end.as_str(), "com" | "net" | "org" | "gov" | "edu" | "info" | "biz")
}

/// The longest text that is taken for an address.
const LONGEST: usize = 300;

/// The server that somebody expects who reads the `text` of a link.
fn host_shown_in(text: &str) -> Option<String> {
    if js::length(text) >= LONGEST {
        return None;
    }
    let text = trimmed(text);
    let without = |begin: &str| {
        let is_begin = text
            .get(..begin.len())
            .is_some_and(|own| own.eq_ignore_ascii_case(begin));
        is_begin.then(|| text.get(begin.len()..)).flatten()
    };
    let who = text
        .find(['@', '/'])
        .filter(|at| *at > 0 && text.get(*at..).is_some_and(|rest| rest.starts_with('@')));
    let who = who.filter(|at| !text.get(..*at).is_some_and(|name| name.contains(is_space)));
    let behind = [
        without("https://"),
        without("http://"),
        without("www."),
        who.and_then(|at| text.get(at + 1..)),
    ];
    let with_begin = behind.into_iter().flatten().find_map(host_at_start);
    let host = match with_begin {
        Some(host) => host,
        None => host_at_start(text).filter(|host| ends_a_host(host))?,
    };
    // This writes it as a browser does, and so as the address of the link has it.
    Url::parse(&format!("https://{host}")).map(|url| url.host)
}

/// The name of a server at the start of a text that has no blanks, and nothing before its path, its port or its question.
fn host_at_start(text: &str) -> Option<&str> {
    let end = text
        .find(|sign| is_space(sign) || matches!(sign, '/' | ':' | '?' | '#' | '@'))
        .unwrap_or(text.len());
    let (host, rest) = text.split_at(end);
    let is_whole = rest.is_empty() || (rest.starts_with(['/', ':', '?', '#']) && !rest.contains(is_space));
    let mut dots = host.match_indices('.').map(|(at, _)| at);
    (is_whole && dots.any(|at| at > 0 && at + 1 < host.len())).then_some(host)
}
