//! From a story of colors to the two palettes of a theme, each designed for its mode and tuned until everything reads.
//!
//! The grounds come first and everything else is tuned to them. Text, quiet text and the accent are brought to where
//! they read on every ground they are on by moving their lightness alone, so [`Palette::colors`] has nothing left to
//! correct and a hue stays the hue that was chosen.

use super::super::{Color, Fill, Hues, Palette, Role};
use super::dice::Dice;
use super::oklch::Oklch;
use super::story::{Cloth, Day, Night, Story, Tint};
use crate::num::{nearest_f64, saturating_u8};

/// How well text that stands back reads at the least (WCAG's contrast): a step more than has to be.
const QUIET: f64 = 5.;
/// How well the accent does, which words are written in too.
const ACCENT: f64 = 4.6;
/// How well a folder is told from what it is on.
const FOLDER: f64 = 1.6;
/// How well a color of files is.
const HUE: f64 = 1.5;

/// How light a color of each hue is where it glows most, from red on and every thirty degrees: a yellow has to be far
/// lighter than a blue to look as strong.
const GLOWS: [f64; 12] = [0.69, 0.67, 0.76, 0.84, 0.84, 0.79, 0.80, 0.80, 0.75, 0.70, 0.68, 0.68];

/// What the files, the window and what floats are on.
struct Grounds {
    /// The window itself.
    window: Fill,
    /// The sheet the files are on.
    sheet: Color,
    /// What floats.
    panel: Color,
    /// Whether the window is dark round light files, with colors of its own on it.
    turned: bool,
}

impl Grounds {
    /// The grounds of `lights` (the window's, the sheet's and the panel's) in `tint`, with `chromas` as much of it.
    fn even(tint: Oklch, lights: [f64; 3], chromas: [f64; 3]) -> Self {
        let [window, sheet, panel] = lights;
        let [in_window, in_sheet, in_panel] = chromas;
        Self {
            window: tint.colored(in_window).at(window).color().into(),
            sheet: tint.colored(in_sheet).at(sheet).color(),
            panel: tint.colored(in_panel).at(panel).color(),
            turned: false,
        }
    }

    /// Every one that text of the sheet's colors is on.
    fn under_text(&self) -> Vec<Color> {
        let mut all = vec![self.sheet, self.panel];
        if !self.turned {
            all.extend(<[Color; 2]>::from(self.window.ends()));
        }
        all
    }
}

/// Both palettes `story` makes: the light one, and the dark one.
pub(super) fn palettes(story: &Story, dice: &mut Dice) -> (Palette, Palette) {
    let day = dice.early(story.days).copied().unwrap_or(Day::Paper);
    let night = dice.early(story.nights).copied().unwrap_or(Night::Deep);
    let light = by_day(story, day, dice);
    let dark = by_night(story, night, dice);
    (written(story, &light, false, dice), written(story, &dark, true, dice))
}

/// The grounds of a `night`.
fn by_night(story: &Story, night: Night, dice: &mut Dice) -> Grounds {
    let tint = story.night.shade();
    let deeper = dice.between(-0.012, 0.014);
    let even = |lights: [f64; 3], chromas| Grounds::even(tint, lights.map(|light| light + deeper), chromas);
    match night {
        Night::Black => shaded(even([0.115, 0.16, 0.205], [0.6, 0.7, 0.85]), tint, dice),
        Night::Deep => shaded(even([0.17, 0.212, 0.26], [1., 0.95, 1.]), tint, dice),
        Night::Rich => shaded(even([0.235, 0.275, 0.325], [1.25, 1.15, 1.15]), tint, dice),
        Night::Inset => shaded(even([0.24, 0.185, 0.27], [1.1, 0.85, 1.1]), tint, dice),
        Night::Blend => {
            let far = story.second.shade();
            let foot = Oklch {
                chroma: (far.chroma * 0.62).clamp(0.05, 0.1),
                ..far
            };
            Grounds {
                window: Fill {
                    first: tint.colored(1.1).at(0.165 + deeper).color(),
                    second: Some(foot.at(0.31 + deeper).color()),
                    angle: way_down(dice),
                },
                ..even([0.2, 0.2, 0.25], [1., 0.95, 1.05])
            }
        }
    }
}

