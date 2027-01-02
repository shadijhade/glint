//! A theme that isn't on, to draw with: for a picture of the window in it, or a card that wears it.
//!
//! What is made, laid out and painted in an [`Outfit`] is as it would be with that theme on. [`super::tokens`], the kit's
//! own controls and all else that asks for the theme are answered with this one's, so a view that draws something in it is
//! written as any other. What floats over it (a menu, a tooltip) and what a press does has the theme that is on.

use super::region::Region;
use super::turn::{Colors, Shown};
use super::{
    Families, GlintTheme, Looks, dress_of, families, floating_glass, furnish, head_family, kit_themes, minute_seen,
    pixels_of, size,
};
use glint_model::store::{Backdrop, Settings, Theme as Mode};
use glint_model::style::Style;
use gpui_kit::component::Theme;
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, FontWeight, GlobalElementId, Globals, InspectorElementId, IntoElement,
    LayoutId, Pixels, Window,
};
use std::borrow::BorrowMut;
use std::cell::RefCell;
use std::rc::Rc;

/// A theme in one of its modes, ready to be drawn in.
pub struct Outfit {
    style: Style,
    dark: bool,
    /// How much heavier its text is than it is asked for.
    raise: u16,
    sizes: size::Sizes,
    /// What the theme is asked for in while this isn't worn, and the ones of the theme that is on while it is.
    globals: RefCell<Globals>,
}

impl Outfit {
    /// Glint as `settings` dress it, in the `dark` or in the light, with Windows' accent color where they ask for that.
    /// Without Windows' material and without a picture behind the window, which no theme has.
    #[must_use]
    pub fn new(settings: &Settings, dark: bool, cx: &mut App) -> Rc<Self> {
        let looks = Looks {
            theme: if dark { Mode::Dark } else { Mode::Light },
            backdrop: Backdrop::Solid,
            picture: None,
            ..Looks::from(settings)
        };
        // It is kept too: an outfit can be made while this one is worn.
        let windows_accent = cx
            .try_global::<GlintTheme>()
            .and_then(|theme| theme.windows_accent.clone());
        // As it is in this mode and at this time of day, in no place of a kind: a picture of it is of the theme itself.
        let minute = minute_seen(cx);
        let worn = super::worn(&looks.style, dark, minute, None);
        let dress = dress_of(&worn, looks.accent, dark, windows_accent.as_ref(), false);
        let colors = Colors::new(dress, None, false);
        let Families { text, code } = families(&looks, cx);
        let rem = pixels_of(looks.font_size);
        let sizes = size::Sizes::of(&worn, looks.row_heights);
        let mut globals = Globals::default();
        // The kit's theme reads how round corners are.
        let on = sizes.put();
        let glass = floating_glass(&worn, &colors.dress.sheet).map(|glass| super::glass::lit(glass, cx));
        let (theme, parts) = kit_themes(Theme::global(cx), &colors, |theme| {
            furnish(theme, &text, &code, rem);
            theme.glass = glass;
            theme.carved = super::sculpt::carved(&worn, dark);
            theme.field_foot = super::marks::foot_marks_fields(&worn);
        });
        on.put();
        theme.lend(parts, &mut globals);
        let style = super::worn(&settings.style, dark, minute, None);
        let raise = looks.text_weight.raise();
        globals.set(Shown::still(colors));
        globals.set(GlintTheme {
            rem,
            head_font: head_family(&looks, cx),
            number_font: super::number_family(&looks, cx),
            looks,
            worn,
            place: None,
            minute: minute.unwrap_or(super::NOON),
            tried: super::Tried {
                itself: minute.is_none(),
                ..super::Tried::default()
            },
            backdrop: None,
            windows_accent,
        });
        Rc::new(Self {
            style,
            dark,
            raise,
            sizes,
            globals: RefCell::new(globals),
        })
    }

    /// What the theme says in the mode it is drawn in, with the window's parts where it has them.
    #[must_use]
    pub const fn style(&self) -> &Style {
        &self.style
    }

    /// Whether it is the theme in the dark.
    #[must_use]
    pub const fn is_dark(&self) -> bool {
        self.dark
    }

