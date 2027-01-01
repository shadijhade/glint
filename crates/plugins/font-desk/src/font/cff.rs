//! The drawings of an OpenType font that has them as `PostScript` does: its table `CFF `, in which each glyph is a small
//! program that draws it (Adobe's Type 2 charstrings).

use super::bytes::{Part, byte, i16_at, i32_at, u16_at};
use super::glyf::MOST_STEPS;
use super::outline::{Bounds, Outline, Step, at};
use std::collections::BTreeMap;
use std::ops::Range;

/// How deep the programs can call each other, and how many steps a glyph takes at the most. A broken one would go on for
/// ever.
const DEEPEST: usize = 16;
const MOST_DONE: usize = 20_000;

/// The keys of the lists of values that say where the other parts of the table are.
const GLYPHS: u16 = 17;
const PRIVATE: u16 = 18;
const PROGRAMS: u16 = 19;
const FONTS: u16 = 0x0c24;
const WHICH_FONT: u16 = 0x0c25;

/// The places of several things that stand one after another.
type Places = Vec<Range<usize>>;

/// The drawings of a font.
#[derive(Debug)]
pub(super) struct Cff {
    bytes: Part,
    /// The program of each glyph.
    glyphs: Places,
    /// The programs that all of them can call, and those that only the glyphs of one of its fonts can: a large one for
    /// Chinese is made of several.
    shared: Places,
    own: Vec<Places>,
    which: Which,
}

/// Which of its fonts a glyph is of.
#[derive(Debug)]
enum Which {
    /// There is only one.
    First,
    /// A byte for each glyph, from this place on.
    Each(usize),
    /// The glyphs from these numbers on, each with the number of the font.
    From(Vec<(usize, usize)>),
}

/// The things in the list that begins `at` this place, and where it ends.
fn listed(bytes: &[u8], at: usize) -> (Places, usize) {
    let nothing = (Vec::new(), bytes.len());
    let Some(count) = u16_at(bytes, at).map(usize::from) else {
        return nothing;
    };
    if count == 0 {
        return (Vec::new(), at + 2);
    }
    let Some(size @ 1..=4) = byte(bytes, at + 2).map(usize::from) else {
        return nothing;
    };
    // The places count from the byte before the first thing on.
    let first = at + 3 + (count + 1) * size - 1;
    if first > bytes.len() {
        return nothing;
    }
    let place = |nth: usize| {
        let digits = bytes.get(at + 3 + nth * size..).unwrap_or_default().iter().take(size);
        first + digits.fold(0, |number, digit| (number << 8) | usize::from(*digit))
    };
    let things = (0..count).map(|nth| {
        let (from, to) = (place(nth), place(nth + 1));
        if from <= to && to <= bytes.len() {
            from..to
        } else {
            0..0
        }
    });
    (things.collect(), place(count).min(bytes.len()))
}

/// The values in `bytes`, by their keys.
fn values(bytes: &[u8]) -> BTreeMap<u16, Vec<f64>> {
    let mut values = BTreeMap::new();
    let mut held = Vec::new();
    let mut at = 0;
    while let Some(first) = byte(bytes, at) {
        at += 1;
        match first {
            0..=21 => {
                let mut key = u16::from(first);
                if first == 12
                    && let Some(second) = byte(bytes, at)
                {
                    key = 0x0c00 | u16::from(second);
                    at += 1;
                }
                values.insert(key, std::mem::take(&mut held));
            }
            29 => {
                if let Some(number) = i32_at(bytes, at) {
                    held.push(f64::from(number));
                    at += 4;
                }
            }
            30 => held.push(written_number(bytes, &mut at)),
            _ => held.extend(small_number(first, bytes, &mut at)),
        }
    }
    values
}

/// The number that begins with the byte `first`, if one does: the same in the values and in the programs.
fn small_number(first: u8, bytes: &[u8], at: &mut usize) -> Option<f64> {
    let kind = i32::from(first);
    match first {
        28 => {
            let number = i16_at(bytes, *at)?;
            *at += 2;
            Some(f64::from(number))
        }
        32..=246 => Some(f64::from(kind - 139)),
        247..=254 => {
            let next = i32::from(byte(bytes, *at)?);
            *at += 1;
            Some(f64::from(if first < 251 {
                (kind - 247) * 256 + next + 108
            } else {
                -(kind - 251) * 256 - next - 108
            }))
        }
        _ => None,
    }
}

