//! What the files are on, in each shape it can have: a part of the window, a card that lies on it, a card each for the files,
//! the sidebar and the preview, or nothing of its own. And the strip the toolbar can be, which ends where the sheet does.

use crate::art::{FilesAt, Frame};
use crate::components::wallpaper;
use crate::kit::joined::{JoinedTabs, bar_fill, part_fill, round_card, sheet_fill, sheet_ground, strip_fill};
use crate::kit::on_ground;
use crate::kit::prelude::*;
use crate::state;
use crate::theme::glass::{OnPane as _, Pane, is_glass};
use crate::theme::{self, Cornered, Ground, Region};
use crate::workspace::Workspace;
use glint_model::style::{RailStyle, SheetShape, StickOn};

/// `content` over what falls, rises or drifts under the files, which goes by nothing: where the theme has any.
fn over_specks(content: impl IntoElement, cx: &App) -> AnyElement {
    match crate::art::emitters(theme::emitters(cx), StickOn::Files, cx) {
        Some(specks) => div()
            .relative()
            .size_full()
            .child(specks)
            .child(content)
            .into_any_element(),
        None => content.into_any_element(),
    }
}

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
    /// The sidebar is on a card of its own beside it, whatever the files are on ([`RailStyle::Floating`]).
    pub(super) rail_floats: bool,
}

impl Sheet {
    /// Whether the sidebar is on a card of its own: beside the files' card, or because the theme has it float.
    pub(super) fn rail_is_card(self) -> bool {
        self.shape == SheetShape::Islands || self.rail_floats
    }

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

    /// How round a strip at the sheet's head or foot is at each of its corners.
    fn strip_corners(self, at_head: bool) -> Corners<Pixels> {
        let round = Self::corner();
        let none = Corners::default();
        match (self.shape, at_head) {
            (SheetShape::Islands, _) => Corners::all(theme::size::RADIUS_SHEET.now()),
            (SheetShape::Joined, true) if self.rail_right => Corners {
                top_right: round,
                ..none
            },
            (SheetShape::Joined, true) => Corners {
                top_left: round,
                ..none
            },
            (SheetShape::Card, true) => Corners {
                top_left: round,
                top_right: round,
                ..none
            },
            (SheetShape::Card, false) => Corners {
                bottom_left: round,
                bottom_right: round,
                ..none
            },
            (SheetShape::Joined, false) | (SheetShape::Open, _) => none,
        }
    }

    /// `bar` as a strip at the sheet's head or foot, filled as what floats is in the part of the window it is made in.
    /// What goes under and over what is in it is [`Self::strip_layers`].
    pub(super) fn strip<E: Styled>(self, bar: E, at_head: bool, cx: &App) -> E {
        // A theme's frame round the toolbar is its line.
        let line = if crate::art::has_frame(Frame::Bar, cx) {
            transparent_black()
        } else {
            theme::tokens(cx).stroke
        };
        let bar = bar.border_color(line).cut_as(Cornered::Bar, cx);
        if self.shape == SheetShape::Islands {
            // One more island.
            let gap = theme::card_gap(cx);
            let bar = if at_head { bar.mb(gap) } else { bar.my(gap) };
            return bar
                .border_1()
                .ruled(cx)
                .rounded(theme::size::RADIUS_SHEET)
                .shadow(theme::elevation::raised(cx))
                .pane(Pane::Bar, bar_fill(cx).under_picture(), cx);
        }
        let bar = bar.bg(strip_fill(cx).under_picture());
        let bar = if at_head { bar.border_b_1() } else { bar.border_t_1() };
        self.round(bar.ruled(cx), at_head)
    }

    /// What a strip has under everything that is in it, and what it has over that: all the colors of a fill that has
    /// many, and the theme's frame for a toolbar. Each has all of the strip, which is to be `relative` for them.
    pub(super) fn strip_layers(self, at_head: bool, cx: &App) -> (Option<AnyElement>, Option<AnyElement>) {
        let round = self.strip_corners(at_head);
        let fill = if self.shape == SheetShape::Islands {
            (!is_glass(Pane::Bar, cx)).then(|| bar_fill(cx))
        } else {
            Some(strip_fill(cx))
        };
        let under = fill.and_then(|fill| fill.picture(round));
        (
            under.map(IntoElement::into_any_element),
            crate::art::frame(Frame::Bar, cx),
        )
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
                over_specks(content, cx),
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
                    frame: None,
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
        let round = if self.under_rows {
            Corners::default()
        } else if left {
            Corners {
                top_left: round,
                ..Corners::default()
            }
        } else {
            Corners {
                top_right: round,
                ..Corners::default()
            }
        };
        let sheet = sheet
            .rounded_tl(round.top_left)
            .rounded_tr(round.top_right)
            .cut_as(Cornered::Sheet, cx);
        // A veil, so the window's light runs on under it unbroken.
        let sheet = if glass.is_some() {
            sheet
        } else {
            sheet.ground(sheet_ground(cx), round)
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
            frame: Some(Frame::Sheet),
        };
        // What is behind the window is seen through glass, so it isn't drawn on it again.
        let grounds = glass.is_none().then(|| grounds(round, cx));
        let grounds = grounds.into_iter().flatten();
        let content = within_frame(Frame::Sheet, on_stickers(content, round), cx);
        div()
            .relative()
            .size_full()
            .children(glass)
            .child(
                edge.round(sheet, grounds, cx)
                    .child(content)
                    .children(crate::art::frame(Frame::Sheet, cx)),
            )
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
            frame: None,
        };
        let feet = tabs.feet();
        // Nothing that is drawn on the window is drawn here again: the address is to be read.
        let blurred = (Region::now() == Region::Sheet).then(|| wallpaper::pane(cx)).flatten();
        let rows = div().relative().size_full().overflow_hidden().rounded(round);
        let rows = rows.cut_as(Cornered::Bar, cx).ground(fill, Corners::all(round));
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
    /// The frame a theme can have round this: where it has one, that is the line, and none is drawn.
    frame: Option<Frame>,
}

