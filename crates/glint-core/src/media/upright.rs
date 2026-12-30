//! Whether a video of the MP4 family (MP4, MOV, 3GP) was filmed upright: a phone writes such a one on its side, with a
//! turn in the video's header that players follow. nom-exif reads the size beside that turn, and passes over the turn.

use super::boxes::{inside, number};

/// Whether the first track that has pictures is turned a quarter in the video that `movie` describes, which is what is in its
/// `moov` box. None when it doesn't say.
pub(super) fn is_turned(movie: &[u8]) -> Option<bool> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::boxes::testing::{a_box, numbers};
    use crate::media::{MediaDetails, boxes, details_now, local_ms};
    use crate::testing::Scratch;
    use chrono::{Local, NaiveDate, TimeZone};
    use glint_model::num::nearest_f64;

    const ONE: u32 = 1 << 16;
    const AS_IT_IS: [u32; 4] = [ONE, 0, 0, ONE];
    const QUARTER: [u32; 4] = [0, ONE, ONE.wrapping_neg(), 0];
    const HALF: [u32; 4] = [ONE.wrapping_neg(), 0, 0, ONE.wrapping_neg()];

    /// A video of 1920 x 1080 with 25 pictures a second that was recorded at `recorded`, in seconds since 1904, and is turned
    /// by the matrix.
    fn video([a, b, c, d]: [u32; 4], recorded: u32) -> Vec<u8> {
        let mvhd = numbers(&[&[0, recorded, recorded, 1000, 5000][..], &[0; 19], &[2]].concat());
        let matrix = [a, b, 0, c, d, 0, 0, 0, 1 << 30];
        let tkhd = numbers(&[&[0; 10][..], &matrix, &[1920 * ONE, 1080 * ONE]].concat());
        let mdia = [
            a_box(b"mdhd", &numbers(&[0, recorded, recorded, 1000, 5000, 0])),
            a_box(b"hdlr", &[&[0; 8][..], b"vide", &[0; 13]].concat()),
            a_box(b"minf", &a_box(b"stbl", &a_box(b"stts", &numbers(&[0, 1, 125, 40])))),
        ];
        let track = [a_box(b"tkhd", &tkhd), a_box(b"mdia", &mdia.concat())].concat();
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
            let rows = [
                ("Length", "0:05".to_owned()),
                ("Dimensions", format!("{wide} × {high}")),
                ("Frame rate", "25 fps".to_owned()),
            ];
            assert_eq!((found.rows, found.frame_rate), (rows.to_vec(), Some(25_000)));
        }
        // One cut short anywhere says nothing.
        let whole = video(QUARTER, 0);
        for end in 0..whole.len() {
            let movie = boxes::next(&mut std::io::Cursor::new(&whole[..end]), *b"moov");
            assert_ne!(movie.and_then(|movie| is_turned(&movie)), Some(false));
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
