//! People in a mail: the senders and receivers that stand in its head (RFC 5322).

use super::encoded::decoded;
use super::head::without_slashes;
use crate::bytes::names::visible;
use glint_plugin::letters::spaced;

/// Somebody with a name, an address or both. What is missing is empty.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Person {
    /// "Anna Berg".
    pub name: String,
    /// "anna@example.com".
    pub address: String,
}

/// What stands in a field up to a comma, a semicolon or a colon.
#[derive(Default)]
struct Entry {
    /// What stands outside of the brackets.
    words: String,
    /// Whether a part of that was in quotes.
    is_quoted: bool,
    /// What stands in "<" and ">".
    address: Option<String>,
    /// What stands in "(" and ")".
    comment: String,
    /// What ends it.
    end: Option<char>,
}

/// The people in a field: `Anna Berg <anna@example.com>, "Lind, Per" <per@example.com>, ben@example.com (Ben)`. A group
/// with nobody in it, as `undisclosed-recipients:;`, is there by its name.
#[must_use]
pub fn people_in(field: &str) -> Vec<Person> {
    let (mut people, mut group) = (Vec::new(), String::new());
    // Without quotes, "Berg, Anna <anna@example.com>" falls apart at the comma. The first half waits for the second one.
    let mut half = String::new();
    for entry in entries_in(field) {
        let mut name = spaced(&entry.words);
        let before = std::mem::take(&mut half);
        if !before.is_empty() {
            if entry.address.is_some() && !name.is_empty() && !entry.is_quoted {
                name = format!("{before}, {name}");
            } else {
                people.push(Person::of(&before, ""));
            }
        }
        if let Some(address) = entry.address {
            people.push(Person::of(
                if name.is_empty() { &entry.comment } else { &name },
                &address,
            ));
        } else if name.contains('@') {
            people.push(Person::of(&entry.comment, &name));
        } else if entry.end == Some(',') && !entry.is_quoted {
            half = name;
        } else if entry.end == Some(':') {
            group = name;
            continue;
        } else if !name.is_empty() || (!group.is_empty() && entry.end == Some(';')) {
            people.push(Person::of(if name.is_empty() { &group } else { &name }, ""));
        }
        group.clear();
    }
    if !half.is_empty() {
        people.push(Person::of(&half, ""));
    }
    people
}

fn entries_in(field: &str) -> Vec<Entry> {
    let (mut entries, mut entry, mut at) = (Vec::new(), Entry::default(), 0);
    while let Some(sign) = field.get(at..).and_then(|rest| rest.chars().next()) {
        let begin = at + sign.len_utf8();
        let inside = |close: char| {
            let end = end_of(field, begin, close);
            (field.get(begin..end).unwrap_or_default(), end + 1)
        };
        at = begin;
        match sign {
            '"' => {
                let (text, next) = inside('"');
                entry.words.push_str(&without_slashes(text));
                entry.is_quoted = true;
                at = next;
            }
            '(' => {
                let (text, next) = inside(')');
                text.clone_into(&mut entry.comment);
                at = next;
            }
            '<' => {
                let (text, next) = inside('>');
                entry.address = Some(text.to_owned());
                at = next;
            }
            ',' | ';' | ':' => {
                entry.end = Some(sign);
                entries.push(std::mem::take(&mut entry));
            }
            sign => entry.words.push(sign),
        }
    }
    entries.push(entry);
    entries
}

/// Where the `sign` stands that closes what began before `from`. In quotes and comments, what is behind "\" is plain.
fn end_of(field: &str, from: usize, sign: char) -> usize {
    // Only comments can stand in one another.
    let mut depth = 0_usize;
    let mut signs = field.get(from..).unwrap_or_default().char_indices();
    while let Some((at, own)) = signs.next() {
        if own == '\\' && sign != '>' {
            signs.next();
        } else if own == sign {
            if depth == 0 {
                return from + at;
            }
            depth -= 1;
        } else if own == '(' && sign == ')' {
            depth += 1;
        }
    }
    field.len()
}

impl Person {
    /// Somebody by what is written of them. Outlook has some names in quotes of its own: `"'Anna Berg'"`.
    #[must_use]
    pub fn of(name: &str, address: &str) -> Self {
        let name = visible(&decoded(name));
        let inside = name.strip_prefix('\'').and_then(|rest| rest.strip_suffix('\''));
        let inside = inside.filter(|inside| !inside.contains(['\u{2028}', '\u{2029}']));
        let (name, address) = (inside.unwrap_or(&name), visible(address));
        let is_mail_to = address
            .get(..7)
            .is_some_and(|begin| begin.eq_ignore_ascii_case("mailto:"));
        let address = if is_mail_to {
            address.get(7..).unwrap_or_default()
        } else {
            &address
        };
        Self {
            name: if name == address {
                String::new()
            } else {
                name.to_owned()
            },
            address: address.to_owned(),
        }
    }

    /// "Anna Berg <anna@example.com>", or what there is of it.
    #[must_use]
    pub fn in_full(&self) -> String {
        if self.name.is_empty() || self.address.is_empty() {
            self.in_short().to_owned()
        } else {
            format!("{} <{}>", self.name, self.address)
        }
    }

    /// The name, or the address where there is none.
    #[must_use]
    pub fn in_short(&self) -> &str {
        if self.name.is_empty() {
            &self.address
        } else {
            &self.name
        }
    }
}
