//! How many pictures a video shows in 1,000 seconds, as Windows counts them: 29970 is 29.97 a second. nom-exif doesn't read
//! it, and Windows doesn't say it of an MKV or a WebM.

use super::boxes::{self, bytes, first, inside, number};
use std::io::{Read, Seek};

/// Pictures, and for how long they are shown in all, in parts of a second.
#[derive(Clone, Copy, Debug, Default)]
struct Shown {
    pictures: u128,
    time: u128,
}

impl Shown {
    /// Adds so many `pictures`, `each` of them shown for so many parts.
    fn add(&mut self, pictures: u32, each: u32) {
        self.pictures += u128::from(pictures);
        self.time += u128::from(pictures) * u128::from(each);
    }

    /// Their rate, with so many `parts` in a second. One picture alone has none.
    fn rate(self, parts: u32) -> Option<u32> {
        if self.pictures < 2 {
            return None;
        }
        nearest(self.pictures * u128::from(parts) * 1000, self.time)
    }
}

/// `number` divided by `by`, as the nearest whole number that isn't 0.
fn nearest(number: u128, by: u128) -> Option<u32> {
    let whole = (number + by / 2).checked_div(by)?;
    u32::try_from(whole).ok().filter(|whole| *whole > 0)
}

/// The rate of the first track that has pictures in the video that `movie` describes, which is what is in its `moov` box.
///
/// A program that records a video can write it in pieces, so that no more than the last is lost when it is stopped. Its
/// pictures are in those then, and `file`, which stands behind the box, is read on to the first.
pub(super) fn of_movie(movie: &[u8], file: &mut (impl Read + Seek)) -> Option<u32> {
    let track = inside(movie, *b"trak").find(|track| {
        let handler = first(track, &[b"mdia", b"hdlr"]).and_then(|handler| handler.get(8..12));
        handler.is_some_and(|kind| kind == b"vide")
    })?;
    let parts = behind_the_dates(first(track, &[b"mdia", b"mdhd"])?)?;
    let runs = first(track, &[b"mdia", b"minf", b"stbl", b"stts"])?;
    let mut shown = Shown::default();
    // After the version and how many runs there are: so many pictures, and for how long each of them is shown.
    for run in runs.get(8..)?.as_chunks::<8>().0 {
        let mut run = run.as_slice();
        shown.add(number(&mut run)?, number(&mut run)?);
    }
    if shown.pictures == 0 {
        let id = behind_the_dates(first(track, &[b"tkhd"])?)?;
        let usual = inside(first(movie, &[b"mvex"])?, *b"trex").find_map(|usual| {
            let number_at = |at| number(&mut usual.get(at..)?);
            (number_at(4)? == id).then(|| number_at(12))?
        });
        shown = in_a_piece(&boxes::next(file, *b"moof")?, id, usual.unwrap_or(0))?;
    }
    shown.rate(parts)
}

/// The number behind the dates of a `header`, which are longer in its second version: which track it is of, or how many parts
/// a second of that has.
fn behind_the_dates(header: &[u8]) -> Option<u32> {
    number(&mut header.get(if *header.first()? == 1 { 20.. } else { 12.. })?)
}

/// The pictures of the track `id` in a `piece` of a video. For how long one is shown it says itself, or else the piece does, or
/// it is the `usual` time.
fn in_a_piece(piece: &[u8], id: u32, usual: u32) -> Option<Shown> {
    let mut shown = Shown::default();
    for part in inside(piece, *b"traf") {
        let mut header = first(part, &[b"tfhd"])?;
        let (has, of) = (number(&mut header)?, number(&mut header)?);
        if of != id {
            continue;
        }
        // Where its pictures are in the file, and which description is theirs.
        if has & 1 != 0 {
            bytes::<8>(&mut header)?;
        }
        if has & 2 != 0 {
            number(&mut header)?;
        }
        let each = if has & 8 == 0 { usual } else { number(&mut header)? };
        for mut run in inside(part, *b"trun") {
            let (has, pictures) = (number(&mut run)?, number(&mut run)?);
            if has & 0x100 == 0 {
                shown.add(pictures, each);
                continue;
            }
            // Where they are, and what the first one is. Then come up to four numbers of each, and this is the first.
            for _ in 0..(has & 5).count_ones() {
                number(&mut run)?;
            }
            let of_each = 4 * (has & 0xF00).count_ones() as usize;
            for mut picture in run.chunks_exact(of_each).take(pictures as usize) {
                shown.add(1, number(&mut picture)?);
            }
        }
    }
    Some(shown)
}

