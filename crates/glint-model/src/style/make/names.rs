//! Names for themes: two words that fit what is seen in one and the color it is in.
//!
//! A name is one that was thought up for such a theme (`Low Tide`), or a word for its color or for its time of day
//! before one for what it shows (`Cobalt Harbor`, `Quiet Harbor`). Every first word goes with every second one it can
//! meet, which is why the lists hold no word that is funny in the wrong company.

use super::super::ThemeFile;
use super::Facet;
use super::dice::Dice;
use super::kinship;
use super::oklch::Oklch;
use super::photo::PHOTO;
use crate::store::Theme;
use sights::Sight;

mod sights;

/// A color, by the hues it begins and ends at, and what it can be called in a name.
struct Hue {
    /// The hue it begins at, in degrees. It ends where the next one begins.
    from: f64,
    /// Words for it in the dark.
    night: &'static [&'static str],
    /// Words for it there, where it glows.
    neon: &'static [&'static str],
    /// Words for it on paper.
    day: &'static [&'static str],
}

/// The words for a theme without a color.
const GRAYS: Hue = Hue {
    from: 0.,
    night: &["Graphite", "Slate", "Flint", "Silver", "Charcoal", "Onyx"],
    neon: &[],
    day: &["Chalk", "Silver", "Slate", "Pewter", "Ivory", "Linen"],
};

/// The words for each color, round the wheel. What comes before the first of them is a pink still.
const HUES: [Hue; 10] = [
    Hue {
        from: 14.,
        night: &["Garnet", "Ruby", "Scarlet", "Crimson", "Carmine"],
        neon: &["Scarlet", "Ruby", "Crimson"],
        day: &["Poppy", "Scarlet", "Vermilion", "Cinnabar", "Paprika"],
    },
    Hue {
        from: 41.,
        night: &["Copper", "Amber", "Russet", "Sienna", "Persimmon"],
        neon: &["Tangerine", "Amber", "Persimmon"],
        day: &["Apricot", "Amber", "Terracotta", "Tangerine", "Clementine"],
    },
    Hue {
        from: 74.,
        night: &["Golden", "Tawny", "Honey", "Ochre", "Topaz"],
        neon: &["Golden", "Honey", "Canary"],
        day: &["Golden", "Saffron", "Lemon", "Marigold", "Honey"],
    },
    Hue {
        from: 111.,
        night: &["Olive", "Bracken", "Willow", "Absinthe"],
        neon: &["Lime", "Absinthe", "Citron"],
        day: &["Olive", "Willow", "Lime", "Pistachio"],
    },
    Hue {
        from: 136.,
        night: &["Moss", "Juniper", "Jade", "Emerald", "Malachite"],
        neon: &["Emerald", "Jade", "Clover"],
        day: &["Sage", "Fern", "Mint", "Laurel", "Emerald"],
    },
    Hue {
        from: 173.,
        night: &["Teal", "Verdigris", "Turquoise", "Spruce"],
        neon: &["Turquoise", "Teal", "Aqua"],
        day: &["Seafoam", "Celadon", "Teal", "Turquoise"],
    },
    Hue {
        from: 216.,
        night: &["Cobalt", "Sapphire", "Cerulean", "Lapis"],
        neon: &["Cobalt", "Cerulean", "Sapphire"],
        day: &["Cerulean", "Denim", "Cornflower", "Cobalt", "Chambray"],
    },
    Hue {
        from: 268.,
        night: &["Indigo", "Iris", "Ultramarine", "Larkspur"],
        neon: &["Ultramarine", "Indigo"],
        day: &["Indigo", "Iris", "Hyacinth", "Periwinkle", "Bluebell"],
    },
    Hue {
        from: 288.,
        night: &["Violet", "Plum", "Amethyst", "Damson"],
        neon: &["Violet", "Amethyst", "Ultraviolet"],
        day: &["Lilac", "Lavender", "Wisteria", "Violet", "Thistle"],
    },
    Hue {
        from: 326.,
        night: &["Magenta", "Rose", "Orchid", "Mulberry", "Cerise"],
        neon: &["Magenta", "Cerise", "Orchid"],
        day: &["Rose", "Peony", "Blush", "Camellia", "Carnation"],
    },
];

/// Words for the time of day, for the dark and for the light.
const HOURS: [&[&str]; 2] = [&["Midnight", "Evening", "Moonlit"], &["Morning", "Daylight", "Sunlit"]];

/// Words that go before any place.
const PLACES: [&[&str]; 2] = [
    &["Velvet", "Quiet", "Distant", "Hidden", "Sleeping", "Secret", "Silent"],
    &["Quiet", "Pale", "Distant", "Gentle", "Bright", "Little", "Waking"],
];

