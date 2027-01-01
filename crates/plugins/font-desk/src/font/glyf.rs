//! The drawings of a TrueType font: its tables `glyf` and `loca`.

use super::bytes::{Part, byte, i16_at, u16_at, u32_at};
use super::outline::{Bounds, Knot, Outline, Put, Step, at, steps_of};
use std::cell::Cell;
use std::ops::Range;

/// How deep a glyph can be made of others that are made of others. In a broken font it would go on for ever.
pub(super) const DEEPEST: usize = 8;

/// The most parts of a glyph, and the most places on its lines.
const MOST_PARTS: usize = 128;
pub(super) const MOST_KNOTS: usize = 20_000;

/// The most parts of a glyph with all of their own, and the most steps in them. A glyph can be made of others, those of
/// others again, and so on: a few broken bytes would stand for millions of lines. Of a million glyphs in real fonts none had
/// more than 2,100 steps.
const MOST_IN_ALL: usize = 1_024;
pub(super) const MOST_STEPS: usize = 40_000;

/// What a glyph that is made of others can still have.
pub(super) struct Room {
    parts: Cell<usize>,
    steps: Cell<usize>,
}

impl Room {
    /// That of one which has nothing yet.
    pub(super) const fn new() -> Self {
        Self {
            parts: Cell::new(MOST_IN_ALL),
            steps: Cell::new(MOST_STEPS),
        }
    }

    /// Takes a part with so many `steps`, if there is room for it. There is none for any other after one that was too much.
    fn takes(&self, steps: usize) -> bool {
        let left = self.steps.get().checked_sub(steps);
        let parts = self.parts.get().checked_sub(1).filter(|_| left.is_some());
        self.parts.set(parts.unwrap_or(0));
        self.steps.set(left.unwrap_or(0));
        parts.is_some()
    }

    fn is_full(&self) -> bool {
        self.parts.get() == 0
    }
}

/// The drawings of a font.
#[derive(Debug)]
pub(super) struct Glyf {
    drawings: Part,
    places: Part,
    /// Whether `places` has four bytes for each glyph, and not two.
    is_long: bool,
    count: usize,
}

impl Glyf {
    /// Those in these tables, of a font with so many glyphs.
    #[must_use]
    pub(super) fn new(drawings: Part, places: Part, is_long: bool, count: usize) -> Self {
        Self {
            drawings,
            places,
            is_long,
            count,
        }
    }

    /// Where the drawing of a `glyph` is.
    fn range(&self, glyph: usize) -> Option<Range<usize>> {
        if glyph >= self.count {
            return None;
        }
        let place = |nth: usize| {
            if self.is_long {
                usize::try_from(u32_at(&self.places, nth * 4)?).ok()
            } else {
                Some(usize::from(u16_at(&self.places, nth * 2)?) * 2)
            }
        };
        Some(place(glyph)?..place(glyph + 1)?)
    }

    /// The drawing of a `glyph`, and `None` where there is none.
    #[must_use]
    pub(super) fn outline(&self, glyph: usize) -> Option<Outline> {
        self.outline_at(glyph, 0, &Room::new())
    }

    fn outline_at(&self, glyph: usize, depth: usize, room: &Room) -> Option<Outline> {
        if depth > DEEPEST {
            return None;
        }
        let bytes = self
            .drawings
            .get(self.range(glyph)?)
            .filter(|bytes| bytes.len() >= 10)?;
        let lines = i16_at(bytes, 0)?;
        let side = |nth: usize| i16_at(bytes, nth * 2).map(f64::from);
        let bounds = Bounds {
            left: side(1)?,
            low: side(2)?,
            right: side(3)?,
            high: side(4)?,
        };
        let inside = bytes.get(10..)?;
        let steps = if let Ok(lines) = usize::try_from(lines) {
            simple(inside, lines)?
        } else {
            let steps = composed(inside, room, |part| self.outline_at(part, depth + 1, room));
            Some(steps).filter(|steps| !steps.is_empty())?
        };
        Some(Outline { bounds, steps })
    }
}

