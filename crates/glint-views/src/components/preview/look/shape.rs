//! How large the box that shows an item large is, and where it is in the window. Arithmetic only.
//!
//! A picture or a video has the box in its own shape, so nothing is around it but the box's header and its tools. The box
//! is in the middle of the window, or where it was dragged to.

use crate::components::preview::frame::HEADER;
use crate::components::preview::picture::drawn_in;
use crate::kit::prelude::*;
use crate::{i18n, theme};
use gpui_kit::{Size, size};

/// The most the box measures in the usual state, and the margin it keeps to the window's edges, in rem.
const MAX_WIDTH: f32 = 80.;
const MAX_HEIGHT: f32 = 56.;
const MARGIN: f32 = 2.;
/// The margin when it is maximized, in rem; nothing else limits it then.
const MAXIMIZED_MARGIN: f32 = 0.625;
/// The least that the box of a narrow picture measures across, and the least height a low one has there, in rem: the
/// header and the tools need as much.
const LEAST_WIDTH: f32 = 26.;
const LEAST_HEIGHT: f32 = 10.;
/// The least of both for a picture that is smaller than this each way, as an icon is: one looks closer at it.
const SMALL_WIDTH: f32 = 30.;
const SMALL_HEIGHT: f32 = 16.;
/// The most a recording's card takes across, in rem, and about how high it is with its details folded.
const CARD_WIDTH: f32 = 44.;
const CARD_HEIGHT: f32 = 16.5;
/// How much of the box's width stays in the window wherever it is dragged to, in rem.
const LEAST_SEEN: f32 = 6.;

/// What the box takes the shape of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::components::preview) struct Shape {
    /// How large the picture or the video is by itself.
    pub own: Size<Pixels>,
    /// How much larger than its space the preview around it is. None until both were drawn.
    pub around: Option<Size<Pixels>>,
}

/// What stays where it is while the box takes another size, and where the box was before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kept {
    /// The buttons to the items beside this one, at the start of the header: the next box begins where this one does.
    Steps(Bounds<Pixels>),
    /// The strip at the foot, where something opens or is written: the box is as wide as it was, and grows upwards.
    Strip(Bounds<Pixels>),
}

impl Kept {
    /// The same of a box that is at `at` now.
    pub(super) fn moved_to(self, at: Bounds<Pixels>) -> Self {
        match self {
            Kept::Steps(_) => Kept::Steps(at),
            Kept::Strip(_) => Kept::Strip(at),
        }
    }
}

/// The window, as far as the box goes by it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Ground {
    viewport: Size<Pixels>,
    /// How many pixels there are to the rem.
    rem: f32,
    /// How many of the screen's own pixels there are to each of these.
    density: f32,
    /// The box's buttons to the items beside this one are at its right.
    rtl: bool,
    /// The box has the window to itself, whatever is in it.
    maximized: bool,
}

impl Ground {
    pub(super) fn of(window: &Window, maximized: bool, cx: &App) -> Self {
        Ground {
            viewport: window.viewport_size(),
            rem: f32::from(theme::rem_size(cx)),
            density: window.scale_factor(),
            rtl: i18n::is_rtl(),
            maximized,
        }
    }

    fn rems(self, rems: f32) -> Pixels {
        px(rems * self.rem)
    }

    /// `size` in whole pixels of the screen. A box that ended between two of them would be a pixel wider or narrower from
    /// place to place, and so would the space in it.
    fn whole(self, size: Size<Pixels>) -> Size<Pixels> {
        size.map(|side| px((f32::from(side) * self.density).round() / self.density))
    }

    /// The most the box measures: what there is from `kept` to the window's edges, or what the box took from there before.
    pub(super) fn room(self, kept: Option<Kept>) -> Size<Pixels> {
        let margin = self.rems(if self.maximized { MAXIMIZED_MARGIN } else { MARGIN });
        let mut room = self.viewport.map(|side| (side - margin * 2.).max(px(0.)));
        if !self.maximized {
            room = room.min(&size(self.rems(MAX_WIDTH), self.rems(MAX_HEIGHT)));
        }
        let room = self.whole(room);
        let from = match kept {
            None => return room,
            Some(Kept::Steps(at)) => {
                let width = if self.rtl {
                    at.right() - at.left().min(margin)
                } else {
                    at.right().max(self.viewport.width - margin) - at.left()
                };
                size(width, at.bottom().max(self.viewport.height - margin) - at.top())
            }
            Some(Kept::Strip(at)) => size(at.size.width, at.bottom() - at.top().min(margin)),
        };
        from.min(&room)
    }

