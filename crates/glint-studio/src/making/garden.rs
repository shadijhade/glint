//! The garden: children of the looks that a person likes. Each is changed by a few genes, and a gene moves all that goes
//! together, so that every child looks as if somebody had made it on purpose.

pub mod bud;
pub mod colors;
pub mod genes;
pub mod likeness;
pub mod living;
pub mod options;
#[cfg(test)]
pub(super) mod tests;
pub mod together;

use super::chance::{Dice, dice, dice_of};
use super::color::{lch_of, middle, way_round};
use super::js;
use super::mix::{Mix, Which, blended};
use super::modes::{legible, of, other_side, says, sides_of, under_files};
use super::options::is_before;
use super::signs::{joined, own_of};
use super::theme::{
    PARTS, Part, Seen, Theme, drawings_of, side_key, side_of, style_of, taken, with_colors, with_style,
};
use bud::{Bud, Change, Look, Orders, clamp, look_of, worked_out};
use colors::{drawings_turned, recolored};
use genes::{GENES, Gene};
use likeness::alike;
pub use likeness::likeness;
use living::enlivened;
use options::{dressed, settled};
use serde_json::Value as Json;
use std::borrow::Cow;
use together::{CHARACTERS, LAYOUTS, SCENERIES};

/// What children the parents get.
#[derive(Clone, Copy)]
pub struct How<'how> {
    /// How many there are.
    pub count: usize,
    /// The same one gives the same children.
    pub seed: f64,
    /// From 0, where a child is hardly changed, to 100, where anything goes.
    pub wild: f64,
    /// What stays as the first parent has it.
    pub locked: &'how [Part],
    /// All colors of one side of a parent, as Glint shows them. It is asked about the parents themselves, and about no
    /// copy of them.
    pub seen: &'how dyn Fn(&Theme, bool) -> Seen,
}

/// How often each child is made. The best of these stays.
const TRIES: usize = 4;

/// What a child has from one parent or the other: letters with shapes and icons, a head with what is stuck on it.
const GROUPS: [&[Part]; 4] = [
    &[Part::Background],
    &[Part::Colors],
    &[Part::Shapes, Part::Files, Part::Text],
    &[Part::Bars, Part::Stickers],
];

/// All ways to have some of these groups from one parent and some from the other.
fn ways() -> Vec<[bool; 4]> {
    let most = (1_u32 << GROUPS.len()) - 1;
    (1..most)
        .map(|way| [0, 1, 2, 3].map(|at| (way >> at) % 2 == 1))
        .collect()
}

/// The children of these looks: of one, changed copies, and of several, each something of two of them.
#[must_use]
pub fn children(parents: &[Theme], how: &How<'_>) -> Vec<Theme> {
    let looks: Vec<Look> = parents.iter().map(|theme| look_of(theme, how.seen)).collect();
    let Some(Look { theme: parent, .. }) = looks.first() else {
        return Vec::new();
    };
    let orders = orders_of(&mut dice(how.seed));
    let free: Vec<Part> = PARTS.into_iter().filter(|part| !how.locked.contains(part)).collect();
    let wild = clamp(how.wild / 100.0, 0.0, 1.0) * if looks.len() > 1 { 0.35 } else { 1.0 };
    let mut made: Vec<Look> = Vec::new();
    for nth in 0..how.count {
        let (one, other) = pair_of(&looks, nth);
        let way = orders
            .ways
            .get(nth % orders.ways.len().max(1))
            .copied()
            .unwrap_or_default();
        let one_try = |at: usize| {
            let mut throws = dice_of(&format!("{} {nth} {at}", js::text(how.seed)));
            let both = other.map(|other| crossed(one, other, way, &mut throws));
            let both = both.map(|both| worked_out(with_locked(&both, parent, how.locked)));
            let from: Vec<&Theme> = [Some(one), other]
                .into_iter()
                .flatten()
                .map(|look| &look.theme)
                .collect();
            let child = grown(&mut Bud {
                look: both.as_ref().unwrap_or(one),
                parents: &from,
                nth,
                wild,
                free: &free,
                throws,
                orders: &orders,
            });
            let child = if is_before() {
                child
            } else {
                // They have dice of their own, so that all else is thrown as it always was.
                let mut throws = dice_of(&format!("{} {nth} {at} alive", js::text(how.seed)));
                Cow::Owned(enlivened(&child, wild, &free, &mut throws))
            };
            let mut theme = with_locked(&child, parent, how.locked);
            for key in ["author", "about", "tags"] {
                theme.shift_remove(key);
            }
            theme.insert("name".into(), Json::from(""));
            worked_out(theme)
        };
        let mut tries: Vec<Look> = (0..TRIES).map(one_try).collect();
        let neighbors: Vec<&Look> = looks.iter().chain(&made).collect();
        let best = rightly_far(&tries, &neighbors, 0.93 - 0.6 * wild);
        made.push(tries.swap_remove(best));
    }
    made.into_iter().map(|look| look.theme).collect()
}

