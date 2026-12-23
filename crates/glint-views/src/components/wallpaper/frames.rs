//! An animated picture's frames: a GIF's, an animated WebP's or an animated PNG's, read on a background thread.
//!
//! Every frame is held as GPUI draws it, and a long animation at its full size would take gigabytes. All of them
//! together take no more than [`MOST_BYTES`]: each is made as large as it is drawn at most, and once they outgrow
//! that, all of them as much smaller as the frames still to come need, going by how much of the file is read.

use super::effects::{Pixels, View, floats, whole};
use glint_model::num::{nearest_f32, nearest_f64};
use gpui_kit::ImageFormat;
use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::{AnimationDecoder as _, Delay, Frames, ImageDecoder as _};
use std::cell::Cell;
use std::io::{self, BufRead, Cursor, Read, Seek, SeekFrom};
use std::rc::Rc;

/// The most memory an animation's frames take, and as much again on the GPU while they are drawn.
pub(crate) const MOST_BYTES: u64 = 128 << 20;
/// The most frames read. What comes after them is left out.
const MOST_FRAMES: usize = 600;
/// The most pixels a frame may have by itself: each is decoded whole before it is made smaller.
const MOST_CANVAS: u64 = 16 << 20;
/// Frames aren't made smaller than this on their longer side. The frames that would need it are left out.
const LEAST_SIDE: u32 = 64;
/// How much of [`MOST_BYTES`] the frames are made to fit when they are made smaller, for the guess at how many
/// there are to be a little off.
const HEADROOM: f64 = 0.9;
/// Frames made smaller are at most this much of what they were, each way: a guess that says "hardly any" still
/// makes room.
const MOST_KEPT: f64 = 0.8;

/// An animation, read.
pub(super) struct Animation {
    /// The frames, as GPUI takes them.
    pub(super) frames: Vec<Pixels>,
    /// How long each stays, in milliseconds.
    pub(super) delays: Vec<u32>,
    /// How many pixels the animation has by itself, whatever size its frames are held at.
    pub(super) own: (u32, u32),
    /// Some of it is see-through.
    pub(super) see_through: bool,
}

/// A file's bytes that say how far into them a decoder has read.
struct Followed<'a> {
    bytes: Cursor<&'a [u8]>,
    at: Rc<Cell<u64>>,
}

impl Read for Followed<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = self.bytes.read(into)?;
        self.at.set(self.bytes.position());
        Ok(read)
    }
}

impl BufRead for Followed<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.bytes.fill_buf()
    }

    fn consume(&mut self, amount: usize) {
        self.bytes.consume(amount);
        self.at.set(self.bytes.position());
    }
}

impl Seek for Followed<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = self.bytes.seek(to)?;
        self.at.set(at);
        Ok(at)
    }
}

/// The frames of the animation in `bytes`, whose format its first bytes said, and its size. `None` when the file is
/// of a kind that doesn't move, is one picture, or is broken.
fn frames_of(bytes: &[u8], format: ImageFormat, at: Rc<Cell<u64>>) -> Option<((u32, u32), Frames<'_>)> {
    let bytes = Followed {
        bytes: Cursor::new(bytes),
        at,
    };
    match format {
        ImageFormat::Gif => {
            let mut decoder = GifDecoder::new(bytes).ok()?;
            let mut limits = image::Limits::default();
            limits.max_alloc = Some(MOST_BYTES);
            decoder.set_limits(limits).ok()?;
            Some((decoder.dimensions(), decoder.into_frames()))
        }
        ImageFormat::Webp => {
            let decoder = WebPDecoder::new(bytes).ok()?;
            decoder
                .has_animation()
                .then(|| (decoder.dimensions(), decoder.into_frames()))
        }
        ImageFormat::Png => {
            let decoder = PngDecoder::new(bytes).ok()?;
            if !decoder.is_apng().ok()? {
                return None;
            }
            let size = decoder.dimensions();
            Some((size, decoder.apng().ok()?.into_frames()))
        }
        _ => None,
    }
}

/// How long a frame stays, in milliseconds. One that says it takes no time is given a tenth of a second, as
/// browsers give it, and none stays longer than a minute.
fn milliseconds(delay: Delay) -> u32 {
    let (numerator, denominator) = delay.numer_denom_ms();
    match numerator.checked_div(denominator) {
        Some(stays) if stays >= 20 => stays.min(60_000),
        _ => 100,
    }
}