    /// How large the box is while `kept` stays where it is. Its `shape` is how large something is by itself, and how much
    /// there is around that in the box: it is drawn as large as it is, or as there is room for, and the box ends where it
    /// does. What has no shape has all the room.
    pub(super) fn size_for(self, shape: Option<(Size<Pixels>, Size<Pixels>)>, kept: Option<Kept>) -> Size<Pixels> {
        let room = self.room(kept);
        let Some((own, around)) = shape.filter(|_| !self.maximized) else {
            return match kept {
                Some(Kept::Strip(at)) => at.size,
                _ => room,
            };
        };
        let drawn = drawn_in(own, (room - around).max(&Size::default()), self.density);
        let small = size(self.rems(SMALL_WIDTH), self.rems(SMALL_HEIGHT));
        let least = if drawn.width < small.width && drawn.height < small.height {
            small
        } else {
            size(self.rems(LEAST_WIDTH), self.rems(LEAST_HEIGHT))
        };
        let least = size(least.width, least.height + around.height);
        let shaped = self.whole((drawn + around).max(&least).min(&room));
        match kept {
            Some(Kept::Strip(at)) => size(at.size.width, shaped.height),
            _ => shaped,
        }
    }

    /// A box of `size` in the middle of the window.
    pub(super) fn middle(self, size: Size<Pixels>) -> Bounds<Pixels> {
        let origin = point(
            (self.viewport.width - size.width) / 2.,
            (self.viewport.height - size.height) / 2.,
        );
        Bounds::new(origin, size)
    }

    /// A recording's card. It is in the middle with its details folded. They open upwards over their line, which stays
    /// where it was pressed.
    pub(super) fn card(self) -> Bounds<Pixels> {
        let width = self.room(None).width.min(self.rems(CARD_WIDTH));
        self.middle(self.whole(size(width, self.rems(CARD_HEIGHT))))
    }

    /// A box of `size` with `kept` where it was.
    pub(super) fn from(self, kept: Kept, size: Size<Pixels>) -> Bounds<Pixels> {
        let origin = match kept {
            Kept::Steps(at) if self.rtl => point(at.right() - size.width, at.top()),
            Kept::Steps(at) => at.origin,
            Kept::Strip(at) => point(at.left(), at.bottom() - size.height),
        };
        self.within_reach(Bounds::new(origin, size))
    }

    /// A box of `size` after one was dragged to `put`: its middle is where that one's is, and it is no further over the
    /// window's edges than that one.
    pub(super) fn at(self, put: Bounds<Pixels>, size: Size<Pixels>) -> Bounds<Pixels> {
        let origin = point(
            along(put.left(), put.right(), size.width, self.viewport.width),
            along(put.top(), put.bottom(), size.height, self.viewport.height),
        );
        self.within_reach(Bounds::new(origin, size))
    }

    /// The box at `at`, or as near to it as the pointer still gets hold of its header.
    fn within_reach(self, at: Bounds<Pixels>) -> Bounds<Pixels> {
        let seen = self.rems(LEAST_SEEN);
        let origin = point(
            at.left().min(self.viewport.width - seen).max(seen - at.size.width),
            at.top().min(self.viewport.height - self.rems(HEADER / 4.)).max(px(0.)),
        );
        Bounds::new(origin, at.size)
    }
}

