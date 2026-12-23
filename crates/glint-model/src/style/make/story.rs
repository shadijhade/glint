//! A story of colors: which hues a palette is made of and what each of them is for, before anything is tuned.

use super::dice::Dice;
use super::oklch::Oklch;
use crate::num::{nearest_f64, saturating_u16};

/// A hue in degrees, and how much of it there is, in thousandths of [`Oklch::chroma`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Tint {
    /// Which color, in degrees round the wheel.
    pub hue: u16,
    /// How much of it: 0 is a gray, 60 a soft color and 200 a loud one.
    pub chroma: u16,
}

/// The tint of `hue` with `chroma` of it.
pub(super) const fn tint(hue: u16, chroma: u16) -> Tint {
    Tint { hue, chroma }
}

impl Tint {
    /// The tint of `color`, whatever its lightness is.
    pub(super) fn of(color: Oklch) -> Self {
        Self {
            hue: saturating_u16(color.hue.round()) % 360,
            chroma: saturating_u16((color.chroma * 1000.).round()),
        }
    }

    /// It as a color, in the middle between black and white.
    pub(super) fn shade(self) -> Oklch {
        Oklch::new(0.5, nearest_f64(self.chroma) / 1000., nearest_f64(self.hue))
    }

    /// Whether it is a gray to the eye.
    pub(super) const fn is_gray(self) -> bool {
        self.chroma < 40
    }
}

/// How the grounds stand to each other in the dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Night {
    /// A window that is nearly black, and a sheet a step in front of it.
    Black,
    /// Deep, with the color of the ground plain to see.
    Deep,
    /// Dusk more than night: a dark that is a color.
    Rich,
    /// The sheet is darker than the window, like a page let into a frame.
    Inset,
    /// The window goes from the ground to the second color.
    Blend,
}

/// How the grounds stand to each other in the light.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Day {
    /// Tinted paper on a desk a little darker.
    Paper,
    /// A white sheet on something nearly white.
    White,
    /// A window whose color is plain to see, round paper.
    Tinted,
    /// The sheet is darker than the window: gray paper in a white frame.
    Inset,
    /// A window in full color round white paper.
    Bold,
    /// A dark window round light files.
    Turned,
    /// The window goes from the ground to the second color, both pale.
    Blend,
    /// The gray of old machines, with a white sheet.
    Chrome,
}

/// What a part of the window is cut from, where that isn't what the window is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Cloth {
    /// The same as the window.
    Same,
    /// The window's own, a step darker.
    Deeper,
    /// A breath of the second color.
    Pale,
    /// A breath of the color of folders.
    Warm,
    /// The accent, on its way to the second color.
    Flow,
    /// The second color, plain.
    Second,
    /// The color of a bold window.
    Bold,
    /// The color of text.
    Ink,
}

/// What the parts of the window are cut from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Parts {
    /// The title bar.
    pub title: Cloth,
    /// The sidebar.
    pub sidebar: Cloth,
    /// The preview pane.
    pub preview: Cloth,
    /// The head, where it has a cover of color.
    pub head: Cloth,
    /// The toolbar, where it has a fill.
    pub toolbar: Cloth,
}

impl Parts {
    /// The window's own color for all of them.
    pub(super) const PLAIN: Self = Self {
        title: Cloth::Same,
        sidebar: Cloth::Same,
        preview: Cloth::Same,
        head: Cloth::Same,
        toolbar: Cloth::Same,
    };
}

/// The colors of a theme and what they are for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Story {
    /// The ground in the dark. Text is a dark ink of it in the light.
    pub night: Tint,
    /// The ground in the light.
    pub day: Tint,
    /// What carries the theme: what is chosen or on.
    pub accent: Tint,
    /// What answers it: in scenes, in the light behind the window and in what goes from one color to another.
    pub second: Tint,
    /// Folders.
    pub folder: Tint,
    /// The accent in the light, where that is another: a yellow that glows by night is mud on paper.
    pub noon: Option<Tint>,
    /// Text, where it isn't a shade of the ground.
    pub ink: Option<Tint>,
    /// The window where it is bold, or dark round light files. The accent where none is chosen.
    pub bold: Option<Tint>,
    /// What marks what is selected, where the accent doesn't.
    pub marker: Option<Tint>,
    /// The lines between the parts, where they have a color.
    pub line: Option<Tint>,
    /// The nights it goes with, the likeliest first.
    pub nights: &'static [Night],
    /// The days it goes with, the likeliest first.
    pub days: &'static [Day],
    /// How strong the colors are that files are told apart by, in percent.
    pub vivid: u8,
    /// Whether the accent goes to the second color.
    pub flows: bool,
    /// What the parts of the window are cut from.
    pub parts: Parts,
    /// The colors that files are told apart by, where a picture has some of its own.
    pub seen: Seen,
    /// Whether its colors stay what they are, as those of a picture do.
    pub exact: bool,
}

/// The story of these five, which most say enough with.
pub(super) const fn story(night: Tint, day: Tint, accent: Tint, second: Tint, folder: Tint) -> Story {
    Story {
        night,
        day,
        accent,
        second,
        folder,
        noon: None,
        ink: None,
        bold: None,
        marker: None,
        line: None,
        nights: &[Night::Deep, Night::Inset],
        days: &[Day::Paper, Day::Tinted],
        vivid: 100,
        flows: false,
        parts: Parts::PLAIN,
        seen: [None; 8],
        exact: false,
    }
}

impl Story {
    /// The accent in the `dark` or in the light.
    pub(super) fn accent_in(&self, dark: bool) -> Tint {
        if dark {
            self.accent
        } else {
            self.noon.unwrap_or(self.accent)
        }
    }

