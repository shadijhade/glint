//! The theme maker: a whole look of Glint from the throw of a die, from a few words or from the colors of a picture,
//! ready to be changed by hand.
//!
//! Nothing here throws options together. A family (`families`) is a point of view on how a window should look, with a
//! few cuts for every [`Facet`] that somebody chose to go together (`cuts`) and a few stories of colors (`story`).
//! A seed picks a family, then one cut of each facet and one telling of a story, and the rules that hold for a whole
//! window (`fit`) turn down what doesn't go together. The palettes are made in the colors of the eye and tuned until
//! everything on them reads (`harmony`).
//!
//! Words and pictures lead to a family too (`words`, `photo`), with a `Wish` that bends its tables: rain falls
//! where rain was said, and the window has the colors that the picture has.
//!
//! It is all pure: the same seed, words or colors make the same theme every time.

mod blend;
mod cuts;
mod dice;
mod families;
mod fit;
mod glance;
mod harmony;
mod kinship;
mod moods;
mod names;
pub(super) mod oklch;
mod photo;
mod sculpture;
mod shades;
mod speech;
mod stickers;
mod story;
#[cfg(test)]
mod tests;
mod wish;
mod words;

use super::{
    BarFill, BarShape, Color, Fill, Glow, GlowFrom, HeadCover, Marks, Palette, Pattern, Role, ThemeFile, choice,
};
use crate::english;
use crate::store::{Backdrop, Theme};
use crate::wallpaper::Percent;
use cuts::{Cut, Toolbar, cut};
use dice::Dice;
use families::{Body, FAMILIES, Family, Kin};
pub use names::name;
use serde::{Deserialize, Serialize};
pub(super) use speech::folded;
use std::collections::HashSet;
use wish::Wish;

/// How often one facet is thrown until it goes with the others.
const TRIES: usize = 24;

/// The facets as they are made, each to go with those before it: what the files are on decides how loud a scene can be.
const ORDER: [Facet; 6] = [
    Facet::Colors,
    Facet::Shapes,
    Facet::Background,
    Facet::Files,
    Facet::Header,
    Facet::Bar,
];

choice! {
    /// What a die changes of a theme.
    Facet {
        /// Both palettes.
        Colors "colors" english!("Colors"),
        /// The light, the pattern, the scene and the weather behind the window, and their colors.
        Background "background" english!("Background"),
        /// Corners, lines, shadows, what the files are on and what marks them.
        Shapes "shapes" english!("Shapes"),
        /// The pictures and names of files, and the rows and tiles they are in.
        Files "files" english!("Files"),
        /// The head over the files, the address, the tabs and the window's own buttons.
        Header "header" english!("Header"),
        /// The toolbar, and the side the sidebar is at.
        Bar "bar" english!("Toolbar"),
    } default Colors
}

/// The most tags of a theme.
const TAGS: usize = 5;

/// A theme that `seed` makes: a look of its own with a name, both palettes and the mode it is made for.
#[must_use]
pub fn surprise(seed: u64) -> ThemeFile {
    asked(None, seed)
}

/// A theme of what `words` say, in any of the app's languages: `rainy night in Tokyo`, `coffee`, `80s arcade`. It is
/// called what they say, where that makes a name. Another `seed` is another theme of the same words, and words that say
/// nothing are a [`surprise`].
#[must_use]
pub fn from_words(words: &str, seed: u64) -> ThemeFile {
    asked(words::asked(words, seed), seed)
}

/// What is asked of themes that are made up here: what words say, and what else there is to choose.
#[derive(Debug, Clone, Copy, Default)]
pub struct Asked<'a> {
    /// What they are of, as for [`from_words`].
    pub words: &'a str,
    /// Whether they are made for the dark, or for the light, whatever the words say of that.
    pub dark: Option<bool>,
    /// Whether something falls or rises behind the window.
    pub moves: bool,
}

impl Asked<'_> {
    /// A theme of it. Another `seed` is another one.
    #[must_use]
    pub fn theme(&self, seed: u64) -> ThemeFile {
        let (family, mut wish, dice) = words::asked(self.words, seed).unwrap_or_else(|| by_chance(seed));
        let dark = self.dark.or(wish.dark).unwrap_or_else(|| is_dark(family, &dice));
        (wish.dark, wish.moves) = (Some(dark), self.moves);
        wished(family, wish, &dice, seed)
    }

    /// So many themes of it that `fits` takes, as unlike each other as may be: in other modes, scenes and colors.
    /// Fewer, where next to none fits.
    #[must_use]
    pub fn several(&self, seed: u64, many: usize, fits: impl Fn(&ThemeFile) -> bool) -> Vec<ThemeFile> {
        /// How many are thrown for each that is taken.
        const THROWN: usize = 6;
        /// How far apart two seeds are: far enough for the next press to have none of these again.
        const APART: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut kinds = Vec::new();
        let (mut taken, mut alike) = (Vec::new(), Vec::new());
        let mut seed = seed;
        for _ in 0..many * THROWN {
            if taken.len() == many {
                break;
            }
            seed = seed.wrapping_add(APART);
            let theme = self.theme(seed);
            if !fits(&theme) {
                continue;
            }
            let kind = (theme.mode, theme.style.scene.scene, theme.shades().first().copied());
            if kinds.contains(&kind) {
                alike.push(theme);
            } else {
                kinds.push(kind);
                taken.push(theme);
            }
        }
        let short = many - taken.len();
        taken.extend(alike.into_iter().take(short));
        taken
    }
}

