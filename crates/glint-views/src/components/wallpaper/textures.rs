//! What lies over a wallpaper: film grain, a texture, and edges that fade. Each is a small picture made here by
//! arithmetic alone, once, and drawn again and again (the edges: stretched over the window).
//!
//! Grain, linen and paper are neutral: as much white as black, so they give the picture a surface without making it
//! lighter or darker. The others are drawn in a color of the theme, which is part of what they are kept by.

use crate::kit::Picture;
use glint_model::num::{nearest_f32, saturating_u8, usize_from_u64};
use glint_model::wallpaper::Texture;
use gpui_kit::{Hsla, RenderImage, Rgba};
use image::{Delay, Frame, RgbaImage};
use std::sync::Arc;

/// The side of a tile of grain, linen or paper, in pixels: the eye finds no repeat in noise that large.
const NOISE_SIDE: u32 = 256;
/// A tile of lines or dots is at least this large each way, so that a window is a few dozen of them.
const LEAST_SIDE: u32 = 320;
/// The side of the picture of the fading edges.
const EDGES_SIDE: u32 = 256;

/// What a picture drawn over the wallpaper is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Over {
    /// Film grain.
    Grain,
    /// One of the textures.
    Texture(Texture),
    /// Edges that fade into a color.
    Edges,
}

/// What decides how such a picture looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Key {
    pub(super) over: Over,
    /// How many of the screen's pixels a line is wide: 1 at 100%, 2 at 200%.
    pub(super) unit: u32,
    /// The color it is drawn in, as red, green and blue. Left black by what is neutral.
    pub(super) ink: [u8; 3],
}

impl Key {
    /// `over` on a screen with `scale` of its pixels to each logical one, in `ink` where it has a color.
    pub(super) fn new(over: Over, scale: f32, ink: Hsla) -> Self {
        let colored = match over {
            Over::Grain | Over::Texture(Texture::None | Texture::Linen | Texture::Paper) => false,
            Over::Edges | Over::Texture(Texture::Scanlines | Texture::Dots | Texture::Grid) => true,
        };
        let ink = Rgba::from(ink);
        let byte = |part: f32| saturating_u8((part * 255.).round());
        Self {
            over,
            unit: u32::from(saturating_u8(scale.round())).max(1),
            ink: if colored {
                [byte(ink.r), byte(ink.g), byte(ink.b)]
            } else {
                [0; 3]
            },
        }
    }
}

/// The three pictures that may lie over a wallpaper, each kept until another is asked for in its place.
#[derive(Default)]
pub(super) struct Kept {
    grain: Option<(Key, Picture)>,
    texture: Option<(Key, Picture)>,
    edges: Option<(Key, Picture)>,
}

impl Kept {
    /// The picture for `key`, made unless it is the one held.
    pub(super) fn get(&mut self, key: Key) -> Option<Arc<RenderImage>> {
        let held = match key.over {
            Over::Grain => &mut self.grain,
            Over::Texture(_) => &mut self.texture,
            Over::Edges => &mut self.edges,
        };
        if held.as_ref().is_none_or(|(of, _)| *of != key) {
            let pixels = drawn(key)?;
            let frame = Frame::from_parts(pixels, 0, 0, Delay::from_numer_denom_ms(0, 1));
            *held = Some((key, Picture::new(Arc::new(RenderImage::new([frame])))));
        }
        held.as_ref().and_then(|(_, picture)| picture.get().cloned())
    }

    /// Lets go of those that `wanted` doesn't name: their memory, and at the next frame the GPU's.
    pub(super) fn keep_only(&mut self, wanted: &[Key]) {
        for held in [&mut self.grain, &mut self.texture, &mut self.edges] {
            if held.as_ref().is_some_and(|(key, _)| !wanted.contains(key)) {
                *held = None;
            }
        }
    }
}

/// The pixels for `key`, as GPUI takes them. `None` for no texture.
fn drawn(key: Key) -> Option<RgbaImage> {
    let Key { over, unit, ink } = key;
    Some(match over {
        Over::Grain => grain(),
        Over::Edges => edges(ink),
        Over::Texture(Texture::None) => return None,
        Over::Texture(Texture::Scanlines) => scanlines(unit, ink),
        Over::Texture(Texture::Dots) => dots(unit, ink),
        Over::Texture(Texture::Grid) => grid(unit, ink),
        Over::Texture(Texture::Linen) => linen(unit),
        Over::Texture(Texture::Paper) => paper(),
    })
}

/// Numbers that look random and are the same each time: `SplitMix64`.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    /// From 0 up to 1.
    fn part(&mut self) -> f32 {
        // 24 bits are as many as a float holds exactly.
        nearest_f32(self.next() >> 40) / 16_777_216.
    }

    /// From -1 to 1, most often near 0.
    fn about_zero(&mut self) -> f32 {
        self.part() - self.part()
    }
}

