//! Pictures of drawings that name the window's colors ([`style::Drawing`](glint_model::style::Drawing)): those a theme brings
//! along, and the ones that come with Glint to be stuck on a window.

use super::page::Script;
use super::{Held, MadeCache, Named, SCALE, glyph, keep, looks, rasterized};
use crate::kit::IconName;
use crate::theme::{Inks, as_color};
use glint_model::num::saturating_u16;
use glint_model::style::{Color, Drawing, Sticker};
use gpui_kit::prelude::*;
use gpui_kit::{App, Div, Hsla, ObjectFit, Pixels, RenderImage, SvgRenderer, div, img};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

/// The bytes of pictures to keep.
const KEPT: usize = 64 << 20;
/// The most pixels a picture has along a side: as many as a large screen has across.
const LARGEST: f32 = 3840.;
/// The bytes of the largest picture that is made on the UI thread where one can come a little later: 256 pixels square.
pub(super) const AT_ONCE: usize = 256 * 256 * 4;

thread_local! {
    static PICTURES: RefCell<MadeCache<Asked>> = RefCell::new(MadeCache::within(KEPT));
    /// The ones being made off the UI thread.
    static MAKING: RefCell<HashSet<Asked>> = RefCell::new(HashSet::new());
    /// How much room there is round the drawings seen last ([`margins`]).
    static MARGINS: RefCell<HashMap<u64, Margins>> = RefCell::new(HashMap::new());
}

/// How much of the square a picture is in is empty at either side of it, under it and over it: 0 for nothing, 1 for all of
/// it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Margins {
    pub(super) side: f32,
    pub(super) foot: f32,
    pub(super) top: f32,
}

/// The margins of `drawing` as it is [`fitted`]: they are looked for in a small picture of it, once.
pub(super) fn margins(drawing: &Drawing, cx: &App) -> Margins {
    /// How many pixels the square of the small picture is across.
    const ACROSS: u16 = 96;
    /// How opaque something is that stands there: not a shadow.
    const STANDS: u8 = 120;
    /// The most drawings to know this of.
    const MOST: usize = 256;
    if let Some(known) = MARGINS.with_borrow(|known| known.get(&drawing.id()).copied()) {
        return known;
    }
    let (wide, high) = drawing.sides();
    let most = f32::from(wide.max(high).max(1));
    let side = |side: u16| saturating_u16((f32::from(side) / most * f32::from(ACROSS)).round().max(1.));
    let (wide, high) = (side(wide), side(high));
    let svg = drawing.svg(None, Color::BLACK, |_| Color::BLACK);
    let found = safely(&svg, (wide, high), &cx.svg_renderer()).and_then(|picture| {
        let pixels = picture.as_bytes(0)?.as_chunks::<4>().0;
        let stands = |x: u16, y: u16| {
            let at = usize::from(y) * usize::from(wide) + usize::from(x);
            pixels.get(at).is_some_and(|pixel| pixel[3] >= STANDS)
        };
        let last = (0..high).rev().find(|&y| (0..wide).any(|x| stands(x, y)))?;
        let first = (0..=last).find(|&y| (0..wide).any(|x| stands(x, y)))?;
        let seen = |x: u16| (0..high).any(|y| stands(x, y));
        let (left, right) = ((0..wide).find(|&x| seen(x))?, (0..wide).rev().find(|&x| seen(x))?);
        let share = |pixels: u16| f32::from(pixels) / f32::from(ACROSS);
        Some(Margins {
            side: share((ACROSS - wide) / 2 + left.min(wide - 1 - right)),
            foot: share((ACROSS - high) / 2 + high - 1 - last),
            top: share((ACROSS - high) / 2 + first),
        })
    });
    let found = found.unwrap_or_default();
    MARGINS.with_borrow_mut(|known| {
        if known.len() >= MOST {
            known.clear();
        }
        known.insert(drawing.id(), found);
    });
    found
}

/// How a picture is set: over, so that it looks the other way, and then round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Pose {
    /// Whether it looks the other way than it was drawn.
    pub flip: bool,
    /// How far it is turned, in degrees round the clock.
    pub turn: i16,
}

impl Pose {
    /// As it was drawn.
    pub const UPRIGHT: Self = Self { flip: false, turn: 0 };
}

impl From<&Sticker> for Pose {
    fn from(sticker: &Sticker) -> Self {
        Self {
            flip: sticker.flip,
            turn: sticker.turn,
        }
    }
}

