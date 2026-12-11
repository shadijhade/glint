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

#[cfg(test)]
mod tests {
    use gpui_kit::{Image, ImageFormat, RenderImage, SvgRenderer};
    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    /// A GIF of `frames` black frames, each `frame` pixels wide and high, on a canvas of `canvas`, with `tail` before
    /// its end.
    fn gif(canvas: (u16, u16), frame: (u16, u16), frames: usize, tail: &[u8]) -> Vec<u8> {
        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&canvas.0.to_le_bytes());
        gif.extend_from_slice(&canvas.1.to_le_bytes());
        // A global color table of two colors, black and white.
        gif.extend_from_slice(&[0x80, 0, 0, 0, 0, 0, 255, 255, 255]);
        let data = lzw_of_black(usize::from(frame.0) * usize::from(frame.1));
        for _ in 0..frames {
            // A graphic control extension (10 ms), then the image descriptor at the canvas' corner.
            gif.extend_from_slice(&[0x21, 0xF9, 0x04, 0x00, 0x01, 0x00, 0x00, 0x00, 0x2C, 0, 0, 0, 0]);
            gif.extend_from_slice(&frame.0.to_le_bytes());
            gif.extend_from_slice(&frame.1.to_le_bytes());
            // No local color table, then the LZW data's code size and its sub-blocks.
            gif.extend_from_slice(&[0x00, 0x02]);
            for block in data.chunks(255) {
                gif.push(u8::try_from(block.len()).unwrap());
                gif.extend_from_slice(block);
            }
            gif.push(0);
        }
        gif.extend_from_slice(tail);
        gif.push(0x3B);
        gif
    }

    /// LZW data with a 2-bit code size for `pixels` pixels of color 0. Each code adds one pixel to the last until
    /// the table is full, and the longest is then repeated, so a frame of millions of pixels is a few kilobytes.
    fn lzw_of_black(pixels: usize) -> Vec<u8> {
        let (mut out, mut held, mut count) = (Vec::new(), 0u64, 0u32);
        let mut put = |code: usize, width: u32| {
            held |= u64::try_from(code).unwrap() << count;
            count += width;
            while count >= 8 {
                out.push(held.to_le_bytes()[0]);
                held >>= 8;
                count -= 8;
            }
        };
        // Clear (4), then one pixel. From then on code `c` (6 and up) is `c - 4` pixels, and each code read adds the
        // next to the table.
        let (mut width, mut next, mut left) = (3, 6, pixels - 1);
        put(4, width);
        put(0, width);
        while left > 0 {
            let longest = if next < 4096 { next } else { 4095 };
            let (code, run) = match left {
                _ if left >= longest - 4 => (longest, longest - 4),
                1 => (0, 1),
                _ => (left + 4, left),
            };
            put(code, width);
            left -= run;
            if next < 4096 {
                next += 1;
                if next == 1 << width && width < 12 {
                    width += 1;
                }
            }
        }
        // End (5), and the last bits.
        put(5, width);
        put(0, 7);
        out
    }

    /// An animated WebP of `frames` frames of one lossless pixel each, on a canvas of `canvas`.
    fn webp(canvas: (u32, u32), frames: usize) -> Vec<u8> {
        fn chunk(out: &mut Vec<u8>, fourcc: [u8; 4], payload: &[u8]) {
            out.extend_from_slice(&fourcc);
            out.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_le_bytes());
            out.extend_from_slice(payload);
            if payload.len() % 2 == 1 {
                out.push(0);
            }
        }
        let three = |n: u32| n.to_le_bytes()[..3].to_vec();
        let mut body = b"WEBP".to_vec();
        // The animation flag, then the canvas' width and height less one.
        let mut header = vec![0x02, 0, 0, 0];
        header.extend(three(canvas.0 - 1));
        header.extend(three(canvas.1 - 1));
        chunk(&mut body, *b"VP8X", &header);
        chunk(&mut body, *b"ANIM", &[0; 6]);
        // A 1 x 1 lossless image with no transform, no color cache and five codes of one symbol each.
        let mut pixel = Vec::new();
        chunk(&mut pixel, *b"VP8L", &[0x2F, 0, 0, 0, 0, 0x88, 0x88, 0x08]);
        for _ in 0..frames {
            // At the canvas' corner, 1 x 1, for 100 ms.
            let mut frame = vec![0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 100, 0, 0, 0];
            frame.extend_from_slice(&pixel);
            chunk(&mut body, *b"ANMF", &frame);
        }
        let mut webp = b"RIFF".to_vec();
        webp.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
        webp.extend_from_slice(&body);
        webp
    }

    /// The picture as GPUI decodes it for the preview, or None when it can't be. The decode runs on a thread of its
    /// own so that one that never ends fails the test instead of hanging it.
    fn decode(format: ImageFormat, bytes: Vec<u8>) -> Option<Arc<RenderImage>> {
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let decoded = Image::from_bytes(format, bytes).to_image_data(SvgRenderer::new(Arc::new(())));
            sender.send(decoded.ok()).ok();
        });
        receiver.recv_timeout(Duration::from_secs(60)).expect("the decode ends")
    }

    #[test]
    fn an_animation_within_the_cap_keeps_every_frame() {
        let image = decode(ImageFormat::Gif, gif((100, 100), (1, 1), 8, &[])).expect("a small animation decodes");
        assert_eq!(image.frame_count(), 8);
        assert_eq!(image.as_bytes(7).map(<[u8]>::len), Some(100 * 100 * 4));
    }

    #[test]
    fn an_animation_past_the_cap_is_kept_as_its_first_frame() {
        // 17 frames of 2048 x 2048 take 272 MiB decoded, past the 256 MiB the frames may take.
        let image = decode(ImageFormat::Gif, gif((2048, 2048), (1, 1), 17, &[])).expect("its first frame decodes");
        assert_eq!(image.frame_count(), 1);
    }

    #[test]
    fn a_canvas_too_big_for_one_frame_is_refused() {
        // 9000 x 9000 is 309 MiB a frame, past the cap. 65535 x 65535 would be 16 GiB, from a file of a few dozen
        // bytes.
        assert!(decode(ImageFormat::Gif, gif((9000, 9000), (1, 1), 1, &[])).is_none());
        assert!(decode(ImageFormat::Gif, gif((65535, 65535), (1, 1), 1, &[])).is_none());
    }

    #[test]
    fn a_frame_bigger_than_the_limits_of_a_still_picture_is_refused() {
        // A frame can say it is bigger than its canvas. 11600 x 11600 is 513 MiB, past the 512 MiB a still picture
        // may take.
        assert!(decode(ImageFormat::Gif, gif((1, 1), (11600, 11600), 1, &[])).is_none());
        let image = decode(ImageFormat::Gif, gif((1, 1), (2000, 2000), 1, &[])).expect("a smaller one decodes");
        assert_eq!(image.frame_count(), 1);
    }

    #[test]
    fn a_broken_block_ends_the_animation_with_the_frames_before_it() {
        // 0x99 starts no GIF block. The decoder gives the same error each time it is asked again.
        let image = decode(ImageFormat::Gif, gif((10, 10), (1, 1), 2, &[0x99])).expect("the frames before it decode");
        assert_eq!(image.frame_count(), 2);
    }

    #[test]
    fn an_animated_webp_is_held_to_the_same_cap() {
        let image = decode(ImageFormat::Webp, webp((4, 4), 3)).expect("a small animation decodes");
        assert_eq!(image.frame_count(), 3);
        // WebP's decoder sets no limit of its own. 9000 x 9000 is 309 MiB a frame, and 65536 x 65535 would be 16 GiB.
        assert!(decode(ImageFormat::Webp, webp((9000, 9000), 1)).is_none());
        assert!(decode(ImageFormat::Webp, webp((65536, 65535), 1)).is_none());
    }
}
