//! What is drawn on the window, under everything that is on it: dots, squared paper, waves ([`style::Pattern`]). Each is a
//! seamless tile, made once in its colors at whole device pixels and laid from the window's own corner, so that what is on
//! the sheet goes on where what is on the window ends.

use super::own::{AT_ONCE, safely};
use super::page::{Finish, Page, Words};
use super::tiled::tiled;
use super::{Held, MadeCache, Named, SCALE, dotted, keep, looks, rasterized};
use crate::theme::{self, Inks, Tokens};
use glint_model::num::saturating_u16;
use glint_model::style::{self, Color, Drawings, Texture};
use gpui_kit::prelude::*;
use gpui_kit::{App, Corners, Pixels, RenderImage, SvgRenderer, div};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::sync::Arc;

/// The bytes of tiles to keep: what a person drags a color through is let go again.
const KEPT: usize = 16 << 20;
/// The most device pixels a tile has along a side.
const LARGEST: f32 = 1600.;
/// The fewest device pixels that are laid along a side. Each piece that is laid costs the same however small it is, so a tile
/// that is smaller is repeated in its own picture first.
const LEAST: u16 = 200;

thread_local! {
    static TILES: RefCell<MadeCache<Drawing>> = RefCell::new(MadeCache::within(KEPT));
    /// The ones being made off the UI thread.
    static MAKING: RefCell<HashSet<Drawing>> = RefCell::new(HashSet::new());
}

/// Starts a frame for the tiles, as [`super::take_evicted`] does for the other pictures.
pub(super) fn begin_frame(back: Option<u64>, evicted: &mut Vec<Arc<RenderImage>>) {
    TILES.with(|tiles| tiles.borrow_mut().begin_frame(back, evicted));
}

/// How a pattern is drawn.
struct Tile {
    /// The tile, with `ALPHA`, `INK`, `TINT` and `WARM` where its weight and its colors go.
    svg: &'static str,
    /// How wide and high it is, in logical pixels.
    sides: (u16, u16),
    /// How many times what it repeats is in it, across and down. That many device pixels are then between two of them
    /// everywhere, where a tile of a hundred lines would have a wider gap now and then.
    repeats: u16,
    /// How opaque it is at the strength it is given to begin with.
    weight: f32,
}

/// The tile of `pattern`. None for no pattern.
fn tile(pattern: style::Pattern) -> Option<Tile> {
    macro_rules! tile {
        ($file:literal, $across:literal x $down:literal, $repeats:literal, $weight:literal) => {
            Some(Tile {
                svg: include_str!(concat!("patterns/", $file, ".svg")),
                sides: ($across, $down),
                repeats: $repeats,
                weight: $weight,
            })
        };
    }
    match pattern {
        style::Pattern::None | style::Pattern::Own => None,
        style::Pattern::Dots => tile!("dots", 240 x 240, 12, 0.16),
        style::Pattern::Grid => tile!("grid", 240 x 240, 10, 0.10),
        style::Pattern::Lines => tile!("lines", 240 x 240, 80, 0.07),
        style::Pattern::Hatch => tile!("hatch", 240 x 240, 24, 0.07),
        style::Pattern::Crosses => tile!("crosses", 240 x 240, 6, 0.16),
        style::Pattern::Checks => tile!("checks", 240 x 240, 10, 0.035),
        style::Pattern::Waves => tile!("waves", 240 x 240, 1, 0.08),
        style::Pattern::Honeycomb => tile!("honeycomb", 238 x 240, 1, 0.09),
        style::Pattern::Hills => tile!("hills", 480 x 480, 1, 0.11),
        style::Pattern::Stars => tile!("stars", 480 x 480, 1, 0.45),
        style::Pattern::Leaves => tile!("leaves", 360 x 360, 1, 0.12),
        style::Pattern::Confetti => tile!("confetti", 360 x 360, 1, 0.42),
    }
}

/// A pattern in its colors, at the device pixels of a screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Drawing {
    pattern: style::Pattern,
    ink: Color,
    /// What confetti is in besides the ink: the accent and the folders' color.
    tint: Color,
    warm: Color,
    /// How many device pixels a tile is across and down.
    device: (u16, u16),
    /// What tells one of the person's own from the others: which drawing it is, and what it is drawn in and on.
    own: Option<(u64, Inks, Page)>,
}

