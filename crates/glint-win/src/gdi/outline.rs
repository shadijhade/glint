//! The outlines of the signs that Windows has in a font, to draw them at any size: each as the data of a path in an SVG
//! drawing.

use super::{MemoryDc, Selected};
use crate::error::CallError;
use std::fmt::Write as _;
use windows::Win32::Graphics::Gdi::{
    FIXED, GDI_ERROR, GET_GLYPH_OUTLINE_FORMAT, GGI_MARK_NONEXISTING_GLYPHS, GGO_GLYPH_INDEX, GGO_NATIVE, GGO_UNHINTED,
    GLYPHMETRICS, GetGlyphIndicesW, GetGlyphOutlineW, HFONT, MAT2, TT_PRIM_LINE, TT_PRIM_QSPLINE,
};
use windows::core::{Owned, PCWSTR};

/// How high the signs are drawn in the fonts of Windows. Asked for at this size they come as they were drawn, with whole
/// numbers.
const EM: i32 = 2048;

/// How many units wide and high the ground of an outline is, from its top left corner. There are two to each unit of the
/// font, so that the middle of two points is a whole number too.
pub const GROUND: i32 = EM * 2;

/// What GDI is asked for: the lines of a glyph that is named by its place in the font, as they were drawn.
const AS_DRAWN: GET_GLYPH_OUTLINE_FORMAT = GET_GLYPH_OUTLINE_FORMAT(GGO_NATIVE.0 | GGO_GLYPH_INDEX.0 | GGO_UNHINTED.0);

/// A font of signs, for the thread that asked for it.
pub struct Signs {
    dc: MemoryDc,
    font: Owned<HFONT>,
}

impl Signs {
    /// The first of `faces` that this PC has. `None` when it has none of them.
    ///
    /// # Errors
    ///
    /// When GDI is out of resources.
    pub fn of(faces: &[&str]) -> Result<Option<Self>, CallError> {
        let dc = MemoryDc::new()?;
        let font = faces.iter().find_map(|face| dc.font(face, -EM));
        Ok(font.map(|font| Self { dc, font }))
    }

    /// The outline of `sign`, a letter of the font, as the data of an SVG path on a ground of [`GROUND`] units. `None`
    /// when the font doesn't have it.
    #[must_use]
    pub fn outline(&self, sign: char) -> Option<String> {
        let _font_in = Selected::new(&self.dc, &self.font);
        path_of(&self.dc.outline(self.dc.place_of(sign)?)?)
    }
}

impl MemoryDc {
    /// Which of its glyphs the font selected into the DC has for `letter`. `None` when it has none.
    fn place_of(&self, letter: char) -> Option<u16> {
        let text = [u16::try_from(u32::from(letter)).ok()?, 0];
        let mut place = u16::MAX;
        // SAFETY: the DC is alive, one letter is read from `text`, and one place is written.
        let read = unsafe {
            GetGlyphIndicesW(
                self.0,
                PCWSTR(text.as_ptr()),
                1,
                &raw mut place,
                GGI_MARK_NONEXISTING_GLYPHS,
            )
        };
        (read == 1 && place != u16::MAX).then_some(place)
    }

    /// The outline of a glyph of the font selected into the DC, as GDI writes it.
    fn outline(&self, place: u16) -> Option<Vec<u8>> {
        let one = FIXED { fract: 0, value: 1 };
        let as_it_is = MAT2 {
            eM11: one,
            eM22: one,
            ..Default::default()
        };
        let mut metrics = GLYPHMETRICS::default();
        let mut write = |outline: &mut [u8]| {
            let room = u32::try_from(outline.len()).ok()?;
            let into = (room > 0).then(|| outline.as_mut_ptr().cast());
            // SAFETY: the DC is alive, the metrics and the matrix are locals, and at most `room` bytes are written,
            // which `outline` has. Without a buffer the call only says how many there are.
            let written = unsafe {
                GetGlyphOutlineW(
                    self.0,
                    place.into(),
                    AS_DRAWN,
                    &raw mut metrics,
                    room,
                    into,
                    &raw const as_it_is,
                )
            };
            (written != GDI_ERROR.cast_unsigned()).then_some(written)
        };
        let room = write(&mut [])?;
        let mut outline = vec![0; usize::try_from(room).ok()?];
        write(&mut outline)?;
        Some(outline)
    }
}

/// A point on the ground.
type Point = [i32; 2];

/// What GDI wrote, read from the front.
struct Written<'a>(&'a [u8]);

impl Written<'_> {
    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (first, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*first)
    }

    fn short(&mut self) -> Option<u16> {
        self.bytes().map(u16::from_le_bytes)
    }

    fn long(&mut self) -> Option<u32> {
        self.bytes().map(u32::from_le_bytes)
    }

    /// A point: how far it is from the left and from the foot, each as a fraction, which is none here, and a whole number.
    fn point(&mut self) -> Option<Point> {
        let (_, x) = (self.short()?, self.short()?);
        let (_, y) = (self.short()?, self.short()?);
        let [x, y] = [x, y].map(|part| i32::from(part.cast_signed()));
        Some([x * 2, (EM - y) * 2])
    }

    fn points(&mut self, many: u16) -> Option<Vec<Point>> {
        (0..many).map(|_| self.point()).collect()
    }
}