/// A pixel of something neutral: white for a `light` above 0 and black for one below, the more opaque the further
/// it is from 0 (1 and -1: all of it).
fn speck(light: f32) -> [u8; 4] {
    let shade = if light > 0. { u8::MAX } else { 0 };
    [shade, shade, shade, saturating_u8((light.abs() * 255.).round())]
}

/// A pixel of `ink` (red, green, blue), `opaque` of it from 0 to 1. Blue comes first, as GPUI takes it.
fn dab([red, green, blue]: [u8; 3], opaque: f32) -> [u8; 4] {
    [blue, green, red, saturating_u8((opaque * 255.).round())]
}

/// A square picture of `side` whose pixels `pixel` gives for their place, across and down.
fn square(side: u32, mut pixel: impl FnMut(u32, u32) -> [u8; 4]) -> RgbaImage {
    let mut image = RgbaImage::new(side, side);
    for (x, y, into) in image.enumerate_pixels_mut() {
        into.0 = pixel(x, y);
    }
    image
}

/// The least number of whole `period`s that is at least [`LEAST_SIDE`].
fn side_of(period: u32) -> u32 {
    period * LEAST_SIDE.div_ceil(period.max(1)).max(1)
}

/// Film grain: every pixel a little lighter or darker than it was.
fn grain() -> RgbaImage {
    let mut noise = Noise(0x6A09_E667_F3BC_C908);
    square(NOISE_SIDE, |_, _| speck(noise.about_zero()))
}

/// The lines of an old screen: every fourth row dark, and the one under it a little.
fn scanlines(unit: u32, ink: [u8; 3]) -> RgbaImage {
    let period = 4 * unit;
    square(side_of(period), |_, y| {
        dab(
            ink,
            match (y % period) / unit {
                0 => 0.7,
                1 => 0.25,
                _ => 0.,
            },
        )
    })
}

/// The dots of a print: round ones, each row of them half a step beside the last.
fn dots(unit: u32, ink: [u8; 3]) -> RgbaImage {
    let period = 8 * unit;
    let (step, radius) = (nearest_f32(period), 1.6 * nearest_f32(unit));
    // How far a place is from the nearest dot of a row that starts at `from`, along one side.
    let away = |at: u32, from: f32| {
        let along = (nearest_f32(at % period) + 0.5 - from).rem_euclid(step);
        along.min(step - along)
    };
    square(side_of(period), |x, y| {
        let far = |from: f32| away(x, from).hypot(away(y, from));
        let nearest = far(0.).min(far(step / 2.));
        // A dot's edge is half a pixel of going from all of the ink to none.
        dab(ink, (radius + 0.5 - nearest).clamp(0., 1.) * 0.75)
    })
}

/// The squares of a drawing board: fine lines, every fourth one strong, and a mark where two strong ones cross.
fn grid(unit: u32, ink: [u8; 3]) -> RgbaImage {
    let (cell, strong) = (24 * unit, 96 * unit);
    square(side_of(strong), |x, y| {
        let on = |at: u32, every: u32| at % every < unit;
        // How far along a strong line a place is from where it crosses another, either way.
        let from_crossing = |at: u32| (at % strong).min(strong - at % strong);
        let marked = (on(x, strong) && from_crossing(y) <= 4 * unit) || (on(y, strong) && from_crossing(x) <= 4 * unit);
        let opaque = if marked {
            1.
        } else if on(x, strong) || on(y, strong) {
            0.6
        } else if on(x, cell) || on(y, cell) {
            0.28
        } else {
            0.
        };
        dab(ink, opaque)
    })
}

/// The threads of cloth: each as light as chance made it, over and under the ones across.
fn linen(unit: u32) -> RgbaImage {
    let mut noise = Noise(0xBB67_AE85_84CA_A73B);
    let thread = 2 * unit;
    let threads = usize_from_u64(u64::from(NOISE_SIDE.div_ceil(thread)));
    let mut spun = |count: usize| (0..count).map(|_| noise.about_zero()).collect::<Vec<f32>>();
    let (across, down) = (spun(threads), spun(threads));
    let of = |threads: &[f32], at: u32| threads[usize_from_u64(u64::from(at)) % threads.len()];
    let mut noise = Noise(0x3C6E_F372_FE94_F82B);
    square(NOISE_SIDE, |x, y| {
        let (column, row) = (x / thread, y / thread);
        // Where a thread across is on top its own light shows, and elsewhere that of the one going down.
        let on_top = if (column + row) % 2 == 0 {
            of(&across, row)
        } else {
            of(&down, column)
        };
        speck((on_top * 0.75 + noise.about_zero() * 0.3).clamp(-1., 1.))
    })
}

