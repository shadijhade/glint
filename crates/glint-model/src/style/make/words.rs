//! From a few words to the family of a theme and what is wished of it: what each word means is looked up in the moods
//! and the shades, in all of the app's languages at once, and what they say together is weighed.

use super::super::Motif;
use super::blend::blended;
use super::dice::{Dice, seed_of};
use super::families::{FAMILIES, Family, Kin};
use super::moods::{self, Mood};
use super::shades::{SHADES, Shade};
use super::speech::{Hit, Speech, Tongue, folded, is_mark};
use super::story::{Story, Tints};
use super::wish::Wish;
use crate::num::{nearest_f64, saturating_u8};
use std::sync::LazyLock;

/// The most letters of a theme's name.
const LONGEST_NAME: usize = 32;
/// The most letters of a word that is set as large as a poster.
const LONGEST_POSTER: usize = 9;
/// How sure words are of being light or dark before nothing is left to the dice.
const SURE: i32 = 3;
/// How much a color that was named weighs beside a thing, which weighs ten.
const SHADE_WEIGHS: u8 = 5;
/// The most that a mood weighs which only says how bright something is.
const HOW: u8 = 3;
/// The most letters of a tag.
const LONGEST_TAG: usize = 16;

/// All that a word can mean, with the words for it in each language as they are searched for: made once, as a theme may
/// be asked for with every letter that is typed.
static KNOWN: LazyLock<Vec<(Meaning, [String; Tongue::ALL.len()])>> = LazyLock::new(|| {
    let moods = moods::all().map(|mood| (Meaning::Mood(mood), mood.says));
    let shades = SHADES.iter().map(|shade| (Meaning::Shade(shade), shade.says));
    let all = moods.chain(shades);
    all.map(|(meaning, says)| (meaning, says.map(folded))).collect()
});

