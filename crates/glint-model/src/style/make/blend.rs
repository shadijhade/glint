//! How the colors of several words become those of one theme: a gold on black, coffee in the rain, a purple forest.
//!
//! Two words don't share a window half and half. The calmer one gives the ground and the livelier one what stands out
//! on it, and a color that was named wins over the color of a thing.

use super::dice::Dice;
use super::oklch::Oklch;
use super::shades::{Ground, Shade};
use super::story::{Day, Tint, Tints, tint, tints};
use crate::num::{nearest_f64, saturating_u16};

/// How far apart in hue two colors are at the least that answer each other, in degrees.
const APART: f64 = 35.;

/// The colors that the `moods` and the `shades` of a text ask for, those first that weigh the most. None where none of
/// them has any.
pub(super) fn blended(moods: &[Tints], shades: &[&Shade], dice: &mut Dice) -> Option<Tints> {
    let (grounds, colors): (Vec<&Shade>, Vec<&Shade>) = shades.iter().partition(|shade| shade.is_neutral);
    let things = together(moods);
    let colored = match (colors.as_slice(), things) {
        ([], things) => things,
        ([one], None) => Some(alone(one, dice)),
        ([one], Some(things)) => Some(dyed(things, one)),
        ([one, other, ..], things) => {
            let pair = paired(one, other, colors.get(2).copied(), dice);
            Some(Tints {
                folder: things.map_or(pair.folder, |things| things.folder),
                ..pair
            })
        }
    };
    if grounds.is_empty() {
        return colored;
    }
    Some(grounded(colored.unwrap_or_else(|| uncolored(&grounds)), &grounds))
}

/// How far `hue` is from the hue of `from`, in degrees.
fn apart(from: Tint, hue: u16) -> f64 {
    from.shade().way_to(nearest_f64(hue)).abs()
}

/// The colors of several things: the one with the liveliest accent has it, on the ground of the first of the others.
fn together(moods: &[Tints]) -> Option<Tints> {
    let loudest = moods.iter().map(|mood| mood.accent.chroma).max()?;
    let loud = moods.iter().find(|mood| mood.accent.chroma == loudest)?;
    let Some(calm) = moods.iter().find(|mood| *mood != loud) else {
        return Some(*loud);
    };
    let answers = apart(loud.accent, calm.accent.hue) >= APART;
    Some(Tints {
        night: calm.night,
        day: calm.day,
        nights: calm.nights,
        days: calm.days,
        second: if answers { calm.accent } else { loud.second },
        ..*loud
    })
}

/// How a color looks as a ground: a breath of it, more of it the more there is.
fn ground_of(shade: &Shade) -> Ground {
    let of = |share: f64, least: u16, most: u16| {
        let chroma = saturating_u16((nearest_f64(shade.tint.chroma) * share).round());
        tint(shade.tint.hue, chroma.clamp(least, most))
    };
    shade.ground.unwrap_or_else(|| Ground {
        night: of(0.28, 14, 56),
        day: of(0.17, 10, 34),
        nights: &[],
        days: &[],
    })
}

/// Whether `color` is so light where it is itself that it can be a whole window by day and no ink, as a yellow is.
fn is_bright(color: Tint) -> bool {
    (68..=135).contains(&color.hue) && color.chroma >= 150
}

/// Whether `color` is itself where it is deep: a dark blue is a blue, and a dark orange is a brown.
fn is_deep(color: Tint) -> bool {
    matches!(color.hue, 10..=34 | 140..=325) && color.chroma >= 110
}

/// The days on which a window of `color` is seen from across the room. None of its own, where there are none.
fn days_of(color: Tint) -> &'static [Day] {
    if is_bright(color) {
        &[Day::Bold, Day::Tinted, Day::Paper]
    } else if is_deep(color) {
        &[Day::Turned, Day::Tinted, Day::Paper]
    } else {
        &[]
    }
}

/// `colors` with `over` for what is selected and `ink` for words by day, where `over` is too bright to read.
fn inked(colors: Tints, over: Tint, ink: Tint) -> Tints {
    if !is_bright(over) {
        return colors;
    }
    Tints {
        noon: Some(ink),
        marker: Some(over),
        ..colors
    }
}

/// The colors where one was named and nothing else: it carries the theme and tints the ground, and another answers.
fn alone(shade: &Shade, dice: &mut Dice) -> Tints {
    /// How far round the wheel what answers it is, the likeliest first.
    const WAYS: [f64; 6] = [38., -38., 150., 180., -65., 65.];
    let (own, ground) = (shade.tint, ground_of(shade));
    let way = dice.early(&WAYS).copied().unwrap_or(38.);
    let turned = Oklch {
        hue: own.shade().hue + way,
        ..own.shade()
    };
    let second = Tint::of(Oklch {
        chroma: (turned.chroma * 0.85).clamp(0.06, 0.15),
        ..turned
    });
    let folder = if dice.chance(60) {
        Tint {
            chroma: (own.chroma * 2 / 3).max(50),
            ..own
        }
    } else {
        second
    };
    let colors = tints(ground.night, ground.day, own, second, folder)
        .window(own)
        .on(ground.nights, days_of(own));
    // Black letters on a yellow window.
    inked(colors, own, tint(own.hue, 12))
}

