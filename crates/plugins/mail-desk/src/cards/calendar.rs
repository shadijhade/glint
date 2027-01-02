//! Reads calendars (iCalendar, RFC 5545): events, tasks and notes, with their times as the person's clock shows them.

use super::components::{Component, components_in};
use super::days::{DAY, day_time_in, own_moment};
use super::lines::{Line, parts_of, unescaped};
use super::rules::{Rule, rule_in};
use super::zones::{Zones, zone_from};
use crate::bytes::Shared;
use crate::bytes::names::visible;
use crate::mail::people::Person;
use glint_num::nearest_f64;
use glint_plugin::letters::trimmed;
use glint_plugin::say;
use std::cell::RefCell;

/// A time in a calendar.
#[derive(Debug, Clone, PartialEq)]
pub struct Moment {
    /// When it is, in milliseconds since 1970. A whole day begins when it does for the person.
    pub time: f64,
    /// What a clock shows then where the event is: the moment at which one in UTC shows that.
    pub clock: f64,
    /// Whether it is a whole day.
    pub is_day: bool,
    /// The name of the time zone there, if one is written.
    pub zone: String,
    /// Whether that zone is known. If it isn't, the time is the one that is written there.
    pub is_sure: bool,
}

/// Somebody who is asked to come, and what they said to that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guest {
    /// Who it is.
    pub person: Person,
    /// "Comes".
    pub answer: String,
}

/// What an entry of a calendar is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Something that takes place.
    Event,
    /// Something to do.
    Task,
    /// Something that somebody noted.
    Note,
}

impl Kind {
    fn of(name: &str) -> Option<Self> {
        match name {
            "VEVENT" => Some(Self::Event),
            "VTODO" => Some(Self::Task),
            "VJOURNAL" => Some(Self::Note),
            _ => None,
        }
    }

    /// What it is called.
    #[must_use]
    pub fn name(self) -> String {
        match self {
            Self::Event => say!("Event"),
            Self::Task => say!("Task"),
            Self::Note => say!("Note"),
        }
    }
}

/// An entry of a calendar.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    /// What it is.
    pub kind: Kind,
    /// What it is called.
    pub title: String,
    /// Where it is.
    pub place: String,
    /// What it says. Some programs write HTML there.
    pub text: String,
    /// The pages that belong to it, and what is attached to it.
    pub links: Vec<String>,
    /// When it begins.
    pub begin: Option<Moment>,
    /// Where it ends, or when a task is due. A whole day that it ends with isn't a part of it any more.
    pub end: Option<Moment>,
    /// How it comes again.
    pub rule: Option<Rule>,
    /// The times that the rule has too many.
    pub without: Vec<Moment>,
    /// Those that it hasn't.
    pub also: Vec<Moment>,
    /// The time at which it would be by the rule, if it is one of many and was changed.
    pub instead_of: Option<Moment>,
    /// Who has asked the others.
    pub organizer: Option<Person>,
    /// Who was asked.
    pub guests: Vec<Guest>,
    /// Whether it takes place, if that isn't as planned.
    pub status: String,
    /// What it was filed under.
    pub groups: String,
}

/// A calendar.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Calendar {
    /// What it is called.
    pub name: String,
    /// What it is for, if it came by mail: "REQUEST", "CANCEL" or "REPLY".
    pub method: String,
    /// The last ones first.
    pub events: Vec<Event>,
}

const WHOLES: [&str; 4] = ["VEVENT", "VTODO", "VJOURNAL", "VTIMEZONE"];

/// The calendar in a file.
#[must_use]
pub fn calendar_in(bytes: &Shared) -> Calendar {
    let mut calendar = Calendar::default();
    let mut zones = Zones::default();
    // They can stand behind the events that need them, so they are read before those.
    components_in(bytes, &WHOLES, &mut |component| {
        let text_of = |name: &str| text_of(&component, name);
        if component.name == "VTIMEZONE"
            && let Some(zone) = zone_from(&component)
        {
            zones.add(text_of("TZID"), zone);
        }
        if calendar.name.is_empty() {
            let own = text_of("X-WR-CALNAME");
            calendar.name = if own.is_empty() { text_of("NAME") } else { own };
        }
        if calendar.method.is_empty() {
            calendar.method = text_of("METHOD").to_uppercase();
        }
    });
    let zones = RefCell::new(zones);
    components_in(bytes, &WHOLES, &mut |component| {
        if let Some(kind) = Kind::of(&component.name) {
            calendar.events.push(event_from(&component, kind, &zones));
        }
    });
    // What stands without a time comes last.
    let time_of = |event: &Event| {
        event
            .begin
            .as_ref()
            .or(event.end.as_ref())
            .map_or(f64::NEG_INFINITY, |moment| moment.time)
    };
    calendar
        .events
        .sort_by(|one, other| time_of(other).total_cmp(&time_of(one)));
    calendar
}

fn text_of(component: &Component, name: &str) -> String {
    visible(&unescaped(component.value_of(name)))
}

