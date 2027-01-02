//! The order in which somebody looks through a calendar: what comes next, what repeats, and then what is over.

use super::calendar::Event;
use super::days::DAY;
use super::rules::Rule;
use glint_plugin::say;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Next,
    Again,
    Past,
    Undated,
}

/// The `events` by their numbers, each with the title of the part that it is in. Of those to come the next one stands first.
/// The others are as the calendar has them, the last ones first.
#[must_use]
pub fn in_parts(events: &[Event], now: f64) -> Vec<(usize, String)> {
    let parts: Vec<Part> = events.iter().map(|event| part_of(event, now)).collect();
    let of = |part: Part| {
        parts
            .iter()
            .enumerate()
            .filter(move |(_, own)| **own == part)
            .map(|(number, _)| number)
    };
    let titled = |numbers: Vec<usize>, title: String| numbers.into_iter().map(move |number| (number, title.clone()));
    titled(of(Part::Next).rev().collect(), say!("To come"))
        .chain(titled(of(Part::Again).collect(), say!("Repeating")))
        .chain(titled(of(Part::Past).collect(), say!("Past")))
        .chain(titled(of(Part::Undated).collect(), say!("Without a date")))
        .collect()
}

fn part_of(event: &Event, now: f64) -> Part {
    let begin = event
        .begin
        .as_ref()
        .map(|begin| begin.time + if begin.is_day { DAY } else { 0.0 });
    let Some(over) = event.end.as_ref().map(|end| end.time).or(begin) else {
        return Part::Undated;
    };
    if over > now {
        Part::Next
    } else if event.rule.as_ref().is_some_and(|rule| last_over(rule, over) > now) {
        Part::Again
    } else {
        Part::Past
    }
}

/// When all is over at the latest that a rule has, if the first of it is over then.
fn last_over(rule: &Rule, first: f64) -> f64 {
    // How many days there are at most from one time to the next. Whatever else there is comes each day, or more often.
    let apart = match rule.each.as_str() {
        "WEEKLY" => 7.0,
        "MONTHLY" => 31.0,
        "YEARLY" => 366.0,
        _ => 1.0,
    };
    match (&rule.until, rule.count) {
        (Some(until), _) => until.clock() + DAY,
        (None, Some(count)) => first + count * rule.interval * apart * DAY,
        (None, None) => f64::INFINITY,
    }
}
