//! What a look says of its tabs, the folders of its address, its sidebar, its meters and the name in its head, for all that
//! draw small windows. One that says nothing of them has them as they always were.

use super::cut::{Cut, Shape, shape_of, shaped};
use super::look::{Look, Room, filled, n, path, rect, shaded};
use crate::making::color::mixed;
use glint_model::num::{nearest_f64, saturating_usize};

/// How far the parts of the window are apart that lie on it, and how far from its edges.
#[must_use]
pub fn gap_of(look: &Look) -> f64 {
    match look.chosen("cardGap") {
        "compact" => 4.0,
        "wide" => 14.0,
        "airy" => 20.0,
        _ => 8.0,
    }
}

/// Whether the sidebar is on a card of its own.
#[must_use]
pub fn has_rail_card(look: &Look) -> bool {
    look.chosen("sheet") == "islands" || look.chosen("railStyle") == "floating"
}

/// Whether what the parts of the sidebar are called stands over a line, as a column of print has it.
#[must_use]
pub fn is_ruled_rail(look: &Look) -> bool {
    look.chosen("railStyle") == "ruled"
}

// ---------------------------------------------------------------------------------------------- Tabs

/// Whether the open tab goes on into what is under it. One with a shape of its own never does.
#[must_use]
pub fn joins_tabs(look: &Look) -> bool {
    ["", "plain"].contains(&look.chosen("tabShape"))
}

/// Whether tabs are set as print is: with their numbers, and a line under the open one.
#[must_use]
pub fn has_numbers(look: &Look) -> bool {
    look.chosen("tabShape") == "editorial"
}

/// The corners of a tab, which is so `round` where the look says nothing else. Only tabs that stand side by side, as
/// `is_across` says, have a top to be cut at or to hang from.
#[must_use]
pub fn tab_shape(look: &Look, room: Room, round: f64, is_across: bool) -> Shape {
    let slant = (room.high / 3.0).min(10.0);
    let (corners, cut) = match look.chosen("tabShape") {
        "pills" => ([room.high / 2.0; 4], Cut::Round),
        "angled" if is_across => ([slant, slant, 0.0, 0.0], Cut::Chamfer),
        "ribbons" if is_across => ([0.0, 0.0, slant, slant], Cut::Chamfer),
        _ => return shape_of(look, "Tabs", room, round),
    };
    Shape { corners, cut }
}

/// The line at the open tab where tabs are set as print is: under it, or at its start where they stand one under the
/// other.
#[must_use]
pub fn line_at_tab(room: Room, is_across: bool, color: &str) -> String {
    let Room { x, y, wide, high } = room;
    let paint = filled(color, 1.0);
    if is_across {
        rect(x, y + high - 2.0, wide, 2.0, 0.0, &paint)
    } else {
        rect(x, y, 2.0, high, 0.0, &paint)
    }
}

// ---------------------------------------------------------------------------------------------- The address

/// What stands before a folder of an address, with its middle at (x, y): the `usual` arrow, a stroke, or nothing where
/// each folder stands on a pill or on a tag.
#[must_use]
pub fn before_folder(look: &Look, x: f64, y: f64, ink: &str, usual: String) -> String {
    match look.chosen("crumbStyle") {
        "pills" | "ribbons" => String::new(),
        _ => between_folders(look, x, y, ink, usual),
    }
}

