//! The drawings of a font in a WOFF2, which writes them in a way of its own: the lines of all glyphs one after another, and
//! each place on them with as few bytes as it needs (W3C WOFF 2.0, 5.1 and 5.2).

use super::bytes::{byte, i16_at, size_at, u16_at};
use super::glyf::{DEEPEST, GOES_ON, HINTS, MOST_KNOTS, Room, composed, length_of};
use super::outline::{Bounds, Knot, Outline, at, steps_of};
use std::ops::Range;

/// The most steps of all glyphs together. Those that come after them have no drawing.
const MOST_IN_FONT: usize = 6_000_000;

/// A glyph as it was read: its drawing, or where its parts are.
#[derive(Debug, Clone)]
enum Glyph {
    Drawn(Outline),
    /// What it says of its size, if it does.
    Composed(Range<usize>, Option<Bounds>),
}

/// The drawings of a font.
#[derive(Debug)]
pub(super) struct Woff2 {
    glyphs: Vec<Option<Glyph>>,
    /// The parts of all glyphs that are made of others.
    parts: Vec<u8>,
}

/// Reads one of the lists that the table is made of, from its beginning on.
struct Reads<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reads<'a> {
    /// The next byte, and 0 once there is none.
    fn byte(&mut self) -> u8 {
        let next = byte(self.bytes, self.at).unwrap_or(0);
        self.at += usize::from(self.at < self.bytes.len());
        next
    }

    /// The next number, which has one byte where it is small.
    fn number(&mut self) -> usize {
        let code = self.byte();
        match code {
            253 => match u16_at(self.bytes, self.at) {
                Some(number) => {
                    self.at += 2;
                    usize::from(number)
                }
                None => 0,
            },
            254 | 255 if self.at >= self.bytes.len() => 0,
            254 => usize::from(self.byte()) + 506,
            255 => usize::from(self.byte()) + 253,
            small => usize::from(small),
        }
    }

    /// The next `length` bytes.
    fn part(&mut self, length: usize) -> Option<&'a [u8]> {
        let part = self.bytes.get(self.at..self.at.checked_add(length)?)?;
        self.at += length;
        Some(part)
    }
}

/// How far the next place is from the one before: to the right, and up. The `flag` says how many bytes that has in
/// `places`, and what is added to them.
fn step_of(flag: u8, places: &mut Reads) -> (i32, i32) {
    let index = i32::from(flag & 0x7f);
    let signed = |size: i32, is_more: bool| if is_more { size } else { -size };
    let mut next = || i32::from(places.byte());
    match index {
        0..10 => (0, signed(((index & 0x0e) << 7) + next(), index & 1 != 0)),
        10..20 => {
            let rest = index - 10;
            (signed(((rest & 0x0e) << 7) + next(), rest & 1 != 0), 0)
        }
        20..84 => {
            let (rest, both) = (index - 20, next());
            let across = 1 + ((rest >> 4) << 4) + (both >> 4);
            let up = 1 + (((rest >> 2) & 3) << 4) + (both & 15);
            (signed(across, rest & 1 != 0), signed(up, rest & 2 != 0))
        }
        84..120 => {
            let rest = index - 84;
            let band = rest >> 2;
            let across = 1 + band / 3 * 256 + next();
            let up = 1 + band % 3 * 256 + next();
            (signed(across, rest & 1 != 0), signed(up, rest & 2 != 0))
        }
        120..124 => {
            let (one, both, other) = (next(), next(), next());
            let across = (one << 4) | (both >> 4);
            let up = ((both & 15) << 8) | other;
            (signed(across, index & 1 != 0), signed(up, index & 2 != 0))
        }
        _ => {
            let across = (next() << 8) | next();
            let up = (next() << 8) | next();
            (signed(across, index & 1 != 0), signed(up, index & 2 != 0))
        }
    }
}

impl Woff2 {
    /// Those in a table `glyf` that is written so.
    #[must_use]
    pub(super) fn read(glyf: &[u8]) -> Self {
        Self::whole(glyf).unwrap_or(Self {
            glyphs: Vec::new(),
            parts: Vec::new(),
        })
    }

