use super::super::super::{GlassKind, GlassOn, Motif};
use super::super::families::Kin;
use super::super::moods;
use super::super::oklch::Oklch;
use super::super::shades::SHADES;
use super::super::speech::Tongue;
use super::*;

/// What people type in each language, and what a theme of it is tagged with.
const SAID: [&[(&str, &str)]; Tongue::ALL.len()] = [
    &[
        ("rainy night in Tokyo", "rain night tokyo"),
        ("coffee", "coffee"),
        ("my grandmother's garden", "grandma garden"),
        ("black cat", "black cat"),
        ("Midnight City!", "midnight city"),
        ("make me a cozy autumn theme please", "cozy autumn"),
        ("80s arcade", "80s arcade"),
        ("my old computer", "old computer"),
        ("frutiger aero", "frutiger aero"),
        ("a window of liquid glass", "liquid glass"),
        ("skiing in the mountains", "skiing mountain"),
        ("Mom's kitchen", "mom kitchen"),
        ("the 80’s", "80s"),
        ("50s diner", "diner"),
    ],
    &[
        ("ليل", "night"),
        ("مطر", "rain"),
        ("قهوة", "coffee"),
        ("حديقة الجدة", "garden grandma"),
        ("خريف", "autumn"),
        ("أسود", "black"),
        ("أزرق", "blue"),
        ("رمضان", "ramadan"),
        ("قطة", "cat"),
        ("سبورة", "chalkboard"),
        ("كاتدرائية", "cathedral"),
    ],
    &[
        ("Nacht", "night"),
        ("Herbstwald", "autumn forest"),
        ("Kaffee und Kuchen", "coffee candy"),
        ("Dunkelblau", "navy"),
        ("Sonnenuntergang", "sunset"),
        ("Weltraum", "space"),
        ("Omas Garten", "grandma garden"),
        ("Schneesturm", "snow storm"),
        ("Zeitung", "news"),
        ("alter Computer", "old computer"),
        ("Klosterkirche", "cathedral"),
        ("Mutter", "family"),
        ("50er", "50s"),
        ("Korea", "korea"),
    ],
    &[
        ("noche de verano en la playa", "night summer beach"),
        ("lluvia", "rain"),
        ("rojo y negro", "red black"),
        ("montaña", "mountain"),
        ("gato negro", "cat black"),
        ("invierno", "winter"),
        ("ordenador antiguo", "old computer"),
        ("pizarra", "chalkboard"),
    ],
    &[
        ("noc", "night"),
        ("deszcz", "rain"),
        ("góry", "mountain"),
        ("las jesienią", "forest autumn"),
        ("kawa", "coffee"),
        ("czarny", "black"),
        ("niebieski", "blue"),
        ("morze", "sea"),
        ("święta", "christmas"),
        ("stary komputer", "old computer"),
        ("kościół", "cathedral"),
    ],
    &[
        ("pôr do sol na praia", "sunset beach"),
        ("chuva", "rain"),
        ("jardim da vovó", "garden grandma"),
        ("floresta", "forest"),
        ("verde e amarelo", "green yellow"),
        ("noite", "night"),
        ("inverno", "winter"),
        ("computador antigo", "old computer"),
        ("lousa", "chalkboard"),
    ],
    &[
        ("ночь", "night"),
        ("дождь", "rain"),
        ("горы", "mountain"),
        ("бабушкин сад", "grandma garden"),
        ("чёрный", "black"),
        ("синий", "blue"),
        ("осень", "autumn"),
        ("кофе", "coffee"),
        ("космос", "space"),
        ("книги", "library"),
        ("старый компьютер", "old computer"),
        ("лыжи", "winter"),
    ],
    &[
        ("gece", "night"),
        ("yağmur", "rain"),
        ("dağ", "mountain"),
        ("deniz", "sea"),
        ("kahve", "coffee"),
        ("sonbahar", "autumn"),
        ("kış", "winter"),
        ("siyah", "black"),
        ("mavi", "blue"),
        ("uzay", "space"),
        ("büyükannemin bahçesi", "grandma garden"),
        ("eski bilgisayar", "old computer"),
        ("kara tahta", "chalkboard"),
    ],
    &[
        ("夜晚", "night"),
        ("下雨", "rain"),
        ("山", "mountain"),
        ("大海", "sea"),
        ("咖啡", "coffee"),
        ("奶奶的花园", "grandma garden"),
        ("黑色", "black"),
        ("蓝色", "blue"),
        ("太空", "space"),
        ("秋天", "autumn"),
        ("老电脑", "old computer"),
        ("教堂", "cathedral"),
    ],
    &[
        ("לילה", "night"),
        ("לילה גשום", "night rain"),
        ("ממתקים", "candy"),
        ("מפות ישנות", "travel retro"),
        ("קפה ועוגה", "coffee candy"),
        ("הגינה של סבתא", "garden grandma"),
        ("אני רוצה ערכת נושא נעימה לסתיו, בבקשה", "cozy autumn"),
        ("הרים", "mountain"),
        ("שקיעה בחוף הים", "sunset beach"),
        ("חתול שחור", "cat black"),
        ("כחול", "blue"),
        ("חלל", "space"),
        ("המחשב הישן שלי", "old computer"),
        ("לוח גיר", "chalkboard"),
        ("קתדרלה", "cathedral"),
        ("הים התיכון", "mediterranean"),
        ("בית הקפה", "coffee"),
        ("מיטה מעץ, על שפת הים", "wood beach"),
        ("כלב", "dog"),
        ("לחם", "food"),
    ],
];

