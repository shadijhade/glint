//! Windows metafiles (WMF and EMF), drawn at any size.
//!
//! Such a file is a list of drawing commands, and Windows' GDI is what carries them out. It does that in the process that
//! asks, can't be told to stop, and has had faults that a file made for it reaches. So they aren't carried out in Glint's
//! own process, where one file could end Glint or hold a thread for good. Windows' process for thumbnails would draw them
//! too, but as a bitmap of one size, which isn't sharp when it is enlarged, and on white, with nothing see-through. So a
//! copy of Glint draws them (worker.rs): it can't change the person's files or start a program, has a limit on its memory,
//! and is ended when it takes too long, when nobody waits for the drawing any more, or with Glint.
//!
//! Only what the file's first bytes say of its size is read in this process.

use crate::thumbs::{self, Pixels};
use glint_model::num::{nearest_f64, saturating_u32};
use std::io;
use std::path::{Path, PathBuf};

mod draw;
mod file;
mod worker;

pub use draw::Failed;
pub(crate) use worker::worker;

/// The most pixels on the long side of a drawing.
pub const LONGEST_SIDE: u32 = 4096;
/// The long side of one that is read whole, to be copied or compared, where it isn't larger itself.
const WHOLE: u32 = 2048;
/// The most pixels on the long side of the small picture that Windows may have of it.
const SMALL: u32 = 1024;

/// Why there is no picture of a metafile.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The file couldn't be read, or the process that draws it not started.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// It can't be drawn.
    #[error(transparent)]
    Failed(#[from] Failed),
    /// It took longer than it may.
    #[error("the metafile took too long to draw")]
    TooSlow,
    /// The process that draws it ended on it.
    #[error("what draws metafiles ended")]
    Ended,
    /// Nobody waits for it any more.
    #[error("{}", crate::cancel::CANCELLED)]
    Stopped,
}

/// A metafile that can be drawn at any size.
#[derive(Clone, Debug)]
pub struct Drawing {
    path: PathBuf,
    /// How wide and high it is, in points.
    size: (f64, f64),
}

impl Drawing {
    /// The metafile at `path`, by what its bytes are, whatever its name says. `None` when it is none. This waits for the
    /// process that draws where the file doesn't say how large it is, for as long as `wanted` says that somebody waits.
    ///
    /// # Errors
    ///
    /// When the file can't be read, or is broken.
    pub fn open(path: &Path, wanted: impl Fn() -> bool) -> Result<Option<Self>, Error> {
        let Some(layout) = file::Layout::of(&draw::head(path)?) else {
            return Ok(None);
        };
        let size = match layout.size {
            Some(size) => size,
            None => worker::size(path, wanted)?,
        };
        Ok(Some(Self {
            path: path.to_path_buf(),
            size,
        }))
    }

    /// How wide and high it is, in points: 72 of them are an inch.
    #[must_use]
    pub fn size(&self) -> (f64, f64) {
        self.size
    }

    /// The thumbnail that Windows has of it already, which is what there is to show when it can't be drawn.
    #[must_use]
    pub fn small(&self) -> Option<Pixels> {
        thumbs::kept(&self.path, SMALL)
    }

    /// It with `scale` pixels to each of its points, but no more than [`LONGEST_SIDE`] on its long side. This waits for
    /// the process that draws, for as long as `wanted` says that somebody waits for the drawing.
    ///
    /// # Errors
    ///
    /// When it can't be drawn, takes too long, or was stopped.
    pub fn drawn(&self, scale: f64, wanted: impl Fn() -> bool) -> Result<Pixels, Error> {
        let (width, height) = self.size;
        let scale = scale.min(nearest_f64(LONGEST_SIDE) / width.max(height));
        let [width, height] = [width, height].map(|side| saturating_u32((side * scale).round()).clamp(1, LONGEST_SIDE));
        worker::drawn(&self.path, width, height, wanted)
    }

    /// It with `side` pixels on its long side.
    ///
    /// # Errors
    ///
    /// As [`Self::drawn`].
    fn fitted(&self, side: u32, wanted: impl Fn() -> bool) -> Result<Pixels, Error> {
        self.drawn(nearest_f64(side) / self.size.0.max(self.size.1), wanted)
    }
}

/// Whether a picture can be so many points wide and high.
fn is_size(width: f64, height: f64) -> bool {
    [width, height].iter().all(|side| side.is_finite() && *side > 0.0)
}

/// How many pixels the picture at `path` has when it is read [`whole`]. `None` when it is no metafile.
pub(crate) fn size(path: &Path) -> Option<Result<(u32, u32), Error>> {
    let drawing = Drawing::open(path, || true).transpose()?;
    Some(drawing.map(|drawing| {
        let (width, height) = drawing.size;
        let scale = nearest_f64(whole_side(drawing.size)) / width.max(height);
        let pixels = |side: f64| saturating_u32((side * scale).round()).max(1);
        (pixels(width), pixels(height))
    }))
}

