//! Sculpted place and hardware emblems for Glint's sidebar, tabs, This PC, address bar and preview pane.
//!
//! Each emblem has its own silhouette on a 24×24 grid rather than wrapping a line icon in a colored square. At rest,
//! the body is machined graphite (dark theme) or warm aluminum (light theme) with one small catch of the place's color;
//! when active, the body wakes into a muted metallic tint of that same color and its rim catches the light.

use super::{hex, shade};
use crate::kit::IconName;
use glint_core::fsx::DriveKind;
use glint_model::paths::KnownId;
use gpui_kit::{Hsla, hsla};
use std::sync::LazyLock;

/// A place or hardware mark drawn by [`super::emblem()`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Emblem {
    /// This PC: a vertical studio workstation monolith, distinct from Desktop's display.
    ThisPc,
    /// The Workspaces control: three stacked architectural layers.
    Workspaces,
    /// A search tab or search suggestion: a precision loupe lens with an inner glint arc.
    Search,
    /// Recent files: a machined dial with a swept time arc.
    Recent,
    /// The Gallery: two fanned photo prints with an aperture diamond.
    Gallery,
    /// Home: an architectural pitched house with a lit doorway hearth.
    Home,
    /// Desktop: a widescreen display on a minimal stand with a lit dock bar.
    Desktop,
    /// Documents: a dog-eared folio with a lit folded corner and etched lines.
    Documents,
    /// Downloads: a machined U-tray with a lit descending arrow.
    Downloads,
    /// Pictures: a framed landscape contour with a lit sun disc.
    Pictures,
    /// Music: an architectural double-beam stem with lit oval note heads.
    Music,
    /// Videos: a cinema frame with top perforations and a lit play prism.
    Videos,
    /// A fixed or RAM drive: an engraved drive cartridge with an optional drive letter, system badge, and status LED.
    Drive {
        /// Uppercase ASCII drive letter (`A`–`Z`) engraved on the upper deck when known.
        letter: Option<char>,
        /// The Windows system drive (e.g. `C:`), marked with a subtle 2×2 system badge.
        system: bool,
        /// Nearly full (`>= 90%`): the status LED turns warning red.
        nearly_full: bool,
    },
    /// A removable USB drive: a sculpted flash drive with connector collar and status LED.
    Removable {
        /// Nearly full (`>= 90%`): the status LED turns warning red.
        nearly_full: bool,
    },
    /// A phone, a camera or a player: a slim slab with a dark screen and a lit home bar.
    Phone {
        /// Nearly full (`>= 90%`): the home bar turns warning red.
        nearly_full: bool,
    },
    /// A network drive or share: twin-rack server blades with link LEDs.
    Network,
    /// An optical disc drive: a spun disc with a machined hub and specular glint arc.
    Disc,
    /// A Linux (WSL) distribution: a chamfered shell chassis with a `>` prompt and lit `_` cursor.
    Wsl,
    /// A cloud drive's folder: a cloud with a lit base.
    Cloud,
    /// The Recycle Bin: a tapered fluted vessel, distinct from drive hardware.
    RecycleBin,
    /// Plugins and their marketplace: three machined blocks with a lit plug-in corner.
    Plugins,
    /// The theme gallery: an artist palette with a lit paint well.
    Themes,
    /// Settings: a machined gear with a lit hub.
    Settings,
}

impl Emblem {
    /// The emblem for a Windows known folder.
    #[must_use]
    pub const fn for_known(id: KnownId) -> Self {
        match id {
            KnownId::Home => Self::Home,
            KnownId::Desktop => Self::Desktop,
            KnownId::Documents => Self::Documents,
            KnownId::Downloads => Self::Downloads,
            KnownId::Pictures => Self::Pictures,
            KnownId::Music => Self::Music,
            KnownId::Videos => Self::Videos,
        }
    }

    /// The emblem for a drive of `kind` at `path`, marking the Windows system drive and nearly-full drives.
    #[must_use]
    pub fn for_drive(kind: DriveKind, path: &str, nearly_full: bool) -> Self {
        match kind {
            DriveKind::Fixed | DriveKind::External(_) | DriveKind::Ram | DriveKind::Unknown => {
                let letter = drive_letter(path);
                let system = letter.is_some_and(is_system_drive);
                Self::Drive {
                    letter,
                    system,
                    nearly_full,
                }
            }
            DriveKind::Removable => Self::Removable { nearly_full },
            DriveKind::Device => Self::Phone { nearly_full },
            DriveKind::Network => Self::Network,
            DriveKind::Cdrom => Self::Disc,
            DriveKind::Wsl => Self::Wsl,
        }
    }