/// The steps of a glyph that has so many `lines` of its own.
fn simple(bytes: &[u8], lines: usize) -> Option<Vec<Step>> {
    /// What a byte says of a place: whether the line goes through it, whether it is so far to the right or up in one byte,
    /// whether the same goes for the next ones, and whether that number is above 0, or the same as before without a byte.
    const ON: u8 = 1;
    const SHORT: [u8; 2] = [2, 4];
    const AGAIN: u8 = 8;
    const SAME: [u8; 2] = [16, 32];

    if lines == 0 {
        return Some(Vec::new());
    }
    let ends = (0..lines).map(|line| u16_at(bytes, line * 2).map(usize::from));
    let ends = ends.collect::<Option<Vec<usize>>>()?;
    let count = ends.last()? + 1;
    if count > MOST_KNOTS {
        return None;
    }
    let hints = usize::from(u16_at(bytes, lines * 2)?);
    let mut at_byte = lines * 2 + 2 + hints;
    if at_byte > bytes.len() {
        return None;
    }
    let mut flags: Vec<u8> = Vec::with_capacity(count);
    while flags.len() < count {
        let flag = byte(bytes, at_byte)?;
        at_byte += 1;
        flags.push(flag);
        if flag & AGAIN != 0
            && let Some(times) = byte(bytes, at_byte)
        {
            at_byte += 1;
            let more = usize::from(times).min(count - flags.len());
            flags.extend(std::iter::repeat_n(flag, more));
        }
    }
    // First how far to the right each place is from the one before, and then how far up.
    let mut along = |axis: usize| {
        let mut sum = 0_i32;
        let places = flags.iter().map(|flag| {
            let is_same = flag & SAME[axis] != 0;
            if flag & SHORT[axis] != 0 {
                let by = i32::from(byte(bytes, at_byte)?);
                at_byte += 1;
                sum += if is_same { by } else { -by };
            } else if !is_same {
                sum += i32::from(i16_at(bytes, at_byte)?);
                at_byte += 2;
            }
            Some(f64::from(sum))
        });
        places.collect::<Option<Vec<f64>>>()
    };
    let (across, up) = (along(0)?, along(1)?);
    let knots = flags.iter().zip(across).zip(up).map(|((flag, x), y)| Knot {
        at: at(x, y),
        is_on: flag & ON != 0,
    });
    let knots: Vec<Knot> = knots.collect();
    let mut begins = 0;
    let lines = ends.into_iter().map(|end| {
        let line = knots.get(begins..(end + 1).min(knots.len())).unwrap_or_default();
        // In a broken font it can be before the one of the last line. Each place is on one line only.
        begins = begins.max(end + 1);
        line.to_vec()
    });
    Some(steps_of(&lines.collect::<Vec<_>>()))
}

/// What a part of a composed glyph says of itself.
mod part {
    pub(in super::super) const WORDS: u16 = 0x0001;
    pub(super) const MOVES: u16 = 0x0002;
    pub(in super::super) const SCALE: u16 = 0x0008;
    pub(in super::super) const GOES_ON: u16 = 0x0020;
    pub(in super::super) const TWO_SCALES: u16 = 0x0040;
    pub(in super::super) const TURN: u16 = 0x0080;
    pub(in super::super) const HINTS: u16 = 0x0100;
}
pub(super) use part::{GOES_ON, HINTS, SCALE, TURN, TWO_SCALES, WORDS};

/// How many bytes a part has that says this of itself.
pub(super) const fn length_of(flags: u16) -> usize {
    let moves = if flags & WORDS != 0 { 4 } else { 2 };
    let turns = if flags & SCALE != 0 {
        2
    } else if flags & TWO_SCALES != 0 {
        4
    } else if flags & TURN != 0 {
        8
    } else {
        0
    };
    4 + moves + turns
}

