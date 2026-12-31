//! The window's own three buttons from close by, as large as they can be told apart.

use super::near::{WIDE, look_at, sized_svg};
use crate::making::buttons::BUTTONS;
use crate::making::poster::drawings::{Use, drawing_for, placed};
use crate::making::poster::look::{Look, Room, clipped, cornered, disc, filled, ink_of, painted, rect};
use crate::making::poster::signs::{Sign, sign};
use crate::making::theme::{Seen, Theme};
use glint_model::num::nearest_f64;

/// How high the picture is.
const LOW: f64 = 80.0;
/// Its shape: how much wider it is than high.
pub const SIGNS: f64 = WIDE / LOW;
/// How round it is.
const ROUND: f64 = 6.0;
/// How large a sign is.
const LARGE: f64 = 34.0;

/// What each has where the look has no drawing for it: Windows' own sign, and the color of its dot.
const USUAL: [(Sign, &str); 3] = [(Sign::Least, "yellow"), (Sign::Most, "green"), (Sign::Close, "red")];

/// The button `name` with its middle at `x`.
fn button_at(look: &Look, name: &str, (usual, dot): (Sign, &str), x: f64) -> String {
    let y = LOW / 2.0;
    let ink = ink_of(look, look.color("title"));
    match look.chosen("buttons") {
        "own" => {
            if let Some(own) = drawing_for(look, name) {
                let room = Room {
                    x: x - LARGE / 2.0,
                    y: y - LARGE / 2.0,
                    wide: LARGE,
                    high: LARGE,
                };
                let used = Use {
                    name,
                    color: &ink,
                    ..Use::default()
                };
                return placed(look, own, room, used);
            }
        }
        "dots" => return disc(x, y, LARGE * 0.36, &filled(look.color(dot), 1.0)),
        _ => {}
    }
    sign(usual, x, y, LARGE * 0.85, &ink, 0.9, 1.7)
}

/// The buttons that `theme` has at the end of its title bar. Its colors are `seen` that way.
#[must_use]
pub fn signs_near(theme: &Theme, seen: &Seen) -> String {
    let look = look_at(theme, seen);
    let all = Room {
        x: 0.0,
        y: 0.0,
        wide: WIDE,
        high: LOW,
    };
    let paint = |key: &str| rect(0.0, 0.0, WIDE, LOW, 0.0, &painted(&look, look.color(key), 1.0));
    let each = BUTTONS.iter().zip(USUAL).enumerate().map(|(nth, (name, usual))| {
        let x = WIDE / 2.0 + (nearest_f64(nth) - 1.0) * 66.0;
        button_at(&look, name, usual, x)
    });
    let inside = [paint("window"), paint("title"), each.collect()].concat();
    let whole = clipped(&look, "room", &cornered(all, [ROUND; 4]), &inside);
    sized_svg(&look, [WIDE, LOW], &whole)
}