/// Which frame of an animation shows once it has played for `played` milliseconds, its frames staying for `delays`,
/// and for how many more milliseconds. After its last frame it starts again. `None` for what doesn't move.
pub(crate) fn at(delays: &[u32], played: u64) -> Option<(usize, u64)> {
    let whole: u64 = delays.iter().map(|stays| u64::from(*stays)).sum();
    let mut into = played.checked_rem(whole)?;
    for (frame, stays) in delays.iter().enumerate() {
        let stays = u64::from(*stays);
        if into < stays {
            return Some((frame, stays - into));
        }
        into -= stays;
    }
    None
}

/// Frame count and timing for a preview. Skip compressed pixels so we can choose
/// one size for the whole sequence without waiting for the last frame to decode.
/// Unlike a wallpaper, a preview must not loop only the beginning of a long GIF.
pub(crate) fn gif_delays(bytes: &[u8]) -> Option<Vec<u32>> {
    let mut options = gif::DecodeOptions::new();
    options.skip_frame_decoding(true);
    options.check_frame_consistency(true);
    let mut info = options.read_info(bytes).ok()?;
    if !fits_canvas(u32::from(info.width()), u32::from(info.height())) {
        return None;
    }
    let mut delays = Vec::new();
    while let Some(frame) = info.next_frame_info().ok()? {
        if delays.len() == MOST_FRAMES || frame.width == 0 || frame.height == 0 {
            return None;
        }
        delays.push(milliseconds(Delay::from_numer_denom_ms(u32::from(frame.delay) * 10, 1)));
    }
    (delays.len() >= 2).then_some(delays)
}

fn fits_canvas(width: u32, height: u32) -> bool {
    (1..=MOST_CANVAS).contains(&(u64::from(width) * u64::from(height)))
}

/// The decoder, limits and compositing are shared. A wallpaper needs all the
/// frames for its effects, but a preview can start showing them as they arrive.
pub(crate) struct Stream<'a> {
    own: (u32, u32),
    frames: std::iter::Take<Frames<'a>>,
    at: Rc<Cell<u64>>,
}

impl<'a> Stream<'a> {
    pub(crate) fn open(bytes: &'a [u8], format: ImageFormat) -> Option<Self> {
        let at = Rc::new(Cell::new(0));
        let (own, frames) = frames_of(bytes, format, at.clone())?;
        if !fits_canvas(own.0, own.1) {
            return None;
        }
        Some(Self {
            own,
            frames: frames.take(MOST_FRAMES),
            at,
        })
    }

    /// A broken frame ends the animation. Callers decide whether to keep the earlier ones.
    pub(crate) fn next_frame(&mut self) -> Option<image::Frame> {
        self.frames.next()?.ok()
    }
}

/// Reads the animation in `bytes` for as long as `waited_for` says somebody waits for it. `drawn` says how large a
/// picture of a size is drawn: its frames are held no larger. Work for a background thread.
///
/// `None` when the file isn't an animation of at least two frames that can be read, which leaves it to be read as
/// a picture.
pub(super) fn read(
    bytes: &[u8],
    format: ImageFormat,
    drawn: impl Fn((f32, f32)) -> (f32, f32),
    waited_for: impl Fn() -> bool,
) -> Option<Animation> {
    read_within(MOST_BYTES, bytes, format, drawn, waited_for)
}

/// [`read`], with the frames held in `most` bytes.
fn read_within(
    most: u64,
    bytes: &[u8],
    format: ImageFormat,
    drawn: impl Fn((f32, f32)) -> (f32, f32),
    waited_for: impl Fn() -> bool,
) -> Option<Animation> {
    let mut stream = Stream::open(bytes, format)?;
    let own = stream.own;
    let (wide, tall) = whole(drawn(floats(own)));
    let mut size = (wide.min(own.0), tall.min(own.1));
    let mut read = Animation {
        frames: Vec::new(),
        delays: Vec::new(),
        own,
        see_through: false,
    };
    while let Some(frame) = stream.next_frame() {
        if !waited_for() {
            return None;
        }
        let stays = milliseconds(frame.delay());
        let canvas = frame.into_buffer();
        let Some(view) = View::from_raw(canvas.width(), canvas.height(), canvas.as_raw().as_slice()) else {
            break;
        };
        let see_through = canvas.pixels().any(|pixel| pixel.0[3] != u8::MAX);
        let mut pixels = Pixels::scaled(&view, see_through, size.0, size.1);
        pixels.swap_red_and_blue();
        read.see_through |= see_through;
        read.frames.push(pixels);
        read.delays.push(stays);
        if held(&read.frames) > most {
            let Some(smaller) = smaller(most, size, read.frames.len(), stream.at.get(), bytes.len()) else {
                // No smaller: the animation ends before the frame that was one too many.
                read.frames.pop();
                read.delays.pop();
                break;
            };
            size = smaller;
            for frame in &mut read.frames {
                *frame = frame.rescaled(size.0, size.1);
            }
        }
    }
    (read.frames.len() >= 2).then_some(read)
}