    /// The name of the drawing a theme has for it alone, of its own
    /// ([`Drawings::uses`](glint_model::style::Drawings::uses)).
    pub(super) const fn drawing(self) -> &'static str {
        match self {
            Self::ThisPc => "place-pc",
            Self::Workspaces => "place-workspaces",
            Self::Search => "place-search",
            Self::Recent => "place-recent",
            Self::Gallery => "place-gallery",
            Self::Home => "place-home",
            Self::Desktop => "place-desktop",
            Self::Documents => "place-documents",
            Self::Downloads => "place-downloads",
            Self::Pictures => "place-pictures",
            Self::Music => "place-music",
            Self::Videos => "place-videos",
            Self::Drive { .. } => "place-drive",
            // A theme has one for all that is plugged in.
            Self::Removable { .. } | Self::Phone { .. } => "place-usb",
            Self::Network => "place-network",
            Self::Disc => "place-disc",
            Self::Wsl => "place-linux",
            Self::Cloud => "place-cloud",
            Self::RecycleBin => "place-bin",
            Self::Plugins => "place-plugins",
            Self::Themes => "place-themes",
            Self::Settings => "place-settings",
        }
    }

    /// The fallback icon from the icon set if SVG rasterization ever fails.
    #[must_use]
    pub(super) const fn fallback_icon(self) -> IconName {
        match self {
            Self::ThisPc | Self::Desktop => IconName::Monitor,
            Self::Workspaces => IconName::Layers,
            Self::Search => IconName::Search,
            Self::Recent => IconName::Clock,
            Self::Gallery => IconName::Images,
            Self::Home => IconName::House,
            Self::Documents => IconName::FileText,
            Self::Downloads => IconName::Download,
            Self::Pictures => IconName::Image,
            Self::Music => IconName::Music,
            Self::Videos => IconName::Film,
            Self::Drive { .. } => IconName::HardDrive,
            Self::Removable { .. } => IconName::Usb,
            Self::Phone { .. } => IconName::Smartphone,
            Self::Network => IconName::Server,
            Self::Disc => IconName::Disc,
            Self::Wsl => IconName::SquareTerminal,
            Self::Cloud => IconName::Cloud,
            Self::RecycleBin => IconName::Trash,
            Self::Plugins => IconName::Blocks,
            Self::Themes => IconName::Palette,
            Self::Settings => IconName::Settings,
        }
    }
}

/// Extracts the uppercase ASCII drive letter (`A`–`Z`) from a Windows drive path such as `C:\` or `D:`.
#[must_use]
pub fn drive_letter(path: &str) -> Option<char> {
    let mut chars = path.chars();
    let letter = chars.next()?;
    (letter.is_ascii_alphabetic() && chars.next() == Some(':')).then(|| letter.to_ascii_uppercase())
}

/// Whether `letter` is the Windows system drive (`SystemDrive` environment variable, defaulting to `'C'`).
#[must_use]
pub fn is_system_drive(letter: char) -> bool {
    static SYSTEM: LazyLock<char> = LazyLock::new(|| {
        std::env::var_os("SystemDrive")
            .and_then(|value| value.to_str().and_then(drive_letter))
            .unwrap_or('C')
    });
    letter.eq_ignore_ascii_case(&SYSTEM)
}

/// Calibrates `color` to a perceptually balanced jewel accent that reads cleanly on machined graphite (dark)
/// or warm aluminum (light) without shouting like raw Tailwind-500 neon.
pub(super) fn glint_tone(color: Hsla, dark: bool) -> Hsla {
    if color.s < 0.18 {
        return Hsla {
            h: color.h,
            s: color.s.min(0.14),
            l: if dark { 0.72 } else { 0.44 },
            a: 1.,
        };
    }
    let hue = color.h.rem_euclid(1.);
    // Equalise perceived brightness across the hue wheel: gold/emerald/cyan naturally read brighter than cobalt/indigo.
    let l = if (0.11..0.52).contains(&hue) {
        if dark { 0.65 } else { 0.41 }
    } else if (0.56..0.78).contains(&hue) {
        if dark { 0.72 } else { 0.50 }
    } else if dark {
        0.68
    } else {
        0.46
    };
    let s = if dark {
        color.s.clamp(0.60, 0.86)
    } else {
        color.s.clamp(0.62, 0.88)
    };
    Hsla { h: hue, s, l, a: 1. }
}

/// Surface and accent hex colors for one emblem draw.
struct Palette {
    top: String,
    bot: String,
    back: String,
    rim: String,
    detail: String,
    cutout: String,
    bright: String,
    jewel: String,
    alert: String,
    idle_led: String,
}

impl Palette {
    fn new(accent: Hsla, dark: bool, active: bool) -> Self {
        let jewel_hsla = glint_tone(accent, dark);
        let jewel = hex(jewel_hsla);
        let alert = if dark { "#ef4444" } else { "#dc2626" }.to_string();
        let idle_led = if dark { "#9ca3b8" } else { "#6e7588" }.to_string();
        let cutout = if dark { "#17151c" } else { "#f3f3f6" }.to_string();

        if active {
            let hue = accent.h.rem_euclid(1.);
            let neutral = accent.s < 0.18;
            if dark {
                let s = if neutral { 0.10 } else { 0.36 };
                Self {
                    top: hex(hsla(hue, s, 0.31, 1.)),
                    bot: hex(hsla(hue, s * 0.85, 0.20, 1.)),
                    back: hex(hsla(hue, s * 0.72, 0.15, 1.)),
                    rim: jewel.clone(),
                    detail: hex(hsla(hue, s * 0.55, 0.74, 1.)),
                    cutout,
                    bright: "#f8f7fc".to_string(),
                    jewel,
                    alert,
                    idle_led,
                }
            } else {
                let s = if neutral { 0.12 } else { 0.42 };
                Self {
                    top: hex(hsla(hue, s, 0.91, 1.)),
                    bot: hex(hsla(hue, s * 0.88, 0.82, 1.)),
                    back: hex(hsla(hue, s * 0.75, 0.74, 1.)),
                    rim: jewel.clone(),
                    detail: hex(hsla(hue, s * 0.65, 0.36, 1.)),
                    cutout,
                    bright: "#18181f".to_string(),
                    jewel,
                    alert,
                    idle_led,
                }
            }
        } else if dark {
            Self {
                top: "#464351".to_string(),
                bot: "#2e2c36".to_string(),
                back: "#24222b".to_string(),
                rim: "#686478".to_string(),
                detail: "#9692a6".to_string(),
                cutout,
                bright: "#eceaf3".to_string(),
                jewel,
                alert,
                idle_led,
            }
        } else {
            Self {
                top: "#dbdde8".to_string(),
                bot: "#c0c4d4".to_string(),
                back: "#a9aec2".to_string(),
                rim: "#777c91".to_string(),
                detail: "#52566a".to_string(),
                cutout,
                bright: "#20212b".to_string(),
                jewel,
                alert,
                idle_led,
            }
        }
    }
}

