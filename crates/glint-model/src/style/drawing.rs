//! A drawing of a person's own that comes with a theme: an SVG of shapes and nothing else.
//!
//! It is a stranger's file, so it is read and written anew: the shapes and the few attributes that say how they look
//! are taken, and what could reach out of the file (a picture, a link, a script, a style sheet) can't get in. Not one
//! byte of the file is copied. What is written is made of the numbers, colors and words that the file was understood to
//! say.
//!
//! It goes through these hands:
//! - `markup` finds the elements and what they say, and `sheet` what a style sheet says of them,
//! - `parts` takes of that what a drawing can have, by the lists in `kinds`, each value read by `numbers`, `paint`,
//!   `outline` or `place` and written anew,
//! - `links` follows what refers to what, cuts circles, and leaves out what is never seen,
//! - `measure` finds how large all of it is, and refuses what would take too long to draw or too much room,
//! - `writer` writes what is left.
//!
//! What is drawn by hand goes the other way too: `apart` takes a drawing apart into its shapes (`shape`), which can be
//! changed and written as a drawing again.

mod apart;
mod kinds;
mod links;
mod markup;
mod measure;
mod numbers;
mod outline;
mod paint;
mod parts;
mod place;
mod shape;
mod sheet;
#[cfg(test)]
mod tests;
mod writer;

use super::{Color, Ink, Role};
use crate::num::saturating_u16;
use links::{seen, settle};
use markup::{Markup, Piece};
use numbers::{Length, rounded};
use paint::{Flat, Named};
use parts::{Coat, Part};
use place::View;
use std::borrow::Cow;
use std::cmp::Reverse;
use std::sync::Arc;

pub use apart::{Board, Mark, Middle};
pub(in crate::style) use shape::short;
pub use shape::{Area, Dye, Ends, Loop, Paint, Shape, Spot, Way};

/// How often what was written is read again before it has to come out as it went in. Leaving one thing out can leave
/// another of no use, and that goes the next time.
const MOST_ROUNDS: usize = 8;

/// Why a text can't be a drawing in a theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DrawingError {
    /// It is larger than a drawing may be, or it would take too long to draw.
    #[error("That drawing is too large: simplify its shapes, or leave some of them out")]
    TooBig,
    /// It isn't an SVG that reads, or it doesn't say how large it is.
    #[error("That doesn't read as an SVG: export the drawing as a plain SVG")]
    NotSvg,
    /// It has a picture in it, or text: what isn't a shape.
    #[error("A drawing can have shapes only: turn its text into outlines, and take out pictures and patterns")]
    NotShapes,
    /// There is nothing in it to see.
    #[error("There is nothing to see in that drawing: check that its shapes have a color and aren't hidden")]
    Empty,
}

/// The middle of a frame: a drawing that goes round something of any size. What is round the middle keeps its size, the
/// corners where they are and each edge along its side, and the middle is drawn out to what is left. Each number is how
/// much of the drawing is outside the middle on that side, in ten-thousandths of how wide or how high the drawing is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Slice {
    /// At the side where reading starts.
    pub start: u16,
    /// At the top.
    pub top: u16,
    /// At the side where reading ends.
    pub end: u16,
    /// At the foot.
    pub bottom: u16,
    /// Whether the edges and the middle are repeated, and not drawn out.
    pub tiles: bool,
}

impl Slice {
    /// All of a side.
    const WHOLE: f64 = 10_000.;

    /// How wide the edges are at the start, the top, the end and the foot of a drawing that is drawn `wide` and
    /// `high`.
    #[must_use]
    pub fn edges(self, wide: f32, high: f32) -> [f32; 4] {
        let share = |part: u16, whole: f32| f32::from(part) / 10_000. * whole;
        [
            share(self.start, wide),
            share(self.top, high),
            share(self.end, wide),
            share(self.bottom, high),
        ]
    }

    /// The one that `text`, a drawing that shows `view`, says it has. `None` where it says none, or one that leaves no
    /// middle.
    fn of(text: &str, view: View) -> Option<Self> {
        let (_, after) = text.split_once(writer::SLICE)?;
        let (said, _) = after.split_once("/>")?;
        let of = |name: &str| {
            let mut all = said.split(' ');
            all.find_map(|said| said.strip_prefix(name)?.strip_prefix("=\"")?.strip_suffix('"'))
        };
        let long = |name: &str| of(name).and_then(Length::read).map_or(0., |length| length.within(100.));
        let (wide, high) = view.size;
        let (before, above) = (long("x") - view.corner.0, long("y") - view.corner.1);
        let (after, below) = (wide - before - long("width"), high - above - long("height"));
        let share = |part: f64, whole: f64| saturating_u16((part / whole * Self::WHOLE).round().clamp(0., Self::WHOLE));
        let slice = Self {
            start: share(before, wide),
            top: share(above, high),
            end: share(after, wide),
            bottom: share(below, high),
            tiles: of("data-repeat") == Some("tile"),
        };
        let whole = saturating_u16(Self::WHOLE);
        (slice.start + slice.end < whole && slice.top + slice.bottom < whole).then_some(slice)
    }
}

