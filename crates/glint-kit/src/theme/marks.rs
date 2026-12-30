//! What marks an item that is selected, and the tab and the folder that are shown: one even fill, an outline or a line at
//! its edge, ticks at its corners, a light under it or the theme's own frame, as the person chose ([`Marks`]). Every list,
//! the sidebar and the tabs ask here, so that they agree.

use super::ground::Ground;
use super::region::Region;
use super::{Tokens, style, tokens, turn};
use crate::art::{self, Frame};
use glint_model::style::{Marks, Style};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Bounds, BoxShadow, Hsla, PathBuilder, Pixels, Window, canvas, div, point, px};

/// What marks something over its fill and its outline ([`Mark::trim`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trim {
    /// Ticks at its corners in this color, as a camera has them round what it looks at.
    Brackets(Hsla),
    /// A soft light of this color under it.
    Glow(Hsla),
    /// The frame that the theme has for it.
    Frame,
}

/// How something is marked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    /// What it is filled with. See-through where an outline does the marking.
    pub fill: Ground,
    /// The same with the pointer over it.
    pub over: Ground,
    /// Its outline. See-through where there is none.
    pub edge: Hsla,
    /// The line at its edge ([`crate::kit::edge_line`]), where that is what marks it.
    pub line: Option<Hsla>,
    /// What is written on it, where that is another color than elsewhere: it is on a whole color ([`Region::Mark`]).
    pub text: Option<Hsla>,
    /// What marks it over its fill and its outline, where something does: whoever shows it puts [`Self::trim`] on it.
    pub trim: Option<Trim>,
}

/// How long a tick at a corner is, of the shorter side of what it is at, and in pixels at the least and at the most.
const TICK: (f32, f32, f32) = (0.28, 5., 12.);
/// How wide the line of a tick is.
const TICK_LINE: f32 = 1.5;

/// Ticks in `color` at the corners of the box this is put in, which are `round`.
fn brackets(color: Hsla, round: Pixels) -> AnyElement {
    let paint = move |bounds: Bounds<Pixels>, (): (), window: &mut Window, _: &mut App| {
        let (wide, high) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        // The line lies within the box, and a corner is no rounder than the box allows.
        let inset = TICK_LINE / 2.;
        let round = f32::from(round).min(wide.min(high) / 2.).max(0.);
        let long = (wide.min(high) * TICK.0).clamp(TICK.1, TICK.2).max(round + 2.);
        if wide < 2. * TICK.1 || high < 2. * TICK.1 {
            return;
        }
        let (left, top) = (f32::from(bounds.left()) + inset, f32::from(bounds.top()) + inset);
        let (right, bottom) = (f32::from(bounds.right()) - inset, f32::from(bounds.bottom()) - inset);
        let at = |x: f32, y: f32| point(px(x), px(y));
        let mut ticks = PathBuilder::stroke(px(TICK_LINE));
        // From the end of one arm round the corner to the end of the other: `across` and `down` say which way is in.
        for (x, y, across, down) in [
            (left, top, 1., 1.),
            (right, top, -1., 1.),
            (right, bottom, -1., -1.),
            (left, bottom, 1., -1.),
        ] {
            ticks.move_to(at(x, y + down * long));
            ticks.line_to(at(x, y + down * round));
            ticks.curve_to(at(x + across * round, y), at(x, y));
            ticks.line_to(at(x + across * long, y));
        }
        if let Ok(ticks) = ticks.build() {
            window.paint_path(ticks, color);
        }
    };
    let layer = div().absolute().inset_0();
    layer.child(canvas(|_, _, _| (), paint).size_full()).into_any_element()
}

