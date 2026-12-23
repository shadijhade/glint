//! Where a mosaic's panes are in the window, and the seams between them.

use super::{Axis, Mosaic, Node, Side, Split};
use crate::num::nearest_f32;

/// A rectangle in the window, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    /// Its left edge.
    pub x: f32,
    /// Its top edge.
    pub y: f32,
    /// How wide it is.
    pub w: f32,
    /// How tall it is.
    pub h: f32,
}

impl Rect {
    /// The rectangle with its top left corner at `x` and `y`.
    #[must_use]
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// Its right edge.
    #[must_use]
    pub fn right(self) -> f32 {
        self.x + self.w
    }

    /// Its bottom edge.
    #[must_use]
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    /// Whether the point is in it.
    #[must_use]
    pub fn has(self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    /// How far the point is from it: nothing for a point in it.
    #[must_use]
    pub fn away(self, x: f32, y: f32) -> f32 {
        let across = (self.x - x).max(x - self.right()).max(0.0);
        let down = (self.y - y).max(y - self.bottom()).max(0.0);
        across.hypot(down)
    }

    /// The rectangle `t` of the way from this one to `to`: this one at nothing, `to` at one.
    #[must_use]
    pub fn toward(self, to: Rect, t: f32) -> Rect {
        let between = |from: f32, to: f32| from + (to - from) * t;
        Rect {
            x: between(self.x, to.x),
            y: between(self.y, to.y),
            w: between(self.w, to.w),
            h: between(self.h, to.h),
        }
    }

    /// Where it begins along `axis`, and how far it goes.
    fn along(self, axis: Axis) -> (f32, f32) {
        match axis {
            Axis::Row => (self.x, self.w),
            Axis::Column => (self.y, self.h),
        }
    }

    /// The part of it that begins at `from` along `axis` and goes on for `size`.
    fn cut(self, axis: Axis, from: f32, size: f32) -> Rect {
        match axis {
            Axis::Row => Rect {
                x: from,
                w: size,
                ..self
            },
            Axis::Column => Rect {
                y: from,
                h: size,
                ..self
            },
        }
    }
}

/// The room a mosaic is laid out in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    /// Where the mosaic is.
    pub rect: Rect,
    /// The room between two panes, where the seam between them is taken hold of.
    pub gap: f32,
    /// How narrow and how low a seam can make a pane.
    pub least: f32,
    /// The reading direction is right to left: the start edge is the right one.
    pub rtl: bool,
}

impl Room {
    /// Where `x` is seen in a mirror that stands in the middle of the room.
    fn mirror(&self, x: f32) -> f32 {
        2.0 * self.rect.x + self.rect.w - x
    }

    /// `rect` seen in that mirror.
    fn mirrored(&self, rect: Rect) -> Rect {
        Rect {
            x: self.mirror(rect.right()),
            ..rect
        }
    }
}

/// The line between two parts of a split, which a drag moves.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Seam {
    /// The way from the root to the split: which part to go into, at each split on the way.
    pub(super) split: Vec<usize>,
    /// The part before the line.
    pub(super) after: usize,
}

impl Seam {
    /// How many splits it is inside of: none for a seam of the split that is the whole mosaic.
    #[must_use]
    pub fn depth(&self) -> usize {
        self.split.len()
    }
}

/// A seam where it is drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct SeamAt {
    /// Which seam it is, for [`Mosaic::drag_seam`].
    pub seam: Seam,
    /// The way the two parts go that it is between: the line itself goes the other way.
    pub axis: Axis,
    /// The room between the two parts.
    pub rect: Rect,
    /// How far the middle of the line can go along the axis, from where to where, before a pane gets smaller than the
    /// room's least.
    pub reach: (f32, f32),
}

impl SeamAt {
    /// Where the middle of the line is along the axis.
    #[must_use]
    pub fn middle(&self) -> f32 {
        let (from, size) = self.rect.along(self.axis);
        from + size / 2.0
    }
}

/// A mosaic laid out in a room.
#[derive(Debug, Clone, PartialEq)]
pub struct Laid<T> {
    /// Where each pane is, in reading order.
    pub panes: Vec<(T, Rect)>,
    /// The seams between them.
    pub seams: Vec<SeamAt>,
}

impl<T: Copy + PartialEq> Laid<T> {
    /// Where `pane` is.
    #[must_use]
    pub fn rect_of(&self, pane: T) -> Option<Rect> {
        self.panes.iter().find(|(here, _)| *here == pane).map(|(_, rect)| *rect)
    }
}

