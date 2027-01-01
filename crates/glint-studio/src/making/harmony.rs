//! Five colors that go together. Each is a handle on the wheel, and a rule says how far they are from one another, so
//! that the others turn with the one that is dragged.

use super::color::{Lch, STRONGEST, strongest, turned, way_round};
use super::math;
use crate::english;
use std::f64::consts::PI;

/// A rule for the handles on the wheel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Harmony {
    /// What it is known by.
    pub id: &'static str,
    /// What it is called, in English.
    pub label: &'static str,
    /// What it does, in English.
    pub detail: &'static str,
    /// How far each handle is from the first, in degrees round the wheel. Where the rule doesn't say that, there are
    /// none.
    pub turns: &'static [f64],
}

/// The five colors that go together, in the order of their handles.
pub type Five = [Lch; 5];

/// All the rules there are, from the plainest to the most colorful.
pub static HARMONIES: [Harmony; 10] = [
    Harmony {
        id: "free",
        label: english!("Free"),
        detail: english!("Each handle moves by itself"),
        turns: &[],
    },
    Harmony {
        id: "together",
        label: english!("Together"),
        detail: english!("All of them turn as one"),
        turns: &[],
    },
    Harmony {
        id: "one",
        label: english!("One color"),
        detail: english!("Lighter and darker, stronger and paler"),
        turns: &[0.0, 0.0, 0.0, 0.0, 0.0],
    },
    Harmony {
        id: "neighbors",
        label: english!("Neighbors"),
        detail: english!("Colors side by side on the wheel"),
        turns: &[0.0, 36.0, 72.0, 324.0, 18.0],
    },
    Harmony {
        id: "opposite",
        label: english!("Opposite"),
        detail: english!("Two colors that face each other"),
        turns: &[0.0, 180.0, 180.0, 0.0, 180.0],
    },
    Harmony {
        id: "split",
        label: english!("Split"),
        detail: english!("One color and the two beside its opposite"),
        turns: &[0.0, 150.0, 210.0, 210.0, 150.0],
    },
    Harmony {
        id: "triangle",
        label: english!("Triangle"),
        detail: english!("Three colors, equally far apart"),
        turns: &[0.0, 120.0, 240.0, 240.0, 120.0],
    },
    Harmony {
        id: "square",
        label: english!("Four corners"),
        detail: english!("Four colors, equally far apart"),
        turns: &[0.0, 180.0, 90.0, 270.0, 180.0],
    },
    Harmony {
        id: "five",
        label: english!("Five corners"),
        detail: english!("Five colors, equally far apart"),
        turns: &[0.0, 144.0, 216.0, 72.0, 288.0],
    },
    Harmony {
        id: "golden",
        label: english!("Golden angle"),
        detail: english!("Spaced like the seeds of a sunflower"),
        turns: &[0.0, 137.5, 275.0, 52.5, 190.0],
    },
];

/// How light and how strong the four others are beside a strong first one.
const BESIDE: [(f64, f64); 4] = [(0.66, 0.95), (0.86, 0.82), (0.48, 0.7), (0.78, 0.5)];

/// No color is stronger than this beside the others by itself. Some could be: a screen has a pink of 0.32.
const LOUDEST: f64 = 0.19;

/// Where the others are while no handle follows another.
const FREE: [f64; 5] = [0.0, 160.0, 200.0, 45.0, 320.0];

/// So far from the handles, no rule fits any more.
const FAR: f64 = 14.0;

/// How far in strength two handles are from each other that are less than so many degrees apart.
const APART: f64 = 0.15;
const BESIDE_ANOTHER: f64 = 8.0;

/// Below this part of its strength, a color is a gray that a handle can't be measured by.
const GRAY: f64 = 0.004;

