//! The glass that parts of the window are made of ([`glint_model::style::Glass`]): it shows what is behind it, bent at its
//! edge, blurred and lit. What is behind it is what the window has painted there, so there has to be something to see: a
//! scene, a pattern, a light, or files that go by under the toolbar.
//!
//! A theme can say what its glass is made of ([`MaterialSpec`]), for all of it and for a part of the window alone: how
//! far it blurs and bends, what its edge is cut as, what its surface is, where its light comes from. What it makes of
//! black and of white behind it stays what its kind has, whatever a theme says: that is what text is read on.

use super::{Cornered, Ground, Grounded, Sculpted as _, Tokens, apply, elevation, style, tokens};
use glint_model::style::{
    BevelProfile, Depth, Finish, GlassKind, GlassOn, LightMode, MaterialSpec, Pane as Part, Style,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, BoxShadow, Corners, DispatchPhase, GlassFinish, GlassLight, GlassMaterial, GlassProfile, Hsla, MouseMoveEvent,
    Pixels, Styled, canvas, px, transparent_black,
};
use std::cell::Cell;

thread_local! {
    /// Whether Windows has its transparency effects on.
    static EFFECTS: Cell<bool> = const { Cell::new(true) };
}

/// Whether Windows has its transparency effects on. Tests don't ask it.
fn effects() -> bool {
    cfg!(any(test, feature = "test-support")) || glint_win::desktop::transparency_effects()
}

/// Whether Windows has its transparency effects on, and no contrast theme, as far as it was asked: what a theme has
/// for show alone (glass, a picture that is worked out, what is done to the window's picture) is there only then.
pub(crate) fn effects_are_on() -> bool {
    EFFECTS.get()
}

/// Says whether Windows has its transparency effects on, for a test: it is asked nothing there.
#[cfg(any(test, feature = "test-support"))]
pub fn set_effects(on: bool) {
    EFFECTS.set(on);
}

/// Asks Windows for the first time, before anything is drawn.
pub(super) fn init() {
    EFFECTS.set(effects());
}

/// Follows Windows' "Transparency effects" switch (Settings → Personalization → Colors): with it off, or with a contrast
/// theme on, what would be made of glass is filled as in a theme without any. Run when Windows' appearance changes and when
/// the window comes back to the front.
pub fn sync_with_windows(cx: &mut App) {
    let on = effects();
    if EFFECTS.replace(on) != on {
        apply(cx);
    }
}

/// What of the window something is, as far as glass goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    /// Something that floats over the window: a menu, a dialog, a notice.
    Floating,
    /// The toolbar.
    Bar,
    /// A field in the title bar.
    Field,
    /// A card of the window: the preview, and whatever else is beside the files.
    Panel,
    /// What the files are on.
    Sheet,
    /// The sidebar: a card of the window, which a theme can make of a material of its own.
    Sidebar,
    /// A row or a tile that is a card, on the sheet. It is of what is under it until a theme says what cards are made of.
    Card,
    /// The head over the files, on the sheet too, and of that until a theme says what heads are made of.
    Head,
}

impl Pane {
    /// Whether it is glass where `on` is chosen.
    const fn is_of(self, on: GlassOn) -> bool {
        match on {
            GlassOn::None => false,
            GlassOn::Floats => matches!(self, Self::Floating | Self::Bar),
            GlassOn::Panels => !matches!(self, Self::Sheet | Self::Card | Self::Head),
            GlassOn::All => true,
        }
    }

    /// Whether it is glass in a window of `style`.
    fn is_in(self, style: &Style) -> bool {
        let said = match self {
            Self::Card => style.materials.cards.is_some(),
            Self::Head => style.materials.head.is_some(),
            _ => true,
        };
        said && self.is_of(style.glass.on)
    }

    /// The part of the window whose material it has. The cards beside the files are of what all glass is of.
    const fn part(self) -> Option<Part> {
        Some(match self {
            Self::Floating => Part::Floating,
            Self::Bar => Part::Toolbar,
            Self::Field => Part::Fields,
            Self::Sheet => Part::Sheet,
            Self::Sidebar => Part::Sidebar,
            Self::Card => Part::Cards,
            Self::Head => Part::Head,
            Self::Panel => return None,
        })
    }
}

/// What a kind of glass makes of black and of white behind it, in the light and in the dark: text is to be read on it,
/// whatever is behind it.
#[derive(Clone, Copy)]
struct Range {
    light: (f32, f32),
    dark: (f32, f32),
}