/// The grounds of a `day`.
fn by_day(story: &Story, day: Day, dice: &mut Dice) -> Grounds {
    let tint = story.day.shade();
    let even = |lights, chromas| Grounds::even(tint, lights, chromas);
    let bold = story.bold.unwrap_or(story.accent).shade();
    match day {
        Day::Paper => shaded(even([0.94, 0.981, 0.993], [1.15, 0.55, 0.35]), tint, dice),
        Day::White => shaded(even([0.965, 1., 1.], [1., 0., 0.]), tint, dice),
        Day::Tinted => shaded(even([0.9, 0.972, 0.99], [1.9, 0.7, 0.4]), tint, dice),
        Day::Inset => even([0.988, 0.952, 0.995], [0.5, 1.1, 0.3]),
        Day::Bold => Grounds {
            // Never so deep that a dark ink has a hard time on it.
            window: bold.at(glow_of(bold.hue).max(0.795)).color().into(),
            ..even([0.95, 0.988, 0.995], [1., 0.45, 0.3])
        },
        Day::Turned => Grounds {
            window: bold.colored(0.8).at(dice.between(0.29, 0.36)).color().into(),
            turned: true,
            ..even([0.95, 0.984, 0.994], [1., 0.5, 0.3])
        },
        Day::Blend => {
            let far = story.second.shade();
            let foot = Oklch {
                chroma: (far.chroma * 0.6).clamp(0.045, 0.085),
                ..far
            };
            Grounds {
                window: Fill {
                    first: tint.colored(1.5).at(0.94).color(),
                    second: Some(foot.at(0.885).color()),
                    angle: way_down(dice),
                },
                ..even([0.94, 0.98, 0.993], [1., 0.5, 0.3])
            }
        }
        Day::Chrome => even([0.862, 1., 0.905], [1.1, 0., 0.9]),
    }
}

/// `grounds`, whose window goes a little further into `tint` on its way down now and then: a wall in the light of a
/// lamp rather than a flat color.
fn shaded(grounds: Grounds, tint: Oklch, dice: &mut Dice) -> Grounds {
    if !dice.chance(38) {
        return grounds;
    }
    let own = Oklch::of(grounds.window.first);
    let turn = dice.between(-16., 16.);
    // Away from the sheet, or the two would be one where it ends.
    let is_under = own.light < Oklch::of(grounds.sheet).light;
    let light = own.light + if is_under { -0.03 } else { 0.03 };
    let far = Oklch::new(light, tint.chroma.max(own.chroma) * 1.25, tint.hue + turn);
    Grounds {
        window: Fill {
            second: Some(far.color()),
            angle: way_down(dice),
            ..grounds.window
        },
        ..grounds
    }
}

/// A way for a color to go to another: down, more or less.
fn way_down(dice: &mut Dice) -> u16 {
    const WAYS: [u16; 5] = [180, 160, 200, 135, 225];
    dice.early(&WAYS).copied().unwrap_or(Fill::DOWN)
}

/// How light a color of `hue` is where it glows most.
fn glow_of(hue: f64) -> f64 {
    let place = hue.rem_euclid(360.) / 30.;
    let before = saturating_u8(place.floor()) % 12;
    let share = place.fract();
    let light = |at: u8| GLOWS[usize::from(at % 12)];
    light(before) + (light(before + 1) - light(before)) * share
}

/// The palette of `story` on `grounds`.
fn written(story: &Story, grounds: &Grounds, dark: bool, dice: &mut Dice) -> Palette {
    let under = grounds.under_text();
    let accent = accent_on(story, &under, dark);
    let second = second_of(story, dark);
    let ink = ink_of(story, dark);
    let (text_from, quiet_from) = if dark { (0.94, 0.5) } else { (0.25, 0.64) };
    let folder = folder_on(story.folder, &under, dark);
    let palette = Palette {
        window: Some(grounds.window),
        sheet: Some(grounds.sheet),
        panel: Some(grounds.panel),
        text: Some(ink.at(text_from).reading_on(&under, dark, 8.5)),
        quiet: Some(ink.colored(1.3).at(quiet_from).reading_on(&under, dark, QUIET)),
        accent: Some(if story.flows {
            flow(accent, second, &under, dark, dice)
        } else {
            accent.into()
        }),
        selection: story.marker.map(|marker| {
            let marker = marker.shade();
            marker.at(if dark { 0.76 } else { 0.8 }).color().into()
        }),
        line: story
            .line
            .map(|line| line.shade().at(if dark { 0.42 } else { 0.8 }).color()),
        folder: Some(folder),
        hues: hues(story, &under, dark),
        ..Palette::default()
    };
    let palette = lit(palette, second, dark, dice);
    cut_out(palette, story, grounds, dark)
}

