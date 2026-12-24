//! Drawings that words are written on: a scene, and what a theme has behind the folder's name. Such a drawing has the colors
//! that whoever made it gave it, but under the words: there one that would hide them is brought back toward the ground.

use glint_model::num::{nearest_f32, saturating_u8};
use glint_model::style::Color;
use gpui_kit::RenderImage;
use std::sync::{Arc, LazyLock};

/// How well text has to read, and text that stands back (WCAG's contrast).
const READS: f64 = 4.5;
const READS_QUIETLY: f64 = 3.;
/// What that adds to the light of both colors it compares.
const GLARE: f64 = 0.05;

/// A pixel: blue, green, red, and how opaque.
type Pixel = [u8; 4];

/// A ground, and the two colors that are written on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Page {
    pub(super) ground: Color,
    pub(super) text: Color,
    pub(super) quiet: Color,
}

/// Where on a drawing there are words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Words {
    /// All over it.
    Everywhere,
    /// From its left on, over so many thousandths of its width.
    AtLeft(u16),
    /// From its right on, over so many.
    AtRight(u16),
    /// In its middle, over so many to each side.
    InMiddle(u16),
    /// In its top corner at the left, or at the `right`: over so many thousandths of its width and of its height.
    InCorner { right: bool, across: u16, down: u16 },
}

impl Words {
    /// How much they count `at` (0 to 1) of the way from the left to the right: all of it (1) or not at all.
    fn count(self, at: f32) -> f32 {
        /// Over how much of the way they cease to count.
        const OVER: f32 = 0.12;
        let part = |thousandths: u16| f32::from(thousandths) / 1000.;
        let beyond = match self {
            Self::Everywhere => return 1.,
            Self::AtLeft(far) => at - part(far),
            Self::AtRight(far) => 1. - at - part(far),
            Self::InMiddle(far) => (at - 0.5).abs() - part(far),
            Self::InCorner { right, across, .. } => {
                let across = part(across);
                // What would end right before the other side goes on to it: an edge down the picture is seen.
                if across + ASIDE > 0.9 {
                    return 1.;
                }
                let from = if right { 1. - at } else { at };
                (from - across) * OVER / ASIDE
            }
        };
        1. - smooth(beyond / OVER)
    }

    /// How much they count `at` (0 to 1) of the way from its top to its foot.
    fn count_down(self, at: f32) -> f32 {
        match self {
            Self::InCorner { down, .. } => 1. - smooth((at - f32::from(down) / 1000.) / DOWN),
            Self::Everywhere | Self::AtLeft(_) | Self::AtRight(_) | Self::InMiddle(_) => 1.,
        }
    }
}

/// Over how much of the way words in a corner cease to count to the side, and down.
const ASIDE: f32 = 0.24;
const DOWN: f32 = 0.32;

/// `at`, from 0 to 1, with a soft start and a soft end.
fn smooth(at: f32) -> f32 {
    let at = at.clamp(0., 1.);
    at * at * (3. - 2. * at)
}

/// The light that each step of a channel gives.
static LIGHT: LazyLock<[f32; 256]> = LazyLock::new(|| {
    std::array::from_fn(|step| {
        let channel = nearest_f32(step) / 255.;
        if channel <= 0.040_45 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    })
});

/// The step of a channel that gives so much `light`, with what is between two.
fn step_of(light: f32) -> f32 {
    let channel = if light <= 0.003_130_8 {
        light * 12.92
    } else {
        1.055_f32.mul_add(light.powf(1. / 2.4), -0.055)
    };
    channel * 255.
}

/// What becomes of colors under words. The further one is from the ground, the more it gives way, in light and not in what
/// is written of it: so a red stays red, and of two the plainer one stays the plainer one.
struct Tone {
    /// The ground in light.
    ground: [f32; 3],
    /// How much of that the eye sees.
    seen: f32,
    /// What is written is lighter than the ground.
    lighter: bool,
    /// How far from nothing, or from a ground that is lighter than words, a color goes as it is, and how far it goes at most:
    /// one that is as far as there is.
    free: f32,
    most: f32,
    farthest: f32,
}