/// Renders `emblem` as a standalone SVG sized to `px`×`px` device pixels.
pub(super) fn svg(px: u16, emblem: Emblem, accent: Hsla, dark: bool, active: bool) -> String {
    let p = Palette::new(accent, dark, active);
    let body = match emblem {
        Emblem::ThisPc => this_pc(&p),
        Emblem::Workspaces => workspaces(&p, active),
        Emblem::Search => search(&p),
        Emblem::Recent => recent(&p),
        Emblem::Gallery => gallery(&p),
        Emblem::Home => home(&p),
        Emblem::Desktop => desktop(&p),
        Emblem::Documents => documents(&p),
        Emblem::Downloads => downloads(&p),
        Emblem::Pictures => pictures(&p),
        Emblem::Music => music(&p, active),
        Emblem::Videos => videos(&p),
        Emblem::Drive {
            letter,
            system,
            nearly_full,
        } => drive(&p, letter, system, nearly_full, active),
        Emblem::Removable { nearly_full } => removable(&p, nearly_full, active),
        Emblem::Phone { nearly_full } => phone(&p, nearly_full, active),
        Emblem::Network => network(&p, dark),
        Emblem::Disc => disc(&p, accent, dark),
        Emblem::Wsl => wsl(&p),
        Emblem::Cloud => cloud(&p),
        Emblem::RecycleBin => recycle_bin(&p),
        Emblem::Plugins => plugins(&p),
        Emblem::Themes => themes(&p),
        Emblem::Settings => settings(&p),
    };
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{px}\" height=\"{px}\" viewBox=\"0 0 24 24\" fill=\"none\">\
         <defs><linearGradient id=\"b\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\">\
         <stop offset=\"0\" stop-color=\"{top}\"/><stop offset=\"1\" stop-color=\"{bot}\"/></linearGradient></defs>\
         {body}</svg>",
        top = p.top,
        bot = p.bot,
    )
}

fn this_pc(p: &Palette) -> String {
    format!(
        "<rect x=\"3.6\" y=\"3\" width=\"16.8\" height=\"18\" rx=\"3.4\" fill=\"url(#b)\"/>\
         <path d=\"M3.6 14.8h16.8v2.8a3.4 3.4 0 0 1-3.4 3.4H7a3.4 3.4 0 0 1-3.4-3.4Z\" fill=\"{back}\"/>\
         <path d=\"M4.2 14.8h15.6\" stroke=\"{rim}\" stroke-opacity=\".7\" stroke-width=\"1.1\"/>\
         <rect x=\"3.6\" y=\"3\" width=\"16.8\" height=\"18\" rx=\"3.4\" stroke=\"{rim}\" stroke-width=\"1.25\"/>\
         <rect x=\"8.2\" y=\"6.2\" width=\"3.2\" height=\"2.7\" rx=\".6\" fill=\"{detail}\" fill-opacity=\".9\"/>\
         <rect x=\"12.6\" y=\"6.2\" width=\"3.2\" height=\"2.7\" rx=\".6\" fill=\"{detail}\" fill-opacity=\".65\"/>\
         <rect x=\"8.2\" y=\"9.9\" width=\"3.2\" height=\"2.7\" rx=\".6\" fill=\"{detail}\" fill-opacity=\".65\"/>\
         <rect x=\"12.6\" y=\"9.9\" width=\"3.2\" height=\"2.7\" rx=\".6\" fill=\"{detail}\" fill-opacity=\".9\"/>\
         <rect x=\"8\" y=\"17\" width=\"8\" height=\"1.9\" rx=\".95\" fill=\"{jewel}\"/>",
        back = p.back,
        rim = p.rim,
        detail = p.detail,
        jewel = p.jewel,
    )
}

fn workspaces(p: &Palette, active: bool) -> String {
    let top_stroke = if active { &p.jewel } else { &p.rim };
    let mid_stroke = if active { &p.jewel } else { &p.detail };
    format!(
        "<path d=\"M3.4 15.8 12 20.2l8.6-4.4\" stroke=\"{detail}\" stroke-opacity=\".75\" stroke-width=\"1.55\" \
         stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\
         <path d=\"M3.4 12.2 12 16.6l8.6-4.4\" stroke=\"{mid_stroke}\" stroke-width=\"1.55\" \
         stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\
         <path d=\"M12 3.8 3.4 8.2 12 12.6l8.6-4.4Z\" fill=\"url(#b)\" stroke=\"{top_stroke}\" \
         stroke-width=\"1.25\" stroke-linejoin=\"round\"/>",
        detail = p.detail,
    )
}

fn search(p: &Palette) -> String {
    format!(
        "<path d=\"M15.6 15.6 20.4 20.4\" stroke=\"{rim}\" stroke-width=\"2.3\" stroke-linecap=\"round\"/>\
         <circle cx=\"10.6\" cy=\"10.6\" r=\"7\" fill=\"url(#b)\" stroke=\"{rim}\" stroke-width=\"1.3\"/>\
         <path d=\"M7.4 8.4a4.2 4.2 0 0 1 5.4-1\" stroke=\"{jewel}\" stroke-width=\"1.8\" stroke-linecap=\"round\"/>",
        rim = p.rim,
        jewel = p.jewel,
    )
}