/// Starts a frame for these pictures, as [`super::take_evicted`] does for the others.
pub(super) fn begin_frame(back: Option<u64>, evicted: &mut Vec<Arc<RenderImage>>) {
    PICTURES.with(|pictures| pictures.borrow_mut().begin_frame(back, evicted));
}

/// A drawing as it is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Asked {
    /// Which it is.
    id: u64,
    inks: Inks,
    own: Color,
    sign: Option<IconName>,
    pose: Pose,
    /// How many device pixels it is across and down.
    device: (u16, u16),
    /// What is written over it, which it gives way to.
    under: Option<Script>,
}

impl Named for Asked {
    fn bytes(self) -> usize {
        usize::from(self.device.0) * usize::from(self.device.1) * 4
    }
}

impl Asked {
    /// `drawing`, to be shown `sides` large, set as `pose` says within them.
    pub(super) fn of(
        drawing: &Drawing,
        sides: (Pixels, Pixels),
        own: Hsla,
        sign: Option<IconName>,
        pose: Pose,
        cx: &App,
    ) -> Self {
        let scale = SCALE.with(Cell::get);
        let device = |side: Pixels| saturating_u16((f32::from(side) * scale).round().clamp(1., LARGEST));
        Self {
            id: drawing.id(),
            inks: looks::inks(cx),
            own: as_color(own),
            sign,
            pose,
            device: (device(sides.0), device(sides.1)),
            under: None,
        }
    }

    /// How many device pixels it is across and down.
    pub(super) const fn device(self) -> (u16, u16) {
        self.device
    }

    /// It under the `script` that is written over it, where there is one.
    pub(super) fn under(self, script: Option<Script>) -> Self {
        Self { under: script, ..self }
    }

    /// Its picture, made of `drawing` with the glyph `sign`.
    fn made(self, drawing: &Drawing, sign: Option<&str>, renderer: &SvgRenderer) -> Option<Arc<RenderImage>> {
        let svg = drawing.svg(sign, self.own, |role| self.inks.of(role));
        let svg = if self.pose == Pose::UPRIGHT {
            svg
        } else {
            posed(&svg, drawing.sides(), self.pose)
        };
        let picture = safely(&svg, self.device, renderer)?;
        match self.under {
            Some(script) => script.over(&picture),
            None => Some(picture),
        }
    }

    /// Whether it shows what `other` does, at another size or set otherwise.
    fn is_as(self, other: Self) -> bool {
        Self {
            pose: other.pose,
            device: other.device,
            under: other.under,
            ..self
        } == other
    }
}

/// [`rasterized`] for a drawing that someone else made: one the renderer gives up on isn't drawn, and that is all.
pub(super) fn safely(svg: &str, device: (u16, u16), renderer: &SvgRenderer) -> Option<Arc<RenderImage>> {
    catch_unwind(AssertUnwindSafe(|| rasterized(svg, device, renderer)))
        .ok()
        .flatten()
}

/// `drawing` in the window's colors with `own` for its own, as large as fits into a square `across` wide.
#[must_use]
pub fn fitted(drawing: &Drawing, across: Pixels, own: Hsla, sign: Option<IconName>, cx: &App) -> Option<Div> {
    let (wide, high) = drawing.sides();
    let most = f32::from(wide.max(high).max(1));
    let side = |side: u16| across * (f32::from(side) / most);
    if super::small::clock().is_some() {
        let asked = Asked::of(drawing, (side(wide), side(high)), own, sign, Pose::UPRIGHT, cx);
        if matches!(
            PICTURES.with(|pictures| pictures.borrow_mut().get(asked)),
            Held::Undrawable
        ) {
            return None;
        }
        let Some((picture, _)) = picture_soon(drawing, asked, cx) else {
            return Some(div().flex_none().size(across));
        };
        let drawn = img(picture).size(across).object_fit(ObjectFit::Contain);
        return Some(div().flex_none().size(across).child(drawn));
    }
    let picture = picture(drawing, (side(wide), side(high)), own, sign, Pose::UPRIGHT, cx)?;
    let drawn = img(picture).size(across).object_fit(ObjectFit::Contain);
    Some(div().flex_none().size(across).child(drawn))
}

/// The picture of `drawing`, to be shown `sides` large, set as `pose` says within them. Made once.
pub(super) fn picture(
    drawing: &Drawing,
    sides: (Pixels, Pixels),
    own: Hsla,
    sign: Option<IconName>,
    pose: Pose,
    cx: &App,
) -> Option<Arc<RenderImage>> {
    picture_now(drawing, Asked::of(drawing, sides, own, sign, pose, cx), cx)
}

