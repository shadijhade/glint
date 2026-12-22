//! Glint's look: its colors and sizes as typed tokens, light and dark, with Windows' accent color and Mica, mapped
//! onto gpui-component's `Theme` so every kit control wears them.
//!
//! Views read [`tokens`], never literals and never gpui-component's `Theme` directly. A hard-coded color or pixel
//! size in a view is a bug: add a token here instead. The window has three levels: chrome (darkest, lets Mica
//! through), the sheet ([`Tokens::sheet`]) that holds the files, and floating things ([`elevation`]). A picture
//! behind the window (the wallpaper) shows through the chrome as Mica does, and the sheet covers as much of it as
//! was chosen ([`Tokens::over_picture`]).
//! [`motion`] holds the durations and curves, and [`size`] the type scale and radii.
//!
//! [`apply`] recomputes everything. It runs at start, when the settings change, when Windows switches between light
//! and dark ([`on_appearance_changed`]), and when its accent color changes ([`read_windows_accent`]). The colors on
//! screen go to the new ones over a moment (`turn.rs`).

use crate::unheard::{Unheard, unheard};
use glint_model::store::{Accent, Backdrop, FontSize, Settings, TextWeight, Theme as ThemeSetting};
use glint_model::wallpaper::Percent;
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{
    Anchor, App, Global, Hsla, Pixels, SharedString, WindowAppearance, WindowBackgroundAppearance, hsla, px, rgb,
};

pub mod elevation;
pub mod motion;
pub mod size;
mod turn;

use turn::Colors;

/// Windows 11's UI font; Segoe UI before it.
const SANS: &str = "Segoe UI Variable Text";
const SANS_FALLBACK: &str = "Segoe UI";
const MONO: &str = "Cascadia Mono";
const MONO_FALLBACK: &str = "Consolas";

/// `hsl(h s% l%)`: hue in degrees, saturation and lightness in percent.
#[must_use]
pub fn hsl(h: f32, s: f32, l: f32) -> Hsla {
    hsla(h / 360., s / 100., l / 100., 1.)
}

/// `#rrggbb` given as `0xrrggbb`.
fn hex(value: u32) -> Hsla {
    rgb(value).into()
}

/// An sRGB color (0–255 channels) as a GPUI color.
fn from_rgb([r, g, b]: [u8; 3]) -> Hsla {
    gpui_kit::Rgba {
        r: f32::from(r) / 255.,
        g: f32::from(g) / 255.,
        b: f32::from(b) / 255.,
        a: 1.,
    }
    .into()
}

/// Glint's colors, by role.
#[derive(Clone, Debug, PartialEq)]
pub struct Tokens {
    /// Whether these are the dark set.
    pub dark: bool,
    /// How dark they are: 0 for the light set, 1 for the dark one, and between the two while one turns to the other. For
    /// what differs between them and is no color, such as how strong a shadow is ([`elevation`]).
    pub darkness: f32,
    /// The opaque fill of the content, for what must hide what is under it.
    pub background: Hsla,
    /// Text and icons on `background`, `chrome` and `sheet`.
    pub foreground: Hsla,
    /// Windows 11's gray chrome (title bar, toolbars) over the white content.
    pub chrome: Hsla,
    /// The sheet the files are on: a veil over the chrome that takes it a step toward `background`, thin enough
    /// that the window's light runs on under it unbroken (a fill that hid the light would cut it off at the
    /// sheet's edge). What must hide what is under it (a header rows scroll beneath, a menu) uses `background`
    /// or `popover`.
    pub sheet: Hsla,
    /// A pane of glass lying on the chrome, with the window's light behind it: the address field, This PC's
    /// cards.
    pub glass: Hsla,
    /// Where you are, in the rail: the fill of the tab shown and of its place. Gray and see-through, a step
    /// past the hover's, and all that marks them: no bar at the edge, no outline.
    pub current: Hsla,
    /// The fill of a panel set apart in a page, such as a preview's frame or the readme.
    pub card: Hsla,
    /// The raised part of a choice between options: white in the light, lighter than the card in the dark.
    pub raised: Hsla,
    /// The fill of menus, flyouts and other floating panels.
    pub popover: Hsla,
    /// Text on `popover`.
    pub popover_foreground: Hsla,
    /// The accent: Glint's pink, or Windows' accent color.
    pub primary: Hsla,
    /// Text and icons on `primary`, white or near-black as the accent's lightness needs.
    pub primary_foreground: Hsla,
    /// A quiet fill for tracks, bars and badges.
    pub muted: Hsla,
    /// Secondary text: captions, details and hints.
    pub muted_foreground: Hsla,
    /// Hover and highlight fill. See-through in both modes (white at 7% in the dark, near-black at 5.5% in the
    /// light), as Windows 11's are, so it shows on every surface.
    pub accent: Hsla,
    /// The fill of something held down: the hover fill, stronger.
    pub pressed: Hsla,
    /// The fill of what is selected (rows, tiles, places), in the pane the keyboard is in.
    pub selected: Hsla,
    /// The same with the pointer over it.
    pub selected_hover: Hsla,
    /// The same in a pane the keyboard isn't in.
    pub selected_inactive: Hsla,
    /// A hairline round raised and floating things (white at 8% in the dark, black at 8% in the light): it
    /// reads on any surface, where `border` is a fixed gray.
    pub stroke: Hsla,
    /// The glint: the logo's sparkle as a two-color sweep (pink to fuchsia, or Windows' accent and its darker
    /// shade), for what is loading and nothing else. What is selected or current is one even fill.
    pub glint_from: Hsla,
    /// The color the glint's sweep ends on.
    pub glint_to: Hsla,
    /// The color of errors and of actions that delete or can't be undone.
    pub destructive: Hsla,
    /// Text on `destructive`.
    pub destructive_foreground: Hsla,
    /// A fixed gray for dividers and the outlines of things that don't float.
    pub border: Hsla,
    /// The outline of text fields.
    pub input: Hsla,
    /// The focus ring round what the keyboard is on, in the accent.
    pub ring: Hsla,
    /// A text field's fill.
    pub field: Hsla,
    /// A text field's fill while it has the keyboard.
    pub field_focus: Hsla,
    /// Good news (emerald-600 / emerald-400 in dark): "Healthy".
    pub success: Hsla,
    /// Attention (amber-600 / amber-400 in dark): "Needs a look".
    pub warning: Hsla,
    /// Keywords, in a preview's syntax colors (GitHub's light and dark).
    pub tk_keyword: Hsla,
    /// String literals.
    pub tk_string: Hsla,
    /// Number literals.
    pub tk_number: Hsla,
    /// Function and method names.
    pub tk_function: Hsla,
    /// Markup tag names.
    pub tk_tag: Hsla,
    /// Markup attribute names.
    pub tk_attr: Hsla,
}

