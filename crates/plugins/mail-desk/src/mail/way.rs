//! The way that a message came (RFC 5321, section 4.4). Each server on it puts its own fields above all that is there
//! already, and says in one of them from where it has the message.

use super::head::{Field, Head};
use glint_plugin::letters::is_space;

const RECEIVED: &str = "Received";

/// What the servers of the person who got the message have written: all that stands above the line with which the first
/// of them took it in. Whatever is further down, the sender could have written.
#[must_use]
pub fn above_sender(head: &Head) -> &[Field] {
    let is_border = |field: &Field| field.is_called(RECEIVED) && !was_in_house(&field.value);
    let border = head.fields.iter().position(is_border);
    head.fields
        .get(..border.unwrap_or(head.fields.len()))
        .unwrap_or_default()
}

/// Whether a server had the message from another one of the house. Only LMTP says that for sure, as it is for the last
/// step, to the mailbox. What comes from the same machine can be from any program there, and behind some routers all
/// that is from outside seems to come from within.
fn was_in_house(line: &str) -> bool {
    let server = server_in(line);
    let mut rest = server.trim_start_matches(|sign| !is_space(sign));
    if rest.len() == server.len() {
        return false;
    }
    // Behind the name of the server there can be more about it, in brackets.
    while let Some(inside) = behind_blank(rest).and_then(|rest| rest.strip_prefix('(')) {
        let Some(end) = inside
            .find(['(', ')'])
            .filter(|end| inside.get(*end..).is_some_and(|rest| rest.starts_with(')')))
        else {
            return false;
        };
        rest = inside.get(end + 1..).unwrap_or_default();
    }
    let with = behind_blank(rest)
        .and_then(|rest| behind_word(rest, "with"))
        .and_then(behind_blank);
    with.is_some_and(|rest| behind_word(rest, "lmtp").is_some())
}

/// What stands behind the blanks with which a text begins, if it does.
fn behind_blank(text: &str) -> Option<&str> {
    let rest = text.trim_start_matches(is_space);
    (rest.len() < text.len()).then_some(rest)
}

/// What stands behind a word with which a text begins, whatever its capitals are.
fn behind_word<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let own = text.get(..word.len())?;
    own.eq_ignore_ascii_case(word).then(|| text.get(word.len()..)).flatten()
}

/// The line of the last server on the way, or nothing where a sender can have put the name of another one into it.
#[must_use]
pub fn last_line_of(head: &Head) -> &str {
    let line = head.value_of(RECEIVED).unwrap_or_default();
    if server_in(line).is_empty() { "" } else { line }
}

/// What the server that wrote a line says of itself there, behind "by". It is nothing where there is more than one "by":
/// the names and addresses that a sender chooses can have spaces.
fn server_in(line: &str) -> &str {
    let mut servers = Vec::new();
    let mut at = 0;
    // A "by" has blanks around it, or stands at the start.
    while let Some(rest) = line.get(at..) {
        let own = (at == 0).then_some(rest);
        let found = own
            .and_then(|rest| behind_word(rest, "by").and_then(behind_blank))
            .or_else(|| {
                let blanks = rest.char_indices().filter(|(_, sign)| is_space(*sign));
                blanks.into_iter().find_map(|(blank, sign)| {
                    let behind = rest.get(blank + sign.len_utf8()..)?;
                    behind_word(behind, "by").and_then(behind_blank)
                })
            });
        let Some(server) = found else { break };
        servers.push(server);
        at = line.len() - server.len();
        if at == 0 {
            break;
        }
    }
    match servers.as_slice() {
        [server] => server,
        _ => "",
    }
}
