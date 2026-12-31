//! Tabs that are a part of the card under them, as the tab of a paper folder is: the line round the card and its shadow
//! leave out what is under such a tab, and the tab's own line bends into the card's at its foot.

use crate::theme::glass::{Pane, is_glass};
use crate::theme::{self, Ground, Region};
use glint_model::style::SheetShape;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, BorderStyle, Bounds, ContentMask, Corners, Edges, FocusHandle, Hsla, Pixels, Window, canvas, point, px, quad,
    size,
};
use std::cell::RefCell;
use std::rc::Rc;

/// How thick the line round a card is.
const LINE: Pixels = px(1.);
/// How deep the line is left out: more than it is thick, as it is drawn on whole pixels of the screen.
const LEFT_OUT: Pixels = px(2.);

/// How round a tab's foot is, to its corners.
const FOOT: f32 = 0.75;

/// How a tab looks that is a part of the card under it.
#[derive(Clone, Copy, Debug)]
pub struct TabLook {
    /// What it is filled with.
    pub fill: Hsla,
    /// What is over that.
    pub wash: Option<Hsla>,
    /// The line round it.
    pub line: Hsla,
}

/// What shows that the keyboard is on a tab that is a part of a card: the whole line of the tab, its feet among it, is in
/// this color then. A ring round the tab would end where the card begins.
#[derive(Clone, Debug)]
pub struct TabRing {
    /// The tab's.
    pub focus: FocusHandle,
    /// The ring's color.
    pub color: Hsla,
}

impl TabRing {
    /// The color of a tab's line now that is `line` else.
    fn over(&self, line: Hsla, window: &Window) -> Hsla {
        if self.focus.is_focused(window) && window.last_input_was_keyboard() {
            self.color
        } else {
            line
        }
    }
}

/// A tab that is a part of the card under it, as it was drawn last.
#[derive(Clone, Copy, Debug)]
struct JoinedTab {
    /// Where it is, as far as it is seen.
    seen: Bounds<Pixels>,
    /// Whether its left side is seen, and its right one. One that is scrolled out of its row has no foot.
    sides: [bool; 2],
    /// How far its line goes out at its foot.
    foot: Pixels,
    /// How it looks. One of which that isn't known has no foot.
    look: Option<TabLook>,
}

impl JoinedTab {
    /// From where to where the card's own line is open for it: a tab's sides stand on the line, and its feet end in it.
    fn opening(&self, grid: Grid) -> (Pixels, Pixels) {
        let (line, foot) = (grid.line(), grid.whole(self.foot));
        let out = |is_seen: bool| if is_seen && foot > line { foot } else { px(0.) };
        let [left, right] = self.sides.map(out);
        let own = |edge: Pixels| grid.whole(edge);
        (
            own(self.seen.left()) + line - left,
            own(self.seen.right()) - line + right,
        )
    }
}

/// Where the tabs are that are a part of the card under them, as they were drawn last. Their row notes them before the card
/// is drawn, which is under it.
#[derive(Clone, Debug, Default)]
pub struct JoinedTabs(Rc<RefCell<Vec<JoinedTab>>>);

/// How far a tab's line goes out at its foot, by how round tabs are now.
fn foot() -> Pixels {
    theme::size::RADIUS_TAB_JOINED.now() * FOOT
}

/// How far from the side of the card a tab that is a part of it stands at least: its foot ends where the card's corner does,
/// as no tab stands over a corner that is round.
#[must_use]
pub fn least_aside() -> Pixels {
    let (corner, foot) = (theme::size::RADIUS_SHEET.now(), foot().max(LINE) - LINE);
    let clear = if corner > px(0.) { px(4.) } else { px(0.) };
    corner + foot.max(clear)
}