    /// The weight to ask for so that text is as heavy as it is in this theme where it is asked for with `usual`. The theme
    /// that is on makes all text heavier too, whatever it is drawn in.
    #[must_use]
    pub fn weight(&self, usual: FontWeight, cx: &App) -> FontWeight {
        let own = usual.0 + f32::from(self.raise);
        let more = f32::from(cx.text_system().heavier());
        // Bold is the heaviest that text is made.
        let wanted = if usual.0 < FontWeight::BOLD.0 {
            own.min(FontWeight::BOLD.0)
        } else {
            return usual;
        };
        FontWeight((wanted - more).max(FontWeight::THIN.0))
    }

    /// Runs `f` with this theme on. For what draws only: nobody is told, and nothing of the theme may be changed.
    pub fn wear<C: BorrowMut<App>, R>(&self, cx: &mut C, f: impl FnOnce(&mut C) -> R) -> R {
        // What is drawn in it inside something that is drawn in it already.
        let Ok(mut globals) = self.globals.try_borrow_mut() else {
            return f(cx);
        };
        cx.borrow_mut().swap_globals(&mut globals);
        let sizes = self.sizes.put();
        let made = Region::Sheet.within(|| f(cx));
        sizes.put();
        cx.borrow_mut().swap_globals(&mut globals);
        made
    }
}

/// What `make` makes, in `outfit`: made, laid out and painted as if that theme were on.
pub fn wearing<C, E>(outfit: &Rc<Outfit>, cx: &mut C, make: impl FnOnce(&mut C) -> E) -> Wearing
where
    C: BorrowMut<App>,
    E: IntoElement,
{
    Wearing {
        child: outfit.wear(cx, |cx| make(cx).into_any_element()),
        outfit: outfit.clone(),
    }
}

/// An element in another theme than the one that is on. It takes up the room its child does and adds nothing to it.
pub struct Wearing {
    outfit: Rc<Outfit>,
    child: AnyElement,
}

