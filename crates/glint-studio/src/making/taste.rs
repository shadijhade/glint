//! What somebody likes, as it comes out of the looks that they take and of those that they leave. It is known by the
//! tags that themes are found by, and by some things beside them that need no word.

use super::color::{lch_of, middle};
use super::fits::{chosen, style_on, tags_for};
use super::js::{self, larger, smaller};
use super::math;
use super::modes::of;
use super::record::Record;
use super::theme::{Seen, Theme};
use glint_model::num::nearest_f64;
use serde_json::{Map, Value as Json, json};
use std::f64::consts::PI;
use std::sync::LazyLock;

/// How much there is of each trait, by its name.
pub type Traits = Record<f64>;

/// What is known of a taste.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Taste {
    /// How much each trait is liked. What is less than 0 isn't.
    pub likes: Traits,
    /// How much was asked about each.
    pub asked: Traits,
    /// How many answers it comes from.
    pub answers: usize,
}

impl Taste {
    /// As it is kept until the next time.
    #[must_use]
    pub fn to_json(&self) -> Json {
        let told = |traits: &Traits| -> Map<String, Json> {
            let each = traits.iter().map(|(name, much)| (name.to_owned(), js::num(*much)));
            each.collect()
        };
        json!({ "likes": told(&self.likes), "asked": told(&self.asked), "answers": self.answers })
    }

    /// What was kept so. That is the taste of somebody who has said nothing yet where nothing was.
    #[must_use]
    pub fn of_json(kept: &Json) -> Self {
        let read = |key: &str| -> Traits {
            let each = kept.get(key).and_then(Json::as_object).into_iter().flatten();
            each.filter_map(|(name, much)| Some((name.as_str(), much.as_f64()?)))
                .collect()
        };
        let answers = kept.get("answers").and_then(Json::as_u64);
        Self {
            likes: read("likes"),
            asked: read("asked"),
            answers: answers.and_then(|answers| usize::try_from(answers).ok()).unwrap_or(0),
        }
    }
}

/// The taste of somebody who has said nothing yet.
pub static UNKNOWN: LazyLock<Taste> = LazyLock::new(Taste::default);

/// Where on the wheel the colors are that somebody can like, and how strong a color is all of itself.
const HUES: [(&str, f64); 5] = [
    ("red", 25.0),
    ("yellow", 90.0),
    ("green", 150.0),
    ("blue", 250.0),
    ("purple", 310.0),
];
const STRONG: f64 = 0.12;

/// The choices that go from less to more.
const LEVELS: [(&str, &[&str]); 2] = [
    ("corners", &["square", "slight", "soft", "round", "full"]),
    ("head", &["hidden", "small", "regular", "large", "huge", "poster"]),
];

/// How much one answer says.
const LEARNS: f64 = 1.0;

/// From how many answers on a pair is asked for what is liked as much as for what isn't known.
const SURE: f64 = 4.0;

/// How much a look loses for being like one that was chosen before it.
const ALIKE: f64 = 0.8;

/// From how much on somebody is said to like something, and how many words there are for a taste at most.
const LIKED: f64 = 0.25;
const WORDS: usize = 4;

/// How much there is of the trait `name`, which is no number where nothing says.
fn much_of(traits: &Traits, name: &str) -> f64 {
    traits.get(name).copied().unwrap_or(f64::NAN)
}

/// How much is known of the trait `name`, which is nothing where nothing says.
fn known_of(traits: &Traits, name: &str) -> f64 {
    traits.get(name).copied().unwrap_or(0.0)
}

/// What a side of `theme` is like, from 0 to 1 for each trait. All its colors are `seen`.
#[must_use]
pub fn traits_of(theme: &Theme, is_dark: bool, seen: &Seen) -> Traits {
    let style = style_on(theme, is_dark);
    let accent = lch_of(&middle(of(seen, "accent")));
    let mut traits = Traits::new();
    for tag in tags_for(theme, is_dark, seen) {
        traits.set(tag.tag, smaller(1.0, tag.points));
    }
    for (name, hue) in HUES {
        let near = larger(0.0, math::cos((accent.h - hue) * PI / 180.0));
        traits.set(name, near * smaller(1.0, accent.c / STRONG));
    }
    for (key, all) in LEVELS {
        let said = chosen(&style, key);
        let place = all.iter().position(|one| Some(*one) == said).unwrap_or(0);
        traits.set(key, nearest_f64(place) / nearest_f64(all.len() - 1));
    }
    traits
}

