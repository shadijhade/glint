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
//! How a person dressed Glint ([`Style`]) is made into tokens in `palette.rs`. A part of the window can come out with
//! colors of its own ([`Region`]), and [`tokens`] answers with those of the part that is being drawn.
//!
//! [`apply`] recomputes everything. It runs at start, when the settings change, when Windows switches between light
//! and dark ([`on_appearance_changed`]), and when its accent color changes ([`read_windows_accent`]). The colors on
//! screen go to the new ones over a moment (`turn.rs`).

use crate::unheard::{Unheard, unheard};
use glint_model::store::{Accent, Backdrop, FontSize, RowHeights, Settings, TextWeight, Theme as ThemeSetting};
use glint_model::style::{
    AccentFrom, Address, Backcloth, BackdropFx, Buttons, Color, DayCycle, Drawings, Drawn, Emitters, Film, Glow,
    GlowShape, Head, HeadCover, MapTones, Mirrors, Motif, Names, PlaceKind, PostFx, Rows, SheetShape, Sky, StickOn,
    Stickers, Strokes, Style, Texture, Tiles, Tones,
};
use glint_model::wallpaper::Percent;
use gpui_kit::base::Root;
use gpui_kit::component::highlighter::HighlightTheme;
use gpui_kit::component::{Theme, ThemeMode, WindowDots};
use gpui_kit::{
    Anchor, App, Global, Hsla, Pixels, SharedString, Styled, Task, Window, WindowAppearance,
    WindowBackgroundAppearance, hsla, px, rgb, transparent_black,
};
use std::borrow::Cow;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

mod code;
pub mod elevation;
pub mod glass;
mod ground;
mod inks;
mod marks;
pub mod motion;
mod outfit;
mod palette;
pub mod region;
mod sculpt;
pub mod size;
mod turn;

pub use ground::{Ground, Grounded};
pub use inks::{Inks, ink, inks};
pub use marks::{
    Mark, Trim, fields_have_a_foot, here_mark, marks_are_solid, selected_mark, tab_mark, tabs_are_plain, tabs_are_solid,
};
pub use outfit::{Outfit, Wearing, wearing};
pub use palette::{Dress, as_color, of_color};
pub use region::Region;
pub use sculpt::{
    Cornered, Sculpted, card_gap, corner_shape, corner_shape_of, crumb_style, head_tracking, line, line_width,
    meter_style, rail_style, shape_window, tab_shape, tree_guides,
};
use turn::Colors;

/// Windows 11's UI font; Segoe UI before it.
const SANS: &str = "Segoe UI Variable Text";
const SANS_FALLBACK: &str = "Segoe UI";
const MONO: &str = "Cascadia Mono";
/// Every Windows has it, and it draws a sign or a box for each character that no family has. A line that somebody has to
/// see as it is stands in this one, whatever they chose for code.
pub const CONSOLAS: &str = "Consolas";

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
    /// What the part of the window they are for is filled with, which can go from one color to another.
    pub ground: Ground,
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
    /// Folders (amber-500), as rows, tiles and the tree draw them.
    pub folder: Hsla,
    /// What a folder is filled with (amber-400, some of it).
    pub folder_fill: Hsla,
    /// The bars that show how full a drive is, where the theme has a color for them ([`crate::kit::CapacityTone`]).
    pub drive_bar: Option<Hsla>,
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
    /// The keys of an object, in a tree of its values.
    pub tk_key: Hsla,
    /// What code is written in on this ground.
    pub code: Arc<HighlightTheme>,
}

/// The ground of every other row in a striped list: half of what the pointer adds, so a row under the pointer still
/// stands out from its stripe.
#[must_use]
pub fn stripe(tokens: &Tokens) -> Hsla {
    tokens.accent.opacity(0.5)
}

/// The line under each row of a list whose rows are ruled. It is there in a window without lines, too: whoever asks for
/// ruled rows means these.
#[must_use]
pub fn ruling(tokens: &Tokens) -> Hsla {
    if tokens.stroke.a > 0. {
        tokens.stroke
    } else {
        tokens.foreground.opacity(0.09)
    }
}

impl Tokens {
    /// The light set.
    #[must_use]
    pub fn light() -> Self {
        let primary = hsl(333., 71., 51.);
        Self {
            dark: false,
            darkness: 0.,
            ground: Ground::plain(hsl(0., 0., 100.)),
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
            folder: Tailwind::Amber500.hsla(),
            folder_fill: Tailwind::Amber400.hsla().opacity(0.8),
            drive_bar: None,
            tk_keyword: hex(0x00d7_3a49),
            tk_string: hex(0x0003_2f62),
            tk_number: hex(0x0000_5cc5),
            tk_function: hex(0x006f_42c1),
            tk_tag: hex(0x0022_863a),
            tk_attr: hex(0x00e3_6209),
            tk_key: hex(0x006f_42c1),
            code: code::usual(false),
        }
    }

