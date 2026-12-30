//! From the few colors a palette names to the ones a window needs, all of them readable.

use super::{Color, Fill, Palette};

/// How well text reads on what it is on, at the least (WCAG's AA for text of any size).
const TEXT: f64 = 4.5;
/// How well a sign or a large word does (WCAG's AA for those).
const SIGN: f64 = 3.;

/// What a mode has where a palette says nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usual {
    /// The window itself.
    pub window: Color,
    /// The sheet the files are on.
    pub sheet: Color,
    /// What floats.
    pub panel: Color,
    /// Text.
    pub text: Color,
    /// The accent: the person's own choice of it, when they made one.
    pub accent: Color,
}

/// What is written on a ground, each readable there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Written {
    /// Text.
    pub text: Color,
    /// Text that stands back.
    pub quiet: Color,
    /// The accent, which words are written in too.
    pub accent: Color,
    /// Folders, where the palette has a color for them.
    pub folder: Option<Color>,
}

/// The colors a window is drawn in. What the files are on and what floats are dark in the dark and light in the light, and
/// what is written on them reads on both. The window itself may be the other way round, with its own to be written on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colors {
    /// The window itself: the title bar and the sidebar.
    pub window: Fill,
    /// The sheet the files are on.
    pub sheet: Fill,
    /// What floats: menus, dialogs and the toolbar.
    pub panel: Fill,
    /// What is on the sheet and on what floats.
    pub on: Written,
    /// What is on the window itself. The same, where that is as dark or as light as they are.
    pub on_window: Written,
}

impl Palette {
    /// Whether it names no color, and everything is Glint's own.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Whether it names a ground or a color of text. One that names only the accent or the folders' color leaves the rest of
    /// a window as Glint has it.
    #[must_use]
    pub const fn has_grounds(&self) -> bool {
        self.window.is_some()
            || self.sheet.is_some()
            || self.panel.is_some()
            || self.text.is_some()
            || self.quiet.is_some()
    }

    /// The colors of a window in the `dark` or in the light, `usual` where the palette says nothing. `open`: the files are on
    /// the window itself.
    ///
    /// A ground that isn't named goes with one that is: naming the window's alone gives a sheet a step in front of it, as
    /// Glint's own is, and not the gray one Glint has.
    #[must_use]
    pub fn colors(&self, dark: bool, usual: &Usual, open: bool) -> Colors {
        // Toward the reader: lighter in the dark, and in the light the sheet is the paper.
        let front = Color::WHITE;
        let step = if dark { 0.04 } else { 0.6 };
        let window = self.window.or_else(|| {
            let sheet = self.sheet?.middle();
            Some(sheet.toward(Color::BLACK, if dark { 0.3 } else { 0.05 }).into())
        });
        let window = window.unwrap_or_else(|| usual.window.into());
        // A dark window round light files, or a light one round dark ones.
        let turned = !open && self.window.is_some() && window.is_dark() != dark;
        let window = window.map(|color| ground(color, dark != turned));
        let along = self.window.filter(|_| !turned);
        let sheet: Fill = match (self.sheet, along) {
            _ if open => window.middle().into(),
            (Some(sheet), _) => sheet,
            (None, Some(_)) => window.middle().toward(front, step).into(),
            (None, None) => usual.sheet.into(),
        };
        let sheet = sheet.map(|color| ground(color, dark));
        // What the sheet is told by, where it is of more colors than one.
        let paper = sheet.middle();
        let panel: Fill = match self.panel {
            Some(panel) => panel,
            None if along.is_some() || self.sheet.is_some() => {
                paper.toward(front, if dark { 0.05 } else { 0.5 }).into()
            }
            None => usual.panel.into(),
        };
        let panel = panel.map(|color| ground(color, dark));
        // The ground a text has the hardest time on: the lightest in the dark, the darkest in the light.
        let round = if turned { Vec::new() } else { window.extremes() };
        let hardest = [sheet.extremes(), panel.extremes(), round]
            .into_iter()
            .flatten()
            .reduce(|a, b| if (a.luminance() > b.luminance()) == dark { a } else { b })
            .unwrap_or(paper);
        let text = self.text.unwrap_or(usual.text).readable_on(hardest, TEXT);
        let quiet = self.quiet.unwrap_or_else(|| text.toward(paper, 0.36));
        let on = Written {
            text,
            quiet: quiet.readable_on(hardest, TEXT),
            accent: self.accent_or(usual.accent).readable_on(hardest, TEXT),
            folder: self.folder.map(|folder| on_all(folder, sheet, SIGN / 2.)),
        };
        Colors {
            window,
            sheet,
            panel,
            on,
            on_window: if turned {
                self.written_on(window, usual.accent)
            } else {
                on
            },
        }
    }

    /// What is written on `ground`, a part of the window with a color of its own: the palette's text where that reads there,
    /// and else what the ground asks for, with the palette's accent, or else `accent`.
    #[must_use]
    pub fn written_on(&self, ground: Fill, accent: Color) -> Written {
        let middle = ground.middle();
        let end = if ground.is_dark() { Color::WHITE } else { Color::BLACK };
        let own = self.text.filter(|text| ground.contrast(*text) >= TEXT);
        let text = own.unwrap_or_else(|| ground.readable(middle.toward(end, 0.92), TEXT));
        Written {
            text,
            quiet: ground.readable(text.toward(middle, 0.32), TEXT),
            accent: ground.readable(self.accent_or(accent), TEXT),
            folder: self.folder.map(|folder| ground.readable(folder, SIGN / 2.)),
        }
    }

    /// The accent, or the color it begins with, and `usual` where none is chosen.
    #[must_use]
    pub fn accent_or(&self, usual: Color) -> Color {
        self.accent.map_or(usual, Fill::first)
    }

    /// The colors the light behind the window goes between where it has its own, and the accent is `accent`.
    #[must_use]
    pub fn glow_or(&self, accent: Color) -> (Color, Color) {
        self.glow
            .unwrap_or_else(|| self.accent.unwrap_or_else(|| accent.into()))
            .ends()
    }

    /// The color a window has besides its accent, for a drawing in two: the one its light goes to, or its accent does. `None`
    /// where neither goes to another.
    #[must_use]
    pub fn second(&self) -> Option<Color> {
        self.accent
            .and_then(Fill::second)
            .or_else(|| self.glow.map(|glow| glow.ends().1))
    }
}

/// `color` as it reads on all of `ground`, at least as well as `least` asks.
fn on_all(color: Color, ground: Fill, least: f64) -> Color {
    if ground.is_plain() {
        color.readable_on(ground.first(), least)
    } else {
        ground.readable(color, least)
    }
}

/// `color` as a ground in the `dark` or in the light: as it is where text of that mode reads well on it, and else as much
/// darker or lighter as that takes. Without this a white sheet in a dark theme would leave no color text could have.
fn ground(color: Color, dark: bool) -> Color {
    // Enough for text that stands back to be told from text that doesn't.
    const ROOM: f64 = 9.;
    let (text, end) = if dark {
        (Color::WHITE, Color::BLACK)
    } else {
        (Color::BLACK, Color::WHITE)
    };
    (0..=20_u8)
        .map(|step| color.toward(end, f64::from(step) / 20.))
        .find(|ground| ground.contrast(text) >= ROOM)
        .unwrap_or(end)
}
