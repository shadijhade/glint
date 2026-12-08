//! Glint's look: its colors and sizes as typed tokens, light and dark, with Windows' accent color and Mica, mapped onto
//! gpui-component's `Theme` so every kit control wears them.
//!
//! Views read [`tokens`], never literals and never gpui-component's `Theme` directly. A hard-coded color
//! or pixel size in a view is a bug: add a token here instead.
//!
//! ```ignore
//! let t = theme::tokens(cx);
//! div().bg(t.card).text_color(t.muted_foreground).border_color(t.border)
//! ```
//!
//! The token names are CSS-style (`--background`, `--muted-foreground`…);
//! the values are Glint's native palette: cool neutrals (hue 240, a few percent of saturation, Tailwind's zinc
//! family) so grays read as designed rather than as plain gray, in three depths (the chrome behind, the sheet the
//! files are on, and what floats over it), with the logo's pink as the accent. Sizes follow Tailwind's 4 px unit
//! at Glint's base size ([`crate::kit::space`]), and the type scale is Tailwind's: `xs` 12, `sm` 14, `base` 16 px
//! (see [`size`]). Fonts are Windows 11's UI font and Cascadia Mono, with fallbacks for a PC that lacks them.
//!
//! The window has three levels. *Chrome* (title bar, toolbar, sidebar) is the darkest and lets Mica
//! through. The *sheet* ([`Tokens::sheet`]) holds the files: it is part of the window, a step forward of the
//! chrome, with one rounded corner and a hairline ([`Tokens::stroke`]) where it meets the bar and the rail.
//! *Floating* things (menus, the palette, dialogs, notices) are lighter still and cast a
//! shadow ([`elevation`]). Hover, pressed and selected fills are see-through ([`Tokens::accent`],
//! [`Tokens::pressed`], [`Tokens::selected`]), so they read the same on every level.
//!
//! [`motion`] holds the durations and curves everything moves with, and turns on what the vendored
//! GPUI adds for Glint: hover styles that fade, and a wheel that glides. Windows' own "Animation effects" switch
//! turns all of it off ([`motion::sync_with_windows`]).
//!
//! Scrollbars follow Windows' "Always show scrollbars" switch ([`sync_scrollbars_with_windows`]).
//!
//! With the setting "Windows' accent color", `primary` and `ring` follow the color chosen in Windows
//! ([`read_windows_accent`] reads it with `UISettings`). Windows 11 fills with the darker first shade in light mode and
//! the lighter second one in dark mode, with text chosen for contrast (`glint_model::color::text_on`).
//!
//! [`window_background`] is the material behind the window (Mica Alt from Windows 11 22H2, Mica
//! on the first Windows 11, nothing before). While it's on, chrome (title bar, sidebar) is transparent so
//! the material shows through; files, previews, dialogs and menus keep their own fill.
//!
//! [`apply`] recomputes everything. It runs at start, when the settings change
//! ([`crate::state::update`]), when Windows switches between light and dark ([`on_appearance_changed`]) and
//! when Windows' accent color changes (a watcher thread posts the new color to [`init`]'s task).

use glint_model::store::{Accent, Backdrop, FontSize, Theme as ThemeSetting};
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, Global, Hsla, Pixels, SharedString, WindowAppearance, WindowBackgroundAppearance, hsla, px, rgb};

pub mod elevation;
pub mod motion;
pub mod size;

/// Windows 11's UI font; Segoe UI before it.
const SANS: &str = "Segoe UI Variable Text";
const SANS_FALLBACK: &str = "Segoe UI";
const MONO: &str = "Cascadia Mono";
const MONO_FALLBACK: &str = "Consolas";

/// `hsl(h s% l%)`: hue in degrees, saturation and lightness in percent.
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

