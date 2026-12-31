//! The colors of a map of the disk: what its kinds of files, its ages and what became of its files are told apart by.

use super::make::oklch::Oklch;
use super::{Color, choice};
use crate::english;
use crate::file_types::{TYPE_GROUPS, TypeGroup};
use crate::num::{nearest_f64, saturating_u8};
use serde::{Deserialize, Serialize};

choice! {
    /// What colors a map of the disk has, where it tells kinds of files apart. The neon ones and the pastel ones are those
    /// of its other colors, too: what tells ages apart keeps its hue in them.
    TreemapTone {
        /// Each kind its own, as Glint has them.
        Kinds "kinds" english!("Each kind its own"),
        /// Hues evenly round the wheel from the accent, all as light and as strong as each other.
        Harmonic "harmonic" english!("In harmony with the accent"),
        /// Shades of the accent alone, the strongest for the kind that takes up the most.
        Monochrome "monochrome" english!("Shades of the accent"),
        /// As strong as a screen has them.
        Neon "neon" english!("Neon"),
        /// Light and soft.
        Pastel "pastel" english!("Pastel"),
        /// From red for the kind that takes up the most to blue for the one that takes up the least, as a map of heat.
        Thermal "thermal" english!("By heat"),
    } default Kinds
}

/// The colors of a map of the disk in a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapTones {
    /// What the theme has chosen for them.
    pub tone: TreemapTone,
    /// The window's accent.
    pub accent: Color,
    /// Whether the window is dark.
    pub dark: bool,
}

/// Where a kind of file stands among those of a map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rank {
    /// How many kinds take up more.
    pub at: usize,
    /// How many kinds there are.
    pub of: usize,
}

impl Rank {
    /// How far it is from the one that takes up the most, at 0, to the one that takes up the least, at 1.
    fn share(self) -> f64 {
        let last = self.of.saturating_sub(1).max(1);
        nearest_f64(self.at.min(last)) / nearest_f64(last)
    }
}

/// How well a tile is told from what is written on it, at the least (WCAG's contrast). That is a little see-through.
const READ: f64 = 5.2;

/// The color with this `hue` in degrees, and this much `strength` and `light` in percent.
fn hsl(hue: f64, strength: f64, light: f64) -> Color {
    let (strength, light) = (strength.clamp(0., 100.) / 100., light.clamp(0., 100.) / 100.);
    let most = strength * light.min(1. - light);
    let part = |turn: f64| {
        let at = (turn + hue / 30.).rem_euclid(12.);
        let color = light - most * (at - 3.).min(9. - at).clamp(-1., 1.);
        saturating_u8((color * 255.).round())
    };
    Color([part(0.), part(8.), part(4.)])
}

impl MapTones {
    /// How light a tile is, in percent, where each kind has a color of its own.
    #[must_use]
    pub const fn lightness(self) -> f64 {
        if self.dark { 43. } else { 63. }
    }

    /// Whether what is written on the tiles is dark: in the light, and wherever the tiles are light themselves.
    #[must_use]
    pub const fn are_light(self) -> bool {
        !self.dark || matches!(self.tone, TreemapTone::Neon | TreemapTone::Pastel)
    }

    /// `fill` as what is written on it can be read.
    fn legible(self, fill: Color) -> Color {
        let ink = if self.are_light() { Color::BLACK } else { Color::WHITE };
        fill.readable_on(ink, READ)
    }

    /// A color that tells by its `hue` what it is of, as strong as `sat` in percent. A gray stays one.
    fn of_hue(self, hue: f64, sat: f64) -> Color {
        let is_gray = sat < 15.;
        match self.tone {
            TreemapTone::Neon if is_gray => hsl(hue, sat, 72.),
            TreemapTone::Neon => self.legible(hsl(hue, 100., 58.)),
            TreemapTone::Pastel if is_gray => hsl(hue, sat, 80.),
            TreemapTone::Pastel => self.legible(hsl(hue, 62., 81.)),
            _ => hsl(hue, sat, self.lightness()),
        }
    }

    /// The color of an age, or of what became of a file, which its hue tells.
    #[must_use]
    pub fn band(self, group: &TypeGroup) -> Color {
        self.of_hue(nearest_f64(group.hue), nearest_f64(group.sat))
    }

