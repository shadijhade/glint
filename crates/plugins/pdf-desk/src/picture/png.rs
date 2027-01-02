//! What is in a PNG. PDF has the same way of packing pictures, so most of them can stand in one as they are.

use crate::bytes::{number_at, rest};
use crate::pdf::filters::inflated;
use crate::pdf::source::Source;
use glint_plugin::fault::Done;

/// A part of a PNG: what it is called, and where its bytes are.
struct Chunk {
    name: [u8; 4],
    at: u64,
    length: u64,
}

/// What is in a PNG.
pub struct Png {
    /// How many pixels it is wide.
    pub width: usize,
    /// How many it is high.
    pub height: usize,
    /// How many bits each value has.
    pub bits: u8,
    /// How many values each pixel has: 1 for grey or a color of the palette, 3 for a color, and one more for how solid it is.
    pub channels: usize,
    /// Whether it has that one.
    pub is_see_through: bool,
    /// The colors that the values of a pixel stand for: three bytes each.
    pub palette: Option<Vec<u8>>,
    /// What its colors are exactly (ICC). It is empty when it doesn't say it.
    pub profile: Vec<u8>,
    /// Pixels in an inch.
    pub density: Option<f64>,
    /// Where the packed picture is, and how long each piece of it. All of them together are one stream.
    pub pieces: Vec<(u64, u64)>,
}

const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// How many values a pixel has in a kind of color, and how many bits each of them can have.
fn kind_of(color: u8) -> Option<(usize, &'static [u8])> {
    Some(match color {
        0 => (1, &[1, 2, 4, 8, 16]),
        2 => (3, &[8, 16]),
        3 => (1, &[1, 2, 4, 8]),
        4 => (2, &[8, 16]),
        6 => (4, &[8, 16]),
        _ => return None,
    })
}

const INCHES_IN_METER: f64 = 39.3701;

/// Reads what a PNG says before its picture, and where that is. There is nothing when this is no PNG, or one that PDF can't have as
/// it is: one that shows more and more of itself while it loads, where one color stands for nothing, whose end is missing, or that
/// says what no PNG can.
pub fn png_in(source: &Source) -> Done<Option<Png>> {
    if source.read(0, 8)? != SIGNATURE {
        return Ok(None);
    }
    let header = source.read(16, 13)?;
    let size = |at: usize| glint_num::saturating_usize(number_at(&header, at, 4));
    let (width, height) = (size(0), size(4));
    let [bits, color, 0, 0, 0] = *rest(&header, 8) else {
        return Ok(None);
    };
    let Some((channels, _)) = kind_of(color).filter(|(_, depths)| depths.contains(&bits)) else {
        return Ok(None);
    };
    if width == 0 || height == 0 {
        return Ok(None);
    }
    let chunks = chunks_of(source)?;
    let first = |name: &[u8]| chunks.iter().find(|chunk| chunk.name == *name);
    let bytes_of = |name: &[u8]| -> Done<Option<Vec<u8>>> {
        first(name).map(|chunk| source.read(chunk.at, chunk.length)).transpose()
    };
    let pieces: Vec<(u64, u64)> = chunks
        .iter()
        .filter(|chunk| chunk.name == *b"IDAT")
        .map(|chunk| (chunk.at, chunk.length))
        .collect();
    let palette = if color == 3 { bytes_of(b"PLTE")? } else { None };
    let is_palette = palette.as_ref().is_some_and(|palette| is_palette(palette));
    let is_whole = first(b"tRNS").is_none() && first(b"IEND").is_some() && !pieces.is_empty();
    if !is_whole || (color == 3 && !is_palette) {
        return Ok(None);
    }
    let physical = bytes_of(b"pHYs")?.unwrap_or_default();
    let profile = bytes_of(b"iCCP")?.unwrap_or_default();
    // Before it there are a name that ends with 0, and a byte that says how it is packed.
    let packed = memchr::memchr(0, &profile).map_or(1, |end| end + 2);
    Ok(Some(Png {
        width,
        height,
        bits,
        channels,
        is_see_through: color >= 4,
        palette,
        profile: inflated(rest(&profile, packed)),
        density: (physical.get(8) == Some(&1)).then(|| number_at(&physical, 0, 4) / INCHES_IN_METER),
        pieces,
    }))
}

/// Whether these are the colors of a palette: from 1 to 256 of them, with three bytes each.
const fn is_palette(bytes: &[u8]) -> bool {
    !bytes.is_empty() && bytes.len() <= 768 && bytes.len().is_multiple_of(3)
}

fn chunks_of(source: &Source) -> Done<Vec<Chunk>> {
    let (mut chunks, mut at) = (Vec::new(), SIGNATURE.len() as u64);
    loop {
        let head = source.read(at, 8)?;
        let Ok([a, b, c, d, name @ ..]) = <[u8; 8]>::try_from(head) else {
            return Ok(chunks);
        };
        let length = u64::from(u32::from_be_bytes([a, b, c, d]));
        chunks.push(Chunk {
            name,
            at: at + 8,
            length,
        });
        // Behind each there are four bytes with its sum.
        at += length + 12;
    }
}
