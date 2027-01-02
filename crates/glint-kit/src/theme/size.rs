//! Text sizes and corner radii. The text sizes are rems, so the text-size setting scales them (a rem is 14, 16 or 18
//! pixels, 16 by default). A radius is in pixels, times how round the person has corners ([`Radius`]).

use glint_model::store::RowHeights;
use glint_model::style::{Corners, Density, Rounds, Rows, Style};
use gpui_kit::component::button::ButtonRounded;
use gpui_kit::{AbsoluteLength, Length, Pixels, Rems, px, rems};
use std::cell::Cell;
use std::ops::{Add, Div, Mul, Sub};

/// The smallest text (badges): 11 pixels at the default text size.
pub const XXS: Rems = rems(0.6875);
/// Small text: 12 pixels at the default text size.
pub const XS: Rems = rems(0.75);
/// 14 pixels at the default text size.
pub const SM: Rems = rems(0.875);
/// Small things inside larger ones, such as a flyout's rows.
pub const RADIUS_SM: Radius = Radius::of(Thing::Control, 4.);
/// Buttons and fields.
pub const RADIUS: Radius = Radius::of(Thing::Control, 6.);
/// The address field.
pub const RADIUS_FIELD: Radius = Radius::of(Thing::Control, 8.);
/// Cards and banners.
pub const RADIUS_LG: Radius = Radius::of(Thing::Panel, 8.);
/// Dialogs.
pub const RADIUS_XL: Radius = Radius::of(Thing::Panel, 12.);
/// What floats and is as large as the sheet's corner: a list under the address field, a drawer.
pub const RADIUS_FLOAT: Radius = Radius::of(Thing::Panel, 10.);
/// The sheet the files are on: its one corner, where the bar meets the rail, or all of them.
pub const RADIUS_SHEET: Radius = Radius::of(Thing::Sheet, 10.);
/// A row's or a tile's highlight (hover, selection): a rounded fill inside its line.
pub const RADIUS_ROW: Radius = Radius::of(Thing::Row, 6.);
/// The highlight of a tile of the grid.
pub const RADIUS_TILE: Radius = Radius::of(Thing::Row, 8.);
/// A tab in a row over the files, or in the sidebar.
pub const RADIUS_TAB: Radius = Radius::of(Thing::Tab, 6.);
/// A tab that is a part of the sheet.
pub const RADIUS_TAB_JOINED: Radius = Radius::of(Thing::Tab, 8.);
/// The toolbar.
pub const RADIUS_BAR: Radius = Radius::of(Thing::Bar, 10.);
/// A button in the toolbar.
pub const RADIUS_BAR_BUTTON: Radius = Radius::of(Thing::Bar, 6.);
/// A chip or a pill: its ends are half circles, but where corners are square or nearly so.
pub const RADIUS_PILL: Radius = Radius::of(Thing::Control, PILL);

/// Larger than half the height of anything that is a pill.
pub const PILL: f32 = 999.;
/// What a pill has where corners are only a little round.
const PILL_SLIGHT: f32 = 4.;

thread_local! {
    /// What sizes are worked out from: the UI thread's, which alone draws.
    static SIZES: Cell<Sizes> = const {
        Cell::new(Sizes {
            corners: [Corners::Soft; 6],
            density: Density::Regular,
            rows: Rows::Plain,
            heights: RowHeights::USUAL,
        })
    };
}

/// What the sizes of things are worked out from, as a style says it and the person has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sizes {
    /// How round the corners of each [`Thing`] are.
    corners: [Corners; 6],
    /// How much air rows have.
    density: Density,
    /// How the files' rows are set apart.
    rows: Rows,
    /// How much higher or lower than all that the person has some rows.
    heights: RowHeights,
}

impl Sizes {
    /// Those of `style`, with some rows higher or lower by `heights`.
    pub(super) fn of(style: &Style, heights: RowHeights) -> Self {
        Self {
            heights,
            ..Self::new(style.corners, style.round, style.density, style.rows)
        }
    }

    /// Corners as round as `corners` says, but for the things that `own` says more of, and rows with as much air as
    /// `density` says, the files' set apart as `rows` says.
    fn new(corners: Corners, own: Rounds, density: Density, rows: Rows) -> Self {
        // In [`Thing`]'s order.
        let own = [own.rows, own.tabs, own.controls, own.panels, own.sheet, own.bar];
        Self {
            corners: own.map(|own| own.unwrap_or(corners)),
            density,
            rows,
            heights: RowHeights::USUAL,
        }
    }

