//! Painting a wallpaper: the picture as its placing lays it into the window, a blurred one where a pane lies over
//! it, and what lies over both.
//!
//! One element paints all of it, under everything else in the window ([`backdrop`]). A pane says where it is while
//! the frame is laid out ([`pane`]), which is before anything is painted, so the frame that moves a pane also paints
//! the blurred picture under it. Everything is placed on whole pixels of the screen: the picture and its blurred
//! copy meet without a seam, and a picture made for the window's size is drawn pixel for pixel.

use glint_model::num::{nearest_f32, saturating_i32, saturating_usize};
use glint_model::wallpaper::Placing;
use gpui_kit::{
    Bounds, ContentMask, Corners, Hsla, IntoElement, Pixels, RenderImage, Styled as _, Window, canvas, fill, point, px,
};
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The most panes a frame takes: a window has a handful.
const MOST_PANES: usize = 16;
/// The most tiles a frame paints of one picture: a window of 256-pixel tiles is a few dozen, and only a picture of a
/// pixel or two on a very large screen comes near this.
const MOST_TILES: usize = 8192;

thread_local! {
    /// Where panes lie over the wallpaper in the frame being drawn.
    static PANES: RefCell<Vec<Bounds<Pixels>>> = const { RefCell::new(Vec::new()) };
}

/// Whether a picture that couldn't be painted was noted: once says it, and a frame comes sixty times a second.
static FAILURE_NOTED: AtomicBool = AtomicBool::new(false);

/// A rectangle of the screen's own pixels, from the window's corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Rect {
    /// `bounds` on a screen with `scale` pixels to each of theirs, each edge on the nearest whole one, which is where
    /// GPUI paints it.
    fn of(bounds: Bounds<Pixels>, scale: f32) -> Self {
        let whole = |at: Pixels| saturating_i32((f32::from(at) * scale).round());
        Self {
            left: whole(bounds.left()),
            top: whole(bounds.top()),
            right: whole(bounds.right()),
            bottom: whole(bounds.bottom()),
        }
    }

    fn is_empty(self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }

    fn size(self) -> (f32, f32) {
        (nearest_f32(self.right - self.left), nearest_f32(self.bottom - self.top))
    }

    /// What both cover.
    fn meet(self, other: Self) -> Option<Self> {
        let met = Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        };
        (!met.is_empty()).then_some(met)
    }

    /// Adds to `left_over` what of this `hole` doesn't cover, as rectangles that don't overlap: all that is above
    /// it and below it, and what is beside it.
    fn without(self, hole: Self, left_over: &mut Vec<Self>) {
        let Some(hole) = self.meet(hole) else {
            left_over.push(self);
            return;
        };
        let beside = Self {
            top: hole.top,
            bottom: hole.bottom,
            ..self
        };
        let parts = [
            Self {
                bottom: hole.top,
                ..self
            },
            Self {
                top: hole.bottom,
                ..self
            },
            Self {
                right: hole.left,
                ..beside
            },
            Self {
                left: hole.right,
                ..beside
            },
        ];
        left_over.extend(parts.into_iter().filter(|part| !part.is_empty()));
    }

    /// As bounds, which GPUI paints on these very pixels.
    fn bounds(self, scale: f32) -> Bounds<Pixels> {
        let at = |pixel: i32| px(nearest_f32(pixel) / scale);
        Bounds::from_corners(
            point(at(self.left), at(self.top)),
            point(at(self.right), at(self.bottom)),
        )
    }

    /// As a mask. GPUI lets a mask show every pixel it touches, so this one ends a hundredth of a pixel inside its
    /// edges, for a rounding error not to show one row more.
    fn mask(self, scale: f32) -> ContentMask<Pixels> {
        const INSIDE: f32 = 0.01;
        let at = |pixel: i32, by: f32| px((nearest_f32(pixel) + by) / scale);
        ContentMask {
            bounds: Bounds::from_corners(
                point(at(self.left, INSIDE), at(self.top, INSIDE)),
                point(at(self.right, -INSIDE), at(self.bottom, -INSIDE)),
            ),
        }
    }
}

