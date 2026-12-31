//! Little creatures by chance: a body with marks on it, a face, and what else can grow on a creature. The parts are
//! drawn as rows of letters, and of each only the left half is there: the right one is the same in a mirror.

use super::pad::{Ink, Pad, pad_of};
use crate::making::chance::Dice;
use glint_model::num::{nearest_f64, saturating_i64};

/// What a sign by chance is painted in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dyes {
    /// The eyes and the mouth.
    pub line: Ink,
    /// Most of it.
    pub skin: Ink,
    /// What is on the skin.
    pub mark: Ink,
    /// The small things that catch the eye.
    pub spark: Ink,
}

impl Dyes {
    /// The dye that a letter stands for. A dot stands for none.
    fn of(&self, letter: char) -> Option<&Ink> {
        match letter {
            '#' => Some(&self.line),
            's' => Some(&self.skin),
            'm' => Some(&self.mark),
            'p' => Some(&self.spark),
            _ => None,
        }
    }
}

/// The left half of something in rows of letters. What is on their right end is nearest to the middle.
type Part = &'static [&'static str];

const SIDE: i64 = 16;
const HALF: i64 = SIDE / 2;

/// A body: how many cells it goes to the side in each of its rows, and in which of them the eyes and the arms are.
#[derive(Clone, Copy)]
struct Body {
    rows: &'static [i64],
    eyes: i64,
    arms: i64,
}

impl Body {
    /// How far the row with this number goes to the side. Above and below the body there is none.
    fn row(self, number: i64) -> Option<i64> {
        self.rows.get(usize::try_from(number).ok()?).copied()
    }
}

const BODIES: [Body; 10] = [
    Body {
        rows: &[3, 5, 6, 6, 6, 6, 6, 5, 3],
        eyes: 3,
        arms: 5,
    },
    Body {
        rows: &[3, 4, 5, 5, 5, 5, 5, 4, 3],
        eyes: 3,
        arms: 5,
    },
    Body {
        rows: &[2, 4, 5, 5, 5, 5, 5, 5, 5, 5],
        eyes: 3,
        arms: 6,
    },
    Body {
        rows: &[4, 5, 5, 5, 5, 5, 5, 4],
        eyes: 2,
        arms: 5,
    },
    Body {
        rows: &[5, 6, 6, 6, 6, 6, 5],
        eyes: 1,
        arms: 4,
    },
    Body {
        rows: &[2, 3, 4, 4, 5, 6, 6, 6, 5],
        eyes: 3,
        arms: 4,
    },
    Body {
        rows: &[3, 5, 5, 5, 5, 4, 3, 4, 4, 3],
        eyes: 2,
        arms: 7,
    },
    Body {
        rows: &[4, 6, 6, 6, 5, 3, 3, 4, 3],
        eyes: 1,
        arms: 7,
    },
    Body {
        rows: &[1, 2, 4, 5, 6, 6, 6, 6, 5],
        eyes: 3,
        arms: 3,
    },
    Body {
        rows: &[2, 4, 5, 6, 6, 4, 4, 3],
        eyes: 2,
        arms: 6,
    },
];

/// What grows at the sides of a head: ears, round ones, long ones, feelers and horns.
const EARS: [Part; 5] = [
    &["ss.", "sss"],
    &["ss", "sm"],
    &["ss", "sm", "sm", "ss"],
    &["p.", "s.", ".s"],
    &["pp", ".p"],
];

/// What grows on top of a head: nothing, a sprout and a crest.
const CRESTS: [Part; 3] = [&[], &["pp.", "..p", "..p"], &[".p", "pp"]];

/// What is at the sides of a body: short arms, arms that go up, arms that hang down, and wings.
const ARMS: [Part; 4] = [&["s", "s"], &["s.", "ss"], &["ss", "s."], &["p.", "pp", "pp", ".p"]];

/// Eyes of all kinds, the last of them cross.
const EYES: [Part; 5] = [
    &["#", "#"],
    &["##", "##"],
    &["ppp", "p#p", "ppp"],
    &["##"],
    &["#.", ".#"],
];

/// One large eye in the middle.
const ONE_EYE: Part = &[".pp", "pp#", ".p#"];

/// A smile, a small mouth, a straight one, one with teeth, one with the tongue out, and a beak.
const MOUTHS: [Part; 6] = [
    &["#.", ".#"],
    &["#"],
    &["##"],
    &["###", ".p."],
    &["##", ".p"],
    &["pp", ".p"],
];

/// Where feet are below a body that goes `wide` cells to the side: large ones, thin ones, many, and a hem.
const FEET: [fn(i64, i64) -> bool; 4] = [
    |aside, wide| aside >= wide - 2,
    |aside, wide| aside == wide - 1,
    |aside, _| aside % 2 == 0,
    |aside, _| aside % 3 > 0,
];

/// A cell of a body: how far it is from the middle, from the edge at its side, below the eyes and from the last row.
#[derive(Clone, Copy)]
struct Spot {
    aside: i64,
    from_edge: i64,
    below_eyes: i64,
    from_foot: i64,
}

/// What a skin has: nothing, a belly, cheeks, stripes, spots, a cap, trousers, and a rim.
const MARKS: [fn(Spot) -> bool; 8] = [
    |_| false,
    |spot| spot.below_eyes > 1 && spot.from_edge > 1,
    |spot| spot.below_eyes == 2 && spot.from_edge < 2,
    |spot| spot.below_eyes > 1 && spot.below_eyes % 2 == 0 && spot.from_edge < 3,
    |spot| {
        (spot.below_eyes < 0 || spot.below_eyes > 1)
            && spot.aside > 1
            && (spot.aside + 2 * spot.below_eyes + 11) % 5 == 0
    },
    |spot| spot.below_eyes < 0,
    |spot| spot.from_foot < 2,
    |spot| spot.from_edge == 0 || spot.from_foot == 0,
];