/// The ground of every other row in a striped list: half of what the pointer adds, so a row under the pointer still
/// stands out from its stripe.
#[must_use]
pub fn stripe(tokens: &Tokens) -> Hsla {
    tokens.accent.opacity(0.5)
}

impl Tokens {
    /// The light set.
    #[must_use]
    pub fn light() -> Self {
        let primary = hsl(333., 71., 51.);
        Self {
            dark: false,
            darkness: 0.,
            background: hsl(0., 0., 100.),
            foreground: hsl(240., 10., 10.),
            chrome: hsl(240., 6., 95.6),
            sheet: hsla(0., 0., 1., 0.58),
            glass: hsla(0., 0., 1., 0.62),
            current: hsla(240. / 360., 0.1, 0.1, 0.075),
            card: hsl(0., 0., 100.),
            raised: hsl(0., 0., 100.),
            popover: hsl(0., 0., 100.),
            popover_foreground: hsl(240., 10., 10.),
            // Pink-600 here, pink-500 in the dark: at least 4.5:1 as text and under white text.
            primary,
            primary_foreground: hsl(0., 0., 100.),
            muted: hsl(240., 6., 95.),
            muted_foreground: hsl(240., 4., 40.),
            accent: hsla(240. / 360., 0.1, 0.1, 0.055),
            pressed: hsla(240. / 360., 0.1, 0.1, 0.10),
            selected: primary.opacity(0.11),
            selected_hover: primary.opacity(0.16),
            selected_inactive: hsla(240. / 360., 0.1, 0.1, 0.07),
            stroke: hsla(240. / 360., 0.1, 0.1, 0.09),
            glint_from: hex(0x00f4_72b6),
            glint_to: hex(0x00c0_26d3),
            destructive: hsl(0., 72., 51.),
            destructive_foreground: hsl(0., 0., 100.),
            border: hsl(240., 6., 90.),
            input: hsl(240., 5., 82.),
            ring: primary,
            field: hsl(0., 0., 100.),
            field_focus: hsl(0., 0., 100.),
            success: hex(0x0005_9669),
            warning: hex(0x00d9_7706),
            tk_keyword: hex(0x00d7_3a49),
            tk_string: hex(0x0003_2f62),
            tk_number: hex(0x0000_5cc5),
            tk_function: hex(0x006f_42c1),
            tk_tag: hex(0x0022_863a),
            tk_attr: hex(0x00e3_6209),
        }
    }

    /// The dark set.
    #[must_use]
    pub fn dark() -> Self {
        let primary = hsl(330., 81., 60.);
        Self {
            dark: true,
            darkness: 1.,
            // Dark text on the accent, as Windows 11 has in the dark.
            primary,
            primary_foreground: hsl(240., 10., 6.),
            ring: primary,
            // Three depths: the chrome behind (7.5%), the sheet the files are on (11%), what floats (15%).
            background: hsl(240., 6., 11.),
            foreground: hsl(240., 9., 95.5),
            chrome: hsl(240., 7., 7.5),
            sheet: hsla(240. / 360., 0.2, 1., 0.034),
            glass: hsla(240. / 360., 0.2, 1., 0.085),
            current: hsla(240. / 360., 0.2, 1., 0.09),
            card: hsl(240., 6., 13.5),
            raised: hsl(240., 9., 95.5).opacity(0.16),
            popover: hsl(240., 6., 15.),
            popover_foreground: hsl(240., 9., 95.5),
            muted: hsl(240., 5., 16.5),
            muted_foreground: hsl(240., 5., 64.5),
            accent: hsla(240. / 360., 0.2, 1., 0.07),
            pressed: hsla(240. / 360., 0.2, 1., 0.11),
            selected: primary.opacity(0.17),
            selected_hover: primary.opacity(0.23),
            selected_inactive: hsla(240. / 360., 0.2, 1., 0.09),
            stroke: hsla(240. / 360., 0.2, 1., 0.08),
            glint_from: hex(0x00ff_8fd0),
            glint_to: hex(0x00d9_46ef),
            destructive: hsl(0., 72., 60.),
            destructive_foreground: hsl(240., 10., 6.),
            border: hsl(240., 5., 18.),
            input: hsl(240., 5., 26.),
            field: hsl(240., 6., 14.5),
            field_focus: hsl(240., 7., 8.5),
            success: hex(0x0034_d399),
            warning: hex(0x00fb_bf24),
            tk_keyword: hex(0x00ff_7b72),
            tk_string: hex(0x00a5_d6ff),
            tk_number: hex(0x0079_c0ff),
            tk_function: hex(0x00d2_a8ff),
            tk_tag: hex(0x007e_e787),
            tk_attr: hex(0x00ff_a657),
        }
    }

    /// The set for a mode, with Windows' accent color in place of Glint's pink when one is given.
    #[must_use]
    pub fn new(dark: bool, accent: Option<&WindowsAccent>) -> Self {
        let mut tokens = if dark { Self::dark() } else { Self::light() };
        if let Some(accent) = accent {
            // Windows 11 fills with its darker first shade in light mode and its lighter second one in dark.
            let fill = if dark { accent.light[1] } else { accent.dark[0] };
            tokens.primary = from_rgb(fill);
            tokens.ring = tokens.primary;
            tokens.primary_foreground = text_on(fill);
            // What is tinted with the accent follows it: the selection, and the glint (the accent to a shade
            // of itself, lighter in the dark and darker in the light).
            let (light_tint, dark_tint) = (tokens.selected.a, tokens.selected_hover.a);
            tokens.selected = tokens.primary.opacity(light_tint);
            tokens.selected_hover = tokens.primary.opacity(dark_tint);
            tokens.glint_from = from_rgb(if dark { accent.light[2] } else { accent.light[0] });
            tokens.glint_to = from_rgb(if dark { accent.accent } else { accent.dark[1] });
        }
        tokens
    }

