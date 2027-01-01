//! STL: triangles without anything else, as numbers of 32 bits or as a text.

use super::Source;
use super::kinds::{three_at, u16_at, u32_at};
use super::made_with::program_in;
use super::text::{Lines, Words, text_of};
use crate::model::builder::Builder;
use crate::model::colors::packed;
use crate::model::{About, Model, Vector};
use glint_num::{nearest_f64, usize_from_u64};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::{letters, say};
use memchr::memmem;

/// The head of a binary file: 80 bytes with any text, and how many triangles there are.
const HEAD: u64 = 84;

/// A triangle: which way it faces, its three points, and 16 bits that some programs have a color in.
pub const RECORD: usize = 50;

/// How many triangles are read at once.
const AT_ONCE: u64 = 80_000;

/// What a list that somebody has signed begins with, a few bytes on: the number that stands for signed data.
const SIGNED: [u8; 11] = [0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x02];

/// What stands in the head in front of a color for all of the model.
const COLOR: &[u8] = b"COLOR=";

/// Reads an STL of either kind.
pub fn read(source: &Source<'_>) -> Done<Model> {
    let head = source.bytes(0, 1 << 10)?;
    if is_text(&head) {
        return read_text(source);
    }
    let Some(count) = triangles_in(&head, source.size()) else {
        let why = what_else_in(&head).unwrap_or_else(|| say!("It isn't a 3D model"));
        return Err(Fault::said(why));
    };
    read_binary(source, &head, count)
}

/// Whether a file that begins with `head` is a text. Some binary ones begin with "solid" too.
#[must_use]
pub fn is_text(head: &[u8]) -> bool {
    if head.contains(&0) {
        return false;
    }
    let text = text_of(head).to_lowercase();
    let is_at = |rest: &str, word: &str| {
        let behind = rest.strip_prefix(word);
        behind.is_some_and(|behind| !behind.chars().next().is_some_and(letters::is_word))
    };
    let begin = text.trim_start_matches(letters::is_space);
    if !is_at(begin, "solid") && !is_at(begin, "facet") {
        return false;
    }
    let is_begin = |at: usize| !begin.get(..at).unwrap_or_default().ends_with(letters::is_word);
    ["facet", "endsolid"].iter().any(|word| {
        begin
            .match_indices(word)
            .any(|(at, _)| is_begin(at) && is_at(begin.get(at..).unwrap_or_default(), word))
    })
}

/// How many triangles a binary file of this `size` has, or nothing when it isn't one. Some are cut off, and some don't say
/// it.
#[must_use]
pub fn triangles_in(head: &[u8], size: u64) -> Option<u64> {
    if size < HEAD || what_else_in(head).is_some() {
        return None;
    }
    let told = u64::from(u32_at(head, 80)?);
    let there = (size - HEAD) / RECORD as u64;
    if size == HEAD + RECORD as u64 * told {
        return Some(told);
    }
    if there == 0 {
        return None;
    }
    // Something else has numbers of all sizes in the place of the first points.
    for record in [84, 96, 108, 120] {
        for number in three_at(head, record)? {
            let size = number.abs();
            if size > 0.0 && !(1e-18 < size && size < 1e20) || size.is_nan() {
                return None;
            }
        }
    }
    Some(if told == 0 { there } else { told.min(there) })
}

/// Says what is in a file that has this name for something else, if that is known.
fn what_else_in(head: &[u8]) -> Option<String> {
    if head.get(4..).is_some_and(|rest| rest.starts_with(&SIGNED)) {
        return Some(say!("It is a signed list of Windows, not a 3D model"));
    }
    if let [b'S', b'T', b'L', version @ ..] = head.get(3..11)?
        && let [a, b, b'.', c, d] = version
        && [a, b, c, d].iter().all(|digit| digit.is_ascii_digit())
    {
        return Some(say!("It has subtitles in it, not a 3D model"));
    }
    None
}

/// Has `take` look at the triangles in a file that has so many of them.
pub fn each_record(source: &Source<'_>, count: u64, mut take: impl FnMut(&[u8; RECORD]) -> Done) -> Done {
    let size = RECORD as u64;
    let mut parts = source.home.parts(source.item, HEAD, count * size, AT_ONCE * size);
    let mut done = HEAD;
    while let Some(part) = parts.next()? {
        done += part.len() as u64;
        (source.pause)(nearest_f64(done), source.item.size)?;
        for record in part.as_chunks().0 {
            take(record)?;
        }
    }
    Ok(())
}

