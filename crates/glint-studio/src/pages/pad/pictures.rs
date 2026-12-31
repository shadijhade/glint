//! Small pictures of what is on a pad.

use crate::making::pixels::drawing::svg_of;
use crate::making::pixels::pad::Pad;
use crate::sdk::picture::{Picture, Seen};

/// The drawing on `pad` as a picture of 96 pixels to a side. `colors` says what color an ink has in the look that there
/// is.
#[must_use]
pub fn seen_alone(pad: &Pad, colors: impl Fn(&str) -> String) -> Seen {
    Picture::of_bytes(drawn_alone(pad, colors).into_bytes()).into()
}

/// The drawing of that.
pub(super) fn drawn_alone(pad: &Pad, colors: impl Fn(&str) -> String) -> String {
    let cells = pad.cells.iter().map(|ink| ink.as_deref().map(&colors));
    let svg = svg_of(&Pad {
        size: pad.size,
        cells: cells.collect(),
    });
    svg.replacen("<svg ", "<svg width='96' height='96' ", 1)
}
