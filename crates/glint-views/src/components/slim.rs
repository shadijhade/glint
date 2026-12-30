//! The sidebar that opens on hover ([#103](https://github.com/shadijhade/glint/issues/103)): a slim strip of icons, and
//! while the pointer is on it the whole sidebar, over the files.
//!
//! The window decides how far open it is, and tells what is in the sidebar, the tabs and the places, before it draws them
//! ([`SlimCell`]). They are laid out as wide as the open sidebar at any moment, and its edge uncovers them: nothing is
//! measured or cut to size again on the way, every row stays at its height, and in a sidebar at the side that reading
//! starts from every icon stays where it is, under the pointer.

use crate::kit::prelude::*;
use crate::platform::file_dialog;
use crate::{i18n, state, theme};
use std::cell::Cell;
use std::rc::Rc;
use theme::Tokens;

/// How wide the strip is: 48 px at the usual text size, as the strip of Windows' own apps.
pub const STRIP: Rems = rems(3.);
/// The room at each side of the sidebar's rows, in units of [`space`].
pub const SIDE: f32 = 2.;
/// The line round a row.
const LINE: Pixels = px(1.);
/// How far in the icon is of a row that has room for an arrow before it, in units of [`space`].
pub const GUTTER: f32 = 6.;
/// How far from the end of its row an arrow is that is there, and the room it takes with that, in units of [`space`].
const ARROW_IN: f32 = 1.;
const ARROW_ROOM: f32 = 5.5;

/// Where the window says how its sidebar is. None while it doesn't open on hover.
pub type SlimCell = Rc<Cell<Option<Slim>>>;

/// Whether the sidebar opens on hover. Beside another program's dialog it is whole at any time: what it offers there are
/// words, and such a window is soon gone.
#[must_use]
pub fn is_on(cx: &App) -> bool {
    state::settings(cx).rail.opens_on_hover && !file_dialog::is_one(cx)
}

/// A sidebar that opens on hover, as it is at this moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slim {
    /// How wide it is once it is open.
    pub whole: Pixels,
    /// How wide it is now.
    pub now: Pixels,
    /// How far it is open, from the strip (0) to all of it (1): what is beside the icons is seen as much.
    pub open: f32,
    /// Whether it is at the side that reading starts from. Its icons stay where they are then, and the arrow that a row
    /// has before its icon in any other sidebar is at the row's end.
    pub at_start: bool,
}

impl Slim {
    /// Whether it is the strip, with nothing seen beside the icons.
    #[must_use]
    pub fn is_strip(self) -> bool {
        self.open <= 0.
    }

    /// How wide its rows are now.
    #[must_use]
    pub fn row(self, cx: &App) -> Pixels {
        between_sides(self.now, cx)
    }

    /// How wide its rows are once it is open.
    #[must_use]
    pub fn whole_row(self, cx: &App) -> Pixels {
        between_sides(self.whole, cx)
    }

    /// `words` that are seen as far as the sidebar is open. They keep their room in the strip, and can't be pressed there.
    pub fn uncover<E: Styled>(self, words: E) -> E {
        if self.is_strip() {
            words.invisible()
        } else {
            words.opacity(self.open)
        }
    }

    /// `row` as wide as the sidebar's rows are now, in a list as wide as they will be: from the side that reading starts
    /// from, as the sidebar uncovers it.
    pub fn narrow(self, row: impl IntoElement, cx: &App) -> Div {
        let row = div().flex_none().w(self.row(cx)).child(row);
        row_start().w_full().child(row)
    }

    /// The short line that stands for a section's title in the strip.
    #[must_use]
    pub fn rule(self, t: &Tokens) -> Div {
        let line = div().absolute().top(relative(0.5)).w(space(4.)).h(px(1.));
        let line = if i18n::is_rtl() {
            line.right(space(2.))
        } else {
            line.left(space(2.))
        };
        line.bg(t.stroke).opacity(1. - self.open)
    }
}

/// `rail`, which is laid out as wide as the open sidebar, as far as `slim` has it uncovered: from the side that reading
/// starts from.
pub fn uncovered(slim: Slim, rail: impl IntoElement + Styled) -> Div {
    let rail = rail.absolute().top_0().bottom_0().w(slim.whole);
    let rail = if i18n::is_rtl() { rail.right_0() } else { rail.left_0() };
    div().relative().size_full().overflow_hidden().child(rail)
}

/// What is between the sides of a sidebar `width` wide.
fn between_sides(width: Pixels, cx: &App) -> Pixels {
    (width - units(2. * SIDE, cx)).max(px(0.))
}

/// `n` units of [`space`].
fn units(n: f32, cx: &App) -> Pixels {
    space(n).to_pixels(theme::rem_size(cx))
}