/// What a word was understood as.
#[derive(Debug, Clone, Copy)]
enum Meaning {
    /// A thing, a place, a feeling.
    Mood(&'static Mood),
    /// A color.
    Shade(&'static Shade),
}

impl Meaning {
    /// Whether it is the same as `other`: the same entry of the same table.
    fn is(self, other: Self) -> bool {
        match (self, other) {
            (Self::Mood(own), Self::Mood(other)) => std::ptr::eq(own, other),
            (Self::Shade(own), Self::Shade(other)) => std::ptr::eq(own, other),
            _ => false,
        }
    }

    /// The families it leads to, and how much it weighs.
    const fn votes(self) -> (&'static [Kin], u8) {
        match self {
            Self::Mood(mood) => (mood.kin, mood.weight),
            Self::Shade(shade) => (shade.kin, SHADE_WEIGHS),
        }
    }

    /// How dark it is.
    fn dark(self) -> i32 {
        i32::from(match self {
            Self::Mood(mood) => mood.dark,
            Self::Shade(shade) => shade.dark,
        })
    }

    /// What it is called in English.
    fn name(self) -> String {
        match self {
            Self::Mood(mood) => mood.name(),
            Self::Shade(shade) => shade.name(),
        }
    }
}

/// The family that `words` lead to, what they wish of it, and the dice for the rest, which `seed` throws. None where
/// they say nothing.
pub(super) fn asked(words: &str, seed: u64) -> Option<(&'static Family, Wish, Dice)> {
    let speech = Speech::of(words);
    let found = found(&speech);
    let tongues: Vec<(Tongue, Hit)> = found.iter().map(|(_, tongue, hit)| (*tongue, *hit)).collect();
    let tongue = speech.tongue(&tongues);
    let (said, tags): (Vec<Meaning>, Vec<String>) = understood(&speech, tongue, found).into_iter().unzip();
    let gist = speech.gist(tongue);
    if gist.is_empty() {
        return None;
    }
    let dice = Dice::new(seed).about(&gist);
    // `Dark` is no name for a theme.
    let says_how_only = !said.is_empty() && said.iter().all(|one| one.votes().1 <= HOW);
    let mut wish = Wish {
        name: speech.title(tongue, LONGEST_NAME).filter(|_| !says_how_only),
        emoji: speech.emoji().and_then(|emoji| Motif::parse(&emoji)),
        tags,
        ..Wish::default()
    };
    if said.is_empty() {
        // Nobody knows what it is, so it looks like nothing but itself: always this family in these colors.
        let own = Dice::new(seed_of(&gist));
        let family = own
            .about("family")
            .weighed(FAMILIES, |_, family| f64::from(family.often))
            .copied()?;
        wish.dark = Some(own.about("mode").chance(family.dark));
        wish.story = own.about("story").pick(family.stories);
        return Some((family, wish, dice));
    }
    let family = family_for(&said, &mut dice.about("family"))?;
    let night: i32 = said.iter().map(|one| one.dark()).sum();
    wish.dark = Some(if night.abs() >= SURE {
        night > 0
    } else {
        let percent = f64::from(family.dark) + 15. * f64::from(night);
        dice.about("mode").chance(saturating_u8(percent.clamp(5., 95.)))
    });
    say(&said, family.kin, &mut wish, &mut dice.about("blend"));
    if said.len() == 1 && speech.len() == 1 {
        let is_short = |name: &String| name.chars().count() <= LONGEST_POSTER;
        wish.word = wish.name.clone().filter(is_short);
    }
    Some((family, wish, dice))
}

/// The English words for what `words` mean, whatever language of the app's they are in, and all that say the same: what a
/// theme may be tagged with that is looked for with them.
pub(super) fn meant(words: &str) -> Vec<String> {
    let speech = Speech::of(words);
    let found = found(&speech);
    let tongues: Vec<(Tongue, Hit)> = found.iter().map(|(_, tongue, hit)| (*tongue, *hit)).collect();
    let said = understood(&speech, speech.tongue(&tongues), found);
    let says = said.into_iter().flat_map(|(meaning, _)| {
        let [english, ..] = match meaning {
            Meaning::Mood(mood) => mood.says,
            Meaning::Shade(shade) => shade.says,
        };
        english.split(' ')
    });
    // Part of a word, and an emoji, are nobody's tag.
    says.filter(|word| word.is_ascii() && !word.starts_with('*'))
        .map(|word| word.trim_end_matches('*').replace('_', " "))
        .collect()
}

/// The words of what was `typed` that say something, [`folded`]: neither the small ones of its language nor those that
/// ask for a theme, unless there is no other.
pub(super) fn telling(typed: &str) -> Vec<String> {
    let all: Vec<String> = typed
        .split_whitespace()
        .map(|word| folded(word.trim_matches(is_mark)))
        .filter(|word| !word.is_empty())
        .collect();
    if all.len() < 2 {
        return all;
    }
    let speech = Speech::of(typed);
    let found: Vec<(Tongue, Hit)> = found(&speech).iter().map(|(_, tongue, hit)| (*tongue, *hit)).collect();
    let tongue = speech.tongue(&found);
    let telling: Vec<String> = all
        .iter()
        .filter(|word| !tongue.has_no_use_for(word))
        .cloned()
        .collect();
    if telling.is_empty() { all } else { telling }
}

/// Every place of `speech` where a word of a mood or of a color is, in any language.
fn found(speech: &Speech) -> Vec<(Meaning, Tongue, Hit)> {
    let mut found = Vec::new();
    for (meaning, says) in &*KNOWN {
        for (tongue, listed) in Tongue::ALL.into_iter().zip(says) {
            let hits = speech.find(listed, tongue);
            found.extend(hits.into_iter().map(|hit| (*meaning, tongue, hit)));
        }
    }
    found
}

/// What the words of `speech` mean and what a theme of them is tagged with, in the order they were said and each word
/// once, or both its ends: of all that was `found` in one, what names the most of it, and the words of its own `tongue`
/// before those of others.
fn understood(speech: &Speech, tongue: Tongue, mut found: Vec<(Meaning, Tongue, Hit)>) -> Vec<(Meaning, String)> {
    let small = speech.small(tongue);
    // A German article is an English end.
    found.retain(|(_, own, hit)| *own == tongue || hit.many > 1 || small.get(hit.at) != Some(&true));
    found.sort_by_key(|(_, own, hit)| std::cmp::Reverse((*own == tongue, hit.many, hit.letters)));
    let mut taken: Vec<Hit> = Vec::new();
    let mut said: Vec<(usize, Meaning, String)> = Vec::new();
    for (meaning, own, hit) in found {
        if !taken.iter().all(|other| other.goes_with(&hit)) {
            continue;
        }
        taken.push(hit);
        if !said.iter().any(|(_, other, _)| meaning.is(*other)) {
            // Every tag is English: what was typed, where it is, and else what it is called there.
            let typed = speech.typed(&hit).filter(|_| own == Tongue::English && hit.is_whole());
            let tag = typed.filter(|tag| tag.is_ascii() && tag.len() <= LONGEST_TAG);
            said.push((hit.at, meaning, tag.unwrap_or_else(|| meaning.name())));
        }
    }
    said.sort_by_key(|(at, _, _)| *at);
    said.into_iter().map(|(_, meaning, tag)| (meaning, tag)).collect()
}

/// The family that what was `said` leads to: mostly the one that most of it does.
fn family_for(said: &[Meaning], dice: &mut Dice) -> Option<&'static Family> {
    /// How much a family counts by its place in the list of a word.
    const PLACES: [f64; 6] = [3., 2., 1.5, 1., 0.8, 0.6];
    /// How much of what the nearest family has another needs, where several words are to agree: a forest leads to
    /// autumn as well, and a winter forest doesn't.
    const AGREED: f64 = 0.4;
    /// How much more a family counts for each further word that leads to it: an old computer is neither a record nor a
    /// terminal.
    const TOGETHER: f64 = 0.5;
    let votes = |family: &Family| -> f64 {
        let of = |one: &Meaning| {
            let (kin, weight) = one.votes();
            let at = kin.iter().position(|kin| *kin == family.kin);
            at.and_then(|at| PLACES.get(at))
                .map(|counts| counts * f64::from(weight))
        };
        let all: Vec<f64> = said.iter().filter_map(of).collect();
        let further = nearest_f64(all.len().saturating_sub(1));
        all.iter().sum::<f64>() * (1. + TOGETHER * further)
    };
    if said.len() == 1 {
        // One word leads to several families, so that asking again shows something else.
        return dice.weighed(FAMILIES, |_, family| votes(family).powi(2)).copied();
    }
    let best = FAMILIES.iter().map(|family| votes(family)).fold(0., f64::max);
    let agreed = |family: &Family| {
        let own = votes(family);
        if own >= best * AGREED { own.powi(3) } else { 0. }
    };
    dice.weighed(FAMILIES, |_, family| agreed(family)).copied()
}

/// Puts what was `said` into `wish` for a theme of the family `kin`: what weighs the most is asked first for each thing
/// that a theme has one of.
fn say(said: &[Meaning], kin: Kin, wish: &mut Wish, dice: &mut Dice) {
    /// What a mood weighs at the least that is a thing, and not only how a thing is.
    const THING: u8 = 8;
    let mut moods: Vec<&Mood> = Vec::new();
    let mut shades: Vec<&Shade> = Vec::new();
    for one in said {
        match one {
            Meaning::Mood(mood) => moods.push(mood),
            Meaning::Shade(shade) => shades.push(shade),
        }
    }
    moods.sort_by_key(|mood| std::cmp::Reverse(mood.weight));
    let is_alone = said.len() == 1;
    let tints: Vec<Tints> = moods
        .iter()
        .filter_map(|mood| {
            let lends = mood.weight >= THING && !(is_alone && mood.kin.first() == Some(&kin));
            mood.tints.or_else(|| lends.then(|| own_tints(mood, dice)).flatten())
        })
        .collect();
    wish.tints = blended(&tints, &shades, dice);
    wish.scene = moods.iter().find_map(|mood| mood.scene);
    wish.weather = moods.iter().find_map(|mood| mood.weather);
    wish.pattern = moods.iter().find_map(|mood| mood.pattern);
    wish.film = moods.iter().find_map(|mood| mood.film);
    wish.icons = moods.iter().find_map(|mood| mood.icons);
    wish.glass = moods.iter().find_map(|mood| mood.glass);
    wish.font = moods.iter().find_map(|mood| mood.font);
    let has_things = moods.iter().any(|mood| mood.weight >= THING);
    let signs = moods
        .iter()
        .filter(|mood| !has_things || mood.weight >= THING)
        .map(|mood| mood.signs);
    wish.signs = in_turns(&signs.collect::<Vec<_>>());
}

/// The colors of `mood` where it has none of its own: those of the family it leads to first. In that family itself it
/// has all its stories, and in another, or beside another word, one of these.
fn own_tints(mood: &Mood, dice: &mut Dice) -> Option<Tints> {
    let own = mood.kin.first()?;
    let family = FAMILIES.iter().find(|family| family.kin == *own)?;
    dice.early(family.stories).map(Story::tints)
}

/// The first of each of `lists`, then the second of each and so on, each only once.
fn in_turns(lists: &[&[&'static str]]) -> Vec<&'static str> {
    let most = lists.iter().map(|list| list.len()).max().unwrap_or(0);
    let mut all = Vec::new();
    for sign in (0..most).flat_map(|at| lists.iter().filter_map(move |list| list.get(at))) {
        if !all.contains(sign) {
            all.push(*sign);
        }
    }
    all
}
