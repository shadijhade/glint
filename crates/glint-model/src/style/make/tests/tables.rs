use super::super::super::Motif;
use super::super::cuts::{Files, Header, Scenery, Shapes, Toolbar};
use super::super::moods;
use super::super::shades::SHADES;
use super::super::speech::{Tongue, folded};
use super::*;

/// The signs that the tables name, all of them among the icons that come with Glint.
const SIGNS: &str = "\
    amphora anchor aperture apple asterisk atom axe baby backpack balloon banana barrel bean beer bell binary \
    binoculars bird birdhouse bomb bone book-open book-open-text bookmark boom-box bot bottle-wine braces \
    brick-wall briefcase brush bug building building-2 bus cake cake-slice camera candy candy-cane car \
    car-taxi-front cassette-tape castle cat chart-line chef-hat cherry chess-knight chess-queen church circle \
    circuit-board citrus clapperboard cloud cloud-fog cloud-lightning cloud-moon cloud-rain cloud-snow cloud-sun \
    clover coffee cog compass construction cookie cpu croissant cross crown cuboid diamond dices disc-3 \
    disc-album dna dog donut drafting-compass drama droplet droplets drum dumbbell earth eclipse face-grinning \
    factory feather film fish fish-symbol flame flame-kindling flask-conical flower flower-2 footprints frame \
    gamepad-2 gem ghost gift glasses globe graduation-cap grape guitar hammer hand-metal hard-hat hash \
    hat-glasses haze headphones heart heart-pulse hexagon hop hourglass house ice-cream-cone image infinity \
    joystick kayak key-round keyboard keyboard-music lamp lamp-ceiling lamp-desk lamp-floor landmark leaf library \
    lightbulb lighthouse lollipop luggage map martini medal megaphone mic-vocal microscope monitor moon moon-star \
    mosque mountain mountain-snow mouse mouse-pointer music newspaper notebook-pen orbit origami palette panda \
    paperclip party-popper paw-print pen-tool pencil pencil-ruler piano pickaxe pill pin pizza plane popcorn \
    popsicle printer puzzle pyramid quote rabbit radar radio rainbow robot-arm rocket rose ruler sailboat \
    satellite satellite-dish save school scissors scroll scroll-text shapes shell shield ship ship-wheel shirt \
    shovel skull snowflake sofa soup sparkles spool sprout square-terminal squirrel stamp star stethoscope \
    sticker sun sun-dim sun-medium sunrise sunset swords telescope tent tent-tree terminal thermometer-snowflake \
    thermometer-sun ticket tornado toy-brick tractor traffic-cone train-front tram-front tree-deciduous tree-palm \
    tree-pine trees triangle triangle-right trophy turntable turtle umbrella utensils vegan volleyball \
    wand-sparkles waves-horizontal wheat wind wine wrench zap";

/// The fonts that Windows 10 and 11 have and a theme can ask for. Empty is Glint's own.
const FONTS: [&str; 26] = [
    "",
    "Bahnschrift",
    "Georgia",
    "Cambria",
    "Constantia",
    "Candara",
    "Corbel",
    "Calibri",
    "Palatino Linotype",
    "Sitka Text",
    "Franklin Gothic Medium",
    "Trebuchet MS",
    "Verdana",
    "Consolas",
    "Cascadia Mono",
    "Cascadia Code",
    "Courier New",
    "Lucida Console",
    "Segoe Print",
    "Segoe Script",
    "Ink Free",
    "Comic Sans MS",
    "Impact",
    "Gabriola",
    "MV Boli",
    "Segoe UI Variable",
];

/// Those that only a name can be written in, and no list of files.
const FOR_HEADS: [&str; 7] = [
    "Impact",
    "Segoe Print",
    "Segoe Script",
    "Ink Free",
    "Gabriola",
    "MV Boli",
    "Comic Sans MS",
];

