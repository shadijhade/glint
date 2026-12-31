//! What a metafile's first bytes say: which kind it is, and how large its picture is. Only read here, nothing is drawn.

use glint_win::gdi::metafile::Frame;

/// How much of a file is read to know how large its picture is.
pub(super) const HEAD: usize = 64 << 10;
/// The header that programs put before an old metafile, as the format has no place for the picture's size.
const PLACEABLE: [u8; 4] = [0xD7, 0xCD, 0xC6, 0x9A];
const PLACEABLE_LENGTH: usize = 22;
/// The header of an old metafile itself.
const HEADER_LENGTH: usize = 18;
/// Points in an inch.
const INCH: f64 = 72.0;
/// No picture is longer than this, in points: a size that says so is a mistake.
const LONGEST: f64 = 200.0 * INCH;
/// A picture without a size whose units are more than this isn't drawn in pixels, but in twentieths of a point, as most
/// programs did.
const MOST_AS_PIXELS: i32 = 2000;

/// What a metafile says of itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Layout {
    pub kind: Kind,
    /// How wide and high its picture is, in points. `None` when only drawing it can tell.
    pub size: Option<(f64, f64)>,
}

/// Which of the two formats it is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// WMF.
    Old {
        /// Where the metafile itself begins, after the header that says how large it is.
        begins: usize,
        /// The part of it that is the picture.
        frame: Option<Frame>,
    },
    /// EMF.
    Enhanced {
        /// It is drawn by GDI+ alone: GDI finds nothing in it.
        is_for_plus: bool,
    },
}

impl Layout {
    /// What the metafile that begins with `head` says of itself. `None` when it is none.
    pub(super) fn of(head: &[u8]) -> Option<Self> {
        enhanced(head).or_else(|| old(head))
    }
}

/// How large a picture is, in points, that is drawn over `frame` and says nothing else.
pub(super) fn guessed(frame: Frame) -> (f64, f64) {
    let is_in_pixels = frame.width.unsigned_abs().max(frame.height.unsigned_abs()) <= MOST_AS_PIXELS.unsigned_abs();
    let units_per_point = if is_in_pixels { 96.0 / INCH } else { 20.0 };
    [frame.width, frame.height]
        .map(|side| f64::from(side.unsigned_abs()) / units_per_point)
        .into()
}

fn old(head: &[u8]) -> Option<Layout> {
    let placed = head.starts_with(&PLACEABLE).then(|| placed(head));
    let begins = if placed.is_some() { PLACEABLE_LENGTH } else { 0 };
    let itself = head.get(begins..)?;
    // In memory or on disk, a header of nine words, of Windows 1 or 3.
    let is_one =
        matches!(word(itself, 0)?, 1 | 2) && word(itself, 2)? == 9 && matches!(word(itself, 4)?, 0x100 | 0x300);
    if !is_one {
        return None;
    }
    if let Some((frame, size)) = placed.flatten() {
        let kind = Kind::Old {
            begins,
            frame: Some(frame),
        };
        return Some(Layout { kind, size: Some(size) });
    }
    let frame = window(itself);
    Some(Layout {
        kind: Kind::Old { begins, frame },
        size: frame.map(guessed).filter(is_size),
    })
}

/// The picture's place and size by the header before an old metafile. `None` where they make no sense.
fn placed(head: &[u8]) -> Option<(Frame, (f64, f64))> {
    let [left, top, right, bottom] = [6, 8, 10, 12].map(|at| signed(head, at));
    let (left, top) = (left?, top?);
    let frame = Frame {
        left,
        top,
        width: right? - left,
        height: bottom? - top,
    };
    let units = f64::from(word(head, 14)?);
    let size = [frame.width, frame.height].map(|side| f64::from(side.unsigned_abs()) / units * INCH);
    is_size(&size.into()).then_some((frame, size.into()))
}

fn is_size(&(width, height): &(f64, f64)) -> bool {
    // A division by zero gives what isn't in it either.
    width > 0.0 && height > 0.0 && width.max(height) <= LONGEST
}

/// The part of an old metafile that its own first records say it draws in.
fn window(itself: &[u8]) -> Option<Frame> {
    const SET_WINDOW_ORG: u16 = 0x020B;
    const SET_WINDOW_EXT: u16 = 0x020C;
    let (mut from, mut size) = (None, None);
    let mut at = HEADER_LENGTH;
    while let (Some(words), Some(function)) = (double(itself, at), word(itself, at + 4)) {
        // Both have what is down before what is across.
        let pair = || Some((signed(itself, at + 8)?, signed(itself, at + 6)?));
        match function {
            SET_WINDOW_ORG => from = from.or_else(pair),
            SET_WINDOW_EXT => size = size.or_else(pair),
            _ => {}
        }
        // The last record has a length of three words, and none is shorter.
        if words < 3 || (from.is_some() && size.is_some()) {
            break;
        }
        at = usize::try_from(words).ok()?.checked_mul(2)?.checked_add(at)?;
    }
    let ((left, top), (width, height)) = (from.unwrap_or_default(), size?);
    (width != 0 && height != 0).then_some(Frame {
        left,
        top,
        width,
        height,
    })
}