fn recent(p: &Palette) -> String {
    format!(
        "<circle cx=\"12\" cy=\"12\" r=\"8.8\" fill=\"url(#b)\" stroke=\"{rim}\" stroke-width=\"1.25\"/>\
         <path d=\"M12 12V4.7A7.3 7.3 0 0 1 18.8 14.8Z\" fill=\"{jewel}\" fill-opacity=\".26\"/>\
         <path d=\"M12 5.4A6.6 6.6 0 0 1 18.1 14.5\" stroke=\"{jewel}\" stroke-width=\"1.7\" stroke-linecap=\"round\"/>\
         <path d=\"M12 7.4V12l3.1 1.8\" stroke=\"{bright}\" stroke-width=\"1.6\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\
         <circle cx=\"12\" cy=\"12\" r=\"1.4\" fill=\"{jewel}\"/>",
        rim = p.rim,
        jewel = p.jewel,
        bright = p.bright,
    )
}

fn gallery(p: &Palette) -> String {
    format!(
        "<rect x=\"2.8\" y=\"6.2\" width=\"12.4\" height=\"12.6\" rx=\"2.5\" transform=\"rotate(-7 2.8 6.2)\" \
         fill=\"{back}\" stroke=\"{rim}\" stroke-opacity=\".8\" stroke-width=\"1.15\"/>\
         <rect x=\"7.6\" y=\"4.4\" width=\"13.2\" height=\"14\" rx=\"2.8\" fill=\"{cutout}\"/>\
         <rect x=\"7.6\" y=\"4.4\" width=\"13.2\" height=\"14\" rx=\"2.8\" fill=\"url(#b)\" stroke=\"{rim}\" stroke-width=\"1.25\"/>\
         <path d=\"M14.2 7.6 17.5 11.4 14.2 15.2 10.9 11.4Z\" fill=\"{jewel}\"/>",
        back = p.back,
        rim = p.rim,
        cutout = p.cutout,
        jewel = p.jewel,
    )
}

fn home(p: &Palette) -> String {
    format!(
        "<path d=\"M3.4 10.6 12 3.4l8.6 7.2v8.2a2 2 0 0 1-2 2H5.4a2 2 0 0 1-2-2Z\" fill=\"url(#b)\" \
         stroke=\"{rim}\" stroke-width=\"1.25\" stroke-linejoin=\"round\"/>\
         <path d=\"M9.5 20.8v-5.6a2.5 2.5 0 0 1 5 0v5.6Z\" fill=\"{jewel}\"/>",
        rim = p.rim,
        jewel = p.jewel,
    )
}

fn desktop(p: &Palette) -> String {
    format!(
        "<path d=\"M9 20h6M12 16.6V20\" stroke=\"{rim}\" stroke-width=\"1.55\" stroke-linecap=\"round\"/>\
         <rect x=\"2.4\" y=\"3.8\" width=\"19.2\" height=\"12.8\" rx=\"2.6\" fill=\"url(#b)\" stroke=\"{rim}\" stroke-width=\"1.25\"/>\
         <rect x=\"6.4\" y=\"12.6\" width=\"11.2\" height=\"2.1\" rx=\"1.05\" fill=\"{jewel}\"/>",
        rim = p.rim,
        jewel = p.jewel,
    )
}

fn documents(p: &Palette) -> String {
    format!(
        "<path d=\"M5.4 3h8.3L19 8.3v11.1a2 2 0 0 1-2 2H7.4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z\" fill=\"url(#b)\" \
         stroke=\"{rim}\" stroke-width=\"1.25\" stroke-linejoin=\"round\"/>\
         <path d=\"M13.6 3v4.2a1.2 1.2 0 0 0 1.2 1.2H19Z\" fill=\"{jewel}\"/>\
         <path d=\"M8.5 13h7M8.5 16.4h4.5\" stroke=\"{detail}\" stroke-width=\"1.45\" stroke-linecap=\"round\"/>",
        rim = p.rim,
        jewel = p.jewel,
        detail = p.detail,
    )
}

fn downloads(p: &Palette) -> String {
    format!(
        "<path d=\"M3.4 14.4v3.4a2.7 2.7 0 0 0 2.7 2.7h11.8a2.7 2.7 0 0 0 2.7-2.7v-3.4h-3v2.5a1 1 0 0 1-1 1H7.4a1 1 0 0 1-1-1v-2.5Z\" \
         fill=\"url(#b)\" stroke=\"{rim}\" stroke-width=\"1.25\" stroke-linejoin=\"round\"/>\
         <path d=\"M12 3.6v9.8m0 0-3.8-3.7m3.8 3.7 3.8-3.7\" stroke=\"{jewel}\" stroke-width=\"2.2\" \
         stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
        rim = p.rim,
        jewel = p.jewel,
    )
}

fn pictures(p: &Palette) -> String {
    format!(
        "<rect x=\"2.6\" y=\"4\" width=\"18.8\" height=\"16\" rx=\"2.8\" fill=\"url(#b)\" stroke=\"{rim}\" stroke-width=\"1.25\"/>\
         <path d=\"M4 18.6 9.4 12.6l3.4 3.4 2.7-2.7 4.5 5.3Z\" fill=\"{back}\" stroke=\"{detail}\" \
         stroke-width=\"1.05\" stroke-linejoin=\"round\"/>\
         <circle cx=\"15.6\" cy=\"8.6\" r=\"2.1\" fill=\"{jewel}\"/>",
        rim = p.rim,
        back = p.back,
        detail = p.detail,
        jewel = p.jewel,
    )
}