    /// These over a picture behind the window, of which the sheet covers `cover` with the color of `background`. The
    /// veil that takes the chrome's own color a step toward it would leave a picture as it is under the files.
    #[must_use]
    pub fn over_picture(mut self, cover: Percent) -> Self {
        self.sheet = self.background.opacity(cover.share());
        self
    }
}

/// White or near-black text on a fill, whichever reads better: glint-model's WCAG choice.
fn text_on([r, g, b]: [u8; 3]) -> Hsla {
    let white = glint_model::color::text_on(&format!("#{r:02x}{g:02x}{b:02x}")).starts_with("0 0% 100%");
    if white { hsl(0., 0., 100.) } else { hsl(0., 0., 7.) }
}

/// Windows' accent color and its shades, as sRGB: the base, then lighter (1–3) and darker (1–3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowsAccent {
    /// The accent color itself.
    pub accent: [u8; 3],
    /// Its lighter shades, from the nearest (Windows' `AccentLight1`) to the lightest.
    pub light: [[u8; 3]; 3],
    /// Its darker shades, from the nearest (Windows' `AccentDark1`) to the darkest.
    pub dark: [[u8; 3]; 3],
}

/// Reads the accent color and its shades from `settings`.
///
/// # Errors
///
/// Any error from reading one of Windows' accent colors.
fn read_accent_from(settings: &windows::UI::ViewManagement::UISettings) -> windows::core::Result<WindowsAccent> {
    use windows::UI::ViewManagement::UIColorType;
    let color = |kind: UIColorType| settings.GetColorValue(kind).map(|c| [c.R, c.G, c.B]);
    Ok(WindowsAccent {
        accent: color(UIColorType::Accent)?,
        light: [
            color(UIColorType::AccentLight1)?,
            color(UIColorType::AccentLight2)?,
            color(UIColorType::AccentLight3)?,
        ],
        dark: [
            color(UIColorType::AccentDark1)?,
            color(UIColorType::AccentDark2)?,
            color(UIColorType::AccentDark3)?,
        ],
    })
}

/// Reads Windows' accent color (Settings → Personalization → Colors). Blocking and COM-initialising: call it
/// from a background thread, as [`init`] does.
///
/// # Errors
///
/// Any error from creating the UI settings or from reading one of its colors.
pub fn read_windows_accent() -> windows::core::Result<WindowsAccent> {
    use windows::UI::ViewManagement::UISettings;
    // WinRT on a thread of the pool: in the process's multithreaded apartment. A thread already in another
    // apartment stays in it; either way WinRT works.
    glint_win::com::mta();
    read_accent_from(&UISettings::new()?)
}

/// Windows telling of another accent color: the `UISettings` the handler is registered on, which tells only while it
/// lives, and the registration's token. The app keeps it, and dropping it ends the registration.
struct AccentWatch {
    settings: windows::UI::ViewManagement::UISettings,
    token: i64,
}

impl Global for AccentWatch {}

impl Drop for AccentWatch {
    fn drop(&mut self) {
        if let Err(e) = self.settings.RemoveColorValuesChanged(self.token) {
            glint_core::crash::note(format_args!("couldn't stop following Windows' accent color: {e}"));
        }
    }
}

/// Tells `changed` the Windows accent color now and whenever the user picks another one, from a thread that makes
/// one `UISettings`, sends the current color and registers for changes. The registration goes to `watching`, for
/// the app to keep.
fn watch_windows_accent(changed: async_channel::Sender<WindowsAccent>, watching: async_channel::Sender<AccentWatch>) {
    let started = glint_core::spawn_named("glint-accent", move || {
        use windows::Foundation::TypedEventHandler;
        use windows::UI::ViewManagement::UISettings;
        glint_win::com::mta();
        let settings = match UISettings::new() {
            Ok(settings) => settings,
            Err(e) => {
                glint_core::crash::note(format_args!("can't read Windows' accent color: {e}"));
                return;
            }
        };
        // The channels are the app's until it quits: a send fails only once no one is left to follow the color.
        match read_accent_from(&settings) {
            Ok(accent) => unheard(changed.try_send(accent), Unheard::Left),
            Err(e) => glint_core::crash::note(format_args!("can't read Windows' accent color: {e}")),
        }
        let registered = settings.ColorValuesChanged(
            &TypedEventHandler::<UISettings, windows::core::IInspectable>::new(move |sender, _| {
                let accent = sender.as_ref().map_or_else(read_windows_accent, |s| {
                    read_accent_from(s).or_else(|_| read_windows_accent())
                });
                match accent {
                    Ok(accent) => unheard(changed.try_send(accent), Unheard::Left),
                    Err(e) => glint_core::crash::note(format_args!("can't read Windows' new accent color: {e}")),
                }
                Ok(())
            }),
        );
        match registered {
            // An app already gone drops the watch with the message, which ends the registration.
            Ok(token) => unheard(watching.try_send(AccentWatch { settings, token }), Unheard::Left),
            Err(e) => glint_core::crash::note(format_args!("won't follow changes of Windows' accent color: {e}")),
        }
    });
    if let Err(e) = started {
        glint_core::crash::note(format_args!(
            "couldn't start the thread that reads Windows' accent color: {e}"
        ));
    }
}

/// The settings the theme reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Looks {
    /// Which palette to use: light, dark, or Windows' app mode.
    pub theme: ThemeSetting,
    /// Where the accent comes from: Glint's pink or Windows' accent color.
    pub accent: Accent,
    /// What is behind the content: Mica or an opaque fill.
    pub backdrop: Backdrop,
    /// How large text is drawn.
    pub font_size: FontSize,
    /// How heavy it is.
    pub text_weight: TextWeight,
    /// The family it is written in. Empty for Glint's own.
    pub font: SharedString,
    /// The family code is written in. Empty for Glint's own.
    pub code_font: SharedString,
    /// How much of the picture behind the window the panes cover. `None` while no picture is to show there.
    pub picture: Option<Percent>,
}

impl From<&Settings> for Looks {
    fn from(settings: &Settings) -> Self {
        Self {
            theme: settings.theme,
            accent: settings.accent,
            backdrop: settings.backdrop,
            font_size: settings.font_size,
            text_weight: settings.text_weight,
            font: settings.font.clone().into(),
            code_font: settings.code_font.clone().into(),
            picture: settings.wallpaper.cover(),
        }
    }
}