/// A soft light of `color` under the box this is put in, whose corners are `round`.
fn light(color: Hsla, round: Pixels) -> AnyElement {
    let shadow = |blur: f32, strength: f32| BoxShadow {
        color: color.opacity(strength),
        offset: point(px(0.), px(0.)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    };
    div()
        .absolute()
        .inset_0()
        .rounded(round)
        .shadow(vec![shadow(14., 0.34), shadow(4., 0.5)])
        .into_any_element()
}

impl Mark {
    /// What marks something as `marks` says, that has `fill`, and `over` under the pointer, where a fill alone marks it and
    /// `color` where a line does.
    fn new(marks: Marks, t: &Tokens, (fill, over): (Hsla, Hsla), color: Hsla) -> Self {
        // How much of its fill what has a line at its edge keeps.
        const UNDER_A_LINE: f32 = 0.55;
        let none = t.primary.opacity(0.);
        let plain = Self {
            fill: Ground::plain(fill),
            over: Ground::plain(over),
            edge: none,
            line: None,
            text: None,
            trim: None,
        };
        let outline = Self {
            fill: Ground::plain(none),
            over: Ground::plain(t.accent),
            edge: color,
            ..plain
        };
        match marks {
            Marks::Fill | Marks::Solid => plain,
            // The light is under the fill it has anyway.
            Marks::Glow => Self {
                trim: Some(Trim::Glow(color)),
                ..plain
            },
            // A frame is the theme's own, and where it has none an outline marks what would have it ([`Self::framed`]).
            Marks::Outline | Marks::Frame => outline,
            Marks::Brackets => Self {
                edge: none,
                trim: Some(Trim::Brackets(color)),
                ..outline
            },
            Marks::Line => Self {
                fill: Ground::plain(fill.opacity(UNDER_A_LINE)),
                line: Some(color),
                ..plain
            },
        }
    }

    /// This with the theme's own frame round it in the place of its outline, where `marks` is that and the theme has one.
    fn framed(self, marks: Marks, cx: &App) -> Self {
        if marks == Marks::Frame && art::has_frame(Frame::Selected, cx) {
            Self {
                edge: self.edge.opacity(0.),
                trim: Some(Trim::Frame),
                ..self
            }
        } else {
            self
        }
    }

    /// What marks something that is shown as `marks` says.
    fn of_shown(marks: Marks, cx: &App) -> Self {
        if marks == Marks::Solid {
            return Self::solid(cx);
        }
        let t = tokens(cx);
        Self::new(marks, t, (t.current, t.current), t.primary).framed(marks, cx)
    }

    /// What marks it over its fill and its outline, over all of the box this is put in, whose corners are `round`: the
    /// ticks, the light or the frame. `None` for a mark that is its fill, its outline or its line alone. It takes no room
    /// and lets the pointer through.
    #[must_use]
    pub fn trim(&self, round: Pixels, cx: &App) -> Option<AnyElement> {
        match self.trim? {
            Trim::Brackets(color) => Some(brackets(color, round)),
            Trim::Glow(color) => Some(light(color, round)),
            Trim::Frame => art::frame(Frame::Selected, cx),
        }
    }

    /// The mark that is the whole color.
    fn solid(cx: &App) -> Self {
        let t = turn::shown(cx).dress.of(Region::Mark);
        Self {
            fill: t.ground,
            over: t.ground.map(|color| color.blend(t.accent)),
            edge: t.primary.opacity(0.),
            line: None,
            text: Some(t.foreground),
            trim: None,
        }
    }
}

/// Whether what is selected and shown is marked with the whole color, so that what is on it is made in [`Region::Mark`].
pub fn marks_are_solid(cx: &App) -> bool {
    style(cx).marks == Marks::Solid
}

/// Whether a text field that has the keyboard is marked by a line at its foot, as in Windows 11, and not by its outline.
pub(super) fn foot_marks_fields(style: &Style) -> bool {
    style.marks == Marks::Line
}

/// The same in the window that is drawn.
pub fn fields_have_a_foot(cx: &App) -> bool {
    foot_marks_fields(style(cx))
}

/// How an item that is selected is marked: in the pane the keyboard is in, or `away`, in one that it isn't in.
pub fn selected_mark(away: bool, cx: &App) -> Mark {
    if !away && marks_are_solid(cx) {
        return Mark::solid(cx);
    }
    let t = tokens(cx);
    let (fills, color) = if away {
        (
            (t.selected_inactive, t.selected_inactive),
            t.muted_foreground.opacity(0.7),
        )
    } else {
        ((t.selected, t.selected_hover), t.primary)
    };
    let marks = style(cx).marks;
    Mark::new(marks, t, fills, color).framed(marks, cx)
}

/// Whether the tab that is shown is marked with the whole color, so that what is on it is made in [`Region::Mark`].
pub fn tabs_are_solid(cx: &App) -> bool {
    style(cx).mark_of_tabs() == Marks::Solid
}

/// Whether what marks the tab that is shown is one even fill, with no line and no whole color.
pub fn tabs_are_plain(cx: &App) -> bool {
    style(cx).mark_of_tabs() == Marks::Fill
}

/// How the tab that is shown is marked.
pub fn tab_mark(cx: &App) -> Mark {
    Mark::of_shown(style(cx).mark_of_tabs(), cx)
}

/// How the place that is shown is marked in the sidebar, and what else is one of a few that are always there.
pub fn here_mark(cx: &App) -> Mark {
    Mark::of_shown(style(cx).marks, cx)
}
