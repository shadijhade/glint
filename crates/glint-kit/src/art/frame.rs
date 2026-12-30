//! A frame of the theme's own round a part of the window: a drawing that goes round something of any size. Its corners
//! keep their size and stay where they are, each edge is drawn out along its side, and the middle over what is left
//! ([`Slice`]). The drawing is made into a picture once, at the size it has; a frame is nine parts of that picture.

use super::own::{self, Asked, Pose};
use super::{SCALE, looks};
use crate::theme;
use glint_model::num::saturating_u16;
use glint_model::style::{Drawing, Slice};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Bounds, Corners, Pixels, Window, canvas, div, point, px, size};
use std::cell::Cell;

/// The most copies of an edge along its side, and of the middle along each of its sides, where they are repeated. With
/// more than these each is drawn a little larger than it is.
const MOST_ALONG: f32 = 32.;

/// What of the window a theme can have a frame round.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Frame {
    /// The sheet the files are on.
    Sheet,
    /// A row or a tile that is a card.
    Card,
    /// What floats: a menu, a dialog.
    Panel,
    /// The head over the files.
    Head,
    /// The toolbar.
    Bar,
    /// What is selected.
    Selected,
    /// A field to write in.
    Field,
    /// A button.
    Button,
}

impl Frame {
    /// All of them.
    pub const ALL: [Self; 8] = [
        Self::Sheet,
        Self::Card,
        Self::Panel,
        Self::Head,
        Self::Bar,
        Self::Selected,
        Self::Field,
        Self::Button,
    ];

    /// What the drawing is called that is this frame.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Sheet => "frame-sheet",
            Self::Card => "frame-card",
            Self::Panel => "frame-panel",
            Self::Head => "frame-head",
            Self::Bar => "frame-bar",
            Self::Selected => "frame-selected",
            Self::Field => "frame-field",
            Self::Button => "frame-button",
        }
    }
}

/// A box, in pixels of the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Area {
    x: f32,
    y: f32,
    wide: f32,
    high: f32,
}

/// One of a frame's nine parts: what of the picture it is, where it goes, and whether it is drawn out across and down
/// (a corner is neither, an edge the one or the other, the middle both).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Part {
    from: Area,
    to: Area,
    across: bool,
    down: bool,
}

/// The parts of a frame whose picture is `own` pixels wide and high, cut as `slice` says, round `room`. Where the room
/// is narrower or lower than two corners, they are as much smaller. `mirrored`: for a window that is read from the
/// right, whose picture looks the other way.
fn nine(slice: Slice, own: (f32, f32), room: Area, mirrored: bool) -> Vec<Part> {
    let [start, top, end, bottom] = slice.edges(own.0, own.1);
    let (left, right) = if mirrored { (end, start) } else { (start, end) };
    let fits = |one: f32, other: f32, along: f32| {
        if one + other > along && one + other > 0. {
            along / (one + other)
        } else {
            1.
        }
    };
    let less = fits(left, right, room.wide).min(fits(top, bottom, room.high));
    let kept = |side: f32| (side * less).round();
    let across_from = [0., left, own.0 - right, own.0];
    let across_to = [0., kept(left), room.wide - kept(right), room.wide];
    let down_from = [0., top, own.1 - bottom, own.1];
    let down_to = [0., kept(top), room.high - kept(bottom), room.high];
    let mut parts = Vec::with_capacity(9);
    for row in 0..3 {
        for column in 0..3 {
            let from = Area {
                x: across_from[column],
                y: down_from[row],
                wide: across_from[column + 1] - across_from[column],
                high: down_from[row + 1] - down_from[row],
            };
            let to = Area {
                x: room.x + across_to[column],
                y: room.y + down_to[row],
                wide: across_to[column + 1] - across_to[column],
                high: down_to[row + 1] - down_to[row],
            };
            if from.wide > 0. && from.high > 0. && to.wide > 0. && to.high > 0. {
                parts.push(Part {
                    from,
                    to,
                    across: column == 1,
                    down: row == 1,
                });
            }
        }
    }
    parts
}