impl Range {
    /// It in a mode that is `darkness` dark, from 0 to 1.
    fn at(self, darkness: f32) -> (f32, f32) {
        let between = |light: f32, dark: f32| light + (dark - light) * darkness;
        (between(self.light.0, self.dark.0), between(self.light.1, self.dark.1))
    }
}

/// Glass that is frosted a little: the bars and fields of rust-glass, and what the other kinds begin with.
const SOFT: GlassMaterial = GlassMaterial {
    refraction: px(17.),
    depth: px(13.),
    outer_refraction: px(3.),
    outer_depth: px(4.),
    dispersion: 0.10,
    blur: px(4.2),
    darkest: 0.,
    lightest: 1.,
    saturation: 1.95,
    rim: 0.75,
    rim_width: px(0.8),
    rim_base: 0.34,
    dark_edge: 0.22,
    spill: 0.18,
    glow: 0.16,
    shade: 0.05,
    shadow: 0.16,
    shadow_radius: px(16.),
    shadow_y: px(6.),
    shadow_tint: 0.35,
    tint: Hsla {
        h: 0.,
        s: 0.,
        l: 0.,
        a: 0.,
    },
    darkness: 0.,
    profile: GlassProfile::QuarterCircle,
    finish: GlassFinish::Smooth,
    caustic: 0.,
    light: GlassLight::Fixed,
};

/// Glass as clear as water.
const CLEAR: GlassMaterial = GlassMaterial {
    refraction: px(24.),
    depth: px(18.),
    outer_refraction: px(4.),
    outer_depth: px(4.),
    dispersion: 0.20,
    blur: px(1.2),
    saturation: 1.4,
    rim: 0.85,
    glow: 0.12,
    shade: 0.07,
    ..SOFT
};

/// Thick glass, with softer light.
const THICK: GlassMaterial = GlassMaterial {
    refraction: px(34.),
    depth: px(26.),
    outer_refraction: px(4.),
    outer_depth: px(5.),
    dispersion: 0.10,
    blur: px(11.),
    saturation: 2.0,
    spill: 0.26,
    glow: 0.10,
    ..SOFT
};

/// Glass without a curve: all it does is blur.
const ACRYLIC: GlassMaterial = GlassMaterial {
    refraction: px(0.),
    depth: px(1.),
    outer_refraction: px(0.),
    outer_depth: px(1.),
    dispersion: 0.,
    blur: px(24.),
    saturation: 1.4,
    rim: 0.10,
    rim_width: px(1.),
    rim_base: 1.,
    dark_edge: 0.30,
    spill: 0.,
    glow: 0.,
    shade: 0.,
    shadow_tint: 0.,
    ..SOFT
};

/// What `kind` is made of, and what it makes of what is behind it.
const fn made(kind: GlassKind) -> (GlassMaterial, Range) {
    match kind {
        GlassKind::Clear => (
            CLEAR,
            Range {
                light: (0.44, 1.0),
                dark: (0.03, 0.50),
            },
        ),
        GlassKind::Soft => (
            SOFT,
            Range {
                light: (0.60, 1.0),
                dark: (0.05, 0.40),
            },
        ),
        GlassKind::Thick => (
            THICK,
            Range {
                light: (0.72, 1.0),
                dark: (0.07, 0.36),
            },
        ),
        GlassKind::Acrylic => (
            ACRYLIC,
            Range {
                light: (0.80, 1.0),
                dark: (0.09, 0.30),
            },
        ),
    }
}

/// The shadow that a part throws: how opaque it is, how far it is blurred and how far down it falls.
const fn cast(pane: Pane) -> (f32, Pixels, Pixels) {
    match pane {
        Pane::Floating => (0.26, px(34.), px(14.)),
        Pane::Bar => (0.18, px(16.), px(6.)),
        Pane::Field | Pane::Card | Pane::Head => (0.08, px(7.), px(2.)),
        Pane::Panel | Pane::Sheet | Pane::Sidebar => (0.14, px(14.), px(4.)),
    }
}