/// The steps of a glyph that is made of others, as WOFF2 writes one too, as far as there is `room` for them. `outline` gives
/// the drawing of each.
pub(super) fn composed(bytes: &[u8], room: &Room, mut outline: impl FnMut(usize) -> Option<Outline>) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut begins = 0;
    for _ in 0..MOST_PARTS {
        let (Some(flags), Some(glyph)) = (u16_at(bytes, begins), u16_at(bytes, begins + 2)) else {
            break;
        };
        if room.is_full() {
            break;
        }
        let length = length_of(flags);
        let Some(part) = bytes.get(begins..begins + length) else {
            break;
        };
        begins += length;
        let (one, other) = if flags & WORDS != 0 {
            (i16_at(part, 4).map(f64::from), i16_at(part, 6).map(f64::from))
        } else {
            let small = |at: usize| byte(part, at).map(|byte| f64::from(i8::from_ne_bytes([byte])));
            (small(4), small(5))
        };
        let moves = if flags & part::MOVES != 0 {
            at(one.unwrap_or(0.0), other.unwrap_or(0.0))
        } else {
            at(0.0, 0.0)
        };
        let turns = if flags & WORDS != 0 { 8 } else { 6 };
        let scale = |nth: usize| i16_at(part, turns + nth * 2).map_or(0.0, |scale| f64::from(scale) / 16_384.0);
        let turn = if flags & SCALE != 0 {
            [scale(0), 0.0, 0.0, scale(0)]
        } else if flags & TWO_SCALES != 0 {
            [scale(0), 0.0, 0.0, scale(1)]
        } else if flags & TURN != 0 {
            [scale(0), scale(1), scale(2), scale(3)]
        } else {
            [1.0, 0.0, 0.0, 1.0]
        };
        let put = Put { turn, by: moves };
        let drawn = outline(usize::from(glyph)).unwrap_or_default();
        if !room.takes(drawn.steps.len()) {
            break;
        }
        steps.extend(drawn.steps.into_iter().map(|step| put.step(step)));
        if flags & GOES_ON == 0 {
            break;
        }
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A font whose glyphs are each made of a hundred times the next one, and the last one of a line with so many places.
    fn of_each_other(deep: u16, places: u16) -> Glyf {
        let two = |numbers: &[u16]| {
            numbers
                .iter()
                .flat_map(|number| number.to_be_bytes())
                .collect::<Vec<u8>>()
        };
        let (mut drawings, mut begins) = (Vec::new(), vec![0]);
        for next in 1..=deep {
            drawings.extend(two(&[0xffff, 0, 0, 100, 100]));
            for nth in 0..100 {
                drawings.extend(two(&[if nth < 99 { GOES_ON | WORDS } else { WORDS }, next, 0, 0]));
            }
            begins.push(drawings.len());
        }
        drawings.extend(two(&[1, 0, 0, 100, 100, places - 1, 0]));
        drawings.extend(vec![1; usize::from(places)]);
        drawings.extend(two(&vec![1; usize::from(places) * 2]));
        begins.push(drawings.len());
        let begins = begins
            .iter()
            .flat_map(|at| u32::try_from(*at).unwrap_or(0).to_be_bytes());
        let begins: Vec<u8> = begins.collect();
        Glyf::new(drawings.into(), begins.into(), true, usize::from(deep) + 1)
    }

    #[test]
    fn each_place_of_a_broken_glyph_is_on_one_line_only() {
        // Ten lines, of which every other one says that it ends where the first has.
        let ends = (0..10_u16)
            .map(|line| if line % 2 == 0 { 99 } else { 3 })
            .chain([99, 0]);
        let mut glyph: Vec<u8> = ends.flat_map(u16::to_be_bytes).collect();
        glyph.extend(vec![1; 100]);
        glyph.extend(1_u16.to_be_bytes().repeat(200));
        let steps = simple(&glyph, 11).expect("a drawing");
        assert_eq!(steps.iter().filter(|step| matches!(step, Step::Move(_))).count(), 1);
        assert!(steps.len() <= 102, "{}", steps.len());
    }

    #[test]
    fn a_glyph_that_is_made_of_others_over_and_over_stays_small() {
        let steps = |deep, places| {
            of_each_other(deep, places)
                .outline(0)
                .map(|outline| outline.steps.len())
        };
        // Each of a hundred squares has a beginning, three lines and an end.
        assert_eq!(steps(1, 4), Some(500));
        assert!(
            steps(2, 4).is_some_and(|count| count <= 5 * MOST_IN_ALL),
            "{:?}",
            steps(2, 4)
        );
        // Without a limit these would be a hundred to the seventh of them, and nine thousand times a million.
        for (deep, places) in [(7, 4), (3, 9_000)] {
            let count = steps(deep, places);
            assert!(count.is_none_or(|count| count <= MOST_STEPS), "{deep} deep: {count:?}");
        }
    }
}
