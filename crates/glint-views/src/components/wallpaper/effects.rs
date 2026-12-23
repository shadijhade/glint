//! Pixel work on a wallpaper, for a background thread: making it smaller, blurring it, and reading its tone.
//!
//! A blurred picture has no fine detail, so it is blurred small and drawn large: the GPU's own smoothing makes up the
//! size, and a picture blurred a lot takes a few kilobytes ([`Soft`]).

use glint_model::num::{nearest_f32, saturating_u32, usize_from_u64};
use glint_model::wallpaper::{Percent, Tone};
use gpui_kit::RenderImage;
use image::imageops::{self, FilterType};
use image::{Delay, Frame, ImageBuffer, Rgba, RgbaImage};

/// How blurred the whole picture is at most, as a Gaussian's sigma in parts of the room's longer side.
const MOST_BLUR: f32 = 0.04;
/// How blurred it is under the panes, likewise.
const FROST: f32 = 0.022;
/// A blurred picture is held so small that its blur is this many of its own pixels.
const SIGMA_HELD: f32 = 2.;
/// Less blur than this many pixels is none.
const LEAST_SIGMA: f32 = 0.5;

/// A blur, and how small the picture is held for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Soft {
    /// The blur in the room's pixels.
    pub(super) in_room: f32,
    /// How many times smaller than it is drawn the picture is held.
    pub(super) by: f32,
}

impl Soft {
    /// The blur that `blur` asks for in a room whose longer side has `long` pixels. `None` when it is none.
    pub(super) fn chosen(blur: Percent, long: f32) -> Option<Self> {
        Self::of(blur.share() * MOST_BLUR * long)
    }

    /// The blur under the panes of such a room.
    pub(super) fn frost(long: f32) -> Option<Self> {
        Self::of(FROST * long)
    }

    fn of(in_room: f32) -> Option<Self> {
        (in_room >= LEAST_SIGMA).then(|| Self {
            in_room,
            by: (in_room / SIGMA_HELD).max(1.),
        })
    }

    /// What is left of this blur, in the room's pixels, over a picture that is `already` blurred: blurs add up as the
    /// squares of their sigmas.
    pub(super) fn left_after(self, already: Option<Self>) -> f32 {
        let already = already.map_or(0., |soft| soft.in_room);
        (self.in_room.powi(2) - already.powi(2)).max(0.).sqrt()
    }
}

/// A blur of `in_room` pixels of the room, in the pixels of a picture `held` wide that is drawn `drawn` wide there.
pub(super) fn sigma_held(in_room: f32, held: u32, drawn: f32) -> f32 {
    if drawn > 0. {
        in_room * nearest_f32(held) / drawn
    } else {
        0.
    }
}

/// A picture's pixels as GPUI takes them: blue, green, red and how opaque, a byte each, row after row.
pub(super) struct Pixels {
    /// The buffer's type says red comes first. Nothing here minds the order of the colors.
    image: RgbaImage,
    /// Some of them are see-through, so a color counts for as much as it is opaque wherever pixels are mixed.
    see_through: bool,
}

/// The pixels of a picture that is held elsewhere.
pub(super) type View<'a> = ImageBuffer<Rgba<u8>, &'a [u8]>;

/// Frame `frame` of `image`, looked at where it is.
pub(super) fn view(image: &RenderImage, frame: usize) -> Option<View<'_>> {
    let size = image.size(frame);
    let (width, height) = (u32::try_from(size.width.0).ok()?, u32::try_from(size.height.0).ok()?);
    ImageBuffer::from_raw(width, height, image.as_bytes(frame)?)
}

impl Pixels {
    /// `image`, of which `see_through` says whether any pixel isn't opaque.
    pub(super) fn new(image: RgbaImage, see_through: bool) -> Self {
        Self { image, see_through }
    }

    /// `source` made `width` x `height`, and at least one pixel each way. Each pixel of a much smaller one is the
    /// average of those it stands for, and one of about the same size is weighed between its neighbors.
    pub(super) fn scaled(source: &View<'_>, see_through: bool, width: u32, height: u32) -> Self {
        let (width, height) = (width.max(1), height.max(1));
        let halved = width.saturating_mul(2) <= source.width() && height.saturating_mul(2) <= source.height();
        let image = if see_through {
            unweighted(resized(&weighted(source), width, height, halved))
        } else {
            resized(source, width, height, halved)
        };
        Self { image, see_through }
    }

    /// These made `width` x `height`.
    pub(super) fn rescaled(&self, width: u32, height: u32) -> Self {
        if (width, height) == self.size() {
            return Self::new(self.image.clone(), self.see_through);
        }
        let (own_width, own_height) = self.size();
        match View::from_raw(own_width, own_height, self.image.as_raw().as_slice()) {
            Some(view) => Self::scaled(&view, self.see_through, width, height),
            None => Self::new(self.image.clone(), self.see_through),
        }
    }

