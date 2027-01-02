//! EXIF: what a camera writes into its photos. It is made of directories, and each thing that it says has a number.

use super::bytes::{part, rest};
use super::directories::{Directory, LONGEST, block_in, bytes_in, directory_at, number_in};
use super::source::Source;
use super::texts::{text_of, wide_text};
use glint_num::saturating_u64;
use glint_plugin::fault::Done;

/// The directories of EXIF. A photo needn't have all of them.
#[derive(Clone, Default)]
pub struct Exif {
    /// About the picture and the camera.
    pub main: Option<Directory>,
    /// How it was taken.
    pub shot: Option<Directory>,
    /// Where it was taken.
    pub place: Option<Directory>,
    /// A small copy of the picture.
    pub small: Option<Directory>,
}

/// The numbers of what says where the directories are, how the picture looks, and where else there is something.
pub mod main {
    /// How wide the picture is, and how high.
    pub const WIDTH: u16 = 0x0100;
    /// See [`WIDTH`].
    pub const HEIGHT: u16 = 0x0101;
    /// What the numbers of its pixels stand for.
    pub const COLORS: u16 = 0x0106;
    /// How it is turned to stand upright.
    pub const ORIENTATION: u16 = 0x0112;
    /// Where other pictures are.
    pub const OTHERS: u16 = 0x014a;
    /// What programs say, in two ways.
    pub const XMP: u16 = 0x02bc;
    /// See [`XMP`].
    pub const IPTC: u16 = 0x83bb;
    /// What Photoshop keeps for itself.
    pub const PHOTOSHOP: u16 = 0x8649;
    /// Where the directory is that says how the photo was taken.
    pub const SHOT: u16 = 0x8769;
    /// What the colors are exactly.
    pub const PROFILE: u16 = 0x8773;
    /// Where the directory is that says where it was taken.
    pub const PLACE: u16 = 0x8825;
    /// What only a DNG has.
    pub const DNG_VERSION: u16 = 0xc612;
    /// The size of what is to be seen of a raw picture.
    pub const CROPPED: u16 = 0xc620;
}

/// The same for the directory that says how the photo was taken.
pub mod shot {
    /// Which colors it has.
    pub const COLOR_SPACE: u16 = 0xa001;
    /// How wide the picture is, and how high.
    pub const WIDTH: u16 = 0xa002;
    /// See [`WIDTH`].
    pub const HEIGHT: u16 = 0xa003;
    /// Where a directory is that says more of the colors.
    pub const INTEROPERABILITY: u16 = 0xa005;
    /// What the maker of the camera keeps for itself.
    pub const NOTES: u16 = 0x927c;
}

/// How long the small copy of the picture is, in its directory.
pub const LENGTH_OF_SMALL: u16 = 0x0202;

/// The directory that `directory` leads to with `tag`, if it does.
fn below(directory: Option<&Directory>, tag: u16) -> Done<Option<Directory>> {
    let Some(own) = directory else { return Ok(None) };
    directory_at(&own.block, place_in(directory, tag)?)
}

/// The place that a directory says with `tag`. It is 0 when it doesn't say any.
pub fn place_in(directory: Option<&Directory>, tag: u16) -> Done<u64> {
    Ok(number_in(directory, tag)?.map_or(0, saturating_u64))
}

/// Reads the directories of what begins here. There are none when it isn't EXIF.
pub fn exif_in(source: &Source) -> Done<Option<Exif>> {
    // Only in a JPEG this has to stand before them, but some programs write it into all others, too.
    let is_named = source.read(0, 5)? == b"Exif\0";
    let Some(block) = block_in(&if is_named { source.from(6) } else { source.clone() })? else {
        return Ok(None);
    };
    let main = directory_at(&block, block.first)?;
    let small = match &main {
        Some(main) => directory_at(&block, main.next)?,
        None => None,
    };
    Ok(Some(Exif {
        shot: below(main.as_ref(), main::SHOT)?,
        place: below(main.as_ref(), main::PLACE)?,
        main,
        small,
    }))
}

/// The texts that Windows writes for its own properties of a file.
const OF_WINDOWS: std::ops::RangeInclusive<u16> = 0x9c9b..=0x9c9f;

/// The comment of the person, which has eight letters before it that say how it is written.
const COMMENT: u16 = 0x9286;

/// A text of EXIF. It is empty when there is none.
pub fn exif_text(directory: Option<&Directory>, tag: u16) -> Done<String> {
    let bytes = bytes_in(directory, tag, LONGEST)?;
    if OF_WINDOWS.contains(&tag) {
        return Ok(wide_text(&bytes, true));
    }
    if tag != COMMENT {
        return Ok(text_of(&bytes));
    }
    let (way, text) = (part(&bytes, 0, 8), rest(&bytes, 8));
    if way != b"UNICODE\0" {
        let plain = way
            .strip_prefix(b"ASCII")
            .or_else(|| way.strip_prefix(b"JIS"))
            .unwrap_or(way);
        let is_named = !plain.is_empty() && plain.iter().all(|byte| *byte == 0);
        return Ok(text_of(if is_named { text } else { &bytes }));
    }
    // It should be in the byte order of all else, but some programs always write it in the other one. In most languages the
    // first letter has a zero in one of its two bytes, and that is the greater one.
    let is_little = match text {
        [0, 0, ..] => true,
        [first, second, ..] if *first != 0 && *second != 0 => {
            directory.is_some_and(|directory| directory.block.is_little)
        }
        [_, second, ..] => *second == 0,
        _ => false,
    };
    Ok(wide_text(text, is_little))
}
