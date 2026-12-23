//! What is done with the pixels of a picture. Each row by itself, on all of the PC's cores.

use super::plan::Planned;
use crate::thumbs::Pixels;
use glint_model::num::{nearest_f32, saturating_i32, saturating_u8, saturating_u32, usize_from_u64};
use glint_model::plugins::picture::{Flip, Size, Step};
use rayon::prelude::*;
use std::collections::VecDeque;
use std::sync::Arc;

/// Its blue, green, red and alpha.
type Pixel = [u8; 4];

/// How many rows are made one after another, where each needs what the last one did.
const BAND: usize = 64;

/// How many pixels a processor reads at once.
const LINE: usize = 16;

/// A side up to which each pixel of a picture is seen.
const SMALL: u32 = 32;

/// What becomes of `picture` with `step`, done as it is `planned`. `over` is the picture that is put over it then.
pub(super) fn done(picture: Arc<Pixels>, step: &Step, planned: Planned, over: Option<&Pixels>) -> Arc<Pixels> {
    let Planned { scale, size, .. } = planned;
    let at = |place: u32, most: u32| saturating_u32((f64::from(place) * scale).round()).min(most);
    let from = &*picture;
    Arc::new(match step {
        Step::Fit(_) | Step::Resize(_) => return fitted(picture, size),
        Step::Crop { x, y, .. } => {
            let x = at(*x, from.width.saturating_sub(size.width));
            let y = at(*y, from.height.saturating_sub(size.height));
            cropped(from, (x, y), size)
        }
        Step::Turn(quarters) => turned(from, *quarters),
        Step::Flip(way) => flipped(from, *way),
        Step::Adjust {
            brightness,
            contrast,
            saturation,
        } => adjusted(from, *brightness, *contrast, *saturation),
        // Seen small, an edge has as much less of it.
        Step::Sharpen(amount) => sharpened(from, amount * nearest_f32(scale.min(1.0))),
        Step::On(_, color) => on(from, size, *color),
        Step::Put { x, y, solid, .. } => {
            let mut picture = Arc::unwrap_or_clone(picture);
            if let Some(over) = over {
                let place = [*x, *y].map(|place| saturating_i32((f64::from(place) * scale).round()));
                put(&mut picture, over, place, *solid);
            }
            picture
        }
    })
}

/// `picture` in this `size`. When it has that but for a pixel each way, as two ways to round can differ, nothing is
/// blurred for it.
pub(super) fn fitted(picture: Arc<Pixels>, size: Size) -> Arc<Pixels> {
    if (picture.width, picture.height) == (size.width, size.height) {
        picture
    } else if is_nearly(&picture, size) && picture.width.min(picture.height) > SMALL {
        Arc::new(trimmed(&picture, size))
    } else {
        Arc::new(resized(&picture, size))
    }
}

/// `picture` on white, for a file in which nothing is see-through. One that isn't stays as it is.
pub(super) fn on_white(picture: Pixels) -> Pixels {
    if is_opaque(&picture) {
        return picture;
    }
    let size = Size {
        width: picture.width,
        height: picture.height,
    };
    on(&picture, size, [255; 3])
}

/// Whether nothing of `picture` is see-through.
pub(super) fn is_opaque(picture: &Pixels) -> bool {
    pixels(picture).iter().all(|[.., alpha]| *alpha == 255)
}

/// `picture` in another size. Each new pixel is made of those around its place, by a curve that keeps edges clear.
pub(super) fn resized(picture: &Pixels, to: Size) -> Pixels {
    if (picture.width, picture.height) == (to.width, to.height) {
        return picture.clone();
    }
    let across = parts(picture.width, to.width);
    let down = parts(picture.height, to.height);
    let width = side(to.width);
    let mut bgra = vec![0; width * side(to.height) * 4];
    bgra.par_chunks_mut(width * 4 * BAND)
        .enumerate()
        .for_each(|(band, rows)| {
            // The rows that the next ones are made of, each as wide as they get already.
            let mut made: VecDeque<(usize, Vec<[f32; 4]>)> = VecDeque::new();
            let mut sums = vec![[0.0; 4]; width];
            for (part, out) in down[band * BAND..].iter().zip(rows.chunks_mut(width * 4)) {
                while made.front().is_some_and(|(at, _)| *at < part.from) {
                    made.pop_front();
                }
                let next = made.back().map_or(part.from, |(at, _)| at + 1);
                made.extend((next..part.from + part.weights.len()).map(|at| (at, narrowed(row(picture, at), &across))));
                sums.fill([0.0; 4]);
                for ((_, made), weight) in made.iter().zip(&part.weights) {
                    for (sum, pixel) in sums.iter_mut().zip(made) {
                        add(sum, *pixel, *weight);
                    }
                }
                for (out, sum) in out.as_chunks_mut::<4>().0.iter_mut().zip(&sums) {
                    *out = pixel_of(*sum);
                }
            }
        });
    Pixels {
        width: to.width,
        height: to.height,
        bgra,
    }
}