/// What a Matroska file, an MKV or a WebM, begins with. This and the next ones are the numbers of its elements.
const HEAD: u64 = 0x1A45_DFA3;
/// All the rest of the file.
const SEGMENT: u64 = 0x1853_8067;
/// Pictures and sound.
const CLUSTER: u64 = 0x1F43_B675;
/// What describes the tracks.
const TRACKS: u64 = 0x1654_AE6B;
/// One of those.
const TRACK: u64 = 0xAE;
/// Whether it has pictures (1), sound or something else.
const KIND: u64 = 0x83;
/// For how long each of its pictures is shown, in billionths of a second.
const EACH: u64 = 0x0023_E383;

/// How many elements are looked at for the tracks, which are among the first.
const ELEMENTS: usize = 1000;
/// The most that is read of what describes them.
const MOST: u64 = 16 << 20;

/// The rate of the first track that has pictures in the MKV or WebM that `file` is. Not every one says it. None for any other
/// file too.
pub(super) fn of_matroska(file: &mut (impl Read + Seek)) -> Option<u32> {
    let (kind, long) = begin(file)?;
    if kind != HEAD {
        return None;
    }
    file.seek_relative(i64::try_from(long).ok()?).ok()?;
    let (SEGMENT, _) = begin(file)? else { return None };
    for _ in 0..ELEMENTS {
        match begin(file)? {
            (TRACKS, long) => {
                let mut tracks = Vec::new();
                file.by_ref().take(long.min(MOST)).read_to_end(&mut tracks).ok()?;
                return of_tracks(&tracks);
            }
            (CLUSTER, _) => return None,
            (_, long) => file.seek_relative(i64::try_from(long).ok()?).ok()?,
        }
    }
    None
}

/// The same, of what describes the `tracks`.
fn of_tracks(tracks: &[u8]) -> Option<u32> {
    let value = |track, wanted| {
        let (_, value) = elements(track).find(|(kind, _)| *kind == wanted)?;
        Some(
            value
                .iter()
                .fold(0, |number: u64, byte| (number << 8) | u64::from(*byte)),
        )
    };
    let mut tracks = elements(tracks).filter(|(kind, _)| *kind == TRACK);
    let (_, track) = tracks.find(|(_, track)| value(track, KIND) == Some(1))?;
    nearest(1_000_000_000_000, value(track, EACH)?.into())
}

/// The elements in `from`, each its number and what is in it, up to one that is cut short.
fn elements(mut from: &[u8]) -> impl Iterator<Item = (u64, &[u8])> {
    std::iter::from_fn(move || {
        let (kind, long) = begin(&mut from)?;
        let (body, rest) = from.split_at_checked(usize::try_from(long).ok()?)?;
        from = rest;
        Some((kind, body))
    })
}

/// What an element begins with: its number, and how long it is. That has a one in every place when nobody knew it yet as the
/// element was written, and such a one is as long as can be.
fn begin(from: &mut impl Read) -> Option<(u64, u64)> {
    let (kind, _) = number_of_any_length(from)?;
    let (long, bytes) = number_of_any_length(from)?;
    // Without the mark of how many bytes it has itself.
    let most = (1 << (7 * bytes)) - 1;
    let long = long & most;
    Some((kind, if long == most { u64::MAX } else { long }))
}

/// The next number, and of how many bytes it is: one more than the zeros its first byte begins with, and eight at most.
fn number_of_any_length(from: &mut impl Read) -> Option<(u64, u32)> {
    let [begin] = bytes(from)?;
    let more = begin.leading_zeros();
    if more > 7 {
        return None;
    }
    let number = (0..more).try_fold(u64::from(begin), |number, _| {
        let [next] = bytes(from)?;
        Some((number << 8) | u64::from(next))
    })?;
    Some((number, more + 1))
}

