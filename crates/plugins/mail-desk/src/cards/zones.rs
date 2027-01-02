//! The time zones of a calendar: by the names that the world has for them, by the rules in the file, or by Windows' names.

use super::components::Component;
use super::days::{DAY, DayTime, day_time_in, moment_by};
use super::rules::{Rule, Weekday, nth_weekday, rule_in};
use super::windows_zones::named_by_windows;
use super::world;
use glint_num::{nearest_f64, saturating_i64};
use glint_plugin::letters::trimmed;
use std::collections::HashMap;
use std::rc::Rc;

/// What says when a clock somewhere shows something.
#[derive(Debug)]
pub enum Zone {
    /// A zone of the world.
    Known(world::Zone),
    /// One that is always so many milliseconds ahead of UTC.
    Ahead(f64),
    /// One that the file has rules for.
    OfFile(Vec<Change>),
}

impl Zone {
    /// The moment at which a clock in the zone shows what a `clock` in UTC shows then.
    #[must_use]
    pub fn moment(&self, clock: f64) -> f64 {
        match self {
            Self::Known(zone) => moment_by(clock, |moment| zone.ahead_at(moment)),
            Self::Ahead(ahead) => clock - ahead,
            Self::OfFile(changes) => clock - ahead_by(changes, clock),
        }
    }

    fn named(name: &str) -> Option<Self> {
        ahead_in(name)
            .map(Self::Ahead)
            .or_else(|| world::Zone::named(name).map(Self::Known))
    }
}

/// By how much "+01:30" is ahead of UTC, in milliseconds.
fn ahead_in(name: &str) -> Option<f64> {
    let sign = match name.chars().next()? {
        '+' => 1.0,
        '-' => -1.0,
        _ => return None,
    };
    let rest = name.get(1..)?;
    let number = |digits: &str, most: i32| {
        let is_number = digits.len() == 2 && digits.bytes().all(|digit| digit.is_ascii_digit());
        digits.parse::<i32>().ok().filter(|number| is_number && *number <= most)
    };
    let hours = number(rest.get(..2)?, 23)?;
    let rest = rest.get(2..)?;
    let minutes = if rest.is_empty() {
        0
    } else {
        number(rest.strip_prefix(':').unwrap_or(rest), 59)?
    };
    Some(sign * f64::from(hours * 60 + minutes) * 60_000.0)
}

/// Finds a zone by its name in a calendar with zones of its own. Each is looked for once, as that takes longer than all else
/// about an event.
#[derive(Default)]
pub struct Zones {
    own: HashMap<String, Rc<Zone>>,
    found: HashMap<String, Option<Rc<Zone>>>,
}

impl Zones {
    /// Puts a zone there that the file has.
    pub fn add(&mut self, name: String, zone: Zone) {
        self.own.insert(name, Rc::new(zone));
    }

    /// The zone with this name, or nothing for one that nobody knows.
    pub fn find(&mut self, name: &str) -> Option<Rc<Zone>> {
        if let Some(found) = self.found.get(name) {
            return found.clone();
        }
        // Some programs write a path before it: "/mozilla.org/20050126_1/Europe/Berlin".
        let end = |count: usize| {
            let begin = name.rmatch_indices('/').nth(count - 1).map(|(at, _)| at + 1);
            begin.and_then(|begin| name.get(begin..)).unwrap_or(name)
        };
        let known = || [name, end(2), end(3)].into_iter().find_map(Zone::named).map(Rc::new);
        let in_windows = || named_by_windows(name).and_then(Zone::named).map(Rc::new);
        let zone = known().or_else(|| self.own.get(name).cloned()).or_else(in_windows);
        self.found.insert(name.to_owned(), zone.clone());
        zone
    }
}

/// When the clocks of a zone are changed.
#[derive(Debug, Clone)]
pub struct Change {
    /// What they show at the first time.
    first: f64,
    /// The day of each year on which that comes again, if a rule goes on from there.
    yearly: Option<Yearly>,
    /// How far they are ahead of UTC from then on, in milliseconds.
    ahead: f64,
}