impl IntoElement for Wearing {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Wearing {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.outfit.wear(cx, |cx| self.child.request_layout(window, cx)), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.outfit.wear(cx, |cx| self.child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.outfit.wear(cx, |cx| self.child.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use crate::theme::{self, Tokens, apply, set_looks, tokens};
    use glint_model::store::Accent;
    use glint_model::style::{AccentFrom, Color, Corners, Fill, HeadSize};
    use gpui_kit::component::ActiveTheme as _;
    use gpui_kit::{TestAppContext, px};

    /// Settings with a style whose dark is all the user's own.
    fn dressed() -> Settings {
        let mut settings = Settings::default();
        let style = &mut settings.style;
        style.dark.sheet = Color::parse("#102030").map(Fill::plain);
        style.dark.accent = Color::parse("#ffcc00").map(Fill::plain);
        style.dark.sidebar = Color::parse("#203040").map(Fill::plain);
        style.corners = Corners::Square;
        style.head.size = HeadSize::Poster;
        settings
    }

    #[gpui_kit::test]
    fn what_is_drawn_in_an_outfit_has_its_colors_and_nothing_else_does(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        cx.update(|cx| {
            set_looks(cx, Looks::from(&Settings::default()));
            apply(cx);
            let before = (tokens(cx).clone(), cx.theme().background, size::RADIUS.now());
            let outfit = Outfit::new(&dressed(), true, cx);
            let now = |cx: &App| (tokens(cx).clone(), cx.theme().background, size::RADIUS.now());
            assert_eq!(now(cx), before, "making one changes nothing");
            outfit.wear(cx, |cx| {
                let t = tokens(cx);
                assert!(t.dark && theme::is_dark(cx));
                assert_eq!(theme::as_color(t.background).hex(), "#102030");
                assert_eq!(theme::as_color(t.primary).hex(), "#ffcc00");
                assert_eq!((cx.theme().background, cx.theme().primary), (t.background, t.primary));
                assert_eq!(size::RADIUS.now(), px(0.));
                assert_eq!(theme::head(cx).size, HeadSize::Poster);
                Region::Rail.within(|| {
                    assert_eq!(theme::as_color(tokens(cx).chrome).hex(), "#203040");
                    assert_eq!(cx.theme().foreground, tokens(cx).foreground);
                });
                // Inside of itself it is on already.
                outfit.wear(cx, |cx| assert!(theme::is_dark(cx)));
                assert!(theme::is_dark(cx));
            });
            assert_eq!(now(cx), before, "and it is taken off again");
        });
    }

    #[gpui_kit::test]
    fn an_outfit_has_windows_accent_where_it_is_asked_for(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        cx.update(|cx| {
            let accent = |looks: &Settings, cx: &mut App| {
                let outfit = Outfit::new(looks, true, cx);
                outfit.wear(cx, |cx| theme::as_color(tokens(cx).primary).hex())
            };
            let asked = Settings {
                accent: Accent::Windows,
                ..Settings::default()
            };
            set_looks(cx, Looks::from(&asked));
            theme::set_windows_accent(
                cx,
                theme::WindowsAccent {
                    accent: [0, 120, 212],
                    light: [[40, 140, 220], [60, 160, 235], [100, 190, 245]],
                    dark: [[0, 100, 180], [0, 80, 150], [0, 60, 120]],
                },
            );
            assert_eq!(accent(&asked, cx), "#3ca0eb");
            let own = accent(&Settings::default(), cx);
            assert_ne!(own, "#3ca0eb");
            // A theme can ask for it as well, and then its own gives way to it.
            let mut theme = dressed();
            assert_eq!(accent(&theme, cx), "#ffcc00");
            theme.style.accent = AccentFrom::Windows;
            assert_eq!(accent(&theme, cx), "#3ca0eb");
            // One that is made in another knows the color too, whatever that one is of.
            let plain = Outfit::new(&Settings::default(), false, cx);
            plain.wear(cx, |cx| {
                assert_eq!(accent(&asked, cx), "#3ca0eb");
                assert_eq!(accent(&Settings::default(), cx), own);
            });
        });
    }

    #[gpui_kit::test]
    fn one_outfit_inside_another_leaves_the_outer_one_on(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        cx.update(|cx| {
            set_looks(cx, Looks::from(&Settings::default()));
            apply(cx);
            let (own, plain) = (
                Outfit::new(&dressed(), true, cx),
                Outfit::new(&Settings::default(), false, cx),
            );
            own.wear(cx, |cx| {
                let background = tokens(cx).background;
                plain.wear(cx, |cx| assert_eq!(tokens(cx), &Tokens::light()));
                assert_eq!(tokens(cx).background, background);
            });
        });
    }

    #[gpui_kit::test]
    fn text_is_asked_for_as_heavy_as_it_is_in_its_own_theme(cx: &mut TestAppContext) {
        use glint_model::store::TextWeight;
        let _guard = testing::lock();
        cx.update(testing::init);
        cx.update(|cx| {
            let outfit = |weight, cx: &mut App| {
                let settings = Settings {
                    text_weight: weight,
                    ..Settings::default()
                };
                Outfit::new(&settings, false, cx)
            };
            let (plain, heavy) = (outfit(TextWeight::Regular, cx), outfit(TextWeight::Semibold, cx));
            let asked = |outfit: &Outfit, usual, cx: &App| outfit.weight(usual, cx);
            cx.text_system().set_heavier(0);
            assert_eq!(asked(&plain, FontWeight::NORMAL, cx), FontWeight::NORMAL);
            assert_eq!(asked(&heavy, FontWeight::NORMAL, cx), FontWeight::SEMIBOLD);
            assert_eq!(asked(&heavy, FontWeight::SEMIBOLD, cx), FontWeight::BOLD);
            assert_eq!(asked(&heavy, FontWeight::BLACK, cx), FontWeight::BLACK);
            cx.text_system().set_heavier(200);
            assert_eq!(asked(&plain, FontWeight::NORMAL, cx), FontWeight(200.));
            assert_eq!(asked(&heavy, FontWeight::NORMAL, cx), FontWeight::NORMAL);
            cx.text_system().set_heavier(0);
        });
    }
}