/// What a theme of `words` is tagged with, before the tags of its family.
fn tags_of(words: &str) -> Vec<String> {
    words::asked(words, 1).map(|(_, wish, _)| wish.tags).unwrap_or_default()
}

/// Themes of `words`, each of another seed.
fn themes_of(words: &str) -> Vec<ThemeFile> {
    (0..60).map(|seed| from_words(words, seed)).collect()
}

#[test]
fn words_of_every_language_reach_what_they_mean() {
    for (tongue, pairs) in Tongue::ALL.iter().zip(SAID) {
        for (words, tags) in pairs {
            assert_eq!(tags_of(words).join(" "), *tags, "{words} ({tongue:?})");
        }
    }
}

/// Fails unless the first word in each language, out of what a thing `says`, leads to it and to nothing else.
fn are_found(says: [&str; Tongue::ALL.len()]) {
    let english: Vec<String> = says[0]
        .split(' ')
        .map(|word| word.trim_matches('*').replace('_', " "))
        .collect();
    for (tongue, listed) in Tongue::ALL.iter().zip(says) {
        let first = listed.split(' ').next().unwrap().trim_matches('*').replace('_', " ");
        let tags = tags_of(&first);
        assert!(
            tags.len() == 1 && english.contains(&tags[0]),
            "{first} ({tongue:?}) is {tags:?}"
        );
    }
}

#[test]
fn every_color_is_known_in_every_language() {
    for shade in SHADES {
        are_found(shade.says);
    }
}

#[test]
fn every_mood_is_known_in_every_language() {
    for mood in moods::all() {
        are_found(mood.says);
    }
}

#[test]
fn it_does_not_matter_how_a_word_is_written() {
    for (plain, other) in [
        ("coffee", "COFFEE"),
        ("coffee", "  coffee!! "),
        ("sakura", "Sakura..."),
        ("yağmur", "yagmur"),
        ("montaña", "montana"),
        ("чёрный", "черный"),
        ("أزرق", "ازرق"),
        ("לילה", "לַיְלָה"),
        ("תל אביב", "תל־אביב"),
        ("jardim da vovó", "jardim da vovo"),
    ] {
        assert_eq!(tags_of(plain), tags_of(other), "{other}");
        let (one, other) = (from_words(plain, 9), from_words(other, 9));
        assert_eq!(one.style, other.style, "{plain}");
    }
}

#[test]
fn a_theme_shows_what_was_said() {
    let shows = |words: &str, is_so: fn(&ThemeFile) -> bool| percent(&themes_of(words), is_so);
    assert_eq!(shows("night", is_dark), 100);
    assert_eq!(shows("rainy night in Tokyo", is_dark), 100);
    assert_eq!(shows("minimal white", is_dark), 0);
    assert_eq!(shows("dark academia", is_dark), 100);
    assert_eq!(shows("light academia", is_dark), 0);
    let weather = |theme: &ThemeFile| theme.style.sky_in(is_dark(theme)).weather;
    let scene = |theme: &ThemeFile| theme.style.scene_in(is_dark(theme)).scene;
    assert_eq!(
        percent(&themes_of("rain"), |theme| weather(theme) == Weather::Rain),
        100
    );
    assert_eq!(
        percent(&themes_of("snow"), |theme| weather(theme) == Weather::Snow),
        100
    );
    for (words, wanted) in [
        ("mountains", Scene::Peaks),
        ("deep forest", Scene::Forest),
        ("cherry blossom", Scene::Blossom),
        ("coral reef", Scene::Reef),
        ("Wüste", Scene::Dunes),
        ("city at night", Scene::City),
    ] {
        let often = percent(&themes_of(words), |theme| scene(theme) == wanted);
        assert!(often >= 80, "{words}: {often}");
    }
}

#[test]
fn a_window_is_made_of_the_glass_that_was_asked_for() {
    let kinds = [
        ("liquid glass", GlassKind::Soft),
        ("crystal", GlassKind::Clear),
        ("زجاج سائل", GlassKind::Soft),
    ];
    for (words, kind) in kinds {
        for theme in themes_of(words) {
            let glass = theme.style.glass;
            assert_ne!(glass.on, GlassOn::None, "{words}: {}", theme.name);
            assert_eq!(glass.kind, kind, "{words}: {}", theme.name);
        }
    }
}

