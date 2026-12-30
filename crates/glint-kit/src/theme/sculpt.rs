//! What a theme carves the window as: what its corners are cut as, and what the lines round its parts are drawn as.
//!
//! The shape that everything has is the window's own (`Window::set_corner_shape`), so nothing asks for it one by one: a
//! window is given it when it is made and each time the theme is another ([`shape_window`]). A thing that a theme cuts
//! otherwise says so itself ([`Sculpted::cut_as`]). A circle and a pill stay what they are under every shape.

use super::{GlintTheme, style};
use glint_model::style::{CornerShape as Cut, LineStyle, Style};
use gpui_kit::{AbsoluteLength, App, BorderStyle, CornerShape, Pixels, Styled, Window, px};
use std::cell::Cell;

thread_local! {
    /// The shape the windows that are open were given last.
    static GIVEN: Cell<CornerShape> = const { Cell::new(CornerShape::Round) };
}

/// A thing whose corners a theme can cut in a way of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cornered {
    /// The rows and tiles of files, and the rows of the sidebar.
    Rows,
    /// Tabs.
    Tabs,
    /// Buttons, fields and switches.
    Controls,
    /// The cards of the window, and menus and dialogs.
    Panels,
    /// The sheet the files are on.
    Sheet,
    /// The toolbar.
    Bar,
}

/// What the renderer cuts as `cut`.
const fn shape(cut: Cut) -> CornerShape {
    match cut {
        Cut::Round => CornerShape::Round,
        Cut::Squircle => CornerShape::Squircle,
        Cut::Chamfer => CornerShape::Chamfer,
        Cut::Notch => CornerShape::Notch,
        Cut::Step => CornerShape::Step,
    }
}

/// What the corners of `thing` are cut as in a window of `style`, or those of everything that has no way of its own.
fn shape_in(style: &Style, thing: Option<Cornered>) -> CornerShape {
    let own = thing.and_then(|thing| match thing {
        Cornered::Rows => style.shapes.rows,
        Cornered::Tabs => style.shapes.tabs,
        Cornered::Controls => style.shapes.controls,
        Cornered::Panels => style.shapes.panels,
        Cornered::Sheet => style.shapes.sheet,
        Cornered::Bar => style.shapes.bar,
    });
    shape(own.unwrap_or(style.shape))
}

/// What the corners of everything in a window are cut as, where a thing isn't cut in a way of its own. Round before
/// there is a theme.
#[must_use]
pub fn corner_shape(cx: &App) -> CornerShape {
    cx.try_global::<GlintTheme>()
        .map_or(CornerShape::Round, |theme| shape_in(&theme.worn, None))
}

/// What the corners of `thing` are cut as.
#[must_use]
pub fn corner_shape_of(thing: Cornered, cx: &App) -> CornerShape {
    shape_in(style(cx), Some(thing))
}

/// Has the corners of everything in `window` cut as the theme cuts them. For a window that is being made.
pub fn shape_window(window: &mut Window, cx: &App) {
    window.set_corner_shape(corner_shape(cx));
}

/// Has the corners of everything in the windows that are open cut as the theme cuts them now, where that is another
/// way than before. Once whatever goes on now is over: a window that is being drawn or told something can't be asked.
pub(super) fn shape_windows(cx: &mut App) {
    let shape = corner_shape(cx);
    if GIVEN.replace(shape) == shape {
        return;
    }
    cx.defer(move |cx| {
        for window in cx.windows() {
            // One that closed meanwhile has no corners left.
            window.update(cx, |_, window, _| window.set_corner_shape(shape)).ok();
        }
    });
}

/// What the lines round the window's parts are drawn as.
#[must_use]
pub fn line(cx: &App) -> BorderStyle {
    match style(cx).line_style {
        LineStyle::Solid => BorderStyle::Solid,
        LineStyle::Double => BorderStyle::Double,
        LineStyle::Dashed => BorderStyle::Dashed,
        LineStyle::Dotted => BorderStyle::Dotted,
        LineStyle::BevelRaised => BorderStyle::Raised,
        LineStyle::BevelSunken => BorderStyle::Sunken,
        LineStyle::Ridge => BorderStyle::Ridge,
        LineStyle::Glow => BorderStyle::Glow,
    }
}