/// `material` where a theme says what it is made of: what `spec` says, and the rest as its kind of glass has it.
fn made_of(material: GlassMaterial, spec: MaterialSpec) -> GlassMaterial {
    if spec.is_empty() {
        return material;
    }
    let profile = |cut| match cut {
        BevelProfile::QuarterCircle => GlassProfile::QuarterCircle,
        BevelProfile::Squircle => GlassProfile::Squircle,
        BevelProfile::ChamferFlat => GlassProfile::Chamfer,
        BevelProfile::DoubleRidge => GlassProfile::DoubleRidge,
        BevelProfile::ConcaveLens => GlassProfile::Hollow,
    };
    let finish = |surface| match surface {
        Finish::Smooth => GlassFinish::Smooth,
        Finish::FrostedCrystal => GlassFinish::Frosted,
        Finish::BrushedMetal => GlassFinish::Brushed,
        Finish::PaperFiber => GlassFinish::Paper,
        Finish::Linen => GlassFinish::Linen,
        Finish::Iridescent => GlassFinish::Iridescent,
    };
    let light = |from| match from {
        LightMode::Fixed => GlassLight::Fixed,
        LightMode::Pointer => GlassLight::Pointer,
    };
    GlassMaterial {
        blur: spec.blur.map_or(material.blur, |far| px(f32::from(far))),
        refraction: spec.refraction.map_or(material.refraction, |far| px(f32::from(far))),
        // An edge that is no pixel wide is none: the glass is flat then, and its cut is as narrow as can be.
        depth: spec
            .bevel_depth
            .map_or(material.depth, |wide| px(f32::from(wide.max(1)))),
        profile: spec.bevel_profile.map_or(material.profile, profile),
        dispersion: spec.dispersion_share().unwrap_or(material.dispersion),
        saturation: spec.saturation_times().unwrap_or(material.saturation),
        rim: spec.rim_times().map_or(material.rim, |times| material.rim * times),
        rim_width: spec.rim_px().map_or(material.rim_width, px),
        caustic: spec.caustic_share().unwrap_or(material.caustic),
        finish: spec.finish.map_or(material.finish, finish),
        light: spec.light_mode.map_or(material.light, light),
        ..material
    }
}

/// How much of its shadow glass throws, and how far that is blurred, where shadows are as `depth` says.
const fn deep(depth: Depth) -> (f32, f32) {
    match depth {
        Depth::None => (0., 1.),
        Depth::Soft | Depth::Hard => (1., 1.),
        Depth::Deep => (1.7, 1.6),
    }
}

/// How far what is behind a menu is blurred at the least.
const OVER_WORDS: Pixels = px(8.);

/// The glass that a part of the window is made of, if it is, `own` being the color it would be filled with.
pub fn glass(pane: Pane, own: Hsla, cx: &App) -> Option<GlassMaterial> {
    Some(lit(glass_in(style(cx), pane, own, tokens(cx))?, cx))
}

/// `glass` as it is lit: from where it always is, where nothing is to move.
pub(super) fn lit(glass: GlassMaterial, cx: &App) -> GlassMaterial {
    if cx.reduce_motion() {
        GlassMaterial {
            light: GlassLight::Fixed,
            ..glass
        }
    } else {
        glass
    }
}

/// Whether some glass of the window is lit from where the pointer is: it is lit anew only when it is drawn.
pub fn is_lit_from_pointer(cx: &App) -> bool {
    let style = style(cx);
    let from_pointer = |spec: &MaterialSpec| spec.light_mode == Some(LightMode::Pointer);
    let own = &style.materials;
    let parts = [
        own.sheet,
        own.sidebar,
        own.toolbar,
        own.floating,
        own.cards,
        own.fields,
        own.head,
    ];
    let said = from_pointer(&style.material) || parts.iter().flatten().any(from_pointer);
    said && EFFECTS.get() && style.glass.on != GlassOn::None && !cx.reduce_motion()
}

/// Has the window drawn again wherever the pointer goes, while some of its glass is lit from there
/// ([`is_lit_from_pointer`]). It is put into a window once, anywhere. `None` where no glass is: then nothing listens.
pub fn follows_pointer(cx: &App) -> Option<impl IntoElement + use<>> {
    let listen = |_, (): (), window: &mut gpui_kit::Window, _: &mut App| {
        window.on_mouse_event(|_: &MouseMoveEvent, phase, window, _| {
            if phase == DispatchPhase::Bubble {
                window.refresh();
            }
        });
    };
    is_lit_from_pointer(cx).then(|| canvas(|_, _, _| (), listen).absolute().size_0())
}

