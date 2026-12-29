//! AVIF pictures, read here where Windows doesn't read them: its codec for them comes with two of Microsoft's
//! extensions, for HEIF and for AV1, which not every PC has. Windows is asked first everywhere, so nothing changes where
//! it reads one.
//!
//! heifer reads them, in Rust without `unsafe`. It is built without what reads HEVC, so a HEIC stays Windows' alone.

use crate::thumbs::{Pixels, smaller};
use heifer::Options;
use std::fs::File;
use std::io::Read as _;
use std::num::NonZero;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Condvar, Mutex, PoisonError};

/// The biggest file that is read. A photo has a few megabytes.
const MOST_BYTES: u64 = 64 << 20;
/// The most pixels a picture is read with, and those have together that are made smaller at the same time ([`Room`]).
const MOST_PIXELS: u64 = 64 << 20;
/// The most memory that a picture's pixels take, with the parts that they are put together from.
const MOST_HELD: u64 = 512 << 20;
/// How many of a file's first bytes are looked at for what it is.
const START: u64 = 256;

/// For all that [`fitted`] reads at the same time, whoever asks for it.
static ROOM: Room = Room::new();

/// All of the picture at `path`, in the colors of a screen (sRGB) and turned as its file says it stands. Of one that moves
/// it is the first picture. None when it isn't an AVIF, has more than [`MOST_PIXELS`], or can't be read.
pub(crate) fn whole(path: &Path) -> Option<Pixels> {
    // Half of the processors: the window goes on being drawn on the others.
    let processors = std::thread::available_parallelism().map_or(4, NonZero::get);
    decoded(&open(path)?, (processors / 2).clamp(1, 8))
}

/// The same, at most `size` pixels on its long side. It is made on the thread that asks and on no other, so that one with
/// a low priority keeps it. A folder's pictures are all asked for at once, so it waits for its turn ([`Room`]), which
/// [`whole`] doesn't: that is what somebody opens.
pub(crate) fn fitted(path: &Path, size: u32) -> Option<Pixels> {
    let file = open(path)?;
    let (width, height) = size_in(&file)?;
    let _place = ROOM.take(u64::from(width) * u64::from(height))?;
    decoded(&file, 1).map(|pixels| smaller(pixels, size))
}

/// How many pixels the picture at `path` has each way, turned as [`whole`] has it. Only what says so is read of its file.
pub(crate) fn size(path: &Path) -> Option<(u32, u32)> {
    size_in(&open(path)?)
}

/// Whether the file at `path` is an AVIF, whatever its name says.
pub(crate) fn is_one(path: &Path) -> bool {
    open(path).is_some()
}

/// How many pixels the picture in `file` has each way, turned as its file says it stands.
fn size_in(file: &File) -> Option<(u32, u32)> {
    let info = unbroken(|| heifer::read_info_reader(file).ok())?;
    Some((info.width, info.height))
}

/// The picture in `file`, which is read on `threads` threads.
fn decoded(file: &File, threads: usize) -> Option<Pixels> {
    let limits = Options::new()
        .with_max_pixels(MOST_PIXELS)
        .with_max_memory_bytes(MOST_HELD)
        .with_max_threads(threads)
        // Colors that can't be converted are shown as they are, which is closer than no picture.
        .with_fallback_to_coded_color(true);
    let picture = unbroken(|| heifer::decode_reader_srgb_rgba8(file, &limits).ok())?;
    Some(Pixels {
        width: picture.width,
        height: picture.height,
        bgra: picture.into_bgra8(),
    })
}

/// The file at `path`, when its first bytes are an AVIF's and it is no bigger than [`MOST_BYTES`].
fn open(path: &Path) -> Option<File> {
    let file = File::open(path).ok()?;
    let mut start = Vec::new();
    (&file).take(START).read_to_end(&mut start).ok()?;
    let is_small = file.metadata().is_ok_and(|about| about.len() <= MOST_BYTES);
    (is_small && says_avif(&start)).then_some(file)
}