fn event_from(component: &Component, kind: Kind, zones: &RefCell<Zones>) -> Event {
    let all = |names: &[&str]| -> Vec<&Line> {
        component
            .lines
            .iter()
            .filter(|line| names.contains(&line.name.as_str()))
            .collect()
    };
    let times = |names: &[&str]| -> Vec<Moment> {
        all(names)
            .into_iter()
            .flat_map(|line| moments_in(line, &mut zones.borrow_mut()))
            .collect()
    };
    let text_of = |name: &str| text_of(component, name);
    let begin = times(&["DTSTART"]).into_iter().next();
    let end = times(&["DTEND", "DUE"]).into_iter().next();
    let end = end.or_else(|| behind(begin.as_ref()?, &text_of("DURATION")));
    let text = all(&["DESCRIPTION", "COMMENT"])
        .first()
        .map(|line| unescaped(&line.value))
        .unwrap_or_default();
    let links = all(&["URL", "CONFERENCE", "ATTACH", "X-GOOGLE-CONFERENCE"]);
    let guests = all(&["ATTENDEE"]).into_iter().map(|line| Guest {
        person: person_in(line),
        answer: answer_in(line),
    });
    let groups = all(&["CATEGORIES"])
        .into_iter()
        .flat_map(|line| parts_of(&line.value, ','));
    Event {
        kind,
        title: text_of("SUMMARY"),
        place: text_of("LOCATION"),
        text: trimmed(&text).to_owned(),
        links: links.into_iter().map(|line| line.value.clone()).collect(),
        begin,
        end,
        rule: rule_in(component.value_of("RRULE")),
        without: times(&["EXDATE"]),
        also: times(&["RDATE"]),
        instead_of: times(&["RECURRENCE-ID"]).into_iter().next(),
        organizer: all(&["ORGANIZER"]).first().map(|line| person_in(line)),
        guests: guests.collect(),
        status: status_in(&text_of("STATUS")),
        groups: groups.map(|group| visible(&group)).collect::<Vec<_>>().join(", "),
    }
}

/// "20261224T100000", which can have more behind it: ",20261231T100000" or the end, "/PT1H".
fn moments_in(line: &Line, zones: &mut Zones) -> Vec<Moment> {
    let zone = visible(line.first("TZID").unwrap_or_default());
    let parts = line.value.split(',').filter_map(|part| {
        let shown = day_time_in(part.split('/').next()?)?;
        shown.year.filter(|year| *year != 0)?;
        let clock = shown.clock();
        let is_day = shown.time.is_none();
        let at = |time: f64, zone: &str, is_sure: bool| Moment {
            time,
            clock,
            is_day,
            zone: zone.to_owned(),
            is_sure,
        };
        if shown.is_utc {
            return Some(at(clock, "", true));
        }
        if is_day || zone.is_empty() {
            return Some(at(own_moment(clock), "", true));
        }
        Some(match zones.find(&zone) {
            Some(known) => at(known.moment(clock), &zone, true),
            None => at(own_moment(clock), &zone, false),
        })
    });
    parts.collect()
}

/// Where something ends that begins then and lasts as long as "P1DT2H30M" says.
fn behind(begin: &Moment, duration: &str) -> Option<Moment> {
    let duration = duration.to_ascii_uppercase();
    let rest = duration.strip_prefix('+').unwrap_or(&duration).strip_prefix('P')?;
    let (weeks, rest) = number_before(rest, 'W', 5);
    let (days, mut rest) = number_before(rest, 'D', 6);
    let mut seconds = 0.0;
    if let Some(time) = rest.strip_prefix('T') {
        let (hours, behind) = number_before(time, 'H', 7);
        let (minutes, behind) = number_before(behind, 'M', 8);
        let (own, behind) = number_before(behind, 'S', 9);
        seconds = (hours * 60.0 + minutes) * 60.0 + own;
        rest = behind;
    }
    let length = (weeks * 7.0 + days) * DAY + seconds * 1_000.0;
    rest.is_empty().then(|| Moment {
        time: begin.time + length,
        clock: begin.clock + length,
        ..begin.clone()
    })
}

/// The number of at most so many digits that stands at the start of a text before this `sign`, and what stands behind it. It
/// is 0 where there is none.
fn number_before(text: &str, sign: char, most: usize) -> (f64, &str) {
    let count = text.bytes().take_while(u8::is_ascii_digit).count();
    let behind = text.get(count..).and_then(|behind| behind.strip_prefix(sign));
    let digits = text.get(..count).filter(|_| (1..=most).contains(&count));
    let number = digits.and_then(|digits| digits.parse::<i64>().ok());
    number
        .zip(behind)
        .map_or((0.0, text), |(number, behind)| (nearest_f64(number), behind))
}

/// "ORGANIZER;CN=Anna Berg:mailto:anna@example.com"
fn person_in(line: &Line) -> Person {
    Person::of(line.first("CN").unwrap_or_default(), &line.value)
}

fn answer_in(line: &Line) -> String {
    match line.first("PARTSTAT").unwrap_or_default().to_uppercase().as_str() {
        "ACCEPTED" => say!("Comes"),
        "DECLINED" => say!("Doesn't come"),
        "TENTATIVE" => say!("Maybe"),
        "DELEGATED" => say!("Sends somebody else"),
        _ => String::new(),
    }
}

/// Only what somebody has to know: that it is as planned needs no word.
fn status_in(status: &str) -> String {
    match status.to_uppercase().as_str() {
        "CANCELLED" => say!("Canceled"),
        "TENTATIVE" => say!("Not sure yet"),
        "COMPLETED" => say!("Done"),
        "IN-PROCESS" => say!("Begun"),
        _ => String::new(),
    }
}