fn music(p: &Palette, active: bool) -> String {
    let stem = if active { &p.jewel } else { &p.detail };
    format!(
        "<path d=\"M9.6 16.2V6.2a1.2 1.2 0 0 1 .95-1.17l8.2-1.7a1 1 0 0 1 1.25.97V14.4\" stroke=\"{stem}\" \
         stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\
         <path d=\"M9.6 8.8 20 6.6\" stroke=\"{stem}\" stroke-width=\"1.6\"/>\
         <ellipse cx=\"7.4\" cy=\"17.2\" rx=\"3\" ry=\"2.35\" fill=\"{jewel}\"/>\
         <ellipse cx=\"17.8\" cy=\"15.2\" rx=\"3\" ry=\"2.35\" fill=\"{jewel}\"/>",
        jewel = p.jewel,
    )
}

fn videos(p: &Palette) -> String {
    format!(
        "<rect x=\"2.6\" y=\"4\" width=\"18.8\" height=\"16\" rx=\"2.8\" fill=\"url(#b)\" stroke=\"{rim}\" stroke-width=\"1.25\"/>\
         <path d=\"M6.2 6.8h1.8M11.1 6.8h1.8M16 6.8h1.8\" stroke=\"{detail}\" stroke-width=\"1.35\" stroke-linecap=\"round\"/>\
         <path d=\"M10.1 10.1 15.7 13.1 10.1 16.1Z\" fill=\"{jewel}\" stroke=\"{jewel}\" stroke-width=\".8\" stroke-linejoin=\"round\"/>",
        rim = p.rim,
        detail = p.detail,
        jewel = p.jewel,
    )
}

fn drive(p: &Palette, letter: Option<char>, system: bool, nearly_full: bool, active: bool) -> String {
    let led = if nearly_full {
        &p.alert
    } else if active {
        &p.jewel
    } else {
        &p.idle_led
    };
    let halo = if nearly_full {
        format!(
            "<circle cx=\"17.4\" cy=\"18.2\" r=\"2.5\" fill=\"{alert}\" fill-opacity=\".28\"/>",
            alert = p.alert
        )
    } else {
        String::new()
    };
    let upper = match letter.and_then(letter_path) {
        Some(path) => {
            let right_mark = if system {
                // Subtle 2×2 system mark on the Windows OS drive.
                let mark = if active { &p.jewel } else { &p.detail };
                format!(
                    "<rect x=\"14.4\" y=\"6.2\" width=\"1.7\" height=\"1.7\" rx=\".35\" fill=\"{mark}\" fill-opacity=\".85\"/>\
                     <rect x=\"16.6\" y=\"6.2\" width=\"1.7\" height=\"1.7\" rx=\".35\" fill=\"{mark}\" fill-opacity=\".6\"/>\
                     <rect x=\"14.4\" y=\"8.4\" width=\"1.7\" height=\"1.7\" rx=\".35\" fill=\"{mark}\" fill-opacity=\".6\"/>\
                     <rect x=\"16.6\" y=\"8.4\" width=\"1.7\" height=\"1.7\" rx=\".35\" fill=\"{mark}\" fill-opacity=\".85\"/>"
                )
            } else {
                format!(
                    "<path d=\"M14.6 7.4h3.6M14.6 10.2h2.3\" stroke=\"{detail}\" stroke-opacity=\".65\" \
                     stroke-width=\"1.25\" stroke-linecap=\"round\"/>",
                    detail = p.detail,
                )
            };
            format!(
                "<g transform=\"translate(5.6 5.4) scale(1.12)\" stroke=\"{bright}\" stroke-width=\"1.55\" \
                 stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"{path}\"/></g>{right_mark}",
                bright = p.bright,
            )
        }
        None => format!(
            "<path d=\"M5.6 8.8h6.4\" stroke=\"{detail}\" stroke-width=\"1.45\" stroke-linecap=\"round\"/>\
             <circle cx=\"17.4\" cy=\"8.8\" r=\"1.1\" fill=\"{detail}\" fill-opacity=\".7\"/>",
            detail = p.detail,
        ),
    };
    format!(
        "<rect x=\"2.6\" y=\"2.6\" width=\"18.8\" height=\"18.8\" rx=\"3.4\" fill=\"url(#b)\"/>\
         <path d=\"M2.6 15h18.8v3a3.4 3.4 0 0 1-3.4 3.4H6a3.4 3.4 0 0 1-3.4-3.4Z\" fill=\"{back}\"/>\
         <path d=\"M3.2 15h17.6\" stroke=\"{rim}\" stroke-opacity=\".7\" stroke-width=\"1.1\"/>\
         <rect x=\"2.6\" y=\"2.6\" width=\"18.8\" height=\"18.8\" rx=\"3.4\" stroke=\"{rim}\" stroke-width=\"1.25\"/>\
         {upper}\
         <path d=\"M5.6 18.2h6.8\" stroke=\"{detail}\" stroke-opacity=\".72\" stroke-width=\"1.35\" stroke-linecap=\"round\"/>\
         {halo}\
         <circle cx=\"17.4\" cy=\"18.2\" r=\"1.45\" fill=\"{led}\"/>",
        back = p.back,
        rim = p.rim,
        detail = p.detail,
    )
}

/// The color of the status LED of what is plugged in.
fn led(p: &Palette, nearly_full: bool, active: bool) -> &str {
    if nearly_full {
        &p.alert
    } else if active {
        &p.jewel
    } else {
        &p.idle_led
    }
}

