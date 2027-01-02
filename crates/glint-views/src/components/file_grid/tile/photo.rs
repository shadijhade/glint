//! A photo: the tile of a picture or a video among photos, and of a document that is known by its first page. The picture
//! has all of it, and what else there is to say of the item lies over the picture.

use super::super::photos::square_round;
use super::super::thumbnail::{Corners, Drawn, Look};
use super::{
    Fill, Frame, Paint, Plate, Spot, TILE_GROUP, badges, clicks_on, dimmed, in_its_place, line_of, marked_name,
    marks_corner, name_plate, option, pill_wash, pointer_handlers, scrub_and_lego, type_icon,
};
use crate::components::dragged_mark;
use crate::components::row_facts::MediaState;
use crate::components::shown_name::shown_name;
use crate::kit::prelude::*;
use crate::{i18n, theme};
use glint_model::columns::clock_time;
use glint_model::entries::FileEntry;
use glint_model::file_types::{has_own_icon, is_picture_or_video, is_video_entry};
use std::rc::Rc;

/// The marks on a photo stand on its own corners: it has no edge of its own, as a small print in a tile has.
const CORNERS: Corners = Corners { side: 0., foot: 0. };

/// Whether the tile of `entry` is a photo: one sees what is in the file, now or in a moment. A folder has a tile like the
/// grid's, and so has a file that is shown by an icon.
pub(super) fn is_photo(frame: &Frame, spot: Spot, entry: &FileEntry, cx: &App) -> bool {
    if entry.dir || has_own_icon(entry) {
        return false;
    }
    let (thumbs, scale) = (frame.thumbs.read(cx), frame.metrics.room.scale);
    frame.scrubs(entry, cx)
        || match thumbs.look(entry, spot.square, scale) {
            Look::Picture(drawn) | Look::StandIn(drawn) => !drawn.icon,
            Look::Icon => is_picture_or_video(entry) && !thumbs.has_none(entry, spot.square, scale),
            Look::Folder(_) => false,
        }
}

/// The tile of `entry`, which is a photo ([`is_photo`]).
pub(super) fn photo(frame: &Rc<Frame>, spot: Spot, entry: &FileEntry, cx: &App) -> AnyElement {
    let t = theme::tokens(cx);
    let paint = Paint::of(frame, entry, cx);
    let i = spot.i;
    let renaming = frame.rename.as_ref().filter(|rename| rename.path == entry.path);
    let plate = if paint.shown_focus || renaming.is_some() {
        Plate::Told
    } else {
        Plate::Pointed
    };

    let square = div()
        .absolute()
        .inset_0()
        .children(picture(frame, spot, entry, cx))
        .children(tint(frame, &paint, entry, t).map(|tint| over_picture().bg(tint)));
    let type_icon = type_icon::type_icon(frame, spot, entry, spot.square, plate, cx);
    let (square, status) = badges(frame, i, entry, square, type_icon, (plate, CORNERS), cx);
    let (square, seen, comment) = marks_corner(frame, (i, spot.tile.width), entry, square, (plate, CORNERS), cx);
    let square = square.children(length(frame, i, entry, cx));
    let square = scrub_and_lego(frame, i, entry, square, cx);

    let name = shown_name(entry, cx);
    let aria = marked_name(name, &frame.signs.on(&entry.name), seen.as_ref(), comment);
    let wash = seen.as_ref().and_then(|seen| pill_wash(seen, cx));
    let label = match renaming {
        Some(rename) => rename_box(frame, spot, rename, t),
        None => name_plate(i, name, None, wash, plate, clicks_on(frame, &paint, entry), t),
    };
    // While the shapes of the photos are read they may all move, so for that moment none shows.
    let faded = if frame.waits {
        Some(0.)
    } else {
        dimmed(frame, entry, paint.selected, status)
    };
    let tile = option(i, &paint, aria, &line_of(frame, entry).0)
        .text_color(t.foreground)
        .child(square.id(("file-grid-picture", i)).test_support())
        .child(over_picture().group_hover(TILE_GROUP, |style| style.bg(t.accent)))
        .children(ring(frame, i, &paint, t))
        .children(dragged_mark::light(
            ("file-grid-mark", i),
            (entry, paint.selected),
            frame.onto.as_ref(),
            theme::size::RADIUS_SM.now(),
            cx,
        ))
        .child(label)
        .when_some(faded, Styled::opacity);
    let cell = div()
        .size_full()
        .p(px(frame.metrics.inset))
        .child(pointer_handlers(tile, frame, i, renaming.is_some()));
    let square = square_round((spot.tile.width, spot.tile.height), frame.metrics.inset);
    in_its_place(frame, i, entry, cell, square, cx)
}