/// What the theme is now: the looks that were chosen, and the facts the colors are made from with them.
pub struct GlintTheme {
    looks: Looks,
    backdrop: Option<WindowBackgroundAppearance>,
    windows_accent: Option<WindowsAccent>,
    /// Pixels in a rem: the text-size setting (14, 16 or 18).
    rem: Pixels,
}

impl GlintTheme {
    /// The theme until [`apply`] first runs: `looks`, with no material.
    fn unapplied(looks: Looks) -> Self {
        Self {
            rem: pixels_of(looks.font_size),
            looks,
            backdrop: None,
            windows_accent: None,
        }
    }
}

impl Global for GlintTheme {}

/// Where notices stand in the windows of this process.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoticesAt {
    /// At the bottom end, clear of the status bar at the foot of the sheet.
    #[default]
    Foot,
    /// At the top end, under the title bar: in a window that has a strip of its own at its foot, as the one that
    /// stands in for a program's file dialog.
    Head,
}

impl Global for NoticesAt {}

/// Puts the notices of every window of this process at `at`, now and whenever the theme is applied again.
pub fn set_notices_at(cx: &mut App, at: NoticesAt) {
    cx.set_global(at);
    Theme::update(cx, |theme| place_notices(theme, at));
}

/// Where notices go in `theme`, how far from the window's edges, and which way they read.
fn place_notices(theme: &mut Theme, at: NoticesAt) {
    let rtl = crate::i18n::is_rtl();
    let settings = &mut theme.notification;
    settings.right_to_left = rtl;
    settings.placement = match at {
        NoticesAt::Foot if rtl => Anchor::BottomLeft,
        NoticesAt::Foot => Anchor::BottomRight,
        NoticesAt::Head if rtl => Anchor::TopLeft,
        NoticesAt::Head => Anchor::TopRight,
    };
    // Both, as one notice can ask for a place of its own. Clear of Glint's title bar, which is taller than the kit's,
    // and of the status bar, which says how a copy or a search went.
    settings.margins.top = px(64.);
    settings.margins.bottom = px(72.);
}

/// Stores the settings the theme reads, and returns whether they changed. [`apply`] shows them.
pub fn set_looks(cx: &mut App, looks: Looks) -> bool {
    let Some(theme) = cx.try_global::<GlintTheme>() else {
        cx.set_global(GlintTheme::unapplied(looks));
        turn::show(Colors::new(Tokens::light(), false, false), false, cx);
        return true;
    };
    if theme.looks == looks {
        return false;
    }
    cx.global_mut::<GlintTheme>().looks = looks;
    true
}

/// Glint's tokens now. Cheap: a global lookup.
pub fn tokens(cx: &App) -> &Tokens {
    &turn::shown(cx).tokens
}

/// The tokens the ones on screen end as: others than [`tokens`] only for the moment in which the theme turns. For what
/// is worked out from them once, at a cost, and not drawn from them in every frame.
pub fn settled(cx: &App) -> &Tokens {
    &turn::coming(cx).tokens
}

/// While the theme turns: the tokens it comes from, the ones it goes to, and how far it is, 0 to 1. For a picture made in
/// a color of theirs: the one in the color before goes as the one in the color after comes, and none is made for each
/// color between the two.
pub fn turning(cx: &App) -> Option<(&Tokens, &Tokens, f32)> {
    turn::turning(cx).map(|(from, to, come)| (&from.tokens, &to.tokens, come))
}

/// Pixels in a rem now (the text-size setting). Windows set it with `window.set_rem_size` so rem-based sizes
/// (the type scale, [`crate::kit::space`]) scale with the setting.
pub fn rem_size(cx: &App) -> Pixels {
    cx.try_global::<GlintTheme>().map_or(px(16.), |theme| theme.rem)
}

/// What decides how wide and how high a text is drawn: its size and weight, and the families.
#[derive(Clone, Debug, PartialEq)]
pub struct TextLook {
    rem: Pixels,
    weight: TextWeight,
    font: SharedString,
    code_font: SharedString,
}

/// How text is drawn now. What keeps a width or a height that it measured keeps this with it, and measures again once
/// it is another.
pub fn text_look(cx: &App) -> TextLook {
    let looks = cx.try_global::<GlintTheme>().map(|theme| &theme.looks);
    TextLook {
        rem: rem_size(cx),
        weight: looks.map_or_else(TextWeight::default, |looks| looks.text_weight),
        font: looks.map_or_else(SharedString::default, |looks| looks.font.clone()),
        code_font: looks.map_or_else(SharedString::default, |looks| looks.code_font.clone()),
    }
}

/// The material behind the window now: Mica Alt or Mica while the backdrop setting is on and Windows 11 can
/// draw it, else opaque.
pub fn window_background(cx: &App) -> WindowBackgroundAppearance {
    cx.try_global::<GlintTheme>()
        .and_then(|theme| theme.backdrop)
        .unwrap_or(WindowBackgroundAppearance::Opaque)
}

/// Whether the window's material shows through its chrome.
pub fn backdrop_on(cx: &App) -> bool {
    window_background(cx) != WindowBackgroundAppearance::Opaque
}

/// Whether a picture is to show behind the window: the wallpaper, which the window draws over its fill.
pub fn picture_behind(cx: &App) -> bool {
    cx.try_global::<GlintTheme>()
        .is_some_and(|theme| theme.looks.picture.is_some())
}

/// Whether something shows through the window's chrome, which then has no fill of its own: the window's material,
/// or a picture behind it.
pub fn chrome_clear(cx: &App) -> bool {
    backdrop_on(cx) || picture_behind(cx)
}

/// What the window itself is filled with, under everything: the chrome color, or over Mica a veil that takes the
/// material a step back in the dark (Mica's dark gray is as light as the sheet; veiled, the sheet stands off it)
/// and nothing in the light (Mica's light gray already sits under the white sheet).
pub fn window_fill(cx: &App) -> Hsla {
    turn::shown(cx).fill
}

