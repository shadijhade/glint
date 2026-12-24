//! Tabs that are a part of the card under them, as the tab of a paper folder is: the line round the card and its shadow
//! leave out what is under such a tab.

use crate::theme::glass::{Pane, is_glass};
use crate::theme::{self, Ground, Region};
use glint_model::style::SheetShape;
use gpui_kit::prelude::*;
use gpui_kit::{App, BorderStyle, Bounds, ContentMask, Corners, Edges, Hsla, Pixels, Window, canvas, point, px, quad};
use std::cell::RefCell;
use std::rc::Rc;

/// How thick the line round a card is.
const LINE: Pixels = px(1.);
/// How deep the line is left out: more than it is thick, as it is drawn on whole pixels of the screen.
const LEFT_OUT: Pixels = px(2.);

/// Where the tabs are that are a part of the card under them, as they were drawn last. Their row notes them before the card
/// is drawn, which is under it.
#[derive(Clone, Debug, Default)]
pub struct JoinedTabs(Rc<RefCell<Vec<Bounds<Pixels>>>>);

impl JoinedTabs {
    /// `tabs`, for whoever has drawn them without their row.
    #[must_use]
    pub fn of(tabs: impl IntoIterator<Item = Bounds<Pixels>>) -> Self {
        Self(Rc::new(RefCell::new(tabs.into_iter().collect())))
    }

    /// Forgets them all: their row is made anew.
    pub fn forget(&self) {
        self.0.borrow_mut().clear();
    }

    /// A layer over the tab it is put in, which notes where the tab is, as far as it is seen.
    #[must_use]
    pub fn noted(&self) -> impl IntoElement + use<> {
        let tabs = self.0.clone();
        canvas(
            move |tab, window, _| {
                let seen = tab.intersect(&window.content_mask().bounds);
                if seen.size.width > LINE * 2. {
                    tabs.borrow_mut().push(seen);
                }
            },
            |_, (), _, _| (),
        )
        .absolute()
        .inset_0()
    }

    /// The stretches from `left` to `right` that no tab is over. A tab's own sides stand on the line.
    fn beside(&self, left: Pixels, right: Pixels) -> Vec<(Pixels, Pixels)> {
        let mut tabs: Vec<(Pixels, Pixels)> = self
            .0
            .borrow()
            .iter()
            .map(|tab| (tab.left() + LINE, tab.right() - LINE))
            .collect();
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
    fn around(&self, card: Bounds<Pixels>, deep: Pixels) -> Vec<Bounds<Pixels>> {
        let below = card.top() + deep;
        let edge = self
            .beside(card.left(), card.right())
            .into_iter()
            .map(|(left, right)| Bounds::from_corners(point(left, card.top()), point(right, below)));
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
            move |card, (), window, _| {
                // A corner of it fades into what is inside: none of its own color, and not black.
                let line = quad(card, round, color.opacity(0.), widths, color, BorderStyle::default());
                // In a picture of a window the line is thicker than it is there: it is a pixel of the screen at least.
                let deep = LEFT_OUT.max(px(1.5 / window.scale_factor()));
                masked(tabs.around(card, deep), window, |window| {
                    window.paint_quad(line.clone());
                });
            },
        )
        .absolute()
        .inset_0()
    }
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
            let over = tabs.unwrap_or_default().beside(reach.left(), reach.right());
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

/// What a card is filled with, in the part of the window it is made in: that part's own fill, or else the sheet's.
pub fn part_fill(cx: &App) -> Ground {
    let region = Region::now();
    if region != Region::Sheet && theme::stands_apart(region, cx) {
        theme::tokens(cx).ground
    } else {
        Ground::plain(sheet_fill(cx))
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
    use gpui_kit::size;

    fn tab(left: f32, wide: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(left), px(10.)), size(px(wide), px(30.)))
    }

    #[test]
    fn a_cards_edge_is_open_between_the_sides_of_its_tab() {
        let of = |tabs: &[Bounds<Pixels>]| JoinedTabs::of(tabs.iter().copied());
        assert_eq!(of(&[]).beside(px(0.), px(100.)), [(px(0.), px(100.))]);
        assert_eq!(
            of(&[tab(20., 30.)]).beside(px(0.), px(100.)),
            [(px(0.), px(21.)), (px(49.), px(100.))]
        );
        // Two panes' tabs, in any order, and one that reaches past the card's end.
        assert_eq!(
            of(&[tab(60., 80.), tab(20., 30.)]).beside(px(0.), px(100.)),
            [(px(0.), px(21.)), (px(49.), px(61.))]
        );
        // A tab over another card leaves this one whole.
        assert_eq!(of(&[tab(120., 30.)]).beside(px(0.), px(100.)), [(px(0.), px(100.))]);
        assert_eq!(of(&[tab(-60., 30.)]).beside(px(0.), px(100.)), [(px(0.), px(100.))]);
    }

    #[test]
    fn only_the_edge_under_a_tab_is_left_out() {
        let card = Bounds::new(point(px(0.), px(40.)), size(px(100.), px(50.)));
        let parts = JoinedTabs::of([tab(20., 30.)]).around(card, LEFT_OUT);
        let has = |x: f32, y: f32| parts.iter().any(|part| part.contains(&point(px(x), px(y))));
        assert!(
            !has(30., 40.5) && has(30., 42.5),
            "open under the tab, and whole below its edge"
        );
        assert!(has(20.5, 40.5) && has(49.5, 40.5), "the tab's own sides stand on it");
        assert!(has(10., 40.5) && has(90., 40.5));
    }
}