/// [`glass`] for a window in this `style` and with the colors `t`.
pub(super) fn glass_in(style: &Style, pane: Pane, own: Hsla, t: &Tokens) -> Option<GlassMaterial> {
    let glass = style.glass;
    if !pane.is_in(style) || !EFFECTS.get() {
        return None;
    }
    let darkness = t.darkness;
    // What a sheet and a field are filled with is little and is seen through: in the dark it is a breath of white. Glass is
    // tinted with the color that they have with it.
    let own = t.chrome.blend(own);
    let (material, range) = made(glass.kind);
    let spec = pane
        .part()
        .map_or(style.material, |part| style.materials.of(part, style.material));
    let material = made_of(material, spec);
    // What floats lies over words, which are not to be read through the ones on it.
    let blur = if pane == Pane::Floating {
        material.blur.max(OVER_WORDS)
    } else {
        material.blur
    };
    let (darkest, lightest) = range.at(darkness);
    let (shadow, shadow_radius, shadow_y) = cast(pane);
    let (strong, wide) = deep(style.depth);
    Some(GlassMaterial {
        blur,
        darkest,
        lightest,
        shadow: (shadow * strong * (1. + darkness)).min(0.8),
        shadow_radius: shadow_radius * wide,
        shadow_y: shadow_y * wide,
        tint: Hsla {
            a: glass.tint.share(),
            ..own
        },
        darkness,
        ..material
    })
}

/// Whether a part of the window is made of glass.
pub fn is_glass(pane: Pane, cx: &App) -> bool {
    EFFECTS.get() && pane.is_in(style(cx))
}

/// What the side of a dialog is filled with: `own`, or less of it on glass, which is to be seen there too.
pub fn side(own: Hsla, cx: &App) -> Hsla {
    /// How much of its color it has then.
    const ON_GLASS: f32 = 0.4;
    if is_glass(Pane::Floating, cx) {
        own.opacity(ON_GLASS)
    } else {
        own
    }
}

/// Something that is a part of the window: filled, or made of glass.
pub trait OnPane: Styled + Sized {
    /// Makes it of glass where `pane` is, else fills it with `fill`. Glass has a shadow and an edge of its own, so it is to
    /// be asked for after the line and the shadow that it has otherwise.
    #[must_use]
    fn pane(self, pane: Pane, fill: Ground, cx: &App) -> Self {
        match glass(pane, fill.middle(), cx) {
            Some(material) => self
                .bg(transparent_black())
                .border_color(transparent_black())
                .glass(material),
            None => self.bg(fill),
        }
    }
}

impl<E: Styled> OnPane for E {}

/// A part of the window that things are put in: filled, with all the colors of a fill that has many, or made of glass.
pub trait OnRichPane: OnPane + Grounded {
    /// [`OnPane::pane`], with the picture of a fill that has one, whose corners are `round`. It is asked for before
    /// anything is put in: the picture is under all of that.
    #[must_use]
    fn rich_pane(self, pane: Pane, fill: Ground, round: impl Into<Corners<Pixels>>, cx: &App) -> Self {
        if is_glass(pane, cx) {
            self.pane(pane, fill, cx)
        } else {
            self.ground(fill, round)
        }
    }
}

impl<E: OnPane + Grounded> OnRichPane for E {}

/// Something that floats over the window.
pub trait Floats: OnPane + ParentElement {
    /// What a menu has: a line round it, its colors and its shadow, or the glass it is made of. Its corners are its own,
    /// cut as the theme cuts panels, and the theme's frame for a panel is round it where it has one: that is its line then.
    #[must_use]
    fn floats(self, cx: &App) -> Self {
        let popover = Ground::plain(tokens(cx).popover);
        self.outlined(elevation::floating(cx), cx)
            .pane(Pane::Floating, popover, cx)
            .children(crate::art::frame(crate::art::Frame::Panel, cx))
    }

    /// [`Floats::floats`] for a thing in a clear window of its own, with [`elevation::floating_alone`]. It is never of glass:
    /// nothing of what is behind it is there to be seen through it.
    #[must_use]
    fn floats_alone(self, cx: &App) -> Self {
        self.outlined(elevation::floating_alone(cx), cx)
            .bg(tokens(cx).popover)
            .children(crate::art::frame(crate::art::Frame::Panel, cx))
    }

