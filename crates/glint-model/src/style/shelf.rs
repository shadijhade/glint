//! The shelf that the community's themes stand on: what is known of each, how one is found, and in what order they stand.

use super::make::{self, folded, oklch::Oklch};
use super::{
    BackdropFx, BackdropSource, Color, Fill, Listed, Moves, Palette, Scene, Shade, Sticker, Style, ThemeFile, choice,
};
use crate::english;
use crate::store::Theme;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::rc::Rc;

choice! {
    /// In what order themes stand.
    Order {
        /// Those that were downloaded most come first. Those that are about as popular as each other stand by color.
        Popular "popular" english!("Popular"),
        /// Those that were in the last seven days.
        Rising "rising" english!("This week"),
        /// Those that came last.
        // For translators: in what order themes hang: those that came last are first.
        New "new" english!("Newest"),
        /// By name.
        Name "name" english!("Name"),
        /// Paper first, then the colors as on a wheel, and ink last.
        Color "color" english!("Color"),
    } default Popular
}

/// From how much chroma on the eye sees a color and not a gray, on a ground and on a sign.
const COLORED: f64 = 0.045;

/// How many downloads are as good as none: those of a few people, and of whoever tried it out.
const A_FEW: u64 = 10;

/// What is known of a theme, read from it once.
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    /// The colors it is of, the plainest first.
    pub shades: Vec<Shade>,
    /// What those are called, in English and in the window's language, [`folded`].
    called: Vec<String>,
    /// Whether it is made for the light. One that turns with Windows is made for both.
    pub by_day: bool,
    /// Whether it is made for the dark.
    pub by_night: bool,
    /// Whether something moves in it by day, and by night. Nothing does in a mode that it isn't made for.
    moves: [bool; 2],
    /// How many drawings of its own it has.
    pub drawings: usize,
    /// Its name and its author's, its tags, and what else it is found by, all [`folded`].
    name: String,
    author: String,
    tags: Vec<String>,
    of_it: String,
    about: String,
    /// Where it stands among the colors.
    hue: Hue,
}

/// The picture behind the window that is worked out in `worn`, where there is something of it to see.
fn backdrop_in(worn: &Style) -> Option<&BackdropFx> {
    worn.backdrop.as_ref().filter(|backdrop| !backdrop.strength.is_none())
}

/// Whether something moves in the `dark` or in the light in `worn`, which is a style as it is in that mode.
fn moves_in(worn: &Style, dark: bool) -> bool {
    let is_alive = |sticker: &Sticker| sticker.moves != Moves::Still || (sticker.fps > 0 && !sticker.frames.is_empty());
    let mut stickers = worn.stickers.iter();
    let sticks = stickers.any(|sticker| sticker.is_in(dark) && is_alive(sticker));
    let flies = !worn.sky_in(dark).is_none() || worn.emitters.are_in(dark);
    sticks || flies || backdrop_in(worn).is_some_and(BackdropFx::moves)
}