impl Part {
    /// Where the whole picture, which is `own` pixels wide and high, is laid so that this part of it is where it goes:
    /// once where it is drawn out, and once for each copy where it is `repeated`. With each comes what is seen of it.
    fn laid(self, own: (f32, f32), repeated: bool) -> Vec<(Area, Area)> {
        let Self { from, to, across, down } = self;
        // How many copies there are along a side, and how long each is.
        let copies = |drawn_out: bool, from: f32, to: f32| {
            if !(repeated && drawn_out) {
                return (1., to);
            }
            let count = (to / from).ceil().clamp(1., MOST_ALONG);
            (count, if count < MOST_ALONG { from } else { to / count })
        };
        let ((columns, wide), (rows, high)) = (copies(across, from.wide, to.wide), copies(down, from.high, to.high));
        let (times_wide, times_high) = (wide / from.wide, high / from.high);
        let mut all = Vec::new();
        let mut row = 0.;
        while row < rows {
            let mut column = 0.;
            while column < columns {
                let (x, y) = (to.x + column * wide, to.y + row * high);
                let whole = Area {
                    x: x - from.x * times_wide,
                    y: y - from.y * times_high,
                    wide: own.0 * times_wide,
                    high: own.1 * times_high,
                };
                let seen = Area {
                    x,
                    y,
                    wide: wide.min(to.x + to.wide - x),
                    high: high.min(to.y + to.high - y),
                };
                all.push((whole, seen));
                column += 1.;
            }
            row += 1.;
        }
        all
    }
}

/// The slice of a drawing that says none: all of it is its middle.
const WHOLE: Slice = Slice {
    start: 0,
    top: 0,
    end: 0,
    bottom: 0,
    tiles: false,
};

/// Whether the theme has a frame for `frame`, in the mode the window is in.
#[must_use]
pub fn has_frame(frame: Frame, cx: &App) -> bool {
    looks::own(&[frame.name()], cx).is_some()
}

/// The theme's frame round all of the box this is put in, in the colors of the part of the window that is being made.
/// It lets the pointer through. `None` where the theme has none: then nothing is made and nothing is drawn.
#[must_use]
pub fn frame(frame: Frame, cx: &App) -> Option<AnyElement> {
    let drawing = looks::own(&[frame.name()], cx)?;
    Some(framed(&drawing, cx))
}

/// `drawing` as a frame round all of the box this is put in.
fn framed(drawing: &Drawing, cx: &App) -> AnyElement {
    let mirrored = crate::i18n::is_rtl();
    let (wide, high) = drawing.sides();
    let sides = (px(f32::from(wide)), px(f32::from(high)));
    let pose = Pose {
        flip: mirrored,
        turn: 0,
    };
    let asked = Asked::of(drawing, sides, theme::tokens(cx).primary, None, pose, cx);
    let slice = drawing.slice().unwrap_or(WHOLE);
    let drawing = drawing.clone();
    let paint = move |bounds: Bounds<Pixels>, (): (), window: &mut Window, cx: &mut App| {
        let Some((picture, _)) = own::picture_soon(&drawing, asked, cx) else {
            return;
        };
        // In pixels of the screen, so that no part ends between two of them and a hair of what is under shows.
        let scale = window.scale_factor();
        let on_screen = |at: Pixels| (f32::from(at) * scale).round();
        let (x, y) = (on_screen(bounds.left()), on_screen(bounds.top()));
        let room = Area {
            x,
            y,
            wide: on_screen(bounds.right()) - x,
            high: on_screen(bounds.bottom()) - y,
        };
        let device = asked.device();
        let own = (f32::from(device.0), f32::from(device.1));
        let logical = |area: Area| {
            Bounds::new(
                point(px(area.x / scale), px(area.y / scale)),
                size(px(area.wide / scale), px(area.high / scale)),
            )
        };
        for part in nine(slice, own, room, mirrored) {
            for (whole, seen) in part.laid(own, slice.tiles) {
                let painted = window.paint_image(
                    logical(seen),
                    logical(whole),
                    Corners::default(),
                    picture.clone(),
                    0,
                    false,
                );
                if let Err(e) = painted {
                    glint_core::crash::note(format_args!("can't draw a frame: {e:#}"));
                    return;
                }
            }
        }
    };
    div()
        .absolute()
        .inset_0()
        .child(canvas(|_, _, _| (), paint).size_full())
        .into_any_element()
}