    /// Draws with these from here on. Gives the ones there were before.
    pub(super) fn put(self) -> Self {
        SIZES.replace(self)
    }
}

/// What a corner is of. The person can have each as round as they like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Thing {
    /// The highlight of a row or a tile.
    Row,
    /// A tab.
    Tab,
    /// A button, a field or a chip.
    Control,
    /// A menu, a dialog or a card.
    Panel,
    /// The sheet the files are on.
    Sheet,
    /// The toolbar.
    Bar,
}

/// How round the corners of the window are: as those of the sheet it holds.
#[must_use]
pub fn window_corners() -> Corners {
    SIZES.get().corners[Thing::Sheet as usize]
}

/// How high a row is as Glint has it, in rems. It turns into a height where it is used, by how much air the person has
/// rows have.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    usual: f32,
    of: Holds,
}

/// What is in a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Holds {
    /// A file, which can be on a card of its own.
    File,
    Tab,
    /// A place in the sidebar.
    Place,
}

impl Row {
    /// The row of a place in the sidebar, `usual` rems high. In the sidebar itself it is as high as its words ([`row_pad`]).
    #[must_use]
    pub const fn of_place(usual: f32) -> Self {
        Self {
            usual,
            of: Holds::Place,
        }
    }

    /// The row of a file, `usual` rems high, and higher by the gap to the next where each is on a card of its own.
    #[must_use]
    pub const fn of_file(usual: f32) -> Self {
        Self { usual, of: Holds::File }
    }

    /// The row of a tab, `usual` rems high.
    #[must_use]
    pub const fn of_tab(usual: f32) -> Self {
        Self { usual, of: Holds::Tab }
    }

    /// The height now.
    #[must_use]
    pub fn now(self) -> Rems {
        const GAP: f32 = 0.25;
        /// The lowest that a person can make one: a line of text has room in it.
        const LEAST: f32 = 1.375;
        let Sizes {
            density, rows, heights, ..
        } = SIZES.get();
        let gap = if self.of == Holds::File && rows == Rows::Cards {
            GAP
        } else {
            0.
        };
        let more = match self.of {
            Holds::File => heights.files,
            Holds::Tab => heights.tabs,
            Holds::Place => heights.places,
        };
        let usual = density.row(self.usual);
        rems((usual + more.rems()).max(usual.min(LEAST)) + gap)
    }

    /// The height now in pixels, where a rem is `rem`.
    #[must_use]
    pub fn to_pixels(self, rem: Pixels) -> Pixels {
        self.now().to_pixels(rem)
    }
}

impl From<Row> for Length {
    fn from(row: Row) -> Self {
        row.now().into()
    }
}

/// So many rows.
impl Mul<f32> for Row {
    type Output = Rems;

    fn mul(self, rows: f32) -> Rems {
        self.now() * rows
    }
}

/// The air above and under a place's row in the sidebar, which is as high as its words, where Glint's own is `usual`: with it
/// the row is as much higher or lower as one that has a height ([`Row`]).
#[must_use]
pub fn row_pad(usual: Rems) -> Rems {
    let Sizes { density, heights, .. } = SIZES.get();
    rems((density.row(usual.0 * 2.) + heights.places.rems()).max(0.) / 2.)
}

/// How round something is as Glint has it. It turns into pixels where it is used, by how round the person has corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radius {
    usual: f32,
    of: Thing,
}

impl Radius {
    /// That of a `thing` with corners `usual` pixels round.
    const fn of(thing: Thing, usual: f32) -> Self {
        Self { usual, of: thing }
    }

    /// The radius now.
    #[must_use]
    pub fn now(self) -> Pixels {
        let corners = SIZES.get().corners[self.of as usize];
        if self.usual < PILL {
            return px(self.usual * corners.times());
        }
        match corners {
            Corners::Square => px(0.),
            Corners::Slight => px(PILL_SLIGHT),
            Corners::Soft | Corners::Round | Corners::Full => px(self.usual),
        }
    }
}

impl From<Radius> for Pixels {
    fn from(radius: Radius) -> Self {
        radius.now()
    }
}

impl From<Radius> for AbsoluteLength {
    fn from(radius: Radius) -> Self {
        radius.now().into()
    }
}

