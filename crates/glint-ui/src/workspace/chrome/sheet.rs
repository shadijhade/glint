//! What the files are on, in each shape it can have: a part of the window, a card that lies on it, a card each for the files,
//! the sidebar and the preview, or nothing of its own. And the strip the toolbar can be, which ends where the sheet does.

use crate::art::FilesAt;
use crate::components::wallpaper;
pub(super) use crate::kit::joined::CARD_GAP;
use crate::kit::joined::{JoinedTabs, bar_fill, part_fill, round_card, sheet_fill, strip_fill};
use crate::kit::on_ground;
use crate::kit::prelude::*;
use crate::state;
use crate::theme::glass::{OnPane as _, Pane, is_glass};
use crate::theme::{self, Ground, Region};
use crate::workspace::Workspace;
use glint_model::style::{SheetShape, StickOn};

/// How much of its strength the window's pattern has under the files, where it is drawn again.
const PATTERN_UNDER_FILES: f32 = 0.55;
/// And the weather, which is to be read through.
const WEATHER_UNDER_FILES: f32 = 0.6;

/// Where the sheet is in the window, as far as its corners go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sheet {
    pub(super) shape: SheetShape,
    /// The rail is at its right.
    pub(super) rail_right: bool,
    /// The rows with the address are over it from one side of the window to the other, and it goes on from them.
    pub(super) under_rows: bool,
}

impl Sheet {
    /// How round what lies in a corner of the sheet is there, inside the line round it.
    fn corner() -> Pixels {
        theme::size::RADIUS_SHEET - LINE
    }

    /// How round what lies at the sheet's head is at its top corners, if it is in the `left` one and in the `right` one.
    pub(super) fn top_corners(self, left: bool, right: bool) -> Corners<Pixels> {
        let (has_left, has_right) = match self.shape {
            SheetShape::Joined if self.under_rows => (false, false),
            SheetShape::Joined => (!self.rail_right, self.rail_right),
            SheetShape::Card | SheetShape::Islands => (true, true),
            SheetShape::Open => (false, false),
        };
        let round = |there: bool| if there { Self::corner() } else { px(0.) };
        Corners {
            top_left: round(left && has_left),
            top_right: round(right && has_right),
            ..Corners::default()
        }
    }

    /// `strip`, which goes from one side of the sheet to the other at its head or at its foot, with the corners it has there.
    fn round<E: Styled>(self, strip: E, at_head: bool) -> E {
        let round = Self::corner();
        match (self.shape, at_head) {
            (SheetShape::Joined, true) if self.rail_right => strip.rounded_tr(round),
            (SheetShape::Joined, true) => strip.rounded_tl(round),
            (SheetShape::Card, true) => strip.rounded_t(round),
            (SheetShape::Card, false) => strip.rounded_b(round),
            (SheetShape::Joined, false) | (SheetShape::Islands | SheetShape::Open, _) => strip,
        }
    }

    /// `bar` as a strip at the sheet's head or foot, filled as what floats is in the part of the window it is made in.
    pub(super) fn strip<E: Styled>(self, bar: E, at_head: bool, cx: &App) -> E {
        let bar = bar.border_color(theme::tokens(cx).stroke);
        if self.shape == SheetShape::Islands {
            // One more island.
            let bar = if at_head { bar.mb(CARD_GAP) } else { bar.my(CARD_GAP) };
            return bar
                .border_1()
                .rounded(theme::size::RADIUS_SHEET)
                .shadow(theme::elevation::raised(cx))
                .pane(Pane::Bar, bar_fill(cx), cx);
        }
        let bar = bar.bg(strip_fill(cx));
        self.round(if at_head { bar.border_b_1() } else { bar.border_t_1() }, at_head)
    }

