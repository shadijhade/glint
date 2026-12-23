//! What is written on a page, and where on it each character stands: the text of a PDF's page, or what was read in a
//! picture of one. Words are looked for in it and marked on the page, and it is selected there.
//!
//! A page is a list of signs with places, in the order they were drawn. [`PageText::written`] makes lines of them,
//! sets words apart where the signs leave room, and puts a line of Arabic or Hebrew in the order it is read in
//! (the `order` module).

mod order;

use crate::cut::Cut;
use crate::num::{nearest_f64, saturating_u16};
use crate::text::is_rtl_letter;
use serde::{Deserialize, Serialize};
use std::ops::{Add, Mul, Range, Sub};

/// How far a line reaches below its baseline and above it, in shares of its size. Most fonts' letters keep within.
const BELOW: f64 = 0.25;
const ABOVE: f64 = 0.85;
/// The gap that sets two words apart, in shares of the line's size. Letters are moved closer or apart by less.
const WORD_GAP: f64 = 0.1;
/// How much larger than the rest of its page a title is written, at the least.
const TITLE_SIZE: f64 = 1.15;
/// Lines whose sizes differ by less than this are written in one: how high the signs of a line are depends on which.
const SAME_SIZE: f64 = 1.05;
/// The most lines of a title.
const TITLE_LINES: usize = 3;

/// A point on a page as it is shown, or the way from one to another: `x` to the right and `y` down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vector {
    /// To the right.
    pub x: f64,
    /// Down.
    pub y: f64,
}

impl Vector {
    /// The point at `x` and `y`.
    #[must_use]
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// How long the way is.
    #[must_use]
    pub fn length(self) -> f64 {
        self.x.hypot(self.y)
    }

    /// How far `other` goes along this way, for one that is a unit long.
    #[must_use]
    pub fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y
    }

    /// How far `other` goes to the side of this way, for one that is a unit long.
    fn cross(self, other: Self) -> f64 {
        self.x * other.y - self.y * other.x
    }
}

impl Add for Vector {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
}

impl Sub for Vector {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }
}

impl Mul<f64> for Vector {
    type Output = Self;

    fn mul(self, by: f64) -> Self {
        Self::new(self.x * by, self.y * by)
    }
}

/// A rectangle on a page, from its top left corner, in shares of the page's width and height. It is kept small, as a
/// book has millions of them: a share is one of 65,535.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "[u16; 4]", into = "[u16; 4]")]
pub struct Area {
    left: u16,
    top: u16,
    right: u16,
    bottom: u16,
}

impl From<[u16; 4]> for Area {
    fn from([left, top, right, bottom]: [u16; 4]) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }
}

impl From<Area> for [u16; 4] {
    fn from(area: Area) -> Self {
        [area.left, area.top, area.right, area.bottom]
    }
}

impl Area {
    /// All of a page.
    pub const PAGE: Self = Self {
        left: 0,
        top: 0,
        right: u16::MAX,
        bottom: u16::MAX,
    };

    /// The smallest area around `corners`, on a page of this size.
    fn around(corners: [Vector; 4], page: Vector) -> Self {
        let share = |at: f64, of: f64| saturating_u16((at / of * f64::from(u16::MAX)).round());
        let (x, y) = (
            corners.map(|corner| share(corner.x, page.x)),
            corners.map(|corner| share(corner.y, page.y)),
        );
        Self {
            left: x.into_iter().min().unwrap_or_default(),
            top: y.into_iter().min().unwrap_or_default(),
            right: x.into_iter().max().unwrap_or_default(),
            bottom: y.into_iter().max().unwrap_or_default(),
        }
    }

    /// Its left, top, right and bottom on a page drawn this wide and high.
    #[must_use]
    pub fn on_page(self, width: f32, height: f32) -> [f32; 4] {
        let whole = f32::from(u16::MAX);
        let (across, down) = (width / whole, height / whole);
        [
            f32::from(self.left) * across,
            f32::from(self.top) * down,
            f32::from(self.right) * across,
            f32::from(self.bottom) * down,
        ]
    }