/// Whether the file that begins with `start` says it is an AVIF, or one that moves. Its first box lists what it is.
fn says_avif(start: &[u8]) -> bool {
    let Some((length, rest)) = start.split_first_chunk() else {
        return false;
    };
    let length = usize::try_from(u32::from_be_bytes(*length)).unwrap_or(usize::MAX);
    let list = rest.get(..length.saturating_sub(4)).unwrap_or(rest);
    list.strip_prefix(b"ftyp").is_some_and(|brands| {
        let (brands, _) = brands.as_chunks::<4>();
        brands.contains(b"avif") || brands.contains(b"avis")
    })
}

/// What `read` comes to. A file it panics on is one that can't be read: it mustn't take the app down.
fn unbroken<T>(read: impl FnOnce() -> Option<T>) -> Option<T> {
    catch_unwind(AssertUnwindSafe(read)).ok().flatten()
}

/// Lets as many pictures be read at the same time as have [`MOST_PIXELS`] together, so that a folder of large photos takes
/// no more memory than the largest picture.
struct Room {
    /// Held by the one that waits for room: those after it wait behind it, so that small pictures don't go on passing a
    /// large one.
    next: Mutex<()>,
    /// How many pixels those have that are being read.
    taken: Mutex<u64>,
    given_back: Condvar,
}

impl Room {
    const fn new() -> Self {
        Self {
            next: Mutex::new(()),
            taken: Mutex::new(0),
            given_back: Condvar::new(),
        }
    }

    /// Waits until there is room for a picture of `pixels`. None for one that all of it is too small for.
    fn take(&self, pixels: u64) -> Option<Place<'_>> {
        let before = MOST_PIXELS.checked_sub(pixels)?;
        let _next = self.next.lock().unwrap_or_else(PoisonError::into_inner);
        let taken = self.taken.lock().unwrap_or_else(PoisonError::into_inner);
        let waited = self.given_back.wait_while(taken, |taken| *taken > before);
        *waited.unwrap_or_else(PoisonError::into_inner) += pixels;
        Some(Place { room: self, pixels })
    }
}