    /// The dark set.
    #[must_use]
    pub fn dark() -> Self {
        let primary = hsl(330., 81., 60.);
        Self {
            dark: true,
            darkness: 1.,
            ground: Ground::plain(hsl(240., 6., 11.)),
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
            folder: Tailwind::Amber500.hsla(),
            folder_fill: Tailwind::Amber400.hsla().opacity(0.7),
            drive_bar: None,
            tk_keyword: hex(0x00ff_7b72),
            tk_string: hex(0x00a5_d6ff),
            tk_number: hex(0x0079_c0ff),
            tk_function: hex(0x00d2_a8ff),
            tk_tag: hex(0x007e_e787),
            tk_attr: hex(0x00ff_a657),
            tk_key: hex(0x00d2_a8ff),
            code: code::usual(true),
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

    /// These over Windows' material, which has the colors of the desktop: they stay in the chrome, and what is read lies on a
    /// sheet that covers most of them.
    fn over_material(mut self) -> Self {
        self.sheet = self.background.opacity(0.8);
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
    /// The family the folder's name is written in over its files. Empty for `font`.
    pub head_font: SharedString,
    /// The family code is written in. Empty for Glint's own.
    pub code_font: SharedString,
    /// The family sizes, dates and counts are written in. Empty for `font`.
    pub number_font: SharedString,
    /// How much of the picture behind the window the panes cover. `None` while no picture is to show there.
    pub picture: Option<Percent>,
    /// The colors, the corners and the rest that a style says, but not where the window's parts stand ([`Style::dress`]).
    pub style: Style,
    /// How much higher or lower some rows are than the style has them.
    pub row_heights: RowHeights,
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
            head_font: settings.head_font.clone().into(),
            code_font: settings.code_font.clone().into(),
            number_font: settings.number_font.clone().into(),
            picture: settings.wallpaper.cover(),
            style: settings.style.dress(),
            row_heights: settings.row_heights,
        }
    }
}

/// What the theme is now: the looks that were chosen, and the facts the colors are made from with them.
pub struct GlintTheme {
    looks: Looks,
    /// The style of [`Looks::style`] as the window is drawn in it now ([`worn`]).
    worn: Style,
    /// The kind of place that is open, for a theme that is another in some ([`set_place`]).
    place: Option<PlaceKind>,
    /// The minute of the day that a theme which goes with the day is read at ([`at_minute`]).
    minute: u16,
    /// The time and the place that the theme is looked at in meanwhile ([`tries`]).
    tried: Tried,
    backdrop: Option<WindowBackgroundAppearance>,
    windows_accent: Option<WindowsAccent>,
    /// Pixels in a rem: the text-size setting (14, 16 or 18).
    rem: Pixels,
    /// The family of the folder's name over its files, while it is another than everything else has.
    head_font: Option<SharedString>,
    /// The family of sizes, dates and counts, while it is another than everything else has.
    number_font: Option<SharedString>,
}

/// Another time of day and another kind of place than there are, for whoever makes a look to see what it is there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tried {
    /// The minute after midnight.
    pub minute: Option<u16>,
    /// The kind of place.
    pub place: Option<PlaceKind>,
    /// The look itself, but for the two above: as it is at none of its times of day and in no kind of place. That is what
    /// changes where one of its colors is mixed.
    pub itself: bool,
}

impl GlintTheme {
    /// The kind of place that the window is drawn for: the one that is open, or another one that is tried.
    fn seen_place(&self) -> Option<PlaceKind> {
        self.tried.place.or_else(|| self.place.filter(|_| !self.tried.itself))
    }

    /// The minute of the day that the window is drawn for. None where the look itself is seen.
    fn seen_minute(&self) -> Option<u16> {
        self.tried
            .minute
            .or_else(|| (!self.tried.itself).then_some(self.minute))
    }

    /// The theme until [`apply`] first runs: `looks`, with no material.
    fn unapplied(looks: Looks) -> Self {
        Self {
            rem: pixels_of(looks.font_size),
            worn: looks.style.clone(),
            place: None,
            minute: NOON,
            tried: Tried::default(),
            looks,
            backdrop: None,
            windows_accent: None,
            head_font: None,
            number_font: None,
        }
    }
}

/// The minute of the day that tests are at until they say another: noon.
const NOON: u16 = 12 * 60;

/// `style` as a window is drawn in it: in the `dark` or in the light, `minute` after midnight where it goes with the day,
/// and in a place of the kind `place` where it is another there. What draws the window asks for none of the three again.
fn worn(style: &Style, dark: bool, minute: Option<u16>, place: Option<PlaceKind>) -> Style {
    let of_mode = style.resolved_for(dark);
    let of_time = match (&of_mode.cycle, minute) {
        (Some(cycle), Some(minute)) => Cow::Owned(cycle.at(&of_mode, minute)),
        (Some(_), None) => Cow::Owned(Style {
            cycle: None,
            ..of_mode.into_owned()
        }),
        (None, _) => of_mode,
    };
    let mut worn = match place {
        Some(kind) => of_time.in_place(kind, dark).into_owned(),
        None => of_time.into_owned(),
    };
    // What is stuck on the window in the other mode alone isn't there in this one.
    if worn.stickers.iter().any(|sticker| !sticker.is_in(dark)) {
        let there = worn.stickers.iter().filter(|sticker| sticker.is_in(dark));
        worn.stickers = there.cloned().collect();
    }
    worn
}

/// The minute of the day that a theme which goes with the day is to be seen at: the one it is, or another that is tried.
/// None where the look itself is.
fn minute_seen(cx: &App) -> Option<u16> {
    let tried = tried(cx);
    tried.minute.or_else(|| (!tried.itself).then(|| minute_now(cx)))
}

/// The minute of the day it is. In a test it is the one that the test says ([`at_minute`]): what is drawn there is the same
/// at every hour.
fn minute_now(cx: &App) -> u16 {
    if cfg!(any(test, feature = "test-support")) {
        cx.try_global::<GlintTheme>().map_or(NOON, |theme| theme.minute)
    } else {
        DayCycle::minute_now()
    }
}

/// Keeps a theme that goes with the day at the time it is. It is there only while such a theme is on.
struct DayWatch {
    _each_minute: Task<()>,
}

impl Global for DayWatch {}

/// Whether one of the app's windows is seen: its frames are shown.
fn a_window_is_seen(cx: &mut App) -> bool {
    let seen = |window: gpui_kit::AnyWindowHandle, cx: &mut App| window.update(cx, |_, window, _| window.is_visible());
    cx.windows().into_iter().any(|window| seen(window, cx).unwrap_or(false))
}

/// Starts to read the time once a minute where the theme that is on goes with the day, and stops where none does. Nothing
/// is done between two of these, and nothing at all while no window is seen.
fn watch_the_day(cx: &mut App) {
    let goes = cx.global::<GlintTheme>().looks.style.cycle.is_some();
    if !goes {
        if cx.has_global::<DayWatch>() {
            cx.remove_global::<DayWatch>();
        }
        return;
    }
    if cx.has_global::<DayWatch>() {
        return;
    }
    let each_minute = cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_secs(DayCycle::STEP))
                .await;
            cx.update(|cx| {
                if a_window_is_seen(cx) && tried(cx) == Tried::default() {
                    at_minute(cx, minute_now(cx));
                }
            });
        }
    });
    cx.set_global(DayWatch {
        _each_minute: each_minute,
    });
}

