//! One picture of an icon: a PNG, or a bitmap, which has a mask of what is seen through it below its colors.

use crate::thumbs::Pixels;
use std::io::Cursor;

/// The longest side of a picture that is read, in pixels. An icon's largest has 256, as a rule.
pub(super) const LONGEST: u32 = 1024;

/// What a PNG begins with.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// The pixels of the picture that `bytes` are. `None` when they aren't one that is read.
pub(super) fn decoded(bytes: &[u8]) -> Option<Pixels> {
    if bytes.starts_with(PNG) {
        from_png(bytes)
    } else {
        from_bitmap(bytes, Hidden::Clear)
    }
}

/// [`decoded`], for a picture of a pointer. A few that Windows brings, such as its large crosses, are only pixels that turn
/// round what is under them.
pub(super) fn decoded_pointer(bytes: &[u8]) -> Option<Pixels> {
    if bytes.starts_with(PNG) {
        from_png(bytes)
    } else {
        from_bitmap(bytes, Hidden::TurnsRound)
    }
}

/// What a pixel is that a bitmap's mask hides and that has a color all the same.
#[derive(Clone, Copy, PartialEq)]
enum Hidden {
    /// Clear, as one without a color is.
    Clear,
    /// It turns round what is under it. It is made black here, as it is over a white page.
    TurnsRound,
}

fn from_png(bytes: &[u8]) -> Option<Pixels> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let (width, height) = reader.info().size();
    if !(1..=LONGEST).contains(&width) || !(1..=LONGEST).contains(&height) {
        return None;
    }
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let bgra = match reader.next_frame(&mut pixels).ok()?.color_type {
        png::ColorType::Rgba => {
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
            pixels
        }
        png::ColorType::GrayscaleAlpha => {
            let (pixels, _) = pixels.as_chunks::<2>();
            pixels
                .iter()
                .flat_map(|&[gray, alpha]| [gray, gray, gray, alpha])
                .collect()
        }
        _ => return None,
    };
    Some(Pixels { width, height, bgra })
}

/// The picture in a `BITMAPINFOHEADER`, its palette, its colors and its mask, the lowest row first.
fn from_bitmap(bytes: &[u8], hidden: Hidden) -> Option<Pixels> {
    let field = |at: usize| Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?));
    let header = usize::try_from(field(0)?).ok()?;
    // Not a compressed one, which an icon never has.
    if header < 40 || field(16)? != 0 {
        return None;
    }
    // Its height is the colors' and the mask's together.
    let (width, height) = (field(4)?, field(8)? / 2);
    if !(1..=LONGEST).contains(&width) || !(1..=LONGEST).contains(&height) {
        return None;
    }
    let (wide, high) = (usize::try_from(width).ok()?, usize::try_from(height).ok()?);
    let depth = usize::try_from(field(12)? >> 16).ok()?;
    let palette = match depth {
        1 | 4 | 8 => {
            let used = usize::try_from(field(32)?).ok()?;
            let most = 1 << depth;
            if used == 0 { most } else { used.min(most) }
        }
        16 | 24 | 32 => 0,
        _ => return None,
    };
    let (palette, rest) = bytes.get(header..)?.split_at_checked(palette * 4)?;
    let (palette, _) = palette.as_chunks::<4>();
    // A row takes whole fours of bytes.
    let row_of = |depth: usize| (wide * depth).div_ceil(32) * 4;
    let (colors, mask) = rest.split_at_checked(row_of(depth) * high)?;
    let mut bgra = Vec::with_capacity(wide * high * 4);
    for row in colors.chunks_exact(row_of(depth)).rev() {
        for x in 0..wide {
            bgra.extend(color_at(row, x, depth, palette)?);
        }
    }
    let (pixels, _) = bgra.as_chunks_mut::<4>();
    // Only one of 32 bits can say how opaque each pixel is. One that doesn't goes by its mask, as the others do.
    if depth < 32 || pixels.iter().all(|pixel| pixel[3] == 0) {
        for (y, row) in pixels.chunks_mut(wide).rev().enumerate() {
            let mask = mask.get(y * row_of(1)..).unwrap_or_default();
            for (x, pixel) in row.iter_mut().enumerate() {
                let is_hidden = mask.get(x / 8).is_some_and(|byte| (byte >> (7 - x % 8)) & 1 == 1);
                if is_hidden && hidden == Hidden::TurnsRound && pixel[..3] != [0; 3] {
                    *pixel = [0, 0, 0, 255];
                } else {
                    pixel[3] = if is_hidden { 0 } else { 255 };
                }
            }
        }
    }
    Some(Pixels { width, height, bgra })
}