impl Named for Drawing {
    fn bytes(self) -> usize {
        let laid = self.laid();
        usize::from(laid.0) * usize::from(laid.1) * 4
    }
}

impl Drawing {
    /// The pattern `texture` asks for in the color `ink` on what has the colors `t`, or `file`, the person's own one, in the
    /// colors `inks`. None where there is nothing to see of one.
    fn of(texture: Texture, ink: Option<Color>, file: Option<(&style::Drawing, Inks)>, t: &Tokens) -> Option<Self> {
        if texture.is_none() {
            return None;
        }
        let (sides, repeats) = match file {
            Some((file, _)) => (file.sides(), 1),
            None => tile(texture.pattern).map(|tile| (tile.sides, tile.repeats))?,
        };
        let scale = SCALE.with(Cell::get);
        let device = |side: u16| {
            let between = (f32::from(side) * scale / f32::from(repeats)).round().max(1.);
            saturating_u16((between * f32::from(repeats)).min(LARGEST))
        };
        let page = || Page {
            ground: theme::as_color(theme::ground(t)),
            text: theme::as_color(t.foreground),
            quiet: theme::as_color(t.muted_foreground),
        };
        Some(Self {
            pattern: texture.pattern,
            ink: ink.unwrap_or_else(|| theme::as_color(t.foreground)),
            tint: theme::as_color(t.primary),
            warm: theme::as_color(t.folder),
            device: (device(sides.0), device(sides.1)),
            own: file.map(|(file, inks)| (file.id(), inks, page())),
        })
    }

    /// How many device pixels what is laid has across and down: a tile, or as many of a small one as it takes.
    fn laid(self) -> (u16, u16) {
        let side = |side: u16| side * LEAST.div_ceil(side.max(1));
        (side(self.device.0), side(self.device.1))
    }

    /// What is laid of it, of `file` where that is the person's own one. Made once.
    fn picture(self, file: Option<&style::Drawing>, cx: &App) -> Option<Arc<RenderImage>> {
        match TILES.with(|tiles| tiles.borrow_mut().get(self)) {
            Held::Picture(kept) => return Some(kept),
            Held::Undrawable => return None,
            Held::Nothing => {}
        }
        let made = self.made(file, &cx.svg_renderer());
        keep(&TILES, self, made.clone());
        made
    }

    /// [`Self::picture`] where one can come a little later, and how many device pixels it has: a large tile or any tile
    /// in a window in small is made off the UI thread, and until it is there the last one of that drawing is shown.
    fn picture_soon(self, file: Option<&style::Drawing>, cx: &App) -> Option<(Arc<RenderImage>, (u16, u16))> {
        let slow = self.bytes() > AT_ONCE || super::small::clock().is_some();
        if !slow {
            return Some((self.picture(file, cx)?, self.laid()));
        }
        match TILES.with(|tiles| tiles.borrow_mut().get(self)) {
            Held::Picture(kept) => return Some((kept, self.laid())),
            Held::Undrawable => return None,
            Held::Nothing => {}
        }
        let begins = MAKING.with(|making| {
            let mut making = making.borrow_mut();
            making.len() < super::max_making() && making.insert(self)
        });
        if begins {
            let (file, renderer) = (file.cloned(), cx.svg_renderer());
            let made = cx.background_spawn(async move { self.made(file.as_ref(), &renderer) });
            cx.spawn(async move |cx| {
                let made = made.await;
                MAKING.with(|making| making.borrow_mut().remove(&self));
                keep(&TILES, self, made);
                cx.update(super::request_refresh);
            })
            .detach();
        }
        let last = |is: &dyn Fn(Self) -> bool| TILES.with(|tiles| tiles.borrow_mut().last(is));
        let found = if let Some((id, page)) = self.own.map(|(id, _, page)| (id, page)) {
            // The window's and the sheet's are on different grounds: each goes on with its own.
            last(&|other| other.own.is_some_and(|own| (own.0, own.2) == (id, page)))
                .or_else(|| last(&|other| other.own.is_some_and(|own| own.0 == id)))
        } else {
            last(&|other| other.own.is_none() && other.pattern == self.pattern)
        };
        found.map(|(other, picture)| (picture, other.laid()))
    }