impl Tone {
    fn on(page: Page) -> Self {
        /// Where there is no room for any color.
        const NONE: f64 = 0.001;
        let Page { ground, text, quiet } = page;
        let seen = ground.luminance();
        let lighter = text.luminance() > seen;
        let room = |text: Color, reads: f64| {
            let light = text.luminance() + GLARE;
            if lighter {
                light / reads - GLARE
            } else {
                seen - (light * reads - GLARE)
            }
        };
        let most = room(text, READS).min(room(quiet, READS_QUIETLY)).max(NONE);
        let (free, most) = if lighter {
            // The ground itself is no plainer than the ground.
            let most = most.max(seen);
            ((0.45 * most).max(seen.min(0.85 * most)), most)
        } else {
            (0.45 * most, most)
        };
        Self {
            ground: ground.0.map(|channel| LIGHT[usize::from(channel)]),
            seen: nearest_f32(seen),
            lighter,
            free: nearest_f32(free),
            most: nearest_f32(most),
            farthest: nearest_f32(if lighter { 1. } else { seen }),
        }
    }

    /// `far`, no further than there is room. It bends off from where a color goes as it is, and is never level: what differs
    /// goes on to.
    fn within(&self, far: f32) -> f32 {
        const LEAST: f32 = 1e-6;
        if far <= self.free {
            return far;
        }
        let rest = (self.most - self.free).max(LEAST);
        let all = (self.farthest - self.free).max(rest);
        let bend = rest / (all - rest).max(LEAST);
        let along = (far - self.free) / all;
        rest.mul_add(along * (1. + bend) / (along + bend), self.free)
    }

    /// `color` under words, each channel in steps. `None` for one that stays as it is.
    fn of(&self, color: [u8; 3]) -> Option<[f32; 3]> {
        let light = color.map(|channel| LIGHT[usize::from(channel)]);
        let seen = 0.2126_f32.mul_add(light[0], 0.7152_f32.mul_add(light[1], 0.0722 * light[2]));
        let far = if self.lighter { seen } else { self.seen - seen };
        if far <= self.free {
            return None;
        }
        let share = self.within(far) / far;
        let part = |channel: usize| {
            let from = if self.lighter { 0. } else { self.ground[channel] };
            step_of((light[channel] - from).mul_add(share, from))
        };
        Some([part(0), part(1), part(2)])
    }
}

/// Does to `pixels`, `wide` in a row, what has to be done for `words` on `page` to be read, where the whole of what they are
/// on is `whole` wide and this is the end of it.
fn under(pixels: &mut [Pixel], wide: usize, page: Page, words: Words, whole: usize) {
    let tone = Tone::on(page);
    let ground = page.ground.0.map(f32::from);
    let before = nearest_f32(whole.saturating_sub(wide));
    let whole = nearest_f32(whole.max(1));
    let counts: Vec<f32> = (0..wide)
        .map(|column| words.count((before + nearest_f32(column) + 0.5) / whole))
        .collect();
    let high = nearest_f32((pixels.len() / wide.max(1)).max(1));
    let mut last = None;
    for (nth, row) in pixels.chunks_exact_mut(wide).enumerate() {
        let down = words.count_down((nearest_f32(nth) + 0.5) / high);
        if down <= 0. {
            break;
        }
        for (pixel, count) in row.iter_mut().zip(counts.iter().map(|across| across * down)) {
            if pixel[3] == 0 || count <= 0. {
                continue;
            }
            // Most have the color of the one before them.
            let asked = (*pixel, count.to_bits());
            *pixel = match last {
                Some((same, made)) if same == asked => made,
                _ => read_on(*pixel, count, ground, &tone),
            };
            last = Some((asked, *pixel));
        }
    }
}

/// `pixel` where words `count` so much, on a `ground` in steps: what is seen there gives way, whatever of the ground is seen
/// through it.
fn read_on(pixel: Pixel, count: f32, ground: [f32; 3], tone: &Tone) -> Pixel {
    let [b, g, r, a] = pixel;
    let share = f32::from(a) / 255.;
    let color = [r, g, b].map(f32::from);
    let shown: [f32; 3] = std::array::from_fn(|at| (color[at] - ground[at]).mul_add(share, ground[at]));
    let step = |channel: f32| saturating_u8(channel.round());
    let Some(read) = tone.of(shown.map(step)) else {
        return pixel;
    };
    let part = |at: usize| {
        let wanted = (read[at] - shown[at]).mul_add(count, shown[at]);
        step((wanted - ground[at]) / share + ground[at])
    };
    [part(2), part(1), part(0), a]
}