/// Which pixels of a line one of a new line is made of.
#[derive(Debug, PartialEq)]
struct Part {
    from: usize,
    /// How much of each. All together they are 1.
    weights: Vec<f32>,
}

/// What each pixel of a line is made of when one that has `from` gets `to`.
fn parts(from: u32, to: u32) -> Vec<Part> {
    let ratio = f64::from(from) / f64::from(to.max(1));
    // A pixel of a line that gets shorter is made of all that it stands for.
    let wide = ratio.max(1.0);
    let part = |at: u32| {
        let middle = (f64::from(at) + 0.5) * ratio;
        let first = saturating_u32((middle - 2.0 * wide).floor()).min(from.saturating_sub(1));
        let end = saturating_u32((middle + 2.0 * wide).ceil()).clamp(first + 1, from.max(1));
        let weights = (first..end).map(|pixel| weight((f64::from(pixel) + 0.5 - middle) / wide));
        let weights = weights.collect::<Vec<_>>();
        let all: f64 = weights.iter().sum();
        Part {
            from: side(first),
            weights: weights.iter().map(|weight| nearest_f32(weight / all)).collect(),
        }
    };
    (0..to).map(part).collect()
}

/// How much something counts that is this `far` away (the curve of Catmull and Rom).
fn weight(far: f64) -> f64 {
    let far = far.abs();
    if far < 1.0 {
        (1.5 * far - 2.5) * far * far + 1.0
    } else if far < 2.0 {
        ((2.5 - 0.5 * far) * far - 4.0) * far + 2.0
    } else {
        0.0
    }
}

/// A row of pixels in another width, with each color as strong as it is opaque.
fn narrowed(row: &[Pixel], across: &[Part]) -> Vec<[f32; 4]> {
    let strong = |[blue, green, red, alpha]: &Pixel| {
        let opaque = f32::from(*alpha) / 255.0;
        [blue, green, red]
            .map(|color| f32::from(*color) * opaque)
            .into_iter()
            .chain([f32::from(*alpha)])
    };
    let mut whole = vec![[0.0; 4]; row.len()];
    for (whole, pixel) in whole.iter_mut().zip(row) {
        for (to, from) in whole.iter_mut().zip(strong(pixel)) {
            *to = from;
        }
    }
    let made = across.iter().map(|part| {
        let mut sum = [0.0; 4];
        for (pixel, weight) in whole[part.from..].iter().zip(&part.weights) {
            add(&mut sum, *pixel, *weight);
        }
        sum
    });
    made.collect()
}

/// Adds so much of `pixel` to `sum`.
fn add(sum: &mut [f32; 4], pixel: [f32; 4], weight: f32) {
    for (sum, color) in sum.iter_mut().zip(pixel) {
        *sum += color * weight;
    }
}

/// The pixel whose colors are as strong as it is opaque.
fn pixel_of([blue, green, red, alpha]: [f32; 4]) -> Pixel {
    let alpha = alpha.clamp(0.0, 255.0);
    if alpha < 0.5 {
        return [0; 4];
    }
    let color = |strong: f32| saturating_u8((strong * 255.0 / alpha).round());
    [color(blue), color(green), color(red), saturating_u8(alpha.round())]
}

/// Whether `picture` has this `size` but for a pixel each way.
fn is_nearly(picture: &Pixels, size: Size) -> bool {
    picture.width.abs_diff(size.width) <= 1 && picture.height.abs_diff(size.height) <= 1
}

