//! What the server found out that received a message: whether it comes from where it says (RFC 8601).

use super::head::{Head, parts_of};
use super::way::{above_sender, last_line_of};
use crate::text::hosts::{have_same_owner, mail_host_of};
use glint_plugin::letters::{is_space, is_word};
use glint_plugin::say;

/// What is known of where a message comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    /// The server that says it. Some leave out their name.
    pub server: String,
    /// The server that the sender's address is at.
    pub host: String,
    /// Whether the message comes from there.
    pub has_passed: bool,
}

/// What stands in one field.
struct Told {
    server: String,
    results: Vec<Answer>,
}

/// One of the three ways to find that out, as "dkim=pass header.d=example.com".
struct Answer {
    way: String,
    result: String,
    /// The server that it holds for.
    host: String,
}

const NAME: &str = "Authentication-Results";

/// What the last server on the way says of a message from the `host`, or nothing where it says neither yes nor no. A yes
/// only counts where no sender can have written it. A no counts wherever it stands, as nobody pretends that their own
/// message failed, but only together with all the rest: a server can write one result above its line and others below.
#[must_use]
pub fn check_in(head: &Head, host: &str) -> Option<Check> {
    let all: Vec<Told> = head.values_of(NAME).map(results_in).collect();
    let last = all.first().filter(|_| !host.is_empty())?;
    let verdict = |some: &[Told]| {
        // Those without a name can be from anybody.
        let same = some
            .iter()
            .enumerate()
            .filter(|(at, one)| *at == 0 || (!one.server.is_empty() && one.server == last.server));
        let results: Vec<&Answer> = same.flat_map(|(_, one)| &one.results).collect();
        verdict_of(&results, host)
    };
    let sure = all.get(..count_sure(head, last)).unwrap_or(&all);
    let has_passed = verdict(sure) == Some(true);
    (has_passed || verdict(&all) == Some(false)).then(|| Check {
        server: last.server.clone(),
        host: host.to_owned(),
        has_passed,
    })
}

impl Check {
    /// What the person is told of it.
    #[must_use]
    pub fn in_words(&self) -> String {
        let Self {
            server,
            host,
            has_passed,
        } = self;
        match (has_passed, server.is_empty()) {
            (true, false) => say!(
                "{server} confirmed that it comes from {host}",
                server = server,
                host = host
            ),
            (true, true) => say!(
                "The server that received it confirmed that it comes from {host}",
                host = host
            ),
            (false, false) => say!(
                "{server} could not confirm that it comes from {host}",
                server = server,
                host = host
            ),
            (false, true) => say!(
                "The server that received it could not confirm that it comes from {host}",
                host = host
            ),
        }
    }
}

/// How many of the fields with results no sender can have written, from the `last` one that was written on.
fn count_sure(head: &Head, last: &Told) -> usize {
    let count = above_sender(head).iter().filter(|field| field.is_called(NAME)).count();
    if count > 0 {
        return count;
    }
    usize::from(is_of_service(
        &last.server.to_ascii_lowercase(),
        &last_line_of(head).to_ascii_lowercase(),
    ))
}

/// Whether both are of a service whose results stand further down, but which writes them into each message that it receives.
/// So the first ones are its own. With other servers, nobody can tell what they wrote there from what a sender did.
fn is_of_service(server: &str, line: &str) -> bool {
    let words: Vec<&str> = line.split(is_space).filter(|word| !word.is_empty()).collect();
    // Something has to stand behind what is looked for.
    let has_more = |at: usize| words.len() > at + 1;
    let is_address = |word: &str, begins: &[&str], is: fn(char) -> bool| {
        let rest = begins.iter().find_map(|begin| word.strip_prefix(begin));
        rest.is_some_and(|rest| !rest.is_empty() && rest.chars().all(is))
    };
    let is_below = |word: &str, end: &str| word.strip_suffix(end).is_some_and(|begin| !begin.is_empty());
    // Its last server has no name, and doesn't say from whom it has a message: "by 2002:a05:6a10:1:b0:1:2:3 with SMTP".
    if server == "mx.google.com" {
        let is_own = |word: &str| {
            is_address(word, &["10.", "2002:a"], |sign| {
                sign.is_ascii_hexdigit() || matches!(sign, '.' | ':')
            })
        };
        return matches!(words.as_slice(), ["by", address, ..] if is_own(address) && has_more(1));
    }
    // Microsoft leaves out its name in the results.
    if server.is_empty() {
        let is_own = |word: &str| {
            let owners = ["outlook", "office365", "exchangelabs"];
            let mut ends = owners
                .iter()
                .flat_map(|owner| ["com", "cn", "us"].map(|land| format!(".{owner}.{land}")));
            ends.any(|end| is_below(word, &end))
        };
        let mut pairs = words.windows(2).enumerate();
        return pairs.any(|(at, pair)| at > 0 && matches!(pair, ["by", name] if is_own(name)) && has_more(at + 1));
    }
    // "from 10.1.2.3 by atlas116.free.mail.bf1.yahoo.com pod-id NONE with HTTPS". AOL and others are there as well.
    let is_inside = |word: &str| is_address(word, &["10.", "127."], |sign| sign.is_ascii_digit() || sign == '.');
    server.ends_with(".yahoo.com")
        && matches!(words.as_slice(), ["from", address, "by", name, ..] if is_inside(address) && is_below(name, ".yahoo.com"))
        && has_more(3)
}

