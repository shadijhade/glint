//! A folder with the pictures that are in it lying on its front, larger than they stand in its pocket and with nothing
//! before them. What is seen of the folder, its tab and a rim all round, still says that it is one.

use super::own::margins;
use super::{LAP, Print, folder, known_folder, looks, print_corner};
use crate::theme;
use glint_model::num::nearest_f32;
use glint_model::paths::KnownId;
use glint_model::style::Drawings;
use gpui_kit::prelude::*;
use gpui_kit::{App, Div, Hsla, Pixels, div, img};

/// How wide the white edge of a picture is. All of this is in the picture's own units, 48 to a side.
const EDGE: f32 = 0.9;
/// How much of the folder is seen at either side of the picture and under it, and how far its top is over it.
const RIM: f32 = 2.6;
const TAB: f32 = 4.6;
/// How much lower the picture in front lies with another one behind it, and how much is left of that at either side.
const LOWER: f32 = 2.4;
const NARROWER: f32 = 2.8;

/// Where a picture lies: from the left, from the top, how wide and how high it is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

/// The empty room round a folder's picture: at either side, over it and under it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Room {
    side: f32,
    over: f32,
    under: f32,
}

/// The room round Glint's own folder.
const GLINTS: Room = Room {
    side: 4.,
    over: 8.5,
    under: 7.5,
};

/// Where the picture in front lies on a folder with this `room` round it, and the one behind it, if there `is_another`.
fn places(room: Room, is_another: bool) -> (Place, Option<Place>) {
    let Room { side, over, under } = room;
    let one = Place {
        x: side + RIM,
        y: over + TAB,
        w: 48. - 2. * (side + RIM),
        h: 48. - over - TAB - under - RIM,
    };
    if !is_another {
        return (one, None);
    }
    let front = Place {
        y: one.y + LOWER,
        h: one.h - LOWER,
        ..one
    };
    let behind = Place {
        x: one.x + NARROWER,
        w: one.w - 2. * NARROWER,
        // As far down as the round corners of the one in front leave it to be seen.
        h: LOWER + super::PRINT_CORNER + LAP,
        ..one
    };
    (front, Some(behind))
}

/// The room round the theme's own drawing of the folder of `place`, or of every folder, where it has one, and else round
/// Glint's.
fn room_round(place: Option<KnownId>, cx: &App) -> Room {
    let names = place.map(Drawings::of_place).into_iter().chain([Drawings::FOLDER]);
    let names: Vec<&str> = names.collect();
    looks::own(&names, cx).map_or(GLINTS, |drawing| {
        let own = margins(&drawing, cx);
        Room {
            side: own.side * 48.,
            over: own.top * 48.,
            under: own.foot * 48.,
        }
    })
}

impl Print {
    /// It on its white paper, lying at `place`. It shows as it comes out ([`Print::out`]). Of a picture that is higher than
    /// `seen` the part is there that [`Print::down`] says.
    fn lying(&self, place: Place, seen: f32, unit: Pixels, cx: &App) -> Div {
        let Place { x, y, w, h } = place;
        let (room, high) = (w - 2. * EDGE, seen - 2. * EDGE);
        let pixels = self.image.size(0);
        let (width, height) = (nearest_f32(pixels.width.0.max(1)), nearest_f32(pixels.height.0.max(1)));
        let scale = (room / width).max(high / height);
        let (width, height) = (width * scale, height * scale);
        let picture = img(self.image.clone())
            .absolute()
            .left(unit * ((room - width) / 2.))
            .top(unit * ((high - height) * self.down))
            .w(unit * width)
            .h(unit * height);
        let corner = print_corner(cx);
        div()
            .absolute()
            .left(unit * x)
            .top(unit * y)
            .w(unit * w)
            .h(unit * h)
            .rounded(unit * corner)
            .bg(gpui_kit::white())
            .shadow(theme::elevation::raised(cx))
            .opacity(theme::motion::enter(self.out))
            .child(
                div()
                    .absolute()
                    .inset(unit * EDGE)
                    .rounded(unit * (corner - EDGE).max(0.))
                    .overflow_hidden()
                    .child(picture),
            )
    }
}

/// A folder `across` wide, in `color`, closed, with one picture lying on its front, or two, the one in `front` over the one
/// `behind`. `place`: whose folder it is, where it is that of a place.
pub fn folder_under(
    place: Option<KnownId>,
    across: Pixels,
    color: Hsla,
    front: &Print,
    behind: Option<&Print>,
    cx: &App,
) -> Div {
    let unit = across / 48.;
    let folder = match place {
        Some(place) => known_folder(place, across, cx),
        None => folder(across, color, None, cx),
    };
    let (at, at_behind) = places(room_round(place, cx), behind.is_some());
    let behind = behind.zip(at_behind).map(|(print, at_behind)| {
        // In the shade of the one in front.
        let shade = div().absolute().inset_0().bg(gpui_kit::black().opacity(0.14));
        print
            .lying(at_behind, at.h, unit, cx)
            .child(shade.rounded(unit * print_corner(cx)))
    });
    let front = front.lying(at, at.h, unit, cx);
    folder.relative().children(behind).child(front)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pictures_lie_within_the_folder_and_are_larger_than_in_its_pocket() {
        for room in [
            GLINTS,
            Room {
                side: 1.,
                over: 3.,
                under: 2.,
            },
        ] {
            let (alone, none) = places(room, false);
            assert_eq!(none, None);
            let (front, behind) = places(room, true);
            let behind = behind.expect("there are two");
            for Place { x, y, w, h } in [alone, front, behind] {
                assert!(x > room.side && x + w < 48. - room.side, "{x} and {w}");
                assert!(y > room.over && y + h < 48. - room.under, "{y} and {h}");
            }
            assert!(
                behind.y < front.y && behind.y + behind.h > front.y,
                "it comes out over the one in front"
            );
        }
        let (alone, _) = places(GLINTS, false);
        let in_the_pocket = super::super::IN_FRONT;
        assert!(alone.w * alone.h > 1.4 * in_the_pocket.w * (super::super::POCKET - in_the_pocket.y));
    }
}