/// One part of a split along the split's axis.
struct Strip {
    from: f32,
    size: f32,
    /// How small it can get.
    least: f32,
}

impl<T: Copy + PartialEq> Mosaic<T> {
    /// Where every pane and every seam is in `room`. A zoomed pane is where it is when it isn't zoomed: giving it the
    /// room is the view's to do.
    #[must_use]
    pub fn laid(&self, room: &Room) -> Laid<T> {
        let mut laid = Laid {
            panes: Vec::new(),
            seams: Vec::new(),
        };
        lay(&self.root, room.rect, room, &mut Vec::new(), &mut laid);
        if room.rtl {
            for (_, rect) in &mut laid.panes {
                *rect = room.mirrored(*rect);
            }
            for seam in &mut laid.seams {
                seam.rect = room.mirrored(seam.rect);
                if seam.axis == Axis::Row {
                    seam.reach = (room.mirror(seam.reach.1), room.mirror(seam.reach.0));
                }
            }
        }
        laid
    }

    /// Moves `seam` so that the middle of its line is at `to`, a place in the window along the seam's axis (across for a
    /// line between panes side by side, down for one between panes above each other), or as near as the panes at its
    /// two sides let it. Only those two parts change. False, with nothing changed, when the seam isn't one of this
    /// mosaic's or there is no room to move it in.
    pub fn drag_seam(&mut self, seam: &Seam, to: f32, room: &Room) -> bool {
        let mut rect = room.rect;
        let mut node = &mut self.root;
        for &index in &seam.split {
            let Node::Split(split) = node else {
                return false;
            };
            let strips = strips(split, rect, room);
            let (Some(strip), Some(part)) = (strips.get(index), split.parts.get_mut(index)) else {
                return false;
            };
            rect = rect.cut(split.axis, strip.from, strip.size);
            node = &mut part.node;
        }
        let Node::Split(split) = node else {
            return false;
        };
        let (from, extent) = rect.along(split.axis);
        let free = free_in(split, extent, room.gap);
        let to = if room.rtl && split.axis == Axis::Row {
            room.mirror(to)
        } else {
            to
        };
        let before: f32 = split.parts.iter().take(seam.after).map(|part| part.share).sum();
        let (Some(first), Some(second)) = (split.parts.get(seam.after), split.parts.get(seam.after + 1)) else {
            return false;
        };
        let both = first.share + second.share;
        let low = before + least(&first.node, split.axis, room) / free;
        let high = before + both - least(&second.node, split.axis, room) / free;
        // The middle of the line is half a gap after the part before it, and there is a gap after each part before that.
        let gap = gap_in(split, extent, room.gap);
        let line = (to - from - gap * (nearest_f32(seam.after) + 0.5)) / free;
        if !(free > 0.0 && low <= high && line.is_finite()) {
            return false;
        }
        let line = line.clamp(low, high);
        for (part, share) in split
            .parts
            .iter_mut()
            .skip(seam.after)
            .zip([line - before, before + both - line])
        {
            part.share = share;
        }
        true
    }

    /// Gives the parts of the split that `seam` is in as much room as each other, as [`Mosaic::even_out`] does for all
    /// of them. False when the seam isn't one of this mosaic's.
    pub fn even_out_at(&mut self, seam: &Seam) -> bool {
        let Some(split) = self.root.split_at(&seam.split) else {
            return false;
        };
        let all = nearest_f32(split.weight());
        for part in &mut split.parts {
            part.share = nearest_f32(part.node.weight(split.axis)) / all;
        }
        true
    }
}

/// The pane next to `from` at `side`: of the panes that begin where it ends that way, the nearest, and of those the one
/// that has most of that edge in common with it. `panes` are as [`Mosaic::laid`] gives them, in a room read `rtl`.
#[must_use]
pub fn toward<T: Copy + PartialEq>(panes: &[(T, Rect)], from: T, side: Side, rtl: bool) -> Option<T> {
    let (_, here) = panes.iter().find(|(pane, _)| *pane == from)?;
    // In the window, the start edge is the left one unless the room is read right to left.
    let side = if rtl { side.mirrored() } else { side };
    let mut next: Option<(T, f32, f32)> = None;
    for &(pane, rect) in panes {
        if pane == from {
            continue;
        }
        let (gap, shared) = match side {
            Side::Start => (
                here.x - rect.right(),
                overlap(here.y, here.bottom(), rect.y, rect.bottom()),
            ),
            Side::End => (
                rect.x - here.right(),
                overlap(here.y, here.bottom(), rect.y, rect.bottom()),
            ),
            Side::Top => (
                here.y - rect.bottom(),
                overlap(here.x, here.right(), rect.x, rect.right()),
            ),
            Side::Bottom => (
                rect.y - here.bottom(),
                overlap(here.x, here.right(), rect.x, rect.right()),
            ),
        };
        if gap < -0.5 || shared <= 0.0 {
            continue;
        }
        let nearer = next.is_none_or(|(_, least, most)| gap < least - 0.5 || (gap < least + 0.5 && shared > most));
        if nearer {
            next = Some((pane, gap, shared));
        }
    }
    next.map(|(pane, ..)| pane)
}