fn phone(p: &Palette, nearly_full: bool, active: bool) -> String {
    format!(
        "<rect x=\"6\" y=\"2.4\" width=\"12\" height=\"19.2\" rx=\"3\" fill=\"url(#b)\"/>\
         <path d=\"M6 5.8h12v10.4H6Z\" fill=\"{back}\"/>\
         <path d=\"M6.6 16.2h10.8\" stroke=\"{rim}\" stroke-opacity=\".7\" stroke-width=\"1.1\"/>\
         <rect x=\"6\" y=\"2.4\" width=\"12\" height=\"19.2\" rx=\"3\" stroke=\"{rim}\" stroke-width=\"1.25\"/>\
         <path d=\"M11 4.4h2\" stroke=\"{detail}\" stroke-width=\"1.1\" stroke-linecap=\"round\"/>\
         <rect x=\"9.4\" y=\"18\" width=\"5.2\" height=\"1.7\" rx=\".85\" fill=\"{led}\"/>",
        back = p.back,
        rim = p.rim,
        detail = p.detail,
        led = led(p, nearly_full, active),
    )
}

fn removable(p: &Palette, nearly_full: bool, active: bool) -> String {
    format!(
        "<rect x=\"7.5\" y=\"2.6\" width=\"9\" height=\"5.6\" rx=\"1.2\" fill=\"{back}\" stroke=\"{rim}\" stroke-width=\"1.2\"/>\
         <rect x=\"9.6\" y=\"4.4\" width=\"1.4\" height=\"1.8\" rx=\".3\" fill=\"{detail}\"/>\
         <rect x=\"13\" y=\"4.4\" width=\"1.4\" height=\"1.8\" rx=\".3\" fill=\"{detail}\"/>\
         <rect x=\"5.6\" y=\"7.8\" width=\"12.8\" height=\"13.6\" rx=\"2.8\" fill=\"url(#b)\" stroke=\"{rim}\" stroke-width=\"1.25\"/>\
         <path d=\"M9.2 12h5.6\" stroke=\"{detail}\" stroke-opacity=\".7\" stroke-width=\"1.35\" stroke-linecap=\"round\"/>\
         <circle cx=\"12\" cy=\"16.6\" r=\"1.5\" fill=\"{led}\"/>",
        back = p.back,
        rim = p.rim,
        detail = p.detail,
        led = led(p, nearly_full, active),
    )
}

fn network(p: &Palette, dark: bool) -> String {
    let link = if dark { "#5cc4f5" } else { "#0284c7" };
    format!(
        "<path d=\"M12 10.6v2.8\" stroke=\"{rim}\" stroke-width=\"1.6\"/>\
         <rect x=\"3\" y=\"3.4\" width=\"18\" height=\"7.2\" rx=\"2.2\" fill=\"url(#b)\" stroke=\"{rim}\" stroke-width=\"1.25\"/>\
         <rect x=\"3\" y=\"13.4\" width=\"18\" height=\"7.2\" rx=\"2.2\" fill=\"url(#b)\" stroke=\"{rim}\" stroke-width=\"1.25\"/>\
         <path d=\"M6.2 7h6.4M6.2 17h6.4\" stroke=\"{detail}\" stroke-width=\"1.35\" stroke-linecap=\"round\"/>\
         <circle cx=\"17.4\" cy=\"7\" r=\"1.3\" fill=\"{link}\"/>\
         <circle cx=\"17.4\" cy=\"17\" r=\"1.3\" fill=\"{link}\"/>",
        rim = p.rim,
        detail = p.detail,
    )
}

fn disc(p: &Palette, accent: Hsla, dark: bool) -> String {
    let sheen = hex(shade(glint_tone(accent, dark), if dark { 0.1 } else { -0.06 }, 0.));
    format!(
        "<circle cx=\"12\" cy=\"12\" r=\"8.8\" fill=\"url(#b)\" stroke=\"{rim}\" stroke-width=\"1.25\"/>\
         <path d=\"M7.4 7.4a6.6 6.6 0 0 1 6.9-1.7\" stroke=\"{sheen}\" stroke-width=\"1.7\" stroke-linecap=\"round\"/>\
         <circle cx=\"12\" cy=\"12\" r=\"3.1\" fill=\"{cutout}\" stroke=\"{rim}\" stroke-width=\"1.2\"/>",
        rim = p.rim,
        cutout = p.cutout,
    )
}

fn wsl(p: &Palette) -> String {
    format!(
        "<rect x=\"2.6\" y=\"4\" width=\"18.8\" height=\"16\" rx=\"3\" fill=\"url(#b)\" stroke=\"{rim}\" stroke-width=\"1.25\"/>\
         <path d=\"m7.1 9.4 3.4 2.6-3.4 2.6\" stroke=\"{bright}\" stroke-width=\"1.85\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\
         <rect x=\"12.4\" y=\"13.4\" width=\"4.8\" height=\"2.1\" rx=\".95\" fill=\"{jewel}\"/>",
        rim = p.rim,
        bright = p.bright,
        jewel = p.jewel,
    )
}

fn cloud(p: &Palette) -> String {
    format!(
        "<path d=\"M17.4 19.4H8.8a6.8 6.8 0 1 1 6.5-8.8h2.1a4.4 4.4 0 1 1 0 8.8Z\" fill=\"url(#b)\" \
         stroke=\"{rim}\" stroke-width=\"1.25\" stroke-linejoin=\"round\"/>\
         <path d=\"M8.8 16.2h8\" stroke=\"{jewel}\" stroke-width=\"1.7\" stroke-linecap=\"round\"/>",
        rim = p.rim,
        jewel = p.jewel,
    )
}

