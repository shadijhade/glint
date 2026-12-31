//! A fill of more than two colors, or of colors that go another way than along a line: a picture of a few dots, which
//! what it fills stretches over itself. Nothing in such a fill is sharp, so it is as smooth as one that is worked out
//! for every pixel, and it costs one small texture. A color and two along a line are no picture: those the window
//! draws itself.

use super::tiled::stretched;
use super::{Held, MadeCache, Named, keep};
use glint_model::num::saturating_i16;
use glint_model::style::{DOTS, Fill};
use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, CornerShape, Corners, Pixels, RenderImage, Window, canvas};
use std::cell::RefCell;
use std::sync::Arc;

/// The bytes of these to keep: some sixty of them. What a person drags a color through is let go again.
const KEPT: usize = 4 << 20;

/// How many shapes there are between a box and one twice as wide for its height. A picture is made for the nearest of
/// them: nobody sees a circle that is a twelfth wider than it is high.
const STEPS: f32 = 4.;

/// The widest and the highest shape there is a picture for, in such steps from a square.
const FARTHEST: f32 = 24.;

thread_local! {
    static BLENDS: RefCell<MadeCache<Blend>> = RefCell::new(MadeCache::within(KEPT));
}

/// Starts a frame for these, as [`super::take_evicted`] does for the other pictures.
pub(super) fn begin_frame(back: Option<u64>, evicted: &mut Vec<Arc<RenderImage>>) {
    BLENDS.with(|blends| blends.borrow_mut().begin_frame(back, evicted));
}

/// A fill as it is over something of one shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Blend {
    fill: Fill,
    /// How wide what it fills is for its height, in [`STEPS`] from a square.
    shape: i16,
    /// Whether it goes the other way across, as a window does that is read from the right.
    mirrored: bool,
}

impl Named for Blend {
    fn bytes(self) -> usize {
        // The picture's sides are small constants.
        (DOTS.0 * DOTS.1 * 4) as usize
    }
}

/// The shape of something `wide` and `high`, in [`STEPS`] from a square.
fn shape_of(wide: f32, high: f32) -> i16 {
    if !(wide > 0. && high > 0.) {
        return 0;
    }
    saturating_i16(((wide / high).log2() * STEPS).round().clamp(-FARTHEST, FARTHEST))
}

impl Blend {
    /// How many times as wide as it is high what it fills is.
    fn aspect(self) -> f64 {
        2_f64.powf(f64::from(self.shape) / f64::from(STEPS))
    }

    /// Its picture. None where it can't be made, which is never.
    fn picture(self) -> Option<Arc<RenderImage>> {
        match BLENDS.with(|blends| blends.borrow_mut().get(self)) {
            Held::Picture(kept) => return Some(kept),
            Held::Undrawable => return None,
            Held::Nothing => {}
        }
        let (wide, high) = DOTS;
        let dots = self.fill.sampler(self.aspect()).bgra(wide, high, self.mirrored);
        let made = image::RgbaImage::from_raw(wide, high, dots)
            .map(|dots| Arc::new(RenderImage::new(vec![image::Frame::new(dots)])));
        keep(&BLENDS, self, made.clone());
        made
    }
}

/// `round`, as much rounder as keeps a picture in a box of `bounds` inside corners that are cut as `shape` says: a
/// picture's corners are round whatever those of its box are, and a round one of the same size goes out over a cut.
/// What is as round as it can be stays so, as the box does.
fn within_the_cut(round: Corners<Pixels>, bounds: Bounds<Pixels>, shape: CornerShape) -> Corners<Pixels> {
    let times = match shape {
        CornerShape::Round => return round,
        CornerShape::Squircle => 1.5,
        CornerShape::Chamfer => 1.71,
        CornerShape::Notch => 2.42,
        CornerShape::Step => 2.5,
    };
    let most = bounds.size.width.min(bounds.size.height) / 2.;
    round.map(|corner| {
        if *corner >= most {
            *corner
        } else {
            (*corner * times).min(most)
        }
    })
}

/// `fill` over all of the box this is put in, whose corners are `round`.
pub(crate) fn fill_over_all(fill: Fill, round: Corners<Pixels>) -> impl IntoElement {
    let mirrored = crate::i18n::is_rtl();
    let paint = move |bounds: Bounds<Pixels>, (): (), window: &mut Window, _: &mut App| {
        let blend = Blend {
            fill,
            shape: shape_of(bounds.size.width.into(), bounds.size.height.into()),
            mirrored,
        };
        let Some(picture) = blend.picture() else {
            return;
        };
        let round = within_the_cut(round, bounds, window.corner_shape());
        if let Err(e) = window.paint_image(bounds, bounds, round, picture, 0, false) {
            glint_core::crash::note(format_args!("can't draw a fill: {e:#}"));
        }
    };
    canvas(|_, _, _| (), paint).size_full()
}

/// The picture of `fill` over something `wide` and `high`, for what paints it itself. None for a fill that is no
/// picture: a color, or two along a line.
#[must_use]
pub fn blend(fill: Fill, wide: f32, high: f32) -> Option<Arc<RenderImage>> {
    if !fill.is_rich() {
        return None;
    }
    let blend = Blend {
        fill,
        shape: shape_of(wide, high),
        mirrored: crate::i18n::is_rtl(),
    };
    blend.picture()
}

/// [`blend`]'s picture stretched over all of the box this is put in, whose corners are `round`.
#[must_use]
pub fn blend_over_all(picture: Arc<RenderImage>, round: Corners<Pixels>) -> impl IntoElement {
    stretched(picture, round)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::style::Color;

    fn fill(text: &str) -> Fill {
        Fill::parse(text).expect("a fill")
    }

    #[test]
    fn a_shape_is_the_nearest_of_a_few() {
        assert_eq!(shape_of(100., 100.), 0);
        assert_eq!(shape_of(200., 100.), 4);
        assert_eq!(shape_of(100., 200.), -4);
        assert_eq!(shape_of(160., 100.), shape_of(170., 100.), "a little wider is the same");
        assert_ne!(shape_of(160., 100.), shape_of(200., 100.));
        assert_eq!(shape_of(0., 100.), 0, "nothing has no shape");
        assert_eq!(shape_of(1e9, 1.), 24);
        let wide = Blend {
            fill: fill("#000000"),
            shape: 4,
            mirrored: false,
        };
        assert!((wide.aspect() - 2.).abs() < 1e-9);
    }

    #[test]
    fn only_what_the_window_cannot_draw_itself_is_a_picture() {
        assert!(blend(fill("#102030"), 300., 200.).is_none());
        assert!(blend(fill("#102030 to #ff4d8d at 90"), 300., 200.).is_none());
        let rich = fill("linear(#000000, #ff0000 50%, #ffffff) at 90");
        assert!(rich.is_rich(), "more than two colors");
        let picture = blend(rich, 300., 200.).expect("a picture");
        let size = picture.size(0);
        assert_eq!((size.width.0, size.height.0), (160, 100));
        // It goes across, from black through red to white, and is made once.
        let dots = picture.as_bytes(0).expect("its dots");
        let at = |column: usize| {
            let dot = &dots[(50 * 160 + column) * 4..][..4];
            Color([dot[2], dot[1], dot[0]])
        };
        assert!(at(0).luminance() < 0.01 && at(159).luminance() > 0.95);
        let middle = at(80);
        assert!(middle.0[0] > 200 && middle.0[1] < 60, "{middle:?}");
        let again = blend(rich, 305., 200.).expect("a picture");
        assert!(
            Arc::ptr_eq(&picture, &again),
            "one of a little other shape is the same one"
        );
    }
}