impl Outline {
    /// `sheet` with this line round it and `grounds` under what is put in it next.
    fn round<E: Styled + ParentElement>(self, sheet: E, grounds: impl IntoIterator<Item = AnyElement>, cx: &App) -> E {
        let color = theme::tokens(cx).stroke;
        let framed = self.frame.is_some_and(|frame| crate::art::has_frame(frame, cx));
        let color = if framed { color.opacity(0.) } else { color };
        let Edges {
            top,
            right,
            bottom,
            left,
        } = self.widths;
        match self.tabs {
            // Drawn as the theme draws lines.
            None => sheet
                .border_t(top)
                .border_r(right)
                .border_b(bottom)
                .border_l(left)
                .border_color(color)
                .ruled(cx)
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
    // The files' card is the sheet, and any other is a panel beside it.
    let (cut, frame) = if pane == Pane::Sheet {
        (Cornered::Sheet, Frame::Sheet)
    } else {
        (Cornered::Panels, Frame::Card)
    };
    let edge = Outline {
        widths: Edges::all(LINE),
        round: Corners::all(round),
        tabs: tabs.clone(),
        frame: Some(frame),
    };
    let sheet = sheet.rounded(round).cut_as(cut, cx);
    let part = Region::now();
    let glassy = is_glass(pane, cx);
    // What is behind the window is seen through glass, so it isn't drawn on it again.
    let plain = glassy || part != Region::Sheet && theme::stands_apart(part, cx);
    let grounds = (!plain).then(|| grounds(Corners::all(round), cx)).into_iter().flatten();
    // All the colors of a fill that has many are under everything else that is on the card.
    let fill = part_fill(cx);
    let picture = (!glassy).then(|| fill.picture(Corners::all(round))).flatten();
    let grounds = picture
        .map(IntoElement::into_any_element)
        .into_iter()
        .chain(grounds)
        .chain(stuck);
    let feet = tabs.as_ref().map(JoinedTabs::feet);
    div()
        .relative()
        .size_full()
        .when(!glassy, |card| card.child(round_card(round, tabs, cx)))
        .child(
            edge.round(sheet, grounds, cx)
                .pane(pane, fill.under_picture(), cx)
                .child(within_frame(frame, content, cx))
                .children(crate::art::frame(frame, cx)),
        )
        .children(feet)
}

/// `content`, as far in from the edges of what it is on as the theme's `frame` for that is wide there. As it is where
/// the theme has none.
fn within_frame(frame: Frame, content: impl IntoElement, cx: &App) -> AnyElement {
    let Some([start, top, end, foot]) = crate::art::frame_edges(frame, cx) else {
        return content.into_any_element();
    };
    let (left, right) = if crate::i18n::is_rtl() {
        (end, start)
    } else {
        (start, end)
    };
    div()
        .size_full()
        .pl(left)
        .pt(top)
        .pr(right)
        .pb(foot)
        .child(content)
        .into_any_element()
}

/// `content` on a card of its own, which `tabs` may be a part of, with what is stuck `on` it: the files', the sidebar's or
/// another.
pub(super) fn card(content: impl IntoElement, tabs: Option<JoinedTabs>, on: Option<StickOn>, cx: &App) -> Div {
    let pane = match on {
        Some(StickOn::Files) => Pane::Sheet,
        // Of the material a theme says the sidebar is made of, and of a panel's until one does.
        Some(StickOn::Sidebar) => Pane::Sidebar,
        _ => Pane::Panel,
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

/// What is stuck `on` a part of the window whose corners are `round`, under what is written there, and what falls, rises
/// or drifts over that.
pub(super) fn stuck(on: StickOn, round: Corners<Pixels>, cx: &App) -> Option<AnyElement> {
    let stuck = crate::art::stickers(theme::stickers(cx), on, round, cx);
    let Some(specks) = crate::art::emitters(theme::emitters(cx), on, cx) else {
        return stuck;
    };
    let both = div().absolute().inset_0().children(stuck).child(specks);
    Some(both.into_any_element())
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
            rail_floats: theme::rail_style(cx) == RailStyle::Floating,
        }
    }
}