/// Something as large as the picture and with its corners, which is laid over or under it.
fn over_picture() -> Div {
    div().absolute().inset_0().rounded(theme::size::RADIUS_SM)
}

/// How a picture stands in its tile.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stands {
    /// It fills the tile, which has its shape.
    Whole,
    /// It is longer than any tile is ([`Shape`](glint_model::wall::Shape)): as large as it can be, with some of the tile left.
    Within,
    /// It is a small one, which would be a blur if it were made as large as its tile: in the middle, as large as it is.
    Small,
}

impl Stands {
    /// How `drawn` stands in a tile that is `wide` and `high`, whose thumbnail was asked for at `square`.
    fn of(drawn: &Drawn, square: f32, (wide, high): (f32, f32)) -> Stands {
        /// How much the shape of a tile can be off its picture's by the rounding of both.
        const OFF: f32 = 0.05;
        let long = drawn.width.max(drawn.height);
        if long < square - 2. && long * 2. < wide.max(high) {
            return Stands::Small;
        }
        let shapes = (drawn.width * high) / (drawn.height * wide).max(1.);
        if (shapes - 1.).abs() <= OFF {
            Stands::Whole
        } else {
            Stands::Within
        }
    }
}

/// What a photo shows: a faint ground until its picture is in, and the picture. A picture without an edge of its own, such
/// as a logo, stands there with nothing under it.
fn picture(frame: &Frame, spot: Spot, entry: &FileEntry, cx: &App) -> Vec<AnyElement> {
    let ground = || over_picture().bg(theme::tokens(cx).muted).into_any_element();
    // A frame of the video is in the place of its picture while the pointer is on it.
    if frame.scrubs(entry, cx) {
        return vec![ground()];
    }
    let look = frame
        .thumbs
        .read(cx)
        .look_arriving(entry, spot.square, frame.metrics.room.scale);
    if look.arriving() {
        frame.arriving.set(true);
    }
    let (Look::Picture(drawn) | Look::StandIn(drawn)) = look else {
        return vec![ground()];
    };
    let inset = 2. * frame.metrics.inset;
    let stands = Stands::of(&drawn, spot.square, (spot.tile.width - inset, spot.tile.height - inset));
    let has_ground = drawn.is_sheet && (stands != Stands::Whole || drawn.shown < 1.);
    let image = img(drawn.image.clone());
    let image = match stands {
        Stands::Whole => image.size_full().object_fit(ObjectFit::Fill),
        Stands::Within => image.size_full().object_fit(ObjectFit::Contain),
        Stands::Small => image.w(px(drawn.width)).h(px(drawn.height)).flex_none(),
    };
    let image = image.when(drawn.is_sheet, |image| image.rounded(theme::size::RADIUS_SM));
    let picture = div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .when(drawn.shown < 1., |picture| picture.opacity(drawn.shown))
        .child(image);
    let ground = has_ground.then(ground);
    ground.into_iter().chain([picture.into_any_element()]).collect()
}

/// What lies on the picture of `entry` for the state its tile is in. Thin, for one still sees the picture.
fn tint(frame: &Frame, paint: &Paint, entry: &FileEntry, t: &theme::Tokens) -> Option<Hsla> {
    if paint.fill == Fill::Dropping {
        Some(t.primary.opacity(0.2))
    } else if paint.selected {
        (!frame.inactive).then(|| t.primary.opacity(0.14))
    } else {
        // Just arrived (created, pasted, dropped, renamed).
        frame.flashed.contains(&entry.path).then(|| t.primary.opacity(0.25))
    }
}