impl Facts {
    /// What is known of `theme`. `said` says a word of Glint's own in the window's language: a theme is found by it, and by
    /// the English one.
    #[must_use]
    pub fn of(theme: &ThemeFile, said: impl Fn(&'static str) -> String) -> Self {
        let (by_day, by_night) = match theme.mode {
            Some(Theme::Light) => (true, false),
            Some(Theme::Dark) => (false, true),
            Some(Theme::System) | None => (true, true),
        };
        let (style, shades) = (&theme.style, theme.shades());
        let mut words = Vec::new();
        let mut moves = [false; 2];
        // What only the other mode has nobody sees.
        for (is_made, dark, mode) in [(by_day, false, english!("Light")), (by_night, true, english!("Dark"))] {
            if !is_made {
                continue;
            }
            let worn = style.resolved_for(dark);
            moves[usize::from(dark)] = moves_in(&worn, dark);
            let (sky, scene) = (worn.sky_in(dark), worn.scene_in(dark));
            words.push(mode);
            if !sky.is_none() {
                words.push(sky.weather.name());
            }
            if !scene.is_none() && scene.scene != Scene::Own {
                words.push(scene.scene.name());
            }
            if let Some(BackdropSource::Preset(preset)) = backdrop_in(&worn).map(|backdrop| &backdrop.what) {
                words.push(preset.name());
            }
        }
        let called = shades.iter().map(|shade| {
            let name = shade.name();
            folded(&format!("{name} {}", said(name)))
        });
        let called = called.collect();
        let words = words.into_iter().flat_map(|word| [word.to_owned(), said(word)]);
        let fonts = [&theme.font, &theme.head_font, &theme.code_font, &theme.number_font];
        let of_it: Vec<String> = words.chain(fonts.into_iter().cloned()).collect();
        Self {
            shades,
            by_day,
            by_night,
            moves,
            drawings: style.drawings.iter().count(),
            name: folded(&theme.name),
            author: folded(&theme.author),
            tags: theme.tags.iter().map(|tag| folded(tag)).collect(),
            called,
            of_it: folded(&of_it.join(" ")),
            about: folded(&theme.about),
            hue: Hue::of(style.palette(by_night), by_night),
        }
    }

    /// Whether something moves in it in the `dark` or in the light, or in any of its modes where neither is asked for.
    #[must_use]
    pub const fn moves_in(&self, dark: Option<bool>) -> bool {
        let [by_day, by_night] = self.moves;
        match dark {
            Some(false) => by_day,
            Some(true) => by_night,
            None => by_day || by_night,
        }
    }

    /// How well it answers each of `words`, and the color it was found by where nothing in it says the word for that. None
    /// where it doesn't answer one of them.
    fn answers(&self, words: &[Word]) -> Option<(u32, Option<Shade>)> {
        let (mut all, mut looks) = (0, None);
        for word in words {
            // What only means the same says less than the word itself, wherever it is.
            let meant = word.meant.iter().map(|meant| self.says(meant).min(4)).max();
            let says = self.says(&word.typed).max(meant.unwrap_or(0));
            let shade = self.shade_called(word);
            // Its colors say more than the story it is told with.
            all += match shade {
                Some(shade) if says < COLOR_SAYS => {
                    looks = looks.or(Some(shade));
                    COLOR_SAYS
                }
                _ if says > 0 => says,
                _ => return None,
            };
        }
        Some((all, looks))
    }

    /// How much there is in it that says `word`, which is [`folded`] too.
    fn says(&self, word: &str) -> u32 {
        let tagged = self.tags.iter().map(|tag| match tag == word {
            true => 6,
            false if begins(tag, word) => 4,
            false => 0,
        });
        let best = [
            (self.name.starts_with(word), 8),
            (begins(&self.name, word), 7),
            (begins(&self.author, word), 5),
            (begins(&self.of_it, word), 3),
            (begins(&self.about, word), 1),
        ];
        let best = best.into_iter().filter(|(does, _)| *does).map(|(_, much)| much);
        best.chain(tagged).max().unwrap_or(0)
    }

    /// The color of it that `word` is the name of.
    fn shade_called(&self, word: &Word) -> Option<Shade> {
        let is_it = |called: &&String| {
            begins(called, &word.typed)
                || word
                    .meant
                    .iter()
                    .any(|meant| called.split(' ').any(|name| name == meant))
        };
        let nth = self.called.iter().position(|called| is_it(&called))?;
        self.shades.get(nth).copied()
    }
}

/// How much it counts that a theme is of the color that was typed: more than a word of the line about it, and less than
/// one of its tags.
const COLOR_SAYS: u32 = 2;

/// A word that was typed, [`folded`], and what else says the same in English.
struct Word {
    typed: String,
    meant: Vec<String>,
}

impl Word {
    /// The words of what was `typed` that say something.
    fn all(typed: &str) -> Vec<Self> {
        let words = make::telling(typed).into_iter().map(|typed| Self {
            meant: make::meant(&typed),
            typed,
        });
        words.collect()
    }
}

/// Whether a word of `text` begins with `word`. "Red" is not in "colored". What isn't written with letters of ours has no
/// spaces between its words either: there it can be anywhere.
fn begins(text: &str, word: &str) -> bool {
    let anywhere = !word.is_ascii();
    text.match_indices(word).any(|(at, _)| {
        let before = text.get(..at).and_then(|before| before.chars().next_back());
        anywhere || before.is_none_or(|c| !c.is_alphanumeric())
    })
}

/// Where a theme stands when they stand by color.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
enum Hue {
    /// White, gray or paper. The lightest is first.
    Paper(f64),
    /// So many degrees round the wheel, from red on.
    Colored(f64),
    /// Black, or a gray near it.
    Ink(f64),
}

impl Hue {
    fn of(palette: &Palette, dark: bool) -> Self {
        /// Where the wheel is cut: pinks that lean to red come first, with the reds.
        const CUT: f64 = 12.;
        let grounds = [
            palette.window.map(Fill::middle),
            palette.sheet.map(Fill::middle),
            palette.head.map(Fill::middle),
            palette.title.map(Fill::middle),
            palette.sidebar.map(Fill::middle),
        ];
        let signs = [palette.accent.map(Fill::first), palette.folder];
        let told = |colors: &[Option<Color>], least: f64| {
            let colors = colors.iter().flatten().map(|color| Oklch::of(*color));
            colors.into_iter().find(|color| color.chroma >= least)
        };
        let ground = grounds[..2]
            .iter()
            .flatten()
            .next()
            .map(|color| Oklch::of(*color).light);
        let light = ground.unwrap_or(if dark { 0.2 } else { 0.95 });
        match told(&grounds, COLORED).or_else(|| told(&signs, COLORED * 2.)) {
            Some(color) => Self::Colored((color.hue - CUT).rem_euclid(360.)),
            None if light < 0.5 => Self::Ink(1. - light),
            None => Self::Paper(1. - light),
        }
    }
}

/// What somebody looks for among the themes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sought {
    /// What was typed.
    pub typed: String,
    /// One of the words themes are found by.
    pub tag: Option<String>,
    /// A color.
    pub shade: Option<Shade>,
    /// Only those made for the dark, or only those made for the light.
    pub dark: Option<bool>,
    /// Only those that something moves in.
    pub moves: bool,
}