/// How wide the edges of the theme's frame for `frame` are at the start, the top, the end and the foot: what is in it
/// stands that far in. `None` where the theme has none.
#[must_use]
pub fn frame_edges(frame: Frame, cx: &App) -> Option<[Pixels; 4]> {
    let drawing = looks::own(&[frame.name()], cx)?;
    let (wide, high) = drawing.sides();
    let edges = drawing.slice().unwrap_or(WHOLE).edges(f32::from(wide), f32::from(high));
    // As the picture of it is: a whole number of the screen's pixels.
    let scale = SCALE.with(Cell::get);
    Some(edges.map(|edge| px(f32::from(saturating_u16((edge * scale).round())) / scale)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLICE: Slice = Slice {
        start: 2500,
        top: 2500,
        end: 2500,
        bottom: 5000,
        tiles: false,
    };

    fn area(x: f32, y: f32, wide: f32, high: f32) -> Area {
        Area { x, y, wide, high }
    }

    #[test]
    fn every_frame_has_the_name_a_theme_calls_it() {
        let names = Frame::ALL.map(Frame::name);
        assert_eq!(names, glint_model::style::Drawings::frames());
    }

    #[test]
    fn corners_keep_their_size_and_the_rest_is_drawn_out() {
        // A picture of 40 by 40: 10 at either side and at the top, 20 at the foot.
        let parts = nine(SLICE, (40., 40.), area(100., 50., 300., 200.), false);
        assert_eq!(parts.len(), 9);
        let (first, middle, last) = (parts[0], parts[4], parts[8]);
        assert_eq!(
            (first.from, first.to),
            (area(0., 0., 10., 10.), area(100., 50., 10., 10.))
        );
        assert!(!first.across && !first.down);
        assert_eq!(last.from, area(30., 20., 10., 20.));
        assert_eq!(last.to, area(390., 230., 10., 20.));
        assert_eq!(middle.from, area(10., 10., 20., 10.));
        assert_eq!(middle.to, area(110., 60., 280., 170.));
        assert!(middle.across && middle.down);
        // All of the room is filled, and nothing twice.
        let filled: f32 = parts.iter().map(|part| part.to.wide * part.to.high).sum();
        assert!((filled - 300. * 200.).abs() < 0.01);
        // What is read from the right has its start at the right.
        let uneven = Slice { start: 5000, ..SLICE };
        let mirrored = nine(uneven, (40., 40.), area(0., 0., 300., 200.), true);
        assert_eq!(mirrored[0].to.wide, 10.);
        assert_eq!(mirrored[2].to, area(280., 0., 20., 10.));
    }

    #[test]
    fn a_room_that_is_smaller_than_the_corners_has_smaller_ones() {
        let parts = nine(SLICE, (40., 40.), area(0., 0., 10., 15.), false);
        // 30 down have to fit into 15, so everything is half as large, and no middle is left down there.
        assert!(parts.iter().all(|part| part.to.x + part.to.wide <= 10.01));
        assert!(parts.iter().all(|part| part.to.y + part.to.high <= 15.01));
        assert_eq!(parts[0].to, area(0., 0., 5., 5.));
        let filled: f32 = parts.iter().map(|part| part.to.wide * part.to.high).sum();
        assert!((filled - 150.).abs() < 0.01);
        // Nothing is drawn of a drawing that is all middle but that.
        assert_eq!(nine(WHOLE, (40., 40.), area(0., 0., 100., 80.), false).len(), 1);
    }

    #[test]
    fn a_part_is_laid_once_drawn_out_or_as_often_as_it_fits() {
        let parts = nine(SLICE, (40., 40.), area(100., 50., 300., 200.), false);
        let (corner, top, middle) = (parts[0], parts[1], parts[4]);
        // The picture is where its corner is at the room's.
        assert_eq!(corner.laid((40., 40.), true), [(area(100., 50., 40., 40.), corner.to)]);
        // The top edge is 20 of the picture and 280 of the room: fourteen times as wide.
        let (whole, seen) = top.laid((40., 40.), false)[0];
        assert_eq!(seen, top.to);
        assert_eq!(whole, area(110. - 10. * 14., 50., 40. * 14., 40.));
        // Repeated, it is there fourteen times as it is, and the middle that many times in each of its rows.
        let copies = top.laid((40., 40.), true);
        assert_eq!(copies.len(), 14);
        assert_eq!(copies[1], (area(120., 50., 40., 40.), area(130., 50., 20., 10.)));
        let rows = (170_f32 / 10.).ceil();
        assert_eq!(middle.laid((40., 40.), true).len(), 14 * 17);
        assert!((rows - 17.).abs() < f32::EPSILON);
        // The last copy ends where the part does.
        let odd = Part {
            to: area(0., 0., 50., 10.),
            ..top
        };
        let last = *odd.laid((40., 40.), true).last().expect("a copy");
        assert_eq!(last.1, area(40., 0., 10., 10.));
        // Of more copies than anybody needs there are fewer, each larger.
        let long = Part {
            to: area(0., 0., 4000., 10.),
            ..top
        };
        let copies = long.laid((40., 40.), true);
        assert_eq!(copies.len(), 32);
        assert!((copies[0].1.wide - 125.).abs() < 0.01);
    }
}