/// `picture` with a row or a column less at its end, or with the last one twice.
fn trimmed(picture: &Pixels, to: Size) -> Pixels {
    let (last, bottom) = (
        side(picture.width).saturating_sub(1),
        side(picture.height).saturating_sub(1),
    );
    drawn(to, |y, out| {
        let from = row(picture, y.min(bottom));
        for (x, out) in out.iter_mut().enumerate() {
            *out = from[x.min(last)];
        }
    })
}

/// The part of `picture` that begins at `x` and `y`. It is all inside.
fn cropped(picture: &Pixels, (x, y): (u32, u32), size: Size) -> Pixels {
    let (x, y) = (side(x), side(y));
    drawn(size, |down, out| {
        let from = &row(picture, y + down)[x..];
        out.copy_from_slice(&from[..out.len()]);
    })
}

/// `picture` turned to the right by so many quarters.
pub(super) fn turned(picture: &Pixels, quarters: u8) -> Pixels {
    let (width, height) = (side(picture.width), side(picture.height));
    let quarters = quarters % 4;
    if quarters.is_multiple_of(2) {
        let size = Size {
            width: picture.width,
            height: picture.height,
        };
        return drawn(size, |y, out| {
            if quarters == 0 {
                out.copy_from_slice(row(picture, y));
            } else {
                let from = row(picture, height - 1 - y);
                out.iter_mut()
                    .zip(from.iter().rev())
                    .for_each(|(out, from)| *out = *from);
            }
        });
    }
    let mut bgra = vec![0; width * height * 4];
    // The rows become columns: a few at once, or each pixel would be fetched from memory by itself.
    bgra.par_chunks_mut(height * 4 * LINE)
        .enumerate()
        .for_each(|(band, rows)| {
            let count = rows.len() / (height * 4);
            let (out, _) = rows.as_chunks_mut::<4>();
            for y in 0..height {
                let from = row(picture, y);
                for at in 0..count {
                    let column = band * LINE + at;
                    if quarters == 1 {
                        out[at * height + height - 1 - y] = from[column];
                    } else {
                        out[at * height + y] = from[width - 1 - column];
                    }
                }
            }
        });
    Pixels {
        width: picture.height,
        height: picture.width,
        bgra,
    }
}

/// `picture` in a mirror.
fn flipped(picture: &Pixels, way: Flip) -> Pixels {
    let height = side(picture.height);
    let size = Size {
        width: picture.width,
        height: picture.height,
    };
    drawn(size, |y, out| match way {
        Flip::UpsideDown => out.copy_from_slice(row(picture, height - 1 - y)),
        Flip::Sideways => {
            let from = row(picture, y).iter().rev();
            out.iter_mut().zip(from).for_each(|(out, from)| *out = *from);
        }
    })
}

/// `picture` in another light. Each of the three is from -1 to 1, and 0 changes nothing.
fn adjusted(picture: &Pixels, brightness: f32, contrast: f32, saturation: f32) -> Pixels {
    use std::f64::consts::FRAC_PI_4;
    // Black stays black, white stays white, and what is between them gets brighter or darker.
    let power = 4.0_f64.powf(-f64::from(brightness));
    // What is brighter than the middle gets brighter, and what is darker darker. All is gray with none of it.
    let steep = (f64::from(contrast + 1.0) * FRAC_PI_4).tan().clamp(0.0, 255.0);
    let light: Vec<u8> = (0..=u8::MAX)
        .map(|color| {
            let bright = (f64::from(color) / 255.0).powf(power);
            saturating_u8((((bright - 0.5) * steep + 0.5) * 255.0).round())
        })
        .collect();
    let strong = saturating_i32(((saturation + 1.0) * 256.0).round());
    let size = Size {
        width: picture.width,
        height: picture.height,
    };
    drawn(size, |y, out| {
        for (out, [colors @ .., alpha]) in out.iter_mut().zip(row(picture, y)) {
            let [blue, green, red] = colors.map(|color| light[usize::from(color)]);
            // As bright as an eye sees the three.
            let gray = (19 * i32::from(blue) + 183 * i32::from(green) + 54 * i32::from(red)) >> 8;
            let color = |color: u8| byte(gray + (((i32::from(color) - gray) * strong) >> 8));
            *out = if strong == 256 {
                [blue, green, red, *alpha]
            } else {
                [color(blue), color(green), color(red), *alpha]
            };
        }
    })
}