/// How much what has these traits is to a taste.
#[must_use]
pub fn liking(taste: &Taste, traits: &Traits) -> f64 {
    let all = traits.iter();
    all.fold(0.0, |sum, (name, much)| sum + known_of(&taste.likes, name) * much)
}

/// The taste after `one` was taken and `other` was left. The less that was to be expected, the more it says.
#[must_use]
pub fn answered(taste: &Taste, one: &Traits, other: &Traits) -> Taste {
    let surprise = 1.0 / (1.0 + math::exp(liking(taste, one) - liking(taste, other)));
    let (mut likes, mut asked) = (taste.likes.clone(), taste.asked.clone());
    for (name, much) in one.iter() {
        let apart = much - much_of(other, name);
        likes.set(name, known_of(&likes, name) + LEARNS * surprise * apart);
        asked.set(name, known_of(&asked, name) + apart.abs());
    }
    Taste {
        likes,
        asked,
        answers: taste.answers + 1,
    }
}

/// The taste after all of `left` were left, where looks are `usual` otherwise.
#[must_use]
pub fn refused(taste: &Taste, left: &[Traits], usual: &Traits) -> Taste {
    let after = left
        .iter()
        .fold(taste.clone(), |taste, traits| answered(&taste, usual, traits));
    Taste {
        answers: taste.answers + 1,
        ..after
    }
}

/// What `all` are like in the middle.
#[must_use]
pub fn usual_of(all: &[Traits]) -> Traits {
    let Some(first) = all.first() else {
        return Traits::new();
    };
    let middle = |name: &str| all.iter().fold(0.0, |sum, one| sum + much_of(one, name)) / nearest_f64(all.len());
    first.keys().map(|name| (name, middle(name))).collect()
}

/// How far two are from each other, with each trait as much as `weigh` says.
fn apart(one: &Traits, other: &Traits, weigh: impl Fn(&str) -> f64) -> f64 {
    let all = one.iter();
    all.fold(0.0, |sum, (name, much)| {
        sum + weigh(name) * (much - much_of(other, name)).abs()
    })
}

/// The places of the two of `all` to ask about: they differ most in what isn't known of the taste, and the more is
/// known, the more they are both to it.
#[must_use]
pub fn two_of(taste: &Taste, all: &[Traits]) -> (usize, usize) {
    let likings: Vec<f64> = all.iter().map(|traits| liking(taste, traits)).collect();
    let sure = (nearest_f64(taste.answers) / SURE).min(1.0);
    let is_new = |name: &str| 1.0 / (1.0 + known_of(&taste.asked, name));
    let (mut two, mut most) = ((0, 1), f64::NEG_INFINITY);
    for (first, one) in all.iter().enumerate() {
        for (second, other) in all.iter().enumerate().skip(first + 1) {
            let says = apart(one, other, is_new) + sure * (likings[first] + likings[second]);
            if says > most {
                (two, most) = ((first, second), says);
            }
        }
    }
    two
}

/// The places of the `count` of `all` that are most to a taste, the best first. They aren't all alike.
#[must_use]
pub fn best_of(taste: &Taste, all: &[Traits], count: usize) -> Vec<usize> {
    let mut left: Vec<usize> = (0..all.len()).collect();
    let mut best: Vec<usize> = Vec::new();
    let likeness = |one: &Traits, other: &Traits| larger(0.0, 1.0 - apart(one, other, |_| 1.0) / 4.0);
    while best.len() < count && !left.is_empty() {
        let worth = |at: usize| {
            let alike = best.iter().map(|other| likeness(&all[at], &all[*other]));
            liking(taste, &all[at]) - ALIKE * alike.fold(0.0, larger)
        };
        let mut next = (left[0], worth(left[0]));
        for at in left.iter().skip(1) {
            let much = worth(*at);
            if much > next.1 {
                next = (*at, much);
            }
        }
        best.push(next.0);
        left.retain(|at| *at != next.0);
    }
    best
}

