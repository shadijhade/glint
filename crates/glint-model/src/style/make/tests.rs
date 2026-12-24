mod facets;
mod options;
mod photos;
mod reading;
mod said;
mod tables;

use super::super::{
    Bar, Color, Colors, Density, Fill, HeadSize, Moves, Scene, SheetShape, Spot, StickOn, Style, Usual, Weather,
};
use super::*;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::LazyLock;

/// The themes of the first seeds, which most of what follows looks at.
pub(super) static SURPRISES: LazyLock<Vec<ThemeFile>> = LazyLock::new(|| (0..5000).map(surprise).collect());

/// Themes that words and pictures ask for, a few of each.
static ASKED: LazyLock<Vec<ThemeFile>> = LazyLock::new(|| {
    let said = WORDS
        .iter()
        .flat_map(|words| (0..12).map(|seed| from_words(words, seed)));
    let seen = PHOTOS
        .iter()
        .flat_map(|(of, _)| (0..40).map(|seed| from_colors(&photo(of), seed)));
    said.chain(seen).collect()
});

/// Texts that people type.
const WORDS: &[&str] = &[
    "rainy night in Tokyo",
    "coffee",
    "80s arcade",
    "my grandmother's garden",
    "deep sea",
    "Paris in spring",
    "hacker",
    "cherry blossom",
    "black and gold",
    "desert sunset",
    "old library",
    "winter forest",
    "minimal white",
    "lemon",
    "jazz bar",
    "red",
    "space cat",
    "Istanbul",
    "halloween",
    "zorblax",
    "candy shop",
    "medieval castle",
    "ليلة ممطرة",
    "pink",
];

/// The colors of pictures, with how much of each there is.
const PHOTOS: &[(&str, &[(&str, f32)])] = &[
    (
        "a beach at noon",
        &[
            ("#8fd3f0", 0.3),
            ("#2a9fb8", 0.22),
            ("#f1dfb8", 0.25),
            ("#d9b98a", 0.1),
            ("#ffffff", 0.06),
            ("#e4572e", 0.02),
            ("#1f5f6b", 0.05),
        ],
    ),
    (
        "a city by night",
        &[
            ("#0b1026", 0.4),
            ("#1b2350", 0.2),
            ("#3a2a5e", 0.12),
            ("#f7b538", 0.05),
            ("#e0457b", 0.04),
            ("#37c2d8", 0.03),
            ("#050509", 0.16),
        ],
    ),
    (
        "a forest",
        &[
            ("#1e2d1f", 0.3),
            ("#3f5a36", 0.25),
            ("#7a9a4e", 0.15),
            ("#c8d6a0", 0.08),
            ("#4b3a2a", 0.15),
            ("#e8efe0", 0.05),
            ("#b5651d", 0.02),
        ],
    ),
    (
        "a sunset",
        &[
            ("#f38b4a", 0.25),
            ("#e25a6b", 0.2),
            ("#6b3f78", 0.2),
            ("#2b2450", 0.2),
            ("#fbd08a", 0.1),
            ("#120f26", 0.05),
        ],
    ),
    (
        "a portrait",
        &[
            ("#d9a88c", 0.25),
            ("#8c5a44", 0.15),
            ("#3a2620", 0.2),
            ("#e9e2d8", 0.25),
            ("#5e7a86", 0.1),
            ("#a62b3a", 0.05),
        ],
    ),
    (
        "a street without color",
        &[
            ("#1a1a1a", 0.3),
            ("#555555", 0.25),
            ("#9a9a9a", 0.2),
            ("#e4e4e4", 0.2),
            ("#ffffff", 0.05),
        ],
    ),
];

/// The colors of the picture that [`PHOTOS`] calls `of`.
fn photo(of: &str) -> Vec<(Color, f32)> {
    let (_, colors) = PHOTOS.iter().find(|(name, _)| *name == of).unwrap();
    colors
        .iter()
        .map(|(hex, share)| (Color::parse(hex).unwrap(), *share))
        .collect()
}