    /// Makes what is laid of it, of `file` where that is the person's own one.
    fn made(self, file: Option<&style::Drawing>, renderer: &SvgRenderer) -> Option<Arc<RenderImage>> {
        let tile = match (file, self.own) {
            (Some(file), Some((_, inks, page))) => {
                let svg = file.svg(None, self.ink, |role| inks.of(role));
                let finish = Finish {
                    under: Some((page, Words::Everywhere, self.device.0)),
                    from_end: false,
                    over: false,
                };
                safely(&svg, self.device, renderer).and_then(|picture| finish.of(&picture))
            }
            _ => self.svg().and_then(|svg| rasterized(&svg, self.device, renderer)),
        }?;
        if self.laid() == self.device {
            Some(tile)
        } else {
            again(&tile, self.device, self.laid())
        }
    }

    /// Its tile's text, as wide and as high as its device pixels.
    fn svg(self) -> Option<String> {
        let Tile { svg, sides, weight, .. } = tile(self.pattern)?;
        let sized = |(across, down): (u16, u16)| format!("width=\"{across}\" height=\"{down}\"");
        let stretched = format!("{} preserveAspectRatio=\"none\"", sized(self.device));
        let svg = svg.replacen(&sized(sides), &stretched, 1);
        // Twice as plain as to begin with, which is half of what it can have.
        let svg = svg.replace("ALPHA", &format!("{:.3}", (weight * 2.).min(1.)));
        let colors = [("INK", self.ink), ("TINT", self.tint), ("WARM", self.warm)];
        let filled = |svg: String, (name, color): (&str, Color)| svg.replace(name, &color.hex());
        Some(colors.into_iter().fold(svg, filled))
    }
}

/// `tile`, which is `own` device pixels across and down, again and again over `sides` of them.
fn again(tile: &RenderImage, own: (u16, u16), sides: (u16, u16)) -> Option<Arc<RenderImage>> {
    let pixels = tile.as_bytes(0)?.as_chunks::<4>().0;
    let (wide, high) = (u32::from(own.0.max(1)), u32::from(own.1.max(1)));
    let at = |across: u32, down: u32| {
        let at = usize::try_from(down % high * wide + across % wide).unwrap_or_default();
        pixels.get(at).copied().unwrap_or_default()
    };
    Some(dotted(sides.0.into(), sides.1.into(), at))
}