/// How many bytes `frames` take.
fn held(frames: &[Pixels]) -> u64 {
    frames.iter().map(Pixels::bytes).sum()
}

/// The size at which the frames of an animation fit in `most` bytes, going by how many of them the first `read`
/// bytes of `in_all` held: `so_far`, at `size`. No smaller than frames are made, and `None` when they are that small
/// already.
fn smaller(most: u64, size: (u32, u32), so_far: usize, read: u64, in_all: usize) -> Option<(u32, u32)> {
    let so_far = nearest_f64(u64::try_from(so_far).unwrap_or(u64::MAX));
    let part_read = (nearest_f64(read) / nearest_f64(u64::try_from(in_all).unwrap_or(u64::MAX))).clamp(1e-6, 1.);
    let frames = (so_far / part_read).ceil().max(so_far + 1.);
    let each_now = f64::from(size.0) * f64::from(size.1) * 4.;
    let each_then = nearest_f64(most) * HEADROOM / frames;
    let longer = size.0.max(size.1);
    let least = nearest_f32(LEAST_SIDE.min(longer)) / nearest_f32(longer);
    let by = nearest_f32((each_then / each_now).sqrt().min(MOST_KEPT)).max(least);
    let smaller = whole((nearest_f32(size.0) * by, nearest_f32(size.1) * by));
    (smaller.0.max(smaller.1) < longer).then_some(smaller)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::pictures::{gif, png, webp};

    fn as_it_is(own: (f32, f32)) -> (f32, f32) {
        own
    }

    #[test]
    fn count_and_delays_ignore_palette_and_lzw_data_and_reject_truncation() {
        let mut data = gif((15, 8), (8, 6), 3, &[]);
        data[13] = 0x2c;
        data[14] = 0x3b;
        let controls: Vec<_> = data
            .windows(3)
            .enumerate()
            .filter_map(|(i, block)| (block == [0x21, 0xf9, 4]).then_some(i))
            .collect();
        data[controls[0] + 4] = 4;
        data[controls[1] + 4] = 19;
        assert_eq!(gif_delays(&data), Some(vec![40, 190, 100]));
        let decoded = read(&data, ImageFormat::Gif, as_it_is, || true).unwrap();
        assert_eq!(gif_delays(&data), Some(decoded.delays));
        for n in 0..data.len() {
            assert!(gif_delays(&data[..n]).is_none());
        }
        assert!(gif_delays(&gif((8, 6), (8, 6), 1, &[])).is_none());
        assert!(gif_delays(&gif((1, 1), (1, 1), 600, &[])).is_some());
        assert!(gif_delays(&gif((1, 1), (1, 1), 601, &[])).is_none());
    }

    #[test]
    fn a_gifs_frames_are_read_with_how_long_each_stays() {
        let animation = read(&gif((8, 6), (8, 6), 5, &[]), ImageFormat::Gif, as_it_is, || true).unwrap();
        assert_eq!(animation.own, (8, 6));
        assert_eq!(animation.frames.len(), 5);
        assert!(animation.frames.iter().all(|frame| frame.size() == (8, 6)));
        // The file says 10 ms, which no screen shows: a tenth of a second, as in a browser.
        assert_eq!(animation.delays, vec![100; 5]);
        assert!(!animation.see_through);
    }

    #[test]
    fn frames_are_held_as_large_as_they_are_drawn() {
        let half = |own: (f32, f32)| (own.0 / 2., own.1 / 2.);
        let animation = read(&gif((40, 20), (40, 20), 3, &[]), ImageFormat::Gif, half, || true).unwrap();
        assert_eq!(animation.own, (40, 20));
        assert!(animation.frames.iter().all(|frame| frame.size() == (20, 10)));
        // Never larger than they are.
        let twice = |own: (f32, f32)| (own.0 * 2., own.1 * 2.);
        let animation = read(&gif((40, 20), (40, 20), 3, &[]), ImageFormat::Gif, twice, || true).unwrap();
        assert!(animation.frames.iter().all(|frame| frame.size() == (40, 20)));
    }

    #[test]
    fn an_animated_webp_is_read_and_what_doesnt_move_is_left_to_be_read_as_a_picture() {
        let animation = read(&webp((4, 4), 3), ImageFormat::Webp, as_it_is, || true).unwrap();
        assert_eq!((animation.own, animation.frames.len()), ((4, 4), 3));
        // One frame is a picture, and so are a PNG that doesn't move and what isn't read here as an animation.
        assert!(read(&gif((8, 6), (8, 6), 1, &[]), ImageFormat::Gif, as_it_is, || true).is_none());
        let still = png(4, 4, |_, _| [1, 2, 3, 255]);
        assert!(read(&still, ImageFormat::Png, as_it_is, || true).is_none());
        assert!(read(&still, ImageFormat::Jpeg, as_it_is, || true).is_none());
        assert!(read(b"GIF89a, and then nothing", ImageFormat::Gif, as_it_is, || true).is_none());
    }

    #[test]
    fn an_animation_nobody_waits_for_isnt_read_to_its_end() {
        let asked = Cell::new(0);
        let waited_for = || {
            asked.set(asked.get() + 1);
            asked.get() < 3
        };
        assert!(read(&gif((8, 6), (8, 6), 50, &[]), ImageFormat::Gif, as_it_is, waited_for).is_none());
        assert_eq!(asked.get(), 3);
    }

    #[test]
    fn an_animation_too_large_to_hold_is_held_smaller_and_a_canvas_too_large_isnt_read() {
        // 60 frames of 200 x 160 are 7.7 MB, and there is room for 3. The file is so small that it is read to its
        // end with the first frame, so nothing says how many more come: room is made as they do.
        let (large, most) = (gif((200, 160), (200, 160), 60, &[]), 3_000_000);
        let animation = read_within(most, &large, ImageFormat::Gif, as_it_is, || true).unwrap();
        assert_eq!(animation.frames.len(), 60, "every frame is there");
        let size = animation.frames[0].size();
        assert!(animation.frames.iter().all(|frame| frame.size() == size));
        assert!(held(&animation.frames) <= most);
        assert!(size.0 >= 100 && size.0 < 200, "as large as there is room for: {size:?}");
        assert_eq!(animation.own, (200, 160));
        // With room for next to nothing, the animation is as many frames as fit at their smallest.
        let few = read_within(40_000, &large, ImageFormat::Gif, as_it_is, || true).unwrap();
        assert!(
            few.frames.len() < 60 && held(&few.frames) <= 40_000,
            "{}",
            few.frames.len()
        );
        assert_eq!(few.frames[0].size(), (64, 51));
        assert!(read(&gif((5000, 4000), (1, 1), 2, &[]), ImageFormat::Gif, as_it_is, || true).is_none());
    }

    #[test]
    fn frames_get_smaller_by_what_the_rest_of_the_file_needs() {
        // A quarter of the file held 30 frames, and they are over the budget already: 120 frames are to fit.
        let (wide, tall) = smaller(MOST_BYTES, (1200, 1000), 30, 250, 1000).unwrap();
        let each = u64::from(wide) * u64::from(tall) * 4;
        assert!(each * 120 <= MOST_BYTES, "{wide} x {tall}");
        assert!(
            each * 120 > MOST_BYTES / 10 * 8,
            "and not much smaller than they must be: {wide} x {tall}"
        );
        // The file read to its end still makes room for the frame that was one too many.
        let (wide, _) = smaller(MOST_BYTES, (1200, 1000), 30, 1000, 1000).unwrap();
        assert!(wide <= 960, "{wide}");
        // Frames get no smaller than they are made, and those that small are left as they are.
        assert_eq!(smaller(MOST_BYTES, (70, 40), 100_000, 10, 1000), Some((64, 37)));
        assert_eq!(smaller(MOST_BYTES, (64, 40), 100_000, 10, 1000), None);
        assert_eq!(smaller(MOST_BYTES, (20, 10), 100_000, 10, 1000), None);
    }

    #[test]
    fn an_animation_goes_round_its_frames_by_how_long_each_stays() {
        let delays = [100, 40, 60];
        assert_eq!(at(&delays, 0), Some((0, 100)));
        assert_eq!(at(&delays, 99), Some((0, 1)));
        assert_eq!(at(&delays, 100), Some((1, 40)));
        assert_eq!(at(&delays, 150), Some((2, 50)));
        // After 200 ms it starts again.
        assert_eq!(at(&delays, 200), Some((0, 100)));
        assert_eq!(at(&delays, 200 * 1_000_000 + 139), Some((1, 1)));
        assert_eq!(at(&[], 5), None);
        assert_eq!(at(&[0, 0], 5), None);
    }

    #[test]
    fn a_frame_stays_as_long_as_it_says_within_reason() {
        assert_eq!(milliseconds(Delay::from_numer_denom_ms(40, 1)), 40);
        assert_eq!(milliseconds(Delay::from_numer_denom_ms(0, 1)), 100);
        assert_eq!(milliseconds(Delay::from_numer_denom_ms(10, 1)), 100);
        assert_eq!(milliseconds(Delay::from_numer_denom_ms(9_000_000, 1)), 60_000);
    }
}