/// What the dark has where a palette says nothing.
const DARK: Usual = Usual {
    window: Color([18, 18, 20]),
    sheet: Color([26, 26, 30]),
    panel: Color([36, 36, 41]),
    text: Color([243, 243, 245]),
    accent: Color([236, 72, 153]),
};

/// What the light has.
const LIGHT: Usual = Usual {
    window: Color([243, 243, 245]),
    sheet: Color::WHITE,
    panel: Color::WHITE,
    text: Color([23, 23, 28]),
    accent: Color([219, 39, 119]),
};

/// The colors of a window of `theme` in the `dark` or in the light.
fn colors_of(theme: &ThemeFile, dark: bool) -> Colors {
    let usual = if dark { DARK } else { LIGHT };
    let is_open = theme.style.sheet == SheetShape::Open;
    theme.style.palette(dark).colors(dark, &usual, is_open)
}

/// Whether `theme` is made for the dark.
fn is_dark(theme: &ThemeFile) -> bool {
    theme.mode == Some(Theme::Dark)
}

/// How many of `themes` are as `is_so` says, in percent.
fn percent(themes: &[ThemeFile], is_so: impl Fn(&ThemeFile) -> bool) -> usize {
    themes.iter().filter(|theme| is_so(theme)).count() * 100 / themes.len()
}

#[test]
fn the_same_seed_makes_the_same_theme() {
    let words = "rainy night in Tokyo";
    let beach = photo("a beach at noon");
    for seed in [0, 1, 7, 4711, u64::MAX] {
        let theme = surprise(seed);
        assert_eq!(theme, surprise(seed));
        assert_eq!(from_words(words, seed), from_words(words, seed));
        assert_eq!(from_colors(&beach, seed), from_colors(&beach, seed));
        assert_eq!(name(seed, &theme), name(seed, &theme));
        assert_eq!(theme.name, name(seed, &theme));
        for &facet in Facet::ALL {
            let (mut one, mut other) = (theme.clone(), theme.clone());
            shuffle(&mut one, facet, seed ^ 1);
            shuffle(&mut other, facet, seed ^ 1);
            assert_eq!(one, other, "{facet:?}");
        }
    }
}

#[test]
fn every_seed_makes_a_theme_of_its_own() {
    let looks: BTreeSet<String> = SURPRISES
        .iter()
        .map(|theme| serde_json::to_string(&theme.style).unwrap())
        .collect();
    assert_eq!(looks.len(), SURPRISES.len());
}

#[test]
fn several_at_once_are_unlike_each_other_and_none_comes_again() {
    let of = |words| Asked {
        words,
        ..Asked::default()
    };
    let any = |words, seed| of(words).several(seed, 11, |_| true);
    let kind = |theme: &ThemeFile| (theme.mode, theme.style.scene.scene, theme.shades().first().copied());
    let kinds: Vec<_> = of("").several(7, 6, |_| true).iter().map(kind).collect();
    assert_eq!(kinds.len(), 6);
    assert!((1..6).all(|nth| !kinds[..nth].contains(&kinds[nth])), "{kinds:?}");
    assert_eq!(any("", 7), any("", 7), "the same seed has the same");

    for words in ["", "rainy night in Tokyo", "coffee"] {
        let (now, then) = (any(words, 1), any(words, 2));
        assert_eq!((now.len(), then.len()), (11, 11), "{words}");
        assert!(now.iter().all(|theme| !then.contains(theme)), "{words}");
    }
    let dark = of("").several(3, 11, |theme| theme.mode == Some(Theme::Dark));
    assert_eq!(dark.len(), 11);
    assert!(dark.iter().all(|theme| theme.mode == Some(Theme::Dark)));
    assert_eq!(of("").several(3, 11, |_| false), [], "none where none fits");
    for (seed, words) in [(3, ""), (9, "coffee")] {
        assert_eq!(of(words).theme(seed), from_words(words, seed), "nothing more is asked");
    }
}