/// The fibers of paper: clouds a few pixels wide, and a fine grain on them.
fn paper() -> RgbaImage {
    let side = usize_from_u64(u64::from(NOISE_SIDE));
    let mut noise = Noise(0xA54F_F53A_5F1D_36F1);
    let rough: Vec<f32> = (0..side * side).map(|_| noise.about_zero()).collect();
    let clouds = smoothed(&smoothed(&rough, side, 3), side, 2);
    // Averaging brought the clouds near 0: they are brought back to where the lightest of them is all white.
    let most = clouds.iter().fold(f32::EPSILON, |most, light| most.max(light.abs()));
    square(NOISE_SIDE, |x, y| {
        let at = usize_from_u64(u64::from(y)) * side + usize_from_u64(u64::from(x));
        speck((clouds[at] / most * 0.7 + noise.about_zero() * 0.3).clamp(-1., 1.))
    })
}

/// A square `field` of `side`, each number the mean of those within `radius` of it along its row and then along its
/// column. What is past one edge is at the other, so the result repeats without a seam.
fn smoothed(field: &[f32], side: usize, radius: usize) -> Vec<f32> {
    let along = |field: &[f32], across: bool| -> Vec<f32> {
        let count = nearest_f32(2 * radius + 1);
        (0..side * side)
            .map(|at| {
                let (x, y) = (at % side, at / side);
                let sum: f32 = (0..=2 * radius)
                    .map(|step| {
                        // `side` more, for the steps back not to go below 0.
                        let (x, y) = if across {
                            ((x + side + step - radius) % side, y)
                        } else {
                            (x, (y + side + step - radius) % side)
                        };
                        field[y * side + x]
                    })
                    .sum();
                sum / count
            })
            .collect()
    };
    along(&along(field, true), false)
}

