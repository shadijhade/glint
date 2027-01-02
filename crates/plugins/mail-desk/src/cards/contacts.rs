//! Reads contacts: vCard in its versions 2.1, 3.0 and 4.0 (RFC 6350).

use super::components::{Component, components_in};
use super::days::{day_of_year, day_time_in};
use super::kinds::Kind;
use super::lines::{Line, lines_in, parts_of, unescaped};
use crate::bytes::Shared;
use crate::bytes::encodings::{from_base64, from_data_address};
use crate::bytes::names::visible;
use glint_plugin::letters::{is_word, trimmed};
use glint_plugin::say;

/// Somebody in an address book.
#[derive(Debug, Clone)]
pub struct Contact {
    /// What they are called, or what else there is to call them.
    pub name: String,
    /// Their first name.
    pub first: String,
    /// Their last name.
    pub last: String,
    /// What is known of them.
    pub facts: Vec<Fact>,
    /// What somebody noted about them.
    pub note: String,
    /// The contact as it stands in the file.
    pub bytes: Shared,
}

/// Something that is known of a contact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fact {
    /// What it is.
    pub kind: Kind,
    /// What the person called it, if that isn't one of the usual names.
    pub label: String,
    /// A day is written as "1985-04-12". One without a year is in words.
    pub value: String,
}

/// The contacts in a file.
#[must_use]
pub fn contacts_in(bytes: &Shared) -> Vec<Contact> {
    let mut contacts = Vec::new();
    components_in(bytes, &["VCARD"], &mut |component| {
        if component.name == "VCARD" {
            contacts.push(Contact::from(component));
        }
    });
    contacts
}

impl From<Component> for Contact {
    fn from(component: Component) -> Self {
        let mut names = parts_of(component.value_of("N"), ';')
            .into_iter()
            .map(|part| visible(&part));
        let mut next = || names.next().unwrap_or_default();
        let (last, first, middle, before, behind) = (next(), next(), next(), next(), next());
        let labels = labels_in(&component.lines);
        let mut facts: Vec<Fact> = Vec::new();
        for line in &component.lines {
            // The last one of two with the same group counts.
            let label = labels
                .iter()
                .rev()
                .find(|(group, _)| *group == line.group)
                .map_or("", |(_, label)| label);
            let own = facts_in(line).into_iter().filter(|(_, value)| !value.is_empty());
            facts.extend(own.map(|(kind, value)| Fact {
                kind,
                label: label.to_owned(),
                value,
            }));
        }
        facts.sort_by_key(|fact| fact.kind);
        let of = |is: fn(Kind) -> bool| facts.iter().find(|fact| is(fact.kind)).map(|fact| fact.value.clone());
        let in_order = [&before, &first, &middle, &last, &behind]
            .into_iter()
            .filter(|name| !name.is_empty());
        let names = [
            Some(visible(&unescaped(component.value_of("FN")))),
            Some(in_order.map(String::as_str).collect::<Vec<_>>().join(" ")),
            of(|kind| kind == Kind::Company),
            of(Kind::is_mail),
            of(Kind::is_phone),
        ];
        let name = names.into_iter().flatten().find(|name| !name.is_empty());
        let notes = component.lines.iter().filter(|line| line.name == "NOTE");
        let notes = notes.map(|line| trimmed(&unescaped(&line.value)).to_owned());
        Self {
            name: name.unwrap_or_else(|| say!("No name")),
            first,
            last,
            note: notes.collect::<Vec<_>>().join("\n\n"),
            facts,
            bytes: component.bytes,
        }
    }
}

/// What the person called things, by their groups: "Kiosk" for "item1.TEL" where there is "item1.X-ABLABEL:Kiosk".
fn labels_in(lines: &[Line]) -> Vec<(&str, String)> {
    // Apple writes the usual names in such signs, and the line itself says the same.
    let is_own = |line: &&Line| !line.group.is_empty() && line.name == "X-ABLABEL" && !line.value.starts_with("_$!<");
    let own = lines.iter().filter(is_own);
    own.map(|line| (line.group.as_str(), visible(&unescaped(&line.value))))
        .collect()
}