/// The glint as a fill: [`Tokens::glint_from`] to [`Tokens::glint_to`], sweeping along the reading direction.
pub fn glint_fill(cx: &App) -> gpui_kit::Background {
    let t = tokens(cx);
    let (from, to) = if crate::i18n::is_rtl() {
        (t.glint_to, t.glint_from)
    } else {
        (t.glint_from, t.glint_to)
    };
    gpui_kit::linear_gradient(
        90.,
        gpui_kit::linear_color_stop(from, 0.),
        gpui_kit::linear_color_stop(to, 1.),
    )
}

/// The fill of what is selected where the keyboard is: the accent's tint, one even color from edge to edge,
/// a step stronger under the pointer.
pub fn selected_fill(cx: &App, hovered: bool) -> gpui_kit::Background {
    let t = tokens(cx);
    if hovered { t.selected_hover } else { t.selected }.into()
}

/// A label's own color (`0xRRGGBB`, the same in both themes), for its dot and its name's pill.
#[must_use]
pub fn label_tone(color: u32) -> Hsla {
    rgb(color).into()
}

/// How a label washes its row in the list and fills the pill under a tile's name: its own color, see-through, so
/// that the row's states (selected, under the pointer, dropped on) keep their one fill over it and a label never
/// reads as a state. The same in both themes.
#[must_use]
pub fn label_wash(color: u32) -> Hsla {
    let mut wash = label_tone(color);
    wash.a = 0.18;
    wash
}

/// What a match of the words in a find box is drawn on, under its text.
#[must_use]
pub fn match_tone(t: &Tokens) -> Hsla {
    Tailwind::Amber400.hsla().opacity(if t.dark { 0.30 } else { 0.55 })
}

/// [`match_tone`] for the match gone to, which stands out among the others. It covers theirs where it lies over it.
#[must_use]
pub fn found_tone(t: &Tokens) -> Hsla {
    t.card.blend(Tailwind::Orange500.hsla().opacity(0.6))
}

/// The colors of the compare marks, of the bars over a closed folder and a search that stopped early, and of the alerts
/// in a Markdown document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Items that differ between the panes, the bars over a closed folder and a search that stopped early, and
    /// warnings.
    Amber,
    /// Items in only one pane, and tips.
    Emerald,
    /// Items newer in one pane, and notes.
    Sky,
    /// What is important to know.
    Violet,
    /// What can do harm.
    Red,
}

impl Tone {
    /// Tailwind's shades 300, 400, 500 and 700 of it, sRGB.
    fn shades(self) -> [u32; 4] {
        match self {
            Tone::Amber => [0x00fc_d34d, 0x00fb_bf24, 0x00f5_9e0b, 0x00b4_5309],
            Tone::Emerald => [0x006e_e7b7, 0x0034_d399, 0x0010_b981, 0x0004_7857],
            Tone::Sky => [0x007d_d3fc, 0x0038_bdf8, 0x000e_a5e9, 0x0003_69a1],
            Tone::Violet => [0x00c4_b5fd, 0x00a7_8bfa, 0x008b_5cf6, 0x006d_28d9],
            Tone::Red => [0x00fc_a5a5, 0x00f8_7171, 0x00ef_4444, 0x00b9_1c1c],
        }
    }

    /// A tinted fill of it (`bg-amber-500/15`).
    #[must_use]
    pub fn tint(self, alpha: f32) -> Hsla {
        let [_, _, fill, _] = self.shades();
        Hsla::from(rgb(fill)).opacity(alpha)
    }

    /// Text on a tint, in a badge (`text-amber-700 dark:text-amber-300`).
    #[must_use]
    pub fn badge_text(self, dark: bool) -> Hsla {
        let [light, _, _, deep] = self.shades();
        rgb(if dark { light } else { deep }).into()
    }

    /// Text on a surface that isn't tinted: in a bar over the files, and the name of an alert
    /// (`text-amber-700 dark:text-amber-400`).
    #[must_use]
    pub fn bar_text(self, dark: bool) -> Hsla {
        let [_, light, _, deep] = self.shades();
        rgb(if dark { light } else { deep }).into()
    }
}

/// The material Windows can draw: Mica Alt (as File Explorer has) from Windows 11 22H2, Mica on the first
/// Windows 11, nothing before.
fn supported_material() -> Option<WindowBackgroundAppearance> {
    match glint_win::process::windows_build().ok()? {
        build if build >= 22523 => Some(WindowBackgroundAppearance::MicaAltBackdrop),
        build if build >= 22000 => Some(WindowBackgroundAppearance::MicaBackdrop),
        _ => None,
    }
}

fn pixels_of(size: FontSize) -> Pixels {
    // 14, 16, 18 or 20 px per rem.
    px(match size {
        FontSize::Small => 14.,
        FontSize::Medium => 16.,
        FontSize::Large => 18.,
        FontSize::ExtraLarge => 20.,
    })
}

/// Glint's own families: the one for everything but code, and the one for code. Each is the one wanted if it is
/// installed, else its fallback.
#[derive(Clone)]
pub struct Families {
    /// The one for everything but code.
    pub text: SharedString,
    /// The one for code, whose characters are all as wide.
    pub code: SharedString,
}

impl Global for Families {}

/// Glint's own families, looked up once (until [`init`] runs again).
pub fn own_families(cx: &mut App) -> Families {
    if let Some(known) = cx.try_global::<Families>() {
        return known.clone();
    }
    let first = |wanted: &'static str, fallback: &'static str, cx: &App| {
        if is_installed(wanted, cx) { wanted } else { fallback }
    };
    let own = Families {
        text: first(SANS, SANS_FALLBACK, cx).into(),
        code: first(MONO, MONO_FALLBACK, cx).into(),
    };
    cx.set_global(own.clone());
    own
}

/// Whether the family is installed. Asks DirectWrite for this one, not for every family there is.
pub fn is_installed(family: impl Into<SharedString>, cx: &App) -> bool {
    cx.text_system().has_font(&gpui_kit::font(family))
}

/// The families text is written in: the ones chosen, each while it is installed, else Glint's own.
fn families(looks: &Looks, cx: &mut App) -> Families {
    let own = own_families(cx);
    let chosen = |family: &SharedString, own| {
        if !family.is_empty() && is_installed(family.clone(), cx) {
            family.clone()
        } else {
            own
        }
    };
    Families {
        text: chosen(&looks.font, own.text),
        code: chosen(&looks.code_font, own.code),
    }
}