impl From<Radius> for ButtonRounded {
    fn from(radius: Radius) -> Self {
        radius.now().into()
    }
}

/// The radius of what is `out` pixels outside something this round, so that the two run side by side. Round nothing, and
/// what is outside it has square corners too.
impl Add<Pixels> for Radius {
    type Output = Pixels;

    fn add(self, out: Pixels) -> Pixels {
        let radius = self.now();
        if radius > px(0.) { radius + out } else { radius }
    }
}

/// The radius of what is inside something this round, by so many pixels.
impl Sub<Pixels> for Radius {
    type Output = Pixels;

    fn sub(self, inside: Pixels) -> Pixels {
        (self.now() - inside).max(px(0.))
    }
}

impl Div<f32> for Radius {
    type Output = Self;

    fn div(self, by: f32) -> Self {
        Self::of(self.of, self.usual / by)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::store::Steps;

    /// Draws corners as round as `corners` says, but for those `own` says more of.
    fn put(corners: Corners, own: Rounds) -> Sizes {
        Sizes::new(corners, own, Density::Regular, Rows::Plain).put()
    }

    #[test]
    fn corners_are_as_round_as_was_chosen() {
        let all = |corners| {
            put(corners, Rounds::default());
            [RADIUS_SM.now(), RADIUS_XL.now(), RADIUS_PILL.now()].map(f32::from)
        };
        assert_eq!(all(Corners::Soft), [4., 12., 999.], "Glint's own");
        assert_eq!(all(Corners::Square), [0., 0., 0.]);
        assert_eq!(all(Corners::Slight), [2., 6., 4.]);
        assert_eq!(all(Corners::Full), [8., 24., 999.]);
        put(Corners::Square, Rounds::default());
        assert_eq!(RADIUS_LG + px(4.), px(0.), "nothing round is put round a square");
        assert_eq!(RADIUS_XL - px(1.), px(0.));
        // Square, but for round buttons and a toolbar that is a pill.
        let own = Rounds {
            controls: Some(Corners::Soft),
            bar: Some(Corners::Full),
            ..Rounds::default()
        };
        put(Corners::Square, own);
        let all = [RADIUS, RADIUS_PILL, RADIUS_BAR, RADIUS_ROW, RADIUS_SHEET, RADIUS_XL]
            .map(|radius| f32::from(radius.now()));
        assert_eq!(all, [6., 999., 20., 0., 0., 0.]);
        assert_eq!(window_corners(), Corners::Square);
        put(Corners::Soft, Rounds::default());
    }

    /// [#235](https://github.com/shadijhade/glint/issues/235)
    #[test]
    fn each_kind_of_row_is_as_high_as_the_person_has_it_and_never_too_low_for_its_words() {
        let heights = |files, places, tabs| RowHeights {
            files: Steps::new(files),
            places: Steps::new(places),
            tabs: Steps::new(tabs),
        };
        let now = |density, heights| {
            let style = Style {
                density,
                ..Style::default()
            };
            let before = Sizes::of(&style, heights).put();
            let now = (
                Row::of_file(2.).now().0,
                row_pad(rems(0.25)).0,
                Row::of_tab(1.875).now().0,
                Row::of_place(2.).now().0,
            );
            before.put();
            now
        };
        assert_eq!(now(Density::Regular, RowHeights::USUAL), (2., 0.25, 1.875, 2.));
        assert_eq!(now(Density::Regular, heights(4, 2, -2)), (2.5, 0.375, 1.625, 2.25));
        assert_eq!(now(Density::Roomy, heights(-1, 0, 16)), (2.25, 0.4375, 4.25, 2.375));
        assert_eq!(now(Density::Compact, heights(-4, -4, -4)), (1.375, 0., 1.375, 1.375));
    }

    #[test]
    fn sizes_that_are_put_on_give_the_ones_from_before() {
        let before = put(Corners::Full, Rounds::default());
        let roomy = Sizes::new(Corners::Square, Rounds::default(), Density::Roomy, Rows::Cards);
        let full = roomy.put();
        assert_eq!(
            (Row::of_tab(2.).now(), Row::of_file(2.).now()),
            (rems(2.375), rems(2.625))
        );
        assert_eq!(full.put(), roomy);
        assert_eq!((RADIUS.now(), Row::of_file(2.).now()), (px(12.), rems(2.)));
        before.put();
    }
}