impl Sought {
    /// Whether nothing is asked for: every theme answers it.
    #[must_use]
    pub fn is_nothing(&self) -> bool {
        self.typed.trim().is_empty()
            && Self {
                typed: String::new(),
                ..self.clone()
            } == Self::default()
    }
}

/// A theme that was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    /// Its place on the shelf.
    pub nth: usize,
    /// The color it was found by, where nothing in it says the word that was typed.
    pub looks: Option<Shade>,
}

/// What else can be asked for, and how many themes that would leave.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offers {
    /// Those made for the light.
    pub light: usize,
    /// Those made for the dark.
    pub dark: usize,
    /// Those that something moves in.
    pub moves: usize,
    /// Those of each color.
    pub shades: Vec<(Shade, usize)>,
    /// Those with each tag, the commonest first.
    pub tags: Vec<(String, usize)>,
}

/// The community's themes, with what is known of each.
#[derive(Debug, Clone, Default)]
pub struct Shelf {
    themes: Rc<[Listed]>,
    facts: Vec<Facts>,
}

impl Shelf {
    /// `themes`, in the order the repository has them. For `said` see [`Facts::of`].
    #[must_use]
    pub fn of(themes: Rc<[Listed]>, said: impl Fn(&'static str) -> String) -> Self {
        let facts = themes.iter().map(|listed| Facts::of(&listed.theme, &said)).collect();
        Self { themes, facts }
    }

    /// The themes, as the repository has them.
    #[must_use]
    pub const fn themes(&self) -> &Rc<[Listed]> {
        &self.themes
    }

    /// The `nth` of them, with what is known of it.
    #[must_use]
    pub fn get(&self, nth: usize) -> Option<(&Listed, &Facts)> {
        Some((self.themes.get(nth)?, self.facts.get(nth)?))
    }

    /// The place of the theme whose file is called `file`.
    #[must_use]
    pub fn place(&self, file: &str) -> Option<usize> {
        self.themes
            .iter()
            .position(|listed| !file.is_empty() && listed.file == file)
    }

    /// The places of the themes that answer `sought`, in this `order`. Where something was typed, those that are called
    /// so are first, and then those it says most of.
    #[must_use]
    pub fn found(&self, sought: &Sought, order: Order) -> Vec<Found> {
        self.answering(sought, &Word::all(&sought.typed), order)
    }

    /// [`Self::found`], for the `words` that were typed.
    fn answering(&self, sought: &Sought, words: &[Word], order: Order) -> Vec<Found> {
        // All of what was typed, with the small words that nothing is looked for by.
        let name = folded(&sought.typed.split_whitespace().collect::<Vec<_>>().join(" "));
        let mut found: Vec<((bool, u32), Found)> = Vec::new();
        for (nth, (listed, facts)) in self.themes.iter().zip(&self.facts).enumerate() {
            let fits = sought.tag.as_ref().is_none_or(|tag| listed.theme.tags.contains(tag))
                && sought.shade.is_none_or(|shade| facts.shades.contains(&shade))
                && sought
                    .dark
                    .is_none_or(|dark| if dark { facts.by_night } else { facts.by_day })
                && (!sought.moves || facts.moves_in(sought.dark));
            if let Some((much, looks)) = fits.then(|| facts.answers(words)).flatten() {
                found.push(((facts.name.starts_with(&name), much), Found { nth, looks }));
            }
        }
        let mut order = self.standing(order);
        found.sort_by_cached_key(|(answer, found)| (Reverse(*answer), order.get_mut(found.nth).map(std::mem::take)));
        found.into_iter().map(|(_, found)| found).collect()
    }

    /// What can be asked for beside what is `sought`, or in the place of the same thing there: how many each choice leaves.
    #[must_use]
    pub fn offers(&self, sought: &Sought) -> Offers {
        let words = Word::all(&sought.typed);
        let left = |choose: fn(&mut Sought)| {
            let mut chosen = sought.clone();
            choose(&mut chosen);
            let found = self.answering(&chosen, &words, Order::Name);
            found.into_iter().map(|found| found.nth).collect::<Vec<_>>()
        };
        let any_shade = left(|chosen| chosen.shade = None);
        let any_tag = left(|chosen| chosen.tag = None);
        Offers {
            light: left(|chosen| chosen.dark = Some(false)).len(),
            dark: left(|chosen| chosen.dark = Some(true)).len(),
            moves: left(|chosen| chosen.moves = true).len(),
            shades: Shade::ALL
                .iter()
                .map(|shade| (*shade, self.of_shade(*shade, &any_shade)))
                .collect(),
            tags: self
                .tags(&any_tag)
                .into_iter()
                .map(|(tag, many)| (tag.to_owned(), many))
                .collect(),
        }
    }

    /// Where each of the themes stands in this `order`.
    fn standing(&self, order: Order) -> Vec<usize> {
        let mut places: Vec<usize> = (0..self.themes.len()).collect();
        let listed = |nth: &usize| self.themes.get(*nth);
        let count = |of: fn(&Listed) -> (u32, u32)| move |nth: &usize| Reverse(listed(nth).map(of));
        places.sort_by(|one, other| {
            let hue = |nth: &usize| self.facts.get(*nth).map(|facts| facts.hue);
            hue(one).partial_cmp(&hue(other)).unwrap_or(std::cmp::Ordering::Equal)
        });
        match order {
            Order::Popular => places.sort_by_key(count(|listed| (about(listed.downloads), about(listed.week)))),
            Order::Rising => places.sort_by_key(count(|listed| (about(listed.week), about(listed.downloads)))),
            Order::New => places.sort_by_key(|nth| Reverse(listed(nth).map(|listed| &listed.added))),
            Order::Name => places.sort_by_key(|nth| self.facts.get(*nth).map(|facts| &facts.name)),
            Order::Color => {}
        }
        let mut standing = vec![0; places.len()];
        for (at, nth) in places.into_iter().enumerate() {
            if let Some(place) = standing.get_mut(nth) {
                *place = at;
            }
        }
        standing
    }

    /// The tags of the themes at `among`, each with how many of them have it: the commonest first.
    #[must_use]
    pub fn tags(&self, among: &[usize]) -> Vec<(&str, usize)> {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for listed in among.iter().filter_map(|nth| self.themes.get(*nth)) {
            for tag in &listed.theme.tags {
                *counts.entry(tag).or_default() += 1;
            }
        }
        let mut tags: Vec<_> = counts.into_iter().collect();
        tags.sort_by_key(|(_, count)| Reverse(*count));
        tags
    }

    /// How many of the themes at `among` are of the color `shade`.
    #[must_use]
    pub fn of_shade(&self, shade: Shade, among: &[usize]) -> usize {
        let facts = among.iter().filter_map(|nth| self.facts.get(*nth));
        facts.filter(|facts| facts.shades.contains(&shade)).count()
    }

    /// The places of the themes that are the most like the `nth`, the likest first, and `most` of them at most.
    #[must_use]
    pub fn like(&self, nth: usize, most: usize) -> Vec<usize> {
        let Some((listed, facts)) = self.get(nth) else {
            return Vec::new();
        };
        let (own, style) = (&listed.theme, &listed.theme.style);
        let alike = |other: usize| {
            let (listed, others) = self.get(other)?;
            let theme = &listed.theme;
            let shared = |one: bool, much: u32| if one { much } else { 0 };
            let tags = theme.tags.iter().filter(|tag| own.tags.contains(tag)).count();
            let shades = others
                .shades
                .iter()
                .filter(|shade| facts.shades.contains(shade))
                .count();
            let parts = shared(theme.author == own.author && !own.author.is_empty(), 1)
                + shared(others.shades.first() == facts.shades.first(), 2)
                + shared((others.by_day, others.by_night) == (facts.by_day, facts.by_night), 2)
                + shared(
                    theme.style.scene.scene == style.scene.scene && style.scene.scene != Scene::Own,
                    1,
                )
                + shared(theme.style.sheet == style.sheet, 1)
                + shared(theme.style.corners == style.corners, 1)
                + shared(theme.head_font == own.head_font && !own.head_font.is_empty(), 2);
            let counted = u32::try_from(tags * 4 + shades).unwrap_or(u32::MAX);
            Some(counted.saturating_add(parts))
        };
        let mut others: Vec<(u32, usize)> = (0..self.themes.len())
            .filter(|other| *other != nth)
            .filter_map(|other| Some((alike(other)?, other)))
            .collect();
        others.sort_by_key(|(alike, _)| Reverse(*alike));
        others.into_iter().take(most).map(|(_, nth)| nth).collect()
    }

    /// The theme of the `day`, which is counted from any other, and `most` in all with those that stand beside it. It
    /// is the same one for everybody that day, and each has its turn before one comes again. Those beside it are of
    /// other colors, as far as there are any.
    #[must_use]
    pub fn of_the_day(&self, day: i64, most: usize) -> Vec<usize> {
        let many = i64::try_from(self.themes.len()).unwrap_or(i64::MAX);
        if many == 0 {
            return Vec::new();
        }
        // Thrown together anew each time round.
        let (round, at) = (day.div_euclid(many), day.rem_euclid(many));
        let mut turns: Vec<usize> = (0..self.themes.len()).collect();
        turns.sort_by_cached_key(|nth| self.themes.get(*nth).map(|listed| thrown(&listed.file, round)));
        let start = usize::try_from(at).unwrap_or_default().min(turns.len());
        turns.rotate_left(start);
        let mut left = turns.into_iter();
        let mut stage: Vec<usize> = left.by_ref().take(1).collect();
        let mut left: Vec<usize> = left.collect();
        let shade = |nth: &usize| self.facts.get(*nth).and_then(|facts| facts.shades.first().copied());
        while stage.len() < most && !left.is_empty() {
            let seen: Vec<_> = stage.iter().map(shade).collect();
            let other = left.iter().position(|nth| !seen.contains(&shade(nth)));
            stage.push(left.remove(other.unwrap_or(0)));
        }
        stage.truncate(most);
        stage
    }
}

/// About how many `downloads` are: twice as many is one more.
const fn about(downloads: u64) -> u32 {
    u64::BITS - (downloads / A_FEW).leading_zeros()
}

/// A number for the theme in `file` that stands for its turn in this `round` (FNV-1a): the same on every PC.
fn thrown(file: &str, round: i64) -> u64 {
    let bytes = round.to_le_bytes().into_iter().chain(file.bytes());
    let mixed = bytes.fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    // Its last bits say most of the last letters: all of it has a say.
    mixed ^ (mixed >> 29)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{Backcloth, Motif, Sky, Weather};
    use crate::wallpaper::Percent;

    /// No theme at all.
    const NONE: [&str; 0] = [];

    /// A theme in one mode, on a window of the color `ground`, with these `tags`.
    fn listed(name: &str, dark: bool, ground: &str, tags: &[&str]) -> Listed {
        let palette = Palette {
            window: Fill::parse(ground),
            sheet: Fill::parse(ground),
            ..Palette::default()
        };
        Listed {
            theme: ThemeFile {
                name: name.to_owned(),
                author: "Ada".to_owned(),
                about: format!("A richly colored window for {name}"),
                tags: tags.iter().map(ToString::to_string).collect(),
                mode: Some(if dark { Theme::Dark } else { Theme::Light }),
                style: Style {
                    light: palette,
                    dark: palette,
                    ..Style::default()
                },
                ..ThemeFile::default()
            },
            file: ThemeFile::file_name(name),
            ..Listed::default()
        }
    }

    fn shelf(themes: Vec<Listed>) -> Shelf {
        Shelf::of(themes.into(), |word| format!("de-{word}"))
    }

    fn some() -> Shelf {
        let mut rain = listed("Rainy Harbor", true, "#0b2a4a", &["sea", "night"]);
        rain.theme.style.sky = Sky {
            weather: Weather::Rain,
            strength: Percent::new(50),
        };
        rain.theme.head_font = "Bahnschrift".to_owned();
        (rain.downloads, rain.week, rain.added) = (40, 40, "2026-12-01".to_owned());
        let mut rose = listed("Rose", false, "#ffb7d0", &["flowers", "night"]);
        (rose.downloads, rose.week, rose.added) = (90, 10, "2026-12-20".to_owned());
        let mut dunes = listed("Harbor of Sand", false, "#f1b877", &["desert"]);
        dunes.theme.style.scene = Backcloth {
            scene: Scene::Dunes,
            strength: Percent::new(60),
        };
        dunes.added = "2026-12-09".to_owned();
        let ink = listed("Ink", true, "#141416", &["night"]);
        shelf(vec![rain, rose, dunes, ink])
    }

    fn names(shelf: &Shelf, places: &[usize]) -> Vec<String> {
        places
            .iter()
            .map(|nth| shelf.themes()[*nth].theme.name.clone())
            .collect()
    }

    fn found(shelf: &Shelf, sought: &Sought, order: Order) -> Vec<String> {
        let found: Vec<usize> = shelf.found(sought, order).iter().map(|found| found.nth).collect();
        names(shelf, &found)
    }

    fn typed(shelf: &Shelf, typed: &str) -> Vec<String> {
        let sought = Sought {
            typed: typed.to_owned(),
            ..Sought::default()
        };
        found(shelf, &sought, Order::Popular)
    }

    #[test]
    fn a_theme_is_found_by_all_there_is_to_say_of_it() {
        let shelf = some();
        assert_eq!(typed(&shelf, "").len(), 4);
        // What it is called says more than what else there is in it.
        assert_eq!(typed(&shelf, "harbor"), ["Harbor of Sand", "Rainy Harbor"]);
        assert_eq!(typed(&shelf, "RAIN"), ["Rainy Harbor"]);
        assert_eq!(typed(&shelf, "blue"), ["Rainy Harbor"]);
        assert_eq!(
            typed(&shelf, "de-blue"),
            ["Rainy Harbor"],
            "in the window's own language too"
        );
        assert_eq!(typed(&shelf, "bahn"), ["Rainy Harbor"]);
        assert_eq!(typed(&shelf, "dunes"), ["Harbor of Sand"]);
        assert_eq!(typed(&shelf, "night harbor"), ["Rainy Harbor"], "each word of it");
        assert_eq!(typed(&shelf, "ada").len(), 4);
        // Every one of them is "colored".
        assert_eq!(typed(&shelf, "red"), NONE);
        assert_eq!(typed(&shelf, "colored").len(), 4);
        assert_eq!(typed(&shelf, "castle"), NONE);
    }

    #[test]
    fn a_word_without_spaces_round_it_is_found_anywhere() {
        let mut sea = listed("海边小镇", false, "#a0c8e0", &[]);
        sea.theme.about = "安静的蓝色窗口".to_owned();
        let shelf = shelf(vec![sea]);
        assert_eq!(typed(&shelf, "小镇").len(), 1);
        assert_eq!(typed(&shelf, "蓝色").len(), 1);
        assert_eq!(typed(&shelf, "红色"), NONE);
    }

    #[test]
    fn a_word_is_found_however_it_is_written_and_beside_words_that_only_ask() {
        let mut dusk = listed("Dämmerung", true, "#0b2a4a", &["Meer"]);
        dusk.theme.author = "Jörg Müller".to_owned();
        let shelf = shelf(vec![dusk, listed("Rose", false, "#ffb7d0", &["flowers"])]);
        for one in [
            "muller",
            "MÜLLER",
            "dammerung",
            "dämm",
            "meer",
            "dark theme",
            "a blue theme please",
            "jorg meer",
        ] {
            assert_eq!(typed(&shelf, one), ["Dämmerung"], "{one}");
        }
        assert_eq!(
            typed(&shelf, "theme"),
            NONE,
            "nothing says that, and nothing else was asked"
        );
    }

    #[test]
    fn a_theme_that_is_called_what_is_typed_is_the_first() {
        let shelf = shelf(vec![
            listed("Blueprint", true, "#0b2a4a", &["blue"]),
            listed("Into the Blue", true, "#0b2a4a", &[]),
        ]);
        assert_eq!(typed(&shelf, "blue"), ["Blueprint", "Into the Blue"]);
        assert_eq!(typed(&shelf, "Into  the blue"), ["Into the Blue", "Blueprint"]);
        assert_eq!(typed(&shelf, "into the "), ["Into the Blue"]);
    }

    #[test]
    fn a_sticker_moves_in_every_mode_the_theme_is_made_for() {
        let mut kites = listed("Kites", false, "#ffffff", &[]);
        let kite = Sticker {
            moves: Moves::Floats,
            ..Sticker::new(Motif::parse("wind").unwrap())
        };
        let mut still = listed("Still", false, "#ffffff", &[]);
        still.theme.style.stickers = [Sticker::new(kite.draw.clone())].into_iter().collect();
        kites.theme.style.stickers = [kite].into_iter().collect();
        kites.theme.mode = Some(Theme::Light);
        let shelf = shelf(vec![kites, still]);
        let in_mode = |dark: Option<bool>| Sought {
            moves: true,
            dark,
            ..Sought::default()
        };
        for dark in [None, Some(false)] {
            assert_eq!(found(&shelf, &in_mode(dark), Order::Name), ["Kites"]);
        }
        assert_eq!(shelf.offers(&in_mode(Some(true))).moves, 0);
    }

    #[test]
    fn what_moves_counts_where_the_theme_is_made_for_that_mode() {
        let snow = |name: &str, mode: Theme, dark: bool| {
            let mut one = listed(name, dark, "#0b2a4a", &[]);
            one.theme.mode = Some(mode);
            one.theme.style.sky.strength = Percent::new(50);
            one.theme.style.palette_mut(dark).weather = Some(Weather::Snow);
            one
        };
        let shelf = shelf(vec![
            snow("Both", Theme::System, false),
            snow("Unseen", Theme::Dark, false),
            snow("Night", Theme::Dark, true),
        ]);
        assert_eq!(typed(&shelf, "snow"), ["Both", "Night"]);
        let moves = Sought {
            moves: true,
            ..Sought::default()
        };
        assert_eq!(found(&shelf, &moves, Order::Name), ["Both", "Night"]);
        assert_eq!(shelf.offers(&Sought::default()).moves, 2);
        // By night nothing moves in the one for both, and by day it does.
        let in_mode = |dark: bool| Sought {
            dark: Some(dark),
            ..moves.clone()
        };
        assert_eq!(found(&shelf, &in_mode(true), Order::Name), ["Night"]);
        assert_eq!(found(&shelf, &in_mode(false), Order::Name), ["Both"]);
        let offers = shelf.offers(&moves);
        assert_eq!((offers.light, offers.dark), (1, 1));
        let dark = Sought {
            dark: Some(true),
            ..Sought::default()
        };
        assert_eq!(shelf.offers(&dark).moves, 1);
    }

    #[test]
    fn what_is_asked_for_is_asked_for_together() {
        let shelf = some();
        let found = |sought: Sought| found(&shelf, &sought, Order::Name);
        let night = Sought {
            tag: Some("night".to_owned()),
            ..Sought::default()
        };
        assert_eq!(found(night.clone()), ["Ink", "Rainy Harbor", "Rose"]);
        let dark = Sought {
            dark: Some(true),
            ..night
        };
        assert_eq!(found(dark.clone()), ["Ink", "Rainy Harbor"]);
        assert!(!dark.is_nothing());
        let plain = Sought {
            shade: Some(Shade::Plain),
            ..dark.clone()
        };
        assert_eq!(found(plain), ["Ink"]);
        assert_eq!(found(Sought { moves: true, ..dark }), ["Rainy Harbor"]);
        let nothing = Sought {
            typed: "  ".to_owned(),
            ..Sought::default()
        };
        assert!(nothing.is_nothing());
    }

    #[test]
    fn they_stand_in_the_order_that_is_asked_for() {
        let shelf = some();
        let in_order = |order| found(&shelf, &Sought::default(), order);
        assert_eq!(
            in_order(Order::Popular),
            ["Rose", "Rainy Harbor", "Harbor of Sand", "Ink"]
        );
        assert_eq!(
            in_order(Order::Rising),
            ["Rainy Harbor", "Rose", "Harbor of Sand", "Ink"]
        );
        assert_eq!(in_order(Order::New), ["Rose", "Harbor of Sand", "Rainy Harbor", "Ink"]);
        assert_eq!(in_order(Order::Name), ["Harbor of Sand", "Ink", "Rainy Harbor", "Rose"]);
        // Orange, blue, pink round the wheel, and ink after all of them.
        assert_eq!(
            in_order(Order::Color),
            ["Harbor of Sand", "Rainy Harbor", "Rose", "Ink"]
        );
    }

    #[test]
    fn a_few_downloads_more_change_nothing() {
        let mut themes = some().themes().to_vec();
        for (theme, downloads) in themes.iter_mut().zip([3, 0, 9, 1]) {
            (theme.downloads, theme.week) = (downloads, downloads);
        }
        let shelf = shelf(themes.clone());
        let by_color = ["Harbor of Sand", "Rainy Harbor", "Rose", "Ink"];
        assert_eq!(found(&shelf, &Sought::default(), Order::Popular), by_color);
        assert_eq!(found(&shelf, &Sought::default(), Order::Rising), by_color);
        assert_eq!(
            (about(9), about(10), about(19), about(20), about(5_000)),
            (0, 1, 1, 2, 9)
        );
    }

    #[test]
    fn a_word_of_any_language_finds_what_it_means() {
        let shelf = some();
        let sea = typed(&shelf, "ozean");
        assert!(sea.contains(&"Rainy Harbor".to_owned()), "it is tagged `sea`: {sea:?}");
        assert!(!sea.contains(&"Ink".to_owned()), "{sea:?}");
        assert_eq!(typed(&shelf, "wüste"), ["Harbor of Sand"]);
        assert_eq!(typed(&shelf, "blau"), ["Rainy Harbor"]);
        assert_eq!(typed(&shelf, "丽"), NONE);
        let by_color = |typed: &str| {
            let sought = Sought {
                typed: typed.to_owned(),
                ..Sought::default()
            };
            shelf.found(&sought, Order::Popular)
        };
        let blue = Found {
            nth: 0,
            looks: Some(Shade::Blue),
        };
        assert_eq!(by_color("blue"), [blue]);
        assert_eq!(by_color("rot"), []);
        assert_eq!(by_color("sea")[0].looks, None);
    }

    #[test]
    fn what_else_can_be_asked_for_leaves_what_it_says() {
        let shelf = some();
        let offers = shelf.offers(&Sought::default());
        assert_eq!((offers.light, offers.dark, offers.moves), (2, 2, 1));
        assert_eq!(offers.tags[0], ("night".to_owned(), 3));
        let night = Sought {
            tag: Some("night".to_owned()),
            dark: Some(true),
            ..Sought::default()
        };
        let offers = shelf.offers(&night);
        assert_eq!((offers.light, offers.dark), (1, 2), "the one in the place of the other");
        assert_eq!(
            offers.tags.iter().map(|(_, many)| many).sum::<usize>(),
            3,
            "of the dark ones"
        );
        for (shade, many) in offers.shades {
            let sought = Sought {
                shade: Some(shade),
                ..night.clone()
            };
            assert_eq!(shelf.found(&sought, Order::Name).len(), many, "{shade:?}");
        }
    }

    #[test]
    fn the_words_and_colors_offered_are_those_that_are_there() {
        let shelf = some();
        let all: Vec<usize> = (0..4).collect();
        let tags = shelf.tags(&all);
        assert_eq!(tags[0], ("night", 3));
        assert_eq!(tags.len(), 4);
        assert_eq!(shelf.tags(&[2]), [("desert", 1)]);
        assert_eq!(shelf.of_shade(Shade::Blue, &all), 1);
        assert_eq!(shelf.of_shade(Shade::Blue, &[1, 2, 3]), 0);
    }

    #[test]
    fn the_likest_theme_comes_first_and_never_the_theme_itself() {
        let shelf = some();
        let like = shelf.like(0, 2);
        assert_eq!(names(&shelf, &like)[0], "Ink", "both dark, both of the night");
        assert_eq!(like.len(), 2);
        assert_eq!(shelf.like(0, 20).len(), 3);
        assert_eq!(shelf.like(9, 3), Vec::<usize>::new());
    }

    #[test]
    fn each_theme_has_its_day_and_other_colors_beside_it() {
        let shelf = some();
        let first = |day| shelf.of_the_day(day, 1)[0];
        let mut round: Vec<usize> = (8..12).map(first).collect();
        round.sort_unstable();
        assert_eq!(round, [0, 1, 2, 3], "every one has a day in four");
        assert_eq!(shelf.of_the_day(10, 3), shelf.of_the_day(10, 3));
        for day in -3..12 {
            let stage = shelf.of_the_day(day, 3);
            assert_eq!(stage.len(), 3);
            let mut shades: Vec<_> = stage.iter().map(|nth| shelf.facts[*nth].shades[0]).collect();
            shades.dedup();
            assert_eq!(shades.len(), 3, "{day}");
            assert_eq!(shelf.of_the_day(day, 9).len(), 4);
        }
        assert_eq!(Shelf::default().of_the_day(3, 5), Vec::<usize>::new());
    }

    #[test]
    fn a_file_of_the_list_has_its_place() {
        let shelf = some();
        assert_eq!(shelf.place("rose.json"), Some(1));
        assert_eq!(shelf.place("tulip.json"), None);
        assert_eq!(shelf.place(""), None);
    }

    /// What is known of a theme for the dark alone with this style.
    fn known(style: serde_json::Value) -> Facts {
        let theme = ThemeFile {
            mode: Some(Theme::Dark),
            style: serde_json::from_value(style).expect("a style"),
            ..ThemeFile::default()
        };
        Facts::of(&theme, str::to_owned)
    }

    #[test]
    fn a_theme_moves_where_anything_in_it_does() {
        use serde_json::json;
        let moves = |style| known(style).moves_in(None);
        assert!(!moves(json!({ "scene": "peaks" })));
        assert!(moves(json!({ "backdropFx": "aurora" })));
        assert!(!moves(
            json!({ "backdropFx": { "kind": "custom", "ops": [["set", "r0", "@accent"]] } })
        ));
        assert!(!moves(json!({ "backdropFx": { "kind": "aurora", "strength": 0 } })));
        // What is said for the dark alone counts there, and what is there in the light alone doesn't.
        assert!(moves(json!({ "dark": { "backdropFx": "nebula" } })));
        assert!(!moves(json!({ "light": { "backdropFx": "nebula" } })));
        assert!(!moves(json!({ "weather": "rain", "dark": { "weatherStrength": 0 } })));
        assert!(moves(json!({ "emitters": [{ "draw": "disk" }] })));
        assert!(!moves(json!({ "emitters": [{ "draw": "disk", "mode": "light" }] })));
        let cat = |more: serde_json::Value| {
            let mut cat = json!({ "draw": "cat" });
            cat.as_object_mut()
                .expect("an object")
                .extend(more.as_object().expect("an object").clone());
            json!({ "stickers": [cat] })
        };
        assert!(!moves(cat(json!({ "frames": ["dog"] }))), "it shows no other yet");
        assert!(moves(cat(json!({ "frames": ["dog"], "fps": 4 }))));
        assert!(moves(cat(json!({ "moves": "swings" }))));
        assert!(!moves(cat(json!({ "moves": "swings", "mode": "light" }))));
    }

    #[test]
    fn a_theme_is_found_by_the_picture_behind_its_window() {
        let shelf = |style| {
            let mut theme = listed("Harbor", true, "#0b2a4a", &[]);
            theme.theme.style = serde_json::from_value(style).expect("a style");
            theme.theme.number_font = "Consolas".to_owned();
            shelf(vec![theme])
        };
        let lit = shelf(serde_json::json!({ "backdropFx": "aurora" }));
        assert_eq!(typed(&lit, "northern lights"), ["Harbor"]);
        assert_eq!(typed(&lit, "consolas"), ["Harbor"]);
        let plain = shelf(serde_json::json!({}));
        assert_eq!(typed(&plain, "northern lights"), NONE);
    }
}