    fn whole(glyf: &[u8]) -> Option<Self> {
        let count = usize::from(u16_at(glyf, 4)?);
        // How many bytes each list has: how many lines a glyph has, how many places each of those, what is said of each
        // place, how far it is from the one before, the parts of those made of others, how large they are, and the hints.
        let lengths = (0..7)
            .map(|nth| size_at(glyf, 8 + nth * 4))
            .collect::<Option<Vec<usize>>>()?;
        let mut begins = 36_usize;
        let mut lists = lengths.into_iter().map(|length| {
            let list = glyf.get(begins.min(glyf.len())..begins.saturating_add(length).min(glyf.len()));
            begins = begins.saturating_add(length);
            Reads {
                bytes: list.unwrap_or_default(),
                at: 0,
            }
        });
        let (mut lines, mut counts, mut flags) = (lists.next()?, lists.next()?, lists.next()?);
        let (mut places, mut parts, mut boxes, _) = (lists.next()?, lists.next()?, lists.next()?, lists.next()?);
        drop(lists);
        if begins > glyf.len() + 16 {
            return None;
        }
        // A bit for each glyph says whether its size is there.
        let known = boxes.part(count.div_ceil(32) * 4).unwrap_or_default();
        let (mut glyphs, mut steps) = (Vec::with_capacity(count), 0_usize);
        for glyph in 0..count {
            let Some(own) = lines.part(2).and_then(|own| i16_at(own, 0)) else {
                break;
            };
            let is_known = byte(known, glyph / 8).is_some_and(|bits| bits & (0x80 >> (glyph % 8)) != 0);
            let bounds = is_known.then(|| boxes.part(8)).flatten().map(|own| {
                let side = |nth: usize| i16_at(own, nth * 2).map_or(0.0, f64::from);
                Bounds {
                    left: side(0),
                    low: side(1),
                    right: side(2),
                    high: side(3),
                }
            });
            let glyph = match usize::try_from(own) {
                Ok(0) => None,
                Ok(own) => drawn(own, bounds, &mut counts, &mut flags, &mut places),
                Err(_) if own == -1 => {
                    let range = part_at(&mut parts);
                    if has_hints(parts.bytes.get(range.clone()).unwrap_or_default()) {
                        places.number();
                    }
                    Some(Glyph::Composed(range, bounds))
                }
                Err(_) => None,
            };
            if let Some(Glyph::Drawn(outline)) = &glyph {
                steps += outline.steps.len();
            }
            glyphs.push(glyph.filter(|_| steps <= MOST_IN_FONT));
        }
        Some(Self {
            glyphs,
            parts: parts.bytes.to_vec(),
        })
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
        match self.glyphs.get(glyph)?.as_ref()? {
            Glyph::Drawn(outline) => Some(outline.clone()),
            Glyph::Composed(range, bounds) => {
                let parts = self.parts.get(range.clone())?;
                let steps = composed(parts, room, |part| self.outline_at(part, depth + 1, room));
                let bounds = bounds.unwrap_or_else(|| Bounds::of(&steps));
                (!steps.is_empty()).then_some(Outline { bounds, steps })
            }
        }
    }
}

/// The next glyph that has so many `lines` of its own.
fn drawn(
    lines: usize,
    bounds: Option<Bounds>,
    counts: &mut Reads,
    flags: &mut Reads,
    places: &mut Reads,
) -> Option<Glyph> {
    let each: Vec<usize> = (0..lines).map(|_| counts.number()).collect();
    let all: usize = each.iter().sum();
    if !(1..=MOST_KNOTS).contains(&all) {
        return None;
    }
    let (mut across, mut up) = (0, 0);
    let lines = each.into_iter().map(|count| {
        let knots = (0..count).map(|_| {
            let flag = flags.byte();
            let (by, high) = step_of(flag, places);
            across += by;
            up += high;
            Knot {
                at: at(f64::from(across), f64::from(up)),
                is_on: flag & 0x80 == 0,
            }
        });
        knots.collect()
    });
    let steps = steps_of(&lines.collect::<Vec<Vec<Knot>>>());
    // How many bytes its hints have.
    places.number();
    Some(Glyph::Drawn(Outline {
        bounds: bounds.unwrap_or_else(|| Bounds::of(&steps)),
        steps,
    }))
}

/// Where the parts of the next glyph are that is made of others.
fn part_at(parts: &mut Reads) -> Range<usize> {
    let begins = parts.at;
    while let Some(flags) = u16_at(parts.bytes, parts.at).filter(|_| parts.at + 4 <= parts.bytes.len()) {
        parts.at += length_of(flags);
        if flags & GOES_ON == 0 {
            break;
        }
    }
    begins..parts.at.min(parts.bytes.len())
}

/// Whether one of these parts says that there are hints for the glyph. Then how many is among the places.
fn has_hints(parts: &[u8]) -> bool {
    let mut begins = 0;
    while let Some(flags) = u16_at(parts, begins) {
        if flags & HINTS != 0 {
            return true;
        }
        if flags & GOES_ON == 0 {
            return false;
        }
        begins += length_of(flags);
    }
    false
}