/// The pattern `texture` asks for in the color `ink`, or in that of text, over all of the box this is put in, whose corners
/// are `round`, on what has the colors `t`. `share` is how much of its strength it has there. None where there is none.
pub fn pattern(
    texture: Texture,
    ink: Option<Color>,
    t: &Tokens,
    share: f32,
    round: Corners<Pixels>,
    cx: &App,
) -> Option<impl IntoElement + use<>> {
    let own = texture.pattern == style::Pattern::Own;
    let file = own.then(|| looks::own(&[Drawings::PATTERN], cx)).flatten();
    let drawing = Drawing::of(texture, ink, file.as_ref().map(|file| (file, looks::inks(cx))), t)?;
    let (tile, device) = drawing.picture_soon(file.as_ref(), cx)?;
    let layer = div().absolute().inset_0().opacity(texture.strength.share() * share);
    Some(layer.child(tiled(tile, device, round)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::wallpaper::Percent;

    fn chosen(pattern: style::Pattern) -> Texture {
        Texture {
            pattern,
            ..Texture::default()
        }
    }

    #[gpui_kit::test]
    fn every_pattern_is_a_tile_of_whole_pixels_in_its_colors(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(|cx| {
            for (scale, pattern) in [1., 1.25, 1.5, 2.25]
                .into_iter()
                .flat_map(|scale| style::Pattern::ALL.iter().map(move |pattern| (scale, *pattern)))
            {
                super::super::set_scale(scale);
                let made = Drawing::of(chosen(pattern), Color::parse("#123456"), None, &Tokens::dark());
                let Some(tile) = tile(pattern) else {
                    assert_eq!(made, None);
                    continue;
                };
                let made = made.expect("a pattern");
                assert_eq!(made.device.0 % tile.repeats, 0, "{pattern:?} at {scale}");
                let svg = made.svg().expect("a tile");
                for left in ["ALPHA", "INK", "TINT", "WARM"] {
                    assert!(!svg.contains(left), "{pattern:?} has {left} left");
                }
                assert!(svg.contains("preserveAspectRatio"), "{pattern:?} is stretched");
                let picture = made.picture(None, cx).expect("it draws");
                let (sides, device) = (picture.size(0), made.device);
                let drawn = (sides.width.0, sides.height.0);
                assert_eq!(drawn, (i32::from(device.0), i32::from(device.1)));
                let pixels = picture.as_bytes(0).expect("one frame").as_chunks::<4>().0;
                assert!(pixels.iter().any(|pixel| pixel[3] > 0), "{pattern:?} draws something");
                assert!(Arc::ptr_eq(&picture, &made.picture(None, cx).expect("kept")));
            }
            super::super::set_scale(1.);
        });
    }

    /// The person's own pattern of `side` units a side with a square in its corner, at one device pixel for each.
    fn own_one(side: u16, cx: &App) -> (style::Drawing, Drawing) {
        let half = f32::from(side) / 2.;
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {side} {side}\"><path fill=\"#0a7e3c\" d=\"M0 0h{half}v{half}H0z\"/></svg>"
        );
        let file = style::Drawing::read(&svg).expect("it reads");
        let asked = Drawing::of(
            chosen(style::Pattern::Own),
            None,
            Some((&file, looks::inks(cx))),
            &Tokens::dark(),
        );
        (file, asked.expect("a pattern"))
    }

    #[gpui_kit::test]
    fn a_small_tile_is_laid_many_at_a_time(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(crate::testing::init);
        cx.update(|cx| {
            super::super::set_scale(1.);
            for (side, laid) in [(1, 200), (2, 200), (24, 216), (199, 398), (200, 200), (1600, 1600)] {
                let (_, asked) = own_one(side, cx);
                assert_eq!((asked.device, asked.laid()), ((side, side), (laid, laid)));
            }
            let (file, asked) = own_one(24, cx);
            let picture = asked.picture(Some(&file), cx).expect("it draws");
            assert_eq!((picture.size(0).width.0, picture.size(0).height.0), (216, 216));
            let pixels = picture.as_bytes(0).expect("one frame").as_chunks::<4>().0;
            let there = |x: usize, y: usize| pixels[y * 216 + x][3] > 0;
            for at in [0, 24, 192] {
                assert!(
                    there(at + 3, at + 3) && !there(at + 20, at + 3) && !there(at + 3, at + 20),
                    "{at}"
                );
            }
        });
    }

    #[gpui_kit::test]
    fn a_large_tile_of_ones_own_comes_a_little_later(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(crate::testing::init);
        cx.update(|cx| {
            super::super::set_scale(1.);
            let (file, asked) = own_one(700, cx);
            assert!(asked.picture_soon(Some(&file), cx).is_none(), "there is none yet");
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let (file, asked) = own_one(700, cx);
            let (_, device) = asked.picture_soon(Some(&file), cx).expect("it is there");
            assert_eq!(device, (700, 700));
            // In another color the last one stays until then.
            let other = Drawing {
                ink: Color::BLACK,
                own: asked.own.map(|(id, inks, page)| {
                    (
                        id,
                        inks,
                        Page {
                            text: Color::BLACK,
                            ..page
                        },
                    )
                }),
                ..asked
            };
            assert!(other.picture_soon(Some(&file), cx).is_some());
        });
        cx.run_until_parked();
    }

    #[test]
    fn there_is_no_pattern_at_no_strength() {
        let none = Texture {
            strength: Percent::NONE,
            ..chosen(style::Pattern::Dots)
        };
        assert_eq!(Drawing::of(none, None, None, &Tokens::dark()), None);
    }

    #[gpui_kit::test]
    fn a_built_in_pattern_in_a_window_in_small_comes_a_little_later(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(crate::testing::init);
        let asked = Drawing::of(
            chosen(style::Pattern::Honeycomb),
            Color::parse("#4488aa"),
            None,
            &Tokens::dark(),
        )
        .expect("a pattern");
        let drawn = |cx: &mut gpui_kit::TestAppContext| {
            cx.update(|cx| super::super::small::drawn(|| asked.picture_soon(None, cx).is_some()))
        };
        assert!(!drawn(cx), "nothing is made on the UI thread");
        cx.run_until_parked();
        assert!(drawn(cx));
    }
}