/// What every mood and every color is called, with the words for it in each language.
fn entries() -> impl Iterator<Item = (String, [&'static str; Tongue::ALL.len()])> {
    let moods = moods::all().map(|mood| (mood.name(), mood.says));
    moods.chain(SHADES.iter().map(|shade| (shade.name(), shade.says)))
}

#[test]
fn a_table_has_words_for_everything_in_every_language() {
    let mut names = BTreeSet::new();
    for (name, says) in entries() {
        let is_a_word = |letter: char| letter.is_ascii_lowercase() || letter.is_ascii_digit() || letter == ' ';
        assert!(name.len() <= 16 && name.chars().all(is_a_word), "{name}");
        for (tongue, listed) in Tongue::ALL.iter().zip(says) {
            let words: Vec<&str> = listed.split(' ').collect();
            assert!(words.iter().all(|word| !word.is_empty()), "{name} ({tongue:?})");
        }
        assert!(names.insert(name.clone()), "{name} is there twice");
    }
    // The sixty to ninety moods that come to mind first, and the names of colors.
    assert!(names.len() >= 120, "{}", names.len());
}

#[test]
fn a_word_means_one_thing_in_its_language() {
    for (at, tongue) in Tongue::ALL.iter().enumerate() {
        let mut seen = BTreeSet::new();
        for (name, says) in entries() {
            for word in says[at].split(' ') {
                assert!(
                    seen.insert(folded(word)),
                    "{word} of {name} ({tongue:?}) is there twice"
                );
            }
        }
    }
}

#[test]
fn a_stem_is_long_enough_to_mean_something() {
    for (name, says) in entries() {
        for (tongue, listed) in Tongue::ALL.iter().zip(says) {
            let least = match tongue {
                Tongue::Arabic | Tongue::Russian | Tongue::Hebrew => 3,
                Tongue::Chinese => usize::MAX,
                _ => 4,
            };
            for word in listed.split(' ').filter(|word| word.contains('*')) {
                let letters = word.trim_matches('*').chars().count();
                assert!(letters >= least, "{word} of {name} ({tongue:?})");
                // Only German puts the word that counts at the end of another.
                assert!(!word.starts_with('*') || *tongue == Tongue::German, "{word} of {name}");
            }
        }
    }
}

#[test]
fn every_sign_that_a_table_names_is_there() {
    let signs: BTreeSet<&str> = SIGNS.split_whitespace().collect();
    let of_moods = moods::all().flat_map(|mood| mood.signs);
    let of_families = FAMILIES.iter().flat_map(|family| family.emblems);
    for sign in of_moods.chain(of_families) {
        assert!(signs.contains(sign), "{sign}");
        assert!(matches!(Motif::parse(sign), Some(Motif::Sign(_))), "{sign}");
    }
    for one in FAMILIES.iter().flat_map(|family| family.stickers).copied().flatten() {
        let shown = one.sticker().unwrap().draw;
        assert!(!matches!(shown, Motif::Sign(_)) || signs.contains(one.draw), "{one:?}");
        assert!(!matches!(shown, Motif::Own(_)), "{one:?}");
    }
}

#[test]
fn every_font_is_one_that_windows_has() {
    for family in FAMILIES {
        for body in family.bodies {
            assert!(FONTS.contains(&body.font) && FONTS.contains(&body.code), "{body:?}");
            assert!(!FOR_HEADS.contains(&body.font), "{body:?} is hard to read");
        }
        for header in family.headers {
            assert!(FONTS.contains(&header.font), "{}", header.font);
        }
    }
    for font in moods::all().filter_map(|mood| mood.font) {
        assert!(FONTS.contains(&font), "{font}");
    }
}

#[test]
fn a_family_has_enough_to_choose_from() {
    /// Fails unless `all` are at least `least`, and none of them is there twice.
    fn are_some<T: PartialEq>(all: &[T], least: usize, what: &str) {
        assert!(all.len() >= least, "{what}: {}", all.len());
        let is_double = |at: usize| all.iter().skip(at + 1).any(|other| *other == all[at]);
        assert!(!(0..all.len()).any(is_double), "{what} has one twice");
    }
    assert!((18..=24).contains(&FAMILIES.len()));
    for family in FAMILIES {
        let what = |of: &str| format!("the {of} of {:?}", family.kin);
        are_some::<Shapes>(family.shapes, 4, &what("shapes"));
        are_some::<Files>(family.files, 4, &what("files"));
        are_some::<Header>(family.headers, 4, &what("headers"));
        are_some::<Toolbar>(family.toolbars, 5, &what("toolbars"));
        are_some::<Scenery>(family.sceneries, 4, &what("sceneries"));
        are_some(family.stories, 4, &what("stories"));
        are_some(family.bodies, 1, &what("bodies"));
        are_some(family.tags, 2, &what("tags"));
        are_some(family.emblems, 4, &what("emblems"));
        are_some(family.stickers, 1, &what("stickers"));
        assert!(family.tags.iter().all(|tag| tag.len() <= 16), "{:?}", family.tags);
    }
}

#[test]
fn a_mood_leads_somewhere() {
    for mood in moods::all() {
        assert!(!mood.kin.is_empty(), "{}", mood.name());
        assert!(
            (1..=14).contains(&mood.weight) && (-12..=12).contains(&mood.dark),
            "{}",
            mood.name()
        );
    }
    for shade in SHADES {
        assert!(!shade.kin.is_empty(), "{}", shade.name());
    }
}