/// How wide those lines are.
#[must_use]
pub fn line_width(cx: &App) -> Pixels {
    px(style(cx).line_width.px())
}

/// Something that is carved as the theme carves the window.
pub trait Sculpted: Styled + Sized {
    /// Cuts its corners as the theme cuts those of `thing`, where that is another way than everything is cut.
    #[must_use]
    fn cut_as(self, thing: Cornered, cx: &App) -> Self {
        let shape = corner_shape_of(thing, cx);
        if shape == corner_shape(cx) {
            self
        } else {
            self.corner_shape(shape)
        }
    }

    /// Draws the lines it has as the theme draws lines, and as wide as those are where they are wider than its own. It
    /// is asked for after the lines: a side without one stays without.
    #[must_use]
    fn ruled(mut self, cx: &App) -> Self {
        let wide = line_width(cx);
        let widths = &mut self.style().border_widths;
        for side in [&mut widths.top, &mut widths.right, &mut widths.bottom, &mut widths.left] {
            if let Some(AbsoluteLength::Pixels(own)) = side
                && *own > px(0.)
            {
                *own = (*own).max(wide);
            }
        }
        self.border_line(line(cx))
    }
}

impl<E: Styled> Sculpted for E {}

#[cfg(test)]
mod tests {
    use super::super::{Looks, apply, set_looks};
    use super::*;
    use crate::testing;
    use glint_model::store::Settings;
    use glint_model::style::{CornerShapes, LineWidth};
    use gpui_kit::prelude::*;
    use gpui_kit::{TestAppContext, div};

    fn wear(cx: &mut App, style: Style) {
        let settings = Settings {
            style,
            ..Settings::default()
        };
        set_looks(cx, Looks::from(&settings));
        apply(cx);
    }

    #[gpui_kit::test]
    fn a_window_is_cut_as_the_theme_says_and_a_thing_as_it_says_for_that(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let (mut window, _) = testing::open_window(cx, |_, cx| cx.new(|_| testing::Host));
        window.update(|window, cx| {
            assert_eq!(corner_shape(cx), CornerShape::Round);
            assert_eq!(window.corner_shape(), CornerShape::Round);
            assert_eq!((line(cx), line_width(cx)), (BorderStyle::Solid, px(1.)));
        });
        window.update(|_, cx| {
            let carved = Style {
                shape: Cut::Chamfer,
                shapes: CornerShapes {
                    tabs: Some(Cut::Notch),
                    ..CornerShapes::default()
                },
                line_style: LineStyle::Ridge,
                line_width: LineWidth::Thick,
                ..Style::default()
            };
            wear(cx, carved);
        });
        window.run_until_parked();
        window.update(|window, cx| {
            assert_eq!(
                window.corner_shape(),
                CornerShape::Chamfer,
                "the window that is open is cut anew"
            );
            assert_eq!(corner_shape_of(Cornered::Tabs, cx), CornerShape::Notch);
            assert_eq!(
                corner_shape_of(Cornered::Rows, cx),
                CornerShape::Chamfer,
                "as everything is"
            );
            assert_eq!((line(cx), line_width(cx)), (BorderStyle::Ridge, px(2.)));
            // A thing that is cut as everything is says nothing, and one with a line has the theme's.
            let mut row = div().cut_as(Cornered::Rows, cx);
            assert_eq!(row.style().corner_shape, None);
            let mut tab = div().border_b_1().cut_as(Cornered::Tabs, cx).ruled(cx);
            assert_eq!(tab.style().corner_shape, Some(CornerShape::Notch));
            assert_eq!(tab.style().border_style, Some(BorderStyle::Ridge));
            let widths = tab.style().border_widths.clone();
            assert_eq!(widths.bottom, Some(AbsoluteLength::Pixels(px(2.))));
            assert_eq!(widths.top, None, "a side without a line stays without");
        });
        // A window that is made now is cut so from the first.
        let (mut other, _) = testing::open_window(cx, |_, cx| cx.new(|_| testing::Host));
        other.update(|window, _| assert_eq!(window.corner_shape(), CornerShape::Chamfer));
        other.update(|_, cx| wear(cx, Style::default()));
        other.run_until_parked();
        window.update(|window, _| assert_eq!(window.corner_shape(), CornerShape::Round));
    }
}
