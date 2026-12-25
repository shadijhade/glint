//! The light behind the window: a soft picture in one color or going from one to another, which the window stretches over
//! itself. Where it comes from and what colors it has are the person's choice ([`Glow`]).

use super::tiled::stretched;
use super::{Held, MadeCache, Named, byte, dotted, keep};
use crate::theme::{self, Tokens};
use glint_model::num::{nearest_f32, saturating_u8, saturating_u16};
use glint_model::style::{Color, Glow, GlowFrom, GlowShape};
use gpui_kit::{Corners, Hsla, IntoElement, Pixels, RenderImage};
use std::cell::RefCell;
use std::sync::Arc;

/// The light's picture is this many pixels; the window stretches it over itself (it is all soft slopes).
const WIDE: u32 = 144;
const HIGH: u32 = 90;

/// How strong the light of a place or of the accent is where it is strongest, at the strength Glint has.
const STRONG: f32 = 0.16;
/// The same for a light in colors that were chosen for it, which are to be seen.
const STRONG_OWN: f32 = 0.36;
/// How well text has to read in the light, and text that stands back (WCAG's contrast).
const READS: f64 = 4.5;
const READS_QUIETLY: f64 = 3.;

/// The bytes of lights to keep: what a person drags a color or a strength through is let go again.
const KEPT: usize = 3 << 20;

thread_local! {
    static LIGHTS: RefCell<MadeCache<Light>> = RefCell::new(MadeCache::within(KEPT));
}

/// Starts a frame for the lights, as [`super::take_evicted`] does for the other pictures.
pub(super) fn begin_frame(back: Option<u64>, evicted: &mut Vec<Arc<RenderImage>>) {
    LIGHTS.with(|lights| lights.borrow_mut().begin_frame(back, evicted));
}

/// The light behind a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Light {
    shape: GlowShape,
    /// The color it has where it comes from, and the one it goes to.
    colors: (Color, Color),
    /// How much there is of each where there is the most, of 255.
    strong: (u8, u8),
    /// Whether the sidebar, which light from a corner is fullest over, is at the right.
    right: bool,
}

impl Named for Light {
    fn bytes(self) -> usize {
        // The picture's sides are small constants.
        (WIDE * HIGH * 4) as usize
    }
}

impl Light {
    /// The light `glow` asks for in a window of the colors `t`, where the place shown has the color `place` (the accent's,
    /// when that is to be the light's), and `colors` are its own. None where there is nothing to see of it. The sidebar is at
    /// the `right` or not.
    #[must_use]
    pub fn of(glow: Glow, colors: (Color, Color), place: Hsla, t: &Tokens, right: bool) -> Option<Self> {
        let light = if glow.from == GlowFrom::Own {
            let most = f64::from(STRONG_OWN * glow.times());
            let strong = |color: Color| saturating_u8((as_much(color, t, most) * 255.).round());
            Self {
                shape: glow.shape,
                colors,
                strong: (strong(colors.0), strong(colors.1)),
                right,
            }
        } else {
            // A gray has no color to light with: its hue is a red nobody chose.
            if place.s < 0.06 {
                return None;
            }
            // Hues a few degrees apart share a picture.
            let step = saturating_u16((place.h.rem_euclid(1.) * 120.).round()) % 120;
            let color = theme::as_color(Hsla {
                h: f32::from(step) / 120.,
                s: 0.78,
                l: if t.dark { 0.60 } else { 0.62 },
                a: 1.,
            });
            let strong = byte(STRONG * glow.times());
            Self {
                shape: glow.shape,
                colors: (color, color),
                strong: (strong, strong),
                right,
            }
        };
        (light.strong != (0, 0)).then_some(light)
    }

    /// It over all of the box this is put in, whose corners are `round`.
    #[must_use]
    pub fn over_all(self, round: Corners<Pixels>) -> impl IntoElement {
        stretched(self.picture(), round)
    }

    /// Its picture, to be stretched over the window. Made once.
    fn picture(self) -> Arc<RenderImage> {
        if let Held::Picture(kept) = LIGHTS.with(|lights| lights.borrow_mut().get(self)) {
            return kept;
        }
        let made = dotted(WIDE, HIGH, |col, row| {
            let across = middle(col, WIDE);
            self.at(if self.right { 1. - across } else { across }, middle(row, HIGH))
        });
        keep(&LIGHTS, self, Some(made.clone()));
        made
    }

    /// What there is of it at (`x`, `y`), each from 0 to 1, from the sidebar's side and from the top: blue, green, red and
    /// how much. The color is its own where there is nothing left of it too, so that the stretch never mixes in a darker one.
    fn at(self, x: f32, y: f32) -> [u8; 4] {
        let (much, along) = shone(self.shape, x, y);
        let (Color(first), Color(second)) = self.colors;
        let part = |part: usize| between(first[part], second[part], along);
        let (from, to) = (f32::from(self.strong.0), f32::from(self.strong.1));
        let much = saturating_u8((much * (from + (to - from) * along)).round());
        [part(2), part(1), part(0), much]
    }
}