    /// Its colors, for another story to be told in.
    pub(super) const fn tints(&self) -> Tints {
        Tints {
            noon: self.noon,
            bold: self.bold,
            marker: self.marker,
            nights: self.nights,
            days: self.days,
            vivid: Some(self.vivid),
            flows: self.flows,
            ..tints(self.night, self.day, self.accent, self.second, self.folder)
        }
    }

    /// This, a little further round the wheel and with a little more or less color, all of it together: another telling
    /// of the same story. As it is, where its colors are a picture's.
    pub(super) fn told_again(self, dice: &mut Dice) -> Self {
        if self.exact {
            return self;
        }
        let turn = dice.between(-9., 9.);
        let more = dice.between(0.88, 1.14);
        let mut again = |of: Tint, most: f64| {
            let hue = nearest_f64(of.hue) + (turn + dice.between(-4., 4.)) * most;
            Tint {
                hue: saturating_u16(hue.round().rem_euclid(360.)) % 360,
                chroma: saturating_u16((nearest_f64(of.chroma) * more).round()),
            }
        };
        Self {
            night: again(self.night, 1.),
            day: again(self.day, 1.),
            accent: again(self.accent, 0.8),
            second: again(self.second, 1.),
            folder: again(self.folder, 0.8),
            noon: self.noon.map(|noon| again(noon, 0.6)),
            ink: self.ink.map(|ink| again(ink, 0.5)),
            bold: self.bold.map(|bold| again(bold, 0.6)),
            marker: self.marker.map(|marker| again(marker, 0.4)),
            line: self.line.map(|line| again(line, 0.5)),
            ..self
        }
    }
}

/// What a picture has of red, orange, yellow, green, teal, blue, purple and pink, where it has something like them.
pub(super) type Seen = [Option<Tint>; 8];

/// The colors that words or a picture ask for. How the grounds stand to each other and what the parts of the window are
/// cut from is told by the family, where nothing is said of it here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Tints {
    /// The ground in the dark.
    pub night: Tint,
    /// The ground in the light.
    pub day: Tint,
    /// What carries the theme.
    pub accent: Tint,
    /// What answers it.
    pub second: Tint,
    /// Folders.
    pub folder: Tint,
    /// The accent in the light, where that is another.
    pub noon: Option<Tint>,
    /// The window where it is bold, or dark round light files. The accent where none is chosen.
    pub bold: Option<Tint>,
    /// What marks what is selected, where the accent doesn't.
    pub marker: Option<Tint>,
    /// The nights they go with. Those of the family where there are none.
    pub nights: &'static [Night],
    /// The days they go with. Those of the family where there are none.
    pub days: &'static [Day],
    /// How strong the colors are that files are told apart by, in percent.
    pub vivid: Option<u8>,
    /// Whether the accent goes to the second color, whatever the family has.
    pub flows: bool,
    /// The colors that files are told apart by, where a picture has some of its own.
    pub seen: Seen,
    /// Whether they stay what they are, as those of a picture do.
    pub exact: bool,
}

/// These five, with all else as the family has it.
pub(super) const fn tints(night: Tint, day: Tint, accent: Tint, second: Tint, folder: Tint) -> Tints {
    Tints {
        night,
        day,
        accent,
        second,
        folder,
        noon: None,
        bold: None,
        marker: None,
        nights: &[],
        days: &[],
        vivid: None,
        flows: false,
        seen: [None; 8],
        exact: false,
    }
}

impl Tints {
    /// These with `noon` for the accent in the light.
    pub(super) const fn noon(self, noon: Tint) -> Self {
        Self {
            noon: Some(noon),
            ..self
        }
    }

    /// These with a window in `bold`, where that is a color in full.
    pub(super) const fn window(self, bold: Tint) -> Self {
        Self {
            bold: Some(bold),
            ..self
        }
    }

    /// These on grounds that stand to each other as `nights` and `days` say. As the family has it, where one is empty.
    pub(super) const fn on(self, nights: &'static [Night], days: &'static [Day]) -> Self {
        Self { nights, days, ..self }
    }

    /// These with the colors that files are told apart by as strong as `vivid` says.
    pub(super) const fn vivid(self, vivid: u8) -> Self {
        Self {
            vivid: Some(vivid),
            ..self
        }
    }

    /// These with an accent that goes to the second color.
    pub(super) const fn flowing(self) -> Self {
        Self { flows: true, ..self }
    }

    /// The story these are as a family tells it that has `own` for one of its stories: in these colors, with the
    /// grounds, the cloths, the lines and the glowing text of that one. What has no color has none in its text either.
    pub(super) fn told_as(&self, own: &Story) -> Story {
        /// How much color text has at the least that glows rather than being tinted.
        const GLOWS: u16 = 40;
        let (night, day) = (self.nights.is_empty(), self.days.is_empty());
        Story {
            night: self.night,
            day: self.day,
            accent: self.accent,
            second: self.second,
            folder: self.folder,
            noon: self.noon,
            ink: own.ink.filter(|_| !self.accent.is_gray()).map(|ink| Tint {
                hue: if ink.chroma > GLOWS {
                    self.accent.hue
                } else {
                    self.night.hue
                },
                ..ink
            }),
            bold: self.bold,
            marker: self.marker,
            line: own.line.map(|line| Tint {
                hue: self.accent.hue,
                ..line
            }),
            nights: if night { own.nights } else { self.nights },
            days: if day { own.days } else { self.days },
            vivid: self.vivid.unwrap_or(own.vivid),
            flows: self.flows || own.flows,
            parts: own.parts,
            seen: self.seen,
            exact: self.exact,
        }
    }
}