/// Gives each of `themes`, which are seen side by side, a name of its own: the first of those that are called the same
/// keeps that name, and the others are called after what is seen in them.
pub fn call_apart(themes: &mut [ThemeFile], seed: u64) {
    let mut taken = HashSet::new();
    for theme in themes {
        for more in 0..TRIES as u64 {
            // The window may write it in other letters: `Rice Paper` and `rice paper` are one name.
            if taken.insert(folded(&theme.name)) {
                break;
            }
            theme.name = name(seed.wrapping_add(more), theme);
        }
    }
}

/// The English words for what `words` mean, whatever language of the app's they are in: what a theme may be tagged with
/// that is looked for with them.
#[must_use]
pub fn meant(words: &str) -> Vec<String> {
    words::meant(words)
}

/// The words of what was `typed` that say something, small and without their accents: those that only join others and
/// those that ask for a theme are left out, in any language of the app's, unless there is nothing else.
#[must_use]
pub fn telling(typed: &str) -> Vec<String> {
    words::telling(typed)
}

/// A theme in the `colors` of a picture, each with its share of the picture: dark or light as that is, with the other
/// mode in the same colors. Another `seed` is another window for them, and no colors are a [`surprise`].
#[must_use]
pub fn from_colors(colors: &[(Color, f32)], seed: u64) -> ThemeFile {
    asked(photo::asked(colors, seed), seed)
}