fn results_in(field: &str) -> Told {
    let plain = without_comments(field);
    let mut parts = parts_of(&plain).into_iter().peekable();
    let server = parts
        .peek()
        .and_then(|first| first.split(is_space).next())
        .unwrap_or_default()
        .to_owned();
    // Microsoft begins with the first result.
    let is_nameless = server.contains('=');
    if !is_nameless {
        parts.next();
    }
    let mut results: Vec<Answer> = if is_odd(&without_quotes(field)) {
        Vec::new()
    } else {
        parts.filter_map(answer_in).collect()
    };
    // No name can hide this.
    if has_failed(field) {
        results.push(Answer {
            way: "dmarc".to_owned(),
            result: "fail".to_owned(),
            host: String::new(),
        });
    }
    Told {
        server: if is_nameless { String::new() } else { server },
        results,
    }
}

/// A field without what servers put in quotes: a sum, a reason, or what stands before the "@" of an address.
fn without_quotes(field: &str) -> String {
    let (mut plain, mut at) = (String::with_capacity(field.len()), 0);
    while let Some(rest) = field.get(at..).filter(|rest| !rest.is_empty()) {
        let quote = quoted(rest, |sign| !is_space(sign));
        let quote = quote.filter(|length| {
            let next = rest.get(*length..).and_then(|rest| rest.chars().next());
            next.is_none_or(|next| is_space(next) || matches!(next, ';' | '@'))
        });
        let skipped = quote.or_else(|| {
            let is_start = !field.get(..at)?.ends_with(is_word);
            let reason = rest
                .get(..6)
                .filter(|word| is_start && word.eq_ignore_ascii_case("reason"))?;
            let value = rest
                .get(reason.len()..)?
                .trim_start_matches(is_space)
                .strip_prefix('=')?
                .trim_start_matches(is_space);
            Some(rest.len() - value.len() + quoted(value, |_| true)?)
        });
        if let Some(length) = skipped {
            at += length;
        } else if let Some(sign) = rest.chars().next() {
            plain.push(sign);
            at += sign.len_utf8();
        }
    }
    plain
}

/// How long the quote is with which a text begins, if it has only such signs in it and no "\".
fn quoted(text: &str, is: impl Fn(char) -> bool) -> Option<usize> {
    let inside = text.strip_prefix('"')?;
    let end = inside.find(|sign| matches!(sign, '"' | '\\') || !is(sign))?;
    inside.get(end..)?.starts_with('"').then_some(end + 2)
}

/// Whether there are other quotes, or a bracket in a name or in brackets. Somebody who has a server or a key of their own can
/// give it a name with these signs, as "example.com(.evil.example.org", and then nobody can tell what stands behind them.
fn is_odd(text: &str) -> bool {
    let mut is_open = false;
    text.char_indices().any(|(at, sign)| match sign {
        '"' | '\\' => true,
        '(' => {
            let was_open = std::mem::replace(&mut is_open, true);
            was_open || !text.get(..at).is_some_and(can_be_before_comment)
        }
        ')' => {
            is_open = false;
            false
        }
        _ => false,
    })
}

/// Whether a comment can begin behind this: after a blank, or after a result.
fn can_be_before_comment(before: &str) -> bool {
    let is_end = |text: &str| text.is_empty() || text.ends_with(|sign| is_space(sign) || sign == ';');
    let without_word = |text: &str| {
        let rest = text.trim_end_matches(is_word);
        (rest.len() < text.len()).then_some(rest.len())
    };
    let way = without_word(before)
        .and_then(|at| before.get(..at))
        .and_then(|rest| rest.strip_suffix('='));
    let begin = way.and_then(|way| way.get(..without_word(way)?));
    is_end(before) || begin.is_some_and(is_end)
}

/// Whether a field says somewhere that the sum of it all failed.
fn has_failed(field: &str) -> bool {
    field.split(';').any(|part| {
        let value = |text: &str, begin: &str| {
            let text = text.trim_start_matches(is_space).to_ascii_lowercase();
            text.strip_prefix(begin).map(str::to_owned)
        };
        let result = value(part, "dmarc")
            .and_then(|rest| value(&rest, "="))
            .and_then(|rest| value(&rest, "fail"));
        result.is_some_and(|rest| !rest.starts_with(is_word))
    })
}