/// What stands between two folders of an address, and after the last, with its middle at (x, y): the `usual` arrow, or a
/// stroke.
#[must_use]
pub fn between_folders(look: &Look, x: f64, y: f64, ink: &str, usual: String) -> String {
    if look.chosen("crumbStyle") != "slashes" {
        return usual;
    }
    let way = format!("M{} {}l5 -11", n(x - 2.5), n(y + 5.5));
    path(
        &way,
        &format!(r#"fill="none" stroke="{ink}" stroke-width="1.2" stroke-opacity="0.6""#),
    )
}

/// What the name of a folder stands on in an address that has its folders on pills or on tags. `room` is that of the
/// name.
#[must_use]
pub fn under_a_folder(look: &Look, room: Room, paint: &str) -> String {
    let more = room.high * 0.32;
    let tag = Room {
        x: room.x - more,
        wide: room.wide + more * 2.0,
        ..room
    };
    let half = room.high / 2.0;
    let shape = match look.chosen("crumbStyle") {
        "pills" => Shape {
            corners: [half; 4],
            cut: Cut::Round,
        },
        "ribbons" => Shape {
            corners: [0.0, half, half, 0.0],
            cut: Cut::Chamfer,
        },
        _ => return String::new(),
    };
    shaped(tag, shape, paint)
}

// ---------------------------------------------------------------------------------------------- Meters

/// How many blocks a meter of blocks has, how far they are apart, and how wide its stripes are.
const BLOCKS: usize = 12;
const BETWEEN: f64 = 2.0;
const STRIPE: f64 = 5.0;

/// Something that says how full a disk is: `share` from 0 to 1 of it, painted with the first of these, and the rest with
/// the second.
#[must_use]
pub fn meter(look: &Look, room: Room, share: f64, [filled_with, empty]: [&str; 2]) -> String {
    let Room { x, y, wide, high } = room;
    let part = |x: f64, y: f64, wide: f64, high: f64, round: f64, paint: &str| rect(x, y, wide, high, round, paint);
    let long = wide * share;
    match look.chosen("meterStyle") {
        "segmented" => {
            let each = (wide + BETWEEN) / nearest_f64(BLOCKS);
            // All of them only where it is full.
            let most = if share < 1.0 { BLOCKS - 1 } else { BLOCKS };
            let lit = saturating_usize((share * nearest_f64(BLOCKS)).ceil()).clamp(1, most);
            let blocks = (0..BLOCKS).map(|nth| {
                let paint = if nth < lit { filled_with } else { empty };
                part(x + nearest_f64(nth) * each, y, each - BETWEEN, high, 1.0, paint)
            });
            blocks.collect()
        }
        "striped" => {
            let round = 2.0_f64.min(high / 2.0);
            let count = saturating_usize((long / (STRIPE * 2.0)).floor());
            let stripes = (0..count).map(|nth| {
                let at = x + nearest_f64(nth) * STRIPE * 2.0;
                format!(
                    "M{} {}h{}l{high} -{high}h-{2}z",
                    n(at),
                    n(y + high),
                    n(STRIPE),
                    high = n(high)
                )
            });
            let stripes: String = stripes.collect();
            [
                part(x, y, wide, high, round, empty),
                part(x, y, long, high, 0.0, filled_with),
                path(&stripes, &filled("#ffffff", 0.26)),
            ]
            .concat()
        }
        "thin" => [
            part(x, y, wide, 2.0, 0.0, empty),
            part(x, y, long, 2.0, 0.0, filled_with),
        ]
        .concat(),
        _ => [
            part(x, y, wide, high, high / 2.0, empty),
            part(x, y, long, high, high / 2.0, filled_with),
        ]
        .concat(),
    }
}

// ---------------------------------------------------------------------------------------------- The name

/// How much wider than usual the letters of the name in the head stand, as a share of how large they are. Glint leaves
/// writing alone whose letters are joined, which no small window has there.
#[must_use]
pub fn spacing_of(look: &Look) -> f64 {
    match look.chosen("headTracking") {
        "tight" => -0.02,
        "wide" => 0.06,
        "editorial" => 0.14,
        _ => 0.0,
    }
}

/// How much further than its letters alone a word goes for that, as a share of how large it is.
#[must_use]
pub fn spaced_by(look: &Look, text: &str) -> f64 {
    spacing_of(look) * nearest_f64(text.chars().count())
}

/// The ways round a name.
const ROUND: [[f64; 2]; 8] = [
    [-1.0, 0.0],
    [1.0, 0.0],
    [0.0, -1.0],
    [0.0, 1.0],
    [-0.7, -0.7],
    [0.7, -0.7],
    [-0.7, 0.7],
    [0.7, 0.7],
];

/// How far a name in two colors goes to the second one.
const TO_ACCENT: f64 = 0.85;

/// The name in the head with what the look does to it. `write` writes it so far aside and down, painted with what it is
/// given. It is in `ink` on `ground`.
#[must_use]
pub fn written(look: &Look, [ink, accent, ground]: [&str; 3], write: impl Fn([f64; 2], &str) -> String) -> String {
    let one = |at: [f64; 2], color: &str, much: f64| write(at, &filled(color, much));
    let round = |far: f64, color: &str, much: f64| ROUND.map(|[x, y]| one([x * far, y * far], color, much)).concat();
    let plain = || one([0.0; 2], ink, 1.0);
    match look.chosen("headEffect") {
        "gradient" => {
            let end = mixed(ink, accent, TO_ACCENT);
            write([0.0; 2], &shaded(look, &[(0.0, ink, 1.0), (1.0, &end, 1.0)], 90.0))
        }
        "shadow" => [one([0.8, 2.0], "#000000", 0.4), plain()].concat(),
        "glow" => [round(2.0, accent, 0.2), plain()].concat(),
        "outline" => [round(1.0, ground, 1.0), plain()].concat(),
        _ => plain(),
    }
}

/// Whether the look does something to that name.
#[must_use]
pub fn has_effect(look: &Look) -> bool {
    !["", "none"].contains(&look.chosen("headEffect"))
}

/// A line under what a part of the sidebar is called, where that is ruled. `room` is that of the part, and `y` the
/// middle of the word.
#[must_use]
pub fn rule_under(look: &Look, room: Room, y: f64, paint: &str) -> String {
    if is_ruled_rail(look) {
        rect(room.x + 12.0, y + 10.0, room.wide - 24.0, 1.0, 0.0, paint)
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::super::look::look_of;
    use super::*;
    use crate::making::options::option;
    use crate::making::seen::seen_of;
    use crate::making::theme::{plain, with_style};
    use serde_json::json;

    const ROOM: Room = Room {
        x: 10.0,
        y: 20.0,
        wide: 120.0,
        high: 30.0,
    };

    fn look(key: &str, word: &str) -> Look {
        let theme = with_style(&plain("Carved"), [(key, Some(json!(word)))]);
        look_of(&theme, &seen_of(&theme, false))
    }

    /// What `draw` makes of each word that can be chosen for `key`.
    fn each(key: &str, draw: impl Fn(&Look) -> String) -> Vec<String> {
        let words = option(key).and_then(|option| option.of.as_ref()).expect("words");
        words.iter().map(|word| draw(&look(key, word))).collect()
    }

    fn are_all_different(mut all: Vec<String>) -> bool {
        let count = all.len();
        all.sort();
        all.dedup();
        all.len() == count
    }

    #[test]
    fn each_word_is_drawn_in_its_own_way() {
        let tabs = each("tabShape", |look| {
            [
                shaped(ROOM, tab_shape(look, ROOM, 6.0, true), ""),
                format!("{}", has_numbers(look)),
            ]
            .concat()
        });
        assert!(are_all_different(tabs));
        let crumbs = each("crumbStyle", |look| {
            [
                before_folder(look, 4.0, 5.0, "#102030", "an arrow".to_owned()),
                under_a_folder(look, ROOM, ""),
            ]
            .concat()
        });
        assert!(are_all_different(crumbs));
        let bar = Room { high: 4.0, ..ROOM };
        assert!(are_all_different(each("meterStyle", |look| meter(
            look,
            bar,
            0.4,
            ["", "x"]
        ))));
        assert!(are_all_different(each("cardGap", |look| n(gap_of(look)))));
        assert!(are_all_different(each("headTracking", |look| n(spacing_of(look)))));
        let names = each("headEffect", |look| {
            let inks = ["#102030", "#c2186b", "#ffffff"];
            written(look, inks, |[x, y], paint| format!("{} {} {paint};", n(x), n(y)))
        });
        assert!(are_all_different(names));
    }

    #[test]
    fn a_meter_of_blocks_has_one_lit_for_anything_and_all_only_where_it_is_full() {
        let bar = Room { high: 4.0, ..ROOM };
        let look = look("meterStyle", "segmented");
        let lit = |share: f64| meter(&look, bar, share, ["lit", "dark"]).matches("lit").count();
        assert_eq!([lit(0.01), lit(0.5), lit(0.99), lit(1.0)], [1, 6, 11, 12]);
    }

    #[test]
    fn a_look_that_says_nothing_has_them_as_they_were() {
        let theme = plain("Bare");
        let look = look_of(&theme, &seen_of(&theme, false));
        assert!(joins_tabs(&look) && !has_rail_card(&look) && !is_ruled_rail(&look) && !has_effect(&look));
        assert_eq!(under_a_folder(&look, ROOM, ""), "");
        assert_eq!(between_folders(&look, 0.0, 0.0, "", "an arrow".to_owned()), "an arrow");
        assert_eq!(rule_under(&look, ROOM, 0.0, ""), "");
        assert_eq!(
            written(&look, ["#a", "#b", "#c"], |_, paint| paint.to_owned()),
            filled("#a", 1.0)
        );
    }
}