    /// Both as one area, when `next` goes on where this one ends, in a line across the page or along it.
    fn joined(self, next: Self) -> Option<Self> {
        // The shares are rounded, so neighbours can be one apart.
        let touch = |from: Range<u16>, to: Range<u16>| {
            from.start <= to.end.saturating_add(1) && to.start <= from.end.saturating_add(1)
        };
        let (x, y) = (self.left..self.right, self.top..self.bottom);
        let (next_x, next_y) = (next.left..next.right, next.top..next.bottom);
        let goes_on = (y == next_y && touch(x.clone(), next_x.clone())) || (x == next_x && touch(y, next_y));
        goes_on.then(|| Self {
            left: self.left.min(next.left),
            top: self.top.min(next.top),
            right: self.right.max(next.right),
            bottom: self.bottom.max(next.bottom),
        })
    }
}

/// A sign on a page: a character, or several that are drawn as one or were read as a word.
#[derive(Clone, Debug, PartialEq)]
pub struct Glyph {
    /// What it stands for, in the order it is read in.
    pub text: String,
    /// Where it begins, on its line's baseline.
    pub at: Vector,
    /// The way its line goes, a unit long.
    pub along: Vector,
    /// How far it reaches along the line.
    pub advance: f64,
    /// Up from the baseline, as long as the line's letters are high.
    pub up: Vector,
    /// It begins a string, which stands wherever the page puts it. The other signs of a string follow the one before.
    pub begins: bool,
}

impl Glyph {
    /// The word `text` in a picture, where it fills the box that begins `at` its top left corner and is this large, in a
    /// line that goes `along`.
    #[must_use]
    pub fn word(text: String, at: Vector, along: Vector, width: f64, height: f64) -> Self {
        let down = Vector::new(-along.y, along.x) * (height / (ABOVE + BELOW));
        Self {
            text,
            at: at + down * ABOVE,
            along,
            advance: width,
            up: down * -1.,
            begins: true,
        }
    }

    /// Where it ends, on its baseline.
    fn end(&self) -> Vector {
        self.at + self.along * self.advance
    }

    /// How high the letters of its line are.
    fn size(&self) -> f64 {
        self.up.length()
    }

    fn is_blank(&self) -> bool {
        self.text.chars().all(char::is_whitespace)
    }

    /// Whether it is written from the right.
    fn is_from_right(&self) -> bool {
        self.text.chars().any(is_rtl_letter)
    }

    /// Whether `next`, drawn after it, goes on in its line.
    fn goes_on_with(&self, next: &Self) -> bool {
        if !next.begins {
            return true;
        }
        let way = next.at - self.end();
        let (on, off) = (self.along.dot(way), self.along.cross(way).abs());
        // A line that is turned another way, or far from this one wherever it begins.
        if self.along.dot(next.along) < 0.9 || off > 1.5 * next.size() {
            return false;
        }
        let size = self.size().max(next.size());
        let beside = off > 0.5 * size;
        if self.is_from_right() || next.is_from_right() {
            // A line written from the right can be drawn from either end, so only its height tells the next one.
            return !beside;
        }
        // Back from where this one ends is the next line, or another column. A raised figure may lie over the letter
        // before it.
        !(on < 0. && beside || on < -size)
    }

    /// The blank between this one and `next`, its neighbour on either side.
    fn gap(&self, next: &Self) -> Self {
        let (from, to) = if self.along.dot(next.at - self.at) < 0. {
            (next.end(), self.at)
        } else {
            (self.end(), next.at)
        };
        Self {
            text: " ".into(),
            at: from,
            advance: self.along.dot(to - from).max(0.),
            begins: false,
            ..*self
        }
    }

    /// The areas of its characters. What is drawn as one sign is shared out evenly.
    fn areas(&self, page: Vector) -> impl Iterator<Item = Area> {
        let count = self.text.chars().count();
        let step = self.along * (self.advance / nearest_f64(count));
        let (below, above) = (self.up * -BELOW, self.up * ABOVE);
        let from_right = self.is_from_right();
        (0..count).map(move |n| {
            let from_left = if from_right { count - 1 - n } else { n };
            let from = self.at + step * nearest_f64(from_left);
            let to = from + step;
            Area::around([from + below, from + above, to + below, to + above], page)
        })
    }
}