/// The tags for what somebody likes, the most liked first.
#[must_use]
pub fn tags_of<'tags>(taste: &Taste, tags: &[&'tags str]) -> Vec<&'tags str> {
    let liked = |tag: &str| known_of(&taste.likes, tag);
    let mut all: Vec<&str> = tags.iter().copied().filter(|tag| liked(tag) >= LIKED).collect();
    all.sort_by(|one, other| liked(other).total_cmp(&liked(one)));
    all.truncate(WORDS);
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::chance::{dice, dice_of, hash_of};
    use crate::making::fits::TAGS;
    use crate::making::garden::{How, children};
    use crate::making::hour::{Moment, theme_at};
    use crate::making::options::before;
    use crate::making::seen::seen_of;
    use crate::making::theme::Theme;
    use glint_model::num::saturating_usize;

    /// What the script makes of looks and answers, line by line.
    const GOLD: &str = include_str!("gold/basex_taste.txt");

    /// A number with twelve digits after the point.
    fn near(number: f64) -> String {
        js::fixed(number, 12)
    }

    fn nearly(traits: &Traits) -> String {
        let all = traits.iter().map(|(name, much)| format!("{name}={}", near(*much)));
        all.collect::<Vec<_>>().join(" ")
    }

    fn shown(taste: &Taste) -> String {
        format!(
            "{} ## {} ## {}",
            taste.answers,
            nearly(&taste.likes),
            nearly(&taste.asked)
        )
    }

    fn places(all: &[usize]) -> String {
        all.iter().map(ToString::to_string).collect::<Vec<_>>().join(" ")
    }

    fn pair((one, other): (usize, usize)) -> String {
        format!("{one} {other}")
    }

    fn traits<const COUNT: usize>(all: [(&str, f64); COUNT]) -> Traits {
        all.into_iter().collect()
    }

    /// What some looks are like that differ as much as those that Glint thinks up: thirty for an hour of a day, and five
    /// that grow from each.
    static LOOKS: LazyLock<Vec<Traits>> = LazyLock::new(|| {
        let families = (0..30_u32).flat_map(|seed| {
            let seed = f64::from(seed);
            let mut throws = dice(seed);
            let hour = throws.between(0.0, 24.0);
            let month = saturating_usize(throws.whole(0.0, 11.0));
            let sky = theme_at(Moment { hour, month }, seed);
            let how = How {
                count: 5,
                seed,
                wild: 100.0,
                locked: &[],
                seen: &seen_of,
            };
            // The looks are those that the script's garden had.
            let _before = before::go_back();
            let grown = children(std::slice::from_ref(&sky), &how);
            std::iter::once(sky).chain(grown)
        });
        let like = families.map(|theme| {
            let is_dark = theme.get("mode").is_some_and(|mode| mode == "dark");
            traits_of(&theme, is_dark, &seen_of(&theme, is_dark))
        });
        like.collect()
    });

    /// The script wrote each number of these down to its last digit.
    #[test]
    fn the_looks_are_like_those_of_the_scripts_own_test() {
        let one = |trait_of: &str| {
            let (name, much) = trait_of.split_once('=').expect("a trait");
            (name.to_owned(), much.parse::<f64>().expect("a number"))
        };
        let lines = GOLD.lines().filter_map(|line| line.strip_prefix("traits\t"));
        let gold: Vec<Traits> = lines.map(|line| line.split(' ').map(one).collect()).collect();
        assert_eq!(LOOKS.len(), gold.len());
        for (at, (made, gold)) in LOOKS.iter().zip(&gold).enumerate() {
            assert_eq!(nearly(made), nearly(gold), "look {at}");
        }
    }

    /// Where the six looks that are chosen for each of forty people stand among all in their own taste, from 0 to 1,
    /// after eight answers of each.
    fn ranks(all: &[Traits]) -> Vec<f64> {
        let names: Vec<&str> = all[0].keys().collect();
        let rank = |person: usize| {
            let mut throws = dice_of(&format!("person {person}"));
            let wants = throws.mixed(&names).into_iter().take(5).enumerate();
            let own = Taste {
                likes: wants
                    .map(|(at, name)| (name, if at % 2 > 0 { -1.0 } else { 1.0 }))
                    .collect(),
                ..Taste::default()
            };
            let mut taste = UNKNOWN.clone();
            for _ in 0..8 {
                let some: Vec<Traits> = throws.mixed(all).into_iter().take(24).collect();
                let (first, second) = two_of(&taste, &some);
                let (one, other) = (&some[first], &some[second]);
                taste = if liking(&own, one) > liking(&own, other) {
                    answered(&taste, one, other)
                } else {
                    answered(&taste, other, one)
                };
            }
            let likings: Vec<f64> = all.iter().map(|traits| liking(&own, traits)).collect();
            let best: Vec<f64> = best_of(&taste, all, 6).into_iter().map(|at| likings[at]).collect();
            assert_eq!(best.len(), 6);
            best.iter().fold(0.0, |sum, one| {
                let as_good = likings.iter().filter(|other| *other <= one).count();
                sum + nearest_f64(as_good) / nearest_f64(all.len()) / 6.0
            })
        };
        (0..40).map(rank).collect()
    }

    fn middle_of(ranks: &[f64]) -> f64 {
        ranks.iter().fold(0.0, |sum, rank| sum + rank) / nearest_f64(ranks.len())
    }

    #[test]
    fn after_eight_answers_the_looks_for_somebody_are_more_to_their_taste_than_most() {
        let middle = middle_of(&ranks(&LOOKS));
        assert!(middle > 0.72, "better than {middle}");
    }

    /// What a line of the script's list says about one of its rounds, in which the taste hears an answer.
    fn of_round(what: &str, round: usize, taste: &mut Taste, all: &[Traits]) -> Vec<String> {
        let some = &all[round * 11..round * 11 + 24];
        match what {
            "round" => {
                let (one, other) = two_of(taste, some);
                let left = [one, other, (one + 3) % some.len()].map(|at| some[at].clone());
                *taste = if round % 4 == 3 {
                    refused(taste, &left, &usual_of(some))
                } else {
                    answered(taste, &some[one], &some[other])
                };
                vec![pair((one, other)), shown(taste)]
            }
            "best" => [
                best_of(taste, all, 6),
                best_of(taste, some, 30),
                best_of(taste, some, 0),
            ]
            .iter()
            .map(|best| places(best))
            .collect(),
            "tags" => {
                let mut names: Vec<&str> = all[0].keys().collect();
                names.reverse();
                vec![tags_of(taste, &TAGS).join(" "), tags_of(taste, &names).join(" ")]
            }
            _ => {
                let likings = all[round..round + 6].iter().map(|traits| near(liking(taste, traits)));
                vec![likings.collect::<Vec<_>>().join(" ")]
            }
        }
    }

    /// What a line of the script's list says about looks that say less than others.
    fn of_less(what: &str, asked: &[usize], taste: &Taste, all: &[Traits]) -> Vec<String> {
        let less = [
            traits([("light", 1.0), ("warm", 0.5)]),
            traits([("light", 0.25)]),
            traits([("warm", 0.75), ("cold", 1.0), ("light", 0.0)]),
            Traits::new(),
        ];
        let first_of = |one: usize, other: usize| answered(&UNKNOWN, &less[one], &less[other]);
        match what {
            "less" => {
                let (one, other) = (&less[asked[0]], &less[asked[1]]);
                let after = answered(taste, one, other);
                let likings = [liking(&after, one), liking(&after, &all[0])].map(near);
                vec![shown(&answered(&UNKNOWN, one, other)), likings.join(" ")]
            }
            "usual" => vec![
                nearly(&usual_of(&less)),
                nearly(&usual_of(&[less[1].clone(), less[0].clone()])),
            ],
            "two" => [
                two_of(taste, &less),
                two_of(&UNKNOWN, &less),
                two_of(&first_of(0, 1), &less),
            ]
            .map(pair)
            .to_vec(),
            _ => vec![
                places(&best_of(taste, &less, 4)),
                places(&best_of(&first_of(0, 2), &less, 3)),
            ],
        }
    }

    /// The tags of a taste that likes some things as much as others, and one just too little.
    fn tags_of_odd() -> Vec<String> {
        let likes = [
            ("light", 0.25),
            ("dark", 0.2499),
            ("warm", 3.0),
            ("cold", 3.0),
            ("calm", -1.0),
            ("neon", 0.5),
            ("space", 0.5),
            ("cute", 9.0),
        ];
        let odd = Taste {
            likes: traits(likes),
            asked: Traits::new(),
            answers: 2,
        };
        let some = ["cold", "warm", "x", "neon", "space", "light"];
        vec![tags_of(&odd, &TAGS).join(" "), tags_of(&odd, &some).join(" ")]
    }

    /// What is found here for one line of the script's list, after its tag.
    fn found(tag: &str, parts: &[&str], taste: &mut Taste, all: &[Traits]) -> Vec<String> {
        let words: Vec<&str> = tag.split(' ').collect();
        let number = |at: usize| words[at].parse::<usize>().expect("a number");
        match words[..] {
            ["sky"] => {
                let theme: Theme = serde_json::from_str(parts[0]).expect("a theme");
                let is_dark = theme.get("mode").is_some_and(|mode| mode == "dark");
                vec![
                    parts[0].to_owned(),
                    nearly(&traits_of(&theme, is_dark, &seen_of(&theme, is_dark))),
                ]
            }
            ["traits"] => vec![parts[0].to_owned()],
            ["usual"] => vec![nearly(&usual_of(all))],
            ["usual", "of", "none"] => vec![nearly(&usual_of(&[]))],
            ["two", "of", "none"] => vec![pair(two_of(&UNKNOWN, &[])), pair(two_of(&UNKNOWN, &all[..1]))],
            ["round" | "best" | "tags" | "liking", _] => of_round(words[0], number(1), taste, all),
            ["less", _, _] => of_less("less", &[number(1), number(2)], taste, all),
            ["usual" | "two" | "best", "of", "less"] => of_less(words[0], &[], taste, all),
            ["tags", "of", "odd"] => tags_of_odd(),
            ["people"] => {
                let ranks = ranks(all);
                vec![
                    near(middle_of(&ranks)),
                    ranks.iter().map(|rank| near(*rank)).collect::<Vec<_>>().join(" "),
                ]
            }
            _ => panic!("no such line: {tag}"),
        }
    }

    #[test]
    fn a_taste_is_found_as_the_script_finds_it() {
        let gold = GOLD.replace("\r\n", "\n");
        let mut taste = UNKNOWN.clone();
        for (nth, line) in gold.trim_end_matches('\n').split('\n').enumerate() {
            let parts: Vec<&str> = line.split('\t').collect();
            let made = found(parts[0], &parts[1..], &mut taste, &LOOKS);
            assert_eq!(made, parts[1..], "line {}: {}", nth + 1, parts[0]);
        }
        assert_eq!(taste.answers, 14);
    }

    #[test]
    fn a_look_is_like_what_the_script_says_of_it() {
        let gold = include_str!("gold/basex_fits.txt").replace("\r\n", "\n");
        let mut count = 0;
        for (nth, line) in gold.trim_end_matches('\n').split('\n').enumerate() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts[0] == "all" {
                continue;
            }
            let theme: Theme = serde_json::from_str(parts[1]).expect("a theme");
            let found: Vec<&str> = parts[2].split(" ## ").collect();
            for (is_dark, gold) in [(false, found[1]), (true, found[3])] {
                let like = nearly(&traits_of(&theme, is_dark, &seen_of(&theme, is_dark)));
                let made = if parts[0] == "whole" {
                    like
                } else {
                    hash_of(&like).to_string()
                };
                assert_eq!(made, gold, "line {}: {}", nth + 1, parts[1]);
                count += 1;
            }
        }
        assert_eq!(count, 310);
    }
}