/// Words that go before any thing: nobody has seen a distant pencil.
const THINGS: [&[&str]; 2] = [
    &["Velvet", "Quiet", "Forgotten", "Secret", "Lamplit"],
    &["Quiet", "Sunday", "Little", "Favorite", "Everyday", "Borrowed"],
];

/// What has an hour of its own, and isn't seen at another.
const TIMED: &[&str] = &[
    "Sunset",
    "Sunrise",
    "Sundown",
    "Dusk",
    "Evening",
    "Afterglow",
    "Twilight",
    "Matinee",
    "Moon",
    "Stars",
    "Starlight",
    "Aurora",
    "Eclipse",
];

/// What the lists could say and must not: names that something has already, and those that people would laugh at.
const TAKEN: &[&str] = &[
    "Bright Horizon",
    "Clover Field",
    "Crimson Tide",
    "Golden Harvest",
    "Golden Monsoon",
    "Golden Rain",
    "Hidden Valley",
    "Honey Moon",
    "Laurel Canyon",
    "Mint Desktop",
    "Morning Edition",
    "Mulberry Harbor",
    "Olive Garden",
    "Onyx Studio",
    "Pale Moon",
    "Quiet Silence",
    "Rose Parade",
    "Ruby Ridge",
    "Scarlet Letter",
    "Sunday Silence",
    "Topaz Studio",
];

/// How much color an accent has to have to be called by it.
const COLORED: f64 = 0.045;
/// How much it has where it glows.
const GLOWING: f64 = 0.17;

/// A name for `theme`, which another `seed` makes another.
#[must_use]
pub fn name(seed: u64, theme: &ThemeFile) -> String {
    let is_dark = theme.mode == Some(Theme::Dark);
    // Two themes of one seed are not called the same.
    let accent = theme.style.palette(is_dark).accent.map(|accent| accent.first().hex());
    let mut dice = Dice::new(seed).about("name").about(&accent.unwrap_or_default());
    let is_picture = theme.tags.iter().any(|tag| tag == PHOTO);
    // How many of a hundred have a whole name, and of the others a color.
    let (sight, manners, whole, colored) = if is_picture {
        (const { &sights::PICTURE }, THINGS, 14, 88)
    } else {
        let (sight, manners) = sight_of(theme, is_dark, &mut dice);
        (sight, manners, 36, 62)
    };
    if dice.chance(whole) {
        return one_of(if is_dark { sight.night } else { sight.day }, &mut dice).to_owned();
    }
    let noun = one_of(sight.nouns, &mut dice);
    let color = color_of(theme, is_dark).filter(|_| dice.chance(colored));
    let words = color.unwrap_or_else(|| {
        let says_an_hour = !TIMED.contains(&noun) && dice.chance(30);
        let words = if says_an_hour { HOURS } else { manners };
        words[usize::from(!is_dark)]
    });
    let free: Vec<String> = words
        .iter()
        .map(|first| format!("{first} {noun}"))
        .filter(|name| !TAKEN.contains(&&**name))
        .collect();
    dice.pick(&free).cloned().unwrap_or_else(|| format!("Quiet {noun}"))
}

/// One of the names in `listed`, which have a comma between two.
fn one_of(listed: &'static str, dice: &mut Dice) -> &'static str {
    let names: Vec<&str> = listed.split(", ").collect();
    dice.pick(&names).copied().unwrap_or(listed)
}

/// The words for the color that carries `theme` in the `dark` or in the light. None where it names no color.
fn color_of(theme: &ThemeFile, is_dark: bool) -> Option<&'static [&'static str]> {
    let accent = Oklch::of(theme.style.palette(is_dark).accent?.first());
    let hue = if accent.chroma < COLORED {
        &GRAYS
    } else {
        HUES.iter()
            .rev()
            .find(|hue| hue.from <= accent.hue)
            .or_else(|| HUES.last())?
    };
    Some(if !is_dark {
        hue.day
    } else if accent.chroma < GLOWING {
        hue.night
    } else {
        hue.neon
    })
}

/// What is seen in `theme`, and the words that can go before that: its weather now and then, else its scene, else what
/// its family is about.
fn sight_of(theme: &ThemeFile, is_dark: bool, dice: &mut Dice) -> (&'static Sight, [&'static [&'static str]; 2]) {
    let weather = sights::of_weather(theme.style.sky_in(is_dark).weather);
    if let Some(weather) = weather.filter(|_| dice.chance(30)) {
        return (weather, PLACES);
    }
    let manners = |is_a_place: bool| if is_a_place { PLACES } else { THINGS };
    let scene = theme.style.scene_in(is_dark).scene;
    if let Some(sight) = sights::of_scene(scene) {
        return (sight, manners(sights::is_a_view(scene)));
    }
    let kin = kinship::family_of(theme, Facet::Bar, dice).kin;
    (sights::of_kin(kin), manners(sights::is_a_place(kin)))
}

#[cfg(test)]
mod tests;
