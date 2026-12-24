//! Whether a video of the MP4 family (MP4, MOV, 3GP) was filmed upright: a phone writes such a one on its side, with a
//! turn in the video's header that players follow. nom-exif reads the size beside that turn, and passes over the turn.
//!
//! The file is a row of boxes, each of its length, four letters and what is in it, which may be boxes again.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// The most that is read of the box that describes the video.
const MOST: u64 = 64 << 20;
/// How many boxes are looked at for that one. A video has a handful of them.
const BOXES: usize = 1000;

/// Whether the video at `path` is turned a quarter as it is played. Not when its file doesn't say.
pub(super) fn is_on_its_side(path: &Path) -> bool {
    let movie = File::open(path).ok().and_then(movie);
    movie.and_then(|movie| is_turned(&movie)).unwrap_or(false)
}

/// What is in the `moov` box of a file, which describes the video.
fn movie(mut file: impl Read + Seek) -> Option<Vec<u8>> {
    for _ in 0..BOXES {
        let (length, kind) = (number(&mut file)?, bytes::<4>(&mut file)?);
        let left = match length {
            // It goes on to the end of the file.
            0 => u64::MAX,
            // The real length follows, for a box of more than 4 GB.
            1 => u64::from_be_bytes(bytes(&mut file)?).checked_sub(16)?,
            length => u64::from(length).checked_sub(8)?,
        };
        if kind == *b"moov" {
            let mut movie = Vec::new();
            file.take(left.min(MOST)).read_to_end(&mut movie).ok()?;
            return Some(movie);
        }
        file.seek(SeekFrom::Current(i64::try_from(left).ok()?)).ok()?;
    }
    None
}

/// Whether the first track of `movie` that has pictures is turned a quarter.
fn is_turned(movie: &[u8]) -> Option<bool> {
    let tracks = inside(movie, *b"trak");
    let mut headers = tracks.flat_map(|track| inside(track, *b"tkhd"));
    headers.find_map(|header| {
        // The dates and the length before the matrix are longer in the second version.
        let mut matrix = header.get(if *header.first()? == 1 { 52.. } else { 40.. })?;
        let mut next = || number(&mut matrix);
        // Across from across, down from across, a zero, and the same from down.
        let [a, b, _, c, d] = [next()?, next()?, next()?, next()?, next()?];
        // After the last four of the nine: the width, none for a track of sound.
        let width = (0..5).try_fold(0, |_, _| next())?;
        (width > 0).then_some(a == 0 && d == 0 && b != 0 && c != 0)
    })
}

/// What is in each of the boxes of this `kind` in `boxes`, up to one that is cut short.
fn inside(mut boxes: &[u8], kind: [u8; 4]) -> impl Iterator<Item = &[u8]> {
    let all = std::iter::from_fn(move || {
        let (length, name) = (number(&mut boxes)?, bytes::<4>(&mut boxes)?);
        let length = usize::try_from(length).ok()?.checked_sub(8)?;
        let (body, rest) = boxes.split_at_checked(length)?;
        boxes = rest;
        Some((name, body))
    });
    all.filter(move |(name, _)| *name == kind).map(|(_, body)| body)
}

fn number(from: &mut impl Read) -> Option<u32> {
    bytes(from).map(u32::from_be_bytes)
}

fn bytes<const N: usize>(from: &mut impl Read) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    from.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::{MediaDetails, details_now, local_ms};
    use crate::testing::Scratch;
    use chrono::{Local, NaiveDate, TimeZone};
    use glint_model::num::nearest_f64;

    const ONE: u32 = 1 << 16;
    const AS_IT_IS: [u32; 4] = [ONE, 0, 0, ONE];
    const QUARTER: [u32; 4] = [0, ONE, ONE.wrapping_neg(), 0];
    const HALF: [u32; 4] = [ONE.wrapping_neg(), 0, 0, ONE.wrapping_neg()];

    fn a_box(kind: &[u8], inside: &[u8]) -> Vec<u8> {
        let length = u32::try_from(8 + inside.len()).unwrap();
        [&length.to_be_bytes(), kind, inside].concat()
    }

    fn numbers(numbers: &[u32]) -> Vec<u8> {
        numbers.iter().flat_map(|n| n.to_be_bytes()).collect()
    }

    /// A video of 1920 x 1080 that was recorded at `recorded`, in seconds since 1904, and is turned by the matrix.
    fn video([a, b, c, d]: [u32; 4], recorded: u32) -> Vec<u8> {
        let mvhd = numbers(&[&[0, recorded, recorded, 1000, 5000][..], &[0; 19], &[2]].concat());
        let matrix = [a, b, 0, c, d, 0, 0, 0, 1 << 30];
        let tkhd = numbers(&[&[0; 10][..], &matrix, &[1920 * ONE, 1080 * ONE]].concat());
        let hdlr = [&[0; 8][..], b"vide", &[0; 13]].concat();
        let track = [a_box(b"tkhd", &tkhd), a_box(b"mdia", &a_box(b"hdlr", &hdlr))].concat();
        let moov = [a_box(b"mvhd", &mvhd), a_box(b"trak", &track)].concat();
        let ftyp = a_box(b"ftyp", b"isom\0\0\0\0isom");
        [ftyp, a_box(b"free", &[0; 9]), a_box(b"moov", &moov)].concat()
    }

    fn details(scratch: &str, video: &[u8]) -> Option<MediaDetails> {
        let folder = Scratch::new(scratch);
        let path = folder.path().join("clip.mp4");
        std::fs::write(&path, video).unwrap();
        details_now(&path)
    }

    fn row<'a>(details: &'a MediaDetails, label: &str) -> Option<&'a str> {
        let mut rows = details.rows.iter();
        rows.find(|(name, _)| *name == label).map(|(_, value)| value.as_str())
    }

    #[test]
    fn a_video_filmed_upright_is_as_large_as_it_is_played() {
        for (matrix, wide, high) in [(AS_IT_IS, 1920, 1080), (QUARTER, 1080, 1920), (HALF, 1920, 1080)] {
            let found = details("video-size", &video(matrix, 0)).expect("it is read");
            assert_eq!((found.width, found.height), (Some(wide), Some(high)), "{matrix:?}");
            assert_eq!(row(&found, "Dimensions"), Some(format!("{wide} × {high}").as_str()));
        }
        // One cut short anywhere says nothing.
        let whole = video(QUARTER, 0);
        for end in 0..whole.len() {
            let cut = std::io::Cursor::new(&whole[..end]);
            assert_ne!(movie(cut).and_then(|movie| is_turned(&movie)), Some(false));
        }
    }

    #[test]
    fn a_videos_date_is_said_in_this_pcs_time() {
        let recorded = NaiveDate::from_ymd_opt(2024, 6, 12)
            .and_then(|day| day.and_hms_opt(22, 30, 0))
            .unwrap();
        let since_1904 = recorded
            - NaiveDate::from_ymd_opt(1904, 1, 1)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap();
        let seconds = u32::try_from(since_1904.num_seconds()).unwrap();
        let found = details("video-date", &video(AS_IT_IS, seconds)).expect("it is read");
        let here = Local.from_utc_datetime(&recorded).naive_local();
        assert_eq!(row(&found, "Recorded"), Some(here.to_string().as_str()));
        assert_eq!(found.taken, local_ms(&here).map(nearest_f64));
        // One that says no date.
        let unset = details("video-date", &video(AS_IT_IS, 0)).expect("it is read");
        assert_eq!((row(&unset, "Recorded"), unset.taken), (None, None));
    }
}