#[cfg(test)]
mod tests {
    use super::super::boxes::testing::{a_box, numbers};
    use super::*;
    use std::io::Cursor;

    /// The track `id` of this `kind`, with so many `parts` in a second, and its runs of pictures: how many, and how long each.
    fn track(id: u32, kind: [u8; 4], parts: u32, runs: &[[u32; 2]]) -> Vec<u8> {
        let count = u32::try_from(runs.len()).unwrap();
        let runs = [&[0, count], runs.as_flattened()].concat();
        let stbl = a_box(b"stbl", &a_box(b"stts", &numbers(&runs)));
        let mdia = [
            a_box(b"mdhd", &numbers(&[0, 7, 7, parts, 0, 0])),
            a_box(b"hdlr", &[&[0; 8][..], &kind, &[0; 13]].concat()),
            a_box(b"minf", &stbl),
        ];
        let tkhd = a_box(b"tkhd", &numbers(&[0, 7, 7, id, 0, 0]));
        a_box(b"trak", &[tkhd, a_box(b"mdia", &mdia.concat())].concat())
    }

    /// What a video says that has these `parts` in its `moov` box, and `behind` after that.
    fn rate(parts: &[Vec<u8>], behind: &[u8]) -> Option<u32> {
        of_movie(&parts.concat(), &mut Cursor::new(behind))
    }

    #[test]
    fn a_video_says_for_how_long_its_pictures_are_shown() {
        let of = |parts, runs: &[[u32; 2]]| rate(&[track(1, *b"vide", parts, runs)], &[]);
        assert_eq!(of(30_000, &[[300, 1001]]), Some(29_970));
        assert_eq!(of(24_000, &[[1, 1001], [239, 1001]]), Some(23_976));
        assert_eq!(of(60, &[[2, 1]]), Some(60_000));
        // A phone's, whose pictures aren't all shown for as long.
        assert_eq!(of(600, &[[2, 20], [1, 21], [3, 20]]), Some(29_752));
        // A picture in ten seconds. One alone has no rate, and neither have those that take no time.
        assert_eq!(of(1, &[[6, 10]]), Some(100));
        for runs in [&[[1, 40]][..], &[], &[[5, 0]], &[[0, 5]]] {
            assert_eq!(of(1000, runs), None, "{runs:?}");
        }
    }

    #[test]
    fn a_header_has_longer_dates_in_its_second_version() {
        assert_eq!(behind_the_dates(&numbers(&[0, 7, 7, 600, 9, 9])), Some(600));
        assert_eq!(behind_the_dates(&numbers(&[1 << 24, 0, 7, 0, 7, 600])), Some(600));
        assert_eq!(behind_the_dates(&numbers(&[1 << 24, 0, 7, 0, 7])), None);
        assert_eq!(behind_the_dates(&[]), None);
    }

    #[test]
    fn the_sound_of_a_video_has_no_pictures() {
        let sound = track(1, *b"soun", 44_100, &[[88, 1024]]);
        let pictures = track(2, *b"vide", 12_800, &[[50, 512]]);
        assert_eq!(rate(&[sound.clone(), pictures], &[]), Some(25_000));
        assert_eq!(rate(&[sound], &[]), None);
    }

    #[test]
    fn a_video_in_pieces_says_it_in_the_first() {
        let movie = |usual| {
            let trex = |id, each| a_box(b"trex", &numbers(&[0, id, 1, each, 0, 0]));
            [
                track(1, *b"soun", 48_000, &[]),
                track(2, *b"vide", 15_360, &[]),
                a_box(b"mvex", &[trex(1, 1024), trex(2, usual)].concat()),
            ]
        };
        let piece = |header: &[u32], run: &[u32]| {
            let part = |header: &[u32], run: &[u32]| {
                let inside = [a_box(b"tfhd", &numbers(header)), a_box(b"trun", &numbers(run))];
                a_box(b"traf", &inside.concat())
            };
            let parts = [a_box(b"mfhd", &[0; 8]), part(&[8, 1, 9], &[0, 99]), part(header, run)];
            let around = [a_box(b"sidx", &[0; 44]), a_box(b"mdat", &[0; 9])];
            [&around[0], &a_box(b"moof", &parts.concat()), &around[1]]
                .map(Clone::clone)
                .concat()
        };
        // As the whole video has it, as the piece does, and as each picture does (beside how large it is).
        assert_eq!(rate(&movie(512), &piece(&[0, 2], &[0, 120])), Some(30_000));
        let where_it_is = [0x39, 2, 0, 788, 256, 5, 6];
        assert_eq!(rate(&movie(0), &piece(&where_it_is, &[0, 120])), Some(60_000));
        assert_eq!(rate(&movie(0), &piece(&[0x0A, 2, 1, 256], &[0, 120])), Some(60_000));
        let each = [0x305, 3, 77, 88, 512, 9, 512, 9, 1024, 9];
        assert_eq!(rate(&movie(1), &piece(&[0, 2], &each)), Some(22_500));
        // The piece has none of its pictures, or there is no piece.
        assert_eq!(rate(&movie(512), &piece(&[0, 3], &[0, 120])), None);
        assert_eq!(rate(&movie(512), &[]), None);
    }

