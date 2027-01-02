//! What the map's colors mean: the three ways to color it (file type, age, growth), the bands of the last two,
//! and the palette the tiles are drawn in.
//!
//! The hues of the file types come from `glint_model::file_types` (`TYPE_GROUPS`); the bands of age and growth are the
//! map's own. What a theme makes of them is told by `glint_model::style::MapTones`. The frames, text and outlines come from
//! the theme's tokens, mixed a gray step per depth.

use crate::theme::{Tokens, as_color, of_color};
use glint_model::entries::FileEntry;
use glint_model::file_types::{TYPE_GROUPS, TypeGroup};
use glint_model::style::{MapTones, Rank};
use glint_model::usage::{UsageMap, WAS_NOT_THERE, WRITTEN_SINCE};
use gpui_kit::{Hsla, hsla};

/// A day, in milliseconds.
pub const DAY_MS: f64 = 86_400_000.0;

/// What the tiles are colored by (`ColorMode`). The T key goes round them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorMode {
    /// By kind of file: pictures, videos, code…
    #[default]
    Type,
    /// By when the file last changed, from today ("hot") to over a year ago ("frozen").
    Age,
    /// By what grew since the index's daily mark.
    Growth,
}

impl ColorMode {
    /// The mode T switches to: type, age, growth, type…
    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::Type => Self::Age,
            Self::Age => Self::Growth,
            Self::Growth => Self::Type,
        }
    }
}

/// New since the mark.
pub const GROWTH_NEW: TypeGroup = TypeGroup {
    name: glint_model::english!("New since the mark"),
    hue: 286,
    sat: 58,
};
/// At least doubled (and by a megabyte or more).
pub const GROWTH_DOUBLED: TypeGroup = TypeGroup {
    name: glint_model::english!("Doubled or more"),
    hue: 0,
    sat: 74,
};
/// Bigger than at the mark.
pub const GROWTH_GREW: TypeGroup = TypeGroup {
    name: glint_model::english!("Grew"),
    hue: 24,
    sat: 82,
};
/// A file written to since the mark (what it held isn't kept).
pub const GROWTH_WRITTEN: TypeGroup = TypeGroup {
    name: glint_model::english!("Written to"),
    hue: 46,
    sat: 80,
};
/// As big as at the mark.
pub const GROWTH_SAME: TypeGroup = TypeGroup {
    name: glint_model::english!("Same"),
    hue: 220,
    sat: 7,
};
/// Smaller than at the mark.
pub const GROWTH_SHRANK: TypeGroup = TypeGroup {
    name: glint_model::english!("Shrank"),
    hue: 198,
    sat: 62,
};

/// The growth bands in the order the legend lists them (`GROWTH_ORDER`).
pub const GROWTH_ORDER: [TypeGroup; 6] = [
    GROWTH_NEW,
    GROWTH_DOUBLED,
    GROWTH_GREW,
    GROWTH_WRITTEN,
    GROWTH_SAME,
    GROWTH_SHRANK,
];

/// What happened to node `i` since the index's mark: from new to shrank. Only for a map that has `growth`; without it
/// every item reads as the same.
#[must_use]
pub fn growth_band(map: &UsageMap, i: usize) -> TypeGroup {
    let then = map
        .growth
        .as_ref()
        .and_then(|g| g.previous.get(i).copied())
        .unwrap_or(f64::NAN);
    let now = map.size.get(i).copied().unwrap_or(0.0);
    if then == WAS_NOT_THERE {
        return GROWTH_NEW;
    }
    if then == WRITTEN_SINCE {
        return GROWTH_WRITTEN;
    }
    // Doubling counts from a megabyte up: a few bytes more in a tiny folder isn't news.
    if now > then {
        if now >= 2.0 * then && now - then >= f64::from(1u32 << 20) {
            GROWTH_DOUBLED
        } else {
            GROWTH_GREW
        }
    } else if now < then {
        GROWTH_SHRANK
    } else {
        GROWTH_SAME
    }
}

/// A band of the thermal age spectrum.
#[derive(Clone, Copy, Debug)]
pub struct AgeBand {
    pub group: TypeGroup,
    /// Files up to this old (ms) are in the band.
    pub max_age_ms: f64,
}