    /// The color of a kind of file that stands at `rank` in the map.
    #[must_use]
    pub fn kind(self, group: &TypeGroup, rank: Rank) -> Color {
        let accent = Oklch::of(self.accent);
        match self.tone {
            TreemapTone::Kinds | TreemapTone::Neon | TreemapTone::Pastel => self.band(group),
            TreemapTone::Harmonic => {
                // Two that follow each other in the list are far apart on the wheel.
                const STEP: usize = 5;
                let groups = TYPE_GROUPS.all();
                let at = groups.iter().position(|one| *one == group).unwrap_or_default();
                let turn = nearest_f64(at * STEP % groups.len()) / nearest_f64(groups.len());
                let light = if self.dark { 0.52 } else { 0.76 };
                let strength = accent.strength().clamp(0.4, 0.85);
                self.legible(Oklch::of_strength(light, (accent.hue + turn * 360.).rem_euclid(360.), strength).color())
            }
            TreemapTone::Monochrome => {
                let share = rank.share();
                let light = if self.dark {
                    0.56 - 0.24 * share
                } else {
                    0.7 + 0.2 * share
                };
                let strength = accent.strength() * (1. - 0.55 * share);
                self.legible(Oklch::of_strength(light, accent.hue, strength).color())
            }
            TreemapTone::Thermal => self.legible(hsl(4. + 218. * rank.share(), 74., self.lightness())),
        }
    }

    /// The color of a file of a type that nobody listed, whose ending gives it a `hue` of its own, where the kind of all
    /// such files stands at `rank`.
    #[must_use]
    pub fn unlisted(self, hue: u32, rank: Rank) -> Color {
        let hue = nearest_f64(hue);
        match self.tone {
            TreemapTone::Kinds => hsl(hue, 22., self.lightness()),
            TreemapTone::Neon => hsl(hue, 45., 72.),
            TreemapTone::Pastel => hsl(hue, 30., 84.),
            _ => self.kind(&TYPE_GROUPS.other, rank),
        }
    }