/// How the 16 bits behind a triangle say its color. Programs do that in two ways, and most of them don't.
enum Colors {
    /// Each has its own: red, green and blue from the highest bits on, if the first of all says so.
    Own,
    /// All have this one but those that say another: red, green and blue from the lowest bits on.
    OfAll(u32),
}

impl Colors {
    fn of(head: &[u8]) -> Self {
        let Some(at) = memmem::find(head.get(..80).unwrap_or(head), COLOR) else {
            return Self::Own;
        };
        let part = |number: usize| head.get(at + COLOR.len() + number).copied().unwrap_or(0);
        Self::OfAll(packed([part(0), part(1), part(2), 255]))
    }

    /// The color that these `bits` say, or 0.
    fn in_bits(&self, bits: u16) -> u32 {
        // Five bits as eight.
        let eight = |from: u32| {
            let five = (bits >> from).to_le_bytes()[0] & 31;
            (five << 3) | (five >> 2)
        };
        let says = bits & 0x8000 != 0;
        match self {
            Self::Own if says => packed([eight(10), eight(5), eight(0), 255]),
            Self::Own => 0,
            Self::OfAll(color) if says => *color,
            Self::OfAll(_) => packed([eight(0), eight(5), eight(10), 255]),
        }
    }
}

/// The three points of a triangle. Which way it faces stands before them.
#[must_use]
pub fn places_in(record: &[u8; RECORD]) -> [Vector; 3] {
    [12, 24, 36].map(|at| three_at(record, at).unwrap_or([f64::NAN; 3]))
}

fn read_binary(source: &Source<'_>, head: &[u8], count: u64) -> Done<Model> {
    let mut builder = Builder::with_room(usize_from_u64(count))?;
    let colors = Colors::of(head);
    each_record(source, count, |record| {
        let mut corners = [0; 3];
        for (corner, place) in corners.iter_mut().zip(places_in(record)) {
            *corner = builder.point(place)?;
        }
        let color = colors.in_bits(u16_at(record, 48).unwrap_or(0));
        if builder.add(corners)? && color != 0 {
            builder.color([color; 3])?;
        }
        Ok(())
    })?;
    builder.finish(about_head(head))
}

/// What the head of a binary file says. Many programs say there what they are, in front of the first character that nobody
/// can print.
fn about_head(head: &[u8]) -> About {
    let text = text_of(head.get(..80).unwrap_or(head));
    let text = text
        .split(|letter| !(' '..='~').contains(&letter))
        .next()
        .unwrap_or_default();
    let text = text.split("COLOR=").next().unwrap_or_default();
    let begin = text.trim_start_matches(' ');
    let name = begin.split_at_checked(5).filter(|(solid, name)| {
        solid.eq_ignore_ascii_case("solid") && !name.chars().next().is_some_and(letters::is_word)
    });
    if let Some((_, name)) = name {
        return about_by(name);
    }
    About {
        made_with: program_in([text]).or_else(|| some(text)),
        ..About::default()
    }
}

/// What the `name` behind "solid" says: which program has made the file, or what the model is called.
fn about_by(name: &str) -> About {
    let made_with = program_in([name]);
    About {
        title: if made_with.is_none() { some(name) } else { None },
        made_with,
        ..About::default()
    }
}

/// A `text` without the blanks around it, if there is more of it.
fn some(text: &str) -> Option<String> {
    Some(letters::trimmed(text))
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn read_text(source: &Source<'_>) -> Done<Model> {
    let mut builder = Builder::default();
    let mut names: Vec<String> = Vec::new();
    let (mut corners, mut known) = ([0; 3], 0);
    let mut lines = Lines::of(source, 0)?;
    while lines.read()? {
        let mut words = Words::of(lines.part());
        while !words.is_at_end() {
            match words.next() | 0x20 {
                b'v' => {
                    words.word();
                    corners[known] = builder.point(words.three())?;
                    known += 1;
                    if known == 3 {
                        builder.add(corners)?;
                        known = 0;
                    }
                }
                b'f' => known = 0,
                b's' => {
                    words.word();
                    let name = words.rest();
                    builder.begin_part(&name);
                    names.push(name);
                }
                _ => {}
            }
            words.next_line();
        }
    }
    // Each of several has a name of its own, and the model has none.
    builder.finish(match &*names {
        [name] => about_by(name),
        names => About {
            made_with: program_in(names.iter().map(String::as_str)),
            ..About::default()
        },
    })
}