/// Gives what nothing is drawn on the color of what is beside it, still not to be seen: where the picture is drawn at another
/// size the two are mixed, and what has no color is black.
fn bleed(pixels: &mut [Pixel], wide: usize) {
    const BLANK: [u8; 3] = [0; 3];
    let color = |pixel: Pixel| [pixel[0], pixel[1], pixel[2]];
    for row in pixels.chunks_exact_mut(wide) {
        for at in 0..row.len() {
            if row[at][3] == 0 {
                let beside = [at.wrapping_sub(1), at + 1].map(|at| row.get(at).copied().filter(|other| other[3] > 0));
                if let Some([b, g, r, _]) = beside.into_iter().flatten().next() {
                    row[at] = [b, g, r, 0];
                }
            }
        }
    }
    for at in 0..pixels.len() {
        if pixels[at][3] == 0 && color(pixels[at]) == BLANK {
            let over = [at.wrapping_sub(wide), at + wide].map(|at| pixels.get(at).copied());
            let mut over = over.into_iter().flatten();
            if let Some([b, g, r, _]) = over.find(|other| other[3] > 0 || color(*other) != BLANK) {
                pixels[at] = [b, g, r, 0];
            }
        }
    }
}

/// What is done to a drawing that covers a part of the window, once it is a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Finish {
    /// What is written on it, where, and how many pixels wide all of that is which it is the end of. `None` for one whose
    /// colors were chosen for that already.
    pub(super) under: Option<(Page, Words, u16)>,
    /// Whether the picture begins with the drawing's end and goes on to its beginning.
    pub(super) from_end: bool,
    /// Whether it looks the other way than it was drawn.
    pub(super) over: bool,
}