/// The picture of `drawing` that is `asked` for. Made once.
fn picture_now(drawing: &Drawing, asked: Asked, cx: &App) -> Option<Arc<RenderImage>> {
    match PICTURES.with(|pictures| pictures.borrow_mut().get(asked)) {
        Held::Picture(kept) => return Some(kept),
        Held::Undrawable => return None,
        Held::Nothing => {}
    }
    let sign = asked.sign.and_then(|sign| glyph(sign, cx));
    let made = asked.made(drawing, sign.as_deref(), &cx.svg_renderer());
    keep(&PICTURES, asked, made.clone());
    made
}

/// The picture of `drawing` that is `asked` for, where one can come a little later, and how it is set: a large one is made off
/// the UI thread, and until it is there the last one of the drawing is shown, which can have another size and be set otherwise.
/// So is every one in a window in small: many of those are drawn in one frame, and a drawing with much in it takes
/// milliseconds at any size.
pub(super) fn picture_soon(drawing: &Drawing, asked: Asked, cx: &App) -> Option<(Arc<RenderImage>, Pose)> {
    if asked.bytes() <= AT_ONCE && super::small::clock().is_none() {
        return Some((picture_now(drawing, asked, cx)?, asked.pose));
    }
    match PICTURES.with(|pictures| pictures.borrow_mut().get(asked)) {
        Held::Picture(kept) => return Some((kept, asked.pose)),
        Held::Undrawable => return None,
        Held::Nothing => {}
    }
    let begins = MAKING.with(|making| {
        let mut making = making.borrow_mut();
        making.len() < super::max_making() && making.insert(asked)
    });
    if begins {
        let sign = asked.sign.and_then(|sign| glyph(sign, cx));
        let (drawing, renderer) = (drawing.clone(), cx.svg_renderer());
        let made = cx.background_spawn(async move { asked.made(&drawing, sign.as_deref(), &renderer) });
        cx.spawn(async move |cx| {
            let made = made.await;
            MAKING.with(|making| making.borrow_mut().remove(&asked));
            keep(&PICTURES, asked, made);
            cx.update(super::request_refresh);
        })
        .detach();
    }
    let last = PICTURES.with(|pictures| pictures.borrow_mut().last(|other| other.is_as(asked)));
    last.map(|(other, picture)| (picture, other.pose))
}

/// How large the box is that a drawing of `sides` fills once it is turned `turn` degrees.
pub(super) fn box_of(sides: (f32, f32), turn: i16) -> (f32, f32) {
    let (sin, cos) = f32::from(turn).to_radians().sin_cos();
    let (wide, high) = sides;
    (
        wide.mul_add(cos.abs(), high * sin.abs()),
        wide.mul_add(sin.abs(), high * cos.abs()),
    )
}

