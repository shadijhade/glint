//! Drawing a metafile, in the worker's process: with smooth edges, and see-through where it draws nothing.

use super::file::{HEAD, Kind, Layout, guessed};
use glint_model::num::saturating_u8;
use glint_win::CallError;
use glint_win::gdi::metafile::{Frame, How, Metafile, drawn_in};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

/// The largest file that is drawn.
const MOST_BYTES: u64 = 64 << 20;
/// The most pixels it is drawn with before it is made smaller, which take 100 MB on each of the two papers.
const MOST_DRAWN: u64 = 24 << 20;
/// How many times larger it is drawn at the most, each way, to be made smaller with smooth edges.
const LARGEST: u16 = 3;

/// Why a metafile isn't drawn.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Failed {
    /// It is broken, no metafile, or can't be read.
    #[error("the metafile is broken")]
    Broken,
    /// Its file is too large.
    #[error("the metafile is too large")]
    TooLarge,
    /// It is made for GDI+ alone, which isn't given anybody's files here.
    #[error("the metafile is drawn by GDI+ alone")]
    ForPlus,
}

impl From<CallError> for Failed {
    fn from(_: CallError) -> Self {
        Self::Broken
    }
}

impl From<io::Error> for Failed {
    fn from(_: io::Error) -> Self {
        Self::Broken
    }
}

/// The first bytes of the file at `path`.
///
/// # Errors
///
/// When it can't be read.
pub(super) fn head(path: &Path) -> io::Result<Vec<u8>> {
    let mut head = Vec::new();
    File::open(path)?.take(HEAD as u64).read_to_end(&mut head)?;
    Ok(head)
}

