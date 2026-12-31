//! The icon of a file's type in the corner of its thumbnail, where the person wants it there
//! ([`type_icons`](glint_model::store::ThumbnailSettings::type_icons)): a thumbnail shows what is in a file, and not whether
//! it is a picture, a video or a document.

use super::super::thumbnail::{Look, picture_of};
use super::{Frame, Plate, Spot, TILE_GROUP};
use crate::kit::prelude::*;
use crate::theme;
use glint_model::entries::FileEntry;
use glint_model::file_types::type_label;
use std::ops::RangeInclusive;

/// How wide the icon is, as a share of the tile's square, and between which sizes, in rem: as in the list at the least.
const SHARE: f32 = 1. / 6.;
const SIZES: RangeInclusive<f32> = 1.0..=2.5;

/// What stands in the corner of the thumbnail of `entry`, which was asked for at `square`. `None` where Settings has none
/// there, and for what is shown by an icon as it is: a folder, a program, a file without a thumbnail. While the pointer is
/// on the tile it gives way to the frames of a video, and to a name on a `plate` that comes with the pointer.
pub(super) fn type_icon(
    frame: &Frame,
    spot: Spot,
    entry: &FileEntry,
    square: f32,
    plate: Plate,
    cx: &App,
) -> Option<AnyElement> {
    if !crate::state::settings(cx).thumbnails.type_icons || frame.scrubs(entry, cx) {
        return None;
    }
    let look = frame
        .thumbs
        .read(cx)
        .look_arriving(entry, square, frame.metrics.room.scale);
    let (Look::Picture(drawn) | Look::StandIn(drawn)) = look else {
        return None;
    };
    if drawn.icon {
        return None;
    }
    let rem = frame.metrics.room.rem;
    let across = (spot.tile.thumb * SHARE).clamp(rem * SIZES.start(), rem * SIZES.end());
    // On a ground of its own, as the other marks: a theme's icons are drawn for its background.
    let chip = div()
        .id(("file-grid-type", spot.i))
        .role(Role::Image)
        .aria_label(type_label(entry))
        .test_support()
        .flex_none()
        .p(space(0.5))
        .rounded(theme::size::RADIUS_SM)
        .bg(theme::tokens(cx).background)
        .shadow(theme::elevation::raised(cx))
        // It comes with the picture, which takes the place of a larger one of these.
        .when(drawn.shown < 1., |chip| chip.opacity(drawn.shown))
        .when(plate == Plate::Pointed, |chip| {
            chip.group_hover(TILE_GROUP, |style| style.opacity(0.))
        })
        .child(picture_of(entry, px(across), cx));
    Some(chip.into_any_element())
}