/// Pixel `x` of a bitmap's `row`, which has `depth` bits for each, as blue, green, red and what stands in the fourth byte.
fn color_at(row: &[u8], x: usize, depth: usize, palette: &[[u8; 4]]) -> Option<[u8; 4]> {
    match depth {
        32 => row.get(x * 4..)?.first_chunk().copied(),
        24 => {
            let [blue, green, red] = *row.get(x * 3..)?.first_chunk()?;
            Some([blue, green, red, 255])
        }
        16 => {
            // Five bits a color, blue the lowest.
            let pixel = u16::from_le_bytes(*row.get(x * 2..)?.first_chunk()?);
            let five = |low: u16| {
                let [color, _] = ((pixel >> low) & 31).to_le_bytes();
                (color << 3) | (color >> 2)
            };
            Some([five(0), five(5), five(10), 255])
        }
        _ => {
            // Its place in the palette, the first pixel in a byte's highest bits.
            let bit = x * depth;
            let place = (usize::from(*row.get(bit / 8)?) >> (8 - depth - bit % 8)) & ((1 << depth) - 1);
            Some(palette.get(place).copied().unwrap_or_default())
        }
    }
}

#[cfg(test)]
pub(super) mod testing {
    /// A PNG of `side` x `side` pixels, all of the color `rgba`.
    pub(crate) fn png(side: u32, rgba: [u8; 4]) -> Vec<u8> {
        png_of(side, png::ColorType::Rgba, &rgba)
    }