    /// How many pixels there are, across and down.
    pub(super) fn size(&self) -> (u32, u32) {
        self.image.dimensions()
    }

    /// How many bytes they take.
    pub(super) fn bytes(&self) -> u64 {
        u64::from(self.image.width()) * u64::from(self.image.height()) * 4
    }

    /// Red and blue change places: what a decoder hands over becomes what GPUI takes.
    pub(super) fn swap_red_and_blue(&mut self) {
        for pixel in self.image.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
    }

    /// These blurred as a Gaussian of `sigma` pixels blurs them, near enough: a box blur three times, each way.
    /// `wraps`: what leaves at one edge comes in at the other, as where the picture is tiled. Otherwise the edge's own
    /// pixels go on beyond it.
    pub(super) fn blurred(self, sigma: f32, wraps: bool) -> Self {
        let radius = box_radius(sigma);
        if radius == 0 {
            return self;
        }
        let Self { image, see_through } = self;
        let image = if see_through { weighted(&image) } else { image };
        let (width, height) = image.dimensions();
        let (across, down) = (usize_from_u64(width.into()), usize_from_u64(height.into()));
        let mut pixels = image.into_raw();
        let mut spare = vec![0; pixels.len()];
        for _ in 0..3 {
            box_blur(&pixels, &mut spare, Lines::rows(across, down), radius, wraps);
            box_blur(&spare, &mut pixels, Lines::columns(across, down), radius, wraps);
        }
        // The buffer is as long as it was, so it fills the same size.
        let image = RgbaImage::from_raw(width, height, pixels).unwrap_or_default();
        Self {
            image: if see_through { unweighted(image) } else { image },
            see_through,
        }
    }

    /// These `across` times side by side and `down` times under one another.
    pub(super) fn repeated(&self, across: u32, down: u32) -> Self {
        let (width, height) = self.size();
        let mut image = RgbaImage::new(width.saturating_mul(across), height.saturating_mul(down));
        for row in 0..down {
            for column in 0..across {
                imageops::replace(&mut image, &self.image, (column * width).into(), (row * height).into());
            }
        }
        Self::new(image, self.see_through)
    }

    /// Its pixels, blue first.
    pub(super) fn raw(&self) -> &[u8] {
        self.image.as_raw()
    }

    /// How bright they are as a whole.
    pub(super) fn tone(&self) -> Option<Tone> {
        Tone::of_bgra(self.image.as_raw())
    }

    /// These as a frame that stays for `delay`.
    pub(super) fn into_frame(self, delay: Delay) -> Frame {
        Frame::from_parts(self.image, 0, 0, delay)
    }
}

/// `image` made `width` x `height`. `halved` says both sides get at most half as long, where taking the mean of the
/// pixels each new one stands for is both right and quick. Otherwise each is weighed between its neighbors.
fn resized<C>(image: &ImageBuffer<Rgba<u8>, C>, width: u32, height: u32, halved: bool) -> RgbaImage
where
    C: std::ops::Deref<Target = [u8]>,
{
    if halved {
        imageops::thumbnail(image, width, height)
    } else {
        imageops::resize(image, width, height, FilterType::Triangle)
    }
}

/// `image` with each color weighted by how opaque its pixel is, so mixing pixels doesn't let what is invisible tint
/// what isn't.
fn weighted<C: std::ops::Deref<Target = [u8]>>(image: &ImageBuffer<Rgba<u8>, C>) -> RgbaImage {
    let mut pixels = image.as_raw().to_vec();
    for [blue, green, red, opaque] in pixels.as_chunks_mut::<4>().0 {
        let weigh = |color: u8| mean(u32::from(color) * u32::from(*opaque), 255);
        (*blue, *green, *red) = (weigh(*blue), weigh(*green), weigh(*red));
    }
    // The buffer is as long as the one it was copied from.
    RgbaImage::from_raw(image.width(), image.height(), pixels).unwrap_or_default()
}

/// [`weighted`] undone.
fn unweighted(mut image: RgbaImage) -> RgbaImage {
    for [blue, green, red, opaque] in image.as_chunks_mut::<4>().0 {
        let whole = |color: u8| mean(u32::from(color) * 255, u32::from(*opaque));
        (*blue, *green, *red) = (whole(*blue), whole(*green), whole(*red));
    }
    image
}

/// `sum` shared by `of`, rounded, as a byte. Nothing shared by nothing is nothing.
fn mean(sum: u32, of: u32) -> u8 {
    if of == 0 {
        return 0;
    }
    u8::try_from((sum + of / 2) / of).unwrap_or(u8::MAX)
}