/// Has a theme that goes with the day be what it is `minute` after midnight. The colors go there over a moment.
pub fn at_minute(cx: &mut App, minute: u16) {
    let Some(theme) = cx.try_global::<GlintTheme>() else {
        return;
    };
    if theme.minute == minute {
        return;
    }
    let goes = theme.looks.style.cycle.is_some();
    cx.global_mut::<GlintTheme>().minute = minute;
    if goes {
        apply_to(cx, true);
    }
}

/// Says what kind of place is open in the window in front, or that it is none a theme knows. A theme that is another in
/// such places turns to what it is there over a moment; with any other theme nothing is done.
pub fn set_place(cx: &mut App, place: Option<PlaceKind>) {
    let Some(theme) = cx.try_global::<GlintTheme>() else {
        return;
    };
    if theme.place == place {
        return;
    }
    let moods = &theme.looks.style.moods;
    let changes = [theme.place, place]
        .into_iter()
        .flatten()
        .any(|kind| moods.of(kind).is_some());
    let theme = cx.global_mut::<GlintTheme>();
    theme.place = place;
    // While another one is tried, or the look itself, nothing is seen of the one that is open.
    if changes && theme.tried.place.is_none() && !theme.tried.itself {
        apply_to(cx, true);
    }
}

/// Has the windows be drawn as they are at the time and in the kind of place that `tried` says, until it says neither.
/// The colors are there at once: they follow the hand that goes through the day.
pub fn tries(cx: &mut App, tried: Tried) {
    let Some(theme) = cx.try_global::<GlintTheme>() else {
        return;
    };
    if theme.tried == tried {
        return;
    }
    let before = (theme.seen_minute(), theme.seen_place());
    cx.global_mut::<GlintTheme>().tried = tried;
    if tried.minute.is_none() {
        // What the clock said last may be long ago.
        let minute = minute_now(cx);
        cx.global_mut::<GlintTheme>().minute = minute;
    }
    let theme = cx.global::<GlintTheme>();
    if (theme.seen_minute(), theme.seen_place()) != before {
        apply_to(cx, false);
    }
}

/// The time and the place that the theme is tried in ([`tries`]).
pub fn tried(cx: &App) -> Tried {
    cx.try_global::<GlintTheme>()
        .map_or_else(Tried::default, |theme| theme.tried)
}

/// The kind of place that the theme is drawn for now ([`set_place`]).
pub fn place(cx: &App) -> Option<PlaceKind> {
    cx.try_global::<GlintTheme>().and_then(|theme| theme.place)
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

/// The place of the notices, kept for when the theme is applied again.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct NoticePlace {
    at: NoticesAt,
    /// How much the windows of this process have over their files besides a title bar: the rows of the address and the
    /// toolbar, where the tabs are in the title bar.
    rows_over: Pixels,
    /// How far up from the foot of the window something reaches that stands in their corner.
    above: Pixels,
}

impl Global for NoticePlace {}

/// Puts the notices of every window of this process at `at`, now and whenever the theme is applied again.
pub fn set_notices_at(cx: &mut App, at: NoticesAt) {
    let place = notice_place(cx);
    move_notices(cx, NoticePlace { at, ..place });
}

/// Keeps the notices at the top of the windows clear of `rows` under the title bar as well, now and whenever the theme is
/// applied again.
pub fn set_rows_over_notices(cx: &mut App, rows: Pixels) {
    let place = notice_place(cx);
    if place.rows_over != rows {
        move_notices(
            cx,
            NoticePlace {
                rows_over: rows,
                ..place
            },
        );
    }
}

/// Keeps the notices at the foot of the windows clear of a panel that stands in their corner, whose upper edge is
/// `height` above the window's foot. Zero once it has gone. Cheap when nothing changes.
pub fn set_notices_above(cx: &mut App, height: Pixels) {
    let place = notice_place(cx);
    if place.above != height {
        move_notices(cx, NoticePlace { above: height, ..place });
    }
}

fn notice_place(cx: &App) -> NoticePlace {
    cx.try_global::<NoticePlace>().copied().unwrap_or_default()
}

fn move_notices(cx: &mut App, place: NoticePlace) {
    cx.set_global(place);
    Theme::update(cx, |theme| place_notices(theme, place));
}

/// Where notices go in `theme`, how far from the window's edges, and which way they read.
fn place_notices(theme: &mut Theme, place: NoticePlace) {
    let rtl = crate::i18n::is_rtl();
    let settings = &mut theme.notification;
    settings.right_to_left = rtl;
    settings.placement = match place.at {
        NoticesAt::Foot if rtl => Anchor::BottomLeft,
        NoticesAt::Foot => Anchor::BottomRight,
        NoticesAt::Head if rtl => Anchor::TopLeft,
        NoticesAt::Head => Anchor::TopRight,
    };
    // Both, as one notice can ask for a place of its own. Clear of Glint's title bar, which is taller than the kit's,
    // and of the status bar, which says how a copy or a search went.
    settings.margins.top = px(64.) + place.rows_over;
    settings.margins.bottom = px(72.).max(place.above + px(8.));
}

/// Stores the settings the theme reads, and returns whether they changed. [`apply`] shows them.
pub fn set_looks(cx: &mut App, looks: Looks) -> bool {
    let Some(theme) = cx.try_global::<GlintTheme>() else {
        cx.set_global(GlintTheme::unapplied(looks));
        turn::show(Colors::new(Dress::plain(Tokens::light()), None, false), false, cx);
        return true;
    };
    if theme.looks == looks {
        return false;
    }
    // What asks for the style before [`apply`] has what was chosen now, as the window is going to wear it.
    let place = theme.seen_place();
    let worn = worn(&looks.style, is_dark_in(looks.theme, cx), minute_seen(cx), place);
    let theme = cx.global_mut::<GlintTheme>();
    theme.looks = looks;
    theme.worn = worn;
    true
}