/// How many times [`apply`] has run in this app (tests check that a change the theme doesn't read leaves it).
#[cfg(any(test, feature = "test-support"))]
struct Applied(usize);

#[cfg(any(test, feature = "test-support"))]
impl Global for Applied {}

/// How many times [`apply`] has run in this app.
#[cfg(any(test, feature = "test-support"))]
pub fn times_applied(cx: &App) -> usize {
    cx.try_global::<Applied>().map_or(0, |applied| applied.0)
}

/// Start-up step 2: builds the theme, then reads Windows' accent color (off the UI thread) and watches for
/// changes to it and to light/dark. Needs `gpui_kit::init` and [`set_looks`] to have run.
pub fn init(cx: &mut App) {
    motion::init(cx);
    sync_scrollbars_with_windows(cx);
    if cx.has_global::<Families>() {
        cx.remove_global::<Families>();
    }
    apply(cx);
    // Windows' accent: read now and again whenever Windows says it changed, from one UISettings activation, whose
    // registration the app keeps.
    let (on_change, changes) = async_channel::unbounded::<WindowsAccent>();
    let (watching, watch) = async_channel::bounded::<AccentWatch>(1);
    watch_windows_accent(on_change, watching);
    cx.spawn(async move |cx| {
        if let Ok(watch) = watch.recv().await {
            cx.update(|cx| cx.set_global(watch));
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        while let Ok(accent) = changes.recv().await {
            cx.update(|cx| set_windows_accent(cx, accent));
        }
    })
    .detach();
}

/// Glint's colors in the `dark` or in the light, with the accent that is chosen: for a picture of the mode it isn't in.
pub fn tokens_in(dark: bool, cx: &App) -> Tokens {
    let theme = cx.global::<GlintTheme>();
    let accent = theme.windows_accent.as_ref();
    Tokens::new(dark, accent.filter(|_| theme.looks.accent == Accent::Windows))
}

/// The accent Glint has with [`Accent::Glint`], in the mode it is in.
pub fn glint_accent(cx: &App) -> Hsla {
    Tokens::new(tokens(cx).dark, None).primary
}

/// The accent Glint has with [`Accent::Windows`], in the mode it is in; none until Windows' color was read.
pub fn windows_accent(cx: &App) -> Option<Hsla> {
    let theme = cx.try_global::<GlintTheme>()?;
    let accent = theme.windows_accent.as_ref()?;
    Some(Tokens::new(tokens(cx).dark, Some(accent)).primary)
}

fn set_windows_accent(cx: &mut App, accent: WindowsAccent) {
    // The first one comes while the window opens, which isn't to be seen turning to it.
    let gently = if cx.has_global::<GlintTheme>() {
        let theme = cx.global_mut::<GlintTheme>();
        if theme.windows_accent.as_ref() == Some(&accent) {
            return;
        }
        theme.windows_accent.replace(accent).is_some()
    } else {
        false
    };
    apply_to(cx, gently);
}

/// Windows changed between light and dark: follows it when the theme setting is "System".
pub fn on_appearance_changed(cx: &mut App) {
    // Windows tells of its "Animation effects" and "Always show scrollbars" switches the same way.
    motion::sync_with_windows(cx);
    sync_scrollbars_with_windows(cx);
    if cx.global::<GlintTheme>().looks.theme == ThemeSetting::System {
        apply(cx);
    }
}

/// Follows Windows' "Always show scrollbars" switch (Settings → Accessibility → Visual effects): on, scrollbars always
/// show; off, they show while a list scrolls or the pointer moves over it and fade once it rests, as Windows 11's own
/// do (the vendored scrollbar's `ScrollbarMode::Scrolling`). Run at start, when Windows' appearance changes and when
/// the window comes back to the front, so someone who flips the switch in Settings comes back to a Glint that
/// follows. Tests keep the kit's default.
pub fn sync_scrollbars_with_windows(cx: &mut App) {
    use gpui_kit::base::ScrollbarMode;
    if cfg!(any(test, feature = "test-support")) {
        return;
    }
    let mode = if cx.should_auto_hide_scrollbars() {
        ScrollbarMode::Scrolling
    } else {
        ScrollbarMode::Always
    };
    if Theme::global(cx).scrollbar_mode != mode {
        Theme::set_scrollbar_mode(mode, cx);
    }
}

/// Recomputes the tokens from the looks [`set_looks`] stored and Windows' state, and maps them onto
/// gpui-component's theme. Call after anything the theme depends on changed.
pub fn apply(cx: &mut App) {
    apply_to(cx, true);
}

/// [`apply`], the colors on screen going to the new ones over a moment (`gently`) or there at once.
fn apply_to(cx: &mut App, gently: bool) {
    #[cfg(any(test, feature = "test-support"))]
    cx.set_global(Applied(times_applied(cx) + 1));
    let (looks, windows_accent) = {
        let theme = cx.global::<GlintTheme>();
        (theme.looks.clone(), theme.windows_accent.clone())
    };
    let dark = match looks.theme {
        ThemeSetting::Dark => true,
        ThemeSetting::Light => false,
        ThemeSetting::System => matches!(
            cx.window_appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    };
    // The menus that Windows draws for Glint go with it: the tray icon's, and Windows' own for files and folders.
    glint_win::menu::set_dark(dark);
    let accent = (looks.accent == Accent::Windows)
        .then_some(windows_accent.as_ref())
        .flatten();
    let tokens = Tokens::new(dark, accent);
    let tokens = match looks.picture {
        Some(cover) => tokens.over_picture(cover),
        None => tokens,
    };
    let backdrop = if looks.backdrop == Backdrop::Mica {
        supported_material()
    } else {
        None
    };
    cx.text_system().set_heavier(looks.text_weight.raise());
    let colors = Colors::new(tokens, backdrop.is_some(), looks.picture.is_some());
    cx.set_global(GlintTheme {
        rem: pixels_of(looks.font_size),
        looks,
        backdrop,
        windows_accent,
    });
    turn::show(colors, gently, cx);
    dress(cx);
}

/// Maps what is chosen and the colors shown now onto gpui-component's theme.
fn dress(cx: &mut App) {
    let (looks, font_size) = {
        let theme = cx.global::<GlintTheme>();
        (theme.looks.clone(), theme.rem)
    };
    let families = families(&looks, cx);
    let colors = turn::shown(cx).clone();
    // gpui-component loads its registered theme for the mode, and only then are colors edited (its docs:
    // "edit colors in a second update after switching mode").
    let mode = if colors.tokens.dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, None, cx);
    let notices_at = cx.try_global::<NoticesAt>().copied().unwrap_or_default();
    Theme::update(cx, |theme| {
        place_notices(theme, notices_at);
        theme.font_family = families.text;
        theme.mono_font_family = families.code;
        theme.font_size = font_size;
        theme.mono_font_size = font_size * 0.875;
        theme.radius = size::RADIUS;
        theme.radius_lg = size::RADIUS_XL;
        theme.shadow = true;
        // The kit's own controls move on Glint's clock (dialogs, switches, tabs, progress).
        theme.motion.duration_fast = motion::FAST;
        theme.motion.duration_normal = motion::BASE;
        theme.motion.duration_slow = motion::SLOW;
        map_colors(theme, &colors);
    });
}

/// Glint's colors onto the ones gpui-component's controls read. Hover and pressed states are the
/// translucent `accent` fill laid over the surface.
fn map_colors(theme: &mut Theme, colors: &Colors) {
    let (t, chrome) = (&colors.tokens, colors.bars);
    let hover = t.accent;
    let pressed = t.pressed;
    let c = &mut theme.colors;
    c.background = t.background;
    c.foreground = t.foreground;
    c.border = t.border;
    c.input = t.input;
    c.muted = t.muted;
    c.muted_foreground = t.muted_foreground;
    c.accent = hover;
    c.accent_foreground = t.foreground;
    c.popover = t.popover;
    c.popover_foreground = t.popover_foreground;
    c.primary = t.primary;
    c.primary_foreground = t.primary_foreground;
    c.primary_hover = t.primary.opacity(0.9);
    c.primary_active = t.primary.opacity(0.8);
    c.secondary = t.muted;
    c.secondary_foreground = t.foreground;
    c.secondary_hover = hover;
    c.secondary_active = pressed;
    c.danger = t.destructive;
    c.danger_foreground = t.destructive_foreground;
    c.danger_hover = t.destructive.opacity(0.9);
    c.danger_active = t.destructive.opacity(0.8);
    c.success = t.success;
    c.warning = t.warning;
    c.ring = t.ring;
    c.caret = t.foreground;
    c.selection = t.primary.opacity(0.3);
    c.link = t.primary;
    c.link_hover = t.primary.opacity(0.85);
    c.link_active = t.primary.opacity(0.7);
    c.overlay = colors.dim;
    c.list = t.background;
    c.list_even = t.background;
    c.list_head = t.background;
    c.list_hover = hover;
    c.list_active = t.selected;
    c.list_active_border = t.primary;
    c.table = t.background;
    c.table_even = t.background;
    c.table_head = t.background;
    c.table_head_foreground = t.muted_foreground;
    c.table_hover = hover;
    c.table_active = t.selected;
    c.table_active_border = t.primary;
    c.table_row_border = t.border;
    c.title_bar = chrome;
    c.title_bar_border = t.border;
    c.status_bar = chrome;
    c.status_bar_border = t.border;
    c.sidebar = chrome;
    c.sidebar_foreground = t.foreground;
    c.sidebar_border = t.border;
    c.sidebar_accent = hover;
    c.sidebar_accent_foreground = t.foreground;
    c.sidebar_primary = t.primary;
    c.sidebar_primary_foreground = t.primary_foreground;
    c.tab_bar = chrome;
    c.tab = hsla(0., 0., 0., 0.);
    c.tab_foreground = t.muted_foreground;
    c.tab_active = t.background;
    c.tab_active_foreground = t.foreground;
    c.scrollbar = hsla(0., 0., 0., 0.);
    c.scrollbar_thumb = t.muted_foreground.opacity(0.32);
    c.scrollbar_thumb_hover = t.muted_foreground.opacity(0.6);
    c.drag_border = t.primary;
    c.drop_target = t.primary.opacity(0.2);
}

/// A kind of file's icon colors: the stroke, and the fill some get (the folder's).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KindTone {
    /// The icon's stroke.
    pub color: Hsla,
    /// The fill inside its outline, which only some kinds have.
    pub fill: Option<Hsla>,
}

