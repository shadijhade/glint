//! The buttons of a window where a look has shapes in the place of Windows' signs, or drawings of its own.

use super::cut::Line;
use super::drawings::{Use, drawing_for, placed};
use super::look::{Look, Room, lined, n, path};
use super::signs::{Sign, sign};

/// What each is called, and Windows' sign for it.
const ALL: [(&str, Sign); 3] = [
    ("btn-min", Sign::Least),
    ("btn-max", Sign::Most),
    ("btn-close", Sign::Close),
];

/// The three with their middles at these places from the left, on the line `y` and so `large`, in the color of `line`,
/// which is what a sign or a shape is drawn with. `None` where the look has Windows' own signs or dots.
#[must_use]
pub fn buttons_at(look: &Look, places: [f64; 3], y: f64, large: f64, line: Line) -> Option<String> {
    let Line { color, much, wide } = line;
    let [low, square, close] = places;
    let half = large / 2.0;
    match look.chosen("buttons") {
        "geometric" => {
            let way = format!(
                "M{} {}h{long}M{} {}h{long}v{long}h-{long}zM{} {}l{down} {down}l-{down} {down}l-{down}-{down}z",
                n(low - half),
                n(y),
                n(square - half),
                n(y - half),
                n(close),
                n(y - half),
                long = n(large),
                down = n(half),
            );
            Some(path(&way, &lined(color, wide, much)))
        }
        "own" => {
            let each = ALL.iter().zip(places).map(|((name, usual), x)| {
                let Some(own) = drawing_for(look, name).filter(|own| !own.is_empty()) else {
                    return sign(*usual, x, y, large, color, much, wide);
                };
                let used = Use {
                    name,
                    color,
                    ..Use::default()
                };
                placed(look, own, Room::even(x - half, y - half, large), used)
            });
            Some(each.collect())
        }
        _ => None,
    }
}