/// The colors of `things` dyed in a color that was named: it is their accent and in their ground, and what was their
/// accent answers it.
fn dyed(things: Tints, shade: &Shade) -> Tints {
    let own = shade.tint;
    let toned = |ground: Tint, least: u16| tint(own.hue, ground.chroma.max(least));
    let (night, day) = shade.ground.map_or_else(
        || (toned(things.night, 24), toned(things.day, 16)),
        |ground| (ground.night, ground.day),
    );
    let second = if apart(own, things.accent.hue) >= APART {
        things.accent
    } else {
        things.second
    };
    let days = if is_bright(own) { days_of(own) } else { things.days };
    Tints {
        night,
        day,
        accent: own,
        second,
        noon: None,
        bold: Some(own),
        marker: None,
        days,
        flows: false,
        ..things
    }
}

/// The colors of two that were named, and of a `third` for the folders: the cooler of the two is the ground, as the eye
/// takes it for what is further away.
fn paired(one: &Shade, other: &Shade, third: Option<&Shade>, dice: &mut Dice) -> Tints {
    /// The hue that looks the furthest away.
    const FAR: u16 = 255;
    let has_ground = |shade: &Shade| shade.ground.is_some();
    let is_further = apart(one.tint, FAR) <= apart(other.tint, FAR);
    let is_ground = has_ground(one) && !has_ground(other) || has_ground(one) == has_ground(other) && is_further;
    let (under, over) = if is_ground { (one, other) } else { (other, one) };
    let ground = ground_of(under);
    let folder = third.map_or_else(
        || if dice.chance(50) { over.tint } else { under.tint },
        |third| third.tint,
    );
    let folder = Tint {
        chroma: folder.chroma.clamp(50, 150),
        ..folder
    };
    let window = if is_bright(over.tint) { over.tint } else { under.tint };
    let colors = tints(ground.night, ground.day, over.tint, under.tint, folder)
        .window(window)
        .on(ground.nights, days_of(window));
    let ink = if is_bright(under.tint) {
        tint(under.tint.hue, 12)
    } else {
        under.tint
    };
    inked(colors, over.tint, ink)
}

/// The colors of what has none: ink on `grounds`, and a brown one where those are cream.
fn uncolored(grounds: &[&Shade]) -> Tints {
    let hue = grounds.first().map_or(250, |ground| ground.tint.hue);
    let is_cream = grounds.iter().any(|ground| ground.tint.chroma > 20);
    let ground = tint(hue, 6);
    if is_cream {
        tints(ground, ground, tint(48, 85), tint(110, 60), tint(66, 80)).vivid(75)
    } else {
        tints(ground, ground, tint(hue, 8), tint(hue, 30), tint(hue, 14)).vivid(55)
    }
}

/// `colors` on the `grounds` that were named: the darkest for the night and the lightest for the day.
fn grounded(colors: Tints, grounds: &[&Shade]) -> Tints {
    /// The colors of a sign that warns: a yellow window, white sheets and black letters.
    const WARNING: &[Day] = &[Day::Bold, Day::White];
    let darkest = grounds.iter().max_by_key(|shade| shade.dark);
    let lightest = grounds.iter().min_by_key(|shade| shade.dark);
    let (Some(darkest), Some(lightest)) = (darkest, lightest) else {
        return colors;
    };
    // What is nearly gray takes a little of the accent, or it looks like dirt beside it.
    let own = |shade: &Shade| {
        let tint = shade.tint;
        if tint.chroma > 20 {
            tint
        } else {
            Tint {
                hue: colors.accent.hue,
                ..tint
            }
        }
    };
    let (night, day) = (own(darkest), own(lightest));
    let (nights, days) = (ground_of(darkest).nights, ground_of(lightest).days);
    let is_warning = darkest.dark > 0 && is_bright(colors.accent);
    let base = Tints {
        night,
        day,
        nights,
        days,
        ..colors
    };
    if is_warning {
        Tints {
            noon: Some(tint(colors.accent.hue, 12)),
            marker: Some(colors.accent),
            bold: Some(colors.accent),
            days: WARNING,
            ..base
        }
    } else {
        Tints {
            // A window that is dark by day is as black as was said.
            bold: Some(night),
            ..base
        }
    }
}