    /// The sheet with `content` on it. Joined, it is a step forward of the chrome and part of the window: it runs to the
    /// window's end and bottom edges, and where it meets the bar and the rail it has a hairline and one rounded corner. No
    /// shadow and no gap round it: it is the window's own floor, not a card lying on it. The line is open where one of
    /// `tabs` is, that are a part of the sheet. In the content the files are at `files`.
    pub(super) fn holding(self, content: impl IntoElement, tabs: Option<JoinedTabs>, files: &FilesAt, cx: &App) -> Div {
        // What is stuck under the files goes by where they are.
        let on_stickers = |content, round| {
            on_ground(
                crate::art::stickers_under_files(theme::stickers(cx), files, round, cx),
                content,
            )
        };
        let sheet = div()
            .id("content")
            .role(Role::Main)
            .test_support()
            .relative()
            .size_full()
            .overflow_hidden();
        let round = theme::size::RADIUS_SHEET.now();
        let (left, right) = match self.shape {
            SheetShape::Joined => (!self.rail_right, self.rail_right),
            SheetShape::Card | SheetShape::Islands => {
                let content = on_stickers(content, Corners::all(round));
                return laid(sheet, content, tabs, Pane::Sheet, None, cx);
            }
            SheetShape::Open => {
                // The window itself, which tabs stand on.
                let feet = tabs.as_ref().map(JoinedTabs::feet);
                let edge = tabs.map(|tabs| Outline {
                    widths: Edges {
                        top: LINE,
                        ..Edges::default()
                    },
                    round: Corners::default(),
                    tabs: Some(tabs),
                });
                let sheet = match edge {
                    Some(edge) => edge.round(sheet, [], cx),
                    None => sheet,
                };
                return div()
                    .relative()
                    .size_full()
                    .child(sheet.child(on_stickers(content, Corners::default())))
                    .children(feet);
            }
        };
        let glass = is_glass(Pane::Sheet, cx).then(|| joined_glass(left, cx));
        // A veil, so the window's light runs on under it unbroken.
        let sheet = if glass.is_some() {
            sheet
        } else {
            sheet.bg(sheet_fill(cx))
        };
        let (sheet, round) = if self.under_rows {
            (sheet, Corners::default())
        } else if left {
            (
                sheet.rounded_tl(round),
                Corners {
                    top_left: round,
                    ..Corners::default()
                },
            )
        } else {
            (
                sheet.rounded_tr(round),
                Corners {
                    top_right: round,
                    ..Corners::default()
                },
            )
        };
        let line = |there: bool| if there && glass.is_none() { LINE } else { px(0.) };
        let feet = tabs.as_ref().map(JoinedTabs::feet);
        let edge = Outline {
            widths: Edges {
                // The rows over it have a line at their foot.
                top: line(!self.under_rows),
                left: line(left),
                right: line(right),
                bottom: px(0.),
            },
            round,
            tabs,
        };
        // What is behind the window is seen through glass, so it isn't drawn on it again.
        let grounds = glass.is_none().then(|| grounds(round, cx));
        let grounds = grounds.into_iter().flatten();
        let content = on_stickers(content, round);
        div()
            .relative()
            .size_full()
            .children(glass)
            .child(edge.round(sheet, grounds, cx).child(content))
            .children(feet)
    }

    /// The rows over all of a window that has its tabs in the title bar, with `content` in them and filled with `fill`: a strip
    /// from one side of the window to the other, or a card where the files are on one. One of `tabs` is a part of them.
    pub(super) fn rows(self, content: impl IntoElement, fill: Ground, tabs: JoinedTabs, cx: &App) -> Div {
        let is_card = matches!(self.shape, SheetShape::Card | SheetShape::Islands);
        let (round, widths) = if is_card {
            (theme::size::RADIUS_SHEET.now(), Edges::all(LINE))
        } else {
            let widths = Edges {
                top: LINE,
                bottom: LINE,
                ..Edges::default()
            };
            (px(0.), widths)
        };
        let edge = Outline {
            widths,
            round: Corners::all(round),
            tabs: Some(tabs.clone()),
        };
        let feet = tabs.feet();
        // Nothing that is drawn on the window is drawn here again: the address is to be read.
        let blurred = (Region::now() == Region::Sheet).then(|| wallpaper::pane(cx)).flatten();
        let rows = div().relative().size_full().overflow_hidden().rounded(round).bg(fill);
        div()
            .relative()
            .size_full()
            .when(is_card, |card| card.child(round_card(round, Some(tabs), cx)))
            .child(edge.round(rows, blurred, cx).child(content))
            .child(feet)
    }
}

/// How far glass goes on past the sheet's end and foot, where it would have an edge of its own else, and how far beside it
/// its shadow is seen.
const PAST_THE_SHEET: Pixels = px(48.);

/// The glass that a sheet is made of which goes to the window's end and foot, with the rail at its `left` or at its right.
fn joined_glass(left: bool, cx: &App) -> Div {
    let glass = div().absolute().top(PAST_THE_SHEET).bottom(-PAST_THE_SHEET).pane(
        Pane::Sheet,
        Ground::plain(sheet_fill(cx)),
        cx,
    );
    // It is cut off at the end and the foot: a panel can stand beside the sheet there.
    let cut = div().absolute().top(-PAST_THE_SHEET).bottom_0().overflow_hidden();
    let round = theme::size::RADIUS_SHEET;
    if left {
        let glass = glass.left(PAST_THE_SHEET).right(-PAST_THE_SHEET).rounded_tl(round);
        cut.left(-PAST_THE_SHEET).right_0().child(glass)
    } else {
        let glass = glass.right(PAST_THE_SHEET).left(-PAST_THE_SHEET).rounded_tr(round);
        cut.right(-PAST_THE_SHEET).left_0().child(glass)
    }
}

/// How thick the line round a sheet is.
const LINE: Pixels = px(1.);

/// The line round a sheet.
struct Outline {
    widths: Edges<Pixels>,
    round: Corners<Pixels>,
    /// The tabs that are a part of the sheet: the line is open where they are.
    tabs: Option<JoinedTabs>,
}