fn enhanced(head: &[u8]) -> Option<Layout> {
    if double(head, 0)? != 1 || head.get(40..44)? != b" EMF" {
        return None;
    }
    let [left, top, right, bottom] = [24, 28, 32, 36].map(|at| double(head, at).map(u32::cast_signed));
    // In hundredths of a millimeter.
    let size = [(left?, right?), (top?, bottom?)].map(|(from, to)| (f64::from(to) - f64::from(from)) / 2540.0 * INCH);
    let size: (f64, f64) = size.into();
    Some(Layout {
        kind: Kind::Enhanced {
            is_for_plus: is_for_plus(head).unwrap_or(false),
        },
        size: is_size(&size).then_some(size),
    })
}

/// Whether an enhanced metafile is drawn by GDI+ alone. Its first record says so, in a comment after the header.
fn is_for_plus(head: &[u8]) -> Option<bool> {
    const COMMENT: u32 = 70;
    const HEADER: u16 = 0x4001;
    const FOR_BOTH: u16 = 1;
    let at = usize::try_from(double(head, 4)?).ok()?;
    let comment = head.get(at..)?;
    let is_plus = double(comment, 0)? == COMMENT && comment.get(12..16)? == b"EMF+" && word(comment, 16)? == HEADER;
    Some(is_plus && word(comment, 18)? & FOR_BOTH == 0)
}

fn word(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}

fn signed(bytes: &[u8], at: usize) -> Option<i32> {
    word(bytes, at).map(|word| i32::from(word.cast_signed()))
}

fn double(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}

#[cfg(test)]
mod tests {
    use super::super::testing::{old_file, placeable, record};
    use super::*;
    use proptest::prelude::*;

    fn frame(left: i32, top: i32, width: i32, height: i32) -> Frame {
        Frame {
            left,
            top,
            width,
            height,
        }
    }

    #[test]
    fn the_header_before_an_old_one_says_where_its_picture_is_and_how_large() {
        let file = [placeable([-100, 0, 2780, 1440], 1440), old_file(&[])].concat();
        let layout = Layout::of(&file).unwrap();
        assert_eq!(layout.size, Some((144.0, 72.0)));
        let frame = Some(frame(-100, 0, 2880, 1440));
        assert_eq!(layout.kind, Kind::Old { begins: 22, frame });
    }

    /// A header that makes no sense leaves it to the metafile's own records.
    #[test]
    fn a_header_without_a_size_is_passed_over() {
        let window = [record(0x020B, &[5, 7]), record(0x020C, &[96, 192])];
        for header in [
            placeable([0, 0, 0, 100], 1440),
            placeable([0, 0, 100, 100], 0),
            placeable([0, 0, 30_000, 100], 1),
        ] {
            let layout = Layout::of(&[header, old_file(&window)].concat()).unwrap();
            let frame = Some(frame(7, 5, 192, 96));
            assert_eq!(layout.kind, Kind::Old { begins: 22, frame });
            assert_eq!(layout.size, Some((144.0, 72.0)), "in pixels");
        }
    }

    #[test]
    fn an_old_one_without_a_header_is_as_large_as_its_window() {
        let large = old_file(&[record(0x020C, &[-2880, 1440])]);
        let layout = Layout::of(&large).unwrap();
        assert_eq!(layout.size, Some((72.0, 144.0)), "in twentieths of a point");
        let frame = Some(frame(0, 0, 1440, -2880));
        assert_eq!(layout.kind, Kind::Old { begins: 0, frame });
        let none = Layout::of(&old_file(&[])).unwrap();
        assert_eq!((none.kind, none.size), (Kind::Old { begins: 0, frame: None }, None));
    }

    #[test]
    fn an_enhanced_one_says_its_size_in_its_header() {
        let mut file = vec![0; 88];
        file[0] = 1;
        file[4] = 88;
        file[32..36].copy_from_slice(&2540i32.to_le_bytes());
        file[36..40].copy_from_slice(&5080i32.to_le_bytes());
        file[40..44].copy_from_slice(b" EMF");
        let layout = Layout::of(&file).unwrap();
        assert_eq!(layout.size, Some((72.0, 144.0)));
        assert_eq!(layout.kind, Kind::Enhanced { is_for_plus: false });
        for (flags, is_for_plus) in [(0, true), (1, false)] {
            let mut file = file.clone();
            for part in [70u32, 44, 32] {
                file.extend(part.to_le_bytes());
            }
            file.extend(b"EMF+");
            file.extend(0x4001u16.to_le_bytes());
            file.extend(u16::to_le_bytes(flags));
            assert_eq!(Layout::of(&file).unwrap().kind, Kind::Enhanced { is_for_plus });
        }
    }

    #[test]
    fn what_is_no_metafile_is_none() {
        for bytes in [&b""[..], b"\x89PNG\r\n\x1a\n", &[0; 200], &PLACEABLE, b"%!PS-Adobe-3.0"] {
            assert_eq!(Layout::of(bytes), None);
        }
    }

    proptest! {
        #[test]
        fn any_bytes_are_read_or_refused(
            start in prop::sample::select(vec![old_file(&[]), placeable([0, 0, 9, 9], 96), vec![1, 0, 0, 0]]),
            rest in prop::collection::vec(any::<u8>(), 0..200),
        ) {
            if let Some((width, height)) = Layout::of(&[start, rest].concat()).and_then(|layout| layout.size) {
                prop_assert!(width > 0.0 && height > 0.0 && width.max(height) <= LONGEST);
            }
        }
    }
}