/// Glint's tokens now, for the part of the window that is being drawn. Cheap: a global lookup.
pub fn tokens(cx: &App) -> &Tokens {
    turn::shown(cx).dress.of(Region::now())
}

/// The tokens the ones on screen end as: others than [`tokens`] only for the moment in which the theme turns. For what
/// is worked out from them once, at a cost, and not drawn from them in every frame.
pub fn settled(cx: &App) -> &Tokens {
    turn::coming(cx).dress.of(Region::now())
}

/// Whether `region` has a color of its own now, others than those of the part under it: the window's for the title bar and
/// the sidebar, the sheet's for the others.
pub fn stands_apart(region: Region, cx: &App) -> bool {
    turn::shown(cx).dress.has(region)
}

/// Whether the window is drawn in the dark.
pub fn is_dark(cx: &App) -> bool {
    turn::shown(cx).dress.sheet.dark
}

/// Whether the window is drawn in the dark where `mode` is chosen, as Windows is now.
pub fn is_dark_in(mode: ThemeSetting, cx: &App) -> bool {
    match mode {
        ThemeSetting::Dark => true,
        ThemeSetting::Light => false,
        ThemeSetting::System => matches!(
            cx.window_appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    }
}

/// While the theme turns: the tokens it comes from, the ones it goes to, and how far it is, 0 to 1. For a picture made in
/// a color of theirs: the one in the color before goes as the one in the color after comes, and none is made for each
/// color between the two.
pub fn turning(cx: &App) -> Option<(&Tokens, &Tokens, f32)> {
    let region = Region::now();
    turn::turning(cx).map(|(from, to, come)| (from.dress.of(region), to.dress.of(region), come))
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
    number_font: SharedString,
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
        number_font: looks.map_or_else(SharedString::default, |looks| looks.number_font.clone()),
    }
}

/// The material behind the window now: Mica Alt or Mica while the backdrop setting is on and Windows 11 can
/// draw it, else opaque.
pub fn window_background(cx: &App) -> WindowBackgroundAppearance {
    cx.try_global::<GlintTheme>()
        .and_then(|theme| theme.backdrop)
        .unwrap_or(WindowBackgroundAppearance::Opaque)
}