/// Declares [`Tailwind`] from one table, so that each color's name and value are written once.
macro_rules! palette {
    ($($color:ident $name:literal $hex:literal,)+) => {
        /// Tailwind's colors that are used outside the tokens (the kinds' tones, cloud marks, the previews' accents):
        /// sRGB, v3's values, which v4's OKLCH ones match closely on an sRGB screen.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Tailwind {
            $(#[doc = $name] $color,)+
        }

        impl Tailwind {
            /// Every color, in the table's order.
            pub const ALL: &[Tailwind] = &[$(Tailwind::$color,)+];

            /// Its name, as Tailwind's classes write it ("sky-500").
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Tailwind::$color => $name,)+
                }
            }

            /// Its sRGB value, `0xRRGGBB`.
            const fn hex(self) -> u32 {
                match self {
                    $(Tailwind::$color => $hex,)+
                }
            }
        }
    };
}

palette! {
    Sky400 "sky-400" 0x0038_bdf8,
    Sky500 "sky-500" 0x000e_a5e9,
    Sky600 "sky-600" 0x0002_84c7,
    Violet500 "violet-500" 0x008b_5cf6,
    Pink500 "pink-500" 0x00ec_4899,
    Red500 "red-500" 0x00ef_4444,
    Rose500 "rose-500" 0x00f4_3f5e,
    Orange500 "orange-500" 0x00f9_7316,
    Indigo500 "indigo-500" 0x0063_66f1,
    Emerald400 "emerald-400" 0x0034_d399,
    Emerald500 "emerald-500" 0x0010_b981,
    Emerald600 "emerald-600" 0x0005_9669,
    Amber400 "amber-400" 0x00fb_bf24,
    Amber500 "amber-500" 0x00f5_9e0b,
    Amber600 "amber-600" 0x00d9_7706,
    Amber700 "amber-700" 0x00b4_5309,
    Blue400 "blue-400" 0x0060_a5fa,
    Blue600 "blue-600" 0x0025_63eb,
    Green500 "green-500" 0x0022_c55e,
    Green600 "green-600" 0x0016_a34a,
    Teal400 "teal-400" 0x002d_d4bf,
    Teal600 "teal-600" 0x000d_9488,
    Slate400 "slate-400" 0x0094_a3b8,
    Slate500 "slate-500" 0x0064_748b,
    Yellow500 "yellow-500" 0x00ea_b308,
    Yellow600 "yellow-600" 0x00ca_8a04,
    Yellow700 "yellow-700" 0x00a1_6207,
    Cyan400 "cyan-400" 0x0022_d3ee,
    Cyan600 "cyan-600" 0x0008_91b2,
}