/// Glint's colors, named as the CSS variables are (`--muted-foreground` is `muted_foreground`).
#[derive(Clone, Debug)]
pub struct Tokens {
    /// Whether these are the dark set.
    pub dark: bool,
    pub background: Hsla,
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
    pub card: Hsla,
    pub popover: Hsla,
    pub popover_foreground: Hsla,
    /// The accent: Glint's pink, or Windows' accent color.
    pub primary: Hsla,
    pub primary_foreground: Hsla,
    pub muted: Hsla,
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
    pub glint_to: Hsla,
    pub destructive: Hsla,
    pub destructive_foreground: Hsla,
    pub border: Hsla,
    pub input: Hsla,
    pub ring: Hsla,
    /// Text fields: their fill, and the fill while typing.
    pub field: Hsla,
    pub field_focus: Hsla,
    /// Good news (emerald-600 / emerald-400 in dark): "Healthy".
    pub success: Hsla,
    /// Attention (amber-600 / amber-400 in dark): "Needs a look".
    pub warning: Hsla,
    /// Preview syntax colors (GitHub's light and dark).
    pub tk_keyword: Hsla,
    pub tk_string: Hsla,
    pub tk_number: Hsla,
    pub tk_function: Hsla,
    pub tk_tag: Hsla,
    pub tk_attr: Hsla,
}