/// A day that comes each year, as "the first Sunday in April".
#[derive(Debug, Clone)]
struct Yearly {
    month: i64,
    weekday: Weekday,
    /// The time of the day.
    time: f64,
    /// The last year, if there is one. From then on it is always that day.
    last: Option<i64>,
}

impl Yearly {
    fn day_in(&self, year: i64) -> f64 {
        nth_weekday(year, self.month, self.weekday) + self.time
    }

    fn in_year(&self, year: i64) -> f64 {
        self.day_in(self.last.map_or(year, |last| year.min(last)))
    }
}

/// By how much the clocks are ahead of UTC that show this.
fn ahead_by(changes: &[Change], clock: f64) -> f64 {
    let year = DayTime::of(clock).and_then(|shown| shown.year).unwrap_or(1970);
    let mut last = (f64::NEG_INFINITY, changes.first().map_or(0.0, |change| change.ahead));
    for Change { first, yearly, ahead } in changes {
        let times = yearly
            .as_ref()
            .map(|yearly| [yearly.in_year(year - 1), yearly.in_year(year)]);
        for time in std::iter::once(*first).chain(times.into_iter().flatten()) {
            if time >= *first && time <= clock && time > last.0 {
                last = (time, *ahead);
            }
        }
    }
    last.1
}

/// A zone by its rules in the file. For those that somebody made in Outlook there is nothing else.
#[must_use]
pub fn zone_from(component: &Component) -> Option<Zone> {
    let changes: Vec<Change> = component.components.iter().flat_map(changes_in).collect();
    (!changes.is_empty()).then_some(Zone::OfFile(changes))
}

fn changes_in(component: &Component) -> Vec<Change> {
    let Some(ahead) = offset_in(component.value_of("TZOFFSETTO")) else {
        return Vec::new();
    };
    let Some(begin) = day_time_in(component.value_of("DTSTART")) else {
        return Vec::new();
    };
    let yearly = rule_in(component.value_of("RRULE")).and_then(|rule| yearly_by(&rule, &begin));
    let others = component
        .value_of("RDATE")
        .split(',')
        .filter_map(day_time_in)
        .map(|shown| Change {
            first: shown.clock(),
            yearly: None,
            ahead,
        });
    let first = Change {
        first: begin.clock(),
        yearly,
        ahead,
    };
    std::iter::once(first).chain(others).collect()
}

/// By how much "+0130" or "-08:00" is ahead of UTC, in milliseconds. More can stand behind it.
fn offset_in(value: &str) -> Option<f64> {
    let value = trimmed(value);
    let rest = value.get(1..)?;
    let colon = usize::from(rest.get(2..).is_some_and(|rest| rest.starts_with(':')));
    let whole = format!(
        "{}{}{}",
        value.get(..1)?,
        rest.get(..2)?,
        rest.get(2 + colon..4 + colon)?
    );
    let minutes: i32 = whole.get(3..)?.parse().ok()?;
    let hours: i32 = whole.get(1..3)?.parse().ok()?;
    let is_number = whole.bytes().skip(1).all(|digit| digit.is_ascii_digit());
    let sign = match whole.bytes().next()? {
        b'+' => 1.0,
        b'-' => -1.0,
        _ => return None,
    };
    is_number.then(|| sign * f64::from(hours * 60 + minutes) * 60_000.0)
}

/// When the clocks are changed by a rule like "the first Sunday in April", at the time of day at which it began.
fn yearly_by(rule: &Rule, begin: &DayTime) -> Option<Yearly> {
    let mut yearly = Yearly {
        month: saturating_i64(*rule.months.first()?),
        weekday: *rule.weekdays.first()?,
        time: begin.time.unwrap_or(0.0),
        last: None,
    };
    let year_of = |clock: f64| DayTime::of(clock).and_then(|shown| shown.year).unwrap_or(1970);
    if let Some(until) = &rule.until {
        // It is in UTC, and that is less than a day away from what the clocks show there.
        let end = until.clock() + DAY;
        let year = year_of(end);
        yearly.last = Some(if yearly.day_in(year) <= end { year } else { year - 1 });
    } else if let Some(count) = rule.count {
        yearly.last = Some(saturating_i64(nearest_f64(year_of(begin.clock())) + count - 1.0));
    }
    Some(yearly)
}