impl Outline {
    /// `sheet` with this line round it and `grounds` under what is put in it next.
    fn round<E: Styled + ParentElement>(self, sheet: E, grounds: impl IntoIterator<Item = AnyElement>, cx: &App) -> E {
        let color = theme::tokens(cx).stroke;
        let Edges {
            top,
            right,
            bottom,
            left,
        } = self.widths;
        match self.tabs {
            None => sheet
                .border_t(top)
                .border_r(right)
                .border_b(bottom)
                .border_l(left)
                .border_color(color)
                .children(grounds),
            // The same room, and a line drawn there.
            Some(tabs) => sheet
                .pt(top)
                .pr(right)
                .pb(bottom)
                .pl(left)
                .children(grounds)
                .child(tabs.line(self.widths, self.round, color)),
        }
    }
}

/// `sheet` with `content` on it, as a card that lies on the window: this kind of `pane`, with what is `stuck` on it. In a part of
/// the window that has a color of its own it has that, and nothing of what is on the window.
fn laid<E>(
    sheet: E,
    content: impl IntoElement,
    tabs: Option<JoinedTabs>,
    pane: Pane,
    stuck: Option<AnyElement>,
    cx: &App,
) -> Div
where
    E: IntoElement + Styled + ParentElement,
{
    let round = theme::size::RADIUS_SHEET.now();
    let edge = Outline {
        widths: Edges::all(LINE),
        round: Corners::all(round),
        tabs: tabs.clone(),
    };
    let sheet = sheet.rounded(round);
    let part = Region::now();
    // What is behind the window is seen through glass, so it isn't drawn on it again.
    let plain = is_glass(pane, cx) || part != Region::Sheet && theme::stands_apart(part, cx);
    let grounds = (!plain).then(|| grounds(Corners::all(round), cx)).into_iter().flatten();
    let grounds = grounds.chain(stuck);
    let feet = tabs.as_ref().map(JoinedTabs::feet);
    div()
        .relative()
        .size_full()
        .when(!is_glass(pane, cx), |card| card.child(round_card(round, tabs, cx)))
        .child(
            edge.round(sheet, grounds, cx)
                .pane(pane, part_fill(cx), cx)
                .child(content),
        )
        .children(feet)
}

/// `content` on a card of its own, which `tabs` may be a part of, with what is stuck `on` it: the files', the sidebar's or
/// another.
pub(super) fn card(content: impl IntoElement, tabs: Option<JoinedTabs>, on: Option<StickOn>, cx: &App) -> Div {
    let pane = if on == Some(StickOn::Files) {
        Pane::Sheet
    } else {
        Pane::Panel
    };
    let stuck = on.and_then(|on| stuck(on, Corners::all(theme::size::RADIUS_SHEET.now()), cx));
    let card = div().relative().size_full().overflow_hidden();
    laid(card, content, tabs, pane, stuck, cx)
}

/// How much of what is on the window is on the sheet too, where `usual` is how much of it that is for a sheet as Glint's: as
/// much more or less as is seen through it.
fn through(usual: f32, cx: &App) -> f32 {
    (usual * theme::glow(cx).through.share() * 2.).min(1.)
}

/// What is on a sheet with corners as `round` as this under everything else: what blurs the wallpaper there, the pattern and
/// the weather.
fn grounds(round: Corners<Pixels>, cx: &App) -> impl Iterator<Item = AnyElement> + use<> {
    let ink = theme::texture_color(cx);
    let settled = theme::settled(cx);
    let share = through(PATTERN_UNDER_FILES, cx);
    let pattern = crate::art::pattern(theme::texture(cx), ink, settled, share, round, cx);
    let weather = crate::art::weather(theme::sky(cx), through(WEATHER_UNDER_FILES, cx), cx).map(|weather| {
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .rounded_tl(round.top_left)
            .rounded_tr(round.top_right)
            .rounded_bl(round.bottom_left)
            .rounded_br(round.bottom_right)
            .child(weather)
            .into_any_element()
    });
    let pattern = pattern.map(IntoElement::into_any_element);
    wallpaper::pane(cx).into_iter().chain(pattern).chain(weather)
}

/// What is stuck `on` a part of the window whose corners are `round`, under what is written there.
pub(super) fn stuck(on: StickOn, round: Corners<Pixels>, cx: &App) -> Option<AnyElement> {
    crate::art::stickers(theme::stickers(cx), on, round, cx)
}

impl Workspace {
    /// The sheet of this window. One that answers a dialog has its strip with the files, on one card.
    pub(super) fn sheet(&self, cx: &App) -> Sheet {
        let shape = match state::settings(cx).style.sheet {
            SheetShape::Islands if self.dialog.is_some() => SheetShape::Card,
            shape => shape,
        };
        Sheet {
            shape,
            rail_right: Self::rail_is_right(cx),
            under_rows: self.has_rows(cx),
        }
    }
}