/// How far a box reaches each way from its middle for three of them, one after another, to blur as a Gaussian of
/// `sigma` does.
fn box_radius(sigma: f32) -> usize {
    if sigma.is_nan() || sigma < LEAST_SIGMA {
        return 0;
    }
    // Three boxes of width w blur as a Gaussian whose variance is (w² - 1) / 4.
    let width = (4. * sigma * sigma + 1.).sqrt();
    usize_from_u64(saturating_u32(((width - 1.) / 2.).round()).max(1).into())
}

/// The lines a blur runs along: where each starts in the buffer, and how far apart its pixels are.
#[derive(Clone, Copy)]
struct Lines {
    /// How many lines.
    count: usize,
    /// How many pixels in each.
    length: usize,
    /// How many bytes from one line's start to the next's.
    between: usize,
    /// How many bytes from one of a line's pixels to its next.
    step: usize,
}

impl Lines {
    fn rows(across: usize, down: usize) -> Self {
        Self {
            count: down,
            length: across,
            between: across * 4,
            step: 4,
        }
    }

    fn columns(across: usize, down: usize) -> Self {
        Self {
            count: across,
            length: down,
            between: 4,
            step: across * 4,
        }
    }
}

/// Each pixel of `to` becomes the average of the pixels of `from` within `radius` of it along its line.
fn box_blur(from: &[u8], to: &mut [u8], lines: Lines, radius: usize, wraps: bool) {
    let Lines {
        count,
        length,
        between,
        step,
    } = lines;
    if length == 0 {
        return;
    }
    // Where the pixel `radius` before each one is, and on to `radius` after the last: a line's ends looked up once.
    let reach: Vec<usize> = (0..=length + 2 * radius)
        .map(|at| {
            let past_start = at + if wraps { length * radius.div_ceil(length) } else { 0 };
            match past_start.checked_sub(radius) {
                Some(at) if wraps => at % length,
                Some(at) => at.min(length - 1),
                None => 0,
            }
        })
        .collect();
    let box_width = u32::try_from(2 * radius + 1).unwrap_or(u32::MAX);
    for line in 0..count {
        let start = line * between;
        let pixel = |at: usize, channel: usize| u32::from(from[start + reach[at] * step + channel]);
        let mut sums = [0_u32; 4];
        for (channel, sum) in sums.iter_mut().enumerate() {
            *sum = (0..=2 * radius).map(|at| pixel(at, channel)).sum();
        }
        for at in 0..length {
            for (channel, sum) in sums.iter_mut().enumerate() {
                to[start + at * step + channel] = mean(*sum, box_width);
                *sum = *sum + pixel(at + 2 * radius + 1, channel) - pixel(at, channel);
            }
        }
    }
}

/// `size` in whole pixels, at least one each way.
pub(super) fn whole((width, height): (f32, f32)) -> (u32, u32) {
    (
        saturating_u32(width.round()).max(1),
        saturating_u32(height.round()).max(1),
    )
}

