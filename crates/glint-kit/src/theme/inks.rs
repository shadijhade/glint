//! The window's colors by what they are for, for a drawing that names them so.

use super::{Tailwind, Tokens, as_color, of_color, palette, second, settled, style, told_apart_by};
use glint_model::style::{Color, Ink, Role, Style};
use gpui_kit::{App, Hsla};

/// Every color a drawing can name. Small and hashed, as a drawing's picture is kept by the colors it was made in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Inks([Color; Role::ALL.len()]);

impl Inks {
    /// The color `role` has.
    #[must_use]
    pub fn of(&self, role: Role) -> Color {
        self.0[role as usize]
    }

    /// The color `ink` is.
    #[must_use]
    pub fn color(&self, ink: Ink) -> Color {
        match ink {
            Ink::Of(role) => self.of(role),
            Ink::Is(color) => color,
        }
    }

    /// Those of a window of the colors `t`, dressed as `style` says, whose `second` color is that one.
    #[must_use]
    pub fn new(t: &Tokens, style: &Style, second: Color) -> Self {
        let hue = |own: Tailwind| {
            let tones = style.drawn.tones;
            as_color(palette::soften(told_apart_by(own.hsla(), t, style), tones, t.dark))
        };
        let mut inks = [Color::BLACK; Role::ALL.len()];
        for role in Role::ALL {
            inks[*role as usize] = match role {
                Role::Accent => as_color(t.primary),
                Role::Second => second,
                Role::Text => as_color(t.foreground),
                Role::Quiet => as_color(t.muted_foreground),
                Role::Folder => as_color(t.folder),
                Role::Window => as_color(t.chrome),
                Role::Sheet => as_color(t.background),
                Role::Panel => as_color(t.popover),
                Role::Red => hue(Tailwind::Red500),
                Role::Orange => hue(Tailwind::Orange500),
                Role::Yellow => hue(Tailwind::Yellow500),
                Role::Green => hue(Tailwind::Emerald500),
                Role::Teal => hue(if t.dark { Tailwind::Teal400 } else { Tailwind::Teal600 }),
                Role::Blue => hue(if t.dark { Tailwind::Blue400 } else { Tailwind::Blue600 }),
                Role::Purple => hue(Tailwind::Violet500),
                Role::Pink => hue(Tailwind::Pink500),
            };
        }
        Self(inks)
    }
}

/// The colors a drawing has on the part of the window that is being drawn, as they are once the theme has turned.
pub fn inks(cx: &App) -> Inks {
    Inks::new(settled(cx), style(cx), second(cx))
}

/// The color `ink` is on the part of the window that is being drawn.
pub fn ink(ink: Ink, cx: &App) -> Hsla {
    of_color(inks(cx).color(ink))
}