/// A picture's place in a [`Room`], which is given back when this is dropped.
struct Place<'a> {
    room: &'a Room,
    pixels: u64,
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        *self.room.taken.lock().unwrap_or_else(PoisonError::into_inner) -= self.pixels;
        self.room.given_back.notify_all();
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::Pixels;

    /// A picture of 48 x 32 pixels with a color in each quarter: red, green, blue and yellow, line by line.
    pub(crate) const QUARTERS: &[u8] = include_bytes!("avif/fixtures/quarters.avif");
    /// The same, which says that it is to be turned a quarter to the right.
    pub(super) const TURNED: &[u8] = include_bytes!("avif/fixtures/turned.avif");
    /// The same, with nothing in its right half.
    pub(super) const SEE_THROUGH: &[u8] = include_bytes!("avif/fixtures/see-through.avif");
    /// The same as the first of two pictures. The other one is upside down.
    pub(super) const MOVES: &[u8] = include_bytes!("avif/fixtures/moves.avif");
    /// The words "Glint reads AVIF", black on white.
    pub(crate) const WORDS: &[u8] = include_bytes!("avif/fixtures/words.avif");

    /// How far off the colors may be that Windows' codec gives: it takes no notice of how the file says that they are
    /// written.
    pub(crate) const BY_WINDOWS: u8 = 24;

    /// The colors of the middles of `pixels`' quarters, line by line, each by its first letter, and "?" for one that is
    /// further than `off` from all of them.
    pub(crate) fn quarters(pixels: &Pixels, off: u8) -> String {
        // As they are in the pixels: blue, green and red.
        const COLORS: [(char, [u8; 3]); 4] = [
            ('r', [30, 40, 220]),
            ('g', [60, 160, 30]),
            ('b', [210, 70, 40]),
            ('y', [40, 220, 240]),
        ];
        let [width, height] = [pixels.width, pixels.height].map(|side| usize::try_from(side).unwrap());
        let color_at = |(x, y): (usize, usize)| {
            let at = (height * y / 4) * width + width * x / 4;
            let [seen @ .., _] = pixels.bgra.as_chunks::<4>().0[at];
            let is_seen = |color: [u8; 3]| color.iter().zip(seen).all(|(color, seen)| color.abs_diff(seen) <= off);
            COLORS
                .iter()
                .find(|(_, color)| is_seen(*color))
                .map_or('?', |(name, _)| *name)
        };
        [(1, 1), (3, 1), (1, 3), (3, 3)].map(color_at).iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{MOVES, QUARTERS, SEE_THROUGH, TURNED, quarters};
    use super::*;
    use crate::testing::Scratch;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    #[test]
    fn a_picture_is_read_in_its_colors_and_as_it_stands() {
        let folder = Scratch::new("avif");
        let path = folder.path().join("picture.avif");
        for (file, sides, colors) in [
            (QUARTERS, (48, 32), "rgby"),
            (MOVES, (48, 32), "rgby"),
            (TURNED, (32, 48), "bryg"),
        ] {
            std::fs::write(&path, file).unwrap();
            assert_eq!(size(&path), Some(sides));
            let picture = whole(&path).unwrap();
            assert_eq!((picture.width, picture.height), sides);
            assert_eq!(quarters(&picture, 2), colors);
            assert!(picture.bgra.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255));
            // Smaller, and never larger than it is.
            let small = fitted(&path, 24).unwrap();
            assert_eq!((small.width, small.height), (sides.0 / 2, sides.1 / 2));
            assert_eq!(quarters(&small, 2), colors);
            assert_eq!(fitted(&path, 256), Some(picture));
        }
    }

    #[test]
    fn what_is_see_through_stays_so() {
        let folder = Scratch::new("avif-see-through");
        let path = folder.path().join("picture.avif");
        std::fs::write(&path, SEE_THROUGH).unwrap();
        let picture = whole(&path).unwrap();
        assert!(quarters(&picture, 2).starts_with('r'));
        for (n, [.., alpha]) in picture.bgra.as_chunks::<4>().0.iter().enumerate() {
            assert_eq!(*alpha, if n % 48 < 24 { 255 } else { 0 }, "pixel {n}");
        }
    }

    /// Of the pictures of its family it is the only one that is read here.
    #[test]
    fn a_file_is_an_avif_by_its_first_bytes() {
        let begins = |brands: &[&[u8; 4]]| {
            let length = u32::try_from(8 + 4 * brands.len()).unwrap();
            let list: Vec<u8> = brands.iter().flat_map(|brand| brand.iter().copied()).collect();
            [&length.to_be_bytes()[..], b"ftyp", &list, b"\0\0\0\x08meta"].concat()
        };
        let version = b"\0\0\0\0";
        assert!(says_avif(QUARTERS) && says_avif(MOVES));
        assert!(says_avif(&begins(&[b"mif1", version, b"mif1", b"avif", b"miaf"])));
        assert!(!says_avif(&begins(&[b"heic", version, b"mif1", b"heic"])));
        assert!(!says_avif(&begins(&[b"mp42", version, b"isom"])));
        // Only in its list, not in what comes after that.
        assert!(!says_avif(&[&begins(&[b"heic", version])[..], b"avif"].concat()));
        for start in [
            &b""[..],
            b"\0\0\0",
            b"\0\0\0\x1c",
            b"\0\0\0\x1cftyp",
            b"\0\0\0\x01ftypavif",
            b"\x89PNG\r\n\x1a\n",
        ] {
            assert!(!says_avif(start), "{start:?}");
        }
    }

    #[test]
    fn what_is_no_avif_is_left() {
        let folder = Scratch::new("avif-others");
        let missing = folder.path().join("missing.avif");
        assert!(!is_one(&missing) && whole(&missing).is_none());
        let path = folder.path().join("other.avif");
        std::fs::write(&path, b"\x89PNG\r\n\x1a\n").unwrap();
        assert!(!is_one(&path) && whole(&path).is_none() && size(&path).is_none());
        // One that says it is an AVIF and has a HEIC's picture in it.
        let at = QUARTERS.windows(4).position(|kind| kind == b"av01").unwrap();
        std::fs::write(&path, [&QUARTERS[..at], b"hvc1", &QUARTERS[at + 4..]].concat()).unwrap();
        assert!(whole(&path).is_none());
    }

    /// Neither a file that was cut short nor one with a wrong byte does more than not be read.
    #[test]
    fn a_broken_file_breaks_nothing() {
        let folder = Scratch::new("avif-broken");
        let path = folder.path().join("broken.avif");
        let mut read = 0;
        for at in 0..QUARTERS.len() {
            std::fs::write(&path, &QUARTERS[..at]).unwrap();
            assert!(fitted(&path, 48).is_none(), "cut at {at}");
            let mut wrong = QUARTERS.to_vec();
            wrong[at] ^= 0xFF;
            std::fs::write(&path, wrong).unwrap();
            read += usize::from(size(&path).is_some() && fitted(&path, 48).is_some());
        }
        assert!(read < QUARTERS.len(), "{read} with a wrong byte are read all the same");
        assert!(unbroken(|| -> Option<()> { panic!("on purpose") }).is_none());
    }

    /// A few bytes can say that they are a picture which would take all of the memory.
    #[test]
    fn a_picture_that_says_it_is_too_large_is_left() {
        let folder = Scratch::new("avif-large");
        let path = folder.path().join("large.avif");
        let sides = [48_u32.to_be_bytes(), 32_u32.to_be_bytes()].concat();
        let at = QUARTERS.windows(8).position(|bytes| bytes == sides).unwrap();
        for side in [8_193_u32, 60_000, u32::MAX] {
            let mut large = QUARTERS.to_vec();
            large[at..at + 8].copy_from_slice(&[side.to_be_bytes(), side.to_be_bytes()].concat());
            std::fs::write(&path, large).unwrap();
            assert!(whole(&path).is_none(), "{side}");
        }
    }

    /// What somebody opens doesn't wait for the pictures around it to be made smaller.
    #[test]
    fn a_whole_picture_does_not_wait_for_room() {
        let folder = Scratch::new("avif-room");
        let path = folder.path().join("picture.avif");
        std::fs::write(&path, QUARTERS).unwrap();
        let all = ROOM.take(MOST_PIXELS);
        let (done, is_done) = channel();
        let opened = std::thread::spawn(move || done.send(whole(&path).is_some()).unwrap());
        assert_eq!(is_done.recv_timeout(Duration::from_secs(10)), Ok(true));
        drop(all);
        opened.join().unwrap();
    }

    /// Small pictures are read at the same time. A large one waits for them, and those that come later wait for it.
    #[test]
    fn pictures_have_the_room_in_the_order_that_they_came() {
        static ROOM: Room = Room::new();
        let first = ROOM.take(MOST_PIXELS / 2);
        let second = ROOM.take(MOST_PIXELS / 4);
        let (done, is_done) = channel();
        let ask = |pixels| {
            let done = done.clone();
            std::thread::spawn(move || {
                let place = ROOM.take(pixels);
                done.send((pixels, place.is_some())).unwrap();
            })
        };
        let large = ask(MOST_PIXELS);
        while ROOM.next.try_lock().is_ok() {
            std::thread::yield_now();
        }
        let small = ask(1);
        assert!(is_done.recv_timeout(Duration::from_millis(50)).is_err());
        drop(second);
        assert!(is_done.recv_timeout(Duration::from_millis(50)).is_err());
        drop(first);
        let ended = [(); 2].map(|()| is_done.recv_timeout(Duration::from_secs(10)));
        assert_eq!(ended, [Ok((MOST_PIXELS, true)), Ok((1, true))]);
        large.join().unwrap();
        small.join().unwrap();
        assert_eq!(*ROOM.taken.lock().unwrap(), 0);
        assert!(ROOM.take(MOST_PIXELS + 1).is_none(), "it would wait for ever");
    }
}