/// From hot (changed in the last 24 hours) to frozen (untouched for over a year) (`AGE_BANDS`).
pub const AGE_BANDS: [AgeBand; 6] = [
    AgeBand {
        group: TypeGroup {
            name: glint_model::english!("Hot (<24h)"),
            hue: 8,
            sat: 84,
        },
        max_age_ms: DAY_MS,
    },
    AgeBand {
        group: TypeGroup {
            name: glint_model::english!("Recent (≤7d)"),
            hue: 26,
            sat: 82,
        },
        max_age_ms: 7.0 * DAY_MS,
    },
    AgeBand {
        group: TypeGroup {
            name: glint_model::english!("Warm (≤30d)"),
            hue: 44,
            sat: 76,
        },
        max_age_ms: 30.0 * DAY_MS,
    },
    AgeBand {
        group: TypeGroup {
            name: glint_model::english!("Cool (≤6m)"),
            hue: 172,
            sat: 54,
        },
        max_age_ms: 180.0 * DAY_MS,
    },
    AgeBand {
        group: TypeGroup {
            name: glint_model::english!("Cold (≤1y)"),
            hue: 204,
            sat: 58,
        },
        max_age_ms: 365.0 * DAY_MS,
    },
    AgeBand {
        group: TypeGroup {
            name: glint_model::english!("Frozen (>1y)"),
            hue: 226,
            sat: 42,
        },
        max_age_ms: f64::INFINITY,
    },
];

/// The band a file modified at `modified` (Unix ms; 0 for unknown) is in at time `now`. An unknown date is as old as it
/// gets.
#[must_use]
pub fn age_band(modified: i64, now: f64) -> TypeGroup {
    let frozen = AGE_BANDS[AGE_BANDS.len() - 1].group;
    if modified <= 0 {
        return frozen;
    }
    // A date in the future counts as just now.
    let age = (now - glint_model::num::nearest_f64(modified)).max(0.0);
    AGE_BANDS
        .iter()
        .find(|band| age <= band.max_age_ms)
        .map_or(frozen, |band| band.group)
}

/// Files of a type nobody listed still get a color of their own, muted, from their extension. The hash runs over UTF-16
/// units.
#[must_use]
pub fn extension_hue(ext: &str) -> u32 {
    let mut hash: u32 = 0;
    for unit in ext.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(u32::from(unit));
    }
    hash % 360
}

/// The color `amount` (0 to 1) of the way from `a` to `b`, as screens mix them: it has something of both, and no third hue
/// as it would round the wheel, where green lies between a cream sheet and navy text. Mixed as the eye does
/// (`ColorSpace::Oklab`), the grays of Glint's own windows would be darker than the steps are made for.
fn mix(a: Hsla, b: Hsla, amount: f64) -> Hsla {
    of_color(as_color(a).toward(as_color(b), amount))
}

/// The colors the map is drawn in, from the theme's tokens (`THEMES`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapColors {
    /// What the tiles are filled with, by what they are of.
    pub tones: MapTones,
    pub background: Hsla,
    /// Frame fill by depth (1 is right inside the folder mapped).
    pub frames: [Hsla; 4],
    pub text: Hsla,
    pub muted: Hsla,
    /// Folders drawn whole (too deep or too small to show inside).
    pub folder: Hsla,
    /// Text on tiles.
    pub label: Hsla,
    pub label_muted: Hsla,
    /// The outline of the item under the pointer.
    pub hover: Hsla,
    pub hover_fill: Hsla,
    /// The outline of selected items.
    pub selected: Hsla,
    /// "Smaller items": stripes over this.
    pub rest: Hsla,
    pub stripe: Hsla,
    /// The light and the shadow of each tile's cushion.
    pub shine: Hsla,
    pub shade: Hsla,
    /// What covers the map while a legend entry is spotlit.
    pub dim: Hsla,
}

impl MapColors {
    /// The map's palette for these tokens, with tiles in the colors of `tones`. The label opacities are set by hand for
    /// light and for dark tiles; the grays derive from the background and foreground.
    #[must_use]
    pub fn new(t: &Tokens, tones: MapTones) -> Self {
        let (dark, light_tiles) = (t.dark, tones.are_light());
        let steps = if dark {
            [0.06, 0.10, 0.14, 0.18]
        } else {
            [0.10, 0.15, 0.20, 0.25]
        };
        let gray = |amount: f64| mix(t.background, t.foreground, amount);
        Self {
            tones,
            background: t.background,
            frames: steps.map(gray),
            text: t.foreground,
            muted: t.muted_foreground,
            folder: of_color(tones.folder()),
            label: if light_tiles {
                hsla(0., 0., 0., 0.86)
            } else {
                hsla(0., 0., 1., 0.94)
            },
            label_muted: if light_tiles {
                hsla(0., 0., 0., 0.6)
            } else {
                hsla(0., 0., 1., 0.7)
            },
            // It goes round frames too, which are as dark as the window.
            hover: if dark {
                hsla(0., 0., 1., 0.95)
            } else {
                hsla(0., 0., 0., 0.85)
            },
            hover_fill: hsla(0., 0., 1., if light_tiles { 0.3 } else { 0.14 }),
            selected: t.primary,
            rest: gray(0.15),
            stripe: gray(0.23),
            shine: hsla(0., 0., 1., if light_tiles { 0.35 } else { 0.2 }),
            shade: hsla(0., 0., 0., if light_tiles { 0.16 } else { 0.28 }),
            dim: t.background.opacity(if dark { 0.64 } else { 0.66 }),
        }
    }

