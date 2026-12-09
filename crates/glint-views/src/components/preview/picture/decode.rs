//! Reading a picture: its format from its first bytes, GPUI's decoders, and Windows' thumbnail for the rest.

use crate::components::file_grid::thumbnail::Thumbnail;
use gpui_kit::{Image, ImageFormat, RenderImage};
use std::path::Path;
use std::sync::Arc;

/// The format a file's first bytes (or, for SVG, its extension and text) say it is.
#[must_use]
pub fn sniff(bytes: &[u8], ext: &str) -> Option<ImageFormat> {
    let starts = |magic: &[u8]| bytes.starts_with(magic);
    if starts(&[0x89, b'P', b'N', b'G']) {
        Some(ImageFormat::Png)
    } else if starts(&[0xFF, 0xD8, 0xFF]) {
        Some(ImageFormat::Jpeg)
    } else if starts(b"GIF8") {
        Some(ImageFormat::Gif)
    } else if starts(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some(ImageFormat::Webp)
    } else if starts(b"BM") {
        Some(ImageFormat::Bmp)
    } else if starts(&[b'I', b'I', 42, 0]) || starts(&[b'M', b'M', 0, 42]) {
        Some(ImageFormat::Tiff)
    } else if starts(&[0, 0, 1, 0]) {
        Some(ImageFormat::Ico)
    } else if bytes.len() > 2 && bytes[0] == b'P' && (b'1'..=b'6').contains(&bytes[1]) && bytes[2].is_ascii_whitespace()
    {
        Some(ImageFormat::Pnm)
    } else if ext == "svg" || ext == "svgz" || looks_like_svg(bytes) {
        Some(ImageFormat::Svg)
    } else {
        None
    }
}

/// An XML or SVG document: `<svg` within its first bytes.
fn looks_like_svg(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(1024)];
    head.windows(4).any(|w| w == b"<svg")
}

/// Reads and decodes a picture file (on a background thread). None when the file can't be read, its bytes aren't a
/// format GPUI decodes, or decoding them fails.
pub(super) fn decode_file(path: &Path, ext: &str, renderer: gpui_kit::SvgRenderer) -> Option<Arc<RenderImage>> {
    let bytes = std::fs::read(path).ok()?;
    Image::from_bytes(sniff(&bytes, ext)?, bytes)
        .to_image_data(renderer)
        .ok()
}

/// The decoded picture, and whether any of it is see-through (read on the background thread: a big picture has
/// millions of pixels).
pub(super) fn with_alpha(image: Arc<RenderImage>) -> (Arc<RenderImage>, bool) {
    let alpha = image.as_bytes(0).is_some_and(has_alpha);
    (image, alpha)
}

/// Whether any pixel of `bgra` (four bytes each) is not fully opaque.
pub(crate) fn has_alpha(bgra: &[u8]) -> bool {
    bgra.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 255)
}

/// Windows' thumbnail as core answers it (an 8-byte header, then a BMP), decoded.
pub(super) fn decode_thumbnail(answer: &Thumbnail) -> Option<Arc<RenderImage>> {
    answer.pixels.as_deref().and_then(crate::core_bridge::picture)
}
