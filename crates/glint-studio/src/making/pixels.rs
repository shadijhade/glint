//! A pad to draw small signs on by hand: a sticker for the window, a sign for every folder, or one for the title bar.

pub mod begins;
pub mod brought;
pub mod creature;
pub mod drawing;
pub mod ornament;
pub mod pad;
pub mod picture;
pub mod read;
pub mod sign;
#[cfg(test)]
mod tests;
pub mod tools;

pub use begins::{BEGINS, Begin};
pub use brought::pad_from;
pub use drawing::svg_of;
pub use pad::{Ink, Pad, SIZES, empty_pad, flipped, is_alike, moved, outlined, resized, turned};
pub use picture::{Look, picture_of};
pub use read::pad_in;
pub use sign::chance_sign;
pub use tools::{MIRRORS, Mirror, TOOLS, Tool, drawn_on};