/// The number that is written sign by sign, two in each byte: "-1.5E-3".
fn written_number(bytes: &[u8], at: &mut usize) -> f64 {
    const SIGNS: [&str; 15] = [
        "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", ".", "E", "E-", "", "-",
    ];
    let mut text = String::new();
    while let Some(both) = byte(bytes, *at) {
        *at += 1;
        for sign in [both >> 4, both & 15] {
            match SIGNS.get(usize::from(sign)) {
                Some(sign) => text.push_str(sign),
                None => return text.parse().unwrap_or(0.0),
            }
        }
    }
    text.parse().unwrap_or(0.0)
}

/// A value that says where something is. `None` for one that leads nowhere.
fn place_in(values: &BTreeMap<u16, Vec<f64>>, key: u16, nth: usize) -> Option<usize> {
    let place = *values.get(&key)?.get(nth)?;
    (place >= 1.0).then(|| glint_num::saturating_usize(place))
}

impl Cff {
    /// The drawings in this table, and `None` when it isn't one that is known here.
    #[must_use]
    pub(super) fn read(bytes: Part) -> Option<Self> {
        let head = usize::from(byte(&bytes, 2).filter(|_| bytes.first() == Some(&1))?);
        if head < 4 || head >= bytes.len() {
            return None;
        }
        // Their names, what goes for all of it, its texts, and the programs that all glyphs can call.
        let (_, next) = listed(&bytes, head);
        let (all, next) = listed(&bytes, next);
        let (_, next) = listed(&bytes, next);
        let (shared, _) = listed(&bytes, next);
        let all = values(bytes.get(all.first()?.clone())?);
        let (glyphs, _) = listed(&bytes, place_in(&all, GLYPHS, 0).filter(|at| *at < bytes.len())?);

        let fonts = place_in(&all, FONTS, 0).filter(|at| *at < bytes.len());
        let (own, which) = match fonts.zip(place_in(&all, WHICH_FONT, 0)) {
            Some((fonts, which)) => {
                let (fonts, _) = listed(&bytes, fonts);
                let own = fonts.into_iter().map(|font| {
                    let values = values(bytes.get(font).unwrap_or_default());
                    own_programs(&bytes, &values)
                });
                (own.collect(), which_in(&bytes, which))
            }
            None => (vec![own_programs(&bytes, &all)], Which::First),
        };
        Some(Self {
            bytes,
            glyphs,
            shared,
            own,
            which,
        })
    }

    /// The drawing of a `glyph`, and `None` where there is none.
    #[must_use]
    pub(super) fn outline(&self, glyph: usize) -> Option<Outline> {
        let program = self.glyphs.get(glyph)?.clone();
        let font = match &self.which {
            Which::First => 0,
            Which::Each(at) => byte(&self.bytes, at + glyph).map_or(0, usize::from),
            Which::From(fonts) => {
                let after = fonts.partition_point(|(first, _)| *first <= glyph);
                let font = after.checked_sub(1).and_then(|nth| fonts.get(nth));
                font.map_or(0, |(_, font)| *font)
            }
        };
        let mut pen = Pen {
            bytes: &self.bytes,
            shared: &self.shared,
            own: self.own.get(font).map(Vec::as_slice).unwrap_or_default(),
            steps: Vec::new(),
            held: Vec::new(),
            x: 0.0,
            y: 0.0,
            is_open: false,
            has_width: false,
            stems: 0,
            count: 0,
        };
        pen.runs(program, 0);
        pen.close();
        let steps = pen.steps;
        (!steps.is_empty()).then(|| Outline {
            bounds: Bounds::of(&steps),
            steps,
        })
    }
}

/// The programs that only the glyphs of one font can call, which has these `values`.
fn own_programs(bytes: &[u8], all: &BTreeMap<u16, Vec<f64>>) -> Places {
    let (Some(size), Some(at)) = (place_in(all, PRIVATE, 0), place_in(all, PRIVATE, 1)) else {
        return Vec::new();
    };
    let own = at.checked_add(size).and_then(|end| bytes.get(at..end)).map(values);
    let programs = own
        .and_then(|own| place_in(&own, PROGRAMS, 0))
        .and_then(|from| at.checked_add(from));
    let programs = programs.filter(|at| *at < bytes.len());
    programs.map(|at| listed(bytes, at).0).unwrap_or_default()
}