#[test]
fn a_color_that_was_named_carries_the_theme() {
    for named in ["red", "orange", "green", "teal", "blue", "purple", "pink"] {
        let shade = SHADES.iter().find(|shade| shade.name() == named).unwrap();
        for theme in themes_of(named) {
            for dark in [false, true] {
                let accent = Oklch::of(theme.style.palette(dark).accent.unwrap().first());
                let away = accent.way_to(shade.tint.shade().hue).abs();
                assert!(accent.chroma > 0.07 && away <= 15., "{named}: {accent:?}");
            }
        }
    }
    // On paper a yellow is no ink, so it is the window or marks what is selected.
    for theme in themes_of("yellow") {
        let day = theme.style.light;
        let is_yellow = |fill: Option<Fill>| {
            let own = Oklch::of(fill.unwrap_or(Fill::plain(Color::WHITE)).first());
            own.chroma > 0.09 && (75. ..=112.).contains(&own.hue)
        };
        assert!(is_yellow(theme.style.dark.accent), "{:?}", theme.style.dark.accent);
        assert!(is_yellow(day.window) || is_yellow(day.selection), "{:?}", day.window);
    }
    for theme in themes_of("black and gold") {
        let window = theme.style.dark.window.unwrap();
        assert!(is_dark(&theme) && Oklch::of(window.first()).light < 0.2);
    }
}

#[test]
fn what_two_words_have_in_common_counts_for_more() {
    /// How many themes are made of each text.
    const MANY: u64 = 120;
    let often = |words: &str, kin: Kin| {
        let asked = (0..MANY).filter_map(|seed| words::asked(words, seed));
        asked.filter(|(family, _, _)| family.kin == kin).count()
    };
    for (one, other, kin) in [
        ("old", "piano", Kin::Vinyl),
        ("winter", "forest", Kin::Fog),
        ("rain", "city", Kin::Glass),
    ] {
        let both = often(&format!("{one} {other}"), kin);
        let in_turns = usize::midpoint(often(one, kin), often(other, kin));
        assert!(
            both > in_turns + 10,
            "{one} {other}: {both} of {MANY}, and {in_turns} where one of them is asked"
        );
    }
}

#[test]
fn a_theme_is_called_what_was_said() {
    for (words, name) in [
        ("rainy night in tokyo", "Rainy Night in Tokyo"),
        ("my grandmother's garden", "My Grandmother's Garden"),
        ("make me a coffee theme please", "Coffee"),
        ("80s arcade", "80s Arcade"),
        ("noche de verano", "Noche de verano"),
        ("istanbul", "Istanbul"),
        ("奶奶的花园", "奶奶的花园"),
        ("ليل", "ليل"),
        ("הגינה של סבתא", "הגינה של סבתא"),
        ("ערכת נושא של קפה בבקשה", "קפה"),
        ("zorblax", "Zorblax"),
    ] {
        assert_eq!(from_words(words, 2).name, name);
    }
    // A sentence, a list and a mode are no names.
    for words in [
        "something dark with a lot of green in it and rain on the window please",
        "red, blue, green, yellow",
        "dark mode",
    ] {
        let theme = from_words(words, 2);
        assert_eq!(theme.name, name(2, &theme), "{words}");
    }
}

#[test]
fn a_word_nobody_knows_has_a_look_of_its_own() {
    let kins = |words: &str| -> BTreeSet<String> {
        let asked = (0..20).filter_map(|seed| words::asked(words, seed));
        asked.map(|(family, _, _)| format!("{:?}", family.kin)).collect()
    };
    let all: BTreeSet<String> = ["zorblax", "quibbix", "Mirelda", "ffff", "x7", "blorp", "Tunkal", "vrsk"]
        .iter()
        .flat_map(|words| {
            let own = kins(words);
            assert_eq!(own.len(), 1, "{words} is {own:?}");
            own
        })
        .collect();
    assert!(all.len() >= 4, "{all:?}");
    let zorblax = themes_of("zorblax");
    assert!(zorblax.iter().all(|theme| theme.mode == zorblax[0].mode));
    assert!(zorblax.iter().any(|theme| theme.style != zorblax[0].style));
}

#[test]
fn nothing_said_is_a_surprise() {
    for words in ["", "   ", "???", "the", "a theme please", "\u{200f}\u{fe0f}"] {
        assert_eq!(from_words(words, 13), surprise(13), "{words:?}");
    }
}

#[test]
fn an_emoji_takes_the_place_of_glints_mark() {
    for (words, emoji) in [
        ("🦊", "🦊"),
        ("my fox 🦊 theme", "🦊"),
        ("❤", "❤\u{fe0f}"),
        ("👩‍🚀 space", "👩"),
    ] {
        let theme = from_words(words, 4);
        assert_eq!(theme.style.emblem, Motif::parse(emoji), "{words}");
        assert_eq!(ThemeFile::parse(&theme.text().unwrap()).unwrap(), theme);
    }
}

#[test]
fn a_whole_book_is_read_no_further_than_its_first_lines() {
    let book = "rain over the old harbor and coffee for everybody ".repeat(20_000);
    let start: String = book.chars().take(300).collect();
    assert_eq!(from_words(&book, 6), from_words(&start, 6));
    let one = "ab".repeat(100_000);
    assert!(from_words(&one, 6).name.chars().count() < 24);
}