fn recycle_bin(p: &Palette) -> String {
    format!(
        "<path d=\"M9 6.6V5a1.4 1.4 0 0 1 1.4-1.4h3.2A1.4 1.4 0 0 1 15 5v1.6\" stroke=\"{rim}\" stroke-width=\"1.45\" stroke-linecap=\"round\"/>\
         <path d=\"M5.2 7.6h13.6l-1.3 11.4a2 2 0 0 1-2 1.8H8.5a2 2 0 0 1-2-1.8Z\" fill=\"url(#b)\" \
         stroke=\"{rim}\" stroke-width=\"1.25\" stroke-linejoin=\"round\"/>\
         <path d=\"M3.8 7.6h16.4\" stroke=\"{rim}\" stroke-width=\"1.6\" stroke-linecap=\"round\"/>\
         <path d=\"M9.8 11.2v6M14.2 11.2v6\" stroke=\"{cutout}\" stroke-width=\"1.55\" stroke-linecap=\"round\"/>",
        rim = p.rim,
        cutout = p.cutout,
    )
}

fn plugins(p: &Palette) -> String {
    format!(
        "<rect x=\"3.2\" y=\"4.2\" width=\"7.2\" height=\"7.2\" rx=\"1.7\" fill=\"url(#b)\" stroke=\"{rim}\" stroke-width=\"1.25\"/>\
         <rect x=\"3.2\" y=\"13.2\" width=\"7.2\" height=\"7.2\" rx=\"1.7\" fill=\"url(#b)\" stroke=\"{rim}\" stroke-width=\"1.25\"/>\
         <rect x=\"12.2\" y=\"13.2\" width=\"7.2\" height=\"7.2\" rx=\"1.7\" fill=\"url(#b)\" stroke=\"{rim}\" stroke-width=\"1.25\"/>\
         <rect x=\"13.6\" y=\"2.8\" width=\"7.2\" height=\"7.2\" rx=\"1.7\" fill=\"{jewel}\" stroke=\"{rim}\" stroke-width=\"1.25\"/>",
        rim = p.rim,
        jewel = p.jewel,
    )
}

fn themes(p: &Palette) -> String {
    format!(
        "<path d=\"M12 2.9a9.1 9.1 0 0 0-9.1 9.1 9.1 9.1 0 0 0 9.1 9.1c1.1 0 1.9-.8 1.9-1.9 0-.5-.2-.9-.5-1.3\
         -.3-.3-.5-.7-.5-1.2 0-1 .8-1.8 1.8-1.8h2.2a4.2 4.2 0 0 0 4.2-4.2C21.1 6.2 17 2.9 12 2.9Z\" \
         fill=\"url(#b)\" stroke=\"{rim}\" stroke-width=\"1.25\" stroke-linejoin=\"round\"/>\
         <circle cx=\"8.1\" cy=\"11.2\" r=\"1.45\" fill=\"{jewel}\"/>\
         <circle cx=\"10.9\" cy=\"7.3\" r=\"1.45\" fill=\"{bright}\"/>\
         <circle cx=\"15.7\" cy=\"8.1\" r=\"1.45\" fill=\"{detail}\"/>\
         <circle cx=\"8.9\" cy=\"16.2\" r=\"1.55\" fill=\"{cutout}\" stroke=\"{rim}\" stroke-width=\"1.1\"/>",
        rim = p.rim,
        jewel = p.jewel,
        bright = p.bright,
        detail = p.detail,
        cutout = p.cutout,
    )
}

fn settings(p: &Palette) -> String {
    format!(
        "<path d=\"M10.23 4.92L10.57 2.41 13.43 2.41 13.77 4.92A7.3 7.3 0 0 1 15.76 5.74L17.77 4.2 19.8 6.23 18.26 8.24\
         A7.3 7.3 0 0 1 19.08 10.23L21.59 10.57 21.59 13.43 19.08 13.77A7.3 7.3 0 0 1 18.26 15.76L19.8 17.77 17.77 19.8 15.76 18.26\
         A7.3 7.3 0 0 1 13.77 19.08L13.43 21.59 10.57 21.59 10.23 19.08A7.3 7.3 0 0 1 8.24 18.26L6.23 19.8 4.2 17.77 5.74 15.76\
         A7.3 7.3 0 0 1 4.92 13.77L2.41 13.43 2.41 10.57 4.92 10.23A7.3 7.3 0 0 1 5.74 8.24L4.2 6.23 6.23 4.2 8.24 5.74Z\" \
         fill=\"url(#b)\" stroke=\"{rim}\" stroke-width=\"1.25\" stroke-linejoin=\"round\"/>\
         <circle cx=\"12\" cy=\"12\" r=\"2.9\" fill=\"{jewel}\"/>",
        rim = p.rim,
        jewel = p.jewel,
    )
}