/// `size` as floats.
pub(super) fn floats((width, height): (u32, u32)) -> (f32, f32) {
    (nearest_f32(width), nearest_f32(height))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(width: u32, height: u32, pixel: [u8; 4]) -> Pixels {
        Pixels::new(RgbaImage::from_pixel(width, height, Rgba(pixel)), pixel[3] != 255)
    }

    fn at(pixels: &Pixels, x: u32, y: u32) -> [u8; 4] {
        pixels.image.get_pixel(x, y).0
    }

    #[test]
    fn a_blur_is_held_smaller_the_more_it_blurs() {
        assert_eq!(Soft::chosen(Percent::NONE, 1920.), None);
        let little = Soft::chosen(Percent::new(2), 1920.).unwrap();
        assert!((little.in_room - 1.536).abs() < 0.001 && (little.by - 1.).abs() < f32::EPSILON);
        let much = Soft::chosen(Percent::ALL, 1920.).unwrap();
        assert!((much.in_room - 76.8).abs() < 0.001 && (much.by - 38.4).abs() < 0.001);
        // Held that much smaller, a picture drawn 1920 wide is 50 wide, and its blur is two of its pixels.
        assert!((sigma_held(much.in_room, 50, 1920.) - SIGMA_HELD).abs() < 0.001);
        assert!(sigma_held(much.in_room, 50, 0.).abs() < f32::EPSILON);
        // Under the panes a picture that is already as blurred needs no more.
        let frost = Soft::frost(1920.).unwrap();
        assert!((frost.left_after(None) - frost.in_room).abs() < 0.001);
        assert!(frost.left_after(Some(much)).abs() < f32::EPSILON);
        let some = frost.left_after(Some(Soft::chosen(Percent::new(20), 1920.).unwrap()));
        assert!(some > 0. && some < frost.in_room, "{some}");
    }

    #[test]
    fn a_flat_picture_stays_as_it_is_blurred_and_made_smaller() {
        let blurred = flat(40, 30, [10, 120, 250, 255]).blurred(4., false);
        assert_eq!(blurred.size(), (40, 30));
        for (x, y) in [(0, 0), (39, 29), (20, 15)] {
            assert_eq!(at(&blurred, x, y), [10, 120, 250, 255]);
        }
        let small = blurred.rescaled(7, 5);
        assert_eq!(small.size(), (7, 5));
        assert_eq!(at(&small, 3, 2), [10, 120, 250, 255]);
        assert_eq!(small.bytes(), 7 * 5 * 4);
    }

    #[test]
    fn a_blur_spreads_a_line_evenly_and_loses_none_of_it() {
        let line = |upright: bool| {
            let mut image = RgbaImage::from_pixel(41, 41, Rgba([0, 0, 0, 255]));
            for along in 0..41 {
                let (x, y) = if upright { (20, along) } else { (along, 20) };
                image.put_pixel(x, y, Rgba([255, 255, 255, 255]));
            }
            Pixels::new(image, false).blurred(3., false)
        };
        let upright = line(true);
        let (middle, beside, far) = (at(&upright, 20, 9)[0], at(&upright, 23, 9)[0], at(&upright, 32, 9)[0]);
        assert!(middle > beside && beside > far, "{middle} {beside} {far}");
        assert_eq!(far, 0);
        assert_eq!(at(&upright, 17, 9), at(&upright, 23, 9), "the same to both sides");
        let across: u32 = (0..41).map(|x| u32::from(at(&upright, x, 9)[0])).sum();
        assert!(
            (235..=275).contains(&across),
            "what was one white pixel is still about 255 in all: {across}"
        );
        // And down as across.
        let level = line(false);
        for away in [0, 3, 6, 12] {
            assert_eq!(at(&level, 9, 20 + away), at(&upright, 20 + away, 9), "{away}");
        }
    }

    #[test]
    fn what_is_blurred_past_an_edge_stays_there_unless_the_picture_is_tiled() {
        let mut image = RgbaImage::from_pixel(32, 8, Rgba([0, 0, 0, 255]));
        for y in 0..8 {
            image.put_pixel(0, y, Rgba([255, 255, 255, 255]));
        }
        let kept = Pixels::new(image.clone(), false).blurred(2., false);
        assert_eq!(at(&kept, 31, 4)[0], 0, "the far edge knows nothing of the near one");
        let tiled = Pixels::new(image, false).blurred(2., true);
        assert!(
            at(&tiled, 31, 4)[0] > 0,
            "the far edge meets the near one of the next tile"
        );
        assert_eq!(at(&tiled, 31, 4), at(&tiled, 1, 4));
    }

    #[test]
    fn what_is_invisible_doesnt_tint_what_isnt() {
        // Half of it opaque red, half of it invisible green.
        let mut image = RgbaImage::from_pixel(16, 4, Rgba([0, 0, 255, 255]));
        for (x, _, pixel) in image.enumerate_pixels_mut() {
            if x >= 8 {
                *pixel = Rgba([0, 255, 0, 0]);
            }
        }
        let small = Pixels::new(image.clone(), true).rescaled(2, 1);
        assert_eq!(at(&small, 0, 0), [0, 0, 255, 255]);
        assert_eq!(at(&small, 1, 0)[3], 0);
        let blurred = Pixels::new(image, true).blurred(2., false);
        let edge = at(&blurred, 8, 2);
        assert!(edge[3] > 0 && edge[3] < 255, "{edge:?}");
        assert_eq!((edge[0], edge[1]), (0, 0), "no green came in: {edge:?}");
        assert!(edge[2] > 250, "{edge:?}");
    }

    #[test]
    fn pixels_repeat_change_their_colors_order_and_say_their_tone() {
        let mut one = flat(3, 2, [255, 0, 0, 255]);
        let tiles = one.repeated(4, 3);
        assert_eq!(tiles.size(), (12, 6));
        assert_eq!(at(&tiles, 11, 5), [255, 0, 0, 255]);
        one.swap_red_and_blue();
        assert_eq!(at(&one, 0, 0), [0, 0, 255, 255]);
        let tone = flat(4, 4, [255, 255, 255, 255]).tone().unwrap();
        assert!((tone.light - 1.).abs() < 0.001);
        assert_eq!(flat(4, 4, [9, 9, 9, 0]).tone(), None);
    }

    #[test]
    fn a_size_is_whole_pixels_and_never_none() {
        assert_eq!(whole((1919.6, 0.2)), (1920, 1));
        assert_eq!(whole((f32::NAN, -4.)), (1, 1));
        assert_eq!(floats((3, 4)), (3., 4.));
    }
}