/// The looks that a child comes from: the only one, or two of several, and other ones for the next child.
fn pair_of(looks: &[Look], nth: usize) -> (&Look, Option<&Look>) {
    let count = looks.len();
    if count == 1 {
        return (&looks[0], None);
    }
    let step = 1 + (nth / count) % (count - 1);
    let (one, other) = (nth % count, (nth + step) % count);
    (&looks[one.min(other)], Some(&looks[one.max(other)]))
}

fn orders_of(throws: &mut Dice) -> Orders {
    let genes: Vec<&'static Gene> = GENES.iter().collect();
    let characters: Vec<_> = CHARACTERS.iter().collect();
    let sceneries = SCENERIES.map(|(name, _)| name);
    Orders {
        genes: throws.mixed(&genes),
        characters: throws.mixed(&characters),
        sceneries: throws.mixed(&sceneries),
        layouts: throws.mixed(&LAYOUTS),
        ways: throws.mixed(&ways()),
        turn: throws.next(),
    }
}

/// The place of the one of these looks whose nearest neighbor is as much like it as it should be.
fn rightly_far(looks: &[Look], neighbors: &[&Look], likeness: f64) -> usize {
    let off = |look: &Look| {
        let all = neighbors.iter().map(|other| alike(look, other));
        (all.fold(f64::NEG_INFINITY, f64::max) - likeness).abs()
    };
    let all = looks.iter().map(off).enumerate();
    let nearest = all.min_by(|(_, one), (_, other)| one.total_cmp(other));
    nearest.map_or(0, |(at, _)| at)
}

/// `child` with all that is locked as `parent` has it.
fn with_locked(child: &Theme, parent: &Theme, locked: &[Part]) -> Theme {
    if locked.is_empty() {
        return child.clone();
    }
    let made = joined(child, parent, locked);
    if !locked.contains(&Part::Stickers) {
        return made;
    }
    // All drawings that signs can show are locked with them. A sign of another parent has to go without its own.
    let strict = taken(&made, parent, locked);
    let is_there = |sign: &&Json| own_of(sign).is_none_or(|name| drawings_of(&strict).get(name).is_some_and(says));
    let signs = ["emblem", "folderSign"].map(|key| (key, style_of(&strict).get(key).filter(is_there).cloned()));
    with_style(&strict, signs)
}

/// A theme with something of two looks. `way` says for each group whether it is from the second one.
fn crossed(one: &Look, other: &Look, way: [bool; 4], throws: &mut Dice) -> Theme {
    let [_, has_other_colors, has_other_letters, has_other_head] = way;
    let parts = GROUPS.iter().zip(way).flat_map(|(group, is_other)| {
        let which = if is_other { Which::Other } else { Which::One };
        group.iter().map(move |part| (*part, which))
    });
    let is_between = throws.does(0.5) && can_meet(one, other);
    let colors = if is_between {
        throws.whole(30.0, 70.0)
    } else if has_other_colors {
        100.0
    } else {
        0.0
    };
    let mix = Mix {
        colors,
        parts: parts.collect(),
    };
    let seen = |theme: &Theme, is_dark_side: bool| {
        let look = if std::ptr::eq(theme, &raw const one.theme) {
            one
        } else {
            other
        };
        look.on(is_dark_side).clone()
    };
    let made = blended(&one.theme, &other.theme, &mix, &seen);
    // The color of a head was chosen for what is drawn on it, and those of the signs for the files that they are on.
    let theme = if has_other_head { &other.theme } else { &one.theme };
    [false, true].into_iter().fold(made, |made, is_dark_side| {
        let head = side_of(theme, is_dark_side).get("head").and_then(Json::as_str);
        let painted = with_colors(&made, is_dark_side, [("head", head.map(str::to_owned))]);
        if has_other_colors == has_other_letters {
            painted
        } else {
            legible(&painted, is_dark_side)
        }
    })
}