impl JoinedTabs {
    /// The one at `place`, for whoever has drawn it without its row. It has feet where its `look` is known.
    #[must_use]
    pub fn of(place: Bounds<Pixels>, look: Option<TabLook>) -> Self {
        let tab = JoinedTab {
            seen: place,
            sides: [true; 2],
            foot: if look.is_some() { foot() } else { px(0.) },
            look,
        };
        Self(Rc::new(RefCell::new(vec![tab])))
    }

    /// Forgets them all: their row is made anew.
    pub fn forget(&self) {
        self.0.borrow_mut().clear();
    }

    /// A layer over the tab it is put in, which notes where the tab is, as far as it is seen, and how it looks. While the
    /// keyboard is on it, `ring` says so.
    #[must_use]
    pub fn noted(&self, look: TabLook, ring: TabRing) -> impl IntoElement + use<> {
        let (tabs, foot) = (self.0.clone(), foot());
        canvas(
            move |tab, window, _| {
                let seen = tab.intersect(&window.content_mask().bounds);
                if seen.size.width > LINE * 2. {
                    let line = ring.over(look.line, window);
                    tabs.borrow_mut().push(JoinedTab {
                        seen,
                        sides: seen_sides(tab, window),
                        foot,
                        look: Some(TabLook { line, ..look }),
                    });
                }
            },
            |_, (), _, _| (),
        )
        .absolute()
        .inset_0()
    }

    /// The stretches from `left` to `right` that are free of the tabs, each of which takes what `taken` says.
    fn beside(
        &self,
        left: Pixels,
        right: Pixels,
        taken: impl Fn(&JoinedTab) -> (Pixels, Pixels),
    ) -> Vec<(Pixels, Pixels)> {
        let mut tabs: Vec<(Pixels, Pixels)> = self.0.borrow().iter().map(taken).collect();
        tabs.sort_by_key(|tab| tab.0);
        let mut free = Vec::new();
        let mut from = left;
        for (start, end) in tabs {
            if start > from {
                free.push((from, start.min(right)));
            }
            from = from.max(end);
        }
        if from < right {
            free.push((from, right));
        }
        free
    }

    /// All of `card` but what of its top edge is under a tab, `deep` from its top.
    fn around(&self, card: Bounds<Pixels>, deep: Pixels, grid: Grid) -> Vec<Bounds<Pixels>> {
        let below = card.top() + deep;
        let edge = self
            .beside(card.left(), card.right(), |tab| tab.opening(grid))
            .into_iter()
            .map(|(left, right)| Bounds::from_corners(point(left + WITHIN, card.top()), point(right - WITHIN, below)));
        let rest = Bounds::from_corners(point(card.left(), below), card.bottom_right());
        edge.chain([rest]).collect()
    }

    /// The line round the card this is put in, as thick at each side as `widths` says and round at the corners as `round`
    /// says, open where a tab is.
    #[must_use]
    pub fn line(&self, widths: Edges<Pixels>, round: Corners<Pixels>, color: Hsla) -> impl IntoElement + use<> {
        let tabs = self.clone();
        canvas(
            |_, _, _| (),
            move |card, (), window, cx| {
                // A corner of it fades into what is inside: none of its own color, and not black. It is cut as the theme
                // cuts the sheet, and is the plain line that the tabs' own are, which it goes on into.
                let line = quad(card, round, color.opacity(0.), widths, color, BorderStyle::default())
                    .corner_shape(theme::corner_shape_of(theme::Cornered::Sheet, cx));
                // In a picture of a window the line is thicker than it is there: it is a pixel of the screen at least.
                let deep = LEFT_OUT.max(px(1.5 / window.scale_factor()));
                masked(tabs.around(card, deep, Grid::of(window)), window, |window| {
                    window.paint_quad(line.clone());
                });
            },
        )
        .absolute()
        .inset_0()
    }

