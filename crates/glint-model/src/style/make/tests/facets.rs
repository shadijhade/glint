use super::super::super::{BarPart, BarParts, Motif, Sticker};
use super::*;

/// `theme` with all that `facet` changes as it is in Glint where nothing is said.
fn without(theme: &ThemeFile, facet: Facet) -> ThemeFile {
    let mut rest = theme.clone();
    let (style, usual) = (&mut rest.style, Style::default());
    match facet {
        Facet::Colors => {
            for dark in [false, true] {
                let own = style.palette_mut(dark);
                *own = Palette {
                    scene: own.scene,
                    pattern: own.pattern,
                    weather: own.weather,
                    ..Palette::default()
                };
            }
        }
        Facet::Background => {
            (style.glow, style.texture, style.scene) = (usual.glow, usual.texture, usual.scene);
            (style.sky, style.film) = (usual.sky, usual.film);
            for dark in [false, true] {
                let own = style.palette_mut(dark);
                (own.glow, own.pattern_color) = (None, None);
                (own.scene, own.pattern, own.weather) = (None, None, None);
            }
        }
        Facet::Shapes => {
            (style.corners, style.round, style.density) = (usual.corners, usual.round, usual.density);
            (style.lines, style.depth, style.sheet) = (usual.lines, usual.depth, usual.sheet);
            (style.marks, style.motion, style.glass) = (usual.marks, usual.motion, usual.glass);
        }
        Facet::Files => {
            (style.drawn, style.rows, style.tiles) = (usual.drawn, usual.rows, usual.tiles);
            rest.stripes = false;
        }
        Facet::Header => {
            (style.head, style.address, style.buttons) = (usual.head, usual.address, usual.buttons);
            (style.tabs, style.emblem) = (usual.tabs, None);
            rest.head_font.clear();
        }
        Facet::Bar => {
            style.bar = Bar {
                hides: style.bar.hides,
                ..usual.bar
            };
            style.sidebar = usual.sidebar;
        }
    }
    rest
}

/// `theme` with all in it that somebody put there by hand and no die knows of.
fn dressed(theme: &ThemeFile) -> ThemeFile {
    let mut own = theme.clone();
    own.author = "Mira".to_owned();
    own.about = "For late evenings.".to_owned();
    own.tags = vec!["mine".to_owned()];
    (own.mode, own.backdrop) = (Some(Theme::System), None);
    own.font = "Verdana".to_owned();
    own.code_font = "Consolas".to_owned();
    own.style.bar.hides = BarParts::default().with(BarPart::Paste, true);
    own.style.folder_sign = Motif::parse("anchor");
    own.style.stickers = [Sticker::new(Motif::parse("cat").unwrap())].into_iter().collect();
    own
}

#[test]
fn a_die_changes_its_facet_and_nothing_else() {
    for (seed, theme) in (0..).zip(SURPRISES.iter().step_by(25)) {
        for theme in [theme.clone(), dressed(theme)] {
            for &facet in Facet::ALL {
                let mut other = theme.clone();
                shuffle(&mut other, facet, seed);
                assert_ne!(other, theme, "{facet:?} of {}", theme.name);
                let (own, rest) = (without(&theme, facet), without(&other, facet));
                assert_eq!(own, rest, "{facet:?} of {}", theme.name);
            }
        }
    }
}

#[test]
fn glint_itself_can_be_thrown_a_facet_at_a_time() {
    let plain = ThemeFile {
        name: "Glint".to_owned(),
        ..ThemeFile::default()
    };
    for seed in 0..60 {
        let mut whole = plain.clone();
        for &facet in Facet::ALL {
            let mut one = plain.clone();
            shuffle(&mut one, facet, seed);
            assert_eq!(without(&one, facet), plain, "{facet:?}");
            shuffle(&mut whole, facet, seed);
        }
        assert_eq!(ThemeFile::parse(&whole.text().unwrap()).unwrap(), whole);
        assert!(whole.style.light.accent.is_some() && whole.style.dark.accent.is_some());
    }
}

#[test]
fn an_accent_that_is_the_persons_own_stays_out_of_the_background() {
    for seed in 0..60 {
        let mut theme = ThemeFile::default();
        shuffle(&mut theme, Facet::Background, seed);
        // It has no colors of its own to make a light of.
        assert_ne!(theme.style.glow.from, GlowFrom::Own);
        assert!(theme.style.light.glow.is_none() && theme.style.dark.pattern_color.is_none());
    }
}

#[test]
fn a_die_shows_something_else_at_a_glance() {
    for &facet in Facet::ALL {
        let seen = (0..).zip(SURPRISES.iter()).filter(|(seed, theme)| {
            let mut other = (*theme).clone();
            shuffle(&mut other, facet, *seed);
            glance::is_another(&other, theme, facet)
        });
        // Now and then all that is left would break a rule.
        let seen = seen.count();
        assert!(seen * 200 >= SURPRISES.len() * 199, "{facet:?}: {seen}");
    }
}

#[test]
fn a_die_goes_on_showing_something_else() {
    for theme in SURPRISES.iter().step_by(500) {
        for &facet in Facet::ALL {
            let mut looks: Vec<ThemeFile> = Vec::new();
            for seed in 0..12 {
                let mut other = theme.clone();
                shuffle(&mut other, facet, seed);
                if !looks.contains(&other) {
                    looks.push(other);
                }
            }
            assert!(looks.len() >= 4, "{facet:?} of {}: {}", theme.name, looks.len());
        }
    }
}

#[test]
fn a_facet_is_thrown_to_go_with_the_rest() {
    for &facet in Facet::ALL {
        let guesses = FAMILIES.iter().flat_map(|family| {
            (0..30).map(move |seed| {
                let dice = Dice::new(seed);
                let theme = made(family, &Wish::default(), &dice);
                kinship::family_of(&theme, facet, &mut dice.about("guess")).kin == family.kin
            })
        });
        let (known, all) = guesses.fold((0, 0), |(known, all), is_known| {
            (known + usize::from(is_known), all + 1)
        });
        assert!(known * 100 >= all * 95, "{facet:?}: {known} of {all}");
    }
    let mut thrown: Vec<ThemeFile> = SURPRISES.iter().step_by(10).cloned().collect();
    for (seed, theme) in (0..).zip(&mut thrown) {
        for &facet in Facet::ALL {
            shuffle(theme, facet, seed);
        }
    }
    assert!(percent(&thrown, |theme| fit::broken(theme) == 0) >= 98);
}