/// `value` from 0 to 1. What is no number stays none.
fn clamp(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

/// How far the handle at `at` is from the first by these `turns`. One that they don't speak of has no place.
fn turn_of(turns: &[f64], at: usize) -> f64 {
    turns.get(at).copied().unwrap_or(f64::NAN)
}

/// How strong a color is: 0 for a gray, and 1 for the strongest that a screen has there.
#[must_use]
pub fn strength_of(color: Lch) -> f64 {
    let Lch { l, c, h } = color;
    if c < 0.0005 {
        0.0
    } else {
        clamp(c / strongest(l, h, STRONGEST).max(0.0005))
    }
}

/// The color of this light and this place on the wheel that is so strong, from 0 to 1.
#[must_use]
pub fn with_strength(l: f64, h: f64, strength: f64) -> Lch {
    Lch {
        l,
        c: strongest(l, h, STRONGEST) * strength,
        h: turned(h),
    }
}

/// Five colors that begin with this one and stand as `harmony` says, with strengths and lights that go together.
#[must_use]
pub fn arranged(first: Lch, harmony: &Harmony) -> Five {
    let turns = if harmony.turns.is_empty() {
        &FREE[..]
    } else {
        harmony.turns
    };
    let vivid = 0.55 + 0.45 * strength_of(first).sqrt();
    let other = |at: usize| {
        let (l, part) = BESIDE[at];
        let h = first.h + turn_of(turns, at + 1);
        let other = with_strength(f64::midpoint(l, brightest(h)), h, part * vivid);
        Lch {
            c: if other.c.is_nan() {
                other.c
            } else {
                other.c.min(LOUDEST)
            },
            ..other
        }
    };
    [first, other(0), other(1), other(2), other(3)]
}

/// How light a color with this place on the wheel is where it is the most itself: yellow is light, and blue is dark.
#[must_use]
pub fn brightest(h: f64) -> f64 {
    let (mut light, mut most) = (0.45, f64::NEG_INFINITY);
    for step in 0..24_u32 {
        let l = 0.45 + f64::from(step) * 0.0225;
        let strength = strongest(l, h, STRONGEST);
        if strength > most {
            (light, most) = (l, strength);
        }
    }
    light
}

/// The handles once the one at `which` was dragged to another strength and another place on the wheel: those of `to`,
/// whose light is not looked at. The others turn with it as `harmony` says, and get stronger or paler by as much as
/// it does.
#[must_use]
pub fn moved(points: &Five, which: usize, to: Lch, harmony: &Harmony) -> Five {
    let Some(&was) = points.get(which) else {
        return *points;
    };
    let is = Lch {
        l: was.l,
        c: to.c,
        h: turned(to.h),
    };
    let places = points.map(|point| point.h);
    let turns = if harmony.id == "together" {
        &places[..]
    } else {
        harmony.turns
    };
    let times = if strength_of(was) < GRAY {
        1.0
    } else {
        strength_of(is) / strength_of(was)
    };
    let mut moved = *points;
    for (at, point) in moved.iter_mut().enumerate() {
        if at == which {
            *point = is;
        } else if !turns.is_empty() {
            let h = is.h + turn_of(turns, at) - turn_of(turns, which);
            *point = with_strength(point.l, h, clamp(strength_of(*point) * times));
        }
    }
    moved
}

/// The handles as `harmony` has them round the one at `which`, each as light and as strong as it is. Only where it
/// would lie on another one it is stronger or paler, so that each can be taken.
#[must_use]
pub fn standing(points: &Five, which: usize, harmony: &Harmony) -> Five {
    let Some(&held) = points.get(which) else {
        return *points;
    };
    let mut all = moved(points, which, held, harmony);
    if harmony.turns.is_empty() {
        return all;
    }
    let others: Vec<usize> = (0..points.len()).filter(|at| *at != which).collect();
    for (before, &at) in others.iter().enumerate() {
        let here = all[at];
        let beside = std::iter::once(which).chain(others.iter().copied().take(before));
        let taken: Vec<f64> = beside
            .map(|other| all[other])
            .filter(|other| way_round(other.h, here.h).abs() < BESIDE_ANOTHER)
            .map(strength_of)
            .collect();
        all[at] = with_strength(here.l, here.h, free_near(strength_of(here), &taken));
    }
    all
}

/// The strength nearest to `strength` that is `APART` from all that are `taken`.
fn free_near(strength: f64, taken: &[f64]) -> f64 {
    let is_free = |one: &f64| taken.iter().all(|other| (one - other).abs() > APART - 0.001);
    let edges = taken
        .iter()
        .flat_map(|other| [other - APART, other + APART])
        .filter(|one| (0.0..=1.0).contains(one));
    let mut free: Vec<f64> = std::iter::once(strength).chain(edges).filter(is_free).collect();
    free.sort_by(|one, other| (one - strength).abs().total_cmp(&(other - strength).abs()));
    free.first().copied().unwrap_or(strength)
}

/// The rule that these colors are nearest to. Where they follow none, no handle follows another.
#[must_use]
pub fn nearest(points: &Five) -> &'static Harmony {
    let free = &HARMONIES[0];
    let strengths = points.map(strength_of);
    let sum = strengths.iter().fold(0.0, |sum, strength| sum + strength);
    let all = if sum == 0.0 || sum.is_nan() { 1.0 } else { sum };
    // How far the handles are from where `turns` would have them. A pale one counts for less.
    let off = |rule: &Harmony| {
        let firsts: Vec<f64> = points
            .iter()
            .enumerate()
            .map(|(at, point)| point.h - turn_of(rule.turns, at))
            .collect();
        let first = middle_of(&firsts, &strengths);
        let away = firsts.iter().zip(&strengths);
        away.fold(0.0, |sum, (h, strength)| sum + way_round(first, *h).abs() * strength) / all
    };
    let rules = HARMONIES.iter().skip(1).filter(|rule| !rule.turns.is_empty());
    let best = rules.reduce(|best, rule| if off(rule) < off(best) - 0.01 { rule } else { best });
    best.filter(|best| off(best) <= FAR).unwrap_or(free)
}