    /// The line of [`Floats::floats`], the color of its text, and `shadows`.
    #[must_use]
    fn outlined(self, shadows: Vec<BoxShadow>, cx: &App) -> Self {
        let t = tokens(cx);
        let line = if crate::art::has_frame(crate::art::Frame::Panel, cx) {
            t.stroke.opacity(0.)
        } else {
            t.stroke
        };
        self.border_1()
            .border_color(line)
            .ruled(cx)
            .cut_as(Cornered::Panels, cx)
            .text_color(t.popover_foreground)
            .shadow(shadows)
    }
}

impl<E: OnPane + ParentElement> Floats for E {}

#[cfg(test)]
mod tests {
    use super::super::{Tokens, as_color};
    use super::*;
    use glint_model::style::{Color, Glass};
    use glint_model::wallpaper::Percent;
    use gpui_kit::GlassFinish;
    use gpui_kit::Rgba;

    const PANES: [Pane; 5] = [Pane::Floating, Pane::Bar, Pane::Field, Pane::Panel, Pane::Sheet];

    fn style_with(on: GlassOn, kind: GlassKind, tint: u8) -> Style {
        Style {
            glass: Glass {
                on,
                kind,
                tint: Percent::new(tint),
            },
            ..Style::default()
        }
    }

    /// What `glass` makes of the color `behind` it, as its shader does (`glass.hlsl`), where it is flat and lit halfway.
    fn seen(glass: &GlassMaterial, behind: Color) -> Color {
        let rgb = behind.0.map(|part| f32::from(part) / 255.);
        let luma = rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722;
        let own = as_color(glass.tint).0.map(|part| f32::from(part) / 255.);
        let mut seen = [0_f32; 3];
        for ((seen, part), own) in seen.iter_mut().zip(rgb).zip(own) {
            let strong = (luma + (part - luma) * glass.saturation).max(0.);
            let face = strong * (glass.lightest - glass.darkest) + glass.darkest;
            let lit = face + (own * 0.99 + 0.025 - face) * glass.tint.a;
            *seen = lit.clamp(0., 1.);
        }
        let [r, g, b] = seen;
        as_color(Rgba { r, g, b, a: 1. }.into())
    }

    #[test]
    fn nothing_is_glass_until_it_is_chosen_and_each_choice_makes_more_of_it() {
        let made_of = |on: GlassOn| {
            let style = style_with(on, GlassKind::Soft, 30);
            PANES.map(|pane| glass_in(&style, pane, gpui_kit::white(), &Tokens::light()).is_some())
        };
        assert_eq!(GlassOn::default(), GlassOn::None);
        assert_eq!(made_of(GlassOn::None), [false; 5]);
        assert_eq!(made_of(GlassOn::Floats), [true, true, false, false, false]);
        assert_eq!(made_of(GlassOn::Panels), [true, true, true, true, false]);
        assert_eq!(made_of(GlassOn::All), [true; 5]);
    }

    #[test]
    fn text_is_read_on_every_kind_of_glass_whatever_is_behind_it() {
        let behind = (0..512_u16).map(|nth| {
            let part = |shift: u16| u8::try_from(((nth >> shift) & 7) * 36).unwrap_or(u8::MAX);
            Color([part(6), part(3), part(0)])
        });
        let behind: Vec<Color> = behind.collect();
        for &kind in GlassKind::ALL {
            // What is as clear as water is chosen for what is behind it.
            let least = if kind == GlassKind::Clear { 3.4 } else { 4.5 };
            for tint in [0, 30, 100] {
                let style = style_with(GlassOn::All, kind, tint);
                for t in [Tokens::light(), Tokens::dark()] {
                    for (pane, own) in [(Pane::Sheet, t.sheet), (Pane::Field, t.glass)] {
                        let glass = glass_in(&style, pane, own, &t).expect("glass");
                        for &behind in &behind {
                            let seen = seen(&glass, behind);
                            let reads = as_color(t.foreground).contrast(seen);
                            let (behind, seen, darkness) = (behind.hex(), seen.hex(), t.darkness);
                            assert!(
                                reads >= least,
                                "{kind:?} at {tint}, {darkness} dark, {pane:?}: {behind} is {seen}, {reads:.1}"
                            );
                        }
                    }
                }
            }
        }
    }

