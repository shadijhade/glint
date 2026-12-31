//! The colors of a theme that can be chosen, one for each part of the window and each thing in it.
//!
//! They are chosen for the light and for the dark theme apart. One that isn't chosen is Glint's own, or follows from those
//! that are; whatever is chosen, the theme keeps text readable on it (`glint_model::style`).

use crate::kit::prelude::*;
use crate::theme::{self, Ground, Region};
use crate::{art, state, t};
use glint_model::num::saturating_u16;
use glint_model::style::{Fill, Ink, Palette, Role};

macro_rules! paints {
    ($($(#[$doc:meta])* $paint:ident $slot:literal $kind:ident ($($at:ident).+) $label:expr, $hint:expr;)+) => {
        /// A color of the theme.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum Paint {
            $($(#[$doc])* $paint,)+
        }

        impl Paint {
            /// Every one.
            pub(crate) const ALL: &[Self] = &[$(Self::$paint,)+];

            /// Its element's name.
            pub(crate) const fn slot(self) -> &'static str {
                match self {
                    $(Self::$paint => $slot,)+
                }
            }

            pub(crate) fn label(self) -> SharedString {
                match self {
                    $(Self::$paint => $label,)+
                }
            }

            pub(crate) fn hint(self) -> Option<SharedString> {
                match self {
                    $(Self::$paint => $hint,)+
                }
            }

            /// What was chosen for it in `palette`.
            pub(crate) fn chosen(self, palette: &Palette) -> Option<Fill> {
                match self {
                    $(Self::$paint => paints!(@get $kind palette.$($at).+),)+
                }
            }

            /// Chooses `fill` for it, or nothing.
            pub(crate) fn choose(self, palette: &mut Palette, fill: Option<Fill>) {
                match self {
                    $(Self::$paint => paints!(@set $kind palette.$($at).+, fill),)+
                }
            }

            /// Whether it can go over from one color to another.
            pub(crate) const fn blends(self) -> bool {
                match self {
                    $(Self::$paint => paints!(@blends $kind),)+
                }
            }
        }
    };
    (@get blend $place:expr) => { $place };
    (@get plain $place:expr) => { $place.map(Fill::plain) };
    (@get flat $place:expr) => { $place.map(|fill| Fill::plain(fill.first())) };
    (@set blend $place:expr, $fill:expr) => { $place = $fill };
    (@set plain $place:expr, $fill:expr) => { $place = $fill.map(Fill::first) };
    (@set flat $place:expr, $fill:expr) => { $place = $fill.map(|fill| Fill::plain(fill.first())) };
    (@blends blend) => { true };
    (@blends plain) => { false };
    (@blends flat) => { false };
}

paints! {
    /// The window, behind everything.
    Window "color-window" blend (window) t!("Window color"), Some(t!("The title bar and the sidebar"));
    /// The title bar.
    Title "color-title" blend (title) t!("Title bar color"), None;
    /// The sidebar.
    Sidebar "color-sidebar" blend (sidebar) t!("Sidebar color"), None;
    /// What the files lie on.
    Sheet "color-sheet" blend (sheet) t!("File list color"), Some(t!("What the files lie on"));
    /// The head over the files.
    Head "color-head" blend (head) t!("Header color"), Some(t!("Behind the folder's name"));
    /// The toolbar.
    Toolbar "color-toolbar" blend (toolbar) t!("Toolbar color"), None;
    /// The preview pane.
    Preview "color-preview" blend (preview) t!("Preview color"), None;
    /// Menus and dialogs.
    Panel "color-panel" flat (panel) t!("Menu color"), Some(t!("Menus, dialogs and the toolbar"));
    /// Names, and all that is read.
    Text "color-text" plain (text) t!("Text color"), Some(t!("Names and everything else that is read"));
    /// Dates, sizes and hints.
    Quiet "color-quiet" plain (quiet) t!("Second text color"), Some(t!("Dates, sizes and hints"));
    /// What is chosen or on.
    Accent "color-accent" blend (accent) t!("Highlight color"), Some(t!("What is selected or on, in place of the accent color"));
    /// The mark on what is selected.
    Selection "color-selection" blend (selection) t!("Selection color"), Some(t!("Behind the files that are selected"));
    /// The lines between the parts.
    Line "color-line" flat (line) t!("Line color"), None;
    /// The bars that show how full a drive is.
    DriveBar "color-drive-bar" plain (drive_bar) t!("Drive bar color"), Some(t!("How full each drive is. One that is nearly full stays red"));
    /// Folders.
    Folder "color-folder" plain (folder) t!("Folder color"), Some(t!("The pictures of folders that have no color of their own"));
    /// The light behind the window.
    Glow "color-glow" blend (glow) t!("The light's own color"), None;
    /// The pattern on the window.
    Pattern "color-pattern" plain (pattern_color) t!("Pattern color"), None;
    /// What moves behind the window's parts.
    Weather "color-weather" plain (weather_color) t!("Weather color"), None;
    /// Cards of files, prints and shelves.
    Card "color-card" flat (card) t!("Card color"), Some(t!("Rows and tiles on cards, and shelves"));
    /// Red, wherever Glint has it.
    Red "color-red" plain (hues.red) t!("Red"), None;
    /// Orange.
    Orange "color-orange" plain (hues.orange) t!("Orange"), None;
    /// Yellow.
    Yellow "color-yellow" plain (hues.yellow) t!("Yellow"), None;
    /// Green.
    Green "color-green" plain (hues.green) t!("Green"), None;
    /// Teal.
    Teal "color-teal" plain (hues.teal) t!("Teal"), None;
    /// Blue.
    Blue "color-blue" plain (hues.blue) t!("Blue"), None;
    /// Purple.
    Purple "color-purple" plain (hues.purple) t!("Purple"), None;
    /// Pink.
    Pink "color-pink" plain (hues.pink) t!("Pink"), None;
}

impl Paint {
    /// The one that a theme's file calls so.
    pub(crate) fn named(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|paint| paint.name() == name)
    }

    /// What a theme's file calls it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::DriveBar => "driveBar",
            Self::Pattern => "patternColor",
            Self::Weather => "weatherColor",
            _ => self.slot().trim_start_matches("color-"),
        }
    }

    /// What the window has for it now, in the mode it is in.
    pub(crate) fn shown(self, cx: &App) -> Fill {
        let dress = theme::dress_in(theme::is_dark(cx), cx);
        let sheet = dress.of(Region::Sheet);
        let ground = |region: Region| fill_of(dress.of(region).ground);
        let plain = |color: Hsla| Fill::plain(theme::as_color(color));
        let ink = |role: Role| plain(theme::ink(Ink::Of(role), cx));
        // Some are see-through: what they are among the files, and not what they would be alone.
        let over = |color: Hsla| plain(sheet.background.blend(color));
        match self {
            Self::Window => ground(Region::Window),
            Self::Title => ground(Region::Title),
            Self::Sidebar => ground(Region::Rail),
            Self::Sheet => plain(sheet.background),
            Self::Head => ground(Region::Cover),
            Self::Toolbar => ground(Region::Bar),
            Self::Preview => ground(Region::Preview),
            Self::Panel => plain(sheet.popover),
            Self::Text => plain(sheet.foreground),
            Self::Quiet => plain(sheet.muted_foreground),
            Self::Accent => plain(sheet.primary),
            Self::Selection => over(theme::selected_mark(false, cx).over.middle()),
            Self::Line => over(sheet.stroke),
            // As the sidebar has it, which is always there.
            Self::DriveBar => {
                let rail = dress.of(Region::Rail);
                plain(rail.ground.middle().blend(CapacityTone::Quiet.fill(rail)))
            }
            Self::Folder => plain(sheet.folder),
            Self::Glow => {
                let (first, second) = theme::glow_colors(cx);
                Fill::plain(first).with_second((second != first).then_some(second))
            }
            Self::Pattern => theme::texture_color(cx).map_or_else(|| plain(sheet.foreground), Fill::plain),
            Self::Weather => plain(art::tints(theme::sky(cx).weather, cx)[0]),
            Self::Card => plain(dress.of(Region::Card).card),
            Self::Red => ink(Role::Red),
            Self::Orange => ink(Role::Orange),
            Self::Yellow => ink(Role::Yellow),
            Self::Green => ink(Role::Green),
            Self::Teal => ink(Role::Teal),
            Self::Blue => ink(Role::Blue),
            Self::Purple => ink(Role::Purple),
            Self::Pink => ink(Role::Pink),
        }
    }

    /// What it is now: as it was chosen, or as the window has it.
    pub(crate) fn now(self, cx: &App) -> Fill {
        let palette = state::settings(cx).style.palette(theme::is_dark(cx));
        self.chosen(palette).unwrap_or_else(|| self.shown(cx))
    }

    /// Puts `fill` in the theme of the mode Glint is in.
    pub(crate) fn put(self, fill: Option<Fill>, cx: &mut App) {
        let dark = theme::is_dark(cx);
        state::update(cx, |settings| self.choose(settings.style.palette_mut(dark), fill));
    }
}