/// Has the kit fill nothing of `window` by itself: it would put the color of the content under all of it, and the window's
/// material would never be seen. What is in the window fills it, with [`window_ground`].
pub fn uncover(window: &mut Window, cx: &mut App) {
    Root::update(window, cx, |root, _, cx| {
        root.style().background = Some(transparent_black().into());
        cx.notify();
    });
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

/// Whether the window's chrome has no one color at its foot that anything could fade into: it goes from one to another, or
/// something shows through it, which is the window's material, a picture behind it, what is drawn on it, or a light from below.
pub fn chrome_clear(cx: &App) -> bool {
    let glow = glow(cx);
    let lit = glow.times() > 0. && matches!(glow.shape, GlowShape::Horizon | GlowShape::Whole);
    let turns = !window_ground(cx).is_plain() || !tokens(cx).ground.is_plain();
    lit || turns || backdrop_on(cx) || picture_behind(cx) || !texture(cx).is_none() || !scene(cx).is_none()
}

/// What the window itself is filled with, under everything: the chrome color. Over Mica it is a veil of it, which leaves half
/// of the material to be seen, so that what is written on it can be read over any desktop. A color that a theme has chosen
/// leaves what its `desktop` says.
pub fn window_ground(cx: &App) -> Ground {
    turn::shown(cx).fill
}

/// [`window_ground`] as one color.
pub fn window_fill(cx: &App) -> Hsla {
    window_ground(cx).middle()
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

/// The material Windows can draw: Mica Alt (as File Explorer has) from Windows 11 22H2, nothing before, where a program can't
/// ask for one.
fn supported_material() -> Option<WindowBackgroundAppearance> {
    let build = glint_win::process::windows_build().ok()?;
    (build >= 22621).then_some(WindowBackgroundAppearance::MicaAltBackdrop)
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
        if family_of(wanted, cx).is_some() {
            wanted
        } else {
            fallback
        }
    };
    let own = Families {
        text: first(SANS, SANS_FALLBACK, cx).into(),
        code: first(MONO, CONSOLAS, cx).into(),
    };
    cx.set_global(own.clone());
    own
}

/// The family to ask for so that text is written in the font called `name`: the name itself where a family is called that,
/// and the family it is one cut of where it is called as older programs list a lighter or a heavier one ("Arial Black" is
/// Arial; how heavy it is written is chosen apart). None where no such font is installed.
///
/// Windows is asked first. The text system reads all of Windows' fonts again for a family it can't find, which takes about
/// 9 ms each time.
pub fn family_of(name: &str, cx: &App) -> Option<SharedString> {
    // Where Windows can't be asked, the text system is.
    let family = glint_win::fonts::family_of(name).unwrap_or_else(|_| Some(name.to_owned()))?;
    let family = SharedString::from(family);
    cx.text_system()
        .has_font(&gpui_kit::font(family.clone()))
        .then_some(family)
}

/// The families text is written in: the ones chosen, each while it is installed, else Glint's own.
fn families(looks: &Looks, cx: &mut App) -> Families {
    let own = own_families(cx);
    Families {
        text: family_of(&looks.font, cx).unwrap_or(own.text),
        code: family_of(&looks.code_font, cx).unwrap_or(own.code),
    }
}

/// The family of the folder's name over its files, where one was chosen that is installed.
fn head_family(looks: &Looks, cx: &App) -> Option<SharedString> {
    family_of(&looks.head_font, cx)
}

/// The family of sizes, dates and counts, where one was chosen that is installed.
fn number_family(looks: &Looks, cx: &App) -> Option<SharedString> {
    family_of(&looks.number_font, cx)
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
    glass::init();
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
pub fn dress_in(dark: bool, cx: &App) -> Dress {
    let theme = cx.global::<GlintTheme>();
    let style = worn(&theme.looks.style, dark, theme.seen_minute(), theme.seen_place());
    let (known, over_material) = (theme.windows_accent.as_ref(), theme.backdrop.is_some());
    dress_of(&style, theme.looks.accent, dark, known, over_material)
}

/// The colors of `style`, which is one that a window is drawn in ([`worn`]), in the `dark` or in the light, with the accent
/// from where `accent` says, `over_material` of Windows' or not. Windows' accent color is `known`, or isn't yet.
fn dress_of(style: &Style, accent: Accent, dark: bool, known: Option<&WindowsAccent>, over_material: bool) -> Dress {
    let tokens = |accent| {
        let tokens = Tokens::new(dark, accent);
        if over_material { tokens.over_material() } else { tokens }
    };
    let of_theme = style.accent == AccentFrom::Windows;
    match known.filter(|_| of_theme || accent == Accent::Windows) {
        Some(accent) => Dress::new(tokens(Some(accent)), &style.in_windows()),
        None => Dress::new(tokens(None), style),
    }
}

/// Glint's colors in the `dark` or in the light, dressed as `style` says: for a picture of a theme that isn't on.
#[must_use]
pub fn dress_with(dark: bool, style: &Style) -> Dress {
    Dress::new(Tokens::new(dark, None), &style.resolved_for(dark))
}

/// What a style says that the theme is made from, as the window is drawn in it now: in the mode that is on, at this time
/// of day and in the place that is open. Where the window's parts stand is not in it.
fn style(cx: &App) -> &Style {
    /// What Glint has until the theme is first applied.
    static USUAL: LazyLock<Style> = LazyLock::new(Style::default);
    cx.try_global::<GlintTheme>().map_or(&*USUAL, |theme| &theme.worn)
}

/// The light behind the window, as it was chosen.
pub fn glow(cx: &App) -> Glow {
    style(cx).glow
}

/// Whether the mode the window is in, or is turning to, is the dark one. A part of it can be dark in the light all the same.
pub fn mode_is_dark(cx: &App) -> bool {
    turn::coming(cx).dress.sheet.dark
}

/// The palette that is on: that of the mode the window is in, or is turning to.
fn palette_on(cx: &App) -> glint_model::style::Palette {
    let knows_accent = |theme: &GlintTheme| theme.windows_accent.is_some();
    let (style, dark) = (style(cx), mode_is_dark(cx));
    if cx.try_global::<GlintTheme>().is_some_and(knows_accent) {
        style.palette_in_windows(dark)
    } else {
        *style.palette(dark)
    }
}

/// The two colors the light behind the window goes between, where it has its own.
pub fn glow_colors(cx: &App) -> (Color, Color) {
    palette_on(cx).glow_or(as_color(settled(cx).primary))
}

/// What is drawn on the window, as it was chosen for the mode it is in.
pub fn texture(cx: &App) -> Texture {
    style(cx).texture_in(mode_is_dark(cx))
}

/// The color chosen for what is drawn on the window.
pub fn texture_color(cx: &App) -> Option<Color> {
    palette_on(cx).pattern_color
}

/// The color chosen for what moves behind the window's parts.
pub(crate) fn sky_color(cx: &App) -> Option<Color> {
    palette_on(cx).weather_color
}

/// The colors that a map of the disk has, as they were chosen for the mode the window is in.
pub fn map_tones(cx: &App) -> MapTones {
    let t = settled(cx);
    MapTones {
        tone: palette_on(cx).treemap.unwrap_or_default(),
        accent: as_color(t.primary),
        dark: t.dark,
    }
}

/// The color chosen for cards and shelves.
pub fn card_color(cx: &App) -> Option<Color> {
    palette_on(cx).card.map(glint_model::style::Fill::middle)
}

/// The part of the window whose colors a row or a tile has that is a card.
pub fn on_card(cx: &App) -> Region {
    if stands_apart(Region::Card, cx) {
        Region::Card
    } else {
        Region::now()
    }
}

/// The scene behind the window, as it was chosen for the mode it is in.
pub fn scene(cx: &App) -> Backcloth {
    style(cx).scene_in(mode_is_dark(cx))
}

/// What moves behind the window's parts, as it was chosen for the mode it is in.
pub fn sky(cx: &App) -> Sky {
    style(cx).sky_in(mode_is_dark(cx))
}

/// The color a window has besides its accent, for a drawing in two: the one its accent or its light goes to, or else the
/// folders'.
pub fn second(cx: &App) -> Color {
    let own = palette_on(cx).second();
    own.unwrap_or_else(|| as_color(settled(cx).folder))
}

/// The person's own drawings.
pub fn drawings(cx: &App) -> &Drawings {
    &style(cx).drawings
}

/// The sign on folders that have none of their own.
pub fn folder_sign(cx: &App) -> Option<&Motif> {
    style(cx).folder_sign.as_ref()
}

/// What looks the other way where the window is mirrored, as it was chosen.
pub fn mirrors(cx: &App) -> Mirrors {
    style(cx).mirrors
}

/// What stands in the title bar in place of Glint's own mark, where the theme has something.
pub fn emblem(cx: &App) -> Option<&Motif> {
    style(cx).emblem.as_ref()
}

/// What is stuck on the window.
pub fn stickers(cx: &App) -> &Stickers {
    &style(cx).stickers
}

/// What falls, rises or drifts over the window.
pub fn emitters(cx: &App) -> &Emitters {
    &style(cx).emitters
}

/// The picture behind the window that is worked out, where the theme has one.
pub fn backdrop_fx(cx: &App) -> Option<&BackdropFx> {
    style(cx).backdrop.as_ref()
}

/// What is done to the picture of the whole window once it is drawn.
pub fn post_fx(cx: &App) -> &PostFx {
    &style(cx).post
}

/// Whether the theme has anything under what is written on the sheet or on the part of the window that is being made: a scene,
/// a pattern, weather, a sticker, or a color that goes into another.
pub fn has_something_under(cx: &App) -> bool {
    let stuck = stickers(cx).iter().any(|sticker| sticker.on == StickOn::Files);
    let drawn = !scene(cx).is_none() || !texture(cx).is_none() || !sky(cx).is_none();
    stuck || drawn || !tokens(cx).ground.is_plain()
}

/// What the tiles of the grid are, as it was chosen.
pub fn tiles(cx: &App) -> Tiles {
    style(cx).tiles
}

/// What the address field is, as it was chosen.
pub fn address(cx: &App) -> Address {
    style(cx).address
}

/// The ground that is under what is drawn in `t`, on the part of the window that is being drawn.
#[must_use]
pub fn ground(t: &Tokens) -> Hsla {
    match Region::now() {
        Region::Sheet => t.background,
        _ => t.chrome,
    }
}

/// What the files are on, as it was chosen.
pub fn sheet(cx: &App) -> SheetShape {
    style(cx).sheet
}

/// What the head over the files is, as it was chosen.
pub fn head(cx: &App) -> Head {
    style(cx).head
}

/// What is behind the head over the files. One that has a color of its own is a block of it, where nothing else is chosen.
pub fn head_cover(cx: &App) -> HeadCover {
    match head(cx).cover {
        HeadCover::None if palette_on(cx).head.is_some() => HeadCover::Block,
        cover => cover,
    }
}

/// What lies over the whole window, as it was chosen.
pub fn film(cx: &App) -> Film {
    style(cx).film
}

/// What the rows of the files are, as it was chosen.
pub fn rows(cx: &App) -> Rows {
    style(cx).rows
}

/// How pictures and signs are drawn, as it was chosen.
pub fn drawn(cx: &App) -> Drawn {
    style(cx).drawn
}

/// How the signs on buttons are drawn, as it was chosen.
pub fn strokes(cx: &App) -> Strokes {
    style(cx).drawn.strokes
}

/// What the window's own buttons are, as it was chosen.
pub fn buttons(cx: &App) -> Buttons {
    style(cx).buttons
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

pub(crate) fn set_windows_accent(cx: &mut App, accent: WindowsAccent) {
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
    // Windows tells of its "Animation effects", "Transparency effects" and "Always show scrollbars" switches the same way.
    motion::sync_with_windows(cx);
    glass::sync_with_windows(cx);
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

/// How much of Windows' material is seen through a window that has no color of its own.
const MATERIAL: Percent = Percent::new(50);

/// [`apply`], the colors on screen going to the new ones over a moment (`gently`) or there at once.
fn apply_to(cx: &mut App, gently: bool) {
    #[cfg(any(test, feature = "test-support"))]
    cx.set_global(Applied(times_applied(cx) + 1));
    let (looks, windows_accent, place, seen_place, tried) = {
        let theme = cx.global::<GlintTheme>();
        (
            theme.looks.clone(),
            theme.windows_accent.clone(),
            theme.place,
            theme.seen_place(),
            theme.tried,
        )
    };
    let dark = is_dark_in(looks.theme, cx);
    let minute = minute_now(cx);
    let style = worn(&looks.style, dark, minute_seen(cx), seen_place);
    // The menus that Windows draws for Glint go with it: the tray icon's, and Windows' own for files and folders.
    glint_win::menu::set_dark(dark);
    let backdrop = if looks.backdrop == Backdrop::Mica {
        supported_material()
    } else {
        None
    };
    let mut dressed = dress_of(&style, looks.accent, dark, windows_accent.as_ref(), backdrop.is_some());
    if let Some(cover) = looks.picture {
        dressed.sheet = dressed.sheet.over_picture(cover);
    }
    let text_system = cx.text_system();
    text_system.set_heavier(looks.text_weight.raise());
    text_system.set_locale(crate::i18n::language().text_locale());
    size::Sizes::of(&style, looks.row_heights).put();
    motion::set(style.motion);
    let has_own = style.palette(dark).window.is_some();
    let desktop = if has_own { style.glow.desktop } else { MATERIAL };
    let colors = Colors::new(dressed, backdrop.map(|_| desktop), looks.picture.is_some());
    cx.set_global(GlintTheme {
        rem: pixels_of(looks.font_size),
        head_font: None,
        number_font: None,
        looks,
        worn: style,
        place,
        minute,
        tried,
        backdrop,
        windows_accent,
    });
    watch_the_day(cx);
    sculpt::shape_windows(cx);
    turn::show(colors, gently, cx);
    dress(cx);
}

/// Maps what is chosen and the colors shown now onto gpui-component's theme.
fn dress(cx: &mut App) {
    let (looks, font_size) = {
        let theme = cx.global::<GlintTheme>();
        (theme.looks.clone(), theme.rem)
    };
    let Families { text, code } = families(&looks, cx);
    let (head, numbers) = (head_family(&looks, cx), number_family(&looks, cx));
    let theme = cx.global_mut::<GlintTheme>();
    (theme.head_font, theme.number_font) = (head, numbers);
    let colors = turn::shown(cx).clone();
    // gpui-component loads its registered theme for the mode, and only then are colors edited (its docs:
    // "edit colors in a second update after switching mode").
    Theme::change(mode_of(&colors.dress.sheet), None, cx);
    let notices = notice_place(cx);
    wear(cx, &colors, |theme| {
        place_notices(theme, notices);
        furnish(theme, &text, &code, font_size);
    });
}

/// Gives the kit's `theme` what it has from Glint besides colors: the families `text` and `code` are written in, where
/// a rem is `font_size`, how round corners are, and how long things take.
fn furnish(theme: &mut Theme, text: &SharedString, code: &SharedString, font_size: Pixels) {
    theme.font_family = text.clone();
    theme.mono_font_family = code.clone();
    theme.font_size = font_size;
    theme.mono_font_size = font_size * 0.875;
    theme.radius = size::RADIUS.now();
    theme.radius_lg = size::RADIUS_XL.now();
    theme.shadow = true;
    // The kit's own controls move on Glint's clock (dialogs, switches, tabs, progress).
    theme.motion.duration_fast = motion::FAST.mul_f32(motion::slowed());
    theme.motion.duration_normal = motion::BASE.mul_f32(motion::slowed());
    theme.motion.duration_slow = motion::SLOW.mul_f32(motion::slowed());
}

/// What the kit's menus, dialogs, notices and tooltips are made of in a window of this `style`, if it is glass.
fn floating_glass(style: &Style, sheet: &Tokens) -> Option<gpui_kit::GlassMaterial> {
    glass::glass_in(style, glass::Pane::Floating, sheet.popover, sheet)
}

fn mode_of(tokens: &Tokens) -> ThemeMode {
    if tokens.dark { ThemeMode::Dark } else { ThemeMode::Light }
}

/// Puts `colors` on gpui-component's controls, everywhere and on the parts of the window that have their own, with `edit`
/// made to the theme before. It draws every window again.
fn wear(cx: &mut App, colors: &Colors, edit: impl FnOnce(&mut Theme)) {
    let (sheet, bars, dim) = (&colors.dress.sheet, colors.bars, colors.dim);
    let glass = floating_glass(style(cx), sheet).map(|glass| glass::lit(glass, cx));
    let foot = fields_have_a_foot(cx);
    let carved = sculpt::carved(style(cx), sheet.dark);
    Theme::update(cx, |theme| {
        edit(theme);
        theme.glass = glass;
        theme.carved = carved;
        theme.field_foot = foot;
        map_colors(theme, sheet, bars, dim);
    });
    let parts = kit_parts(Theme::global(cx), colors);
    Theme::set_regions(cx, parts);
}

/// The kit's themes for the parts of a window that have others of `colors` than `theme` has. A theme is large: together
/// they would take up too much of the stack.
fn kit_parts(theme: &Theme, colors: &Colors) -> Vec<Option<Theme>> {
    let of = |region: &Region| Some(in_colors(theme, colors.dress.own(*region)?, colors, |_| ()));
    Region::OWN.iter().map(of).collect()
}

/// The kit's themes in `colors`: the one of the window, which is `theme` with `edit` made to it, and those of its parts.
fn kit_themes(theme: &Theme, colors: &Colors, edit: impl FnOnce(&mut Theme)) -> (Theme, Vec<Option<Theme>>) {
    let theme = in_colors(theme, &colors.dress.sheet, colors, edit);
    let parts = kit_parts(&theme, colors);
    (theme, parts)
}

/// `theme` with `edit` made to it, in the colors `t` of a part of what has `colors`.
fn in_colors(theme: &Theme, t: &Tokens, colors: &Colors, edit: impl FnOnce(&mut Theme)) -> Theme {
    theme.edited(|theme| {
        edit(theme);
        theme.mode = mode_of(t);
        map_colors(theme, t, colors.bars, colors.dim);
    })
}

/// Glint's colors onto the ones gpui-component's controls read, with `chrome` for its bars and `dim` for what a dialog dims
/// the window with. Hover and pressed states are the translucent `accent` fill laid over the surface.
fn map_colors(theme: &mut Theme, t: &Tokens, chrome: Hsla, dim: Hsla) {
    let hover = t.accent;
    let pressed = t.pressed;
    theme.highlight_theme = t.code.clone();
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
    c.overlay = dim;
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

/// A color of Glint's own that things are told apart by, as the person chose to have those: in the hue chosen for it, and
/// as soft as was chosen.
fn told_apart_by(own: Hsla, t: &Tokens, style: &Style) -> Hsla {
    if own.s < 0.18 {
        return own;
    }
    match style.palette(t.dark).hues.of(as_color(own)) {
        Some(hue) => Hsla {
            a: own.a,
            ..of_color(hue)
        },
        None => own,
    }
}

/// The one color all pictures but folders have, where they are to have one.
fn one_tone(t: &Tokens, tones: Tones) -> Option<Hsla> {
    match tones {
        Tones::Kinds | Tones::Pastel | Tones::Muted => None,
        Tones::Two => Some(t.primary),
        Tones::One => Some(t.folder),
        Tones::Ink => Some(t.foreground),
    }
}

/// A kind of file's icon colors in the theme in use, from the Tailwind classes glint-model gives it: `text-…` is the
/// stroke, `fill-…` the fill, and a `dark:` class wins in the dark theme. They are then as the person chose to have such
/// colors ([`Tones`], [`glint_model::style::Hues`]). Cached per tone, mode, choice and `muted_foreground`, so rows never
/// parse Tailwind class strings per frame.
pub fn kind_tone(kind: &glint_model::file_types::Kind, cx: &App) -> KindTone {
    use std::cell::RefCell;
    use std::collections::HashMap;
    type CacheKey = (usize, usize, bool, Tones, glint_model::style::Hues, [u32; 4]);
    thread_local! {
        // One cache per thread, kept until the thread ends and never cleared. Only the UI thread draws rows,
        // so no lock is needed, and the same kinds come back every frame, so each Tailwind parse is paid once.
        static CACHE: RefCell<HashMap<CacheKey, KindTone>> = RefCell::new(HashMap::with_capacity(64));
    }
    let t = tokens(cx);
    // Folders have a token: a palette can name their color.
    if std::ptr::eq(kind, glint_model::file_types::folder_kind()) {
        return KindTone {
            color: t.folder,
            fill: Some(t.folder_fill),
        };
    }
    let style = style(cx);
    if let Some(color) = one_tone(t, style.drawn.tones) {
        return KindTone { color, fill: None };
    }
    let mf = t.muted_foreground;
    let key: CacheKey = (
        kind.tone.as_ptr() as usize,
        kind.tone.len(),
        t.dark,
        style.drawn.tones,
        style.palette(t.dark).hues,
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
    let as_chosen = |own: Hsla| palette::soften(told_apart_by(own, t, style), style.drawn.tones, t.dark);
    tone = KindTone {
        color: as_chosen(tone.color),
        fill: tone.fill.map(as_chosen),
    };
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

/// The color of a place's picture: its own ([`place_light`]), as the person chose to have such colors.
pub fn place_tone(place: Place, cx: &App) -> Hsla {
    let (t, tones) = (tokens(cx), drawn(cx).tones);
    one_tone(t, tones).unwrap_or_else(|| palette::soften(place_light(place, cx), tones, t.dark))
}

/// A place's color, in the hue the person chose for it. It is the light behind the window while you are there.
pub fn place_light(place: Place, cx: &App) -> Hsla {
    told_apart_by(place_hue(place), tokens(cx), style(cx))
}

/// The colors of the window's own buttons where they are dots. None where they are those of Windows.
pub fn button_dots(cx: &App) -> Option<WindowDots> {
    if buttons(cx) != Buttons::Dots {
        return None;
    }
    let (t, tones) = (tokens(cx), drawn(cx).tones);
    let dot = |hex: u32| {
        let own = told_apart_by(rgb(hex).into(), t, style(cx));
        one_tone(t, tones).unwrap_or_else(|| palette::soften(own, tones, t.dark))
    };
    Some(WindowDots {
        minimize: dot(0x00fe_bc2e),
        maximize: dot(0x0028_c840),
        close: dot(0x00ff_5f57),
    })
}

/// Each known folder and special place has a distinct hue (This PC owns the window's accent).
fn place_hue(place: Place) -> Hsla {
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

/// The color of the picture of a page that is Glint's own, such as Settings: the window's accent, as the person chose to have
/// such colors. A theme's drawing of places is made for their colors, which are deep enough for a light sign. Where it has one,
/// the accent is no paler than those are.
pub fn page_tone(cx: &App) -> Hsla {
    /// How well white reads on most of the places' colors, and what a sign needs to be told from what it is on.
    const LEAST: f64 = 3.;
    let (t, tones) = (tokens(cx), drawn(cx).tones);
    one_tone(t, tones).unwrap_or_else(|| {
        let own = as_color(t.primary);
        let drawing = drawings(cx).in_mode(Drawings::PLACE, mode_is_dark(cx));
        let sign = drawing.and_then(|drawing| drawing.sign_color(own, |role| inks(cx).of(role)));
        let light = |color: Color| color.contrast(Color::BLACK);
        let accent = if sign.is_some_and(|sign| light(sign) > light(own)) {
            to_be_read(t.primary, gpui_kit::white(), LEAST)
        } else {
            t.primary
        };
        palette::soften(accent, tones, t.dark)
    })
}

/// The folder's color (amber, until another is chosen), as rows, tiles and the tree draw it.
pub fn folder_tone(cx: &App) -> Hsla {
    tokens(cx).folder
}

/// The color the name of an item of `kind` is written in on the sheet, where that isn't the color of text ([`Names`]).
pub fn name_tone(kind: &glint_model::file_types::Kind, cx: &App) -> Option<Hsla> {
    let is_folder = std::ptr::eq(kind, glint_model::file_types::folder_kind());
    let colored = match drawn(cx).names {
        Names::Plain => false,
        Names::Folders => is_folder,
        Names::Kinds => true,
    };
    colored.then(|| to_be_read(kind_tone(kind, cx).color, tokens(cx).background, 4.5))
}

/// `color` where it reads on `ground` at least as well as `least` asks, and else the nearest to it that does. Kept, as rows
/// ask for the same few in every frame and working it out takes the powers of a number.
fn to_be_read(color: Hsla, ground: Hsla, least: f64) -> Hsla {
    use glint_model::style::Color;
    use std::cell::RefCell;
    use std::collections::HashMap;
    const MOST: usize = 256;
    thread_local! {
        static READ: RefCell<HashMap<(Color, Color, u64), Hsla>> = RefCell::new(HashMap::new());
    }
    let key = (as_color(color), as_color(ground), least.to_bits());
    READ.with(|read| {
        let mut read = read.borrow_mut();
        if read.len() >= MOST {
            read.clear();
        }
        *read
            .entry(key)
            .or_insert_with(|| of_color(key.0.readable_on(key.1, least)))
    })
}

/// The family that everything but code is written in, as the kit's theme holds it.
pub fn ui_font(cx: &App) -> SharedString {
    Theme::global(cx).font_family.clone()
}

/// The family the folder's name is written in over its files: the one chosen for it, else the one everything has.
pub fn head_font(cx: &App) -> SharedString {
    let own = cx.try_global::<GlintTheme>().and_then(|theme| theme.head_font.clone());
    own.unwrap_or_else(|| ui_font(cx))
}

/// The monospace family for paths, code and hex (Cascadia Mono), as the kit's theme holds it.
pub fn mono_font(cx: &App) -> SharedString {
    Theme::global(cx).mono_font_family.clone()
}

/// The family that sizes, dates and counts are written in, where one was chosen for them. `None`: as what is round them.
pub fn number_font(cx: &App) -> Option<SharedString> {
    cx.try_global::<GlintTheme>()
        .and_then(|theme| theme.number_font.clone())
}

/// What says a size, a date or a count.
pub trait Numbers: Styled + Sized {
    /// In the family that was chosen for numbers, where one was ([`number_font`]).
    #[must_use]
    fn numbers(self, cx: &App) -> Self {
        self.in_numbers(number_font(cx).as_ref())
    }

    /// [`Self::numbers`] for what was asked which `family` that is already.
    #[must_use]
    fn in_numbers(self, family: Option<&SharedString>) -> Self {
        match family {
            Some(family) => self.font_family(family.clone()),
            None => self,
        }
    }
}

impl<E: Styled> Numbers for E {}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_dress;
#[cfg(test)]
mod tests_worn;
