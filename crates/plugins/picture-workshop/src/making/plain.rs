//! Pictures of one color, to put others on.

use super::Size;
use glint_plugin::fault::Done;
use glint_plugin::picture::Picture;

/// A picture that one can see through everywhere.
pub fn clear(size: Size) -> Done<Picture> {
    filled(size, [0, 0, 0, 0])
}

/// A picture in a color such as "#1d4ed8".
pub fn plain(size: Size, color: &str) -> Done<Picture> {
    let [red, green, blue] = channels_of(color);
    filled(size, [red, green, blue, 255])
}

/// The color in which letters can be read on a ground in this `color`.
#[must_use]
pub fn ink_on(color: &str) -> &'static str {
    let [red, green, blue] = channels_of(color).map(f64::from);
    // How bright each of the three looks.
    let brightness = red * 0.299 + green * 0.587 + blue * 0.114;
    if brightness > 140.0 { "#202020" } else { "#f0f0f0" }
}

/// How much red, green and blue there is in a color such as "#1d4ed8".
fn channels_of(color: &str) -> [u8; 3] {
    [1, 3, 5].map(|at| {
        let channel = color.get(at..at + 2).unwrap_or_default();
        u8::from_str_radix(channel, 16).unwrap_or(0)
    })
}

fn filled(Size { width, height }: Size, pixel: [u8; 4]) -> Done<Picture> {
    Ok(Picture::of_pixels(pixel, 1, 1)?.resize(width, height))
}
