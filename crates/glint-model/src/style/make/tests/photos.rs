use super::super::oklch::Oklch;
use super::super::photo::PHOTO;
use super::*;

/// How much color there is at the least in what is one to the eye.
const COLORED: f64 = 0.045;

/// How far the hue of `color` is from that of the nearest of `picture` that is a color, in degrees.
fn from_the_nearest(color: Color, picture: &[(Color, f32)]) -> f64 {
    let own = Oklch::of(color);
    let hues = picture.iter().map(|(seen, _)| Oklch::of(*seen));
    hues.filter(|seen| seen.chroma >= COLORED)
        .map(|seen| own.way_to(seen.hue).abs())
        .fold(f64::INFINITY, f64::min)
}

/// The themes of the picture that [`PHOTOS`] calls `of`.
fn themes_of(of: &str) -> Vec<ThemeFile> {
    let colors = photo(of);
    (0..60).map(|seed| from_colors(&colors, seed)).collect()
}

#[test]
fn a_theme_is_as_dark_as_its_picture() {
    for (of, dark) in [
        ("a beach at noon", false),
        ("a city by night", true),
        ("a forest", true),
        ("a portrait", false),
    ] {
        for theme in themes_of(of) {
            assert_eq!(is_dark(&theme), dark, "{of}");
        }
    }
}

#[test]
fn a_picture_is_known_by_its_colors() {
    for (of, _) in PHOTOS.iter().filter(|(of, _)| !of.contains("without color")) {
        let picture = photo(of);
        for theme in themes_of(of) {
            for dark in [false, true] {
                let own = theme.style.palette(dark);
                for (what, color) in [
                    ("accent", own.accent.map(|accent| accent.first)),
                    ("second", own.second()),
                    ("window", own.window.map(|window| window.first)),
                ] {
                    let color = color.unwrap();
                    let is_gray = Oklch::of(color).chroma < 0.02;
                    let far = from_the_nearest(color, &picture);
                    // An ink that is a yellow turns to orange on its way down.
                    assert!(is_gray || far <= 30., "{what} of {of}: {} is {far} away", color.hex());
                }
            }
        }
    }
}

#[test]
fn a_picture_without_color_is_ink_on_paper() {
    for theme in themes_of("a street without color") {
        for dark in [false, true] {
            let own = theme.style.palette(dark);
            let ground = own.window.unwrap().first;
            for color in [ground, own.accent.unwrap().first, own.text.unwrap()] {
                assert!(Oklch::of(color).chroma < COLORED, "{}", color.hex());
            }
        }
    }
}

#[test]
fn nothing_is_painted_over_the_colors_of_a_picture() {
    for theme in PHOTOS.iter().flat_map(|(of, _)| themes_of(of)) {
        assert!(theme.tags.iter().any(|tag| tag == PHOTO));
        assert!(theme.style.stickers.is_empty());
        for dark in [false, true] {
            assert_eq!(theme.style.scene_in(dark).scene, Scene::None);
            assert_eq!(theme.style.sky_in(dark).weather, Weather::None);
        }
    }
}

#[test]
fn another_seed_is_another_window_for_the_same_picture() {
    for (of, _) in PHOTOS {
        let looks: BTreeSet<String> = themes_of(of)
            .iter()
            .map(|theme| serde_json::to_string(&theme.style).unwrap())
            .collect();
        assert!(looks.len() >= 45, "{of}: {}", looks.len());
    }
}

#[test]
fn shares_that_are_wrong_do_no_harm() {
    let beach = photo("a beach at noon");
    let theme = from_colors(&beach, 3);
    // Shares of a hundred, or numbers of dots, are shares too.
    let counted: Vec<(Color, f32)> = beach.iter().map(|(color, share)| (*color, share * 4096.)).collect();
    assert_eq!(from_colors(&counted, 3).style.light.sheet, theme.style.light.sheet);
    let red = Color([200, 30, 40]);
    let mut odd = beach;
    odd.extend([f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0., -3.].map(|share| (red, share)));
    assert_eq!(from_colors(&odd, 3), theme);
    // The largest numbers there are make none together.
    let huge = [(red, f32::MAX), (Color::WHITE, f32::MAX), (Color::BLACK, f32::MAX)];
    assert!(from_colors(&huge, 3).style.dark.accent.is_some());
}

#[test]
fn any_colors_make_a_theme() {
    for one in [Color::WHITE, Color::BLACK, Color([128, 128, 128]), Color([255, 255, 0])] {
        let theme = from_colors(&[(one, 1.)], 5);
        assert_eq!(ThemeFile::parse(&theme.text().unwrap()).unwrap(), theme);
        assert_eq!(is_dark(&theme), one == Color::BLACK, "{}", one.hex());
    }
    let many: Vec<(Color, f32)> = (0..=255)
        .map(|step| (Color([step, 255 - step, step / 2]), 0.004))
        .collect();
    assert_ne!(from_colors(&many, 5).name, "");
}

#[test]
fn no_colors_are_a_surprise() {
    assert_eq!(from_colors(&[], 11), surprise(11));
    assert_eq!(from_colors(&[(Color::WHITE, 0.)], 11), surprise(11));
}