/// `rects` as rectangles that cover the same and don't overlap.
fn apart(rects: impl IntoIterator<Item = Rect>) -> Vec<Rect> {
    let mut apart: Vec<Rect> = Vec::new();
    for rect in rects {
        let mut new = vec![rect];
        for held in &apart {
            let mut left_over = Vec::new();
            for part in new {
                part.without(*held, &mut left_over);
            }
            new = left_over;
        }
        apart.extend(new);
    }
    apart
}

/// What of `whole` none of `holes` covers, as rectangles that don't overlap.
fn outside(whole: Rect, holes: &[Rect]) -> Vec<Rect> {
    let mut clear = vec![whole];
    for hole in holes {
        let mut left_over = Vec::new();
        for part in clear {
            part.without(*hole, &mut left_over);
        }
        clear = left_over;
    }
    clear
}

/// One picture of a wallpaper: while one gives way to the next there are two.
pub(super) struct Layer {
    pub(super) sharp: Arc<RenderImage>,
    /// The picture blurred for under the panes, frame for frame.
    pub(super) frosted: Option<Arc<RenderImage>>,
    /// Which of an animation's frames shows.
    pub(super) frame: usize,
    /// How many of the screen's pixels the picture has by itself.
    pub(super) own: (f32, f32),
    /// How often it is repeated in what is held of it, across and down, when it is tiled.
    pub(super) repeats: (u32, u32),
    /// How much of it shows, from 0 to 1.
    pub(super) opacity: f32,
}

/// A wallpaper as one frame paints it, from the back to the front.
pub(super) struct Scene {
    /// The pictures: the one that leaves, then the one that comes.
    pub(super) layers: Vec<Layer>,
    pub(super) placing: Placing,
    /// The pictures are drawn without their colors.
    pub(super) gray: bool,
    /// The colors laid over all of it, each as opaque as it is to be: what dims it, then what tints it.
    pub(super) washes: [Hsla; 2],
    /// The picture of the fading edges, stretched over the window, and how much of it shows. While the theme turns,
    /// the one that leaves and then the one that comes.
    pub(super) edges: Vec<(Arc<RenderImage>, f32)>,
    /// What is drawn over that again and again, each pixel of it one of the screen's: a texture and the grain,
    /// with how much of each shows.
    pub(super) tiles: Vec<(Arc<RenderImage>, f32)>,
    /// Something of it is on its way: the next frame is asked for.
    pub(super) moving: bool,
}

/// The wallpaper, for under everything else in the window: fills the element it is put in, which is the window's
/// root.
pub(super) fn backdrop(scene: Scene) -> impl IntoElement {
    canvas(
        // The panes of the frame before are forgotten before this frame's say where they are.
        |_, _, _| PANES.with_borrow_mut(Vec::clear),
        move |bounds, (), window, _| {
            let panes = PANES.with_borrow(Vec::clone);
            scene.paint(bounds, &panes, window);
        },
    )
    .absolute()
    .inset_0()
}

/// The wallpaper in small: fills the element it is put in, with a pane where `pane` says, in parts of that element
/// from its left and its top (left, top, right, bottom). A picture that the window shows at its own size is as
/// much smaller here as the element is narrower than the window.
pub(super) fn sample(mut scene: Scene, pane: [f32; 4]) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let window_width = f32::from(window.viewport_size().width);
            if window_width > 0. {
                let smaller = f32::from(bounds.size.width) / window_width;
                for layer in &mut scene.layers {
                    layer.own = (layer.own.0 * smaller, layer.own.1 * smaller);
                }
            }
            let [left, top, right, bottom] = pane;
            let at = |across: f32, down: f32| {
                point(
                    bounds.left() + bounds.size.width * across,
                    bounds.top() + bounds.size.height * down,
                )
            };
            scene.paint(
                bounds,
                &[Bounds::from_corners(at(left, top), at(right, bottom))],
                window,
            );
        },
    )
    .absolute()
    .inset_0()
}

