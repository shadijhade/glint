//! All looks that there were as one ribbon, from the first to the newest: a bar for each, in its own colors.

use super::color::middle;
use super::history::Moment;
use super::js;
use super::modes::of;
use super::poster::look::{disc, filled, lined, n, rect};
use super::theme::{Seen, palette_of};
use glint_model::num::{nearest_f64, saturating_usize};
use std::rc::Rc;

/// How large the ribbon is, how far a bar is from its edges, and how much of a bar has the color of the accent.
const WIDE: f64 = 320.0;
const HIGH: f64 = 34.0;
const EDGE: f64 = 5.0;
const FOOT: f64 = 6.0;

/// The window and the accent that a bar has where a theme names no color: Glint's own, in the light and in the dark.
const LIGHT: [&str; 2] = ["#f4f4f5", "#db2979"];
const DARK: [&str; 2] = ["#1a1a1e", "#ec4699"];

/// `moments` beside each other. The one that is seen, whose `id` is `here`, is higher than the others.
#[must_use]
pub fn ribbon_of(moments: &[Rc<Moment>], here: u64, seen: &Seen, is_from_right: bool) -> String {
    let wide = WIDE / nearest_f64(moments.len());
    let gap = (wide * 0.2).min(3.0);
    let (across, round) = (wide - gap, (wide / 4.0).min(4.0));
    let bars = moments.iter().enumerate().map(|(at, moment)| {
        let place = if is_from_right { moments.len() - 1 - at } else { at };
        let x = nearest_f64(place) * wide + gap / 2.0;
        let own = palette_of(&moment.theme, moment.is_dark);
        let usual = if moment.is_dark { DARK } else { LIGHT };
        let color = |key: &str, usual: &str| filled(&middle(own.get(key).map_or(usual, String::as_str)), 1.0);
        let (window, accent) = (color("window", usual[0]), color("accent", usual[1]));
        let is_here = moment.id == here;
        let y = if is_here { 1.0 } else { EDGE };
        let high = HIGH - y * 2.0;
        let edge = if is_here {
            lined(of(seen, "text"), 1.5, 1.0)
        } else {
            lined(of(seen, "text"), 1.0, 0.25)
        };
        [
            rect(x, y, across, high, round, &window),
            rect(x, y + high - FOOT, across, FOOT, round.min(2.0), &accent),
            rect(x, y, across, high, round, &edge),
            if moment.is_kept == Some(true) {
                let size = (wide / 4.0).min(3.0);
                disc(x + across / 2.0, y + (high - FOOT) / 2.0, size, &accent)
            } else {
                String::new()
            },
        ]
        .concat()
    });
    let bars: String = bars.collect();
    let [across, down] = [WIDE * 2.0, HIGH * 2.0].map(js::text);
    format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {} {}" width="{}" "#,
            r#"height="{}">{}</svg>"#
        ),
        js::text(WIDE),
        n(HIGH),
        across,
        down,
        bars
    )
}

/// Which of `count` bars is at this place, from 0 at the left to 1 at the right. It is 0 where there are none.
#[must_use]
pub fn bar_at(across: f64, count: usize, is_from_right: bool) -> usize {
    let at = saturating_usize(across.clamp(0.0, 0.9999) * nearest_f64(count));
    if is_from_right {
        count.saturating_sub(at + 1)
    } else {
        at
    }
}

#[cfg(test)]
mod tests {
    use super::super::poster::tests::{THEMES, compare, print_of};
    use super::super::seen::seen_of;
    use super::*;
    use serde_json::{Value as Json, json};

    fn whole(value: &Json) -> usize {
        usize::try_from(value.as_u64().expect("a whole number")).expect("a whole number")
    }

    /// So many moments, each with the next theme from the first on. Every third is dark, and every fourth is kept.
    fn moments_of(count: usize, first: usize) -> Vec<Rc<Moment>> {
        let moment = |at: usize| Moment {
            id: u64::try_from(at + 1).expect("a name"),
            from: None,
            theme: Rc::new(THEMES[(first + at) % THEMES.len()].clone()),
            is_dark: at % 3 == 2,
            label: String::new(),
            at: 0.0,
            joins: None,
            is_kept: match at % 4 {
                1 => Some(true),
                2 => Some(false),
                _ => None,
            },
            onward: None,
        };
        (0..count).map(|at| Rc::new(moment(at))).collect()
    }

    #[test]
    fn a_ribbon_and_its_bars_are_what_the_script_makes_of_the_same_looks() {
        compare(include_str!("gold/poster_ribbon.txt"), |tag, asked| {
            if tag == "bar" {
                let (count, is_from_right) = (whole(&asked[0]), asked[1] == true);
                let places = asked[2].as_array().expect("places").iter();
                return places
                    .map(|across| bar_at(across.as_f64().expect("a place"), count, is_from_right))
                    .collect();
            }
            let (count, first) = (whole(&asked[0]), whole(&asked[1]));
            let (here, is_from_right) = (asked[2].as_u64().expect("a name"), asked[3] == true);
            let seen = seen_of(&THEMES[first], is_from_right);
            let made = ribbon_of(&moments_of(count, first), here, &seen, is_from_right);
            if tag == "print" { print_of(&made) } else { json!(made) }
        });
    }

    #[test]
    fn where_there_are_no_bars_it_is_the_first() {
        assert_eq!([bar_at(0.5, 0, false), bar_at(0.5, 0, true)], [0, 0]);
    }
}