/// How much of `color` there can be over the window, of `most`, for what is written there to be read.
fn as_much(color: Color, t: &Tokens, most: f64) -> f64 {
    let ground = theme::as_color(t.chrome);
    let least = [(t.foreground, READS), (t.muted_foreground, READS_QUIETLY)]
        .map(|(text, reads)| ground.most_light(color, theme::as_color(text), reads, most));
    least[0].min(least[1])
}

/// The middle of the pixel `at` of `all`, from 0 to 1.
fn middle(at: u32, all: u32) -> f32 {
    (nearest_f32(at as usize) + 0.5) / nearest_f32(all as usize)
}

/// A part of a color `along` the way from `a` to `b`, as light mixes: between two colors that face each other on the wheel
/// there is a bright one, and not a gray.
fn between(a: u8, b: u8, along: f32) -> u8 {
    let (a, b) = (f32::from(a), f32::from(b));
    saturating_u8((a * a * (1. - along) + b * b * along).sqrt().round())
}

/// One at 0, and from there down as a bell does; about a third is left at `reach`.
fn bell(off: f32, reach: f32) -> f32 {
    (-(off / reach).powi(2)).exp()
}

/// How much of the light of `shape` there is at (`x`, `y`), from 0 to 1, and how far it is from its first color to its
/// second there.
fn shone(shape: GlowShape, x: f32, y: f32) -> (f32, f32) {
    match shape {
        // A wash, not a lamp: fullest along the top, more of it over the sidebar, and gone well before the foot of the
        // window, so that it ends inside the window on every side but the one it comes from.
        GlowShape::Corner => {
            const AT_THE_END: f32 = 0.28;
            let along_the_top = AT_THE_END + (1. - AT_THE_END) * bell(x, 0.44);
            (
                bell(y, 0.33) * along_the_top,
                ((x + y * 0.6 - 0.12) / 0.7).clamp(0., 1.),
            )
        }
        GlowShape::Lamp => {
            let off = ((x - 0.5) / 0.5).hypot(y / 0.62);
            (bell(off, 0.8), (off / 0.95).min(1.))
        }
        GlowShape::Horizon => {
            let up = 1. - y;
            let along_the_foot = 0.62 + 0.38 * bell(x - 0.5, 0.42);
            (bell(up, 0.46) * along_the_foot, (up / 0.5).min(1.))
        }
        GlowShape::Corners => {
            let first = bell(x.hypot(y * 0.8), 0.5);
            let second = bell((1. - x).hypot((1. - y) * 0.8), 0.5);
            let much = first + second - first * second;
            (much, second / (first + second).max(f32::EPSILON))
        }
        // So much that it is seen everywhere, and no more: it has no edge to be soft at.
        GlowShape::Whole => (0.72, f32::midpoint(x, y)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PINK: Color = Color([255, 77, 141]);
    const BLUE: Color = Color([64, 120, 255]);
    const TWO: (Color, Color) = (PINK, BLUE);

    fn own(shape: GlowShape) -> Glow {
        Glow {
            from: GlowFrom::Own,
            shape,
            ..Glow::default()
        }
    }

    fn place() -> Hsla {
        theme::hsl(330., 80., 60.)
    }

    /// Of the picture's rows from the top, and of each row's pixels from the left: blue, green, red and how much.
    fn pixels(light: Light) -> Vec<Vec<[u8; 4]>> {
        let image = light.picture();
        let bytes = image.as_bytes(0).expect("one frame");
        let pixels = bytes.as_chunks::<4>().0;
        pixels.chunks(WIDE as usize).map(<[_]>::to_vec).collect()
    }

    #[test]
    fn the_light_is_a_wash_from_the_top_that_ends_inside_the_window() {
        for (dark, right) in [(true, false), (false, false), (true, true)] {
            let t = Tokens::new(dark, None);
            let light = Light::of(Glow::default(), TWO, place(), &t, right).expect("a light");
            let rows = pixels(light);
            let (last, foot) = (WIDE as usize - 1, HIGH as usize - 1);
            let (start, end) = if right { (last, 0) } else { (0, last) };
            // Fullest at the top of the start edge (over the rail), and quiet even there.
            let most = rows[0][start][3];
            assert!((30..=64).contains(&most), "{dark} {right}: {most}");
            assert!(rows.iter().flatten().all(|pixel| pixel[3] <= most), "{dark} {right}");
            // Less of it along the top, but the whole bar has some.
            assert!(rows[0][end][3] > 0 && rows[0][end][3] < most / 2, "{dark} {right}");
            // It falls away going down, and the foot of the window has none: nothing of it ends at the frame there, or at
            // the sides below the middle.
            assert!(rows[foot / 4][start][3] < most && rows[foot / 2][start][3] < most / 4);
            assert!(rows[foot].iter().all(|pixel| pixel[3] == 0), "{dark} {right}");
            // One color all over, the place's own: what changes is how much of it there is.
            assert_eq!(rows[0][start][..3], rows[foot][last / 2][..3]);
        }
        // The same place asks for the same picture.
        let t = Tokens::dark();
        let light = Light::of(Glow::default(), TWO, place(), &t, false).expect("a light");
        assert!(Arc::ptr_eq(&light.picture(), &light.picture()));
    }

    #[test]
    fn each_shape_is_fullest_where_it_comes_from_and_goes_to_its_second_color() {
        let t = Tokens::dark();
        let (last, foot) = (WIDE as usize - 1, HIGH as usize - 1);
        // Where the most of it is, and where it has come to its second color.
        for (shape, from, to) in [
            (GlowShape::Corner, (0, 0), (0, last)),
            (GlowShape::Lamp, (0, last / 2), (0, last)),
            (GlowShape::Horizon, (foot, last / 2), (foot / 3, last / 2)),
            (GlowShape::Corners, (0, 0), (foot, last)),
        ] {
            let rows = pixels(Light::of(own(shape), TWO, place(), &t, false).expect("a light"));
            let most = rows.iter().flatten().map(|pixel| pixel[3]).max().unwrap_or(0);
            let ([b, _, r, much], [b2, _, r2, _]) = (rows[from.0][from.1], rows[to.0][to.1]);
            assert!(much + 3 >= most && most > 60, "{shape:?}: {much} of {most}");
            assert!(r > b && b2 > r2, "{shape:?}: {r} {b}, then {r2} {b2}");
        }
        let whole = pixels(Light::of(own(GlowShape::Whole), TWO, place(), &t, false).expect("a light"));
        let much = whole.iter().flatten().map(|pixel| pixel[3]);
        assert!(much.min() > Some(30), "all over");
    }

    #[test]
    fn a_light_leaves_what_is_written_in_it_readable_however_strong_it_is() {
        let strong = Glow {
            strength: glint_model::wallpaper::Percent::ALL,
            ..own(GlowShape::Whole)
        };
        for t in [Tokens::dark(), Tokens::light()] {
            let light = Light::of(strong, (Color::WHITE, Color::BLACK), place(), &t, false).expect("a light");
            let [ground, text, quiet] = [t.chrome, t.foreground, t.muted_foreground].map(theme::as_color);
            for (color, strong) in [(light.colors.0, light.strong.0), (light.colors.1, light.strong.1)] {
                let lit = ground.toward(color, f64::from(strong) / 255.);
                assert!(text.contrast(lit) >= 4.4 && quiet.contrast(lit) >= 2.9, "{}", lit.hex());
            }
        }
    }

    #[test]
    fn there_is_no_light_at_no_strength_and_none_of_a_gray() {
        let t = Tokens::dark();
        let none = Glow {
            strength: glint_model::wallpaper::Percent::NONE,
            ..Glow::default()
        };
        assert_eq!(Light::of(none, TWO, place(), &t, false), None);
        assert_eq!(
            Light::of(Glow::default(), TWO, theme::hsl(0., 0., 50.), &t, false),
            None
        );
        assert!(Light::of(own(GlowShape::Lamp), TWO, theme::hsl(0., 0., 50.), &t, false).is_some());
    }

    /// Writes the lights for a few places as pictures to look at: `GLINT_ART_DUMP=<folder> cargo test -p glint-kit
    /// --lib dump_the_lights -- --ignored`. Each is a binary PPM, the light over the chrome it is drawn on.
    #[test]
    #[ignore = "writes pictures for a person to look at"]
    fn dump_the_lights() {
        let Ok(folder) = std::env::var("GLINT_ART_DUMP") else {
            return;
        };
        for shape in GlowShape::ALL {
            for t in [Tokens::dark(), Tokens::light()] {
                let light = Light::of(own(*shape), TWO, place(), &t, false).expect("a light");
                let Color(under) = theme::as_color(t.chrome);
                let mut out = format!("P6\n{WIDE} {HIGH}\n255\n").into_bytes();
                for pixel in pixels(light).iter().flatten() {
                    let alpha = f32::from(pixel[3]) / 255.;
                    for channel in [2, 1, 0] {
                        let mixed = f32::from(pixel[channel]) * alpha + f32::from(under[2 - channel]) * (1. - alpha);
                        out.push(saturating_u8(mixed.round()));
                    }
                }
                let file = format!(
                    "{folder}/light-{}-{}.ppm",
                    shape.slot(),
                    if t.dark { "dark" } else { "light" }
                );
                std::fs::write(file, out).expect("the folder exists");
            }
        }
    }
}