/// A drawing of a person's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drawing {
    /// Its text, as [`Self::read`] writes it.
    text: Arc<str>,
    /// What tells it from every other.
    id: u64,
    /// How wide and how high it is.
    sides: (u16, u16),
    /// The colors in it that stay what they are, the one it has most of first.
    colors: Arc<[Color]>,
    /// Its middle, where it is a frame.
    slice: Option<Slice>,
}

impl Drawing {
    /// The most bytes one has.
    pub const MOST_BYTES: usize = 64 * 1024;

    /// The most units one is wide or high.
    const LONGEST_SIDE: f64 = 4096.;

    /// The drawing `svg` is, cleaned.
    ///
    /// # Errors
    ///
    /// When it is too large, isn't an SVG, is anything but shapes, or shows nothing.
    pub fn read(svg: &str) -> Result<Self, DrawingError> {
        let mut text = Cow::Borrowed(svg);
        for _ in 0..MOST_ROUNDS {
            let (view, parts, next) = clean(&text)?;
            if next == text {
                return Ok(Self {
                    id: hash(&next),
                    sides: sides(view),
                    colors: colors(&parts).into(),
                    slice: Slice::of(&next, view),
                    text: next.into(),
                });
            }
            text = Cow::Owned(next);
        }
        Err(DrawingError::NotSvg)
    }

    /// Its text, with a name where a color of the window goes: `@accent`, or `@accent-30` for that much of it on the
    /// window's own color, and in a picture of a file or a folder `@color`, `@light` and `@dark` for its kind's.
    #[must_use]
    pub const fn text(&self) -> &Arc<str> {
        &self.text
    }

    /// What tells it from every other drawing.
    #[must_use]
    pub const fn id(&self) -> u64 {
        self.id
    }

    /// How wide and how high it is in its own units.
    #[must_use]
    pub const fn sides(&self) -> (u16, u16) {
        self.sides
    }

    /// The colors in it that stay what they are, the one it has most of first. Those of a mask aren't among them: they
    /// say how much shows of something, and are never seen.
    #[must_use]
    pub fn colors(&self) -> Vec<Color> {
        self.colors.to_vec()
    }

    /// Its middle, where it says that it is a frame: with a rectangle called `slice` that lies on it.
    #[must_use]
    pub const fn slice(&self) -> Option<Slice> {
        self.slice
    }

    /// How large the sign is that it leaves a place for ([`Self::svg`]), next to all of it: 0.5 is half as large. 0 where it
    /// leaves none, and so is the same picture for all that it is drawn for.
    #[must_use]
    pub fn sign_share(&self) -> f64 {
        let long = |name: &str| Some(Length::read(self.said_of_sign(name)?)?.within(100.));
        let across = long("width").zip(long("height"));
        across.map_or(0., |(wide, high)| wide.min(high)) / f64::from(self.sides.0.max(self.sides.1).max(1))
    }

    /// The color of the sign that it leaves a place for, in the colors [`Self::svg`] takes. None where it leaves none.
    #[must_use]
    pub fn sign_color(&self, own: Color, of: impl Fn(Role) -> Color) -> Option<Color> {
        self.said_of_sign("width")?;
        let fill = self.said_of_sign("fill").and_then(|fill| match fill.strip_prefix('@') {
            Some(name) => Named::read(name).map(|named| named.color(own, &of)),
            None => Color::parse(fill),
        });
        Some(fill.unwrap_or_else(|| of(Role::Text)))
    }

    /// What it says of the place that it leaves for a sign, by the `name` of an attribute.
    fn said_of_sign(&self, name: &str) -> Option<&str> {
        let (_, after) = self.text.split_once(writer::MARK)?;
        let (mark, _) = after.split_once("/>")?;
        let mut all = mark.split(' ');
        all.find_map(|said| said.strip_prefix(name)?.strip_prefix("=\"")?.strip_suffix('"'))
    }

    /// It with `ink` wherever it has the color `from`.
    #[must_use]
    pub fn with(&self, from: Color, ink: Ink) -> Self {
        self.dyed(
            from,
            match ink {
                Ink::Of(role) => Dye::of(role),
                Ink::Is(color) => Dye::Is(color),
            },
        )
    }

    /// It with `dye` wherever it has the color `from`.
    #[must_use]
    pub fn dyed(&self, from: Color, dye: Dye) -> Self {
        let changed = self.with_paint(from, dye.into());
        // What was read once reads again.
        changed.unwrap_or_else(|_| self.clone())
    }

    /// It with the paint `to` wherever it has the color `from`.
    ///
    /// # Errors
    ///
    /// Those of [`Self::read`].
    fn with_paint(&self, from: Color, to: Flat) -> Result<Self, DrawingError> {
        let (view, mut parts) = parts::read(&self.text)?;
        let stay = settle(&mut parts, view)?;
        let seen = seen(&parts);
        for (part, _) in parts.iter_mut().zip(seen).filter(|(_, seen)| *seen) {
            for coat in [&mut part.fill, &mut part.stroke] {
                if coat.color() == Some(from) {
                    coat.flat = Some(to);
                }
            }
        }
        Self::read(&writer::text(&parts, &stay, view))
    }

