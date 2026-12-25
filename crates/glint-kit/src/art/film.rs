//! What lies over the whole window, as a screen or a film has it ([`Film`]): the lines of an old screen, grain, or edges that
//! are darker. It is thin enough for all under it to be read, and takes no pointer.

use super::tiled::{stretched, tiled};
use super::{Held, MadeCache, Named, SCALE, byte, dotted, keep};
use crate::theme;
use glint_model::num::{nearest_f32, saturating_u16};
use glint_model::style::Film;
use gpui_kit::prelude::*;
use gpui_kit::{App, Corners, Div, Pixels, RenderImage, div};
use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::sync::Arc;

/// How many pixels a tile of grain or of lines is across and, about, down.
const TILE: u16 = 256;
/// How many the picture of the dark edges is; the window stretches it over itself.
const EDGES: (u16, u16) = (128, 80);
/// The bytes to keep: one of each, and those of a screen the window was on before.
const KEPT: usize = 2 << 20;

/// How opaque each is at its strongest: in the dark, and in the light, where less of it is seen as much.
const LINES: (f32, f32) = (0.2, 0.055);
const GRAIN: (f32, f32) = (0.075, 0.06);
const SHADE: (f32, f32) = (0.55, 0.2);
/// The dark edges an old screen has besides its lines.
const TUBE: (f32, f32) = (0.32, 0.08);

thread_local! {
    static FILMS: RefCell<MadeCache<Drawing>> = RefCell::new(MadeCache::within(KEPT));
}

/// Starts a frame for the films, as [`super::take_evicted`] does for the other pictures.
pub(super) fn begin_frame(back: Option<u64>, evicted: &mut Vec<Arc<RenderImage>>) {
    FILMS.with(|films| films.borrow_mut().begin_frame(back, evicted));
}

/// One picture of a film.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Drawing {
    /// Lines, one in as many device pixels as this.
    Lines(u16),
    Grain,
    Edges,
}

impl Named for Drawing {
    fn bytes(self) -> usize {
        let (wide, high) = self.device();
        usize::from(wide) * usize::from(high) * 4
    }
}

impl Drawing {
    /// How many pixels it is across and down.
    fn device(self) -> (u16, u16) {
        match self {
            Self::Lines(every) => (TILE, TILE / every * every),
            Self::Grain => (TILE, TILE),
            Self::Edges => EDGES,
        }
    }

    /// Its picture, as opaque as can be. Made once.
    fn picture(self) -> Arc<RenderImage> {
        if let Held::Picture(kept) = FILMS.with(|films| films.borrow_mut().get(self)) {
            return kept;
        }
        let (wide, high) = self.device();
        let mut noise = Noise(0x9e37_79b9);
        let made = dotted(u32::from(wide), u32::from(high), |col, row| match self {
            // A line has a soft side, as the beam of a tube has.
            Self::Lines(every) => {
                let much = match (row % u32::from(every)).cmp(&u32::from(every.div_ceil(3))) {
                    Ordering::Less => 1.,
                    Ordering::Equal => 0.35,
                    Ordering::Greater => 0.,
                };
                [0, 0, 0, byte(much)]
            }
            Self::Grain => {
                // Half of it lighter and half darker, and little of it at its strongest.
                let much = noise.next() * 2. - 1.;
                let tone = if much > 0. { 255 } else { 0 };
                [tone, tone, tone, byte(much * much)]
            }
            Self::Edges => {
                let from_middle = |at: u32, all: u16| (nearest_f32(at as usize) + 0.5) / f32::from(all) * 2. - 1.;
                let (x, y) = (from_middle(col, wide), from_middle(row, high));
                let far = (x.hypot(y) - 0.62) / (1.414 - 0.62);
                let far = far.clamp(0., 1.);
                [0, 0, 0, byte(far * far * (3. - 2. * far))]
            }
        });
        keep(&FILMS, self, Some(made.clone()));
        made
    }

    /// It, over all of the box it is put in, whose corners are `round`, as opaque as `most` says for the dark and for the
    /// light.
    fn layer(self, most: (f32, f32), round: Corners<Pixels>, cx: &App) -> Div {
        let (dark, light) = most;
        let layer = div()
            .absolute()
            .inset_0()
            .opacity(light + (dark - light) * theme::tokens(cx).darkness);
        match self {
            Self::Edges => layer.child(stretched(self.picture(), round)),
            Self::Lines(_) | Self::Grain => layer.child(tiled(self.picture(), self.device(), round)),
        }
    }
}

/// Numbers from 0 to 1 that look like chance and are the same in every run.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        // Marsaglia's xorshift.
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        nearest_f32((self.0 >> 16) as usize) / 65_535.
    }
}

/// `film` over all of the box this is put in, whose corners are `round`. None where none is chosen.
pub fn film(film: Film, round: Corners<Pixels>, cx: &App) -> Option<Div> {
    let over = div().absolute().inset_0();
    Some(match film {
        Film::None => return None,
        Film::Scan => {
            // Two and a half logical pixels from line to line, on whole ones of the screen.
            let every = saturating_u16((SCALE.with(Cell::get) * 2.5).round().clamp(3., 16.));
            over.child(Drawing::Lines(every).layer(LINES, round, cx))
                .child(Drawing::Edges.layer(TUBE, round, cx))
        }
        Film::Grain => over.child(Drawing::Grain.layer(GRAIN, round, cx)),
        Film::Vignette => over.child(Drawing::Edges.layer(SHADE, round, cx)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alphas(drawing: Drawing) -> Vec<u8> {
        let picture = drawing.picture();
        let bytes = picture.as_bytes(0).expect("one frame");
        bytes.as_chunks::<4>().0.iter().map(|pixel| pixel[3]).collect()
    }

    #[test]
    fn lines_repeat_where_a_tile_ends() {
        for every in [3, 4, 5, 6, 7] {
            let drawing = Drawing::Lines(every);
            let (wide, high) = drawing.device();
            assert_eq!(high % every, 0);
            let rows: Vec<u8> = alphas(drawing).into_iter().step_by(usize::from(wide)).collect();
            assert_eq!(rows.len(), usize::from(high));
            assert_eq!(rows[0], 255, "a line begins it");
            assert_eq!(rows[rows.len() - 1], 0, "a gap ends it");
        }
    }

    #[test]
    fn the_middle_stays_clear_where_the_edges_are_dark() {
        let (wide, high) = EDGES;
        let alphas = alphas(Drawing::Edges);
        let at = |col: u16, row: u16| alphas[usize::from(row) * usize::from(wide) + usize::from(col)];
        assert_eq!(at(wide / 2, high / 2), 0);
        assert!(at(0, 0) > 240 && at(wide / 2, 0) < at(0, 0));
    }

    #[test]
    fn grain_is_as_light_as_it_is_dark() {
        let picture = Drawing::Grain.picture();
        let pixels = picture.as_bytes(0).expect("one frame").as_chunks::<4>().0;
        let light = pixels.iter().filter(|pixel| pixel[0] == 255).count();
        let share = nearest_f32(light) / nearest_f32(pixels.len());
        assert!((share - 0.5).abs() < 0.02, "{share}");
    }
}