impl Finish {
    /// `picture` as it is shown.
    pub(super) fn of(self, picture: &RenderImage) -> Option<Arc<RenderImage>> {
        let mut bytes = picture.as_bytes(0)?.to_vec();
        let sides = picture.size(0);
        let (across, down) = (u32::try_from(sides.width.0).ok()?, u32::try_from(sides.height.0).ok()?);
        let wide = usize::try_from(across).ok().filter(|wide| *wide > 0)?;
        let pixels = bytes.as_chunks_mut::<4>().0;
        let turn = |pixels: &mut [Pixel]| pixels.chunks_exact_mut(wide).for_each(<[Pixel]>::reverse);
        if self.from_end {
            turn(pixels);
        }
        if let Some((page, words, whole)) = self.under {
            under(pixels, wide, page, words, usize::from(whole));
        }
        bleed(pixels, wide);
        if self.over {
            turn(pixels);
        }
        let buffer = image::RgbaImage::from_raw(across, down, bytes)?;
        Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DARK: Page = Page {
        ground: Color([20, 20, 28]),
        text: Color([235, 235, 240]),
        quiet: Color([150, 150, 160]),
    };
    const LIGHT_PAGE: Page = Page {
        ground: Color([250, 247, 240]),
        text: Color([40, 36, 30]),
        quiet: Color([110, 104, 96]),
    };

    /// What is seen of `pixel` on `page`.
    fn seen(pixel: Pixel, page: Page) -> Color {
        let [b, g, r, a] = pixel;
        page.ground.toward(Color([r, g, b]), f64::from(a) / 255.)
    }

    fn one(pixel: Pixel, page: Page, words: Words) -> Pixel {
        let mut pixels = [pixel];
        under(&mut pixels, 1, page, words, 1);
        pixels[0]
    }

    #[test]
    fn every_color_leaves_words_on_it_readable() {
        for page in [DARK, LIGHT_PAGE] {
            for r in (0..=255).step_by(51) {
                for g in (0..=255).step_by(51) {
                    for b in (0..=255).step_by(51) {
                        for a in [40, 130, 255] {
                            let there = seen(one([b, g, r, a], page, Words::Everywhere), page);
                            let reads = (page.text.contrast(there), page.quiet.contrast(there));
                            assert!(
                                reads.0 >= READS - 0.15 && reads.1 >= READS_QUIETLY - 0.1,
                                "{r} {g} {b} {a}: {reads:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_color_stays_itself_and_the_plainer_of_two_the_plainer() {
        // A deep blue can be read on as it is.
        assert_eq!(
            one([0x60, 0x1c, 0x10, 255], DARK, Words::Everywhere),
            [0x60, 0x1c, 0x10, 255]
        );
        let [b, g, r, _] = one([40, 40, 255, 255], DARK, Words::Everywhere);
        assert!(r > 90 && r > 3 * g && r > 3 * b, "red is still red: {r} {g} {b}");
        for page in [DARK, LIGHT_PAGE] {
            let far = |gray: u8| {
                let shown = seen(one([gray, gray, gray, 255], page, Words::Everywhere), page);
                (shown.luminance() - page.ground.luminance()).abs()
            };
            let grays = if page == DARK {
                [60, 100, 150, 250]
            } else {
                [200, 140, 80, 5]
            };
            assert!(grays.windows(2).all(|two| far(two[0]) < far(two[1])), "{page:?}");
        }
    }

    #[test]
    fn what_is_not_under_words_is_as_it_was_drawn() {
        let white: Pixel = [255; 4];
        for (words, plain, faint) in [
            (Words::AtLeft(600), 95, 10),
            (Words::AtLeft(200), 40, 10),
            (Words::AtRight(600), 5, 90),
            (Words::InMiddle(300), 3, 50),
            (Words::InMiddle(100), 20, 50),
        ] {
            let mut pixels = [white; 100];
            under(&mut pixels, 100, DARK, words, 100);
            assert_eq!(pixels[plain], white, "{words:?}");
            assert!(pixels[faint][0] < 140, "{words:?}: {:?}", pixels[faint]);
        }
        // The end of something four times as wide has no words on it.
        let mut pixels = [white; 100];
        under(&mut pixels, 100, DARK, Words::AtLeft(600), 400);
        assert_eq!(pixels, [white; 100]);
    }

    #[test]
    fn words_in_a_corner_are_read_there_and_the_rest_is_as_it_was_drawn() {
        const WIDE: usize = 100;
        let white: Pixel = [255; 4];
        let drawn = |right, across| {
            let mut pixels = vec![white; WIDE * WIDE];
            let words = Words::InCorner {
                right,
                across,
                down: 300,
            };
            under(&mut pixels, WIDE, DARK, words, WIDE);
            pixels
        };
        for right in [false, true] {
            let pixels = drawn(right, 400);
            let at = |across: usize, down: usize| {
                let across = if right { WIDE - 1 - across } else { across };
                pixels[down * WIDE + across]
            };
            assert!(
                at(10, 10)[0] < 140 && at(38, 28)[0] < 140,
                "right={right}: {:?}",
                at(38, 28)
            );
            assert_eq!((at(90, 10), at(10, 90)), (white, white), "right={right}");
            // It goes over into the rest: there is no edge to be seen.
            let steps = |line: Vec<Pixel>| line.windows(2).map(|two| two[0][0].abs_diff(two[1][0])).max();
            let (across, down) = (
                (0..WIDE).map(|n| at(n, 10)).collect(),
                (0..WIDE).map(|n| at(10, n)).collect(),
            );
            assert!(steps(across) < Some(16) && steps(down) < Some(16), "right={right}");
        }
        // Words that go nearly all the way have all of it, rather than an edge down the last of it.
        let pixels = drawn(false, 700);
        assert!(pixels[WIDE - 1][0] < 140 && pixels[WIDE * WIDE - 1] == white);
    }

    #[test]
    fn nothing_beside_a_color_is_black() {
        let (red, none): (Pixel, Pixel) = ([0, 0, 200, 255], [0; 4]);
        let mut pixels = [none, none, none, none, red, none, none, none, none];
        bleed(&mut pixels, 3);
        assert!(pixels.iter().all(|pixel| pixel[2] == 200), "{pixels:?}");
        assert_eq!(pixels.iter().filter(|pixel| pixel[3] > 0).count(), 1);
    }

    #[test]
    fn a_picture_that_is_set_over_looks_the_other_way() {
        let bytes = [[1, 1, 1, 255], [2, 2, 2, 255], [3, 3, 3, 255], [4, 4, 4, 255]].concat();
        let buffer = image::RgbaImage::from_raw(2, 2, bytes).expect("four pixels");
        let picture = RenderImage::new(vec![image::Frame::new(buffer)]);
        let first = |from_end: bool, over: bool| -> Vec<u8> {
            let under = None;
            let finish = Finish { under, from_end, over };
            let made = finish.of(&picture).expect("a picture");
            let bytes = made.as_bytes(0).expect("one frame");
            bytes.chunks(4).map(|pixel| pixel[0]).collect()
        };
        assert_eq!(first(false, true), [2, 1, 4, 3]);
        assert_eq!(
            first(true, false),
            [2, 1, 4, 3],
            "what was drawn from its end is turned back"
        );
        assert_eq!(first(true, true), [1, 2, 3, 4]);
    }
}