/// The grounds and blocks that are large enough to be seen before all else.
const LARGE: [&str; 5] = ["window", "sheet", "title", "sidebar", "toolbar"];

/// Whether there is something good between the colors of two looks. Between black and white there is only gray, and
/// between two hues that are far from each other a third one that nobody chose.
fn can_meet(one: &Look, other: &Look) -> bool {
    let others = sides_of(&other.theme);
    let mut sides = sides_of(&one.theme).iter().filter(|side| others.contains(side));
    sides.all(|side| {
        LARGE.iter().all(|key| {
            let [from, to] = [one, other].map(|look| lch_of(&middle(of(look.on(*side), key))));
            let is_near = way_round(from.h, to.h).abs() < 110.0 || from.c.min(to.c) < 0.04;
            is_near && ((from.l - to.l).abs() < 0.3 || from.c + to.c > 0.16)
        })
    })
}

/// The child that comes of a bud. One gene moves more than the others, for each child another one.
fn grown<'all>(bud: &mut Bud<'all>) -> Cow<'all, Theme> {
    let (look, parents, wild, free) = (bud.look, bud.parents, bud.wild, bud.free);
    let is_free = |gene: &&Gene| gene.parts.iter().any(|part| free.contains(part));
    let named: Vec<&Gene> = bud.orders.genes.iter().copied().filter(is_free).collect();
    let is_tame = |gene: &&Gene| wild >= gene.from.unwrap_or(0.0);
    let tame: Vec<&Gene> = named.iter().copied().filter(is_tame).collect();
    // Where only what is for wild ones may change, that moves in the tame ones too, but less.
    let able = if tame.is_empty() { named } else { tame };
    let Some(first) = able.get(bud.nth % able.len().max(1)) else {
        return Cow::Borrowed(&look.theme);
    };
    let much = 0.12 + 0.88 * wild.sqrt();
    let mut change = Change::default();
    for gene in &GENES {
        let (tame, most) = gene.often;
        if gene.name == first.name {
            (gene.moves)(&mut change, much, bud);
        } else if able.iter().any(|one| one.name == gene.name) && bud.throws.does(tame + (most - tame) * wild) {
            (gene.moves)(&mut change, 0.8 * much, bud);
        }
    }
    if !free.contains(&Part::Colors) {
        return Cow::Owned(settled(dressed(&look.theme, &change, free), parents, free));
    }
    let turned = change.is_turned.then(|| turned_over(look));
    let colored = recolored(turned.as_ref().unwrap_or(look), change.colors, change.blend);
    let colored = drawings_turned(colored, change.colors.turn, free);
    let child = settled(dressed(&colored, &change, free), parents, free);
    // The signs of files were chosen for what these lie on in the parents.
    let is_moved = parents.iter().any(|parent| under_files(parent) != under_files(&child));
    Cow::Owned(if is_moved {
        [false, true].into_iter().fold(child, |made, side| legible(&made, side))
    } else {
        child
    })
}

/// A look for the dark where it was for the light, and the other way round.
fn turned_over(look: &Look) -> Look {
    let is_dark_side = sides_of(&look.theme).first().copied().unwrap_or(false);
    let made = other_side(&look.theme, is_dark_side, look.on(is_dark_side));
    // Nobody sees the side any more that it was made from.
    let mut alone = with_style(&made, [(side_key(is_dark_side), None)]);
    alone.insert("mode".into(), Json::from(side_key(!is_dark_side)));
    worked_out(alone)
}