    /// Whatever a theme says its glass is made of, what is written on it is read.
    #[test]
    fn text_is_read_on_glass_of_any_material() {
        let behind = (0..512_u16).map(|nth| {
            let part = |shift: u16| u8::try_from(((nth >> shift) & 7) * 36).unwrap_or(u8::MAX);
            Color([part(6), part(3), part(0)])
        });
        let behind: Vec<Color> = behind.collect();
        let specs = [0, MaterialSpec::MOST_SATURATION].map(|saturation| MaterialSpec {
            blur: Some(0),
            refraction: Some(-MaterialSpec::MOST_REFRACTION),
            saturation: Some(saturation),
            rim_intensity: Some(MaterialSpec::MOST_RIM),
            finish: Some(Finish::Iridescent),
            ..MaterialSpec::default()
        });
        for spec in specs {
            for &kind in GlassKind::ALL {
                let least = if kind == GlassKind::Clear { 3.4 } else { 4.5 };
                let style = Style {
                    material: spec,
                    ..style_with(GlassOn::All, kind, 30)
                };
                for t in [Tokens::light(), Tokens::dark()] {
                    let glass = glass_in(&style, Pane::Sheet, t.sheet, &t).expect("glass");
                    for &behind in &behind {
                        let reads = as_color(t.foreground).contrast(seen(&glass, behind));
                        assert!(
                            reads >= least,
                            "{kind:?} with {spec:?}: {} reads {reads:.1}",
                            behind.hex()
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn glass_is_made_of_what_a_theme_says_for_the_part_and_else_for_all_of_it() {
        let all = MaterialSpec {
            blur: Some(30),
            finish: Some(Finish::Linen),
            ..MaterialSpec::default()
        };
        let toolbar = MaterialSpec {
            blur: Some(2),
            bevel_profile: Some(BevelProfile::DoubleRidge),
            light_mode: Some(LightMode::Pointer),
            ..MaterialSpec::default()
        };
        let mut style = style_with(GlassOn::All, GlassKind::Soft, 30);
        let usual = |pane| {
            glass_in(
                &style_with(GlassOn::All, GlassKind::Soft, 30),
                pane,
                gpui_kit::white(),
                &Tokens::light(),
            )
        };
        style.material = all;
        style.materials.toolbar = Some(toolbar);
        let made = |pane| glass_in(&style, pane, gpui_kit::white(), &Tokens::light()).expect("glass");
        let (sheet, bar) = (made(Pane::Sheet), made(Pane::Bar));
        assert_eq!((sheet.blur, sheet.finish), (px(30.), GlassFinish::Linen));
        assert_eq!(
            (bar.blur, bar.finish),
            (px(2.), GlassFinish::Linen),
            "its own, and the rest as all of it"
        );
        assert_eq!(
            (bar.profile, bar.light),
            (GlassProfile::DoubleRidge, GlassLight::Pointer)
        );
        assert_eq!(sheet.profile, GlassProfile::QuarterCircle);
        // What it makes of black and of white is what its kind has: text is read on that.
        let soft = usual(Pane::Sheet).expect("glass");
        assert_eq!((sheet.darkest, sheet.lightest), (soft.darkest, soft.lightest));
        // A menu is over words, however clear a theme wants it.
        style.materials.floating = Some(MaterialSpec {
            blur: Some(0),
            ..MaterialSpec::default()
        });
        let menu = glass_in(&style, Pane::Floating, gpui_kit::white(), &Tokens::light()).expect("glass");
        assert_eq!(menu.blur, OVER_WORDS);
        // A card and a head are of what is under them until a theme says what they are made of.
        assert!(usual(Pane::Card).is_none() && usual(Pane::Head).is_none() && usual(Pane::Sidebar).is_some());
        style.materials.cards = Some(toolbar);
        let style = style;
        assert!(glass_in(&style, Pane::Card, gpui_kit::white(), &Tokens::light()).is_some());
        assert!(glass_in(&style, Pane::Head, gpui_kit::white(), &Tokens::light()).is_none());
    }

    #[test]
    fn a_menu_is_never_so_clear_that_two_texts_are_read_at_once() {
        for &kind in GlassKind::ALL {
            let style = style_with(GlassOn::All, kind, 30);
            let blur = |pane| glass_in(&style, pane, gpui_kit::white(), &Tokens::light()).map(|glass| glass.blur);
            assert!(blur(Pane::Floating) >= Some(OVER_WORDS), "{kind:?}");
            assert!(blur(Pane::Floating) >= blur(Pane::Sheet), "{kind:?}");
        }
    }
}
