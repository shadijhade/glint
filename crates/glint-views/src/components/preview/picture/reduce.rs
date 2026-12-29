//! Making a picture smaller before the GPU has it: each block of its pixels becomes one, their average.
//!
//! The GPU draws a large picture small by looking at a few of its pixels and passing over the rest, which breaks fine
//! lines, and it has to hold all of them to do so.

use gpui_kit::RenderImage;
use image::{DynamicImage, Frame, RgbaImage};

/// A picture's pixels as GPUI takes them.
pub(super) struct Reduced {
    /// Blue, green, red and how opaque, in that order, whatever the buffer's type says.
    pub bgra: RgbaImage,
    /// Some of it is see-through.
    pub see_through: bool,
}

impl Reduced {
    /// `picture` with each block of `by` x `by` of its pixels averaged into one. The blocks at its right and bottom
    /// edges are what is left of it. `None` when its pixels don't fill the size it says it has.
    pub(super) fn of(picture: DynamicImage, by: u32) -> Option<Self> {
        let (width, height) = (picture.width(), picture.height());
        // A block has no more to it than the picture.
        let by = by.min(width.max(height)).max(1);
        let (across, step) = (usize::try_from(width).ok()?, usize::try_from(by).ok()?);
        // What most pictures are is read as it is; the rest are made into that first.
        let (bgra, see_through) = match picture {
            DynamicImage::ImageRgb8(p) => blocks(p.as_raw(), across, step, |[r, g, b]| [b, g, r, 255]),
            DynamicImage::ImageLuma8(p) => blocks(p.as_raw(), across, step, |[l]| [l, l, l, 255]),
            p => blocks(p.into_rgba8().as_raw(), across, step, |[r, g, b, a]| [b, g, r, a]),
        };
        Some(Self {
            bgra: RgbaImage::from_raw(width.div_ceil(by), height.div_ceil(by), bgra)?,
            see_through,
        })
    }
}

/// `picture` with half as many pixels each way, each of them the average of four. `None` when it has none.
pub(in crate::components::preview) fn halved(picture: &RenderImage) -> Option<RenderImage> {
    let size = picture.size(0);
    let (width, height) = (u32::try_from(size.width.0).ok()?, u32::try_from(size.height.0).ok()?);
    let (bgra, _) = blocks(picture.as_bytes(0)?, usize::try_from(width).ok()?, 2, |bgra| bgra);
    let halved = RgbaImage::from_raw(width.div_ceil(2), height.div_ceil(2), bgra)?;
    Some(RenderImage::new([Frame::new(halved)]))
}

/// The blocks of `by` x `by` of `pixels`, each averaged into one, and whether any pixel is see-through. `pixels` are
/// rows of `width`, `N` bytes to a pixel, which `bgra` puts in GPUI's order.
///
/// A color counts for as much as it is opaque, or what is invisible would tint the edge of what isn't.
fn blocks<const N: usize>(
    pixels: &[u8],
    width: usize,
    by: usize,
    bgra: impl Fn([u8; N]) -> [u8; 4],
) -> (Vec<u8>, bool) {
    let mut least_opaque = u8::MAX;
    if by == 1 {
        let pixels = pixels.as_chunks::<N>().0.iter().map(|pixel| {
            let pixel = bgra(*pixel);
            least_opaque &= pixel[3];
            pixel
        });
        let pixels: Vec<_> = pixels.collect();
        return (pixels.into_flattened(), least_opaque < u8::MAX);
    }
    let row = width * N;
    if row == 0 {
        return (Vec::new(), false);
    }
    let mut sums = vec![[0_usize; 4]; width.div_ceil(by)];
    let mut out = Vec::with_capacity(sums.len() * pixels.len().div_ceil(row * by));
    for band in pixels.chunks(row * by) {
        sums.fill([0; 4]);
        for row in band.chunks_exact(row) {
            for (sum, run) in sums.iter_mut().zip(row.chunks(by * N)) {
                for pixel in run.as_chunks::<N>().0 {
                    let [blue, green, red, opaque] = bgra(*pixel);
                    least_opaque &= opaque;
                    let weight = usize::from(opaque);
                    sum[0] += usize::from(blue) * weight;
                    sum[1] += usize::from(green) * weight;
                    sum[2] += usize::from(red) * weight;
                    sum[3] += weight;
                }
            }
        }
        let tall = band.len() / row;
        for (at, &[blue, green, red, weight]) in sums.iter().enumerate() {
            let count = by.min(width - at * by) * tall;
            out.push([
                mean(blue, weight),
                mean(green, weight),
                mean(red, weight),
                mean(weight, count),
            ]);
        }
    }
    (out.into_flattened(), least_opaque < u8::MAX)
}