impl Tailwind {
    /// The color.
    #[must_use]
    pub fn hsla(self) -> Hsla {
        rgb(self.hex()).into()
    }

    /// The color named `name` ("sky-500"), or None for a name not in the table.
    #[must_use]
    pub fn named(name: &str) -> Option<Tailwind> {
        Tailwind::ALL.iter().copied().find(|color| color.name() == name)
    }
}

/// Tailwind's color named `name` ("sky-500"), for names that come as text (the kinds' tones); code names its colors
/// as [`Tailwind`] values. None for a name not in the table.
#[must_use]
pub fn tailwind(name: &str) -> Option<Hsla> {
    Tailwind::named(name).map(Tailwind::hsla)
}

/// One class's color: `muted-foreground` or a Tailwind color, with an optional `/opacity` in percent.
fn tone_color(spec: &str, t: &Tokens) -> Option<Hsla> {
    let (name, opacity) = match spec.split_once('/') {
        Some((name, percent)) => (name, percent.parse::<f32>().ok()? / 100.),
        None => (spec, 1.),
    };
    let color = if name == "muted-foreground" {
        t.muted_foreground
    } else {
        tailwind(name)?
    };
    Some(color.opacity(opacity))
}

/// A kind of file's icon colors in the theme in use, from the Tailwind classes glint-model gives it: `text-…` is the
/// stroke, `fill-…` the fill, and a `dark:` class wins in the dark theme. Cached per `(tone ptr/len, dark,
/// muted_foreground)` so rows never re-parse Tailwind class strings per frame.
pub fn kind_tone(kind: &glint_model::file_types::Kind, cx: &App) -> KindTone {
    use std::cell::RefCell;
    use std::collections::HashMap;
    type CacheKey = (usize, usize, bool, [u32; 4]);
    thread_local! {
        // One cache per thread, kept until the thread ends and never cleared. Only the UI thread draws rows,
        // so no lock is needed, and the same kinds come back every frame, so each Tailwind parse is paid once.
        static CACHE: RefCell<HashMap<CacheKey, KindTone>> = RefCell::new(HashMap::with_capacity(64));
    }
    let t = tokens(cx);
    let mf = t.muted_foreground;
    let key: CacheKey = (
        kind.tone.as_ptr() as usize,
        kind.tone.len(),
        t.dark,
        [mf.h.to_bits(), mf.s.to_bits(), mf.l.to_bits(), mf.a.to_bits()],
    );
    if let Some(hit) = CACHE.with(|c| c.borrow().get(&key).copied()) {
        return hit;
    }
    let mut tone = KindTone {
        color: t.muted_foreground,
        fill: None,
    };
    // The plain classes first, then the dark theme's over them.
    for pass_dark in [false, true] {
        if pass_dark && !t.dark {
            break;
        }
        for class in kind.tone.split_whitespace() {
            let (is_dark, class) = match class.strip_prefix("dark:") {
                Some(rest) => (true, rest),
                None => (false, class),
            };
            if is_dark != pass_dark {
                continue;
            }
            if let Some(spec) = class.strip_prefix("text-") {
                if let Some(color) = tone_color(spec, t) {
                    tone.color = color;
                }
            } else if let Some(spec) = class.strip_prefix("fill-") {
                tone.fill = tone_color(spec, t);
            }
        }
    }
    CACHE.with(|c| {
        let mut map = c.borrow_mut();
        if map.len() >= 256 {
            map.clear();
        }
        map.insert(key, tone);
    });
    tone
}

/// A place that is more than its path: each has a color of its own, the same wherever it is drawn (its
/// chip in the rail, its card on This PC, its folder in a list) and in the light behind the window while you
/// are in it, so where you are can be told from the corner of the eye.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The Recent page, of files opened lately.
    Recent,
    /// The Gallery, of the photos and videos in its folders.
    Gallery,
    /// A known folder such as Documents or Downloads.
    Known(glint_model::paths::KnownId),
    /// A drive's root.
    Drive,
    /// A Linux distribution's files, under `\\wsl$`.
    Wsl,
    /// The Recycle Bin.
    RecycleBin,
}

/// A place's color: each known folder and special place has a distinct hue (This PC owns the window's accent).
pub fn place_tone(place: Place, _cx: &App) -> Hsla {
    use glint_model::paths::KnownId as K;
    let hex: u32 = match place {
        Place::Known(K::Home) => 0x00e5_a02c,
        Place::Recent => 0x008b_5cf6,
        Place::Gallery => 0x00d9_46ef,
        Place::Known(K::Desktop) => 0x000e_a5e9,
        Place::Known(K::Documents) => 0x003b_82f6,
        Place::Known(K::Downloads) => 0x0010_b981,
        Place::Known(K::Pictures) => 0x00f4_3f5e,
        Place::Known(K::Music) => 0x00f9_7316,
        Place::Known(K::Videos) => 0x0063_66f1,
        Place::Drive | Place::RecycleBin => 0x0064_748b,
        Place::Wsl => 0x00ea_580c,
    };
    rgb(hex).into()
}

/// The folder's color (amber), as rows, tiles and the tree draw it.
pub fn folder_tone(cx: &App) -> Hsla {
    kind_tone(glint_model::file_types::folder_kind(), cx).color
}

/// The family that everything but code is written in, as the kit's theme holds it.
pub fn ui_font(cx: &App) -> SharedString {
    Theme::global(cx).font_family.clone()
}

/// The monospace family for paths, code and hex (Cascadia Mono), as the kit's theme holds it.
pub fn mono_font(cx: &App) -> SharedString {
    Theme::global(cx).mono_font_family.clone()
}

#[cfg(test)]
mod tests;