/// The colors of a ground, as they are written.
fn fill_of(ground: Ground) -> Fill {
    let first = theme::as_color(ground.from);
    let second = theme::as_color(ground.to);
    let one = Fill::plain(first).with_second((second != first).then_some(second));
    one.with_angle(saturating_u16(ground.angle))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::style::Color;

    #[test]
    fn a_page_names_the_colors_as_a_theme_does() {
        let names: Vec<&str> = Paint::ALL.iter().map(|paint| paint.name()).collect();
        assert_eq!(names, glint_model::plugins::look::PAINTS);
        for paint in Paint::ALL {
            assert_eq!(Paint::named(paint.name()), Some(*paint));
        }
        assert_eq!(Paint::named("color-window"), None);
    }

    #[test]
    fn a_color_that_is_chosen_is_read_back_and_no_other_changes() {
        let fill = Fill::two(Color([1, 2, 3]), Color([4, 5, 6]), 90);
        for paint in Paint::ALL {
            let mut palette = Palette::default();
            paint.choose(&mut palette, Some(fill));
            let kept = if paint.blends() {
                fill
            } else {
                Fill::plain(fill.first())
            };
            assert_eq!(paint.chosen(&palette), Some(kept), "{paint:?}");
            let others = Paint::ALL.iter().filter(|other| *other != paint);
            for other in others {
                assert_eq!(other.chosen(&palette), None, "{other:?} after {paint:?}");
            }
            paint.choose(&mut palette, None);
            assert_eq!(palette, Palette::default());
        }
    }
}