/// How much two stretches of a line have in common.
fn overlap(a_from: f32, a_to: f32, b_from: f32, b_to: f32) -> f32 {
    a_to.min(b_to) - a_from.max(b_from)
}

/// The gap between two parts of `split` in `extent` along its axis: `gap`, or what of it there is room for.
fn gap_in<T>(split: &Split<T>, extent: f32, gap: f32) -> f32 {
    let gaps = nearest_f32(split.parts.len().saturating_sub(1).max(1));
    gap.min((extent / gaps).floor())
}

/// The room the parts of `split` have among them along its axis, of `extent`: what the gaps between them leave.
fn free_in<T>(split: &Split<T>, extent: f32, gap: f32) -> f32 {
    let gaps = nearest_f32(split.parts.len().saturating_sub(1));
    (extent - gap_in(split, extent, gap) * gaps).max(0.0)
}

/// How small `node` can get along `axis`: every pane in it keeps the room's least.
fn least<T>(node: &Node<T>, axis: Axis, room: &Room) -> f32 {
    match node {
        Node::Pane(_) => room.least,
        Node::Split(split) => {
            let parts = split.parts.iter().map(|part| least(&part.node, axis, room));
            if split.axis == axis {
                parts.sum::<f32>() + room.gap * nearest_f32(split.parts.len().saturating_sub(1))
            } else {
                parts.fold(0.0, f32::max)
            }
        }
    }
}

/// Where each part of `split` is along its axis in `rect`. Every line between two parts is at a whole pixel of the
/// room they share, so no pane is drawn half a pixel off.
fn strips<T>(split: &Split<T>, rect: Rect, room: &Room) -> Vec<Strip> {
    let (from, extent) = rect.along(split.axis);
    let (free, gap) = (free_in(split, extent, room.gap), gap_in(split, extent, room.gap));
    let last = split.parts.len().saturating_sub(1);
    let mut strips = Vec::with_capacity(split.parts.len());
    let (mut before, mut given) = (0.0, 0.0);
    for (index, part) in split.parts.iter().enumerate() {
        before += part.share;
        let upto = if index == last {
            free
        } else {
            (before * free).round().min(free)
        };
        strips.push(Strip {
            from: from + given + gap * nearest_f32(index),
            size: upto - given,
            least: least(&part.node, split.axis, room),
        });
        given = upto;
    }
    strips
}

/// Lays `node` out in `rect`, which is not mirrored yet. `path` is the way to it from the root.
fn lay<T: Copy>(node: &Node<T>, rect: Rect, room: &Room, path: &mut Vec<usize>, laid: &mut Laid<T>) {
    let split = match node {
        Node::Pane(pane) => {
            laid.panes.push((*pane, rect));
            return;
        }
        Node::Split(split) => split,
    };
    let strips = strips(split, rect, room);
    for (index, (part, strip)) in split.parts.iter().zip(&strips).enumerate() {
        path.push(index);
        lay(
            &part.node,
            rect.cut(split.axis, strip.from, strip.size),
            room,
            path,
            laid,
        );
        path.pop();
    }
    for (after, pair) in strips.windows(2).enumerate() {
        let [first, second] = pair else {
            continue;
        };
        let line = first.from + first.size;
        let gap = second.from - line;
        let middle = line + gap / 2.0;
        let low = first.from + first.least + gap / 2.0;
        let high = second.from + second.size - second.least - gap / 2.0;
        laid.seams.push(SeamAt {
            seam: Seam {
                split: path.clone(),
                after,
            },
            axis: split.axis,
            rect: rect.cut(split.axis, line, gap),
            reach: if low <= high { (low, high) } else { (middle, middle) },
        });
    }
}