    /// A PNG of `side` x `side` pixels, all of them `pixel`.
    pub(super) fn png_of(side: u32, color: png::ColorType, pixel: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, side, side);
        encoder.set_color(color);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("a header is written");
        let pixels = pixel.repeat(usize::try_from(side * side).expect("it is small"));
        writer.write_image_data(&pixels).expect("the pixels are written");
        writer.finish().expect("it is written");
        bytes
    }

    /// A bitmap as an icon has it, of `width` x `height` pixels of `depth` bits: its palette, its rows of colors and
    /// its rows of mask, the lowest row first.
    pub(crate) fn bitmap(
        (width, height): (u32, u32),
        depth: u16,
        palette: &[[u8; 4]],
        colors: &[u8],
        mask: &[u8],
    ) -> Vec<u8> {
        let mut bytes = Vec::new();
        for field in [40, width, height * 2, (u32::from(depth) << 16) | 1, 0, 0, 0, 0] {
            bytes.extend(field.to_le_bytes());
        }
        bytes.extend(u32::try_from(palette.len()).expect("it is small").to_le_bytes());
        bytes.extend([0; 4]);
        bytes.extend(palette.concat());
        bytes.extend(colors);
        bytes.extend(mask);
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{bitmap, png, png_of};
    use super::*;

    const BLUE: [u8; 4] = [255, 0, 0, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];
    const RED: [u8; 4] = [0, 0, 255, 255];
    const CLEAR_RED: [u8; 4] = [0, 0, 255, 0];

    /// What the bitmap shows: its sides and its pixels, the highest row first.
    fn shown(bytes: &[u8]) -> (u32, u32, Vec<[u8; 4]>) {
        let pixels = decoded(bytes).expect("it is a picture");
        (pixels.width, pixels.height, pixels.bgra.as_chunks::<4>().0.to_vec())
    }

    #[test]
    fn a_bitmap_of_any_depth_shows_its_colors_where_its_mask_lets_it() {
        // Two rows of two pixels: green and blue over red and what would be red, if the mask didn't hide it.
        let expected = (2, 2, vec![GREEN, BLUE, RED, CLEAR_RED]);
        let mask = [0b0100_0000, 0, 0, 0, 0, 0, 0, 0];
        let palette = [[0, 0, 255, 0], [0, 255, 0, 0], [255, 0, 0, 0]];
        let depths = [
            (4, vec![0x00, 0, 0, 0, 0x12, 0, 0, 0]),
            (8, vec![0, 0, 0, 0, 1, 2, 0, 0]),
            (16, vec![0x00, 0x7C, 0x00, 0x7C, 0xE0, 0x03, 0x1F, 0x00]),
            (24, vec![0, 0, 255, 0, 0, 255, 0, 0, 0, 255, 0, 255, 0, 0, 0, 0]),
            (32, vec![0, 0, 255, 0, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 0]),
        ];
        for (depth, colors) in depths {
            let palette = if depth <= 8 { palette.as_slice() } else { &[] };
            let bytes = bitmap((2, 2), depth, palette, &colors, &mask);
            assert_eq!(shown(&bytes), expected, "{depth} bits");
        }
        // Black and white, nine pixels wide: the ninth is in the next byte.
        let stripes = bitmap(
            (9, 1),
            1,
            &[[0, 0, 0, 0], [255, 255, 255, 0]],
            &[0b1010_1010, 0b1000_0000, 0, 0],
            &[0; 4],
        );
        let (_, _, pixels) = shown(&stripes);
        let white: Vec<bool> = pixels.iter().map(|pixel| *pixel == [255; 4]).collect();
        assert_eq!(white, [true, false, true, false, true, false, true, false, true]);
    }

    /// Issue #147.
    #[test]
    fn what_turns_round_the_page_under_a_pointer_is_black() {
        const CLEAR: [u8; 4] = [0; 4];
        const WHITE: [u8; 4] = [255; 4];
        const BLACK: [u8; 4] = [0, 0, 0, 255];
        // White, black, what is hidden, and what turns round.
        let bytes = bitmap(
            (4, 1),
            1,
            &[[0, 0, 0, 0], [255, 255, 255, 0]],
            &[0b1001_0000, 0, 0, 0],
            &[0b0011_0000, 0, 0, 0],
        );
        let pointer = decoded_pointer(&bytes).expect("it is a picture");
        assert_eq!(pointer.bgra.as_chunks::<4>().0, [WHITE, BLACK, CLEAR, BLACK]);
        // An icon has nothing there.
        assert_eq!(shown(&bytes).2, [WHITE, BLACK, CLEAR, [255, 255, 255, 0]]);
    }

    #[test]
    fn a_bitmap_that_says_how_opaque_it_is_goes_by_that() {
        let half = [0, 0, 255, 128, 255, 0, 0, 255];
        // Its mask would hide it all.
        let bytes = bitmap((2, 1), 32, &[], &half, &[0xFF; 4]);
        assert_eq!(shown(&bytes), (2, 1, vec![[0, 0, 255, 128], BLUE]));
        // And one that ends before its mask has nothing hidden.
        let bytes = bitmap((2, 1), 32, &[], &[0, 0, 255, 0, 255, 0, 0, 0], &[]);
        assert_eq!(shown(&bytes), (2, 1, vec![RED, BLUE]));
    }

    #[test]
    fn a_png_shows_its_colors() {
        assert_eq!(shown(&png(2, [255, 0, 0, 128])), (2, 2, vec![[0, 0, 255, 128]; 4]));
        let gray = png_of(1, png::ColorType::Grayscale, &[90]);
        assert_eq!(shown(&gray), (1, 1, vec![[90, 90, 90, 255]]));
        let opaque = png_of(1, png::ColorType::Rgb, &[255, 0, 0]);
        assert_eq!(shown(&opaque), (1, 1, vec![RED]));
    }

    #[test]
    fn what_is_no_picture_has_no_pixels() {
        let whole = bitmap((2, 2), 32, &[], &[200; 16], &[0; 8]);
        assert!(decoded(&whole).is_some());
        // Cut off before its last row of colors.
        assert!(decoded(&whole[..55]).is_none());
        for (at, value) in [
            (0, 12),
            (4, 0),
            (4, LONGEST + 1),
            (8, 1),
            (8, u32::MAX),
            (12, 7 << 16),
            (16, 1),
        ] {
            let mut broken = whole.clone();
            broken[at..at + 4].copy_from_slice(&value.to_le_bytes());
            assert!(decoded(&broken).is_none(), "{value} at {at}");
        }
        assert!(decoded(&png(8, [1, 2, 3, 4])[..40]).is_none());
        assert!(decoded(&png(LONGEST + 1, [0; 4])).is_none());
        assert!(decoded(b"").is_none());
    }
}
