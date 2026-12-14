//! Where each page sits in the scrolling column at a zoom, and the zoom steps. Arithmetic only, no window.

use super::{GAP, MAX_FIT, MAX_PAGE_PIXELS, MAX_ZOOM, MIN_ZOOM, PAD, PageSize, ZOOM_STEPS};
use crate::kit::Picture;
use glint_model::num::{nearest_f64, saturating_u32};
use std::ops::Range;

/// The pages' places in the scrolling column at one zoom: pure arithmetic, no window.
///
/// Sizes not read yet are the first page's. Every place is in pixels from the top of the column, which starts with
/// [`PAD`] and puts [`GAP`] between pages.
#[derive(Clone, Debug)]
pub struct Layout {
    sizes: Vec<Option<PageSize>>,
    estimate: PageSize,
    zoom: f32,
    tops: Vec<f32>,
    end: f32,
    widest: f32,
}

impl Layout {
    /// `count` pages, the first `first` big, at zoom 1.
    #[must_use]
    pub fn new(count: usize, first: PageSize) -> Self {
        let mut sizes = vec![None; count];
        if let Some(slot) = sizes.first_mut() {
            *slot = Some(first);
        }
        let mut layout = Layout {
            sizes,
            estimate: first,
            zoom: 1.,
            tops: Vec::new(),
            end: 0.,
            widest: first.width,
        };
        layout.rebuild(1.);
        layout
    }

    /// How many pages.
    #[must_use]
    pub fn len(&self) -> usize {
        self.sizes.len()
    }

    /// No pages.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.sizes.is_empty()
    }

    /// The zoom the places are worked out for.
    #[must_use]
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Notes the sizes of pages `from..`; true when any place moved (a size that is the estimate moves nothing).
    pub fn set_sizes(&mut self, from: usize, sizes: &[PageSize]) -> bool {
        let mut changed = false;
        for (k, size) in sizes.iter().enumerate() {
            if let Some(slot) = self.sizes.get_mut(from + k) {
                changed |= *size != slot.unwrap_or(self.estimate);
                *slot = Some(*size);
            }
        }
        if changed {
            self.rebuild(self.zoom);
        }
        changed
    }

    /// Works the places out again at `zoom`.
    pub fn rebuild(&mut self, zoom: f32) {
        self.zoom = zoom;
        self.widest = self.sizes.iter().flatten().map(|s| s.width).fold(0., f32::max).max(
            if self.sizes.iter().any(Option::is_some) {
                0.
            } else {
                self.estimate.width
            },
        );
        self.tops.clear();
        self.tops.reserve(self.sizes.len());
        let mut y = PAD;
        for i in 0..self.sizes.len() {
            self.tops.push(y);
            y += self.size_of(i).height * zoom + GAP;
        }
        self.end = if self.sizes.is_empty() { 2. * PAD } else { y - GAP + PAD };
    }

    /// Page `i`'s size at zoom 1 (the estimate until it is read).
    #[must_use]
    pub fn size_of(&self, i: usize) -> PageSize {
        self.sizes.get(i).copied().flatten().unwrap_or(self.estimate)
    }

    /// Page `i`'s width and height on screen.
    #[must_use]
    pub fn extent(&self, i: usize) -> (f32, f32) {
        let s = self.size_of(i);
        (s.width * self.zoom, s.height * self.zoom)
    }

    /// The top of page `i` in the column.
    #[must_use]
    pub fn top(&self, i: usize) -> f32 {
        self.tops.get(i).copied().unwrap_or(self.end)
    }

    /// The column's height.
    #[must_use]
    pub fn height(&self) -> f32 {
        self.end
    }

    /// The column's width when the box is `viewport` wide: the widest page and its margins, at least the box.
    #[must_use]
    pub fn width(&self, viewport: f32) -> f32 {
        (self.widest * self.zoom + 2. * PAD).max(viewport)
    }

    /// The zoom at which the widest page fills a box `viewport` wide (never bigger than `MAX_FIT`).
    #[must_use]
    pub fn fit_zoom(&self, viewport: f32) -> f32 {
        if self.widest <= 0. || viewport <= 2. * PAD {
            return 1.;
        }
        ((viewport - 2. * PAD) / self.widest).clamp(MIN_ZOOM, MAX_FIT)
    }

    /// The pages that intersect the span `from..to` of the column.
    #[must_use]
    pub fn visible(&self, from: f32, to: f32) -> Range<usize> {
        let n = self.sizes.len();
        // The first page whose bottom is below `from`; the first whose top is at or below `to`.
        let first = partition(n, |i| self.top(i) + self.extent(i).1 <= from);
        let last = partition(n, |i| self.top(i) < to);
        first..last.max(first)
    }

    /// The page at `y`: the one whose slot (with half the gap either side) holds it; the first or last at the ends.
    #[must_use]
    pub fn page_at(&self, y: f32) -> usize {
        let n = self.sizes.len();
        if n == 0 {
            return 0;
        }
        partition(n, |i| self.top(i) + self.extent(i).1 + GAP / 2. <= y).min(n - 1)
    }

    /// Where `y` is, as a page and how far down it (in pages' heights, so it survives a zoom).
    #[must_use]
    pub fn anchor(&self, y: f32) -> Anchor {
        let page = self.page_at(y);
        let height = self.extent(page).1.max(1.);
        Anchor {
            page,
            fraction: (y - self.top(page)) / height,
        }
    }

    /// The `y` an anchor is at now.
    #[must_use]
    pub fn place(&self, anchor: Anchor) -> f32 {
        self.top(anchor.page) + anchor.fraction * self.extent(anchor.page).1
    }
}

/// The first index in `0..n` for which `before` is false (`before` is true for a prefix).
fn partition(n: usize, before: impl Fn(usize) -> bool) -> usize {
    let (mut lo, mut hi) = (0, n);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if before(mid) {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}

/// A place in the column that stays put through a zoom: a page and a fraction of its height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    pub page: usize,
    pub fraction: f32,
}

/// The next zoom step above `zoom` (a hair over, so a step you are on is passed).
#[must_use]
pub fn zoom_in(zoom: f32) -> f32 {
    ZOOM_STEPS
        .iter()
        .copied()
        .find(|&s| s > zoom * 1.01)
        .unwrap_or_else(|| MAX_ZOOM.max(zoom))
}

/// The next zoom step below `zoom`.
#[must_use]
pub fn zoom_out(zoom: f32) -> f32 {
    ZOOM_STEPS
        .iter()
        .rev()
        .copied()
        .find(|&s| s < zoom / 1.01)
        .unwrap_or_else(|| zoom.min(ZOOM_STEPS[0]))
}

/// The pixels to draw a page that is `width` by `height` on screen: times the window's `scale`, and cut down (the
/// shape kept) to [`MAX_PAGE_PIXELS`] and to the longest side a picture can have.
#[must_use]
pub fn device_size(width: f32, height: f32, scale: f32) -> (u32, u32) {
    let pixels = |side: f32| f64::from((side * scale).round().max(1.));
    let (w, h) = (pixels(width), pixels(height));
    let all = (nearest_f64(MAX_PAGE_PIXELS) / (w * h)).sqrt();
    let k = all.min(f64::from(Picture::MAX_SIDE) / w.max(h)).min(1.);
    (
        saturating_u32((w * k).floor().max(1.)),
        saturating_u32((h * k).floor().max(1.)),
    )
}