/// Where a box that is `long` begins along a side of the window, `whole` long, after one was put there from `start` to
/// `end`.
fn along(start: Pixels, end: Pixels, long: Pixels, whole: Pixels) -> Pixels {
    let same_middle = (start + end - long) / 2.;
    same_middle.min(end.max(whole) - long).max(start.min(px(0.)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ground(width: f32, height: f32, rem: f32) -> Ground {
        Ground {
            viewport: size(px(width), px(height)),
            rem,
            density: 1.,
            rtl: false,
            maximized: false,
        }
    }

    fn sized(width: f32, height: f32) -> Size<Pixels> {
        size(px(width), px(height))
    }

    fn bounds(left: f32, top: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(left), px(top)), sized(width, height))
    }

    #[test]
    fn the_box_keeps_a_margin_and_grows_with_the_text_up_to_its_most() {
        assert_eq!(ground(1000., 700., 16.).room(None), sized(936., 636.));
        assert_eq!(ground(3000., 2000., 16.).room(None), sized(1280., 896.));
        assert_eq!(ground(3000., 2000., 20.).room(None), sized(1600., 1120.));
        assert_eq!(ground(20., 10., 16.).room(None), sized(0., 0.), "no room at all");
        let maximized = Ground {
            maximized: true,
            ..ground(3000., 2000., 16.)
        };
        assert_eq!(maximized.room(None), sized(2980., 1980.));
        let small = (sized(16., 16.), sized(2., 100.));
        assert_eq!(
            maximized.size_for(Some(small), None),
            sized(2980., 1980.),
            "whatever is in it"
        );
    }

    #[test]
    fn a_card_is_in_the_middle_and_no_wider_than_the_large_box() {
        assert_eq!(ground(3000., 2000., 16.).card(), bounds(1148., 868., 704., 264.));
        assert_eq!(ground(3000., 2000., 20.).card(), bounds(1060., 835., 880., 330.));
        assert_eq!(ground(500., 400., 16.).card(), bounds(32., 68., 436., 264.));
    }

    #[test]
    fn the_box_of_a_picture_ends_where_the_picture_does() {
        let ground = ground(1200., 800., 16.);
        let shaped = |width, height| ground.size_for(Some((sized(width, height), sized(2., 100.))), None);
        assert_eq!(
            ground.size_for(None, None),
            sized(1136., 736.),
            "a text has all the room"
        );
        // 636 high, and so 954 wide.
        assert_eq!(shaped(6000., 4000.), sized(956., 736.));
        assert_eq!(shaped(700., 500.), sized(702., 600.), "no larger than it is by itself");
        assert_eq!(shaped(6000., 600.), sized(1136., 260.), "a panorama");
        assert_eq!(shaped(1000., 6000.), sized(416., 736.), "the header has its room");
        assert_eq!(shaped(16., 16.), sized(480., 356.), "an icon has more");
    }

    #[test]
    fn a_box_that_was_dragged_stays_there_for_the_next_item() {
        let ground = ground(1200., 800., 16.);
        let put = bounds(700., 100., 480., 600.);
        assert_eq!(ground.at(put, put.size), put);
        assert_eq!(
            ground.at(put, sized(380., 700.)),
            bounds(750., 50., 380., 700.),
            "its middle stays"
        );
        assert_eq!(
            ground.at(put, sized(900., 600.)),
            bounds(300., 100., 900., 600.),
            "and it isn't cut off"
        );
        // One that was dragged over an edge is as far over it as before.
        let over = bounds(900., 500., 480., 600.);
        assert_eq!(ground.at(over, over.size), over);
        assert_eq!(ground.at(over, sized(900., 600.)), bounds(480., 500., 900., 600.));
    }

    #[test]
    fn the_header_stays_in_the_window_wherever_the_box_is_dragged_to() {
        let ground = ground(1200., 800., 16.);
        let origin_of = |left, top| ground.at(bounds(left, top, 480., 600.), sized(480., 600.)).origin;
        assert_eq!(origin_of(-2000., -2000.), point(px(96. - 480.), px(0.)));
        assert_eq!(origin_of(2000., 2000.), point(px(1200. - 96.), px(800. - 40.)));
    }

    #[test]
    fn the_buttons_stay_under_the_pointer_from_item_to_item() {
        let mut ground = ground(1200., 800., 16.);
        let kept = Kept::Steps(bounds(360., 32., 480., 736.));
        assert_eq!(ground.room(Some(kept)), sized(808., 736.), "up to the margin");
        assert_eq!(ground.from(kept, sized(808., 500.)), bounds(360., 32., 808., 500.));
        ground.rtl = true;
        assert_eq!(ground.room(Some(kept)), sized(808., 736.));
        assert_eq!(ground.from(kept, sized(808., 500.)), bounds(32., 32., 808., 500.));
        // One that is over the window's edge isn't made smaller by the press.
        ground.rtl = false;
        let over = bounds(900., 500., 480., 600.);
        assert_eq!(ground.room(Some(Kept::Steps(over))), over.size);
    }

    /// The details open upwards over their line, and a box that is as high as it can be isn't made narrower by them.
    #[test]
    fn the_strip_stays_where_it_is_while_it_grows() {
        let ground = ground(1200., 800., 16.);
        let of = |width, height, around| Some((sized(width, height), sized(2., around)));
        let high = ground.middle(ground.size_for(of(6000., 4000., 100.), None));
        let kept = Kept::Strip(high);
        assert_eq!(ground.size_for(of(6000., 4000., 200.), Some(kept)), high.size);
        assert_eq!(ground.from(kept, high.size), high);
        let low = ground.middle(ground.size_for(of(700., 500., 100.), None));
        assert_eq!(low, bounds(249., 100., 702., 600.));
        let kept = Kept::Strip(low);
        let grown = ground.size_for(of(700., 500., 160.), Some(kept));
        assert_eq!(ground.from(kept, grown), bounds(249., 40., 702., 660.));
        // A text is as high as it was, wherever it was dragged to.
        let text = Kept::Strip(bounds(100., 300., 936., 636.));
        assert_eq!(ground.size_for(None, Some(text)), sized(936., 636.));
    }
}