fn facts_in(line: &Line) -> Vec<(Kind, String)> {
    let Line { name, value, .. } = line;
    let text = || visible(&unescaped(value));
    let listed = |sign: char| {
        parts_of(value, sign)
            .iter()
            .map(|part| visible(part))
            .collect::<Vec<_>>()
    };
    let fact = match name.as_str() {
        "IMPP" | "X-AIM" | "X-ICQ" | "X-JABBER" | "X-MSN" | "X-QQ" | "X-SKYPE" | "X-SKYPE-USERNAME" | "X-YAHOO" => {
            (Kind::Chat, text())
        }
        "TEL" => {
            let number = text();
            let is_link = number.get(..4).is_some_and(|begin| begin.eq_ignore_ascii_case("tel:"));
            (
                phone_of(line),
                number.get(if is_link { 4 } else { 0 }..).unwrap_or_default().to_owned(),
            )
        }
        "EMAIL" => (by_place(line, Kind::WorkMail, Kind::HomeMail, Kind::Mail), text()),
        "ADR" => (
            by_place(line, Kind::WorkAddress, Kind::HomeAddress, Kind::Address),
            address_in(listed(';')),
        ),
        "ORG" => {
            let mut parts = listed(';').into_iter();
            let company = parts.next().unwrap_or_default();
            let departments = parts.filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ");
            return vec![(Kind::Company, company), (Kind::Department, departments)];
        }
        "TITLE" => (Kind::Job, text()),
        "BDAY" => (Kind::Birthday, day_in(value)),
        "ANNIVERSARY" | "X-ANNIVERSARY" => (Kind::Anniversary, day_in(value)),
        "URL" | "X-SOCIALPROFILE" => (Kind::Website, text()),
        "NICKNAME" => (Kind::Nickname, text()),
        "CATEGORIES" => (Kind::Groups, listed(',').join(", ")),
        _ => return Vec::new(),
    };
    vec![fact]
}

/// Whether a line says this of its value, as "work" in "TEL;TYPE=WORK,VOICE" and in `TEL;TYPE="voice,work"`.
fn is_of_type(line: &Line, word: &str) -> bool {
    line.all("TYPE")
        .iter()
        .any(|types| types.to_lowercase().split(',').any(|own| own == word))
}

/// Which of the kinds it is: the one for work, the one for at home, or the one where that isn't said.
fn by_place(line: &Line, work: Kind, home: Kind, other: Kind) -> Kind {
    if is_of_type(line, "work") {
        work
    } else if is_of_type(line, "home") {
        home
    } else {
        other
    }
}

fn phone_of(line: &Line) -> Kind {
    if is_of_type(line, "fax") {
        Kind::Fax
    } else if is_of_type(line, "cell") || is_of_type(line, "iphone") {
        Kind::Mobile
    } else {
        by_place(line, Kind::WorkPhone, Kind::HomePhone, Kind::Phone)
    }
}

/// The parts of an address in the order in which most countries write them.
fn address_in(parts: Vec<String>) -> String {
    let mut parts = parts.into_iter();
    let mut next = || parts.next().unwrap_or_default();
    let (post_box, more, street, town, region, code, country) =
        (next(), next(), next(), next(), next(), next(), next());
    let given = |parts: &[String], between: &str| {
        let parts = parts.iter().filter(|part| !part.is_empty()).map(String::as_str);
        parts.collect::<Vec<_>>().join(between)
    };
    let town = given(&[code, town], " ");
    given(&[street, more, post_box, town, region, country], ", ")
}

fn day_in(value: &str) -> String {
    /// Some address books know no date without a year. Apple writes this one there.
    const NO_YEAR: i64 = 1_604;
    let Some(shown) = day_time_in(value) else {
        return visible(&unescaped(value));
    };
    match shown.year.filter(|year| !matches!(*year, 0 | NO_YEAR)) {
        Some(year) => format!("{year:02}-{:02}-{:02}", shown.month, shown.day),
        None => day_of_year(&shown),
    }
}

/// The picture in a contact. One that is somewhere on the web isn't fetched.
#[must_use]
pub fn picture_in(contact: &Contact) -> Option<Vec<u8>> {
    lines_in(&contact.bytes)
        .filter(|line| matches!(line.name.as_str(), "PHOTO" | "LOGO"))
        .find_map(|line| {
            let value = &line.value;
            let scheme = value
                .find(|sign| !is_word(sign))
                .filter(|at| *at > 0 && value.get(*at..).is_some_and(|rest| rest.starts_with(':')));
            match scheme.and_then(|at| value.get(..at)) {
                Some(scheme) if scheme.eq_ignore_ascii_case("data") => Some(from_data_address(value)),
                Some(_) => None,
                None => Some(from_base64(value.as_bytes())),
            }
        })
}
