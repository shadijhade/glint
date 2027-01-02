//! Writes the times of events as the person reads them.

use crate::cards::calendar::{Event, Moment};
use crate::cards::days::{BEFORE_MIDNIGHT, DAY, own_moment};
use glint_plugin::format::{self, Clock};
use glint_plugin::{js, say};
use glint_win::dates::Span;

const fn clock_of(moment: &Moment) -> Clock {
    if moment.is_day { Clock::None } else { Clock::Minutes }
}

/// The last moment of something. A day that is its end doesn't belong to it any more.
fn last_of(begin: f64, end: Option<f64>, is_day: bool) -> f64 {
    let end = end.unwrap_or(begin);
    begin.max(if is_day { end - BEFORE_MIDNIGHT } else { end })
}

/// "Thursday, December 24, 2026, 10:00 – 11:30 AM"
#[must_use]
pub fn span_in_words(event: &Event) -> String {
    let Some(begin) = &event.begin else {
        return String::new();
    };
    let style = Span {
        is_long: true,
        has_time: !begin.is_day,
        is_utc: false,
    };
    format::span(
        begin.time,
        last_of(begin.time, event.end.as_ref().map(|end| end.time), begin.is_day),
        style,
    )
}

/// The same on a clock where the event is, if that shows another time than the person's one.
#[must_use]
pub fn span_there(event: &Event) -> String {
    let begin = event
        .begin
        .as_ref()
        .filter(|begin| begin.is_sure && !begin.zone.is_empty());
    let Some(begin) = begin.filter(|begin| (begin.time - own_moment(begin.clock)).abs() > 0.5) else {
        return String::new();
    };
    let style = Span {
        is_long: false,
        has_time: !begin.is_day,
        is_utc: true,
    };
    let last = last_of(begin.clock, event.end.as_ref().map(|end| end.clock), begin.is_day);
    format!("{} ({})", format::span(begin.clock, last, style), begin.zone)
}

/// When something is.
#[must_use]
pub fn moment_in_words(moment: &Moment) -> String {
    format::date(moment.time, clock_of(moment))
}

/// How long an event lasts.
#[derive(Debug, Clone, PartialEq)]
pub enum Length {
    /// So many seconds.
    Seconds(f64),
    /// Whole days, in words.
    Days(String),
}

/// How long it lasts, for a table.
#[must_use]
pub fn length_of(event: &Event) -> Option<Length> {
    let begin = event.begin.as_ref()?;
    let length = event.end.as_ref().map_or(0.0, |end| end.time - begin.time);
    if !begin.is_day {
        return (length > 0.0).then_some(Length::Seconds(length / 1_000.0));
    }
    let days = js::round(length / DAY);
    Some(Length::Days(if days > 1.0 {
        say!("{n} days", n = days)
    } else {
        say!("All day")
    }))
}