/// The theme of the family that was asked for, thrown with its dice. A surprise, where nothing was asked.
fn asked(asked: Option<(&'static Family, Wish, Dice)>, seed: u64) -> ThemeFile {
    let (family, wish, dice) = asked.unwrap_or_else(|| by_chance(seed));
    wished(family, wish, &dice, seed)
}

/// The family that `seed` picks where nothing is asked, with nothing wished of it, and the dice for the rest.
fn by_chance(seed: u64) -> (&'static Family, Wish, Dice) {
    let dice = Dice::new(seed);
    let family = dice
        .about("family")
        .weighed(FAMILIES, |_, family| f64::from(family.often))
        .copied()
        .unwrap_or(FAMILIES[0]);
    (family, Wish::default(), dice)
}

/// A theme of `family` as `wish` asks, called what that says or what `seed` finds for it.
fn wished(family: &'static Family, wish: Wish, dice: &Dice, seed: u64) -> ThemeFile {
    let mut theme = made(family, &wish, dice);
    theme.name = wish.name.unwrap_or_else(|| name(seed, &theme));
    theme
}

/// Whether a theme of `family` is dark where nobody says which it is to be.
fn is_dark(family: &Family, dice: &Dice) -> bool {
    dice.about("mode").chance(family.dark)
}

/// Throws one facet of `theme` again, for another look of it that goes with the rest. Nothing else of it changes.
pub fn shuffle(theme: &mut ThemeFile, facet: Facet, seed: u64) {
    let mut dice = Dice::new(seed).about(facet.slot());
    let family = kinship::family_of(theme, facet, &mut dice);
    *theme = thrown(theme, facet, family, &Wish::default(), true, &mut dice);
    if facet == Facet::Colors {
        keep_used_fills(theme);
    }
}

/// A theme of `family` as `wish` asks.
fn made(family: &'static Family, wish: &Wish, dice: &Dice) -> ThemeFile {
    let is_dark = wish.dark.unwrap_or_else(|| is_dark(family, dice));
    let body = dice.about("body").early(family.bodies).copied().unwrap_or(Body::USUAL);
    let mut theme = ThemeFile {
        tags: tags(family, wish),
        mode: Some(if is_dark { Theme::Dark } else { Theme::Light }),
        backdrop: Some(Backdrop::Solid),
        font: body.font.to_owned(),
        code_font: body.code.to_owned(),
        text_weight: body.weight,
        ..ThemeFile::default()
    };
    // Until these are thrown they stand in no color's way: a dark window can't have light files that much of it is seen
    // through, nor every accent a breath of itself for a mark.
    theme.style.glow.through = Percent::new(0);
    theme.style.marks = Marks::Line;
    for facet in ORDER {
        theme = thrown(&theme, facet, family, wish, false, &mut dice.about(facet.slot()));
    }
    sculpture::carve(&mut theme, family.kin, wish.bare, &mut dice.about("sculpture"));
    keep_used_fills(&mut theme);
    fit::evened(&mut theme);
    let mut air = dice.about("backdrop");
    if is_clear(family.kin, &theme) && air.chance(35) {
        theme.backdrop = Some(Backdrop::Mica);
        let through = air.pick(&[30, 45, 60, 80]).copied();
        theme.style.glow.desktop = through.map_or(Glow::DESKTOP, Percent::new);
    }
    theme.style.stickers = wish.stickers(family, &mut dice.about("stickers"));
    if let Some(emoji) = &wish.emoji {
        theme.style.emblem = Some(emoji.clone());
    }
    theme
}

/// What a theme of `family` is found by: what `wish` says it is, and then what the family is.
fn tags(family: &Family, wish: &Wish) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    let own = family.tags.iter().map(|tag| (*tag).to_owned());
    for tag in wish.tags.iter().cloned().chain(own) {
        if tags.len() < TAGS && !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    tags
}

/// Whether `theme` of the family `kin` can let the desktop through: its window is glass or air, in one color.
fn is_clear(kin: Kin, theme: &ThemeFile) -> bool {
    let is_plain = |dark: bool| {
        let window = theme.style.palette(dark).window;
        window.is_some_and(Fill::is_plain)
    };
    matches!(kin, Kin::Glass | Kin::Aurora | Kin::Fog | Kin::Dusk) && is_plain(false) && is_plain(true)
}

/// `theme` with `facet` thrown from the tables of `family`, as `wish` bends them, until it goes with the others: the
/// first that does, or else the one that breaks the fewest rules. `anew`: never what there is already, nor what looks
/// like it where there is something else.
fn thrown(theme: &ThemeFile, facet: Facet, family: &Family, wish: &Wish, anew: bool, dice: &mut Dice) -> ThemeFile {
    let mut best: Option<((usize, bool), ThemeFile)> = None;
    for _ in 0..TRIES {
        let mut tried = theme.clone();
        match facet {
            Facet::Colors => color(&mut tried, family, wish, dice),
            Facet::Background => {
                let scenery = wish.scenery(family, dice);
                scenery.put_on(&mut tried);
                fit::quieted(&mut tried);
                light(&mut tried, scenery.thread, dice);
            }
            Facet::Shapes => wish.shapes(family, dice).put_on(&mut tried),
            Facet::Files => wish.files(family, dice).put_on(&mut tried),
            Facet::Header => wish.header(family, dice).put_on(&mut tried),
            Facet::Bar => cut::<Toolbar>(family, dice).put_on(&mut tried),
        }
        if anew && tried == *theme {
            continue;
        }
        let is_stale = anew && !glance::is_another(&tried, theme, facet);
        let wrong = (fit::broken(&tried), is_stale);
        if wrong == (0, false) {
            return tried;
        }
        if best.as_ref().is_none_or(|(least, _)| wrong < *least) {
            best = Some((wrong, tried));
        }
    }
    best.map_or_else(|| theme.clone(), |(_, theme)| theme)
}

/// Gives `theme` both palettes of a story of `family`, in the colors that `wish` has. What the modes have behind the
/// window is kept, as that is another facet's.
fn color(theme: &mut ThemeFile, family: &Family, wish: &Wish, dice: &mut Dice) {
    let own = wish
        .story
        .or_else(|| dice.early(family.stories))
        .or_else(|| FAMILIES[0].stories.first());
    let Some(own) = own else {
        return;
    };
    let story = wish.tints.map_or(*own, |tints| tints.told_as(own));
    let (by_day, by_night) = harmony::palettes(&story.told_again(dice), dice);
    for (dark, made) in [(false, by_day), (true, by_night)] {
        let own = theme.style.palette_mut(dark);
        let made = harmony::threaded(&made, harmony::thread_of(own));
        *own = Palette {
            scene: own.scene,
            pattern: own.pattern,
            weather: own.weather,
            ..made
        };
    }
}

/// Gives the light behind the window of `theme` its colors, and the pattern that of its `thread`.
fn light(theme: &mut ThemeFile, thread: Option<Role>, dice: &mut Dice) {
    let style = &mut theme.style;
    for dark in [false, true] {
        // Stars are white in the dark, and on paper they would be black.
        let is_inked = !dark && style.texture_in(dark).pattern == Pattern::Stars;
        let thread = thread.or_else(|| is_inked.then_some(Role::Second));
        let own = style.palette_mut(dark);
        *own = if own.accent.is_some() {
            harmony::threaded(&harmony::lit_again(own, dark, dice), thread)
        } else {
            // Its accent is the person's own, which isn't known here.
            Palette {
                glow: None,
                pattern_color: None,
                ..*own
            }
        };
    }
    if style.light.accent.is_none() && style.dark.accent.is_none() && style.glow.from == GlowFrom::Own {
        style.glow.from = GlowFrom::Accent;
    }
}

/// Takes the fills out of `theme` that its head and its toolbar have no use for.
fn keep_used_fills(theme: &mut ThemeFile) {
    let style = &mut theme.style;
    let is_covered = matches!(style.head.cover, HeadCover::Block | HeadCover::Card);
    let is_filled = style.bar.shape != BarShape::Flat && style.bar.fill == BarFill::Panel;
    for dark in [false, true] {
        let own = style.palette_mut(dark);
        own.head = own.head.filter(|_| is_covered);
        own.toolbar = own.toolbar.filter(|_| is_filled);
    }
}