/// How many there are of something, as a number that places are reckoned with.
fn count(many: usize) -> i64 {
    i64::try_from(many).unwrap_or(i64::MAX)
}

/// Draws on the left half of a sign. Places are counted from the middle to the side, and from the top of the body.
struct Pencil<'dyes> {
    dyes: &'dyes Dyes,
    top: i64,
    cells: Vec<Option<Ink>>,
}

impl<'dyes> Pencil<'dyes> {
    fn with(dyes: &'dyes Dyes, top: i64) -> Self {
        let cells = vec![None; usize::try_from(SIDE * HALF).unwrap_or_default()];
        Self { dyes, top, cells }
    }

    fn put(&mut self, letter: char, aside: i64, down: i64) {
        let y = self.top + down;
        // The outermost cells are kept for the outline.
        let is_inside = aside < HALF - 1 && y > 0 && y < SIDE - 1;
        let cell = usize::try_from(y * HALF + aside).ok();
        if is_inside
            && letter != '.'
            && let Some(cell) = cell.and_then(|at| self.cells.get_mut(at))
        {
            *cell = self.dyes.of(letter).cloned();
        }
    }

    /// Puts a part down with its right end and its first row at this place.
    fn stamp(&mut self, part: Part, aside: i64, down: i64) {
        for (nth, row) in part.iter().enumerate() {
            for (more, letter) in row.chars().rev().enumerate() {
                self.put(letter, aside + count(more), down + count(nth));
            }
        }
    }

    /// All that has been drawn, with the right half.
    fn pad(&self) -> Pad {
        pad_of(usize::try_from(SIDE).unwrap_or_default(), |x, y| {
            let (x, y) = (saturating_i64(x), saturating_i64(y));
            let aside = if x < HALF { HALF - 1 - x } else { x - HALF };
            let at = usize::try_from(y * HALF + aside).ok()?;
            self.cells.get(at)?.clone()
        })
    }
}

fn draw_skin(pencil: &mut Pencil, chance: &mut Dice, body: Body) {
    let is_marked = chance.one(&MARKS);
    for (down, wide) in body.rows.iter().enumerate() {
        let down = count(down);
        for aside in 0..*wide {
            let spot = Spot {
                aside,
                from_edge: wide - 1 - aside,
                below_eyes: down - body.eyes,
                from_foot: count(body.rows.len()) - 1 - down,
            };
            pencil.put(if is_marked(spot) { 'm' } else { 's' }, aside, down);
        }
    }
}

fn draw_face(pencil: &mut Pencil, chance: &mut Dice, body: Body) {
    let is_one = chance.does(0.15);
    let eyes = if is_one { ONE_EYE } else { chance.one(&EYES) };
    let wide = eyes.first().map_or(0, |row| count(row.chars().count()));
    let row = body.eyes - i64::from(eyes.len() > 2);
    // There is skin all round the eyes, so that they never run into the outline.
    let around = (body.eyes - 1)..(row + count(eyes.len()) + 1);
    let narrowest = around.filter_map(|number| body.row(number)).min();
    let room = narrowest.unwrap_or(i64::MAX) - 1 - wide;
    let least = i64::from(wide <= 2);
    let apart = if is_one {
        0
    } else {
        saturating_i64(chance.whole(nearest_f64(least), nearest_f64(least.max(room.min(3)))))
    };
    pencil.stamp(eyes, apart, row);
    if chance.does(0.85) {
        pencil.stamp(chance.one(&MOUTHS), 0, body.eyes + 3);
    }
}

fn draw_limbs(pencil: &mut Pencil, chance: &mut Dice, body: Body, legs: i64) {
    if chance.does(0.75) {
        let part = chance.one(&ARMS);
        if let Some(aside) = body.row(body.arms) {
            pencil.stamp(part, aside, body.arms - count(part.len() / 2));
        }
    }
    let wide = body.rows.last().copied().unwrap_or(0);
    let is_foot = chance.one(&FEET);
    let letter = chance.one(&['s', 's', 'p']);
    for at in 0..wide * legs {
        let aside = at % wide;
        if is_foot(aside, wide) {
            pencil.put(letter, aside, count(body.rows.len()) + at / wide);
        }
    }
}

/// A creature, without its outline.
pub fn creature(chance: &mut Dice, dyes: &Dyes) -> Pad {
    let body = chance.one(&BODIES);
    let has_ears = chance.does(0.6);
    let crowns: &[Part] = if has_ears { &EARS } else { &CRESTS };
    let crown = chance.one_of(crowns).copied().unwrap_or(&[]);
    let room = SIDE - 2 - count(body.rows.len()) - count(crown.len());
    let legs = room.min(saturating_i64(chance.whole(0.0, 2.0)));
    let mut pencil = Pencil::with(dyes, 1 + count(crown.len()) + (room - legs).div_euclid(2));

    draw_skin(&mut pencil, chance, body);
    // Ears are at the sides of the head, and never so near to each other that the outline fills what is between them.
    let aside = if has_ears {
        (body.row(1).unwrap_or(0).min(5) - 2).max(2)
    } else {
        0
    };
    let below = body.rows.iter().position(|wide| *wide > aside).map_or(-1, count);
    pencil.stamp(crown, aside, below - count(crown.len()));
    draw_limbs(&mut pencil, chance, body, legs);
    draw_face(&mut pencil, chance, body);
    pencil.pad()
}