/// `sum` shared by `of`, rounded; nothing shared by nothing is nothing. An average of bytes is a byte.
fn mean(sum: usize, of: usize) -> u8 {
    if of == 0 {
        return 0;
    }
    u8::try_from((sum + of / 2) / of).unwrap_or(u8::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GrayImage, Luma, Rgb, RgbImage, Rgba};

    fn reduced(picture: impl Into<DynamicImage>, by: u32) -> (RgbaImage, bool) {
        let reduced = Reduced::of(picture.into(), by).expect("its pixels fill it");
        (reduced.bgra, reduced.see_through)
    }

    #[test]
    fn a_picture_kept_at_its_size_has_the_same_pixels_in_gpuis_order() {
        let (bgra, see_through) = reduced(RgbImage::from_pixel(3, 2, Rgb([1, 2, 3])), 1);
        assert_eq!(bgra.dimensions(), (3, 2));
        assert!(bgra.pixels().all(|pixel| pixel.0 == [3, 2, 1, 255]));
        assert!(!see_through);
        // What is invisible keeps the color the file gives it.
        let (bgra, see_through) = reduced(RgbaImage::from_pixel(2, 2, Rgba([1, 2, 3, 0])), 1);
        assert!(bgra.pixels().all(|pixel| pixel.0 == [3, 2, 1, 0]));
        assert!(see_through);
    }

    #[test]
    fn each_block_is_its_average_and_the_last_ones_are_what_is_left() {
        // 5 x 3 in blocks of two: columns of 2, 2 and 1, rows of 2 and 1.
        let picture = GrayImage::from_fn(5, 3, |x, y| Luma([u8::try_from(10 * x + y).expect("a byte")]));
        let (bgra, _) = reduced(picture, 2);
        assert_eq!(bgra.dimensions(), (3, 2));
        let gray: Vec<u8> = bgra.pixels().map(|pixel| pixel.0[0]).collect();
        // (0 + 10 + 1 + 11) / 4 = 5.5, rounded up.
        assert_eq!(gray, [6, 26, 41, 7, 27, 42]);
        assert!(bgra.pixels().all(|pixel| pixel.0[3] == 255));
    }

    #[test]
    fn a_picture_that_gpui_has_is_halved_in_its_own_order() {
        let column = |x| if x < 2 { [10, 20, 30, 255] } else { [90, 80, 70, 255] };
        let picture = RgbaImage::from_fn(3, 3, |x, _| Rgba(column(x)));
        let halved = halved(&RenderImage::new([Frame::new(picture)])).expect("it has pixels");
        assert_eq!(halved.size(0).map(i32::from), gpui_kit::size(2, 2));
        let row = [column(0), column(2)].concat();
        assert_eq!(halved.as_bytes(0), Some(row.repeat(2).as_slice()));
    }

    #[test]
    fn what_is_invisible_doesnt_tint_what_isnt() {
        let picture = RgbaImage::from_fn(2, 1, |x, _| {
            Rgba(if x == 0 { [200, 100, 50, 255] } else { [0, 255, 0, 0] })
        });
        let (bgra, see_through) = reduced(picture, 2);
        assert_eq!(bgra.get_pixel(0, 0).0, [50, 100, 200, 128]);
        assert!(see_through);
        let (bgra, _) = reduced(RgbaImage::from_pixel(2, 2, Rgba([9, 9, 9, 0])), 2);
        assert_eq!(
            bgra.get_pixel(0, 0).0,
            [0; 4],
            "nothing of it shows, so it has no color"
        );
    }

    #[test]
    fn one_see_through_pixel_among_millions_is_found() {
        let mut picture = RgbaImage::from_pixel(301, 203, Rgba([0, 0, 0, 255]));
        assert!(!reduced(picture.clone(), 1).1);
        assert!(!reduced(picture.clone(), 7).1);
        picture.put_pixel(300, 202, Rgba([0, 0, 0, 254]));
        // It is lost in its block's average, and still makes the picture one that something shows through.
        assert!(reduced(picture.clone(), 1).1);
        assert!(reduced(picture, 7).1);
    }

    #[test]
    fn a_block_larger_than_the_picture_is_all_of_it() {
        for by in [3, 100, u32::MAX] {
            let (bgra, _) = reduced(RgbImage::from_pixel(3, 2, Rgb([7, 7, 7])), by);
            assert_eq!(bgra.dimensions(), (1, 1));
            assert_eq!(bgra.get_pixel(0, 0).0, [7, 7, 7, 255]);
        }
    }

    #[test]
    fn a_picture_of_nothing_is_one_of_nothing() {
        for by in [0, 1, 2] {
            assert_eq!(reduced(RgbImage::new(0, 0), by).0.dimensions(), (0, 0));
            assert_eq!(reduced(RgbImage::new(0, 5), by).0.width(), 0);
        }
    }

    #[test]
    fn a_picture_of_more_than_eight_bits_a_color_is_made_into_one_first() {
        let deep = DynamicImage::ImageRgb16(image::ImageBuffer::from_pixel(4, 4, Rgb([0xFFFF, 0x8080, 0])));
        let (bgra, see_through) = reduced(deep, 4);
        assert_eq!(bgra.get_pixel(0, 0).0, [0, 0x80, 255, 255]);
        assert!(!see_through);
    }
}
