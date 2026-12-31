//! The colors at the foot of a poster, side by side and each with its name.

use super::folders::toned;
use super::look::{Look, Room, ink_of, painted, rect};
use super::words::{At, Words, say};
use crate::making::color::{colors_of, distance, fill_of, light, middle};
use crate::making::theme::{SIGNS, palette_of};

/// A color to name, and how much room it has beside the others.
type Chip = (String, f64);

/// The colors in their room, on one row or on two, and the small line `made` at their end.
#[must_use]
pub fn strip_of(look: &Look, room: Room, made: &str) -> String {
    let Room { x, y, wide, high } = room;
    let (bright, plain) = chips_of(look);
    let rest = look.color("window");
    let words = Words {
        color: &ink_of(look, rest),
        font: look.word("font"),
        at: At::Right,
        ..Words::sized(15.0)
    };
    let line = say(made, x + wide - 22.0, y + high - 17.0, words);
    if wide > 1200.0 {
        let all = [bright, plain.into()].concat();
        let row = row(
            look,
            &all,
            Room {
                wide: wide - 300.0,
                ..room
            },
            all.len(),
        );
        let end = rect(x + wide - 300.0, y, 300.0, high, 0.0, &painted(look, rest, 1.0));
        return [row, end, line].concat();
    }
    let upper = Room {
        high: high * 0.58,
        ..room
    };
    let lower = Room {
        y: y + upper.high,
        high: high - upper.high,
        ..room
    };
    let first = fill_of(rest).from;
    let is_new = plain.iter().all(|(color, _)| distance(color, &first) > 0.03);
    let [text, sheet] = plain;
    let chips = [text, sheet, (rest.to_owned(), 4.0)];
    [
        row(look, &bright, upper, bright.len()),
        row(look, &chips, lower, if is_new { 3 } else { 2 }),
        line,
    ]
    .concat()
}

/// Colors side by side. The first `count` of them have their names on them.
fn row(look: &Look, chips: &[Chip], room: Room, count: usize) -> String {
    let Room { x, y, wide, high } = room;
    let sum = chips.iter().fold(0.0, |sum, (_, much)| sum + much);
    let mut at = x;
    let all = chips.iter().enumerate().map(|(nth, (fill, much))| {
        let (start, across) = (at, (wide * much) / sum);
        let color = fill_of(fill).from;
        at += across;
        let ground = rect(start, y, across + 1.0, high, 0.0, &painted(look, fill, 1.0));
        if nth >= count {
            return ground;
        }
        let words = Words {
            color: &ink_of(look, &color),
            font: Some("Consolas"),
            ..Words::sized(16.0)
        };
        let name = say(&color.to_uppercase(), start + 15.0, y + high - 17.0, words);
        [ground, name].concat()
    });
    all.collect()
}

/// The colors to name: up to eight that are apart from each other and from all grounds, then the text and the sheet.
fn chips_of(look: &Look) -> (Vec<Chip>, [Chip; 2]) {
    let own = palette_of(&look.theme, look.is_dark);
    let mut all: Vec<Chip> = colors_of(look.color("accent"))
        .into_iter()
        .map(|color| (color, 2.0))
        .collect();
    all.push((look.color("folder").to_owned(), 1.7));
    let grounds = ["title", "sidebar", "head", "toolbar"].into_iter();
    all.extend(
        grounds
            .filter(|key| own.has(key))
            .map(|key| (middle(look.color(key)), 1.2)),
    );
    let signs = SIGNS.into_iter().filter(|key| own.has(key));
    all.extend(signs.map(|key| (toned(look, key), 1.0)));
    let [text, sheet] = ["text", "sheet"].map(|key| look.color(key).to_owned());
    let others = [text.clone(), sheet.clone(), middle(look.color("window"))];
    let is_bright = |at: usize, color: &str| {
        let before = all.iter().take(at).map(|(other, _)| other);
        before.chain(&others).all(|other| is_apart(color, other))
    };
    let bright = all.iter().enumerate().filter(|(at, (color, _))| is_bright(*at, color));
    let mut bright: Vec<Chip> = bright.map(|(_, chip)| chip.clone()).take(8).collect();
    if bright.is_empty() {
        bright.extend(all.first().cloned());
    }
    (bright, [(text, 1.4), (sheet, 1.8)])
}

/// Whether one tells two colors apart where they are side by side. Of all that are nearly black, one is enough.
fn is_apart(one: &str, other: &str) -> bool {
    distance(one, other) > 0.07 && light(one).max(light(other)) > 0.008
}
