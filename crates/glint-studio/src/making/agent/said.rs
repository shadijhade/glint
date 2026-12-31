//! What an agent hears of the look after what it did: what Glint shows otherwise than it was said, and what is hard to
//! read.

use super::window::moved_on;
use crate::making::check::{Pair, faults};
use crate::making::drawn::dressed::{SIDES, Side};
use crate::making::js;
use crate::making::modes::{of, under_files};
use crate::making::moments::{Unread, When};
use crate::making::theme::{Seen, Sides, Theme};

/// The most lines about one thing. Who has more to do begins with these.
const MOST: usize = 8;

/// `lines` under a title, or nothing where there are none.
#[must_use]
pub fn listed(title: &str, lines: &[String]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let more = lines.len().saturating_sub(MOST);
    let more = (more > 0).then(|| format!("- and {more} more"));
    let lines = lines.iter().take(MOST).map(|line| format!("- {line}"));
    let all = std::iter::once(title.to_owned()).chain(lines).chain(more);
    all.collect::<Vec<_>>().join("\n")
}

/// Some parts of an answer, each apart from the others.
#[must_use]
pub fn together(parts: &[&str]) -> String {
    let there = parts.iter().copied().filter(|part| !part.is_empty());
    there.collect::<Vec<_>>().join("\n\n")
}

/// Names of steps or looks, one after another.
#[must_use]
pub fn quoted_all(names: &[impl AsRef<str>]) -> String {
    let quoted = names.iter().map(|name| format!("“{}”", name.as_ref()));
    quoted.collect::<Vec<_>>().join(", ")
}

/// What of a theme's colors Glint shows as another one, since nothing could be read there.
#[must_use]
pub fn moved(theme: &Theme, sides: &Sides) -> Vec<String> {
    let on_side = |side: Side| {
        let all = moved_on(theme, side.is_dark(), sides.of(side.is_dark()));
        all.into_iter().map(move |what| format!("{}: {what}", side.name()))
    };
    SIDES.into_iter().flat_map(on_side).collect()
}

/// Something that can't be read well where the colors are `seen`, after where that is.
fn line_of(place: &str, pair: &Pair, seen: &Seen) -> String {
    let Pair {
        label,
        text,
        on,
        ratio,
        least,
        ..
    } = pair;
    format!(
        "{place}: {label}: {text} {} on {on} {} has a contrast of {}, and needs {}",
        of(seen, text),
        of(seen, on),
        js::fixed(*ratio, 1),
        js::text(*least)
    )
}

/// What can't be read well at some times of the day or in some kinds of places alone.
#[must_use]
pub fn hard_then(all: &[Unread]) -> Vec<String> {
    let line = |one: &Unread| {
        let side = Side::of_dark(one.is_dark).name();
        format!(
            "{}, {side}: {}: {} on {} has a contrast of {}, and needs {}",
            said_when(one.when),
            one.pair.label,
            one.pair.text,
            one.pair.on,
            js::fixed(one.pair.ratio, 1),
            js::text(one.pair.least)
        )
    };
    all.iter().map(line).collect()
}

/// When or where something is, as an agent writes it: "18:30", or "music".
#[must_use]
pub fn said_when(when: When) -> String {
    match when {
        When::At(minute) => format!("{}:{:02}", minute / 60, minute % 60),
        When::In(kind) => kind.slot().to_owned(),
    }
}

/// What can't be read well in a theme, on each of its sides.
#[must_use]
pub fn hard(theme: &Theme, sides: &Sides) -> Vec<String> {
    let under = under_files(theme).first().copied().unwrap_or_default();
    let on_side = |side: Side| {
        let seen = sides.of(side.is_dark());
        let all = faults(seen, under).into_iter();
        all.map(move |pair| line_of(side.name(), &pair, seen))
    };
    SIDES.into_iter().flat_map(on_side).collect()
}

/// What there is to say of how a theme is seen and read, or that all is well.
#[must_use]
pub fn troubles(theme: &Theme, sides: &Sides) -> String {
    let (other, weak) = (moved(theme, sides), hard(theme, sides));
    if other.is_empty() && weak.is_empty() {
        return "Everything can be read well, in the light and in the dark.".to_owned();
    }
    together(&[
        &listed(
            "Glint shows these colors otherwise than you wrote them, as nothing could be read there:",
            &other,
        ),
        &listed(
            "Hard to read now. Mend it with better colors of your own, or with `check_theme`:",
            &weak,
        ),
    ])
}
