//! Pictures: what they say of themselves, how a PDF has them, and how they get smaller.

pub mod embed;
pub mod exif;
pub mod jpeg;
pub mod jpeg2000;
pub mod paper;
pub mod png;
pub mod smaller;

use glint_plugin::fault::Done;
use glint_plugin::picture::Picture;
use glint_plugin::threads;

/// The file that Glint makes of a picture: a "png" or a "jpeg". `quality` is of 100.
pub fn encoded(picture: &Picture, as_what: &'static str, quality: f64) -> Done<Vec<u8>> {
    let picture = picture.clone();
    threads::here()?.does(move || async move { picture.encode(as_what, quality).await })
}