/// `picture` with clearer edges, by a part from 0 to 1: each pixel gets further from what is around it.
fn sharpened(picture: &Pixels, amount: f32) -> Pixels {
    let (last, bottom) = (
        side(picture.width).saturating_sub(1),
        side(picture.height).saturating_sub(1),
    );
    let strong = i64::from(saturating_i32((amount * 2.0 * 256.0).round()));
    let size = Size {
        width: picture.width,
        height: picture.height,
    };
    drawn(size, |y, out| {
        let around = [y.saturating_sub(1), y, (y + 1).min(bottom)].map(|y| row(picture, y));
        for (x, (out, pixel)) in out.iter_mut().zip(around[1]).enumerate() {
            let columns = [x.saturating_sub(1), x, (x + 1).min(last)];
            let (mut sums, mut opaque) = ([0_i64; 3], 0_i64);
            for (row, high) in around.iter().zip([1, 2, 1]) {
                for (x, wide) in columns.iter().zip([1, 2, 1]) {
                    let [colors @ .., alpha] = row[*x];
                    let part = high * wide * i64::from(alpha);
                    for (sum, color) in sums.iter_mut().zip(colors) {
                        *sum += part * i64::from(color);
                    }
                    opaque += part;
                }
            }
            *out = *pixel;
            if opaque > 0 {
                for (out, sum) in out.iter_mut().zip(sums) {
                    let color = i64::from(*out);
                    // In 256ths, as what is around is often less than one step away.
                    let away = color * 256 - sum * 256 / opaque;
                    let sharp = color + ((away * strong) >> 16);
                    *out = byte(i32::try_from(sharp).unwrap_or(0));
                }
            }
        }
    })
}

/// `picture` in the middle of a ground of this `size` and color: its red, green and blue.
fn on(picture: &Pixels, size: Size, [red, green, blue]: [u8; 3]) -> Pixels {
    let mut ground = drawn(size, |_, out| out.fill([blue, green, red, 255]));
    let middle = |all: u32, part: u32| saturating_i32((f64::from(all) - f64::from(part)) / 2.0);
    let place = [middle(size.width, picture.width), middle(size.height, picture.height)];
    put(&mut ground, picture, place, 1.0);
    ground
}

/// Puts `over` over `picture`, so many pixels from its left and from its top, and as `solid` as a part from 0 to 1.
fn put(picture: &mut Pixels, over: &Pixels, [x, y]: [i32; 2], solid: f32) {
    let solid = saturating_u32((solid * 256.0).round()).min(256);
    let (across, down) = (
        shared(picture.width, x, over.width),
        shared(picture.height, y, over.height),
    );
    let width = side(picture.width).max(1) * 4;
    let rows = picture.bgra.par_chunks_mut(width).enumerate();
    rows.skip(down.under).take(down.count).for_each(|(at, under)| {
        let over = &row(over, at - down.under + down.over)[across.over..];
        let under = &mut under.as_chunks_mut::<4>().0[across.under..];
        for (under, over) in under.iter_mut().zip(over).take(across.count) {
            *under = blended(*under, *over, solid);
        }
    });
}

/// What a line and another that is put over it have in common.
#[derive(Debug, PartialEq, Eq)]
struct Shared {
    /// Where that begins in the one below, and where in the other.
    under: usize,
    over: usize,
    count: usize,
}

/// What a line of `under` pixels has in common with one of `over` that is put at the place `at` of it.
fn shared(under: u32, at: i32, over: u32) -> Shared {
    let (under, at, over) = (i64::from(under), i64::from(at), i64::from(over));
    let (begin, end) = (at.clamp(0, under), (at + over).clamp(0, under));
    let count = |count: i64| usize::try_from(count).unwrap_or(0);
    Shared {
        under: count(begin),
        over: count(begin - at),
        count: count(end - begin),
    }
}