fn which_in(bytes: &[u8], at: usize) -> Which {
    match byte(bytes, at) {
        Some(0) => Which::Each(at + 1),
        Some(3) => {
            let count = u16_at(bytes, at + 1).map_or(0, usize::from);
            let fonts = (0..count).map_while(|nth| {
                let at = at + 3 + nth * 3;
                Some((usize::from(u16_at(bytes, at)?), usize::from(byte(bytes, at + 2)?)))
            });
            Which::From(fonts.collect())
        }
        _ => Which::First,
    }
}

/// What is added to the number of a program that is called. Small numbers are short that way.
const fn bias(count: usize) -> f64 {
    if count < 1_240 {
        107.0
    } else if count < 33_900 {
        1_131.0
    } else {
        32_768.0
    }
}

/// Draws a glyph as its program says.
struct Pen<'a> {
    bytes: &'a [u8],
    shared: &'a [Range<usize>],
    own: &'a [Range<usize>],
    steps: Vec<Step>,
    /// The numbers that the program has said, which the next thing that it does is for.
    held: Vec<f64>,
    x: f64,
    y: f64,
    is_open: bool,
    /// Whether the glyph's width is known. It can stand before the first numbers.
    has_width: bool,
    stems: usize,
    count: usize,
}

impl Pen<'_> {
    fn close(&mut self) {
        if std::mem::take(&mut self.is_open) {
            self.steps.push(Step::Close);
        }
    }

    fn moves(&mut self, across: f64, up: f64) {
        self.close();
        self.x += across;
        self.y += up;
        self.steps.push(Step::Move(at(self.x, self.y)));
        self.is_open = true;
    }

    fn line(&mut self, across: f64, up: f64) {
        self.x += across;
        self.y += up;
        self.steps.push(Step::Line(at(self.x, self.y)));
    }

    /// A curve, each of whose places is so far from the one before.
    fn curve(&mut self, [x1, y1, x2, y2, x3, y3]: [f64; 6]) {
        let one = at(self.x + x1, self.y + y1);
        let other = at(one.x + x2, one.y + y2);
        (self.x, self.y) = (other.x + x3, other.y + y3);
        self.steps.push(Step::Cubic(one, other, at(self.x, self.y)));
    }

    /// Takes the width away from before the numbers, if it is there: then there are more than what comes needs.
    fn takes_width(&mut self, has_more: bool) {
        if !std::mem::replace(&mut self.has_width, true) && has_more && !self.held.is_empty() {
            self.held.remove(0);
        }
    }

    /// Takes the next numbers, as many as `COUNT`, if there are so many.
    fn takes<const COUNT: usize>(&mut self) -> Option<[f64; COUNT]> {
        let numbers = self.held.first_chunk::<COUNT>().copied()?;
        self.held.drain(..COUNT);
        Some(numbers)
    }

    /// Takes the last one, which nothing else has needed.
    fn takes_last(&mut self) -> f64 {
        if let [last] = self.held[..] {
            self.held.clear();
            last
        } else {
            0.0
        }
    }

    /// Runs the program at this place. Whether the glyph is done with it.
    fn runs(&mut self, program: Range<usize>, depth: usize) -> bool {
        if depth > DEEPEST {
            return false;
        }
        let code = self.bytes.get(program).unwrap_or_default();
        let mut at = 0;
        while let Some(what) = byte(code, at).filter(|_| self.count < MOST_DONE && self.steps.len() < MOST_STEPS) {
            self.count += 1;
            at += 1;
            if let Some(number) = small_number(what, code, &mut at) {
                self.held.push(number);
                continue;
            }
            match what {
                255 => {
                    if let Some(number) = i32_at(code, at) {
                        self.held.push(f64::from(number) / 65_536.0);
                        at += 4;
                    }
                }
                // What is to be kept apart or at an edge when it is small. Nothing of it is drawn.
                1 | 3 | 18 | 19 | 20 | 23 => {
                    self.takes_width(self.held.len() % 2 == 1);
                    self.stems += self.held.len() / 2;
                    self.held.clear();
                    if matches!(what, 19 | 20) {
                        at += self.stems.div_ceil(8);
                    }
                }
                10 | 29 => {
                    let programs = if what == 10 { self.own } else { self.shared };
                    let number = self.held.pop().unwrap_or(0.0).trunc() + bias(programs.len());
                    let called = (number >= 0.0).then(|| programs.get(glint_num::saturating_usize(number)));
                    if let Some(called) = called.flatten()
                        && self.runs(called.clone(), depth + 1)
                    {
                        return true;
                    }
                }
                11 => return false,
                14 => {
                    self.close();
                    return true;
                }
                12 => {
                    if let Some(second) = byte(code, at) {
                        at += 1;
                        self.flexes(second);
                    }
                }
                _ => self.draws(what),
            }
        }
        false
    }

    /// Draws lines or curves with the numbers that are held.
    fn draws(&mut self, what: u8) {
        match what {
            4 | 21 | 22 => {
                let needs = if what == 21 { 2 } else { 1 };
                self.takes_width(self.held.len() > needs);
                let number = |nth: usize| self.held.get(nth).copied().unwrap_or(0.0);
                let (across, up) = match what {
                    4 => (0.0, number(0)),
                    22 => (number(0), 0.0),
                    _ => (number(0), number(1)),
                };
                self.moves(across, up);
            }
            5 => self.lines(),
            6 | 7 => {
                let mut is_across = what == 6;
                for by in std::mem::take(&mut self.held) {
                    if is_across {
                        self.line(by, 0.0);
                    } else {
                        self.line(0.0, by);
                    }
                    is_across = !is_across;
                }
            }
            8 => self.curves(6),
            24 => {
                self.curves(8);
                if let Some([across, up]) = self.takes() {
                    self.line(across, up);
                }
            }
            25 => {
                while self.held.len() >= 8
                    && let Some([across, up]) = self.takes()
                {
                    self.line(across, up);
                }
                self.curves(6);
            }
            26 | 27 => {
                // Each begins and ends upright, or level.
                let mut first = if self.held.len() % 4 == 1 {
                    self.held.remove(0)
                } else {
                    0.0
                };
                while let Some([one, x2, y2, other]) = self.takes() {
                    self.curve(if what == 26 {
                        [first, one, x2, y2, 0.0, other]
                    } else {
                        [one, first, x2, y2, other, 0.0]
                    });
                    first = 0.0;
                }
            }
            30 | 31 => {
                let mut is_up = what == 30;
                while let Some([first, x2, y2, last]) = self.takes() {
                    let rest = self.takes_last();
                    self.curve(if is_up {
                        [0.0, first, x2, y2, last, rest]
                    } else {
                        [first, 0.0, x2, y2, rest, last]
                    });
                    is_up = !is_up;
                }
            }
            // Nothing that is known here: the numbers were for that.
            _ => return,
        }
        self.held.clear();
    }

    fn lines(&mut self) {
        while let Some([across, up]) = self.takes() {
            self.line(across, up);
        }
    }

    /// Curves for as long as there are so many numbers, each of which takes six.
    fn curves(&mut self, needs: usize) {
        while self.held.len() >= needs
            && let Some(curve) = self.takes()
        {
            self.curve(curve);
        }
    }

    /// Two curves that are nearly a line.
    fn flexes(&mut self, what: u8) {
        match what {
            34 => {
                if let Some([x1, x2, y2, x3, x4, x5, x6]) = self.takes() {
                    self.curve([x1, 0.0, x2, y2, x3, 0.0]);
                    self.curve([x4, 0.0, x5, -y2, x6, 0.0]);
                    return;
                }
            }
            35 => {
                if let Some([x1, y1, x2, y2, x3, y3, x4, y4, x5, y5, x6, y6, _]) = self.takes() {
                    self.curve([x1, y1, x2, y2, x3, y3]);
                    self.curve([x4, y4, x5, y5, x6, y6]);
                    return;
                }
            }
            36 => {
                if let Some([x1, y1, x2, y2, x3, x4, x5, y5, x6]) = self.takes() {
                    self.curve([x1, y1, x2, y2, x3, 0.0]);
                    self.curve([x4, 0.0, x5, y5, x6, -(y1 + y2 + y5)]);
                    return;
                }
            }
            37 => {
                if let Some([x1, y1, x2, y2, x3, y3, x4, y4, x5, y5, last]) = self.takes() {
                    let across = x1 + x2 + x3 + x4 + x5;
                    let up = y1 + y2 + y3 + y4 + y5;
                    let (x6, y6) = if across.abs() > up.abs() {
                        (last, -up)
                    } else {
                        (-across, last)
                    };
                    self.curve([x1, y1, x2, y2, x3, y3]);
                    self.curve([x4, y4, x5, y5, x6, y6]);
                    return;
                }
            }
            _ => {}
        }
        self.held.clear();
    }
}