impl Tokens {
    /// The light set.
    pub fn light() -> Self {
        let primary = hsl(333., 71., 51.);
        Self {
            dark: false,
            background: hsl(0., 0., 100.),
            foreground: hsl(240., 10., 10.),
            chrome: hsl(240., 6., 95.6),
            sheet: hsla(0., 0., 1., 0.58),
            glass: hsla(0., 0., 1., 0.62),
            current: hsla(240. / 360., 0.1, 0.1, 0.075),
            card: hsl(0., 0., 100.),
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
    pub fn dark() -> Self {
        let primary = hsl(330., 81., 60.);
        Self {
            dark: true,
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
}

/// White or near-black text on a fill, whichever reads better: glint-model's WCAG choice.
fn text_on([r, g, b]: [u8; 3]) -> Hsla {
    let white = glint_model::color::text_on(&format!("#{r:02x}{g:02x}{b:02x}")).starts_with("0 0% 100%");
    if white { hsl(0., 0., 100.) } else { hsl(0., 0., 7.) }
}

/// Windows' accent color and its shades, as sRGB: the base, then lighter (1–3) and darker (1–3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowsAccent {
    pub accent: [u8; 3],
    pub light: [[u8; 3]; 3],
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
    glint_core::com::mta();
    read_accent_from(&UISettings::new()?)
}

/// Tells `changed` the initial Windows accent color and whenever the user picks another one. Runs one thread
/// that creates a single `UISettings`, sends the current color, registers `ColorValuesChanged`, and keeps the
/// registration alive for the life of the process.
fn watch_windows_accent(changed: async_channel::Sender<WindowsAccent>) {
    std::thread::spawn(move || {
        use windows::Foundation::TypedEventHandler;
        use windows::UI::ViewManagement::UISettings;
        glint_core::com::mta();
        let settings = match UISettings::new() {
            Ok(settings) => settings,
            Err(e) => {
                glint_core::crash::note(format_args!("can't read Windows' accent color: {e}"));
                return;
            }
        };
        if let Ok(accent) = read_accent_from(&settings) {
            let _ = changed.try_send(accent);
        }
        let registered = settings.ColorValuesChanged(
            &TypedEventHandler::<UISettings, windows::core::IInspectable>::new(move |sender, _| {
                let accent = sender.as_ref().map_or_else(read_windows_accent, |s| {
                    read_accent_from(s).or_else(|_| read_windows_accent())
                });
                if let Ok(accent) = accent {
                    let _ = changed.try_send(accent);
                }
                Ok(())
            }),
        );
        if let Err(e) = registered {
            glint_core::crash::note(format_args!("won't follow changes of Windows' accent color: {e}"));
        }
        // Keep `settings` alive for the lifetime of the process so WinRT delivers change events.
        std::mem::forget(settings);
    });
}

/// What the theme is now: the tokens in use, and the facts they were made from.
pub struct GlintTheme {
    tokens: Tokens,
    backdrop: Option<WindowBackgroundAppearance>,
    windows_accent: Option<WindowsAccent>,
    /// Pixels in a rem: the text-size setting (14, 16 or 18).
    rem: Pixels,
}

impl Global for GlintTheme {}

/// Glint's tokens now. Cheap: a global lookup.
pub fn tokens(cx: &App) -> &Tokens {
    &cx.global::<GlintTheme>().tokens
}

/// Pixels in a rem now (the text-size setting). Windows set it with `window.set_rem_size` so rem-based sizes
/// (the type scale, [`crate::kit::space`]) scale with the setting.
pub fn rem_size(cx: &App) -> Pixels {
    cx.try_global::<GlintTheme>().map_or(px(16.), |theme| theme.rem)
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

/// What the window itself is filled with, under everything: the chrome color, or over Mica a veil that takes the
/// material a step back in the dark (Mica's dark gray is as light as the sheet; veiled, the sheet stands off it)
/// and nothing in the light (Mica's light gray already sits under the white sheet).
pub fn window_fill(cx: &App) -> Hsla {
    let t = tokens(cx);
    match (backdrop_on(cx), t.dark) {
        (false, _) => t.chrome,
        (true, true) => hsla(240. / 360., 0.2, 0.03, 0.42),
        (true, false) => hsla(0., 0., 0., 0.),
    }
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
pub fn label_tone(color: u32) -> Hsla {
    gpui_kit::rgb(color).into()
}

/// How a label washes its row in the list and fills the pill under a tile's name: its own color, see-through, so
/// that the row's states (selected, under the pointer, dropped on) keep their one fill over it and a label never
/// reads as a state. The one place its strength is set: tune it here, in both themes, in the real app.
pub fn label_wash(color: u32, _cx: &App) -> Hsla {
    // The same in both themes until it has been looked at on a screen.
    let mut wash = label_tone(color);
    wash.a = 0.18;
    wash
}

/// The colors of the compare marks, and (amber) of the bars over a closed folder and a search that stopped early.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Amber,
    Emerald,
    Sky,
}

impl Tone {
    /// Tailwind's shades 300, 400, 500 and 700 of it, sRGB.
    fn shades(self) -> [u32; 4] {
        match self {
            Tone::Amber => [0x00fc_d34d, 0x00fb_bf24, 0x00f5_9e0b, 0x00b4_5309],
            Tone::Emerald => [0x006e_e7b7, 0x0034_d399, 0x0010_b981, 0x0004_7857],
            Tone::Sky => [0x007d_d3fc, 0x0038_bdf8, 0x000e_a5e9, 0x0003_69a1],
        }
    }

    /// A tinted fill of it (`bg-amber-500/15`).
    pub fn tint(self, alpha: f32) -> Hsla {
        let [_, _, fill, _] = self.shades();
        Hsla::from(rgb(fill)).opacity(alpha)
    }

    /// Text on a tint, in a badge (`text-amber-700 dark:text-amber-300`).
    pub fn badge_text(self, dark: bool) -> Hsla {
        let [light, _, _, deep] = self.shades();
        rgb(if dark { light } else { deep }).into()
    }

    /// Text in a bar over the files (`text-amber-700 dark:text-amber-400`).
    pub fn bar_text(self, dark: bool) -> Hsla {
        let [_, light, _, deep] = self.shades();
        rgb(if dark { light } else { deep }).into()
    }
}

/// The material Windows can draw: Mica Alt (as File Explorer has) from Windows 11 22H2, Mica on the first
/// Windows 11, nothing before.
fn supported_material() -> Option<WindowBackgroundAppearance> {
    use windows::Wdk::System::SystemServices::RtlGetVersion;
    use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: glint_model::num::size_u32::<OSVERSIONINFOW>(),
        ..Default::default()
    };
    // SAFETY: `info` is a valid OSVERSIONINFOW with its size field set, as RtlGetVersion requires.
    if unsafe { RtlGetVersion(&raw mut info) }.is_err() {
        return None;
    }
    match info.dwBuildNumber {
        build if build >= 22523 => Some(WindowBackgroundAppearance::MicaAltBackdrop),
        build if build >= 22000 => Some(WindowBackgroundAppearance::MicaBackdrop),
        _ => None,
    }
}

fn pixels_of(size: FontSize) -> Pixels {
    // 14, 16 or 18 px per rem.
    px(match size {
        FontSize::Small => 14.,
        FontSize::Medium => 16.,
        FontSize::Large => 18.,
    })
}

/// A font family that exists on this PC: the wanted one, else the fallback.
/// The sans and monospace families the theme sets, each the one wanted if it's installed, else its fallback. Looked
/// up once (until [`init`] runs again): listing the installed fonts asks DirectWrite for every family.
struct Families {
    sans: SharedString,
    mono: SharedString,
}

impl Global for Families {}

fn families(cx: &mut App) -> (SharedString, SharedString) {
    if let Some(known) = cx.try_global::<Families>() {
        return (known.sans.clone(), known.mono.clone());
    }
    let text = cx.text_system();
    let installed = |wanted: &'static str, fallback: &'static str| -> SharedString {
        if text.has_font(&gpui_kit::font(wanted)) {
            wanted.into()
        } else {
            fallback.into()
        }
    };
    let (sans, mono) = (installed(SANS, SANS_FALLBACK), installed(MONO, MONO_FALLBACK));
    cx.set_global(Families {
        sans: sans.clone(),
        mono: mono.clone(),
    });
    (sans, mono)
}

/// How many times [`apply`] has run in this app (tests check that a change the theme doesn't read leaves it).
#[cfg(test)]
struct Applied(usize);

#[cfg(test)]
impl Global for Applied {}

#[cfg(test)]
pub fn times_applied(cx: &App) -> usize {
    cx.try_global::<Applied>().map_or(0, |applied| applied.0)
}

/// Start-up step 2: builds the theme, then reads Windows' accent color (off the UI thread) and watches for
/// changes to it and to light/dark. Needs `gpui_kit::init` and `state::init` to have run.
pub fn init(cx: &mut App) {
    motion::init(cx);
    sync_scrollbars_with_windows(cx);
    if cx.has_global::<Families>() {
        cx.remove_global::<Families>();
    }
    apply(cx);
    // Windows' accent: read now and again whenever Windows says it changed, from one UISettings activation.
    let (on_change, changes) = async_channel::unbounded::<WindowsAccent>();
    watch_windows_accent(on_change);
    cx.spawn(async move |cx| {
        while let Ok(accent) = changes.recv().await {
            cx.update(|cx| set_windows_accent(cx, accent));
        }
    })
    .detach();
}

fn set_windows_accent(cx: &mut App, accent: WindowsAccent) {
    if cx.has_global::<GlintTheme>() {
        let theme = cx.global_mut::<GlintTheme>();
        if theme.windows_accent.as_ref() == Some(&accent) {
            return;
        }
        theme.windows_accent = Some(accent);
    }
    apply(cx);
}

/// Windows changed between light and dark: follows it when the theme setting is "System".
pub fn on_appearance_changed(cx: &mut App) {
    // Windows tells of its "Animation effects" and "Always show scrollbars" switches the same way.
    motion::sync_with_windows(cx);
    sync_scrollbars_with_windows(cx);
    if crate::state::settings(cx).theme == ThemeSetting::System {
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
    if cfg!(test) {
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

/// Recomputes the tokens from the settings and Windows' state, and maps them onto gpui-component's theme.
/// Call after anything the theme depends on changed ([`crate::state::update`] does).
pub fn apply(cx: &mut App) {
    #[cfg(test)]
    cx.set_global(Applied(times_applied(cx) + 1));
    let (choice, accent_choice, backdrop_choice, font_size) = {
        let s = crate::state::settings(cx);
        (s.theme, s.accent, s.backdrop, s.font_size)
    };
    let dark = match choice {
        ThemeSetting::Dark => true,
        ThemeSetting::Light => false,
        ThemeSetting::System => matches!(
            cx.window_appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    };
    let windows_accent = cx
        .try_global::<GlintTheme>()
        .and_then(|theme| theme.windows_accent.clone());
    let accent = (accent_choice == Accent::Windows)
        .then_some(windows_accent.as_ref())
        .flatten();
    let tokens = Tokens::new(dark, accent);
    let backdrop = if backdrop_choice == Backdrop::Mica {
        supported_material()
    } else {
        None
    };
    let (sans, mono) = families(cx);
    let font_size = pixels_of(font_size);
    let chrome = if backdrop.is_some() {
        hsla(0., 0., 0., 0.)
    } else {
        tokens.chrome
    };
    cx.set_global(GlintTheme {
        tokens: tokens.clone(),
        backdrop,
        windows_accent,
        rem: font_size,
    });

    // gpui-component loads its registered theme for the mode, and only then are colors edited (its docs:
    // "edit colors in a second update after switching mode").
    Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    // Notices at the bottom end, clear of the toolbar.
    let notices_at = if crate::i18n::is_rtl() {
        gpui_kit::Anchor::BottomLeft
    } else {
        gpui_kit::Anchor::BottomRight
    };
    Theme::update(cx, |theme| {
        theme.notification.placement = notices_at;
        // Clear of the status bar at the foot of the sheet, which says how a copy or a search went.
        theme.notification.margins.bottom = px(72.);
        theme.font_family = sans;
        theme.mono_font_family = mono;
        theme.font_size = font_size;
        theme.mono_font_size = font_size * 0.875;
        theme.radius = size::RADIUS;
        theme.radius_lg = size::RADIUS_XL;
        theme.shadow = true;
        // The kit's own controls move on Glint's clock (dialogs, switches, tabs, progress).
        theme.motion.duration_fast = motion::FAST;
        theme.motion.duration_normal = motion::BASE;
        theme.motion.duration_slow = motion::SLOW;
        map_colors(theme, &tokens, chrome);
    });
}

/// Glint's tokens onto the colors gpui-component's controls read. Hover and pressed states are the
/// translucent `accent` fill laid over the surface, as the CSS did with `hover:bg-accent`.
fn map_colors(theme: &mut Theme, t: &Tokens, chrome: Hsla) {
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
    // What a dialog dims the window with: enough to set the dialog off, not so much the files vanish.
    c.overlay = hsla(240. / 360., 0.2, 0.03, if t.dark { 0.55 } else { 0.28 });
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
    pub color: Hsla,
    pub fill: Option<Hsla>,
}

/// Tailwind's colors by name ("sky-500"), the ones used outside the tokens (the kinds' tones, cloud marks): sRGB, v3's
/// values, which v4's OKLCH ones match closely on an sRGB screen. None for a name not here.
pub fn tailwind(name: &str) -> Option<Hsla> {
    let hex: u32 = match name {
        "sky-400" => 0x0038_bdf8,
        "sky-500" => 0x000e_a5e9,
        "sky-600" => 0x0002_84c7,
        "violet-500" => 0x008b_5cf6,
        "pink-500" => 0x00ec_4899,
        "red-500" => 0x00ef_4444,
        "rose-500" => 0x00f4_3f5e,
        "orange-500" => 0x00f9_7316,
        "indigo-500" => 0x0063_66f1,
        "emerald-400" => 0x0034_d399,
        "emerald-500" => 0x0010_b981,
        "emerald-600" => 0x0005_9669,
        "amber-400" => 0x00fb_bf24,
        "amber-500" => 0x00f5_9e0b,
        "amber-600" => 0x00d9_7706,
        "amber-700" => 0x00b4_5309,
        "blue-400" => 0x0060_a5fa,
        "blue-600" => 0x0025_63eb,
        "green-500" => 0x0022_c55e,
        "green-600" => 0x0016_a34a,
        "teal-400" => 0x002d_d4bf,
        "teal-600" => 0x000d_9488,
        "slate-400" => 0x0094_a3b8,
        "slate-500" => 0x0064_748b,
        "yellow-500" => 0x00ea_b308,
        "yellow-600" => 0x00ca_8a04,
        "yellow-700" => 0x00a1_6207,
        "cyan-400" => 0x0022_d3ee,
        "cyan-600" => 0x0008_91b2,
        _ => return None,
    };
    Some(gpui_kit::rgb(hex).into())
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

/// A place Glint knows by more than its path: each has a color of its own, the same wherever it is drawn (its
/// chip in the rail, its card on This PC, its folder in a list) and in the light behind the window while you
/// are in it, so where you are can be told from the corner of the eye.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Recent,
    Gallery,
    Known(crate::explorer::KnownId),
    Drive,
    Wsl,
    RecycleBin,
}

/// A place's color. Home is the accent (it is the place the others are in); the rest are fixed.
pub fn place_tone(place: Place, cx: &App) -> Hsla {
    use crate::explorer::KnownId as K;
    let hex: u32 = match place {
        Place::Known(K::Home) => return tokens(cx).primary,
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

/// The monospace family for paths, code and hex (Cascadia Mono), as the kit's theme holds it.
pub fn mono_font(cx: &App) -> SharedString {
    gpui_kit::component::Theme::global(cx).mono_font_family.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Hsla, b: Hsla) -> bool {
        (a.h - b.h).abs() < 1e-3 && (a.s - b.s).abs() < 1e-3 && (a.l - b.l).abs() < 1e-3 && (a.a - b.a).abs() < 1e-3
    }

    #[test]
    fn the_palette_keeps_its_accent_and_its_three_depths() {
        let (light, dark) = (Tokens::light(), Tokens::dark());
        // The logo's pink.
        assert!(close(light.primary, hsl(333., 71., 51.)));
        assert!(close(dark.primary, hsl(330., 81., 60.)));
        assert!(close(light.background, hsl(0., 0., 100.)));
        // Dark: the chrome is behind the sheet, and what floats is in front of it. Light: the sheet is the white.
        assert!(dark.chrome.l < dark.background.l && dark.background.l < dark.card.l && dark.card.l < dark.popover.l);
        assert!(light.chrome.l < light.background.l);
        // Hover, pressed and selected fills are see-through, so they read on every depth; pressed is the stronger.
        for t in [&light, &dark] {
            assert!(t.accent.a < 0.2 && t.pressed.a > t.accent.a, "{:?}", t.accent);
            assert!(t.selected.a < t.selected_hover.a && t.stroke.a < 0.2);
        }
        assert!(dark.dark && !light.dark);
    }

    #[test]
    fn the_sheet_is_a_veil_and_where_you_are_is_a_gray_a_step_past_hover() {
        // `veil` over `under`, as sRGB channels.
        let over = |under: Hsla, veil: Hsla| {
            let (u, v) = (gpui_kit::Rgba::from(under), gpui_kit::Rgba::from(veil));
            [(u.r, v.r), (u.g, v.g), (u.b, v.b)].map(|(u, v)| u + (v - u) * veil.a)
        };
        let channels = |color: Hsla| {
            let c = gpui_kit::Rgba::from(color);
            [c.r, c.g, c.b]
        };
        let (light, dark) = (Tokens::light(), Tokens::dark());
        // In the dark nearly all of the window's light runs on under the sheet (a fill that hid it cut the light
        // off at the sheet's edge), and over the chrome the sheet comes out as `background`, near enough that a
        // view which must fill itself with that is no patch on it.
        assert!(dark.sheet.a < 0.06, "{:?}", dark.sheet);
        for (sheet, background) in over(dark.chrome, dark.sheet).into_iter().zip(channels(dark.background)) {
            assert!((sheet - background).abs() < 3. / 255., "{sheet} for {background}");
        }
        // In the light it is the white paper on the gray chrome, and still lets some of the light through.
        assert!(light.sheet.a < 0.7, "{:?}", light.sheet);
        for ((sheet, chrome), background) in over(light.chrome, light.sheet)
            .into_iter()
            .zip(channels(light.chrome))
            .zip(channels(light.background))
        {
            assert!(chrome < sheet && sheet <= background, "{chrome} {sheet} {background}");
        }
        // Where you are in the rail: gray, see-through, a step past the hover's fill and short of a selection.
        for t in [&light, &dark] {
            assert!(t.current.a > t.accent.a && t.current.a < 0.12, "{:?}", t.current);
            assert!(t.current.s <= 0.2, "{:?}", t.current);
        }
    }

    /// WCAG's contrast ratio of two opaque colors.
    fn contrast(a: Hsla, b: Hsla) -> f32 {
        fn luminance(color: Hsla) -> f32 {
            let rgb = gpui_kit::Rgba::from(color);
            let channel = |v: f32| {
                if v <= 0.03928 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * channel(rgb.r) + 0.7152 * channel(rgb.g) + 0.0722 * channel(rgb.b)
        }
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn text_reads_on_every_depth() {
        for t in [Tokens::light(), Tokens::dark()] {
            for surface in [t.background, t.chrome, t.card, t.popover] {
                // Body text well past AA; the quiet text at AA (4.5:1) even on the chrome.
                assert!(contrast(t.foreground, surface) >= 12., "{surface:?}");
                assert!(
                    contrast(t.muted_foreground, surface) >= 4.5,
                    "{} on {:?}",
                    contrast(t.muted_foreground, surface),
                    surface
                );
            }
            // The accent as text and under its own text.
            assert!(
                contrast(t.primary, t.background) >= 4.4,
                "{}",
                contrast(t.primary, t.background)
            );
            assert!(contrast(t.primary_foreground, t.primary) >= 4.4);
        }
    }

    #[test]
    fn windows_accent_replaces_pink_with_its_shade_for_the_mode() {
        let accent = WindowsAccent {
            accent: [0, 120, 212],
            light: [[40, 140, 220], [60, 160, 235], [100, 190, 245]],
            dark: [[0, 100, 180], [0, 80, 150], [0, 60, 120]],
        };
        // Light mode: the darker first shade; dark mode: the lighter second one.
        assert!(close(
            Tokens::new(false, Some(&accent)).primary,
            from_rgb([0, 100, 180])
        ));
        assert!(close(
            Tokens::new(true, Some(&accent)).primary,
            from_rgb([60, 160, 235])
        ));
        assert!(close(
            Tokens::new(false, Some(&accent)).ring,
            Tokens::new(false, Some(&accent)).primary
        ));
        // Without one, Glint's pink stays.
        assert!(close(Tokens::new(false, None).primary, hsl(333., 71., 51.)));
        // Text on a dark blue is white, on a light yellow it is near-black.
        assert!(close(text_on([0, 100, 180]), hsl(0., 0., 100.)));
        assert!(close(text_on([255, 230, 100]), hsl(0., 0., 7.)));
    }

    #[test]
    fn rgb_channels_convert_to_the_color_they_name() {
        assert!(close(from_rgb([255, 255, 255]), hsl(0., 0., 100.)));
        assert!(close(from_rgb([0, 0, 0]), hsl(0., 0., 0.)));
        let red = from_rgb([255, 0, 0]);
        assert!(red.h.abs() < 1e-3 && (red.s - 1.).abs() < 1e-3 && (red.l - 0.5).abs() < 1e-3);
    }

    #[test]
    fn windows_reports_an_accent_color_with_ordered_shades() {
        // Needs WinRT, which every Windows 10+ PC has; skipped where it can't answer (a service session).
        let Ok(accent) = read_windows_accent() else { return };
        let sum = |c: [u8; 3]| c.iter().map(|&v| u32::from(v)).sum::<u32>();
        assert!(
            sum(accent.light[2]) >= sum(accent.accent) && sum(accent.dark[2]) <= sum(accent.accent),
            "{accent:?}"
        );
    }
}
