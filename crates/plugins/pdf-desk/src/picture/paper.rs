//! Pages with a picture on each.

use super::embed::Embedded;
use crate::pdf::draft::Draft;
use crate::pdf::stream::Stream;
use crate::pdf::value::{Dict, Ref, Value, list, name};
use glint_num::nearest_f64;
use glint_plugin::js;

/// The size of the pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paper {
    /// For each page that of its picture.
    Picture,
    /// That of a sheet of A4.
    A4,
    /// That of a sheet of Letter.
    Letter,
}

/// The width and the height of the papers in points, of which 72 are an inch.
const A4: (f64, f64) = (595.276, 841.89);
const LETTER: (f64, f64) = (612.0, 792.0);

/// How many points a millimeter has.
pub const POINTS_IN_MM: f64 = 72.0 / 25.4;

/// How many pixels a screen has to an inch, for a picture that says nothing of it.
const SCREEN: f64 = 96.0;

/// The longest side that a page gets by what its picture says, in points: a sheet of A2. Many cameras write 72 pixels to an inch,
/// which would make a page larger than a table. Such a picture gets one as long as a sheet of A4.
const LONGEST: f64 = 1191.0;

/// What brings the unit square, which a picture fills, into one of the eight ways that EXIF has for a picture to be held.
const fn turn_of(orientation: u8) -> [f64; 6] {
    match orientation {
        2 => [-1.0, 0.0, 0.0, 1.0, 1.0, 0.0],
        3 => [-1.0, 0.0, 0.0, -1.0, 1.0, 1.0],
        4 => [1.0, 0.0, 0.0, -1.0, 0.0, 1.0],
        5 => [0.0, -1.0, -1.0, 0.0, 1.0, 1.0],
        6 => [0.0, -1.0, 1.0, 0.0, 0.0, 1.0],
        7 => [0.0, 1.0, 1.0, 0.0, 0.0, 0.0],
        8 => [0.0, 1.0, -1.0, 0.0, 1.0, 0.0],
        _ => [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    }
}

/// Adds a page with the picture upright in its middle, and a `margin` in points around it.
#[must_use]
pub fn add_page(draft: &Draft, picture: &Embedded, paper: Paper, margin: f64, tree: &Ref) -> Ref {
    let (width, height) = (nearest_f64(picture.width), nearest_f64(picture.height));
    let (wide, high) = if picture.orientation > 4 {
        (height, width)
    } else {
        (width, height)
    };
    let (width, height) = size_of(wide, high, picture.density.unwrap_or(SCREEN), paper, margin);
    let scale = ((width - 2.0 * margin) / wide).min((height - 2.0 * margin) / high);
    let (x, y) = ((width - wide * scale) / 2.0, (height - high * scale) / 2.0);
    let (across, up) = (wide * scale, high * scale);
    let sides = [across, up, across, up, across, up];
    let mut matrix = [0, 1, 2, 3, 4, 5].map(|at| turn_of(picture.orientation)[at] * sides[at]);
    matrix[4] += x;
    matrix[5] += y;
    let matrix = matrix.map(|number| js::text(rounded(number))).join(" ");
    let content = format!("q {matrix} cm /Picture Do Q").into_bytes();
    let sheet = [0.0, 0.0, rounded(width), rounded(height)].map(Value::Number);
    let things = Dict::with([("Picture", Value::Ref(picture.reference.clone()))]);
    draft.add(Value::Dict(Dict::with([
        ("Type", name("Page")),
        ("Parent", Value::Ref(tree.clone())),
        ("MediaBox", list(sheet.to_vec())),
        ("Resources", Value::Dict(Dict::with([("XObject", Value::Dict(things))]))),
        (
            "Contents",
            draft.added(Value::Stream(Stream::of(Dict::default(), content))),
        ),
    ])))
}

/// The size of the page for a picture of so many pixels. A paper lies on its side for one that is wider than high.
fn size_of(wide: f64, high: f64, density: f64, paper: Paper, margin: f64) -> (f64, f64) {
    let (short, long) = match paper {
        Paper::A4 => A4,
        Paper::Letter => LETTER,
        Paper::Picture => {
            let longest = wide.max(high);
            let scale = if longest * 72.0 / density <= LONGEST {
                72.0 / density
            } else {
                A4.1 / longest
            };
            let along = |side: f64| side * scale + 2.0 * margin;
            return (along(wide), along(high));
        }
    };
    if wide > high { (long, short) } else { (short, long) }
}

fn rounded(number: f64) -> f64 {
    js::round(number * 1000.0) / 1000.0
}