    /// An element of a Matroska file that says how long it is in so many `bytes`, or that nobody knows when it is empty.
    fn element(kind: u32, bytes: usize, inside: &[u8]) -> Vec<u8> {
        let known = u64::try_from(inside.len()).unwrap() | (1 << (7 * bytes));
        let long = if inside.is_empty() {
            (1 << (7 * bytes + 1)) - 1
        } else {
            known
        };
        let kind = kind.to_be_bytes();
        let begin = kind.iter().position(|byte| *byte != 0).unwrap();
        [&kind[begin..], &long.to_be_bytes()[8 - bytes..], inside].concat()
    }

    /// A Matroska file with these tracks: of which kind each is, and for how long it shows a picture.
    fn matroska(tracks: &[(u8, Option<u32>)]) -> Vec<u8> {
        let tracks = tracks.iter().map(|(kind, each)| {
            let each = each.map(|each| element(0x0023_E383, 1, &each.to_be_bytes()));
            element(
                0xAE,
                8,
                &[element(0x83, 1, &[*kind]), each.unwrap_or_default()].concat(),
            )
        });
        let parts = [
            element(0x1A45_DFA3, 1, b"head"),
            element(0x1853_8067, 8, &[]),
            element(0xEC, 2, &[0; 300]),
            element(0x1654_AE6B, 4, &tracks.collect::<Vec<_>>().concat()),
            element(0x1F43_B675, 8, &[]),
        ];
        parts.concat()
    }

    #[test]
    fn an_mkv_says_for_how_long_each_picture_is_shown() {
        let of = |tracks: &[_]| of_matroska(&mut Cursor::new(matroska(tracks)));
        assert_eq!(of(&[(1, Some(41_708_333))]), Some(23_976));
        let with_sound = [(2, Some(21_333_333)), (1, Some(16_683_333)), (17, None)];
        assert_eq!(of(&with_sound), Some(59_940));
        for says_none in [&[(1, None), (2, Some(21_333_333))][..], &[(1, Some(0))], &[]] {
            assert_eq!(of(says_none), None, "{says_none:?}");
        }
        // Behind the first pictures they aren't looked for.
        let mut late = matroska(&[(1, Some(40_000_000))]);
        let tracks = [0x16, 0x54, 0xAE, 0x6B];
        let at = late.windows(4).position(|kind| kind == tracks).unwrap();
        late.splice(at..at, element(0x1F43_B675, 1, b"pictures"));
        assert_eq!(of_matroska(&mut Cursor::new(late)), None);
    }

    #[test]
    fn a_file_cut_short_says_nothing_wrong() {
        let whole = matroska(&[(1, Some(40_000_000))]);
        for end in 0..whole.len() {
            let found = of_matroska(&mut Cursor::new(&whole[..end]));
            assert!(matches!(found, None | Some(25_000)), "{end}: {found:?}");
        }
        let movie = track(1, *b"vide", 1000, &[[50, 40]]);
        for end in 0..movie.len() {
            assert_eq!(rate(&[movie[..end].to_vec()], &[]), None, "{end}");
        }
        assert_eq!(of_matroska(&mut Cursor::new(movie)), None, "it is no MKV");
    }
}