/// The signs of `line`, which stand from the left, with a blank wherever they leave the room of one.
fn words_apart(line: Vec<Glyph>) -> Vec<Glyph> {
    let mut apart: Vec<Glyph> = Vec::with_capacity(line.len());
    for glyph in line {
        if let Some(last) = apart.last()
            && glyph.begins
            && last.along.dot(glyph.at - last.end()) > WORD_GAP * glyph.size()
            && !last.is_blank()
            && !glyph.is_blank()
        {
            apart.push(last.gap(&glyph));
        }
        apart.push(glyph);
    }
    apart
}

/// Whether at least half of the letters in `glyphs` are written from the right.
fn is_mostly_from_right<'a>(glyphs: impl IntoIterator<Item = &'a Glyph>) -> bool {
    let letters = glyphs
        .into_iter()
        .flat_map(|glyph| glyph.text.chars())
        .filter(|c| c.is_alphabetic());
    let (from_right, from_left): (Vec<char>, Vec<char>) = letters.partition(|c| is_rtl_letter(*c));
    from_right.len() >= from_left.len()
}

/// Whether `c` is written without blanks between words: a Chinese character or a Japanese one.
fn stands_by_itself(c: char) -> bool {
    matches!(c, '\u{2E80}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FFEF}'
        | '\u{20000}'..='\u{3FFFF}')
}

/// Whether the characters at `areas` stand beside one another, as on a page that was scanned a little askew too.
fn are_level(areas: &[&Area]) -> bool {
    let least = |side: fn(&Area) -> u16| areas.iter().map(|area| side(area)).min().unwrap_or(0);
    let most = |side: fn(&Area) -> u16| areas.iter().map(|area| side(area)).max().unwrap_or(0);
    let rise = most(|area| area.bottom) - least(|area| area.bottom);
    let run = most(|area| area.right).saturating_sub(least(|area| area.left));
    rise <= run / 10
}

/// A line as it is printed: how high its characters are and where it begins, in shares of the page's height.
struct Printed<'a> {
    text: &'a str,
    high: u16,
    top: u16,
}

/// The text of a page, a line for each of its lines, and where its characters are.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageText {
    text: String,
    /// The area of each character of `text`, in its order. A line's end has none to speak of.
    areas: Vec<Area>,
}

impl PageText {
    /// The text that `glyphs` write on a page of this size, given in the order they are drawn.
    #[must_use]
    pub fn written(glyphs: impl IntoIterator<Item = Glyph>, page: Vector) -> Self {
        let mut lines: Vec<Vec<Glyph>> = Vec::new();
        for glyph in glyphs {
            match lines.last_mut() {
                Some(line) if line.last().is_some_and(|last| last.goes_on_with(&glyph)) => line.push(glyph),
                _ => lines.push(vec![glyph]),
            }
        }
        let page_from_right = is_mostly_from_right(lines.iter().flatten());
        let mut text = Self::default();
        for line in lines {
            let line = if line.iter().any(Glyph::is_from_right) {
                // A line of both scripts is read as most of it is, or as most of the page is.
                let from_right = page_from_right || is_mostly_from_right(&line);
                order::read(line, from_right)
            } else {
                words_apart(line)
            };
            text.add(&line, page);
        }
        text
    }

    /// The text of `lines` of words that were read in a picture of this size. Each line has its words as they stand, from
    /// its left end on.
    #[must_use]
    pub fn read(lines: impl IntoIterator<Item = Vec<Glyph>>, picture: Vector) -> Self {
        let lines: Vec<Vec<Glyph>> = lines.into_iter().collect();
        let page_from_right = is_mostly_from_right(lines.iter().flatten());
        let mut text = Self::default();
        for words in lines {
            let mut line: Vec<Glyph> = Vec::with_capacity(words.len() * 2);
            for word in words {
                if let Some(last) = line.last() {
                    let sides = (last.text.chars().next_back(), word.text.chars().next());
                    if !matches!(sides, (Some(a), Some(b)) if stands_by_itself(a) && stands_by_itself(b)) {
                        line.push(last.gap(&word));
                    }
                }
                line.push(word);
            }
            if line.iter().any(Glyph::is_from_right) {
                let from_right = page_from_right || is_mostly_from_right(&line);
                line = order::words(line, from_right);
            }
            text.add(&line, picture);
        }
        text
    }