/// The ring round a photo that is selected or has the keyboard. A line in the color of the sheet is between it and the
/// picture, which can have any color: a thicker one where the keyboard is on one of several.
fn ring(frame: &Frame, i: usize, paint: &Paint, t: &theme::Tokens) -> Option<AnyElement> {
    let among = paint.selected && paint.shown_focus && frame.selection.len() > 1;
    let (thick, color) = if paint.selected && frame.inactive {
        (3., t.muted_foreground.opacity(0.7))
    } else if paint.selected || paint.fill == Fill::Dropping {
        (3., t.primary)
    } else if paint.shown_focus {
        (2., t.primary)
    } else {
        return None;
    };
    let line = div()
        .size_full()
        .border(px(if among { 3. } else { 1. }))
        .border_color(t.background)
        .rounded(theme::size::RADIUS_SM.now() - px(thick).min(theme::size::RADIUS_SM.now()));
    let ring = over_picture().border(px(thick)).border_color(color).child(line);
    Some(if paint.fill == Fill::Easing {
        let id = ("file-grid-select", (frame.fresh_turn << 24) | i);
        arrives(id, ring, Arrival::fade()).into_any_element()
    } else {
        ring.into_any_element()
    })
}

/// How long a video is, at the top corner where one starts to read. Not while one looks through its frames, which say what
/// time they are from.
fn length(frame: &Frame, i: usize, entry: &FileEntry, cx: &App) -> Option<AnyElement> {
    if !is_video_entry(entry) || frame.scrubs(entry, cx) {
        return None;
    }
    let MediaState::Said(facts) = frame.facts.read(cx).media_of(&frame.facts_key, entry) else {
        return None;
    };
    let seconds = facts.duration.filter(|seconds| *seconds > 0.)?;
    let chip = div()
        .id(("file-grid-length", i))
        .test_support()
        .absolute()
        .top(space(1.))
        .px(space(1.))
        .rounded(theme::size::RADIUS_SM)
        .bg(black().opacity(0.55))
        .text_size(theme::size::XXS)
        .text_color(white())
        .child(clock_time(seconds));
    let chip = if i18n::is_rtl() {
        chip.right(space(1.))
    } else {
        chip.left(space(1.))
    };
    Some(chip.into_any_element())
}

/// The box that renames a photo, over its foot. It is never as narrow as an upright photo can be, and lies over the tiles
/// beside this one, inside the row's ends.
fn rename_box(frame: &Frame, spot: Spot, rename: &super::super::rename::RenameView, t: &theme::Tokens) -> AnyElement {
    let (metrics, rem) = (&frame.metrics, frame.metrics.room.rem);
    let (row, pad) = (metrics.room.width, metrics.room.pad());
    let wide = spot.tile.width - 2. * metrics.inset;
    let across = wide.max((rem * 10.).min(row - 2. * pad)) - rem * 0.5;
    let begins = metrics
        .tiling
        .cell(spot.i)
        .map_or(0., |cell| metrics.left_of(pad + cell.along, cell.width) + metrics.inset);
    let most = (row - pad - across).max(pad);
    let left = (begins + (wide - across) / 2.).clamp(pad, most) - begins;
    let field = div()
        .absolute()
        .bottom(space(1.))
        .left(px(left))
        .w(px(across))
        .child(super::super::rename::box_element(rename, t));
    deferred(field).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn drawn(width: f32, height: f32) -> Drawn {
        Drawn {
            image: Arc::new(RenderImage::new(Vec::new())),
            icon: false,
            is_sheet: true,
            width,
            height,
            shown: 1.,
        }
    }

    #[test]
    fn a_picture_fills_the_tile_that_has_its_shape() {
        let stands = |width, height, tile| Stands::of(&drawn(width, height), 240., tile);
        assert_eq!(stands(240., 160., (300., 200.)), Stands::Whole);
        assert_eq!(
            stands(240., 161., (299., 201.)),
            Stands::Whole,
            "both are rounded to whole pixels"
        );
        assert_eq!(stands(160., 107., (300., 200.)), Stands::Whole, "somewhat smaller");
        assert_eq!(stands(240., 20., (300., 50.)), Stands::Within, "a panorama");
        assert_eq!(stands(48., 32., (300., 200.)), Stands::Small);
    }
}