/// `svg`, a drawing of `sides`, set as `pose` says in a box that holds all of it.
fn posed(svg: &str, sides: (u16, u16), pose: Pose) -> String {
    let (wide, high) = (f32::from(sides.0), f32::from(sides.1));
    let Pose { flip, turn } = pose;
    let (across, down) = box_of((wide, high), turn);
    let (x, y) = ((across - wide) / 2., (down - high) / 2.);
    // A drawing says how large it is by its box alone, so it is given a place and sides in another.
    let inner = svg.replacen(
        "<svg ",
        &format!("<svg x=\"{x:.2}\" y=\"{y:.2}\" width=\"{wide}\" height=\"{high}\" "),
        1,
    );
    let over = if flip {
        format!(" translate({across:.2} 0) scale(-1 1)")
    } else {
        String::new()
    };
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {across:.2} {down:.2}\"><g transform=\"rotate({turn} {:.2} \
         {:.2}){over}\">{inner}</g></svg>",
        across / 2.,
        down / 2.
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_drawing_has_a_box_that_holds_it() {
        let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01;
        assert!(near(box_of((100., 40.), 0), (100., 40.)));
        assert!(near(box_of((100., 40.), 90), (40., 100.)));
        assert!(near(box_of((100., 40.), -90), (40., 100.)));
        assert!(near(box_of((10., 10.), 45), (14.142, 14.142)));
        let quarter = Pose { flip: false, turn: 90 };
        let svg = posed(
            "<svg viewBox=\"0 0 100 40\"><path d=\"M0 0\"/></svg>",
            (100, 40),
            quarter,
        );
        assert!(
            svg.contains("viewBox=\"0 0 40.00 100.00\"") && svg.contains("x=\"-30.00\" y=\"30.00\""),
            "{svg}"
        );
    }

    #[gpui_kit::test]
    fn a_drawing_that_is_set_over_looks_the_other_way(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(crate::testing::init);
        cx.update(|cx| {
            let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 20 10\"><path fill=\"#ff0000\" d=\"M0 0h10v10H0z\"/></svg>";
            let drawing = Drawing::read(svg).expect("it reads");
            let red = |pose: Pose, sides: (f32, f32)| {
                let sides = (gpui_kit::px(sides.0), gpui_kit::px(sides.1));
                let made = picture(&drawing, sides, gpui_kit::white(), None, pose, cx).expect("it draws");
                let wide = usize::try_from(made.size(0).width.0).expect("a width");
                let pixels = made.as_bytes(0).expect("one frame").as_chunks::<4>().0.to_vec();
                move |x: usize, y: usize| pixels[y * wide + x][3] > 128
            };
            let upright = red(Pose::UPRIGHT, (20., 10.));
            assert!(upright(2, 5) && !upright(17, 5));
            let over = red(Pose { flip: true, turn: 0 }, (20., 10.));
            assert!(!over(2, 5) && over(17, 5));
            // Over first and then round: what was at its right is at the foot after a quarter.
            let round = red(Pose { flip: true, turn: 90 }, (10., 20.));
            assert!(!round(5, 2) && round(5, 17));
        });
    }

    #[gpui_kit::test]
    fn the_room_round_a_drawing_is_seen_and_a_shadow_is_none_of_it(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(crate::testing::init);
        cx.update(|cx| {
            let of = |svg: &str| margins(&Drawing::read(svg).expect("it reads"), cx);
            let square = of("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 48 48\"><path d=\"M6 4h30v32H6z\"/><path fill-opacity=\".2\" d=\"M0 36h48v8H0z\"/></svg>");
            assert!((square.side - 6. / 48.).abs() < 0.02 && (square.foot - 12. / 48.).abs() < 0.02, "{square:?}");
            // A wide one stands in the middle of its square.
            let wide = of("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 48 24\"><path d=\"M0 0h48v24H0z\"/></svg>");
            assert!(wide.side < 0.01 && (wide.foot - 0.25).abs() < 0.02, "{wide:?}");
        });
    }

    #[gpui_kit::test]
    fn a_large_picture_comes_a_little_later_and_the_last_one_stays_until_then(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(crate::testing::init);
        let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 40 20\"><path fill=\"#0a7e3c\" d=\"M0 0h40v20H0z\"/></svg>";
        let drawing = Drawing::read(svg).expect("it reads");
        let sides = |wide: f32| (gpui_kit::px(wide), gpui_kit::px(wide / 2.));
        let shown = |wide: f32, pose: Pose, waits: bool| {
            if waits {
                cx.run_until_parked();
            }
            cx.update(|cx| {
                let asked = Asked::of(&drawing, sides(wide), gpui_kit::white(), None, pose, cx);
                picture_soon(&drawing, asked, cx).map(|(_, pose)| pose)
            })
        };
        let turned = Pose { flip: false, turn: 30 };
        assert_eq!(shown(40., turned, false), Some(turned), "a small one is made at once");
        assert_eq!(
            shown(1400., Pose::UPRIGHT, false),
            Some(turned),
            "the last one that there was"
        );
        assert_eq!(shown(1400., Pose::UPRIGHT, true), Some(Pose::UPRIGHT));
        assert_eq!(shown(1400., turned, false), Some(Pose::UPRIGHT));
        assert_eq!(shown(1400., turned, true), Some(turned));
    }

    #[gpui_kit::test]
    fn in_a_window_in_small_a_small_picture_comes_a_little_later_too(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(crate::testing::init);
        let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 30 20\"><path fill=\"#7e0a3c\" d=\"M0 0h30v20H0z\"/></svg>";
        let drawing = Drawing::read(svg).expect("it reads");
        let shown = |cx: &mut gpui_kit::TestAppContext| {
            cx.update(|cx| {
                let sides = (gpui_kit::px(30.), gpui_kit::px(20.));
                let asked = Asked::of(&drawing, sides, gpui_kit::white(), None, Pose::UPRIGHT, cx);
                crate::art::small::drawn(|| picture_soon(&drawing, asked, cx).is_some())
            })
        };
        assert!(!shown(cx), "nothing is made on the UI thread");
        cx.run_until_parked();
        assert!(shown(cx));
    }
}