#[test]
fn a_mode_and_something_that_moves_are_there_whatever_the_words_say() {
    // Of those that nothing falls in, that are never light or never dark, and whose weather is only there by night.
    let words = [
        "",
        "yellow",
        "jazz",
        "night",
        "bright summer",
        "minimal white",
        "starry sky",
        "hacker",
        "zorblax",
    ];
    for words in words {
        for dark in [None, Some(false), Some(true)] {
            let asked = Asked {
                words,
                dark,
                moves: true,
            };
            let themes = asked.several(5, 13, |_| true);
            assert_eq!(themes.len(), 13, "{words}, {dark:?}");
            for theme in themes {
                let is_dark = theme.mode == Some(Theme::Dark);
                assert!(
                    dark.is_none_or(|dark| dark == is_dark),
                    "{words}, {dark:?}: {}",
                    theme.name
                );
                let sky = theme.style.sky_in(is_dark);
                assert!(!sky.is_none(), "{words}, {dark:?}: {}", theme.name);
            }
        }
    }
}

#[test]
fn themes_side_by_side_have_a_name_of_their_own() {
    for words in ["", "rain", "rainy night in Tokyo", "مطر"] {
        let asked = Asked {
            words,
            ..Asked::default()
        };
        for seed in 0..40 {
            let mut themes = asked.several(seed, 13, |_| true);
            let before = themes.clone();
            call_apart(&mut themes, seed);
            let names: BTreeSet<String> = themes.iter().map(|theme| folded(&theme.name)).collect();
            assert_eq!(names.len(), themes.len(), "{words}, {seed}: {names:?}");
            assert_eq!(themes[0], before[0], "the first is called what was asked for");
            let is_as_it_was = |(theme, before): (&ThemeFile, &ThemeFile)| theme.style == before.style;
            assert!(themes.iter().zip(&before).all(is_as_it_was));
        }
    }
}

#[test]
fn what_is_typed_says_something_without_its_small_words() {
    for (typed, words) in [
        ("Dark theme", vec!["dark"]),
        ("a blue theme, please", vec!["blue"]),
        ("ein dunkles Design mit Bergen", vec!["dunkles", "bergen"]),
        ("Müller", vec!["muller"]),
        ("海边小镇 主题", vec!["海边小镇"]),
        // There is nothing else.
        ("the", vec!["the"]),
        ("my theme", vec!["my", "theme"]),
        ("  ", Vec::new()),
    ] {
        assert_eq!(telling(typed), words, "{typed}");
    }
}

#[test]
fn a_theme_comes_back_from_its_file_as_it_was() {
    for theme in SURPRISES.iter().chain(ASKED.iter()) {
        let text = theme.text().unwrap();
        assert_eq!(&ThemeFile::parse(&text).unwrap(), theme, "{text}");
    }
}

#[test]
fn a_theme_is_whole() {
    for theme in SURPRISES.iter().chain(ASKED.iter()) {
        assert_ne!(theme.name, "");
        assert!((1..=TAGS).contains(&theme.tags.len()), "{:?}", theme.tags);
        assert!(theme.mode.is_some_and(|mode| mode != Theme::System));
        assert!(theme.backdrop.is_some());
        for dark in [false, true] {
            let own = theme.style.palette(dark);
            assert!(own.has_grounds() && own.accent.is_some() && own.folder.is_some());
            assert!(!own.hues.is_empty() && own.glow.is_some());
        }
    }
}

#[test]
fn nothing_makes_glint_harder_to_use() {
    for theme in SURPRISES.iter().chain(ASKED.iter()) {
        let (name, style) = (&theme.name, &theme.style);
        assert_eq!(style.bar.hides, Style::default().bar.hides, "{name}");
        assert_ne!(style.head.size, HeadSize::Hidden, "{name}");
        for dark in [false, true] {
            let sky = style.sky_in(dark);
            let is_gentle = (25..=60).contains(&sky.strength.get());
            assert!(sky.weather == Weather::None || is_gentle, "{name}: {sky:?}");
        }
    }
    assert!(percent(&SURPRISES, |theme| theme.style.density == Density::Regular) >= 85);
}