/// Marks the element it is put in as a pane over the wallpaper, where the picture is blurred. Fills that element,
/// and paints nothing itself.
pub(super) fn pane() -> impl IntoElement {
    canvas(
        |bounds, window, _| {
            // A pane that is drawn smaller or moved (the window's content standing back) is where it is drawn.
            let drawn = window
                .paint_transform()
                .map_or(bounds, |moved| moved.apply_bounds(bounds));
            PANES.with_borrow_mut(|panes| {
                if panes.len() < MOST_PANES {
                    panes.push(drawn);
                }
            });
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
}

impl Scene {
    /// Paints the wallpaper into `bounds`, blurred where `panes` lie.
    fn paint(self, bounds: Bounds<Pixels>, panes: &[Bounds<Pixels>], window: &mut Window) {
        let scale = window.scale_factor();
        let whole = Rect::of(bounds, scale);
        if whole.is_empty() {
            return;
        }
        let panes = apart(panes.iter().filter_map(|pane| Rect::of(*pane, scale).meet(whole)));
        let clear = outside(whole, &panes);
        for layer in &self.layers {
            window.with_element_opacity(Some(layer.opacity), |window| match &layer.frosted {
                Some(frosted) => {
                    for part in &clear {
                        self.picture(&layer.sharp, layer, whole, *part, window);
                    }
                    for pane in &panes {
                        self.picture(frosted, layer, whole, *pane, window);
                    }
                }
                None => self.picture(&layer.sharp, layer, whole, whole, window),
            });
        }
        let all = whole.bounds(scale);
        for wash in self.washes {
            if wash.a > 0. {
                window.paint_quad(fill(all, wash));
            }
        }
        for (edges, shows) in &self.edges {
            window.with_element_opacity(Some(*shows), |window| one(edges, 0, false, whole, whole, window));
        }
        for (tile, shows) in &self.tiles {
            let size = tile.size(0);
            let size = (nearest_f32(size.width.0), nearest_f32(size.height.0));
            window.with_element_opacity(Some(*shows), |window| tiled(tile, 0, false, size, whole, whole, window));
        }
        if self.moving {
            window.request_animation_frame();
        }
    }

    /// Paints `image`, which is `layer`'s picture or its blurred one, laid into `whole`, where `shows` lets it show.
    fn picture(&self, image: &Arc<RenderImage>, layer: &Layer, whole: Rect, shows: Rect, window: &mut Window) {
        let room = whole.size();
        let drawn = self.placing.drawn(layer.own, room);
        if !(drawn.0 > 0. && drawn.1 > 0.) {
            return;
        }
        let frame = layer.frame.min(image.frame_count().saturating_sub(1));
        if self.placing == Placing::Tile {
            let tile = (
                drawn.0 * nearest_f32(layer.repeats.0),
                drawn.1 * nearest_f32(layer.repeats.1),
            );
            tiled(image, frame, self.gray, tile, whole, shows, window);
            return;
        }
        let start = self.placing.starts(drawn, room);
        let edge = |from: i32, at: f32| from.saturating_add(saturating_i32(at.round()));
        let at = Rect {
            left: edge(whole.left, start.0),
            top: edge(whole.top, start.1),
            right: edge(whole.left, start.0 + drawn.0),
            bottom: edge(whole.top, start.1 + drawn.1),
        };
        one(image, frame, self.gray, at, shows, window);
    }
}

/// Paints frame `frame` of `image` over `at`, where `shows` lets it show.
fn one(image: &Arc<RenderImage>, frame: usize, gray: bool, at: Rect, shows: Rect, window: &mut Window) {
    if at.meet(shows).is_none() || frame >= image.frame_count() {
        return;
    }
    let scale = window.scale_factor();
    let bounds = at.bounds(scale);
    window.with_content_mask(Some(shows.mask(scale)), |window| {
        if let Err(error) = window.paint_image(bounds, bounds, Corners::default(), image.clone(), frame, gray)
            && !FAILURE_NOTED.swap(true, Ordering::Relaxed)
        {
            glint_core::crash::note(format_args!("couldn't paint the wallpaper: {error}"));
        }
    });
}

/// Paints `image` again and again from `whole`'s corner, each time `tile` pixels wide and high, where `shows` lets
/// it show. A tile's edges are whole pixels, so no two leave a line between them.
fn tiled(
    image: &Arc<RenderImage>,
    frame: usize,
    gray: bool,
    tile: (f32, f32),
    whole: Rect,
    shows: Rect,
    window: &mut Window,
) {
    let room = whole.size();
    if !(tile.0 >= 1. && tile.1 >= 1.) {
        return;
    }
    let count = |room: f32, tile: f32| saturating_usize((room / tile).ceil()).max(1);
    let (across, down) = (count(room.0, tile.0), count(room.1, tile.1));
    let edge =
        |from: i32, nth: usize, tile: f32| from.saturating_add(saturating_i32((nearest_f32(nth) * tile).round()));
    let mut painted = 0;
    for row in 0..down {
        for column in 0..across {
            let at = Rect {
                left: edge(whole.left, column, tile.0),
                top: edge(whole.top, row, tile.1),
                right: edge(whole.left, column + 1, tile.0),
                bottom: edge(whole.top, row + 1, tile.1),
            };
            if at.meet(shows).is_none() {
                continue;
            }
            if painted == MOST_TILES {
                return;
            }
            painted += 1;
            one(image, frame, gray, at, shows, window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::size;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    fn area(rects: &[Rect]) -> i64 {
        rects
            .iter()
            .map(|rect| i64::from(rect.right - rect.left) * i64::from(rect.bottom - rect.top))
            .sum()
    }

    fn overlap(rects: &[Rect]) -> bool {
        rects
            .iter()
            .enumerate()
            .any(|(nth, rect)| rects[nth + 1..].iter().any(|other| rect.meet(*other).is_some()))
    }

    #[test]
    fn a_rectangle_is_on_whole_pixels_and_comes_back_as_the_bounds_that_paint_them() {
        let bounds = Bounds::new(point(px(10.4), px(0.)), size(px(100.2), px(50.)));
        assert_eq!(Rect::of(bounds, 1.), rect(10, 0, 111, 50));
        assert_eq!(Rect::of(bounds, 1.5), rect(16, 0, 166, 75));
        for scale in [1., 1.25, 1.5, 1.75, 2., 3.] {
            for at in [
                rect(0, 0, 1920, 1080),
                rect(-7, 13, 333, 1001),
                rect(1279, 719, 3839, 2159),
            ] {
                assert_eq!(Rect::of(at.bounds(scale), scale), at, "{scale}");
                // The mask touches these pixels and no others.
                let mask = at.mask(scale).bounds;
                let touched = rect(
                    saturating_i32((f32::from(mask.left()) * scale).floor()),
                    saturating_i32((f32::from(mask.top()) * scale).floor()),
                    saturating_i32((f32::from(mask.right()) * scale).ceil()),
                    saturating_i32((f32::from(mask.bottom()) * scale).ceil()),
                );
                assert_eq!(touched, at, "{scale}");
            }
        }
    }

    #[test]
    fn what_a_hole_leaves_of_a_rectangle_is_all_of_the_rest_and_nothing_twice() {
        let whole = rect(0, 0, 100, 80);
        let mut left = Vec::new();
        whole.without(rect(20, 10, 60, 50), &mut left);
        assert_eq!(left.len(), 4);
        assert_eq!(area(&left), 100 * 80 - 40 * 40);
        assert!(!overlap(&left));
        // A hole at the edge leaves fewer parts, one past it is cut to what it covers, and one elsewhere leaves all.
        let mut left = Vec::new();
        whole.without(rect(50, -20, 200, 80), &mut left);
        assert_eq!(left, vec![rect(0, 0, 50, 80)]);
        let mut left = Vec::new();
        whole.without(rect(200, 200, 300, 300), &mut left);
        assert_eq!(left, vec![whole]);
        let mut left = Vec::new();
        whole.without(rect(-5, -5, 500, 500), &mut left);
        assert_eq!(left, []);
    }

    #[test]
    fn the_window_is_what_the_panes_cover_and_what_they_leave() {
        let whole = rect(0, 0, 1000, 700);
        // The sheet, the card in the rail, and a pane that lies on the sheet's corner.
        let panes = apart([
            rect(240, 60, 1000, 700),
            rect(10, 400, 230, 690),
            rect(200, 30, 400, 200),
        ]);
        assert!(!overlap(&panes));
        assert_eq!(area(&panes), 760 * 640 + 220 * 290 + (200 * 170 - 160 * 140));
        let clear = outside(whole, &panes);
        assert!(!overlap(&clear));
        assert_eq!(area(&clear) + area(&panes), 1000 * 700);
        assert!(
            clear
                .iter()
                .all(|part| panes.iter().all(|pane| part.meet(*pane).is_none()))
        );
        assert_eq!(outside(whole, &[]), vec![whole]);
    }
}