/// The pixel that is seen when `over` is over `under`, and `solid` of 256.
fn blended(under: Pixel, over: Pixel, solid: u32) -> Pixel {
    let [colors @ .., alpha] = over;
    let opaque = (u32::from(alpha) * solid + 128) >> 8;
    if opaque == 0 {
        return under;
    }
    // What is still to be seen of the one below.
    let left = (u32::from(under[3]) * (255 - opaque) + 127) / 255;
    let all = opaque + left;
    let mut seen = [0, 0, 0, u8::try_from(all).unwrap_or(u8::MAX)];
    for (seen, (over, under)) in seen.iter_mut().zip(colors.into_iter().zip(under)) {
        let color = (u32::from(over) * opaque + u32::from(under) * left + all / 2) / all;
        *seen = u8::try_from(color).unwrap_or(u8::MAX);
    }
    seen
}

/// A picture of this `size`, each row of which `fills` makes, given which it is.
fn drawn(size: Size, fills: impl Fn(usize, &mut [Pixel]) + Sync) -> Pixels {
    let width = side(size.width) * 4;
    let mut bgra = vec![0; width * side(size.height)];
    let rows = bgra.par_chunks_mut(width.max(1)).enumerate();
    rows.for_each(|(y, row)| fills(y, row.as_chunks_mut::<4>().0));
    Pixels {
        width: size.width,
        height: size.height,
        bgra,
    }
}

/// The pixels of `picture`, row after row.
fn pixels(picture: &Pixels) -> &[Pixel] {
    picture.bgra.as_chunks::<4>().0
}

/// The row `y` of `picture`.
fn row(picture: &Pixels, y: usize) -> &[Pixel] {
    let width = side(picture.width);
    &pixels(picture)[y * width..][..width]
}

/// `number` as a color, or the nearest there is.
fn byte(number: i32) -> u8 {
    u8::try_from(number.clamp(0, 255)).unwrap_or(u8::MAX)
}