/// Pure-SVG geometric stroke paths for uppercase ASCII drive letters `A`–`Z` on a 4.8×6.2 grid.
/// Drawn as vector paths rather than `<text>` so rasterization stays instant, font-independent and crisp at 18px.
const fn letter_path(letter: char) -> Option<&'static str> {
    Some(match letter.to_ascii_uppercase() {
        'A' => "M0.2 6.2L2.4 0L4.6 6.2M0.9 4.3h3",
        'B' => "M0.4 0v6.2h2.5a1.55 1.55 0 0 0 0-3.1H0.4M0.4 0h2.2a1.55 1.55 0 0 1 0 3.1",
        'C' => "M4.5 1.2A2.4 2.4 0 0 0 2.5 0C1.1 0 0.2 1.2 0.2 3.1s0.9 3.1 2.3 3.1a2.4 2.4 0 0 0 2-1.2",
        'D' => "M0.4 0v6.2h1.8c1.5 0 2.4-1.2 2.4-3.1S3.7 0 2.2 0Z",
        'E' => "M4.4 0H0.4v6.2h4M0.4 3.1h3.2",
        'F' => "M4.4 0H0.4v6.2M0.4 3.1h3.2",
        'G' => "M4.5 1.1A2.4 2.4 0 0 0 2.5 0C1.1 0 0.2 1.2 0.2 3.1s0.9 3.1 2.3 3.1c1.1 0 2-0.6 2-1.7V3.3H2.6",
        'H' => "M0.4 0v6.2M4.4 0v6.2M0.4 3.1h4",
        'I' => "M1 0h2.8M2.4 0v6.2M1 6.2h2.8",
        'J' => "M3.8 0v4.3a1.8 1.8 0 0 1-3.4 0.7",
        'K' => "M0.4 0v6.2M4.4 0L0.8 3.2L4.4 6.2",
        'L' => "M0.6 0v6.2h3.8",
        'M' => "M0.2 6.2V0l2.2 3.6L4.6 0v6.2",
        'N' => "M0.4 6.2V0l4 6.2V0",
        'O' => "M2.4 0C1 0 0.2 1.2 0.2 3.1s0.8 3.1 2.2 3.1 2.2-1.2 2.2-3.1S3.8 0 2.4 0Z",
        'P' => "M0.4 6.2V0h2.4a1.7 1.7 0 0 1 0 3.4H0.4",
        'Q' => "M2.4 0C1 0 0.2 1.2 0.2 3.1s0.8 3.1 2.2 3.1 2.2-1.2 2.2-3.1S3.8 0 2.4 0ZM3.1 4.5l1.6 1.8",
        'R' => "M0.4 6.2V0h2.4a1.65 1.65 0 0 1 0 3.3H0.4M2.7 3.3l1.8 2.9",
        'S' => {
            "M4.2 1C3.9 0.3 3.2 0 2.3 0 1.2 0 0.4 0.6 0.4 1.5c0 1.8 4 1.2 4 3.1 0 1-0.9 1.6-2.1 1.6-1 0-1.7-0.3-2.1-1"
        }
        'T' => "M0.2 0h4.4M2.4 0v6.2",
        'U' => "M0.4 0v4a2 2 0 0 0 4 0V0",
        'V' => "M0.2 0l2.2 6.2L4.6 0",
        'W' => "M0.1 0l1.1 6.2 1.2-3.6 1.2 3.6L4.7 0",
        'X' => "M0.4 0l4 6.2M4.4 0l-4 6.2",
        'Y' => "M0.3 0l2.1 3.1L4.5 0M2.4 3.1v3.1",
        'Z' => "M0.4 0h4L0.4 6.2h4",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drive_letters_are_read_and_uppercased_from_roots_only() {
        assert_eq!(drive_letter("C:\\"), Some('C'));
        assert_eq!(drive_letter("d:\\Games"), Some('D'));
        assert_eq!(drive_letter("e:"), Some('E'));
        assert_eq!(drive_letter("\\\\wsl$\\Ubuntu"), None);
        assert_eq!(drive_letter("shell:RecycleBinFolder"), None);
        assert_eq!(drive_letter(""), None);
    }

    #[test]
    fn every_ascii_letter_has_a_vector_monogram() {
        for ch in 'A'..='Z' {
            assert!(letter_path(ch).is_some(), "{ch}");
            assert!(letter_path(ch.to_ascii_lowercase()).is_some(), "{ch}");
        }
        assert_eq!(letter_path('0'), None);
        assert_eq!(letter_path('é'), None);
    }

    #[test]
    fn jewel_tones_balance_luminance_in_both_themes() {
        let emerald = hsla(160. / 360., 0.84, 0.39, 1.);
        let indigo = hsla(239. / 360., 0.84, 0.67, 1.);
        let gray = hsla(215. / 360., 0.12, 0.50, 1.);
        // Dark mode keeps jewel highlights luminous; indigo rises slightly above emerald to match perceived brightness.
        let (em_dark, in_dark) = (glint_tone(emerald, true), glint_tone(indigo, true));
        assert!(in_dark.l > em_dark.l && em_dark.l >= 0.60, "{em_dark:?} {in_dark:?}");
        // Light mode pulls jewel ink down so it reads crisply on warm aluminum.
        let (em_light, in_light) = (glint_tone(emerald, false), glint_tone(indigo, false));
        assert!(em_light.l < 0.45 && in_light.l <= 0.52, "{em_light:?} {in_light:?}");
        assert!(glint_tone(gray, true).s <= 0.14);
    }

    #[test]
    fn drive_emblems_distinguish_letters_system_and_warning_state() {
        let accent = hsla(215. / 360., 0.16, 0.47, 1.);
        let c = svg(
            24,
            Emblem::Drive {
                letter: Some('C'),
                system: true,
                nearly_full: false,
            },
            accent,
            true,
            false,
        );
        let d = svg(
            24,
            Emblem::Drive {
                letter: Some('D'),
                system: false,
                nearly_full: false,
            },
            accent,
            true,
            false,
        );
        let full = svg(
            24,
            Emblem::Drive {
                letter: Some('E'),
                system: false,
                nearly_full: true,
            },
            accent,
            true,
            false,
        );
        assert_ne!(c, d);
        assert!(c.contains(letter_path('C').unwrap()));
        assert!(d.contains(letter_path('D').unwrap()));
        assert!(full.contains("#ef4444"), "nearly-full drive lights its warning LED");
        assert!(!d.contains("#ef4444"));
    }
}
