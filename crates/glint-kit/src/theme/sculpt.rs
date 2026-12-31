//! What a theme carves the window as: what its corners are cut as, and what the lines round its parts are drawn as.
//!
//! The shape that everything has is the window's own (`Window::set_corner_shape`), so nothing asks for it one by one: a
//! window is given it when it is made and each time the theme is another ([`shape_window`]). A thing that a theme cuts
//! otherwise says so itself ([`Sculpted::cut_as`]). A circle and a pill stay what they are under every shape.

use super::{GlintTheme, style};
use crate::art::Frame;
use glint_model::style::{
    CornerShape as Cut, CrumbStyle, LineStyle, MeterStyle, RailStyle, Style, TabShape, TreeGuides,
};
use gpui_kit::component::{Carved, PartFrame};
use gpui_kit::{AbsoluteLength, App, BorderStyle, CornerShape, FontFeatures, Pixels, Styled, Window, px};
use std::cell::Cell;
use std::rc::Rc;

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

/// What gpui-component's own buttons, fields and panels are carved as in a window of `style`, in the mode that is
/// `dark` or not: their corners where the theme cuts those another way than everything, and the frames it has for them.
/// Nothing of it for a theme that says none of that.
pub(super) fn carved(style: &Style, dark: bool) -> Carved {
    let all = shape_in(style, None);
    let other = |thing| Some(shape_in(style, Some(thing))).filter(|own| *own != all);
    let frame = |frame: Frame| -> Option<PartFrame> {
        style.drawings.in_mode(frame.name(), dark)?;
        Some(Rc::new(move |cx: &App| crate::art::frame(frame, cx)))
    };
    Carved {
        controls: other(Cornered::Controls),
        panels: other(Cornered::Panels),
        button: frame(Frame::Button),
        field: frame(Frame::Field),
        panel: frame(Frame::Panel),
    }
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

/// How far apart the cards of the window are, and how far from its edges.
#[must_use]
pub fn card_gap(cx: &App) -> Pixels {
    px(style(cx).card_gap.px())
}

/// How the sidebar stands in the window.
#[must_use]
pub fn rail_style(cx: &App) -> RailStyle {
    style(cx).rail
}

/// The lines that lead from a folder of the sidebar's tree to what is in it.
#[must_use]
pub fn tree_guides(cx: &App) -> TreeGuides {
    style(cx).guides
}

/// What tabs are shaped as.
#[must_use]
pub fn tab_shape(cx: &App) -> TabShape {
    style(cx).tab_shape
}

/// The features that set a head's letters as far apart as the theme has them, for a head that says `text`. `None` where
/// they stay as the font has them: where the theme asks for nothing else, and in writing whose letters are joined, which
/// is not to be pulled apart.
#[must_use]
pub fn head_tracking(text: &str, cx: &App) -> Option<FontFeatures> {
    let em = style(cx).head.tracking.em();
    (em != 0. && !text.chars().any(is_joined)).then(|| FontFeatures::tracking(em))
}

/// Whether `letter` is of a writing that joins its letters, or hangs them from one line.
const fn is_joined(letter: char) -> bool {
    matches!(
        letter,
        '\u{0600}'..='\u{08FF}' | '\u{0900}'..='\u{0DFF}' | '\u{1800}'..='\u{18AF}' | '\u{FB50}'..='\u{FDFF}'
            | '\u{FE70}'..='\u{FEFF}'
    )
}

/// How a bar is drawn that says how full something is, or how far along.
#[must_use]
pub fn meter_style(cx: &App) -> MeterStyle {
    style(cx).meter
}

/// What stands between the folders of the address.
#[must_use]
pub fn crumb_style(cx: &App) -> CrumbStyle {
    style(cx).crumbs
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
    use glint_model::style::{CornerShapes, Drawing, Drawings, HeadTracking, LineWidth};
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

    /// A style whose only drawing is a frame called `name`.
    fn framed(name: &str) -> Style {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect width="24" height="24"
            fill="none" stroke="#405060"/><rect id="slice" x="6" y="6" width="12" height="12"/></svg>"##;
        Style {
            drawings: Drawings::default().with(name, Some(Drawing::read(svg).expect("it reads"))),
            ..Style::default()
        }
    }

    #[test]
    fn buttons_fields_and_panels_are_carved_only_where_a_theme_says_so() {
        let plain = carved(&Style::default(), false);
        assert_eq!((plain.controls, plain.panels), (None, None));
        assert!(plain.button.is_none() && plain.field.is_none() && plain.panel.is_none());
        // What is cut as everything is says nothing of its own: the window cuts it.
        let cut = Style {
            shape: Cut::Chamfer,
            shapes: CornerShapes {
                controls: Some(Cut::Chamfer),
                panels: Some(Cut::Step),
                ..CornerShapes::default()
            },
            ..Style::default()
        };
        let cut = carved(&cut, false);
        assert_eq!((cut.controls, cut.panels), (None, Some(CornerShape::Step)));
        assert!(cut.button.is_none(), "a cut is no frame");
        // A frame is for the part it is named for, and one for the dark alone is none in the light.
        let button = carved(&framed("frame-button"), false);
        assert!(button.button.is_some() && button.field.is_none() && button.panel.is_none());
        let field = carved(&framed("frame-field-dark"), true);
        assert!(field.field.is_some() && field.button.is_none());
        assert!(carved(&framed("frame-field-dark"), false).field.is_none());
        assert!(carved(&framed("frame-panel"), true).panel.is_some());
        // A frame for a part of Glint's own is none for these.
        let sheet = carved(&framed("frame-sheet"), false);
        assert!(sheet.button.is_none() && sheet.field.is_none() && sheet.panel.is_none());
    }

    #[gpui_kit::test]
    fn a_heads_letters_stand_as_far_apart_as_the_theme_says_unless_they_are_joined(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        cx.update(|cx| {
            assert!(head_tracking("Pictures", cx).is_none(), "as the font has them");
            for &tracking in HeadTracking::ALL {
                let mut style = Style::default();
                style.head.tracking = tracking;
                wear(cx, style);
                let apart = head_tracking("Pictures", cx).map(|features| features.tracking_em());
                match apart {
                    Some(em) => assert!((em - tracking.em()).abs() < 0.0005, "{tracking:?}: {em}"),
                    None => assert_eq!(tracking, HeadTracking::Normal),
                }
                // Arabic and Devanagari are written in one stroke, which nothing is to pull apart.
                for joined in [
                    "\u{627}\u{644}\u{635}\u{648}\u{631}",
                    "Pictures \u{635}\u{648}\u{631}",
                    "\u{91a}\u{93f}\u{924}\u{94d}\u{930}",
                ] {
                    assert!(head_tracking(joined, cx).is_none(), "{tracking:?}: {joined}");
                }
            }
            wear(cx, Style::default());
        });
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