/// A side, or a place along it.
fn side(length: u32) -> usize {
    usize_from_u64(length.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn size(width: u32, height: u32) -> Size {
        Size { width, height }
    }

    /// A picture that is so wide and has these pixels.
    fn picture(width: u32, pixels: &[Pixel]) -> Pixels {
        Pixels {
            width,
            height: u32::try_from(pixels.len()).expect("a small one") / width,
            bgra: pixels.concat(),
        }
    }

    /// The same of gray pixels that nothing is seen through.
    fn grays(width: u32, grays: &[u8]) -> Pixels {
        let pixels: Vec<Pixel> = grays.iter().map(|gray| [*gray, *gray, *gray, 255]).collect();
        picture(width, &pixels)
    }

    /// The first color of each pixel.
    fn blues(picture: &Pixels) -> Vec<u8> {
        pixels(picture).iter().map(|pixel| pixel[0]).collect()
    }

    #[test]
    fn a_picture_is_turned_mirrored_and_cut() {
        // 1 2 3
        // 4 5 6
        let six = grays(3, &[1, 2, 3, 4, 5, 6]);
        for (quarters, width, expected) in [
            (0, 3, [1, 2, 3, 4, 5, 6]),
            (1, 2, [4, 1, 5, 2, 6, 3]),
            (2, 3, [6, 5, 4, 3, 2, 1]),
            (3, 2, [3, 6, 2, 5, 1, 4]),
        ] {
            let turned = turned(&six, quarters);
            assert_eq!((turned.width, blues(&turned)), (width, expected.to_vec()), "{quarters}");
        }
        assert_eq!(blues(&flipped(&six, Flip::Sideways)), [3, 2, 1, 6, 5, 4]);
        assert_eq!(blues(&flipped(&six, Flip::UpsideDown)), [4, 5, 6, 1, 2, 3]);
        assert_eq!(cropped(&six, (1, 1), size(2, 1)), grays(2, &[5, 6]));
        // One that is large enough for more than one go.
        let wide = drawn(size(50, 40), |y, out| {
            for (x, out) in out.iter_mut().enumerate() {
                *out = [byte(i32::try_from(x * 3 + y).expect("a small one")), 0, 0, 255];
            }
        });
        let four = (0..4).fold(wide.clone(), |picture, _| turned(&picture, 1));
        assert_eq!(four, wide);
        assert_eq!(turned(&turned(&wide, 1), 3), wide);
        assert_eq!(
            turned(&wide, 2),
            flipped(&flipped(&wide, Flip::Sideways), Flip::UpsideDown)
        );
    }

    #[test]
    fn a_picture_in_another_size_shows_the_same() {
        // One color stays that color, and nothing gets see-through.
        let plain = grays(7, &[90; 35]);
        for to in [size(3, 2), size(70, 1), size(7, 200), size(1, 1)] {
            let made = resized(&plain, to);
            assert_eq!((made.width, made.height), (to.width, to.height));
            assert!(pixels(&made).iter().all(|pixel| *pixel == [90, 90, 90, 255]), "{to:?}");
        }
        assert_eq!(resized(&plain, size(7, 5)), plain);
        // An edge stays where it is.
        let edge = blues(&resized(&grays(4, &[0, 0, 200, 200]), size(8, 1)));
        assert!(edge[..4].iter().all(|gray| *gray < 100) && edge[4..].iter().all(|gray| *gray > 100));
        // What isn't seen doesn't color what is.
        let half = resized(&picture(2, &[[0, 0, 200, 255], [0, 255, 0, 0]]), size(1, 1));
        assert_eq!(pixels(&half), [[0, 0, 200, 128]]);
    }

    #[test]
    fn each_pixel_of_a_new_line_is_made_of_those_around_its_place() {
        for (from, to) in [(1, 1), (1, 9), (9, 1), (100, 33), (33, 100), (5000, 3)] {
            let parts = parts(from, to);
            assert_eq!(parts.len(), side(to));
            for part in &parts {
                let sum: f32 = part.weights.iter().sum();
                assert!((sum - 1.0).abs() < 1e-3, "{from} to {to}: {sum}");
                assert!(part.from + part.weights.len() <= side(from), "{from} to {to}");
            }
        }
        // A pixel in its own place counts alone.
        assert!((weight(0.0) - 1.0).abs() < 1e-9 && weight(1.0).abs() < 1e-9 && weight(2.0).abs() < 1e-9);
    }

    #[test]
    fn a_pixel_more_or_less_is_no_reason_to_blur_a_picture() {
        let six = grays(3, &[1, 2, 3, 4, 5, 6]);
        assert!(is_nearly(&six, size(4, 1)) && !is_nearly(&six, size(5, 2)));
        assert_eq!(trimmed(&six, size(4, 1)), grays(4, &[1, 2, 3, 3]));
        assert_eq!(trimmed(&six, size(2, 3)), grays(2, &[1, 2, 4, 5, 4, 5]));
    }

    #[test]
    fn light_and_colors_change_as_far_as_they_are_told() {
        let colors = picture(3, &[[10, 100, 200, 255], [0, 0, 0, 255], [255, 255, 255, 7]]);
        assert_eq!(adjusted(&colors, 0.0, 0.0, 0.0), colors);
        // Black and white stay.
        let bright = adjusted(&colors, 0.5, 0.0, 0.0);
        assert_eq!(bright.bgra[..4], [50, 160, 226, 255]);
        assert_eq!(bright.bgra[4..], colors.bgra[4..]);
        assert!(adjusted(&colors, -0.5, 0.0, 0.0).bgra[2] < 200);
        // Without contrast all is gray, and with all of it there is nothing between dark and bright.
        assert_eq!(adjusted(&colors, 0.0, -1.0, 0.0).bgra[..4], [128, 128, 128, 255]);
        assert_eq!(adjusted(&colors, 0.0, 1.0, 0.0).bgra[..4], [0, 0, 255, 255]);
        // Without colors each pixel is as bright as it was.
        assert_eq!(adjusted(&colors, 0.0, 0.0, -1.0).bgra[..4], [114, 114, 114, 255]);
        let strong = adjusted(&colors, 0.0, 0.0, 0.5);
        assert!(strong.bgra[0] == 0 && strong.bgra[2] > 200);
        assert_eq!(strong.bgra[4..], colors.bgra[4..]);
    }

    #[test]
    fn a_sharper_picture_has_clearer_edges_and_the_same_colors() {
        let edge = grays(4, &[100, 100, 150, 150]);
        let sharp = sharpened(&edge, 0.5);
        assert_eq!(blues(&sharp), [100, 87, 162, 150]);
        assert_eq!(sharpened(&edge, 0.0), edge);
        // What can't be seen isn't an edge.
        let lone = picture(2, &[[100, 100, 100, 255], [0, 0, 0, 0]]);
        assert_eq!(sharpened(&lone, 1.0), lone);
    }

    #[test]
    fn a_picture_is_put_over_another() {
        let ground = grays(3, &[10; 6]);
        let put_at = |over: &Pixels, place, solid| {
            let mut picture = ground.clone();
            put(&mut picture, over, place, solid);
            blues(&picture)
        };
        let two = grays(2, &[200, 100]);
        assert_eq!(put_at(&two, [0, 0], 1.0), [200, 100, 10, 10, 10, 10]);
        assert_eq!(put_at(&two, [-1, 1], 1.0), [10, 10, 10, 100, 10, 10]);
        assert_eq!(put_at(&two, [2, 1], 1.0), [10, 10, 10, 10, 10, 200]);
        assert_eq!(put_at(&two, [1, 0], 0.5), [10, 105, 55, 10, 10, 10]);
        for outside in [[3, 0], [0, 2], [-2, 0], [0, -1], [i32::MAX, i32::MIN]] {
            assert_eq!(put_at(&two, outside, 1.0), [10; 6], "{outside:?}");
        }
        assert_eq!(put_at(&two, [0, 0], 0.0), [10; 6]);
        // Over nothing it is as it is, and over half of something both are seen.
        assert_eq!(blended([0; 4], [1, 2, 3, 100], 256), [1, 2, 3, 100]);
        assert_eq!(blended([0, 0, 0, 128], [200, 200, 200, 128], 256), [133, 133, 133, 192]);
    }

    #[test]
    fn a_ground_has_the_picture_in_its_middle() {
        let dot = picture(1, &[[1, 2, 3, 255]]);
        let made = on(&dot, size(3, 3), [30, 20, 10]);
        let mut expected = vec![[10, 20, 30, 255]; 9];
        expected[4] = [1, 2, 3, 255];
        assert_eq!(pixels(&made), expected);
        // Of one that is larger the middle is left.
        assert_eq!(blues(&on(&grays(5, &[1, 2, 3, 4, 5]), size(3, 1), [0; 3])), [2, 3, 4]);
        let clear = picture(1, &[[0, 0, 0, 0]]);
        assert_eq!(pixels(&on_white(clear)), [[255; 4]]);
        assert_eq!(on_white(dot.clone()), dot);
    }

    #[test]
    fn a_step_counts_its_pixels_at_the_scale_it_is_done_at() {
        // 400 × 200, seen at a tenth of that.
        let small = drawn(size(40, 20), |y, out| {
            for (x, out) in out.iter_mut().enumerate() {
                *out = [
                    byte(i32::try_from(x).expect("a small one")),
                    byte(i32::try_from(y).expect("a small one")),
                    0,
                    255,
                ];
            }
        });
        let small = Arc::new(small);
        let planned = |size| Planned {
            at: 0,
            scale: 0.1,
            size,
        };
        let crop = Step::Crop {
            x: 100,
            y: 50,
            size: size(200, 100),
        };
        let cut = done(small.clone(), &crop, planned(size(20, 10)), None);
        assert_eq!(cut.bgra[..4], [10, 5, 0, 255]);
        // Past its end there is its last part.
        let past = Step::Crop {
            x: 900,
            y: 900,
            size: size(10, 10),
        };
        assert_eq!(
            done(small.clone(), &past, planned(size(1, 1)), None).bgra,
            [39, 19, 0, 255]
        );
        let dot = grays(1, &[255]);
        let over = Step::Put {
            picture: Box::new(glint_model::plugins::picture::Picture {
                from: glint_model::plugins::picture::Source::File(vec![0].into()),
                steps: vec![],
            }),
            x: 30,
            y: 10,
            solid: 1.0,
        };
        let put = done(small.clone(), &over, planned(size(40, 20)), Some(&dot));
        assert_eq!(pixels(&put)[40 + 3], [255; 4]);
        assert_ne!(small, put, "whoever else has the picture keeps it as it was");
        // One that is as large as it gets, or as good as that, isn't blurred.
        let same = done(small.clone(), &Step::Fit(size(9, 9)), planned(size(40, 20)), None);
        assert!(Arc::ptr_eq(&same, &small));
    }
}