/// The accent of `story`, where it reads on all of `grounds`.
fn accent_on(story: &Story, grounds: &[Color], dark: bool) -> Color {
    let tint = story.accent_in(dark);
    let own = tint.shade();
    if tint.is_gray() {
        // Ink rather than a color.
        let light = if dark { 0.88 } else { 0.32 };
        return own.at(light).reading_on(grounds, dark, ACCENT);
    }
    if dark {
        return own.at(glow_of(own.hue)).reading_on(grounds, true, ACCENT);
    }
    // On paper the soft ones are deep, as inks are, and the loud ones as light as they can be and be read.
    let light = 0.42 + own.chroma * 0.75;
    let ink = if story.noon.is_some() { own } else { darkened(own) };
    ink.at(light).reading_on(grounds, false, ACCENT)
}

/// `color` as one that is to be dark: a dark yellow is mud, and one that leans to orange is bronze.
fn darkened(color: Oklch) -> Oklch {
    if (62. ..118.).contains(&color.hue) {
        color.leaning(50., 0.55, 40.)
    } else {
        color
    }
}

/// The second color of `story`: seen, and never read.
fn second_of(story: &Story, dark: bool) -> Color {
    let own = story.second.shade();
    let glow = glow_of(own.hue);
    own.at(if dark { glow - 0.03 } else { glow - 0.1 }).color()
}

/// What text is a shade of.
fn ink_of(story: &Story, dark: bool) -> Oklch {
    if let Some(ink) = story.ink {
        let own = ink.shade();
        return if dark { own } else { own.colored(0.7) };
    }
    let ground = story.night.shade();
    if dark {
        Oklch {
            chroma: (ground.chroma * 0.42).min(0.02),
            ..ground
        }
    } else {
        Oklch {
            chroma: ground.chroma.clamp(0.012, 0.055),
            ..ground
        }
    }
}

/// The accent on its way to the `second` color, which is brought so near that the same words read on both.
fn flow(accent: Color, second: Color, grounds: &[Color], dark: bool, dice: &mut Dice) -> Fill {
    const WAYS: [u16; 3] = [90, 135, 120];
    let (from, to) = (Oklch::of(accent), Oklch::of(second));
    let near = to.at(to.light.clamp(from.light - 0.08, from.light + 0.08));
    Fill {
        first: accent,
        second: Some(near.reading_on(grounds, dark, ACCENT)),
        angle: dice.pick(&WAYS).copied().unwrap_or(90),
    }
}

/// The color of folders in `tint` on `grounds`: as light as amber is in Glint, less for the hues that are deep.
fn folder_on(tint: Tint, grounds: &[Color], dark: bool) -> Color {
    let own = tint.shade();
    let glow = glow_of(own.hue);
    let light = if dark { glow - 0.02 } else { glow - 0.05 };
    own.at(light.min(0.8)).reading_on(grounds, dark, FOLDER)
}

/// What kinds of files are told apart by on `grounds`: eight hues, as strong as the story and a little of its color.
fn hues(story: &Story, grounds: &[Color], dark: bool) -> Hues {
    /// Each hue, how much chroma it has at the most, and how light it is in the dark and in the light.
    const PLAIN: [(f64, f64, f64, f64); 8] = [
        (24., 0.18, 0.69, 0.59),
        (52., 0.155, 0.76, 0.67),
        (88., 0.15, 0.84, 0.75),
        (148., 0.15, 0.77, 0.61),
        (192., 0.11, 0.79, 0.63),
        (254., 0.14, 0.72, 0.57),
        (300., 0.16, 0.71, 0.56),
        (352., 0.17, 0.74, 0.62),
    ];
    let (accent, vivid) = (story.accent_in(dark), nearest_f64(story.vivid) / 100.);
    let mut seen = story.seen.into_iter();
    let tuned = PLAIN.map(|(hue, chroma, by_night, by_day)| {
        let light = if dark { by_night } else { by_day };
        if let Some(seen) = seen.next().flatten() {
            return Some(seen.shade().at(light).reading_on(grounds, dark, HUE));
        }
        let own = Oklch::new(light, chroma * vivid, hue);
        // Toward the accent, as if its light fell on them, and never so far that one is taken for the next.
        let own = if accent.is_gray() {
            own
        } else {
            own.leaning(nearest_f64(accent.hue), 0.16, 8.)
        };
        Some(own.reading_on(grounds, dark, HUE))
    });
    let [red, orange, yellow, green, teal, blue, purple, pink] = tuned;
    Hues {
        red,
        orange,
        yellow,
        green,
        teal,
        blue,
        purple,
        pink,
    }
}