fn answer_in(text: &str) -> Option<Answer> {
    let (way, rest) = text.split_once('=')?;
    let way = way.trim_end_matches(is_space).to_ascii_lowercase();
    if !matches!(way.as_str(), "spf" | "dkim" | "dmarc") {
        return None;
    }
    let rest = rest.trim_start_matches(is_space);
    let end = rest.find(|sign| !is_word(sign)).unwrap_or(rest.len());
    let result = rest.get(..end).filter(|result| !result.is_empty())?;
    let address = holds_for(text).unwrap_or_default();
    // The quotes can be around all of it, or only around what stands before the "@".
    let host = mail_host_of(address.strip_suffix('"').unwrap_or(address));
    Some(Answer {
        way,
        result: result.to_ascii_lowercase(),
        host: host.strip_prefix('"').map_or_else(|| host.clone(), str::to_owned),
    })
}

/// Whom a result holds for. All else that stands in quotes is passed over, as a sender can have made it up.
fn holds_for(text: &str) -> Option<&str> {
    let mut at = 0;
    while let Some(rest) = text.get(at..).filter(|rest| !rest.is_empty()) {
        let sign = rest.chars().next()?;
        if sign == '"' {
            at += end_of_quote(rest).unwrap_or(rest.len());
            continue;
        }
        at += sign.len_utf8();
        if !is_space(sign) {
            continue;
        }
        let behind = text.get(at..)?;
        let value = ["header.from", "header.d", "header.i", "smtp.mailfrom"]
            .iter()
            .find_map(|name| {
                let own = behind.get(..name.len()).filter(|own| own.eq_ignore_ascii_case(name))?;
                let rest = behind
                    .get(own.len()..)?
                    .trim_start_matches(is_space)
                    .strip_prefix('=')?;
                let value = rest.trim_start_matches(is_space);
                value.get(..end_of_value(value)).filter(|value| !value.is_empty())
            });
        if value.is_some() {
            return value;
        }
    }
    None
}

/// Where the quote ends with which a text begins, if it does. A "\" is before a sign that means itself.
fn end_of_quote(text: &str) -> Option<usize> {
    let mut signs = text.char_indices().skip(1);
    while let Some((at, sign)) = signs.next() {
        match sign {
            '\\' => {
                signs.next();
            }
            '"' => return Some(at + 1),
            _ => {}
        }
    }
    None
}

/// Where a value ends that has quotes in it or not.
fn end_of_value(text: &str) -> usize {
    let mut at = 0;
    while let Some(rest) = text.get(at..)
        && let Some(sign) = rest.chars().next()
    {
        let length = match sign {
            '"' => end_of_quote(rest),
            sign if is_space(sign) => None,
            sign => Some(sign.len_utf8()),
        };
        let Some(length) = length else { break };
        at += length;
    }
    at
}

/// Without what stands in brackets. A sender's address can be there too, with brackets of its own in quotes.
fn without_comments(field: &str) -> String {
    let (mut plain, mut depth, mut at) = (String::with_capacity(field.len()), 0_usize, 0);
    while let Some(rest) = field.get(at..)
        && let Some(sign) = rest.chars().next()
    {
        let next = || rest.chars().nth(1).map_or(0, char::len_utf8);
        let length = match sign {
            '"' => end_of_quote(rest).unwrap_or(1),
            '\\' => 1 + next(),
            sign => sign.len_utf8(),
        };
        match sign {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => plain.push_str(rest.get(..length).unwrap_or_default()),
            _ => {}
        }
        at += length;
    }
    plain
}

/// DMARC sums up the other two. Where it isn't used, one of them has to have passed for the sender's own server.
fn verdict_of(results: &[&Answer], host: &str) -> Option<bool> {
    let is_sum = |one: &&&Answer| one.way == "dmarc";
    if results.iter().filter(is_sum).any(|one| one.result == "fail") {
        return Some(false);
    }
    // Some servers leave out whom it holds for.
    let is_own = |one: &Answer| have_same_owner(&one.host, host);
    if results
        .iter()
        .filter(is_sum)
        .any(|one| one.result == "pass" && (one.host.is_empty() || is_own(one)))
    {
        return Some(true);
    }
    let own: Vec<&str> = results
        .iter()
        .filter(|one| is_own(one))
        .map(|one| one.result.as_str())
        .collect();
    if own.contains(&"pass") {
        return Some(true);
    }
    own.iter()
        .any(|result| matches!(*result, "fail" | "softfail"))
        .then_some(false)
}