    /// The feet of the tabs that stand on the card this is put over, where their line bends into the card's. They are over the
    /// line of the card and outside of it, so this is not for what is cut off at the card's edge. A tab over the gap between
    /// two cards stands on the one that is nearer to its middle.
    #[must_use]
    pub fn feet(&self) -> impl IntoElement + use<> {
        let tabs = self.clone();
        canvas(
            |_, _, _| (),
            move |card, (), window, cx| {
                let gap = theme::card_gap(cx);
                let reach = card.left() - gap / 2.0..card.right() + gap / 2.0;
                for tab in tabs.0.borrow().iter() {
                    let is_on_it =
                        (tab.seen.bottom() - card.top()).abs() < LEFT_OUT && reach.contains(&tab.seen.center().x);
                    if is_on_it {
                        for (side, _) in Side::BOTH.iter().zip(tab.sides).filter(|(_, is_seen)| *is_seen) {
                            tab.stand(*side, window);
                        }
                    }
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

/// A side of a tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

impl Side {
    const BOTH: [Self; 2] = [Self::Left, Self::Right];
}

/// Which sides of `tab` are seen where it is drawn, the left one first.
fn seen_sides(tab: Bounds<Pixels>, window: &Window) -> [bool; 2] {
    seen_in(tab, window.content_mask().bounds)
}

/// Which sides of `tab` are seen of what is in `room`. The last tab ends where its row does, and the two are sums of other
/// numbers: they differ by a little that is no part of a pixel.
fn seen_in(tab: Bounds<Pixels>, room: Bounds<Pixels>) -> [bool; 2] {
    [tab.left() >= room.left() - WITHIN, tab.right() <= room.right() + WITHIN]
}

/// A part of the window that ends between two pixels of the screen is taken to be as much smaller: a number that is only
/// nearly whole would take it one pixel on.
const WITHIN: Pixels = px(0.02);

/// Lengths as they are on the screen, whose pixels are whole, and rounded as the window does it.
#[derive(Clone, Copy)]
struct Grid {
    scale: f32,
}

impl Grid {
    fn of(window: &Window) -> Self {
        Self {
            scale: window.scale_factor(),
        }
    }

    fn pixels(self, length: Pixels) -> f32 {
        (f32::from(length) * self.scale - 0.5).ceil()
    }

    fn whole(self, length: Pixels) -> Pixels {
        px(self.pixels(length) / self.scale)
    }

    /// How thick a line is.
    fn line(self) -> Pixels {
        px(self.pixels(LINE).max(1.) / self.scale)
    }

    /// Where the foot of a tab begins that is `foot` high and ends at `bottom`, with the card's line under it.
    fn top_of_foot(self, bottom: Pixels, foot: Pixels) -> Pixels {
        self.whole(bottom) + self.line() - self.whole(foot).max(self.line())
    }
}

impl JoinedTab {
    /// Paints its foot at `side`: a quarter of a ring, that begins on the tab's side and ends in the card's line, and what is
    /// between it and the tab.
    fn stand(&self, side: Side, window: &mut Window) {
        let grid = Grid::of(window);
        let (line, foot) = (grid.line(), grid.whole(self.foot));
        let Some(look) = self.look.filter(|_| foot > line) else {
            return;
        };
        let (top, bottom) = (
            grid.top_of_foot(self.seen.bottom(), self.foot),
            grid.whole(self.seen.bottom()),
        );
        // Where the tab's side is, and the end of the line there; and where the foot ends.
        let (edge, inner, end) = match side {
            Side::Left => {
                let edge = grid.whole(self.seen.left());
                (edge, edge + line, edge + line - foot)
            }
            Side::Right => {
                let edge = grid.whole(self.seen.right());
                (edge, edge - line, edge - line + foot)
            }
        };
        let part = |to: Pixels, bottom: Pixels| {
            Bounds::from_corners(point(end.min(to), top), point(end.max(to), bottom)).dilate(-WITHIN)
        };
        let ring = |inside: Pixels, thick: Pixels, color: Hsla| {
            let radius = inside + thick;
            let place = Bounds::centered_at(point(end, top), size(radius * 2., radius * 2.));
            quad(place, radius, color.opacity(0.), thick, color, BorderStyle::default())
        };
        for color in [Some(look.fill), look.wash].into_iter().flatten() {
            masked(vec![part(edge, bottom)], window, |window| {
                window.paint_quad(ring(foot - line, foot, color));
            });
        }
        masked(vec![part(inner, bottom + line)], window, |window| {
            window.paint_quad(ring(foot - line, line, look.line));
        });
    }
}

/// The line round the tab this is put in, which is a part of the card under it and `round` at its top. It ends where the
/// tab's feet begin ([`JoinedTabs::feet`]). While the keyboard is on the tab, its `ring` says so.
#[must_use]
pub fn tab_line(round: Pixels, line: Hsla, ring: Option<TabRing>) -> impl IntoElement + Styled {
    let foot = foot();
    canvas(
        |_, _, _| (),
        move |tab, (), window, cx| {
            let line = ring.map_or(line, |ring| ring.over(line, window));
            let shape = theme::corner_shape_of(theme::Cornered::Tabs, cx);
            let corners = Corners {
                top_left: round,
                top_right: round,
                ..Corners::default()
            };
            let widths = Edges {
                bottom: px(0.),
                ..Edges::all(LINE)
            };
            let line = quad(tab, corners, line.opacity(0.), widths, line, BorderStyle::default()).corner_shape(shape);
            let top_of_foot = Grid::of(window).top_of_foot(tab.bottom(), foot);
            let above = Bounds::from_corners(tab.origin, point(tab.right(), top_of_foot - WITHIN));
            let top_of_foot = top_of_foot + WITHIN;
            let [left, right] = seen_sides(tab, window);
            let middle = tab.center().x;
            let beside = [
                (
                    left,
                    Bounds::from_corners(point(tab.left(), top_of_foot), point(middle, tab.bottom())),
                ),
                (
                    right,
                    Bounds::from_corners(point(middle, top_of_foot), tab.bottom_right()),
                ),
            ];
            let without_foot = beside.into_iter().filter(|(is_seen, _)| !is_seen).map(|(_, part)| part);
            masked([above].into_iter().chain(without_foot).collect(), window, |window| {
                window.paint_quad(line.clone());
            });
        },
    )
    .absolute()
}

/// Does `paint` once for each of `parts`, so that it is seen in them alone.
fn masked(parts: Vec<Bounds<Pixels>>, window: &mut Window, mut paint: impl FnMut(&mut Window)) {
    for bounds in parts {
        window.with_content_mask(Some(ContentMask { bounds }), &mut paint);
    }
}

/// The shadow of a card that is filled with a veil and has corners of `radius`: it is put before the card, in what holds
/// only the two. All of it would be seen through the veil and gray the card, so it is drawn round the card alone, and not
/// over the `tabs` that are a part of the card.
pub fn round_card(radius: Pixels, tabs: Option<JoinedTabs>, cx: &App) -> impl IntoElement + use<> {
    let shadows = theme::elevation::raised(cx);
    // A print's shadow is as sharp as the card, which covers it ([`theme::elevation::card_fill`]).
    let whole = theme::elevation::is_hard(cx);
    canvas(
        |_, _, _| (),
        move |card, (), window, _| {
            if whole {
                window.paint_drop_shadows(card, radius.into(), &shadows);
                return;
            }
            let far = shadows
                .iter()
                .map(|shadow| shadow.blur_radius * 2. + shadow.spread_radius.abs() + shadow.offset.y.abs())
                .fold(px(0.), Pixels::max);
            let reach = card.dilate(far);
            let own = |tab: &JoinedTab| (tab.seen.left() + LINE, tab.seen.right() - LINE);
            let over = tabs.unwrap_or_default().beside(reach.left(), reach.right(), own);
            let over = over
                .into_iter()
                .map(|(left, right)| Bounds::from_corners(point(left, reach.top()), point(right, card.top())));
            let others = [
                Bounds::from_corners(point(reach.left(), card.bottom()), reach.bottom_right()),
                Bounds::from_corners(point(reach.left(), card.top()), card.bottom_left()),
                Bounds::from_corners(card.top_right(), point(reach.right(), card.bottom())),
            ];
            masked(over.chain(others).collect(), window, |window| {
                window.paint_drop_shadows(card, radius.into(), &shadows);
            });
        },
    )
    .absolute()
    .inset_0()
}

/// What the sheet the files are on is filled with, and so the tab that is a part of it.
pub fn sheet_fill(cx: &App) -> Hsla {
    match theme::sheet(cx) {
        SheetShape::Card | SheetShape::Islands => theme::elevation::card_fill(cx),
        SheetShape::Joined | SheetShape::Open => theme::tokens(cx).sheet,
    }
}

/// [`sheet_fill`], with all the colors of a sheet that has more than one: for what draws the sheet as a whole. As
/// much of them is seen as of the one color.
pub fn sheet_ground(cx: &App) -> Ground {
    let (fill, own) = (sheet_fill(cx), Region::Sheet.within(|| theme::tokens(cx).ground));
    if own.is_plain() {
        Ground::plain(fill)
    } else {
        own.opacity(fill.a)
    }
}

/// What a card is filled with, in the part of the window it is made in: that part's own fill, or else the sheet's.
pub fn part_fill(cx: &App) -> Ground {
    let region = Region::now();
    if region != Region::Sheet && theme::stands_apart(region, cx) {
        theme::tokens(cx).ground
    } else {
        sheet_ground(cx)
    }
}

/// What the toolbar is filled with, in the part of the window it is made in: its own fill, or else that of what floats.
pub fn bar_fill(cx: &App) -> Ground {
    let t = theme::tokens(cx);
    if Region::now() == Region::Bar {
        t.ground
    } else {
        Ground::plain(t.popover)
    }
}

/// What the rows over all of a window are filled with that has its tabs in the title bar, and so the tab that is a part of
/// them: as a toolbar is that is a strip where they `have_strip`, else as the sheet.
pub fn rows_fill(have_strip: bool, cx: &App) -> Ground {
    match theme::sheet(cx) {
        SheetShape::Card | SheetShape::Islands => part_fill(cx),
        SheetShape::Joined | SheetShape::Open if have_strip => bar_fill(cx),
        SheetShape::Joined | SheetShape::Open => Ground::plain(sheet_fill(cx)),
    }
}

/// What a toolbar is filled with that is a strip of the sheet: [`bar_fill`], or less of it where the sheet is of glass, which
/// is seen there too.
pub fn strip_fill(cx: &App) -> Ground {
    /// How much of its color there is then.
    const ON_GLASS: f32 = 0.55;
    let fill = bar_fill(cx);
    if is_glass(Pane::Sheet, cx) {
        fill.opacity(ON_GLASS)
    } else {
        fill
    }
}

/// What the body of a preview is filled with: a card's color. Where the theme has something under it that is seen through it,
/// and it is the sheet's then, so that it is no box on it. Where there is no sheet it has none, as the files have none.
pub fn body_fill(cx: &App) -> Hsla {
    /// How much of the card's color there is then.
    const OVER: f32 = 0.5;
    let t = theme::tokens(cx);
    let card = t.card;
    if theme::sheet(cx) == SheetShape::Open {
        card.opacity(0.)
    } else if theme::has_something_under(cx) {
        theme::card_color(cx).map_or(t.background, |_| card).opacity(OVER)
    } else {
        card
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tabs, each `(from the left, wide)`, that are `foot` round at their feet.
    fn tabs(places: &[(f32, f32)], foot: f32) -> JoinedTabs {
        let tabs = places.iter().map(|&(left, wide)| JoinedTab {
            seen: Bounds::new(point(px(left), px(10.)), size(px(wide), px(30.))),
            sides: [true; 2],
            foot: px(foot),
            look: None,
        });
        JoinedTabs(Rc::new(RefCell::new(tabs.collect())))
    }

    /// A screen on which a pixel is one.
    const PLAIN: Grid = Grid { scale: 1. };

    fn free(tabs: &JoinedTabs) -> Vec<(Pixels, Pixels)> {
        tabs.beside(px(0.), px(100.), |tab| tab.opening(PLAIN))
    }

    #[test]
    fn a_cards_edge_is_open_between_the_sides_of_its_tab() {
        let of = |places: &[(f32, f32)]| free(&tabs(places, 0.));
        assert_eq!(of(&[]), [(px(0.), px(100.))]);
        assert_eq!(of(&[(20., 30.)]), [(px(0.), px(21.)), (px(49.), px(100.))]);
        // Two panes' tabs, in any order, and one that reaches past the card's end.
        assert_eq!(of(&[(60., 80.), (20., 30.)]), [(px(0.), px(21.)), (px(49.), px(61.))]);
        // A tab over another card leaves this one whole.
        assert_eq!(of(&[(120., 30.)]), [(px(0.), px(100.))]);
        assert_eq!(of(&[(-60., 30.)]), [(px(0.), px(100.))]);
    }

    #[test]
    fn a_tabs_feet_are_the_line_on_both_sides_of_it() {
        // They begin on the line that the tab's side is, and end six pixels from there.
        let round = tabs(&[(20., 30.)], 6.);
        assert_eq!(free(&round), [(px(0.), px(15.)), (px(55.), px(100.))]);
        // One that is scrolled out of its row at the left has no foot there.
        if let Some(tab) = round.0.borrow_mut().first_mut() {
            tab.sides = [false, true];
        }
        assert_eq!(free(&round), [(px(0.), px(21.)), (px(55.), px(100.))]);
    }

    #[test]
    fn the_last_tab_of_a_row_is_seen_to_its_end() {
        let of = |left: f32, right: f32| Bounds::from_corners(point(px(left), px(10.)), point(px(right), px(40.)));
        // At 150 % they are sums of thirds, which differ in their last digit.
        assert_eq!(
            seen_in(of(658.666_7, 858.666_7), of(258.666_7, 858.666_6)),
            [true, true]
        );
        assert_eq!(seen_in(of(658.7, 859.4), of(258.7, 858.7)), [true, false]);
        assert_eq!(seen_in(of(258., 400.), of(258.7, 858.7)), [false, true]);
    }

    #[test]
    fn a_foot_begins_on_a_whole_pixel_of_the_screen() {
        for (scale, bottom, foot, begins) in [
            (1., 40., 6., 35.),
            // Seven and a half pixels are seven.
            (1.25, 40.8, 6., 36.),
            (1.5, 40., 0., 40.),
            (2., 40., 6., 35.),
        ] {
            let at = Grid { scale }.top_of_foot(px(bottom), px(foot));
            assert!((f32::from(at) - begins).abs() < 0.001, "{at:?} at {scale}");
        }
    }

    #[test]
    fn only_the_edge_under_a_tab_is_left_out() {
        let card = Bounds::new(point(px(0.), px(40.)), size(px(100.), px(50.)));
        let parts = tabs(&[(20., 30.)], 0.).around(card, LEFT_OUT, PLAIN);
        let has = |x: f32, y: f32| parts.iter().any(|part| part.contains(&point(px(x), px(y))));
        assert!(
            !has(30., 40.5) && has(30., 42.5),
            "open under the tab, and whole below its edge"
        );
        assert!(has(20.5, 40.5) && has(49.5, 40.5), "the tab's own sides stand on it");
        assert!(has(10., 40.5) && has(90., 40.5));
    }
}