    /// It in the colors of a window: `of` says what each is, and `own` the color of the kind of file or folder it is
    /// drawn for. `sign` is the picture of that kind, lines on a square of 24 that say no color, which goes where the
    /// drawing has a place for it.
    #[must_use]
    pub fn svg(&self, sign: Option<&str>, own: Color, of: impl Fn(Role) -> Color) -> String {
        let mut svg = String::with_capacity(self.text.len());
        let mut rest = &*self.text;
        while let Some((before, after)) = rest.split_once('@') {
            let (name, after) = after.split_once('"').unwrap_or((after, ""));
            let color = Named::read(name).map_or(own, |named| named.color(own, &of));
            svg.extend([before, &color.hex(), "\""]);
            rest = after;
        }
        svg.push_str(rest);
        // What says where the middle of a frame is, is for whoever draws it and nothing to see.
        if let Some((before, slice)) = svg.split_once(writer::SLICE) {
            let after = slice.split_once("/>").map_or("", |(_, after)| after);
            svg = [before, after].concat();
        }
        let Some((before, mark)) = svg.split_once(writer::MARK) else {
            return svg;
        };
        let (mark, after) = mark.split_once("/>").unwrap_or((mark, ""));
        let sign = sign.map_or_else(String::new, |sign| signed(before, mark, sign, of(Role::Text)));
        [before, &sign, after].concat()
    }
}

/// What the drawing `svg` shows, its parts, and its text written anew.
///
/// # Errors
///
/// Those of [`Drawing::read`].
fn clean(svg: &str) -> Result<(View, Vec<Part>, String), DrawingError> {
    if svg.len() > Drawing::MOST_BYTES {
        return Err(DrawingError::TooBig);
    }
    let (view, mut parts) = parts::read(svg)?;
    let stay = settle(&mut parts, view)?;
    let text = writer::text(&parts, &stay, view);
    Ok((view, parts, text))
}

/// What tells `text` from every other.
fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |id, byte| {
        (id ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// How wide and how high what `view` shows is, in whole units.
fn sides(view: View) -> (u16, u16) {
    let (width, height) = view.size;
    let smaller = (Drawing::LONGEST_SIDE / width.max(height)).min(1.);
    let side = |side: f64| saturating_u16(rounded(side * smaller).ceil().clamp(1., Drawing::LONGEST_SIDE));
    (side(width), side(height))
}

/// The colors that can be seen in `parts` and have no name, the one there is most of first.
fn colors(parts: &[Part]) -> Vec<Color> {
    let mut all: Vec<(Color, usize)> = Vec::new();
    for (part, _) in parts.iter().zip(seen(parts)).filter(|(_, seen)| *seen) {
        for color in [&part.fill, &part.stroke].into_iter().filter_map(Coat::color) {
            match all.iter_mut().find(|(known, _)| *known == color) {
                Some((_, times)) => *times += 1,
                None => all.push((color, 1)),
            }
        }
    }
    all.sort_by_key(|(_, times)| Reverse(*times));
    all.into_iter().map(|(color, _)| color).collect()
}

/// `sign` where the attributes `mark` say it goes, in the color they say, or in `text` where they say none. What is
/// written `before` it says how the lines in a drawing look, which doesn't hold for a sign.
fn signed(before: &str, mark: &str, sign: &str, text: Color) -> String {
    let mark = format!("<rect{mark}/>");
    let Ok(Some(Piece::Open(tag))) = Markup::new(&mark).step() else {
        return String::new();
    };
    let said = |name: &str| {
        let said = tag.attributes.iter().find(|(said, _)| *said == name);
        said.map_or("", |(_, value)| &**value)
    };
    let long = |name: &str| Length::read(said(name)).map_or(0., |length| length.within(100.));
    let corner = (long("x"), long("y"));
    let place = View::SIGN.into_box(corner, (long("width"), long("height")), "").text();
    let moved = [said("transform"), &place.unwrap_or_default()].join(" ");
    let reset = |name: &str, usual: &'static str| if before.contains(name) { usual } else { "" };
    let share = match said("fill-opacity") {
        "" => reset(" stroke-opacity=", "1"),
        share => share,
    };
    let stroke = match said("fill") {
        "" => &text.hex(),
        color => color,
    };
    let mut group = String::from("<g");
    for (name, value) in [
        ("opacity", said("opacity")),
        ("stroke-opacity", share),
        ("stroke-dasharray", reset(" stroke-dasharray=", "none")),
        ("transform", moved.trim()),
        ("fill", "none"),
        ("stroke", stroke),
        ("stroke-width", "2"),
        ("stroke-linecap", "round"),
        ("stroke-linejoin", "round"),
    ] {
        if !value.is_empty() {
            group.extend([" ", name, "=\"", value, "\""]);
        }
    }
    group.extend([">", sign, "</g>"]);
    group
}