/// Edges that fade into `ink`: clear in the middle, all of the ink in the corners. A little noise keeps the screen's
/// 256 steps from showing as rings once it is stretched over a window.
fn edges(ink: [u8; 3]) -> RgbaImage {
    let mut noise = Noise(0x510E_527F_ADE6_82D1);
    let side = nearest_f32(EDGES_SIDE);
    square(EDGES_SIDE, |x, y| {
        let from_middle = |at: u32| (nearest_f32(at) + 0.5) / side * 2. - 1.;
        // 0 in the middle, 1 in a corner.
        let out = from_middle(x).hypot(from_middle(y)) / std::f32::consts::SQRT_2;
        let along = ((out - 0.42) / 0.58).clamp(0., 1.);
        // Slow to start and slow to end.
        let eased = along * along * (3. - 2. * along);
        dab(ink, (eased + (noise.part() - 0.5) / 255.).clamp(0., 1.))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{black, hsla};

    fn key(over: Over, unit: u32) -> Key {
        Key {
            over,
            unit,
            ink: [200, 100, 50],
        }
    }

    /// How much lighter than it was a picture gets under these pixels: the mean of white (1) and black (-1), each
    /// as much as it is opaque.
    fn lightens(image: &RgbaImage) -> f32 {
        let sum: f32 = image
            .pixels()
            .map(|pixel| f32::from(pixel.0[3]) / 255. * if pixel.0[0] == 0 { -1. } else { 1. })
            .sum();
        sum / nearest_f32(image.width() * image.height())
    }

    #[test]
    fn grain_linen_and_paper_leave_the_picture_as_light_as_it_was() {
        for over in [
            Over::Grain,
            Over::Texture(Texture::Linen),
            Over::Texture(Texture::Paper),
        ] {
            let image = drawn(key(over, 1)).unwrap();
            assert_eq!(image.dimensions(), (NOISE_SIDE, NOISE_SIDE), "{over:?}");
            assert!(lightens(&image).abs() < 0.02, "{over:?}: {}", lightens(&image));
            let shows = image.pixels().filter(|pixel| pixel.0[3] > 40).count();
            assert!(shows > 10_000, "{over:?} is more than a few specks: {shows}");
            assert!(
                image
                    .pixels()
                    .all(|pixel| pixel.0[0] == pixel.0[1] && pixel.0[1] == pixel.0[2])
            );
        }
    }

    #[test]
    fn a_texture_is_the_same_each_time_it_is_made() {
        for texture in Texture::ALL {
            let made = |unit| drawn(key(Over::Texture(texture), unit));
            assert_eq!(made(1), made(1), "{texture:?}");
            assert_eq!(made(1).is_none(), texture == Texture::None);
        }
        assert_eq!(
            drawn(key(Over::Grain, 1)),
            drawn(key(Over::Grain, 2)),
            "grain is a pixel's, on any screen"
        );
    }

    #[test]
    fn lines_and_dots_repeat_without_a_seam_and_are_as_wide_as_the_screen_asks() {
        let lines = scanlines(1, [1, 2, 3]);
        assert_eq!(lines.dimensions(), (320, 320));
        // Blue first, and a dark row, a lighter one and two clear ones, again and again to the last row.
        assert_eq!(lines.get_pixel(7, 0).0, [3, 2, 1, 179]);
        assert_eq!(lines.get_pixel(7, 1).0[3], 64);
        assert_eq!((lines.get_pixel(7, 2).0[3], lines.get_pixel(7, 3).0[3]), (0, 0));
        assert_eq!(lines.get_pixel(0, 316).0[3], 179);
        assert_eq!(lines.get_pixel(0, 319).0[3], 0);
        let wide = scanlines(2, [1, 2, 3]);
        assert_eq!(
            (
                wide.get_pixel(0, 0).0[3],
                wide.get_pixel(0, 1).0[3],
                wide.get_pixel(0, 2).0[3]
            ),
            (179, 179, 64)
        );
        // A dot at the corner is whole only with the three other corners' quarters of it.
        let dots = dots(1, [1, 2, 3]);
        let last = dots.width() - 1;
        assert_eq!(dots.width() % 8, 0);
        assert!(dots.get_pixel(0, 0).0[3] > 150);
        assert_eq!(dots.get_pixel(0, 0), dots.get_pixel(last, last));
        assert_eq!(
            dots.get_pixel(0, 0),
            dots.get_pixel(4, 4),
            "the next row's dots are half a step beside"
        );
        assert_eq!(dots.get_pixel(4, 0).0[3], 0);
    }

    #[test]
    fn a_grid_has_fine_lines_strong_ones_and_marks_where_those_cross() {
        let grid = grid(1, [9, 9, 9]);
        assert_eq!(grid.dimensions(), (384, 384));
        let opaque = |x, y| grid.get_pixel(x, y).0[3];
        assert_eq!(opaque(0, 0), 255, "a crossing");
        assert_eq!(opaque(0, 4), 255);
        assert_eq!(opaque(0, 5), 153, "a strong line past its mark");
        assert_eq!(opaque(24, 60), 71, "a fine line");
        assert_eq!(opaque(96, 60), 153);
        assert_eq!(opaque(10, 10), 0);
        assert_eq!(
            opaque(96, 380),
            255,
            "the mark of the crossing at the next tile's corner"
        );
    }

    #[test]
    fn edges_are_clear_in_the_middle_and_all_ink_in_the_corners() {
        let edges = edges([10, 20, 30]);
        assert_eq!(edges.get_pixel(128, 128).0, [30, 20, 10, 0]);
        assert!(edges.get_pixel(0, 0).0[3] >= 254);
        assert!(edges.get_pixel(255, 255).0[3] >= 254);
        let side = edges.get_pixel(0, 128).0[3];
        assert!(side > 60 && side < 200, "the middle of a side is partly faded: {side}");
        // It goes one way from the middle out.
        let row: Vec<u8> = (128..256).step_by(16).map(|x| edges.get_pixel(x, 128).0[3]).collect();
        assert!(row.is_sorted(), "{row:?}");
    }

    #[test]
    fn a_key_takes_its_ink_only_where_it_is_drawn_in_one() {
        let red = hsla(0., 1., 0.5, 1.);
        assert_eq!(Key::new(Over::Grain, 1.5, red).ink, [0; 3]);
        assert_eq!(Key::new(Over::Texture(Texture::Paper), 1., red).ink, [0; 3]);
        assert_eq!(Key::new(Over::Texture(Texture::Grid), 1., red).ink, [255, 0, 0]);
        assert_eq!(Key::new(Over::Edges, 1., black()).ink, [0; 3]);
        // A line is a whole number of the screen's pixels wide, and never none.
        assert_eq!(Key::new(Over::Grain, 1.25, red).unit, 1);
        assert_eq!(Key::new(Over::Grain, 1.75, red).unit, 2);
        assert_eq!(Key::new(Over::Grain, 0.2, red).unit, 1);
    }

    #[test]
    fn what_is_kept_is_made_once_and_let_go_of_when_another_is_wanted() {
        let mut kept = Kept::default();
        let grain = key(Over::Grain, 1);
        let first = kept.get(grain).unwrap();
        assert!(
            Arc::ptr_eq(&first, &kept.get(grain).unwrap()),
            "the same picture, not made again"
        );
        let lines = key(Over::Texture(Texture::Scanlines), 1);
        let drawn = kept.get(lines).unwrap();
        let other = kept.get(key(Over::Texture(Texture::Dots), 1)).unwrap();
        assert!(!Arc::ptr_eq(&drawn, &other), "one texture at a time");
        assert!(kept.get(key(Over::Texture(Texture::None), 1)).is_none());
        kept.keep_only(&[grain]);
        assert!(kept.grain.is_some() && kept.texture.is_none());
        kept.keep_only(&[]);
        assert!(kept.grain.is_none());
    }
}