/// The place on the wheel that is in the middle of others, each of which counts for so much.
fn middle_of(places: &[f64], weights: &[f64]) -> f64 {
    let sum = |of: fn(f64) -> f64| {
        let all = places.iter().zip(weights);
        all.fold(0.0, |sum, (h, weight)| sum + of(h * PI / 180.0) * weight)
    };
    turned(math::atan2(sum(math::sin), sum(math::cos)) * 180.0 / PI)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::chance::{dice, hash_of};
    use crate::making::color::{color_of, distance};
    use crate::making::js;
    use crate::making::wheel::place_of;

    fn rules() -> Vec<&'static Harmony> {
        HARMONIES.iter().filter(|rule| !rule.turns.is_empty()).collect()
    }

    fn near(one: f64, other: f64, about: &str) {
        assert!((one - other).abs() < 0.001, "{about}");
    }

    /// A color that is no gray, neither very light nor very dark.
    fn any_color(seed: u32) -> Lch {
        let mut throws = dice(f64::from(seed));
        let (l, h) = (throws.between(0.35, 0.85), throws.between(0.0, 360.0));
        let c = strongest(l, h, STRONGEST) * throws.between(0.3, 1.0);
        Lch { l, c, h }
    }

    #[test]
    fn five_colors_begin_with_the_first_and_stand_as_the_rule_says() {
        for harmony in rules() {
            for seed in 1..=40 {
                let first = any_color(seed);
                let five = arranged(first, harmony);
                assert_eq!((five.len(), harmony.turns.len(), five[0]), (5, 5, first));
                for (at, Lch { l, c, h }) in five.iter().copied().enumerate() {
                    let about = format!("{}, handle {at}", harmony.id);
                    near(way_round(first.h + harmony.turns[at], h), 0.0, &about);
                    assert!(
                        at == 0 || (l > 0.45 && l < 0.95 && c <= strongest(l, h, STRONGEST)),
                        "{about}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_four_others_can_be_told_apart_also_where_all_are_of_one_color() {
        for harmony in rules() {
            for seed in 1..=40 {
                let five = arranged(any_color(seed), harmony);
                let others: Vec<String> = five.iter().skip(1).copied().map(color_of).collect();
                for (at, color) in others.iter().enumerate() {
                    for other in others.iter().skip(at + 1) {
                        assert!(distance(color, other) > 0.04, "{color} {other}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_others_turn_with_the_handle_that_is_dragged_and_get_paler_with_it() {
        for harmony in rules() {
            for (which, seed) in (1..=5).enumerate() {
                let before = arranged(any_color(seed), harmony);
                let was = before[which];
                let h = was.h + 100.0;
                let to = Lch {
                    l: 0.0,
                    c: (strongest(was.l, h, STRONGEST) * strength_of(was)) / 2.0,
                    h,
                };
                let after = moved(&before, which, to, harmony);
                for (at, point) in after.iter().enumerate() {
                    let about = format!("{}, handle {at}", harmony.id);
                    near(way_round(before[at].h + 100.0, point.h), 0.0, &about);
                    near(strength_of(*point), strength_of(before[at]) / 2.0, &about);
                    assert_eq!(point.l.to_bits(), before[at].l.to_bits());
                }
            }
        }
    }

    #[test]
    fn a_free_handle_takes_no_other_with_it_and_what_is_given_stays_as_it_was() {
        let free = &HARMONIES[0];
        let before = arranged(any_color(7), free);
        let copy = before;
        let to = Lch {
            l: 0.0,
            c: 0.1,
            h: -10.0,
        };
        let after = moved(&before, 2, to, free);
        let mut wanted = before;
        wanted[2] = Lch {
            l: before[2].l,
            c: 0.1,
            h: 350.0,
        };
        assert_eq!(after, wanted);
        assert_eq!(before, copy);
    }

    #[test]
    fn where_all_turn_as_one_they_stay_as_far_apart_as_they_were() {
        let (free, together) = (&HARMONIES[0], &HARMONIES[1]);
        let before = arranged(any_color(7), free);
        let to = Lch {
            h: before[1].h + 100.0,
            ..before[1]
        };
        let after = moved(&before, 1, to, together);
        for (at, point) in after.iter().enumerate() {
            near(way_round(before[at].h + 100.0, point.h), 0.0, &format!("handle {at}"));
            assert_eq!(point.l.to_bits(), before[at].l.to_bits());
        }
    }

    #[test]
    fn by_another_rule_the_handle_that_is_held_stays_and_each_can_be_taken() {
        let free = &HARMONIES[0];
        for harmony in rules() {
            for (which, seed) in (1..=5).enumerate() {
                let before = arranged(any_color(seed), free);
                let after = standing(&before, which, harmony);
                let about = format!("{}, handle {which}", harmony.id);
                near(distance(&color_of(after[which]), &color_of(before[which])), 0.0, &about);
                let places: Vec<_> = after.iter().copied().map(place_of).collect();
                for (at, one) in places.iter().enumerate() {
                    let others: Vec<f64> = places
                        .iter()
                        .skip(at + 1)
                        .map(|other| math::hypot2(one.across - other.across, one.down - other.down))
                        .collect();
                    assert!(
                        others.iter().all(|far| *far > 0.03),
                        "{}, handle {at}: {others:?}",
                        harmony.id
                    );
                }
            }
        }
    }

    #[test]
    fn a_gray_can_be_dragged_into_color_and_its_others_have_color_still() {
        let rule = rules()[1];
        let gray = Lch { l: 0.6, c: 0.0, h: 0.0 };
        let five = arranged(gray, rule);
        let to = Lch {
            l: 0.0,
            c: 0.1,
            h: 200.0,
        };
        let after = moved(&five, 0, to, rule);
        for (at, point) in after.iter().enumerate().skip(1) {
            near(strength_of(*point), strength_of(five[at]), &format!("handle {at}"));
        }
    }

    #[test]
    fn five_colors_tell_which_rule_they_follow() {
        let (free, rules) = (&HARMONIES[0], rules());
        for seed in 1..=40 {
            for harmony in std::iter::once(free).chain(rules.iter().copied()) {
                assert_eq!(nearest(&arranged(any_color(seed), harmony)).id, harmony.id);
            }
            let mut throws = dice(f64::from(seed));
            let about = arranged(any_color(seed), rules[4]).map(|color| Lch {
                h: color.h + throws.between(-6.0, 6.0),
                ..color
            });
            assert_eq!(nearest(&about).id, rules[4].id);
        }
    }

    fn written(points: &[Lch]) -> String {
        let all = points.iter().map(|point| {
            let Lch { l, c, h } = *point;
            format!("{} {} {} {}", color_of(*point), js::text(l), js::text(c), js::text(h))
        });
        all.collect::<Vec<_>>().join(" | ")
    }

    #[test]
    fn the_handles_stand_where_the_script_has_them() {
        let mut throws = dice(21.0);
        let mut all = Vec::new();
        for time in 0..24 {
            let (l, h) = (throws.between(0.1, 0.95), throws.between(-90.0, 450.0));
            let c = strongest(l, h, STRONGEST) * throws.between(0.0, 1.0);
            let first = Lch { l, c, h };
            let (strength, light) = (js::text(strength_of(first)), js::text(brightest(h)));
            let mut lines = vec![format!("first {} {strength} {light}", written(&[first]))];
            for harmony in &HARMONIES {
                let five = arranged(first, harmony);
                lines.push(format!("{} arranged {}", harmony.id, written(&five)));
                lines.push(format!("{} nearest {}", harmony.id, nearest(&five).id));
                let which = throws.place(5);
                let to = Lch {
                    l: 0.0,
                    c: throws.between(0.0, 0.3),
                    h: throws.between(-360.0, 720.0),
                };
                let after = moved(&five, which, to, harmony);
                lines.push(format!("{} moved {which} {}", harmony.id, written(&after)));
                let other = &HARMONIES[throws.place(HARMONIES.len())];
                let stood = standing(&after, which, other);
                lines.push(format!("{} standing {} {}", harmony.id, other.id, written(&stood)));
                lines.push(format!("{} nearest {}", harmony.id, nearest(&after).id));
            }
            // The first two whole, and of the others what stands for them.
            if time < 2 {
                all.append(&mut lines);
            } else {
                all.push(format!("{} lines {}", lines.len(), hash_of(&lines.join("\n"))));
            }
        }
        let gold = include_str!("gold/basey_harmony.txt").trim().replace("\r\n", "\n");
        for (line, wanted) in all.iter().zip(gold.lines()) {
            assert_eq!(line, wanted);
        }
        assert_eq!(all.len(), gold.lines().count());
    }
}