/// What a row of the sidebar has along it but its words, in units of [`space`], as it is where the sidebar doesn't open on
/// hover.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Along {
    /// How far in the icon is.
    pub start: f32,
    /// How wide the icon is.
    pub icon: f32,
    /// The room between two things.
    pub gap: f32,
    /// The room after the words.
    pub end: f32,
}

impl Along {
    /// Leaves room for the arrow of a row that `has` one, where the arrows are at the rows' ends.
    #[must_use]
    pub fn before_arrow(self, slim: Option<Slim>, has: bool) -> Self {
        if has && arrows_are_last(slim) {
            Self {
                end: ARROW_ROOM,
                ..self
            }
        } else {
            self
        }
    }

    /// How far in the icon is: in the strip, in the middle of it, and once the sidebar is open.
    fn starts(self, slim: Slim, cx: &App) -> (Pixels, Pixels) {
        let row = between_sides(STRIP.to_pixels(theme::rem_size(cx)), cx);
        let strip = (row - units(self.icon, cx)) * 0.5 - LINE;
        let open = if slim.at_start {
            // No arrow is before it, and a folder of the tree is as far in from its place as ever.
            strip + units((self.start - GUTTER).max(0.), cx)
        } else {
            units(self.start, cx)
        };
        (strip, open)
    }

    /// `row` with its icon and what follows it, `words`. In a sidebar that opens on hover they are laid out as wide as
    /// they will be.
    pub fn lay<E>(
        self,
        row: E,
        slim: Option<Slim>,
        icon: impl IntoElement,
        words: impl IntoIterator<Item = AnyElement>,
        cx: &App,
    ) -> E
    where
        E: Styled + ParentElement,
    {
        let row = row.gap(space(self.gap)).pe(self.end);
        let Some(slim) = slim else {
            return row.ps(self.start).child(icon).children(words);
        };
        let (strip, open) = self.starts(slim, cx);
        let start = strip + (open - strip) * slim.open;
        let row = if i18n::is_rtl() { row.pr(start) } else { row.pl(start) };
        let beside = open + units(self.icon + self.gap + self.end, cx) + LINE * 2.;
        let words = row_start()
            .flex_none()
            .w((slim.whole_row(cx) - beside).max(px(0.)))
            .gap(space(self.gap))
            .children(words);
        row.child(icon).child(slim.uncover(words))
    }

    /// `words` that have a line to themselves and start where an icon would.
    pub fn lay_words<E: Styled>(self, words: E, slim: Option<Slim>, cx: &App) -> E {
        let Some(slim) = slim else {
            return words.w_full().ps(self.start);
        };
        let (_, open) = self.starts(slim, cx);
        let words = words.w(slim.whole_row(cx));
        slim.uncover(if i18n::is_rtl() { words.pr(open) } else { words.pl(open) })
    }
}

/// Where a sidebar that opens on hover is in the window.
struct Place(Option<Bounds<Pixels>>);

impl Global for Place {}

/// Says that the sidebar is at `place` of the window, over whatever is laid out there. None: it doesn't open on hover.
pub fn put_at(place: Option<Bounds<Pixels>>, cx: &mut App) {
    if place != cx.try_global::<Place>().and_then(|place| place.0) {
        cx.set_global(Place(place));
    }
}

/// Whether `at` is on what is laid out at `bounds`, for what hears every move of a drag and goes by its own bounds. What is
/// in a sidebar that opens on hover (`slim`) isn't where that hasn't uncovered it, and what is beside the sidebar isn't
/// where that is over it.
#[must_use]
pub fn is_at(slim: Option<Slim>, bounds: Bounds<Pixels>, at: Point<Pixels>, cx: &App) -> bool {
    let place = cx.try_global::<Place>().and_then(|place| place.0);
    bounds.contains(&at) && slim.is_some() == place.is_some_and(|place| place.contains(&at))
}

/// Whether the arrows that open the rows' folders are at the rows' ends.
fn arrows_are_last(slim: Option<Slim>) -> bool {
    slim.is_some_and(|slim| slim.at_start)
}

/// Where the arrow is that opens a row's folders: before the row's icon, `start` units of [`space`] in, or at the end of
/// the row in a sidebar whose icons stay where they are.
#[must_use]
pub fn arrow_place(slim: Option<Slim>, start: f32, cx: &App) -> Div {
    if arrows_are_last(slim) {
        return at_end(slim, ARROW_IN, cx);
    }
    let place = div().absolute().top_0().bottom_0().flex().items_center();
    let place = if i18n::is_rtl() {
        place.right(space(start))
    } else {
        place.left(space(start))
    };
    place.when_some(slim, |place, slim| slim.uncover(place))
}