/// All of the file at `path`.
///
/// # Errors
///
/// When it can't be read, or is too large.
fn whole(path: &Path) -> Result<Vec<u8>, Failed> {
    let file = File::open(path)?;
    if file.metadata()?.len() > MOST_BYTES {
        return Err(Failed::TooLarge);
    }
    let mut bytes = Vec::new();
    // It may grow while it is read.
    file.take(MOST_BYTES).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// How wide and high the picture is, in points, of a metafile whose first bytes don't say it.
///
/// # Errors
///
/// When it can't be read, or draws nothing.
pub(super) fn measure(path: &Path) -> Result<(f64, f64), Failed> {
    let bytes = whole(path)?;
    let layout = Layout::of(&bytes).ok_or(Failed::Broken)?;
    match (layout.size, layout.kind) {
        (Some(size), _) => Ok(size),
        (None, Kind::Old { begins, frame }) => Ok(guessed(frame_of(&bytes, begins, frame)?)),
        (None, Kind::Enhanced { .. }) => Err(Failed::Broken),
    }
}

/// The part of the old metafile in `bytes` that is its picture, where it goes from `begins` on.
///
/// # Errors
///
/// When it doesn't say so and draws nothing.
fn frame_of(bytes: &[u8], begins: usize, frame: Option<Frame>) -> Result<Frame, Failed> {
    match frame {
        Some(frame) => Ok(frame),
        None => drawn_in(bytes.get(begins..).unwrap_or_default())?.ok_or(Failed::Broken),
    }
}

/// The metafile at `path`, drawn over `width` by `height` pixels: each as blue, green, red and how much it covers, row by
/// row from the top.
///
/// # Errors
///
/// When it can't be read or drawn.
pub(super) fn draw(path: &Path, width: u32, height: u32) -> Result<Vec<u8>, Failed> {
    let bytes = whole(path)?;
    let kind = Layout::of(&bytes).ok_or(Failed::Broken)?.kind;
    let kind = match kind {
        Kind::Enhanced { is_for_plus: true } => return Err(Failed::ForPlus),
        Kind::Old { begins, frame } => {
            let frame = Some(frame_of(&bytes, begins, frame)?);
            Kind::Old { begins, frame }
        }
        kind @ Kind::Enhanced { .. } => kind,
    };
    let pixels = u64::from(width) * u64::from(height);
    let fits = |times: &u16| pixels * u64::from(*times).pow(2) <= MOST_DRAWN;
    let times = (2..=LARGEST).rev().find(fits).unwrap_or(1);
    let drawn = on_both(&bytes, kind, width, height, times)?;
    // Its lines can't be drawn wide enough to still be seen once it is made smaller.
    let drawn = if drawn.is_thin && times > 1 {
        on_both(&bytes, kind, width, height, 1)?
    } else {
        drawn
    };
    Ok(see_through(&drawn.on_white, &drawn.on_black))
}

/// A metafile, drawn on a white and on a black paper: blue, green and red of each pixel.
struct OnBoth {
    on_white: Vec<[u8; 3]>,
    on_black: Vec<[u8; 3]>,
    /// Some of its lines are too thin for how often larger it was drawn.
    is_thin: bool,
}

/// Draws the metafile in `bytes` on both papers, `times` larger each way than it is given.
///
/// # Errors
///
/// When it can't be drawn.
fn on_both(bytes: &[u8], kind: Kind, width: u32, height: u32, times: u16) -> Result<OnBoth, Failed> {
    let on = |paper| {
        let file = match kind {
            Kind::Old { begins, frame } => {
                let itself = bytes.get(begins..).unwrap_or_default();
                Metafile::old(itself, frame.ok_or(Failed::Broken)?)?
            }
            Kind::Enhanced { .. } => Metafile::enhanced(bytes)?,
        };
        let how = How {
            width: width * u32::from(times),
            height: height * u32::from(times),
            paper,
            thinnest: times,
        };
        Ok(file.draw(how, |pixels| smaller(pixels, width as usize, times))?)
    };
    let (white, black) = std::thread::scope(|scope| {
        let white = scope.spawn(|| on(0xFF));
        let black = on(0);
        (white.join().unwrap_or(Err(Failed::Broken)), black)
    });
    let (white, black) = (white?, black?);
    Ok(OnBoth {
        on_white: white.made,
        on_black: black.made,
        is_thin: white.is_thin || black.is_thin,
    })
}

/// `pixels`, of four bytes each, made `times` smaller each way, to `width` from left to right.
fn smaller(pixels: &[u8], width: usize, times: u16) -> Vec<[u8; 3]> {
    let row_length = width * usize::from(times) * 4;
    let of_each = u32::from(times).pow(2);
    let mut sums = vec![[0u32; 3]; width];
    let mut made = Vec::with_capacity(pixels.len() / 4 / of_each as usize);
    for rows in pixels.chunks_exact(row_length * usize::from(times)) {
        sums.fill([0; 3]);
        for row in rows.chunks_exact(row_length) {
            for (sum, pixels) in sums.iter_mut().zip(row.chunks_exact(usize::from(times) * 4)) {
                for [blue, green, red, _] in pixels.as_chunks::<4>().0 {
                    sum[0] += u32::from(*blue);
                    sum[1] += u32::from(*green);
                    sum[2] += u32::from(*red);
                }
            }
        }
        made.extend(
            sums.iter()
                .map(|sum| sum.map(|sum| byte((sum + of_each / 2) / of_each))),
        );
    }
    made
}

/// What was drawn, by how it looks on white and on black: what looks the same on both covers the paper, and where the
/// paper is all that is seen, nothing was drawn. On white it looks as it was drawn there, as that is the paper that
/// metafiles are made for.
fn see_through(on_white: &[[u8; 3]], on_black: &[[u8; 3]]) -> Vec<u8> {
    let mut made = Vec::with_capacity(on_white.len() * 4);
    for (white, black) in on_white.iter().zip(on_black) {
        let covers = |at: usize| u8::MAX - white[at].saturating_sub(black[at]);
        let alpha = covers(0).max(covers(1)).max(covers(2));
        let color = |white: u8| match alpha {
            0 => 0,
            u8::MAX => white,
            _ => u8::MAX - byte(u32::from(u8::MAX - white) * 255 / u32::from(alpha)),
        };
        made.extend([color(white[0]), color(white[1]), color(white[2]), alpha]);
    }
    made
}

fn byte(value: u32) -> u8 {
    u8::try_from(value).unwrap_or(u8::MAX)
}

/// `bgra` with white paper behind it, which then covers all of it.
pub(super) fn on_paper(bgra: &mut [u8]) {
    for [blue, green, red, alpha] in bgra.as_chunks_mut::<4>().0 {
        let part = f64::from(*alpha) / 255.0;
        for color in [blue, green, red] {
            *color = saturating_u8((255.0 - (255.0 - f64::from(*color)) * part).round());
        }
        *alpha = u8::MAX;
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::{self, EMF, WMF, old_file, placeable, record};
    use super::*;
    use crate::testing::Scratch;

    fn pixel(bgra: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
        bgra.as_chunks::<4>().0[y * width + x]
    }

    /// Writes `bytes` to a file and draws that.
    ///
    /// # Errors
    ///
    /// As [`draw`].
    fn drawn(bytes: &[u8], width: u32, height: u32) -> Result<Vec<u8>, Failed> {
        // Tests that run at the same time each have their own.
        let folder = Scratch::new(&format!("metafile-draw-{:?}", std::thread::current().id()));
        let path = folder.path().join("a.wmf");
        std::fs::write(&path, bytes).unwrap();
        draw(&path, width, height)
    }

    /// The left half of both is a red square, the right one has a thin black line across its middle and nothing else.
    #[test]
    fn what_isnt_drawn_on_is_see_through() {
        for (kind, bytes) in [(WMF, testing::wmf()), (EMF, testing::emf())] {
            let bgra = drawn(&bytes, 200, 100).unwrap();
            assert_eq!(pixel(&bgra, 200, 50, 20), [0, 0, 255, 255], "{kind}: the square");
            assert_eq!(pixel(&bgra, 200, 150, 20)[3], 0, "{kind}: nothing");
            let column: Vec<[u8; 4]> = (30..70).map(|y| pixel(&bgra, 200, 150, y)).collect();
            let covered: u32 = column.iter().map(|pixel| u32::from(pixel[3])).sum();
            assert!(
                (200..800).contains(&covered),
                "{kind}: a line of about a pixel: {covered}"
            );
            assert!(column.iter().all(|[b, g, r, _]| b.max(g).max(r) < &40), "{kind}: black");
        }
    }

    /// The thinnest lines are as dark in a small drawing as in a large one.
    #[test]
    fn a_thin_line_stays_one() {
        for bytes in [testing::wmf(), testing::emf()] {
            for (width, height) in [(40, 20), (400, 200), (3200, 1600)] {
                let bgra = drawn(&bytes, width, height).unwrap();
                let width = width as usize;
                let column = (0..height as usize).map(|y| u32::from(pixel(&bgra, width, width * 3 / 4, y)[3]));
                assert!(column.sum::<u32>() >= 200, "{width} pixels wide");
            }
        }
    }

    /// Its own records can't have it draw somewhere else, and those for a printer's driver aren't played.
    #[test]
    fn records_that_would_move_the_picture_are_left_out() {
        let wmf = old_file(&[
            record(0x0103, &[1]),
            record(0x020E, &[5, 5]),
            record(0x020D, &[900, 900]),
            record(0x0626, &[9, 4, 0, 0]),
            record(0x020C, &[100, 100]),
            record(0x061D, &[0x0042, 0, 100, 100, 0, 0]),
        ]);
        let bgra = drawn(&[placeable([0, 0, 100, 100], 100), wmf].concat(), 20, 20).unwrap();
        assert!(
            bgra.as_chunks::<4>().0.iter().all(|pixel| *pixel == [0, 0, 0, 255]),
            "all black"
        );
    }

    #[test]
    fn a_broken_one_is_an_error_or_what_there_is_of_it() {
        let wmf = testing::wmf();
        assert_eq!(drawn(b"no metafile", 10, 10), Err(Failed::Broken));
        assert_eq!(drawn(&old_file(&[]), 10, 10), Err(Failed::Broken), "it draws nothing");
        for bytes in [&wmf[..wmf.len() / 2], &wmf[..30], &testing::emf()[..120]] {
            let made = drawn(bytes, 10, 10);
            assert!(made.is_err() || made.is_ok_and(|bgra| bgra.len() == 400));
        }
    }

    #[test]
    fn the_size_of_one_that_doesnt_say_it_is_that_of_what_it_draws() {
        let folder = Scratch::new("metafile-measure");
        let path = folder.path().join("a.wmf");
        std::fs::write(&path, old_file(&[record(0x041B, &[96, 192, 0, 0])])).unwrap();
        let (width, height) = measure(&path).unwrap();
        assert!(
            (width - 144.0).abs() < 2.0 && (height - 72.0).abs() < 2.0,
            "{width} x {height}"
        );
    }

    #[test]
    fn paper_goes_behind_what_is_see_through() {
        let mut bgra = [0, 0, 0, 0, 0, 0, 255, 255, 0, 0, 0, 128];
        on_paper(&mut bgra);
        assert_eq!(bgra, [255, 255, 255, 255, 0, 0, 255, 255, 127, 127, 127, 255]);
    }
}
