//! Signs that chance draws: a creature or an ornament.

use super::creature::{Dyes, creature};
use super::ornament::ornament;
use super::pad::{Pad, ink_at, outlined, pad_of};
use crate::making::chance::{Dice, dice};

/// What the eyes and the mouth are painted in until it is known how they can be seen.
const FACE: &str = "face";

/// A little creature or an ornament by chance, with 16 cells to a side and the same on the left as on the right. The
/// first of `inks` is for its outline and its eyes, and chance deals out the others.
#[must_use]
pub fn chance_sign<Dye: AsRef<str>>(seed: f64, inks: &[Dye]) -> Pad {
    let mut chance = dice(seed);
    let line = inks.first().map_or("@text", AsRef::as_ref);
    let others: Vec<&str> = inks.iter().skip(1).map(AsRef::as_ref).collect();
    let mixed = chance.mixed(&others);
    let skin = mixed.first().copied().unwrap_or(line);
    let mark = mixed.get(1).copied().unwrap_or(skin);
    let spark = mixed.get(2).copied().unwrap_or(mark);
    // An ornament lives by its rings, so it needs two inks besides the outline.
    let draw: fn(&mut Dice, &Dyes) -> Pad = if others.len() > 1 && chance.does(0.3) {
        ornament
    } else {
        creature
    };
    let dyes = Dyes {
        line: FACE.to_owned(),
        skin: skin.to_owned(),
        mark: mark.to_owned(),
        spark: spark.to_owned(),
    };
    let sign = outlined(&draw(&mut chance, &dyes), line);
    // On a skin that is like the outline, the eyes and the mouth are holes.
    let face = (skin != line).then(|| line.to_owned());
    pad_of(sign.size, |x, y| {
        let ink = ink_at(&sign, x, y)?;
        if ink == FACE { face.clone() } else { Some(ink.clone()) }
    })
}
