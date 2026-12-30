//! What marks an item that is selected, and the tab and the folder that are shown: one even fill, an outline or a line at
//! its edge, as the person chose ([`Marks`]). Every list, the sidebar and the tabs ask here, so that they agree.

use super::ground::Ground;
use super::region::Region;
use super::{Tokens, style, tokens, turn};
use glint_model::style::{Marks, Style};
use gpui_kit::{App, Hsla};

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
        };
        match marks {
            // A light under it is drawn by what shows it, over the fill it has anyway.
            Marks::Fill | Marks::Solid | Marks::Glow => plain,
            // The ticks and the frame are drawn by what shows it too: where that draws none, this outline marks it.
            Marks::Outline | Marks::Brackets | Marks::Frame => Self {
                fill: Ground::plain(none),
                over: Ground::plain(t.accent),
                edge: color,
                ..plain
            },
            Marks::Line => Self {
                fill: Ground::plain(fill.opacity(UNDER_A_LINE)),
                line: Some(color),
                ..plain
            },
        }
    }

    /// What marks something that is shown as `marks` says.
    fn of_shown(marks: Marks, cx: &App) -> Self {
        if marks == Marks::Solid {
            return Self::solid(cx);
        }
        let t = tokens(cx);
        Self::new(marks, t, (t.current, t.current), t.primary)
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
    Mark::new(style(cx).marks, t, fills, color)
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
