use super::super::super::{Scene, Weather};
use super::super::families::{FAMILIES, Kin};
use super::super::surprise;
use super::*;
use std::collections::BTreeSet;

/// How many letters a name has at the most: it stands on a card beside others.
const LONGEST: usize = 23;

/// The names or the words in `listed`.
fn listed(listed: &'static str) -> impl Iterator<Item = &'static str> {
    listed.split(", ")
}

/// Every sight, and whether the words that go before what is seen there are those for places.
fn all_sights() -> Vec<(&'static Sight, bool)> {
    let of_weather = Weather::ALL.iter().filter_map(|weather| sights::of_weather(*weather));
    let of_scene = Scene::ALL
        .iter()
        .filter_map(|scene| Some((sights::of_scene(*scene)?, sights::is_a_view(*scene))));
    let of_kin = FAMILIES
        .iter()
        .map(|family| (sights::of_kin(family.kin), sights::is_a_place(family.kin)));
    let outside = of_weather.map(|sight| (sight, true)).chain(of_scene);
    outside.chain(of_kin).chain([(&sights::PICTURE, false)]).collect()
}

/// Every word that can come first in the name of what is at a place or of what isn't, in the dark or in the light.
fn firsts(is_a_place: bool, is_dark: bool) -> impl Iterator<Item = &'static str> {
    let manners = if is_a_place { PLACES } else { THINGS };
    let colors = HUES.iter().chain([&GRAYS]);
    let of_colors = colors.flat_map(move |hue| {
        let own = if is_dark { [hue.night, hue.neon] } else { [hue.day, &[]] };
        own.concat()
    });
    of_colors.chain(manners[usize::from(!is_dark)].iter().copied())
}

/// Every name that two words can make, whether it is taken or not.
fn all_pairs() -> BTreeSet<String> {
    let mut all = BTreeSet::new();
    for (sight, is_a_place) in all_sights() {
        for is_dark in [false, true] {
            for noun in listed(sight.nouns) {
                let hours = HOURS[usize::from(!is_dark)].iter().copied();
                let hours = hours.filter(|_| !TIMED.contains(&noun));
                all.extend(
                    firsts(is_a_place, is_dark)
                        .chain(hours)
                        .map(|first| format!("{first} {noun}")),
                );
            }
        }
    }
    all
}

/// Every name that was thought up as a whole.
fn all_wholes() -> BTreeSet<&'static str> {
    let all = all_sights();
    all.iter()
        .flat_map(|(sight, _)| listed(sight.night).chain(listed(sight.day)))
        .collect()
}

#[test]
fn every_name_there_can_be_fits_on_a_card() {
    let pairs = all_pairs();
    for name in pairs.iter().map(|name| &**name).chain(all_wholes()) {
        assert!(name.len() <= LONGEST, "{name}");
        let words: Vec<&str> = name.split(' ').collect();
        let is_a_word = |word: &str| {
            let mut letters = word.chars();
            letters.next().is_some_and(|first| first.is_ascii_uppercase())
                && letters.all(|one| one.is_ascii_lowercase())
        };
        assert!(words.len() == 2 && words.iter().all(|word| is_a_word(word)), "{name}");
        assert_ne!(words[0], words[1], "{name}");
    }
    assert!(pairs.len() >= 10_000, "{}", pairs.len());
}

#[test]
fn no_list_has_a_name_twice() {
    for (sight, _) in all_sights() {
        for names in [sight.night, sight.day, sight.nouns] {
            let own: BTreeSet<&str> = listed(names).collect();
            assert_eq!(own.len(), listed(names).count(), "{names}");
            assert!(own.len() >= 3, "{names}");
        }
    }
}

#[test]
fn a_name_that_is_taken_is_one_that_could_be_said() {
    let pairs = all_pairs();
    for name in TAKEN {
        assert!(pairs.contains(*name), "{name}");
        assert!(!all_wholes().contains(name), "{name}");
    }
}

#[test]
fn every_scene_and_every_family_has_names() {
    let drawn = Scene::ALL
        .iter()
        .filter(|scene| !matches!(scene, Scene::None | Scene::Own));
    for scene in drawn {
        assert!(sights::of_scene(*scene).is_some(), "{scene:?}");
    }
    let paper = sights::of_kin(Kin::Paper).day;
    for family in FAMILIES.iter().filter(|family| family.kin != Kin::Paper) {
        assert_ne!(sights::of_kin(family.kin).day, paper, "{:?}", family.kin);
    }
}

#[test]
fn a_name_fits_what_is_seen_and_the_color_it_is_in() {
    let (wholes, mut colored) = (all_wholes(), 0);
    for seed in 0..2000 {
        let theme = surprise(seed);
        assert!(!TAKEN.contains(&&*theme.name), "{}", theme.name);
        let (first, noun) = theme.name.split_once(' ').unwrap();
        let is_dark = theme.mode == Some(Theme::Dark);
        let is_whole = wholes.contains(&*theme.name);
        if let Some(scene) = sights::of_scene(theme.style.scene_in(is_dark).scene) {
            let weather = sights::of_weather(theme.style.sky_in(is_dark).weather);
            let mut seen = [Some(scene), weather].into_iter().flatten();
            let is_seen = seen.any(|sight| is_whole || listed(sight.nouns).any(|own| own == noun));
            assert!(is_seen, "{}", theme.name);
        }
        let is_a_color = HUES
            .iter()
            .any(|hue| [hue.night, hue.neon, hue.day].concat().contains(&first));
        if is_a_color && !is_whole {
            let accent = Oklch::of(theme.style.palette(is_dark).accent.unwrap().first());
            let own = HUES
                .iter()
                .rposition(|hue| hue.from <= accent.hue)
                .unwrap_or(HUES.len() - 1);
            let hue = &HUES[own];
            assert!(
                [hue.night, hue.neon, hue.day].concat().contains(&first),
                "{}: {accent:?}",
                theme.name
            );
            colored += 1;
        }
    }
    // A third of them says a color.
    assert!((500..1000).contains(&colored), "{colored}");
}

#[test]
fn another_seed_is_another_name_for_the_same_theme() {
    let theme = surprise(42);
    let names: BTreeSet<String> = (0..60).map(|seed| name(seed, &theme)).collect();
    assert!(names.len() >= 12, "{names:?}");
    assert_eq!(name(7, &theme), name(7, &theme));
}