    /// The fill of a band of ages or of growth, in its tiles and in the legend.
    #[must_use]
    pub fn band(&self, group: &TypeGroup) -> Hsla {
        of_color(self.tones.band(group))
    }

    /// The fill of a kind of files that stands at `rank` in the map, in its tiles and in the legend.
    #[must_use]
    pub fn kind(&self, group: &TypeGroup, rank: Rank) -> Hsla {
        of_color(self.tones.kind(group, rank))
    }

    /// A file's tile color: that of its kind, which stands at `rank` in the map, or for a file of a type nobody listed, a
    /// muted color of its own from its extension.
    #[must_use]
    pub fn tile(&self, entry: &FileEntry, group: &TypeGroup, rank: Rank) -> Hsla {
        if *group == TYPE_GROUPS.other && !entry.ext().is_empty() {
            of_color(self.tones.unlisted(extension_hue(entry.ext()), rank))
        } else {
            self.kind(group, rank)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::num::saturating_i64;
    use glint_model::style::{Color, TreemapTone};
    use glint_model::usage::{SizedBy, UsageEngine, UsageGrowth};

    /// The colors of a map in Glint's own window with tiles in this `tone`.
    fn colors(tone: TreemapTone, dark: bool) -> MapColors {
        let t = if dark { Tokens::dark() } else { Tokens::light() };
        let accent = Color([0xec, 0x48, 0x99]);
        MapColors::new(&t, MapTones { tone, accent, dark })
    }

    fn map_with(previous: Vec<f64>, size: Vec<f64>) -> UsageMap {
        UsageMap {
            path: "C:\\x".into(),
            engine: UsageEngine::Index,
            sized_by: SizedBy::Length,
            elapsed: 1.0,
            limited: false,
            service_too_old: false,
            growth_too_old: false,
            growth: Some(UsageGrowth {
                since: 0.0,
                oldest: 0.0,
                drive_then: 0.0,
                drive_now: 0.0,
                previous,
            }),
            count: size.len(),
            size,
            modified: vec![],
            attrs: vec![],
            parent: vec![],
            names: vec![],
            paths: vec![],
            first: vec![],
            end: vec![],
        }
    }

    #[test]
    fn t_goes_round_the_three_modes() {
        assert_eq!(ColorMode::Type.next(), ColorMode::Age);
        assert_eq!(ColorMode::Age.next(), ColorMode::Growth);
        assert_eq!(ColorMode::Growth.next(), ColorMode::Type);
    }

    #[test]
    fn age_bands_run_from_hot_to_frozen_and_an_unknown_date_is_frozen() {
        let now = 1_000.0 * DAY_MS;
        let ago = |days: f64| saturating_i64(now - days * DAY_MS);
        assert_eq!(age_band(ago(0.5), now).name, "Hot (<24h)");
        assert_eq!(age_band(ago(3.0), now).name, "Recent (≤7d)");
        assert_eq!(age_band(ago(20.0), now).name, "Warm (≤30d)");
        assert_eq!(age_band(ago(100.0), now).name, "Cool (≤6m)");
        assert_eq!(age_band(ago(300.0), now).name, "Cold (≤1y)");
        assert_eq!(age_band(ago(900.0), now).name, "Frozen (>1y)");
        assert_eq!(age_band(0, now).name, "Frozen (>1y)");
        assert_eq!(age_band(-5, now).name, "Frozen (>1y)");
        // A date ahead of the clock is "just now".
        assert_eq!(age_band(saturating_i64(now + DAY_MS), now).name, "Hot (<24h)");
    }

    #[test]
    fn growth_falls_in_its_bands() {
        let mb = f64::from(1u32 << 20);
        let map = map_with(
            vec![
                0.0,
                WAS_NOT_THERE,
                WRITTEN_SINCE,
                mb,
                10.0,
                4.0 * mb,
                3.0 * mb,
                5.0 * mb,
            ],
            vec![0.0, 5.0, 5.0, 3.0 * mb, 100.0, 4.0 * mb, 5.0 * mb, 2.0 * mb],
        );
        assert_eq!(growth_band(&map, 1).name, "New since the mark");
        assert_eq!(growth_band(&map, 2).name, "Written to");
        // Tripled, and by more than a megabyte.
        assert_eq!(growth_band(&map, 3).name, "Doubled or more");
        // Tenfold, but a few bytes: not news.
        assert_eq!(growth_band(&map, 4).name, "Grew");
        assert_eq!(growth_band(&map, 5).name, "Same");
        assert_eq!(growth_band(&map, 6).name, "Grew");
        assert_eq!(growth_band(&map, 7).name, "Shrank");
    }

    #[test]
    fn extension_hues_are_stable_and_in_range() {
        assert_eq!(extension_hue(""), 0);
        // 'a' is 97; 97 * 31 + 98 = 3105 for "ab"; % 360 = 225.
        assert_eq!(extension_hue("a"), 97);
        assert_eq!(extension_hue("ab"), 225);
        for ext in ["zzzzzzzzzzzzzzzzzzzz", "تقرير", "日本語"] {
            assert!(extension_hue(ext) < 360);
        }
    }

    #[test]
    fn where_the_light_and_dark_palettes_differ() {
        let (light, dark) = (colors(TreemapTone::Kinds, false), colors(TreemapTone::Kinds, true));
        assert!(light.label.l < 0.1 && dark.label.l > 0.9);
        // Frames get further from the background with depth in both themes.
        assert!((dark.frames[3].l - dark.background.l).abs() > (dark.frames[0].l - dark.background.l).abs());
        assert!((light.frames[3].l - light.background.l).abs() > (light.frames[0].l - light.background.l).abs());
        assert!(dark.frames[0].l > dark.background.l && light.frames[0].l < light.background.l);
    }

    #[test]
    fn nothing_between_cream_and_navy_is_green() {
        let [cream, navy] = [[0xf4, 0xef, 0xe0], [0x0f, 0x2b, 0x5b]].map(|color| of_color(Color(color)));
        for (sheet, text) in [(cream, navy), (navy, cream)] {
            for step in 0..=100_u8 {
                let between = as_color(mix(sheet, text, f64::from(step) / 100.));
                let Color([red, green, blue]) = between;
                // Where the two meet in gray, a hair of it is left.
                assert!(green <= red.max(blue) + 2, "{step} %: {}", between.hex());
            }
        }
    }

    #[test]
    fn the_grays_of_glints_own_windows_are_as_light_as_their_steps() {
        for t in [Tokens::light(), Tokens::dark()] {
            let (sheet, text) = (t.background, t.foreground);
            for step in 0..=100_u8 {
                let gray = mix(sheet, text, f64::from(step) / 100.);
                let light = sheet.l + (text.l - sheet.l) * f32::from(step) / 100.;
                assert!((gray.l - light).abs() < 0.005, "{step} %: {gray:?}, not {light}");
            }
        }
    }

    #[test]
    fn an_unlisted_type_gets_a_color_of_its_own_and_listed_ones_their_groups() {
        let colors = colors(TreemapTone::Kinds, true);
        let file = |name: &str| crate::explorer::fake::file("C:\\x", name, 1, 1);
        let rank = Rank { at: 0, of: 2 };
        let unlisted = file("data.qqq");
        let other = colors.tile(&unlisted, &TYPE_GROUPS.other, rank);
        assert_eq!(other, of_color(colors.tones.unlisted(extension_hue("qqq"), rank)));
        assert_ne!(other, colors.band(&TYPE_GROUPS.other));
        let plain = file("README");
        assert_eq!(
            colors.tile(&plain, &TYPE_GROUPS.other, rank),
            colors.band(&TYPE_GROUPS.other)
        );
        let picture = file("a.png");
        assert_eq!(
            colors.tile(&picture, &TYPE_GROUPS.images, rank),
            colors.band(&TYPE_GROUPS.images)
        );
    }

    #[test]
    fn light_tiles_have_dark_words_in_a_dark_window() {
        for tone in [TreemapTone::Neon, TreemapTone::Pastel] {
            let (dark, light) = (colors(tone, true), colors(tone, false));
            assert_eq!([dark.label, dark.label_muted], [light.label, light.label_muted]);
            assert!(
                dark.text.l > 0.8,
                "a frame is as dark as the window, and so are its words light"
            );
        }
    }
}