#[test]
fn stickers_are_few_and_lie_as_a_designer_leaves_them() {
    const CORNERS: [Spot; 4] = [Spot::TopStart, Spot::TopEnd, Spot::BottomStart, Spot::BottomEnd];
    for theme in SURPRISES.iter().chain(ASKED.iter()) {
        let stickers = &theme.style.stickers;
        assert!(stickers.len() <= 3, "{}", theme.name);
        for one in stickers.iter() {
            assert!(CORNERS.contains(&one.at), "{one:?}");
            assert!((90..=320).contains(&one.size), "{one:?}");
            assert!((15..=100).contains(&one.strength.get()), "{one:?}");
            // Most of it is on the window, however far over the edge it hangs.
            let size = i16::try_from(one.size).unwrap();
            assert!(one.x > -size / 2 && one.y > -size / 2, "{one:?}");
            // What lies over the files stays out of their way.
            let is_aside = one.size <= 140 && one.x < 0 && one.y < 0;
            assert!(one.on != StickOn::Top || is_aside, "{one:?}");
            let can_pass = one.size <= 150 && one.on == StickOn::Files;
            assert!(one.moves != Moves::Passes || can_pass, "{one:?}");
        }
    }
    let stuck = percent(&SURPRISES, |theme| !theme.style.stickers.is_empty());
    assert!((10..=30).contains(&stuck), "{stuck} of a hundred have stickers");
}

#[test]
fn what_is_in_a_theme_goes_together() {
    assert!(percent(&SURPRISES, |theme| fit::broken(theme) == 0) >= 99);
    assert!(percent(&ASKED, |theme| fit::broken(theme) == 0) >= 95);
    for theme in SURPRISES.iter().chain(ASKED.iter()) {
        for dark in [false, true] {
            let is_even = |fill: Fill| fill.second.is_none();
            let has_clouds = theme.style.scene_in(dark).scene == Scene::Clouds;
            // They fade into the color of the window, which has to be that color there.
            assert!(!has_clouds || theme.style.palette(dark).window.is_some_and(is_even));
        }
    }
}

#[test]
fn every_story_makes_a_whole_window_by_every_day_and_night_it_has() {
    for family in FAMILIES {
        for own in family.stories {
            let days = own.days.chunks(1).map(|day| own.tints().on(&[], day));
            let nights = own.nights.chunks(1).map(|night| own.tints().on(night, &[]));
            for tints in days.chain(nights) {
                let wish = Wish {
                    story: Some(own),
                    tints: Some(tints),
                    ..Wish::default()
                };
                let whole = |seed: &u64| fit::broken(&made(family, &wish, &Dice::new(*seed))) == 0;
                let often = (0..12).filter(whole).count();
                assert!(often >= 11, "{often} of 12: {:?}, {tints:?}", family.kin);
            }
        }
    }
}

#[test]
fn both_modes_come_up_as_often() {
    let dark = percent(&SURPRISES, is_dark);
    assert!((40..=60).contains(&dark), "{dark} of a hundred are dark");
}

/// Writes a theme of each of the first seeds, of each of [`WORDS`] and of each of [`PHOTOS`] into the folder that
/// `GLINT_THEMES` names, as files that the app opens.
#[test]
#[ignore = "writes files for a person to look at"]
fn themes_to_look_at() {
    let folder = PathBuf::from(std::env::var("GLINT_THEMES").unwrap());
    let thrown = (0..48).map(surprise);
    let said = WORDS.iter().map(|words| from_words(words, 0));
    let seen = PHOTOS.iter().map(|(of, _)| from_colors(&photo(of), 0));
    for (at, theme) in thrown.chain(said).chain(seen).enumerate() {
        let name = ThemeFile::file_name(&format!("{at:02} {}", theme.name));
        std::fs::write(folder.join(name), theme.text().unwrap()).unwrap();
    }
}