/// `palette` with the light behind the window coming another way, in its own colors.
pub(super) fn lit_again(palette: Palette, dark: bool, dice: &mut Dice) -> Palette {
    let second = palette.second().unwrap_or_else(|| {
        // It has one color. The one a third of the wheel on answers it and doesn't fight it.
        let accent = Oklch::of(palette.accent_or(Color::WHITE));
        accent.leaning(accent.hue + 100., 1., 180.).color()
    });
    lit(palette, second, dark, dice)
}

/// What the pattern of `palette` is drawn in, by what that color is for. None for the color of text.
pub(super) fn thread_of(palette: &Palette) -> Option<Role> {
    let color = palette.pattern_color?;
    Some(if palette.second() == Some(color) {
        Role::Second
    } else if palette.folder == Some(color) {
        Role::Folder
    } else {
        Role::Accent
    })
}

/// `palette` with its pattern drawn in `thread`.
pub(super) fn threaded(palette: Palette, thread: Option<Role>) -> Palette {
    let pattern_color = thread.and_then(|role| match role {
        Role::Second => palette.second(),
        Role::Folder => palette.folder,
        _ => palette.accent.map(|accent| accent.first),
    });
    Palette {
        pattern_color,
        ..palette
    }
}

/// `palette` with the colors of the light behind the window: from its accent to the `second` one.
fn lit(palette: Palette, second: Color, dark: bool, dice: &mut Dice) -> Palette {
    const WAYS: [u16; 5] = [90, 135, 45, 180, 120];
    /// How much color a window has at the least that is one, and not only tinted.
    const BOLD: f64 = 0.09;
    let accent = Oklch::of(palette.accent_or(second));
    let window = palette.window.map(|window| Oklch::of(window.first));
    let first = match window {
        // Another light on a yellow window would only be a stain.
        Some(window) if !dark && window.light > 0.7 && window.chroma > BOLD => {
            window.leaning(accent.hue, 1., 10.).at(window.light + 0.05)
        }
        // By day a light is lighter than an ink is.
        _ => accent.at(if dark { accent.light.min(0.72) } else { 0.82 }),
    };
    Palette {
        glow: Some(Fill {
            first: first.color(),
            second: Some(second),
            angle: dice.pick(&WAYS).copied().unwrap_or(90),
        }),
        ..palette
    }
}

/// `palette` with the parts of the window that `story` cuts from another cloth.
fn cut_out(palette: Palette, story: &Story, grounds: &Grounds, dark: bool) -> Palette {
    let of = |cloth| fill_of(cloth, &palette, story, grounds, dark);
    let parts = story.parts;
    Palette {
        title: of(parts.title),
        sidebar: of(parts.sidebar),
        preview: of(parts.preview),
        head: of(parts.head),
        toolbar: of(parts.toolbar),
        ..palette
    }
}

/// The fill a part of the window has that is cut from `cloth`. None for the window's own.
fn fill_of(cloth: Cloth, palette: &Palette, story: &Story, grounds: &Grounds, dark: bool) -> Option<Fill> {
    let breath = |tint: Tint| {
        let own = tint.shade();
        let (light, most) = if dark { (0.255, 0.05) } else { (0.925, 0.05) };
        let soft = Oklch {
            chroma: (own.chroma * 0.45).min(most),
            ..own
        };
        Fill::plain(soft.at(light).color())
    };
    let loud = |tint: Tint| {
        let own = tint.shade();
        let own = if dark {
            darkened(own).at(0.4)
        } else {
            own.at(glow_of(own.hue).max(0.795))
        };
        Fill::plain(own.color())
    };
    let accent = palette.accent_or(grounds.sheet);
    Some(match cloth {
        Cloth::Same => return None,
        Cloth::Deeper => grounds.window.map(|color| {
            let own = Oklch::of(color);
            own.at((own.light - if dark { 0.035 } else { 0.04 }).max(0.05)).color()
        }),
        Cloth::Pale => breath(story.second),
        Cloth::Warm => breath(story.folder),
        Cloth::Flow => {
            let (from, to) = (Oklch::of(accent), story.second.shade());
            let (first, second) = if dark {
                (from.light, from.light + 0.04)
            } else {
                (0.36, 0.545)
            };
            Fill {
                first: from.at(first).color(),
                second: Some(to.at(second).color()),
                angle: 90,
            }
        }
        Cloth::Second => loud(story.second),
        Cloth::Bold => loud(story.bold.unwrap_or(story.accent)),
        Cloth::Ink => {
            let ink = ink_of(story, dark);
            ink.at(if dark { 0.08 } else { 0.24 }).color().into()
        }
    })
}