/// The long side that one of `size` points is read whole with: enough to be sharp, as it has no pixels of its own.
fn whole_side((width, height): (f64, f64)) -> u32 {
    saturating_u32((width.max(height) / 72.0 * 96.0).round()).clamp(WHOLE, LONGEST_SIDE)
}

/// The metafile at `path` as a picture to copy or compare: on white paper, which they are made for, as many of them are
/// black lines and nothing else. `None` when it is none.
pub(crate) fn whole(path: &Path) -> Option<Result<Pixels, Error>> {
    let drawing = Drawing::open(path, || true).transpose()?;
    Some(drawing.and_then(|drawing| on_paper(&drawing, whole_side(drawing.size))))
}

/// The metafile at `path` on white paper, its long side `longest_side` at most. `None` when it is none.
pub(crate) fn fitted(path: &Path, longest_side: u32) -> Option<Result<Pixels, Error>> {
    let drawing = Drawing::open(path, || true).transpose()?;
    Some(drawing.and_then(|drawing| on_paper(&drawing, whole_side(drawing.size).min(longest_side))))
}

/// # Errors
///
/// When it can't be drawn or takes too long.
fn on_paper(drawing: &Drawing, side: u32) -> Result<Pixels, Error> {
    let mut pixels = drawing.fitted(side, || true)?;
    draw::on_paper(&mut pixels.bgra);
    Ok(pixels)
}

/// Metafiles for tests, put together or drawn by GDI on the spot.
#[cfg(test)]
pub(crate) mod testing {
    use glint_win::gdi::metafile::testing::recorded;

    /// The name of the old format in a test's message.
    pub(super) const WMF: &str = "WMF";
    /// That of the new one.
    pub(super) const EMF: &str = "EMF";

    /// An old metafile of 2 by 1 inches: a red square over its left half, and a line of one pixel across its right half.
    pub(crate) fn wmf() -> Vec<u8> {
        let records = [
            record(0x020B, &[0, 0]),
            record(0x020C, &[1000, 2000]),
            // A red brush and no pen for the square, and then a black pen without a width.
            record(0x02FC, &[0, 0x00FF, 0, 0]),
            record(0x02FA, &[5, 0, 0, 0, 0]),
            record(0x012D, &[0]),
            record(0x012D, &[1]),
            record(0x041B, &[1000, 1000, 0, 0]),
            record(0x02FA, &[0, 0, 0, 0, 0]),
            record(0x012D, &[2]),
            record(0x0214, &[500, 1000]),
            record(0x0213, &[500, 2000]),
        ];
        [placeable([0, 0, 2000, 1000], 1000), old_file(&records)].concat()
    }

    /// The same picture as an enhanced metafile, as GDI records it.
    pub(crate) fn emf() -> Vec<u8> {
        recorded()
    }

    /// A record of an old metafile: a call and what it is given, the last first.
    pub(crate) fn record(function: u16, words: &[i16]) -> Vec<u8> {
        let length = u32::try_from(words.len() + 3).unwrap();
        let mut record = [&length.to_le_bytes()[..], &function.to_le_bytes()].concat();
        record.extend(words.iter().flat_map(|word| word.to_le_bytes()));
        record
    }

    /// An old metafile of `records`.
    pub(crate) fn old_file(records: &[Vec<u8>]) -> Vec<u8> {
        let end = record(0, &[]);
        let body: Vec<u8> = records.iter().chain([&end]).flatten().copied().collect();
        let words = |bytes: usize| u32::try_from(bytes / 2).unwrap().to_le_bytes();
        let longest = records.iter().map(Vec::len).max().unwrap_or(0).max(end.len());
        let mut file = Vec::new();
        for word in [1u16, 9, 0x300] {
            file.extend(word.to_le_bytes());
        }
        file.extend(words(body.len() + 18));
        file.extend(8u16.to_le_bytes());
        file.extend(words(longest));
        file.extend([0; 2]);
        file.extend(body);
        file
    }

    /// The header that says where an old metafile's picture is, and how many of its units are an inch.
    pub(crate) fn placeable(bounds: [i16; 4], inch: u16) -> Vec<u8> {
        let mut header = vec![0xD7, 0xCD, 0xC6, 0x9A, 0, 0];
        header.extend(bounds.iter().flat_map(|side| side.to_le_bytes()));
        header.extend(inch.to_le_bytes());
        header.extend([0; 4]);
        let words = header.as_chunks::<2>().0.iter().map(|word| u16::from_le_bytes(*word));
        let sum = words.fold(0, |sum, word| sum ^ word);
        header.extend(sum.to_le_bytes());
        header
    }
}
