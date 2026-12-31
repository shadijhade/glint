//! Tests of the colors of code and of a map of the disk.

use super::schemes::{From, GIVEN, PARTS, Scheme, in_famous, schemes};
use super::small::{little_code, little_map, much_code};
use super::*;
use crate::making::color::READ;
use crate::making::famous::FAMOUS;
use crate::making::poster::tests::{THEMES, theme_in};
use crate::making::seen::seen_of;
use crate::making::theme::{Sides, is_same, plain, with_colors};
use std::collections::BTreeSet;

/// The looks that a scheme is tried on: Glint's own, one with grounds of its own, and one that is light in the dark.
fn looks() -> Vec<Theme> {
    let with = |is_dark: bool, colors: &[(&str, &str)]| {
        let colors = colors.iter().map(|(key, color)| (*key, Some((*color).to_owned())));
        with_colors(&plain("Mine"), is_dark, colors)
    };
    vec![
        plain("Mine"),
        with(
            true,
            &[("sheet", "#282a36"), ("text", "#f8f8f2"), ("accent", "#ff79c6")],
        ),
        with(true, &[("preview", "#fdf6e3 to #eee8d5"), ("accent", "#268bd2")]),
        with(
            false,
            &[("sheet", "#808080"), ("purple", "#7722aa"), ("accent", "#ffd400")],
        ),
    ]
}

fn sides(theme: &Theme) -> Sides {
    Sides {
        light: seen_of(theme, false),
        dark: seen_of(theme, true),
    }
}

fn all(colors: &SyntaxColors) -> Vec<Color> {
    colors.all().into_iter().filter_map(|(_, color)| color).collect()
}

#[test]
fn each_scheme_says_all_that_it_is_for_and_can_be_read_everywhere() {
    for theme in looks() {
        let sides = sides(&theme);
        for is_dark in [false, true] {
            let seen = sides.of(is_dark);
            let grounds = grounds_of(seen);
            for scheme in schemes() {
                let colors = scheme.colors(seen);
                let least = match scheme.from {
                    From::Hues => 0,
                    From::Look(_) => 10,
                    _ => 13,
                };
                assert_eq!(all(&colors).len(), least, "{}", scheme.id());
                for (name, color) in colors.all() {
                    let Some(color) = color else { continue };
                    let least = if name == "Comments" { 3.0 } else { READ };
                    for ground in &grounds {
                        let read = color.contrast(*ground);
                        assert!(read >= least, "{name} of {}: {read:.2}", scheme.id());
                    }
                }
            }
        }
    }
}

#[test]
fn a_scheme_is_put_on_both_sides_and_is_known_again() {
    let theme = looks().swap_remove(1);
    let sides = sides(&theme);
    let all = schemes();
    for scheme in &all {
        let made = scheme.on(&theme, &sides);
        let on: Vec<_> = all.iter().filter(|one| one.is_on(&made, &sides)).collect();
        assert_eq!(on, [scheme]);
        assert_eq!(said(&made, true), scheme.colors(sides.of(true)));
    }
    let made = all[3].on(&theme, &sides);
    assert_eq!(all[0].on(&made, &sides), theme, "the first takes the others away");
    let names: BTreeSet<_> = all.iter().map(Scheme::id).collect();
    assert_eq!(names.len(), all.len());
}

#[test]
fn every_palette_that_people_know_says_what_is_for_what() {
    assert_eq!(
        GIVEN.map(|(name, _)| name).to_vec(),
        FAMOUS.iter().map(|one| one.name).collect::<Vec<_>>()
    );
    for (name, keys) in GIVEN {
        let known = FAMOUS.iter().find(|one| one.name == name).expect("it is known");
        let keys: Vec<_> = keys.split(' ').collect();
        assert_eq!(keys.len(), PARTS + 3, "{name}");
        for key in keys {
            assert!(known.dark.has(key) && known.light.has(key), "{key} of {name}");
        }
    }
    let dracula = FAMOUS.iter().find(|one| one.name == "Dracula").expect("it is known");
    let colors = in_famous(dracula, true);
    assert_eq!(colors.keyword, Color::parse("#ff79c6"));
    assert_eq!(colors.string, Color::parse("#f1fa8c"));
    assert_eq!(colors.diff_del, Color::parse("#ff5555"));
}

#[test]
fn code_is_written_in_what_the_look_says_has_or_leaves_to_glint() {
    let theme = plain("Mine");
    let seen = seen_of(&theme, true);
    assert_eq!(worn(&theme, true, &seen), SyntaxColors::usual(true));
    let own = SyntaxColors {
        string: Color::parse("#f1fa8c"),
        ..SyntaxColors::default()
    };
    let with_hue = with_colors(&theme, true, [("purple", Some("#d2a6ff".to_owned()))]);
    let made = with_code(&with_hue, true, &own);
    assert_eq!(said(&made, true), own);
    assert_eq!(said(&made, false), SyntaxColors::default());
    let colors = worn(&made, true, &seen_of(&made, true));
    assert_eq!((colors.string, colors.keyword), (own.string, Color::parse("#d2a6ff")));
    assert_eq!(colors.number, SyntaxColors::usual(true).number);
    assert_eq!(with_code(&made, true, &SyntaxColors::default()), with_hue);
}

#[test]
fn the_map_has_one_tone_by_day_and_by_night() {
    let theme = plain("Mine");
    for &tone in TreemapTone::ALL {
        let made = with_tone(&theme, tone);
        assert_eq!([false, true].map(|is_dark| tone_of(&made, is_dark)), [tone; 2]);
    }
    let back = with_tone(&with_tone(&theme, TreemapTone::Neon), TreemapTone::Kinds);
    assert!(is_same(&back, &theme), "{back:?}");
    let seen = seen_of(&theme, true);
    let maps: BTreeSet<_> = TreemapTone::ALL
        .iter()
        .map(|tone| little_map(&theme, &seen, *tone))
        .collect();
    assert_eq!(maps.len(), TreemapTone::ALL.len());
}

#[test]
fn the_samples_are_drawings_with_every_part_in_its_color() {
    for asked in [json!([0, true]), json!([40, false])] {
        let (theme, is_dark) = theme_in(&asked);
        let seen = seen_of(theme, is_dark);
        let colors = SyntaxColors::usual(is_dark_color(&middle(of(&seen, "preview"))));
        let whole = much_code(theme, &seen, &colors);
        for color in all(&colors) {
            assert!(whole.contains(&color.hex()), "{}", color.hex());
        }
        assert!(whole.contains("light_at") && whole.contains("&lt;") || whole.contains("&#60;"));
        let little = little_code(theme, &seen, &colors);
        assert!(little.starts_with("<svg") && little.ends_with("</svg>"));
    }
    assert!(THEMES.len() > 40);
}