    /// The color of a folder that is drawn whole.
    #[must_use]
    pub fn folder(self) -> Color {
        let is_light = self.are_light();
        match self.tone {
            TreemapTone::Monochrome => {
                let accent = Oklch::of(self.accent);
                let light = if is_light { 0.8 } else { 0.4 };
                Oklch::of_strength(light, accent.hue, accent.strength().min(0.12)).color()
            }
            _ if is_light => hsl(38., 24., 70.),
            _ => hsl(38., 16., 33.),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PINK: Color = Color([0xff, 0x4d, 0x8d]);

    fn tones(tone: TreemapTone, dark: bool) -> MapTones {
        MapTones {
            tone,
            accent: PINK,
            dark,
        }
    }

    /// The colors of all kinds in a map that has every one of them, the first in the list taking up the most.
    fn kinds(tones: MapTones) -> Vec<Color> {
        let groups = TYPE_GROUPS.all();
        let of = groups.len();
        let kinds = groups.iter().enumerate();
        kinds.map(|(at, group)| tones.kind(group, Rank { at, of })).collect()
    }

    fn hue(color: Color) -> f64 {
        Oklch::of(color).hue
    }

    #[test]
    fn a_map_of_the_disk_has_glints_colors_until_others_are_chosen() {
        assert_eq!(TreemapTone::default(), TreemapTone::Kinds);
        assert_eq!(
            serde_json::from_str::<TreemapTone>(r#""thermal""#).unwrap(),
            TreemapTone::Thermal
        );
        let images = &TYPE_GROUPS.images;
        let rank = Rank { at: 3, of: 5 };
        let dark = tones(TreemapTone::Kinds, true);
        assert_eq!(dark.kind(images, rank), hsl(199., 78., 43.));
        assert_eq!(dark.unlisted(97, rank), hsl(97., 22., 43.));
        assert_eq!(dark.folder(), hsl(38., 16., 33.));
        let light = tones(TreemapTone::Kinds, false);
        assert_eq!(light.kind(images, rank), hsl(199., 78., 63.));
        assert_eq!(light.folder(), hsl(38., 24., 70.));
    }

    #[test]
    fn hues_are_as_they_are_written() {
        let of = |hue, strength, light| hsl(hue, strength, light).hex();
        assert_eq!(of(0., 100., 50.), "#ff0000");
        assert_eq!(of(120., 100., 25.), "#008000");
        assert_eq!(of(240., 100., 50.), "#0000ff");
        assert_eq!(of(210., 50., 40.), "#336699");
        assert_eq!(of(360., 0., 100.), "#ffffff");
        assert_eq!(of(77., 40., 0.), "#000000");
    }

    #[test]
    fn what_is_written_on_a_tile_can_be_read_in_every_tone_but_glints_own() {
        for tone in TreemapTone::ALL
            .iter()
            .copied()
            .filter(|tone| *tone != TreemapTone::Kinds)
        {
            for dark in [false, true] {
                let tones = tones(tone, dark);
                let ink = if tones.are_light() { Color::BLACK } else { Color::WHITE };
                let bands = TYPE_GROUPS.all().map(|group| tones.kind(group, Rank { at: 2, of: 4 }));
                for color in kinds(tones).into_iter().chain(bands).chain([tones.folder()]) {
                    assert!(color.contrast(ink) >= 4.5, "{tone:?}, dark {dark}: {}", color.hex());
                }
            }
        }
    }

    #[test]
    fn kinds_in_harmony_go_round_the_wheel_from_the_accent() {
        let tones = tones(TreemapTone::Harmonic, true);
        let colors = kinds(tones);
        let off = |one: f64, other: f64| ((one - other + 180.).rem_euclid(360.) - 180.).abs();
        assert!(off(hue(colors[0]), hue(PINK)) < 4., "the first has the accent's hue");
        for (at, one) in colors.iter().enumerate() {
            for other in &colors[..at] {
                assert!(off(hue(*one), hue(*other)) > 18., "{} and {}", one.hex(), other.hex());
            }
        }
        // Each keeps its color, wherever it stands.
        let audio = &TYPE_GROUPS.audio;
        assert_eq!(
            tones.kind(audio, Rank { at: 0, of: 3 }),
            tones.kind(audio, Rank { at: 2, of: 3 })
        );
    }

    #[test]
    fn shades_of_the_accent_are_the_strongest_for_what_takes_up_the_most() {
        for dark in [false, true] {
            let colors = kinds(tones(TreemapTone::Monochrome, dark));
            let strengths: Vec<f64> = colors.iter().map(|color| Oklch::of(*color).chroma).collect();
            assert!(strengths.is_sorted_by(|one, next| one >= next), "{strengths:?}");
            assert!(strengths[0] > 2. * strengths[11], "{strengths:?}");
        }
    }

    #[test]
    fn heat_goes_from_red_to_blue_however_many_kinds_there_are() {
        let tones = tones(TreemapTone::Thermal, true);
        let color = |at, of| tones.kind(&TYPE_GROUPS.code, Rank { at, of }).0;
        let is_red = |[r, g, b]: [u8; 3]| r > 2 * g && r > 2 * b;
        let is_blue = |[r, g, b]: [u8; 3]| b > r && b > g;
        assert!(is_red(color(0, 1)) && is_red(color(0, 2)) && is_red(color(0, 12)));
        assert!(is_blue(color(1, 2)) && is_blue(color(11, 12)));
        assert_eq!(color(40, 12), color(11, 12), "there is nothing colder than the last");
        assert_eq!(color(0, 0), color(0, 1));
    }

    #[test]
    fn neon_and_pastel_leave_a_gray_gray_and_ages_their_hues() {
        let age = TypeGroup {
            name: "Hot",
            hue: 8,
            sat: 84,
        };
        for tone in [TreemapTone::Neon, TreemapTone::Pastel] {
            let tones = tones(tone, true);
            let [r, g, b] = tones.band(&TYPE_GROUPS.other).0;
            assert!(r.abs_diff(g) < 12 && g.abs_diff(b) < 12, "{tone:?}");
            let [r, g, b] = tones.band(&age).0;
            assert!(r > g && r > b, "{tone:?}");
        }
        let ages = |tone| tones(tone, true).band(&age);
        assert_eq!(ages(TreemapTone::Thermal), ages(TreemapTone::Kinds));
        assert_eq!(ages(TreemapTone::Monochrome), ages(TreemapTone::Kinds));
    }
}