    /// Adds a line of signs, given in the order they are read. Blanks at its ends are left out, and so is a blank line.
    fn add(&mut self, line: &[Glyph], page: Vector) {
        let is_written = |glyph: &Glyph| !glyph.is_blank();
        let (Some(first), Some(last)) = (line.iter().position(is_written), line.iter().rposition(is_written)) else {
            return;
        };
        if !self.text.is_empty() {
            self.text.push('\n');
            self.areas.push(Area::default());
        }
        for glyph in &line[first..=last] {
            self.text.push_str(&glyph.text);
            self.areas.extend(glyph.areas(page));
        }
    }

    /// The text, its lines in the order the page has them.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Whether nothing is written on the page.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// How many bytes it takes in memory.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.text.len() + size_of_val(self.areas.as_slice())
    }

    /// Whether something is written at the point `x` and `y` of the page drawn this `wide` and `high`.
    #[must_use]
    pub fn is_at(&self, (x, y): (f32, f32), (wide, high): (f32, f32)) -> bool {
        self.areas.iter().any(|area| {
            let [left, top, right, bottom] = area.on_page(wide, high);
            (left..right).contains(&x) && (top..bottom).contains(&y)
        })
    }

    /// The place in the text nearest to the point `x` and `y` of the page drawn this `wide` and `high`: before the
    /// character there, or after it when the point is past its middle. None when nothing is written on the page.
    #[must_use]
    pub fn nearest(&self, (x, y): (f32, f32), (wide, high): (f32, f32)) -> Option<usize> {
        let away = |area: &Area| {
            let [left, top, right, bottom] = area.on_page(wide, high);
            let (across, down) = ((left - x).max(x - right).max(0.), (top - y).max(y - bottom).max(0.));
            across.hypot(down)
        };
        let written = self
            .areas
            .iter()
            .enumerate()
            .filter(|(_, area)| **area != Area::default());
        let (nearest, _) = written
            .map(|(n, area)| (n, away(area)))
            .min_by(|(_, a), (_, b)| a.total_cmp(b))?;
        let middle = |n: usize| {
            let area = self.areas.get(n).filter(|area| **area != Area::default())?;
            let [left, top, right, bottom] = area.on_page(wide, high);
            Some((f32::midpoint(left, right), f32::midpoint(top, bottom)))
        };
        let (here_x, here_y) = middle(nearest)?;
        // The text goes on the way it goes from this character to its nearer neighbour.
        let before = nearest
            .checked_sub(1)
            .and_then(middle)
            .map(|(x, y)| (here_x - x, here_y - y));
        let after = middle(nearest + 1).map(|(x, y)| (x - here_x, y - here_y));
        let (way_x, way_y) = before
            .into_iter()
            .chain(after)
            .min_by(|a, b| a.0.hypot(a.1).total_cmp(&b.0.hypot(b.1)))
            .unwrap_or((1., 0.));
        let is_past = (x - here_x) * way_x + (y - here_y) * way_y > 0.;
        let mut places = self.text.char_indices().map(|(at, _)| at).skip(nearest);
        let at = places.next()?;
        Some(if is_past {
            places.next().unwrap_or(self.text.len())
        } else {
            at
        })
    }

    /// The word around the place `at`, or the one sign after it where there is none.
    #[must_use]
    pub fn word(&self, at: usize) -> Range<usize> {
        let is_of_word = |c: char| c.is_alphanumeric() || c == '_';
        let (before, after) = self.text.split_at_checked(at).unwrap_or_default();
        let word =
            before.trim_end_matches(is_of_word).len()..at + after.len() - after.trim_start_matches(is_of_word).len();
        if word.is_empty() {
            at..at + after.chars().next().map_or(0, char::len_utf8)
        } else {
            word
        }
    }

    /// The line around the place `at`, without its end.
    #[must_use]
    pub fn line(&self, at: usize) -> Range<usize> {
        let (before, after) = self.text.split_at_checked(at).unwrap_or_default();
        before.rfind('\n').map_or(0, |end| end + 1)..at + after.find('\n').unwrap_or(after.len())
    }

    /// Its lines, without their ends, as ranges of its bytes.
    pub fn lines(&self) -> impl Iterator<Item = Range<usize>> {
        let mut from = 0;
        self.text.split('\n').map(move |line| {
            let place = from..from + line.len();
            from = place.end + 1;
            place
        })
    }

    /// The title of the page: what is written largest on the upper two thirds of it, where that is larger than the rest.
    /// Lines of one size that follow one another are one title.
    #[must_use]
    pub fn title(&self) -> Option<String> {
        let lines = self.printed();
        // Most of a page's characters have the size of its text.
        let long = |line: &Printed<'_>| line.text.chars().count();
        let mut sizes: Vec<(u16, usize)> = lines.iter().map(|line| (line.high, long(line))).collect();
        sizes.sort_unstable();
        let half = sizes.iter().map(|(_, length)| length).sum::<usize>() / 2;
        let mut passed = 0;
        let (of_text, _) = sizes.iter().find(|(_, length)| {
            passed += length;
            passed > half
        })?;
        let is_above = |line: &&Printed<'_>| line.top < u16::MAX / 3 * 2;
        let largest = lines.iter().filter(is_above).map(|line| line.high).max()?;
        if f64::from(largest) < f64::from(*of_text) * TITLE_SIZE {
            return None;
        }
        let is_as_large = |line: &&Printed<'_>| f64::from(line.high) * SAME_SIZE >= f64::from(largest);
        let mut title = String::new();
        for line in lines
            .iter()
            .skip_while(|line| !is_above(line) || !is_as_large(line))
            .take(TITLE_LINES)
            .take_while(is_as_large)
        {
            // A word can go on in the next line, after its hyphen.
            let ends_a_word = |c: char| !stands_by_itself(c) && (c != '-' || title.ends_with(" -"));
            if title.chars().next_back().is_some_and(ends_a_word) {
                title.push(' ');
            }
            title.push_str(line.text);
        }
        Some(title)
    }

    /// The page's lines that have words, with how large they are printed. A line is as large as most of its characters:
    /// a paragraph can begin with a larger one. A stamp that goes up or askew across the page is none of its lines.
    fn printed(&self) -> Vec<Printed<'_>> {
        let mut areas = self.areas.iter();
        let mut lines = Vec::new();
        for place in self.lines() {
            let text = self.text.cut(place);
            // The line's end has an area too.
            let of_line = areas.by_ref().take(text.chars().count() + 1);
            let of_line: Vec<&Area> = of_line.filter(|area| **area != Area::default()).collect();
            if !are_level(&of_line) {
                continue;
            }
            let (mut heights, tops): (Vec<u16>, Vec<u16>) = of_line
                .into_iter()
                .map(|area| (area.bottom.saturating_sub(area.top), area.top))
                .unzip();
            heights.sort_unstable();
            let letters = text.chars().filter(|c| c.is_alphabetic()).count();
            let has_words = letters > 2 || letters > 1 && text.contains(stands_by_itself);
            if let (true, Some(&high), Some(&top)) = (has_words, heights.get(heights.len() / 2), tops.iter().min()) {
                let text = text.trim();
                lines.push(Printed { text, high, top });
            }
        }
        lines
    }

    /// The areas that cover each of `places`, ranges of the text's bytes that follow one another: one for each stretch
    /// of a line.
    pub fn areas_of<P: IntoIterator<Item = Range<usize>>>(&self, places: P) -> impl Iterator<Item = Vec<Area>> {
        let (mut byte, mut char) = (0, 0);
        places.into_iter().map(move |place| {
            // Counted on from the place before, as a page can have a thousand of them.
            char += self.text.cut(byte..place.start).chars().count();
            let count = self.text.cut(place.clone()).chars().count();
            byte = place.start;
            let mut areas: Vec<Area> = Vec::new();
            for &area in self.areas.iter().skip(char).take(count) {
                if area == Area::default() {
                    continue;
                }
                match areas.last_mut().and_then(|last| Some((last.joined(area)?, last))) {
                    Some((joined, last)) => *last = joined,
                    None => areas.push(area),
                }
            }
            areas
        })
    }
}

#[cfg(test)]
mod tests;