/// The path of an outline as GDI writes it. `None` for one that isn't written as it should be.
///
/// It is one closed line after the other. Each has a head (how many bytes there are of it, of what kind it is, and where it
/// begins), and after that its parts: of what kind each is, how many points it has, and these.
fn path_of(outline: &[u8]) -> Option<String> {
    let mut path = String::new();
    let mut rest = outline;
    while !rest.is_empty() {
        let size = usize::try_from(Written(rest).long()?).ok()?;
        let (line, after) = rest.split_at_checked(size)?;
        rest = after;
        let mut line = Written(line);
        let (_size, _kind) = (line.long()?, line.long()?);
        let [x, y] = line.point()?;
        let _ = write!(path, "M{x} {y}");
        while !line.0.is_empty() {
            let (kind, many) = (u32::from(line.short()?), line.short()?);
            let points = line.points(many)?;
            match kind {
                TT_PRIM_LINE => points.iter().for_each(|[x, y]| {
                    let _ = write!(path, "L{x} {y}");
                }),
                TT_PRIM_QSPLINE => curve(&points, &mut path),
                _ => return None,
            }
        }
        path.push('Z');
    }
    Some(path)
}

/// Adds a curve. Its last point is where it ends. Each one before bends it, and it goes through the middle of every two of
/// these.
fn curve(points: &[Point], path: &mut String) {
    let Some((end, bends)) = points.split_last() else {
        return;
    };
    for (nth, bend) in bends.iter().enumerate() {
        let [x, y] = bend;
        let [to_x, to_y] = bends
            .get(nth + 1)
            .map_or(*end, |next| [(x + next[0]) / 2, (y + next[1]) / 2]);
        let _ = write!(path, "Q{x} {y} {to_x} {to_y}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What GDI writes of a closed line that begins at `start`: each of `parts` is of a kind and has points.
    fn written(start: [i16; 2], parts: &[(u32, &[[i16; 2]])]) -> Vec<u8> {
        let point = |[x, y]: [i16; 2]| [[0, 0], x.to_le_bytes(), [0, 0], y.to_le_bytes()].concat();
        let mut line = [24u32.to_le_bytes().to_vec(), point(start)].concat();
        for (kind, points) in parts {
            line.extend(u16::try_from(*kind).expect("a kind").to_le_bytes());
            line.extend(u16::try_from(points.len()).expect("a few").to_le_bytes());
            line.extend(points.iter().flat_map(|&at| point(at)));
        }
        let size = u32::try_from(line.len() + 4).expect("a few bytes");
        [size.to_le_bytes().to_vec(), line].concat()
    }

    #[test]
    fn lines_and_curves_are_a_path_from_the_top_left() {
        let one = written([0, 2048], &[(TT_PRIM_LINE, &[[2048, 2048], [2048, 0]])]);
        assert_eq!(path_of(&one).as_deref(), Some("M0 0L4096 0L4096 4096Z"));
        // Of three points two bend it, and it goes through the middle of these.
        let other = written([10, 2038], &[(TT_PRIM_QSPLINE, &[[20, 2038], [25, 2028], [30, 2018]])]);
        assert_eq!(path_of(&other).as_deref(), Some("M20 20Q40 20 45 30Q50 40 60 60Z"));
        let both = [one, other].concat();
        assert_eq!(
            path_of(&both).as_deref(),
            Some("M0 0L4096 0L4096 4096ZM20 20Q40 20 45 30Q50 40 60 60Z")
        );
        assert_eq!(path_of(&[]).as_deref(), Some(""), "a blank");
    }

    #[test]
    fn what_is_not_written_as_it_should_be_is_no_path() {
        let whole = written([0, 0], &[(TT_PRIM_LINE, &[[8, 8]])]);
        for end in 1..whole.len() {
            assert_eq!(
                path_of(whole.get(..end).expect("a part")),
                None,
                "the first {end} bytes"
            );
        }
        assert_eq!(path_of(&[0; 32]), None, "a line of no bytes");
        assert_eq!(path_of(&written([0, 0], &[(9, &[[8, 8]])])), None, "a part of no kind");
    }

    /// Windows has had the second font since 10, and the first since 11.
    #[test]
    fn a_sign_of_windows_is_drawn_on_the_ground() {
        let signs = Signs::of(&["Segoe Fluent Icons", "Segoe MDL2 Assets"]).expect("a surface");
        let Some(signs) = signs else {
            return;
        };
        // A folder, and what closes something.
        for sign in ['\u{e8b7}', '\u{e711}'] {
            let path = signs.outline(sign).expect("it is in both");
            assert!(path.starts_with('M') && path.ends_with('Z'), "{path}");
            let numbers = path.split(|letter: char| !(letter.is_ascii_digit() || letter == '-'));
            let numbers: Vec<i32> = numbers.filter_map(|number| number.parse().ok()).collect();
            assert!(numbers.len() > 20, "{path}");
            assert!(numbers.iter().all(|number| (0..=GROUND).contains(number)), "{path}");
        }
        assert_eq!(signs.outline('\u{4e00}'), None, "a letter of a language");
        assert_eq!(signs.outline('\u{1f5c1}'), None, "one that has no short number");
    }

    #[test]
    fn without_the_fonts_there_are_no_signs() {
        assert!(Signs::of(&["Glint No Such Font"]).is_ok_and(|signs| signs.is_none()));
    }
}