/// Where a button is that a row has at its end, `offset` units of [`space`] from there. In a sidebar that opens on hover
/// it is where it will be, and the sidebar's edge comes to it.
#[must_use]
pub fn at_end(slim: Option<Slim>, offset: f32, cx: &App) -> Div {
    let past = slim.map_or(px(0.), |slim| slim.whole_row(cx) - slim.row(cx));
    let end = units(offset, cx) - past;
    let place = div().absolute().top_0().bottom_0().flex().items_center();
    let place = if i18n::is_rtl() {
        place.left(end)
    } else {
        place.right(end)
    };
    place.when_some(slim, |place, slim| slim.uncover(place))
}

/// How far from its row's end a button is that stands before the row's arrow, in units of [`space`].
#[must_use]
pub fn beside_arrow(slim: Option<Slim>, has_arrow: bool) -> f32 {
    if has_arrow && arrows_are_last(slim) {
        ARROW_ROOM
    } else {
        ARROW_IN
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use gpui_kit::TestAppContext;

    /// A tab, a place, a folder under it, and a row that has no room for an arrow.
    const ROWS: [Along; 4] = [
        Along {
            start: 1.75,
            icon: 4.5,
            gap: 1.5,
            end: 1.,
        },
        Along {
            start: GUTTER,
            icon: 5.,
            gap: 2.5,
            end: 2.,
        },
        Along {
            start: GUTTER + 3.,
            icon: 4.,
            gap: 2.,
            end: 2.,
        },
        Along {
            start: 2.,
            icon: 4.5,
            gap: 2.,
            end: 2.,
        },
    ];

    /// A sidebar 240 px wide, that far open.
    fn sidebar(open: f32, at_start: bool) -> Slim {
        let strip = 48.;
        Slim {
            whole: px(240.),
            now: px(strip + (240. - strip) * open),
            open,
            at_start,
        }
    }

    fn near(a: Pixels, b: Pixels) -> bool {
        (a - b).abs() < px(0.01)
    }

    #[gpui_kit::test]
    fn an_icon_is_in_the_middle_of_the_strip_and_stays_there_at_the_side_that_reading_starts_from(
        cx: &mut TestAppContext,
    ) {
        let _guard = testing::lock();
        cx.update(|cx| {
            testing::init(cx);
            for along in ROWS {
                let middle = |start: Pixels| LINE + start + units(along.icon, cx) / 2.;
                let (strip, open) = along.starts(sidebar(0., true), cx);
                assert!(near(middle(strip), sidebar(0., true).row(cx) / 2.), "{along:?}");
                // A folder under a place is as far in from there as in any other sidebar.
                let under = units((along.start - GUTTER).max(0.), cx);
                assert!(near(open, strip + under), "{along:?}");
                // At the other side the strip is where the rows end, and the icon goes to its own place.
                let (strip, open) = along.starts(sidebar(0., false), cx);
                assert!(near(middle(strip), sidebar(0., false).row(cx) / 2.), "{along:?}");
                assert!(near(open, units(along.start, cx)), "{along:?}");
            }
        });
    }

    #[gpui_kit::test]
    fn a_row_with_an_arrow_at_its_end_keeps_room_for_it(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let [_, place, ..] = ROWS;
        let (start, end) = (Some(sidebar(1., true)), Some(sidebar(1., false)));
        assert!(place.before_arrow(start, true).end > place.end);
        assert_eq!(place.before_arrow(start, false), place, "it has no arrow");
        assert_eq!(place.before_arrow(end, true), place, "its arrow is before the icon");
        assert_eq!(place.before_arrow(None, true), place);
        // A button at the row's end stands before the arrow that is there.
        assert!(beside_arrow(start, true) > beside_arrow(start, false));
        assert_eq!(beside_arrow(end, true), beside_arrow(end, false));
    }

    #[gpui_kit::test]
    fn what_a_drag_is_over_is_what_is_seen_there(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let place = |left: f32, width: f32| Bounds::new(point(px(left), px(48.)), size(px(width), px(500.)));
        let (row, files) = (place(8., 224.), place(48., 900.));
        let at = |x: f32| point(px(x), px(100.));
        let is_at = |cx: &mut TestAppContext, slim, bounds, x: f32| cx.update(|cx| is_at(slim, bounds, at(x), cx));
        // A sidebar that doesn't open on hover is over nothing.
        assert!(is_at(cx, None, row, 20.) && is_at(cx, None, files, 100.));

        let half = sidebar(0.5, true);
        cx.update(|cx| put_at(Some(place(0., f32::from(half.now))), cx));
        assert!(
            is_at(cx, Some(half), row, 100.) && !is_at(cx, None, files, 100.),
            "it is over the files"
        );
        assert!(
            !is_at(cx, Some(half), row, 200.) && is_at(cx, None, files, 200.),
            "it isn't there yet"
        );
        assert!(!is_at(cx, Some(half), row, 4.), "that is beside the row");
        cx.update(|cx| put_at(None, cx));
        assert!(is_at(cx, None, files, 100.));
    }
}
