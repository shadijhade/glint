//! Where a pane held over a mosaic would go.

use super::{Axis, Laid, Rect, Room, Side, Spot};

/// How near a side of the mosaic a pane is held, in pixels, to go along the whole of that side.
pub const EDGE_BAND: f32 = 28.0;

/// How near the middle of a seam a pane is held, in pixels beyond the gap the seam is in, to go between the two parts
/// there.
pub const SEAM_REACH: f32 = 12.0;

/// Where a pane held at a point would go in a mosaic laid out as `laid` in `room`. Near a side of the mosaic it goes
/// along that whole side, and at a seam between the two parts there. Anywhere else it goes beside the pane it is
/// over, at the side of that pane it is nearest to, and takes that half of it. None for a point outside the room.
#[must_use]
pub fn spot_under<T: Copy + PartialEq>(laid: &Laid<T>, room: &Room, x: f32, y: f32) -> Option<Spot<T>> {
    if !room.rect.has(x, y) {
        return None;
    }
    // In the window the start edge is the left one, unless the room is read right to left.
    let seen = |side: Side| if room.rtl { side.mirrored() } else { side };
    let (side, away) = nearest_side(room.rect, x, y);
    if laid.panes.len() > 1 && away < EDGE_BAND {
        return Some(Spot::Edge(seen(side)));
    }
    let at_seam = laid.seams.iter().filter_map(|seam| {
        let (along, across, from, extent) = match seam.axis {
            Axis::Row => (x, y, seam.rect.y, seam.rect.h),
            Axis::Column => (y, x, seam.rect.x, seam.rect.w),
        };
        let away = (along - seam.middle()).abs();
        let over = across >= from && across < from + extent && away <= room.gap / 2.0 + SEAM_REACH;
        over.then_some((away, seam))
    });
    if let Some((_, seam)) = at_seam.min_by(|(a, _), (b, _)| a.total_cmp(b)) {
        return Some(Spot::Between(seam.seam.clone()));
    }
    let (pane, rect) = laid
        .panes
        .iter()
        .copied()
        .min_by(|(_, a), (_, b)| a.away(x, y).total_cmp(&b.away(x, y)))?;
    let (side, _) = nearest_side(rect, x, y);
    Some(Spot::Beside(pane, seen(side)))
}

/// The side of `rect` the point is nearest to as the rectangle's shape goes (half way to the middle is as far from a
/// long side as from a short one), with the start edge on the left, and how far the point is from that side.
fn nearest_side(rect: Rect, x: f32, y: f32) -> (Side, f32) {
    let sides = [
        (Side::Start, x - rect.x, rect.w),
        (Side::End, rect.right() - x, rect.w),
        (Side::Top, y - rect.y, rect.h),
        (Side::Bottom, rect.bottom() - y, rect.h),
    ];
    let part = |(_, away, extent): &(Side, f32, f32)| if *extent > 0.0 { away / extent } else { 0.0 };
    let nearest = sides.iter().min_by(|a, b| part(a).total_cmp(&part(b)));
    nearest.map_or((Side::Start, 0.0), |&(side, away, _)| (side, away.max(0.0)))
}
