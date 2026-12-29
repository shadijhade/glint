//! Where a file has its icons, and which picture of one is shown at a size. Programs and libraries are read as the files
//! they are: nothing of them is loaded, and none of their code runs.
//!
//! An icon is several pictures of one thing, each drawn for a size. An icon file (`.ico`) lists them at its start, and so
//! does a pointer (`.cur`). An animated pointer (`.ani`) has a file of either kind in it for each of its pictures. A program
//! has them among its resources, which are in a tree: by type, by name, then by language. An app from the Store has each in
//! a file of its own, a PNG.

use super::picture::{decoded, decoded_pointer};
use crate::thumbs::{Pixels, smaller};
use std::cmp::Reverse;
use std::io::{self, Cursor, Read, Seek, SeekFrom};

/// The types of resource an icon is made of: its pictures, each on its own, and the list of them.
const PICTURE: u32 = 3;
const ICON: u32 = 14;

/// Set in what a resource directory's entry leads to when that is another directory.
const DIRECTORY: u32 = 1 << 31;

/// The most bytes that are read of an icon's list of pictures, and of one picture: more than any takes.
const MOST_LISTED: u32 = 64 << 10;
const MOST_IN_PICTURE: u32 = 8 << 20;

/// How many of an icon's pictures are tried, the best one first, when there are some that can't be read.
const TRIES: usize = 3;

/// How many parts of an animated pointer are passed over to its first picture: it has five kinds of them.
const MOST_PARTS: usize = 32;

/// Why a file's icon can't be read.
#[derive(Debug, thiserror::Error)]
pub(super) enum Error {
    #[error(transparent)]
    Io(io::Error),
    /// It ends before what it says is in it, or leads nowhere.
    #[error("the file's icons are broken")]
    Broken,
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            Error::Broken
        } else {
            Error::Io(error)
        }
    }
}

/// One of the things of a kind in a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Which {
    /// By its place, from 0 on. A program's first icon is the one it is shown by.
    Place(usize),
    /// By its resource's ID.
    Id(u32),
}

impl From<i32> for Which {
    /// As shortcuts say it: a place, or below 0 an ID.
    fn from(index: i32) -> Self {
        usize::try_from(index).map_or_else(|_| Which::Id(index.unsigned_abs()), Which::Place)
    }
}

/// Icon `which` of the program, library, icon file, pointer or PNG `file`, at most `size` pixels on its long side. It is
/// never made larger than it is. `None` when the file has no such icon.
///
/// # Errors
///
/// When the file can't be read, or is broken.
pub(super) fn read(mut file: impl Read + Seek, which: Which, size: u32) -> Result<Option<Pixels>, Error> {
    match array::<6>(&mut file, 0)? {
        [b'M', b'Z', ..] => {
            let Some(mut program) = Program::open(file)? else {
                return Ok(None);
            };
            let Some(list) = program.resource(ICON, which, MOST_LISTED)? else {
                return Ok(None);
            };
            shown(&list, size, decoded, |picture: [u8; 14]| {
                let id = number(&picture[12..]);
                program.resource(PICTURE, Which::Id(id), MOST_IN_PICTURE)
            })
        }
        // These have the one icon.
        [0, 0, 1 | 2, 0, ..] => of_icon_file(file, size),
        [b'R', b'I', b'F', b'F', ..] => match first_of_animated(&mut file)? {
            Some(first) if matches!(first[..], [0, 0, 1 | 2, 0, ..]) => of_icon_file(Cursor::new(first), size),
            _ => Ok(None),
        },
        [0x89, b'P', b'N', b'G', ..] => {
            let mut picture = Vec::new();
            file.seek(SeekFrom::Start(0))?;
            file.take(MOST_IN_PICTURE.into()).read_to_end(&mut picture)?;
            Ok(decoded(&picture).map(|pixels| smaller(pixels, size)))
        }
        _ => Ok(None),
    }
}

/// What is shown at `size` of the one icon in `file`, an icon file or a pointer.
///
/// # Errors
///
/// When the file can't be read, or is broken.
fn of_icon_file(mut file: impl Read + Seek, size: u32) -> Result<Option<Pixels>, Error> {
    let [_, _, kind, _, count @ ..] = array::<6>(&mut file, 0)?;
    let mut list = bytes(&mut file, 0, 6 + number(&count) * 16)?;
    let decoded = if kind == 2 {
        // It says where it points where an icon says how many colors a picture has. Without that, the one with the most
        // bytes is taken for the one with the most colors.
        for picture in list[6..].as_chunks_mut::<16>().0 {
            picture[4..8].fill(0);
        }
        decoded_pointer
    } else {
        decoded
    };
    shown(&list, size, decoded, |picture: [u8; 16]| {
        let len = number(&picture[8..12]).min(MOST_IN_PICTURE);
        bytes(&mut file, number(&picture[12..]).into(), len).map(Some)
    })
}

/// The first picture of the animated pointer `file`, which is a file of its own. `None` when it is something else that is
/// laid out in the same parts (RIFF), such as a sound or a film.
///
/// # Errors
///
/// When the file can't be read, or has no picture.
fn first_of_animated(file: &mut (impl Read + Seek)) -> Result<Option<Vec<u8>>, Error> {
    if array::<4>(file, 8)? != *b"ACON" {
        return Ok(None);
    }
    let mut at = 12;
    for _ in 0..MOST_PARTS {
        let [name @ .., a, b, c, d] = array::<8>(file, at)?;
        let len = number(&[a, b, c, d]);
        match &name {
            // The first picture follows the head of the list of them.
            b"LIST" if array::<4>(file, at + 8)? == *b"fram" => at += 12,
            b"icon" => return bytes(file, at + 8, len.min(MOST_IN_PICTURE)).map(Some),
            // Each part takes an even number of bytes.
            _ => at += 8 + u64::from(len).next_multiple_of(2),
        }
    }
    Err(Error::Broken)
}

/// The picture to show at `size` of the icon that `list` is of, `N` bytes for each of its pictures, which `read` gives
/// the bytes of and `decoded` the pixels.
///
/// # Errors
///
/// When the file can't be read, or the list ends too soon.
fn shown<const N: usize>(
    list: &[u8],
    size: u32,
    decoded: fn(&[u8]) -> Option<Pixels>,
    mut read: impl FnMut([u8; N]) -> Result<Option<Vec<u8>>, Error>,
) -> Result<Option<Pixels>, Error> {
    let (head, pictures) = list.split_at_checked(6).ok_or(Error::Broken)?;
    let mut pictures = pictures.as_chunks::<N>().0.to_vec();
    pictures.truncate(usize::try_from(number(&head[4..])).unwrap_or(usize::MAX));
    pictures.sort_by_key(|picture| rank(picture, size));
    for picture in pictures.into_iter().take(TRIES) {
        match read(picture) {
            Ok(Some(bytes)) => {
                if let Some(pixels) = decoded(&bytes) {
                    return Ok(Some(smaller(pixels, size)));
                }
            }
            Ok(None) | Err(Error::Broken) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}

/// What an icon's pictures are sorted by to have the best one for `size` first: one drawn for about that size; or the
/// smallest of those at least twice as large, which is sharp when it is made smaller; or the largest. Of those of one
/// size, the one with the most colors.
fn rank(picture: &[u8], size: u32) -> impl Ord + use<> {
    let pixels = |byte: u8| if byte == 0 { 256 } else { u32::from(byte) };
    let long = pixels(picture[0]).max(pixels(picture[1]));
    let by_size = if long <= size && long * 8 >= size * 7 {
        (0, size - long)
    } else if long >= size * 2 {
        (1, long)
    } else {
        (2, u32::MAX - long)
    };
    (
        by_size,
        Reverse(number(&picture[6..8])),
        Reverse(number(&picture[8..12])),
    )
}

/// A program's or a library's file.
struct Program<R> {
    file: R,
    /// Which of its file's bytes are loaded where.
    sections: Vec<Section>,
    /// Where its resources are once it is loaded.
    resources: u32,
}

/// A stretch of a program's file.
struct Section {
    /// Where it is once the program is loaded.
    address: u32,
    len: u32,
    /// Where it is in the file.
    at: u32,
}

impl<R: Read + Seek> Program<R> {
    /// Finds the resources of the program `file`. `None` when it has none, or is of a kind older than Windows NT.
    ///
    /// # Errors
    ///
    /// When the file can't be read, or ends too soon.
    fn open(mut file: R) -> Result<Option<Self>, Error> {
        let start = u64::from(u32::from_le_bytes(array(&mut file, 0x3C)?));
        let head: [u8; 26] = array(&mut file, start)?;
        // Addresses in what follows take 4 bytes or 8, so what is after them has two places.
        let directories = match number(&head[24..]) {
            0x10B => 96,
            0x20B => 112,
            _ => return Ok(None),
        };
        let (count, len) = (number(&head[6..8]), number(&head[20..22]));
        if !head.starts_with(b"PE\0\0") || len < directories + 24 {
            return Ok(None);
        }
        let rest = start + 24;
        // The resources are the third of the directories, 8 bytes each.
        let resources = u32::from_le_bytes(array(&mut file, rest + u64::from(directories) + 16)?);
        if resources == 0 {
            return Ok(None);
        }
        let table = bytes(&mut file, rest + u64::from(len), count * 40)?;
        let (table, _) = table.as_chunks::<40>();
        let section = |section: &[u8; 40]| Section {
            address: number(&section[12..16]),
            len: number(&section[8..12]).max(number(&section[16..20])),
            at: number(&section[20..24]),
        };
        Ok(Some(Program {
            file,
            sections: table.iter().map(section).collect(),
            resources,
        }))
    }

    /// Where in the file the byte is that is at `address` once the program is loaded.
    ///
    /// # Errors
    ///
    /// When there is none.
    fn offset(&self, address: u64) -> Result<u64, Error> {
        let within = |section: &Section| {
            let into = address.checked_sub(section.address.into())?;
            (into < section.len.into()).then(|| u64::from(section.at) + into)
        };
        self.sections.iter().find_map(within).ok_or(Error::Broken)
    }

    /// Resource `which` of the type `kind`, in the first language there is. `None` when there is no such one.
    ///
    /// # Errors
    ///
    /// When the file can't be read, leads nowhere, or says that the resource has more than `most` bytes.
    fn resource(&mut self, kind: u32, which: Which, most: u32) -> Result<Option<Vec<u8>>, Error> {
        let mut next = DIRECTORY;
        for which in [Which::Id(kind), which, Which::Place(0)] {
            if next & DIRECTORY == 0 {
                return Err(Error::Broken);
            }
            let Some(found) = self.entry(next & !DIRECTORY, which)? else {
                return Ok(None);
            };
            next = found;
        }
        let at = self.offset(u64::from(self.resources) + u64::from(next))?;
        let data: [u8; 8] = array(&mut self.file, at)?;
        let (address, len) = (number(&data[..4]), number(&data[4..]));
        if len > most {
            return Err(Error::Broken);
        }
        let at = self.offset(address.into())?;
        bytes(&mut self.file, at, len).map(Some)
    }

    /// What entry `which` leads to of the resource directory at `directory`, counted from where the resources begin.
    ///
    /// # Errors
    ///
    /// When the file can't be read, or has no directory there.
    fn entry(&mut self, directory: u32, which: Which) -> Result<Option<u32>, Error> {
        let at = self.offset(u64::from(self.resources) + u64::from(directory))?;
        let head: [u8; 16] = array(&mut self.file, at)?;
        // Those with a name, which an ID never equals, come before those with an ID.
        let count = number(&head[12..14]) + number(&head[14..]);
        let entries = bytes(&mut self.file, at + 16, count * 8)?;
        let (entries, _) = entries.as_chunks::<8>();
        let found = match which {
            Which::Place(place) => entries.get(place),
            Which::Id(id) => entries.iter().find(|entry| number(&entry[..4]) == id),
        };
        Ok(found.map(|entry| number(&entry[4..])))
    }
}

/// The number that `bytes`, four at the most, are, the lowest byte first.
fn number(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .rev()
        .fold(0, |number, &byte| (number << 8) | u32::from(byte))
}

/// The `N` bytes of `file` from `at` on.
///
/// # Errors
///
/// When the file can't be read, or ends before.
fn array<const N: usize>(file: &mut (impl Read + Seek), at: u64) -> Result<[u8; N], Error> {
    file.seek(SeekFrom::Start(at))?;
    let mut bytes = [0; N];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// The `len` bytes of `file` from `at` on. No more memory is taken than the file has bytes there.
///
/// # Errors
///
/// When the file can't be read, or ends before.
fn bytes(file: &mut (impl Read + Seek), at: u64, len: u32) -> Result<Vec<u8>, Error> {
    file.seek(SeekFrom::Start(at))?;
    let mut bytes = Vec::new();
    let read = file.take(len.into()).read_to_end(&mut bytes)?;
    if u32::try_from(read) == Ok(len) {
        Ok(bytes)
    } else {
        Err(Error::Broken)
    }
}

#[cfg(test)]
pub(super) mod testing {
    use super::{DIRECTORY, ICON, PICTURE};

    /// One picture of an icon: its side, 0 for 256, how many bits a pixel it says it has, and its bytes.
    pub(crate) type Picture = (u8, u16, Vec<u8>);

    /// What an icon says of `picture` in its list, which ends in `last`.
    fn listed((side, depth, bytes): &Picture, last: &[u8]) -> Vec<u8> {
        let mut entry = vec![*side, *side, 0, 0, 1, 0];
        entry.extend(depth.to_le_bytes());
        entry.extend(u32::try_from(bytes.len()).expect("it is small").to_le_bytes());
        entry.extend(last);
        entry
    }

    /// An icon file of `pictures`.
    pub(crate) fn icon_file(pictures: &[Picture]) -> Vec<u8> {
        let count = u8::try_from(pictures.len()).expect("there are few");
        let mut file = vec![0, 0, 1, 0, count, 0];
        let mut at = file.len() + pictures.len() * 16;
        for picture in pictures {
            file.extend(listed(picture, &u32::try_from(at).expect("it is small").to_le_bytes()));
            at += picture.2.len();
        }
        file.extend(pictures.iter().flat_map(|(_, _, bytes)| bytes));
        file
    }

    /// A pointer of `pictures`, each with where it points.
    pub(crate) fn pointer(pictures: &[(Picture, (u8, u8))]) -> Vec<u8> {
        let of: Vec<Picture> = pictures.iter().map(|(picture, _)| picture.clone()).collect();
        let mut file = icon_file(&of);
        file[2] = 2;
        for ((_, (x, y)), listed) in pictures.iter().zip(file[6..].as_chunks_mut::<16>().0) {
            listed[4..8].copy_from_slice(&[*x, 0, *y, 0]);
        }
        file
    }

    /// An animated pointer of `pictures`, each a file.
    pub(crate) fn animated(pictures: &[&[u8]]) -> Vec<u8> {
        let part = |name: &[u8; 4], bytes: &[u8]| {
            let mut part = name.to_vec();
            part.extend(u32::try_from(bytes.len()).expect("it is small").to_le_bytes());
            part.extend(bytes);
            part.resize(part.len().next_multiple_of(2), 0);
            part
        };
        let mut frames = b"fram".to_vec();
        frames.extend(pictures.iter().flat_map(|picture| part(b"icon", picture)));
        // It is called by an odd number of letters.
        let about = [b"INFO".to_vec(), part(b"INAM", b"Fox")].concat();
        let parts = [
            b"ACON".to_vec(),
            part(b"LIST", &about),
            part(b"anih", &[0; 36]),
            part(b"LIST", &frames),
        ];
        part(b"RIFF", &parts.concat())
    }

    /// A program with `icons`, each its resource's ID and its pictures. Its addresses take 8 bytes if it is `wide`.
    pub(crate) fn program(wide: bool, icons: &[(u32, &[Picture])]) -> Vec<u8> {
        let (mut pictures, mut lists) = (Vec::new(), Vec::new());
        for (id, of) in icons {
            let count = u8::try_from(of.len()).expect("there are few");
            let mut list = vec![0, 0, 1, 0, count, 0];
            for picture in *of {
                let id = u16::try_from(pictures.len() + 1).expect("there are few");
                list.extend(listed(picture, &id.to_le_bytes()));
                pictures.push((u32::from(id), picture.2.clone()));
            }
            lists.push((*id, list));
        }
        with_resources(wide, &[(PICTURE, pictures), (ICON, lists)])
    }

    /// A resource: its ID and its bytes.
    type Resource = (u32, Vec<u8>);

    /// A program with `resources`, by their types.
    pub(crate) fn with_resources(wide: bool, resources: &[(u32, Vec<Resource>)]) -> Vec<u8> {
        /// Where the resources are in the file, and once it is loaded.
        const AT: usize = 0x200;
        const ADDRESS: usize = 0x3000;
        let number = |n: usize| u32::try_from(n).expect("it is small").to_le_bytes();
        // A directory of `entries`, each an ID and what it leads to.
        let directory = |entries: &[(u32, u32)]| {
            let mut bytes = vec![0; 14];
            bytes.extend(u16::try_from(entries.len()).expect("there are few").to_le_bytes());
            for (id, next) in entries {
                bytes.extend(id.to_le_bytes());
                bytes.extend(next.to_le_bytes());
            }
            bytes
        };
        let all: Vec<&Resource> = resources.iter().flat_map(|(_, of)| of).collect();
        // First the directory of the types, then one for each, then those of the languages, then where the bytes are,
        // and then the bytes.
        let types = 16 + resources.len() * 8;
        let languages = types + resources.len() * 16 + all.len() * 8;
        let places = languages + all.len() * 24;
        let leads = |at: usize| u32::try_from(at).expect("it is small") | DIRECTORY;
        let (mut section, mut middle, mut before) = (Vec::new(), Vec::new(), 0);
        let mut first = Vec::new();
        for (kind, of) in resources {
            first.push((*kind, leads(types + middle.len())));
            let entries: Vec<(u32, u32)> = (before..)
                .zip(of)
                .map(|(n, (id, _))| (*id, leads(languages + n * 24)))
                .collect();
            middle.extend(directory(&entries));
            before += of.len();
        }
        section.extend(directory(&first));
        section.extend(middle);
        for n in 0..all.len() {
            let place = u32::try_from(places + n * 16).expect("it is small");
            section.extend(directory(&[(1033, place)]));
        }
        let mut at = places + all.len() * 16;
        for (_, bytes) in &all {
            section.extend(number(ADDRESS + at));
            section.extend(number(bytes.len()));
            section.extend([0; 8]);
            at += bytes.len();
        }
        section.extend(all.iter().flat_map(|(_, bytes)| bytes));

        let directories = if wide { 112 } else { 96 };
        let mut file = b"MZ".to_vec();
        file.resize(0x3C, 0);
        file.extend(number(0x40));
        file.extend(b"PE\0\0\x64\x86\x01\0");
        file.extend([0; 12]);
        file.extend(u16::try_from(directories + 16 * 8).expect("it is small").to_le_bytes());
        file.extend([0; 2]);
        let optional = file.len();
        file.extend(if wide { [0x0B, 2] } else { [0x0B, 1] });
        file.resize(optional + directories + 16, 0);
        file.extend(number(ADDRESS));
        file.extend(number(section.len()));
        file.resize(optional + directories + 16 * 8, 0);
        file.extend(b".rsrc\0\0\0");
        for field in [section.len(), ADDRESS, section.len(), AT] {
            file.extend(number(field));
        }
        file.resize(AT, 0);
        file.extend(section);
        file
    }
}

#[cfg(test)]
mod tests {
    use super::super::picture::testing::{bitmap, png};
    use super::testing::{Picture, animated, icon_file, pointer, program, with_resources};
    use super::*;
    use proptest::prelude::*;
    use std::io::Cursor;

    const RED: [u8; 4] = [255, 0, 0, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];

    /// A picture of one color, a PNG from 256 pixels on and a bitmap below, as icons have them.
    fn picture(side: u32, depth: u16, rgba: [u8; 4]) -> Picture {
        let [red, green, blue, alpha] = rgba;
        let bytes = if side >= 256 {
            png(side, rgba)
        } else {
            let pixels = usize::try_from(side * side).expect("it is small");
            let mask = usize::try_from(side.div_ceil(32) * 4 * side).expect("it is small");
            bitmap(
                (side, side),
                32,
                &[],
                &[blue, green, red, alpha].repeat(pixels),
                &vec![0; mask],
            )
        };
        (u8::try_from(side).unwrap_or(0), depth, bytes)
    }

    /// What is shown of icon `which` of `file` at `size`: its width and the color of its first pixel.
    fn look(file: &[u8], which: Which, size: u32) -> Option<(u32, [u8; 4])> {
        let pixels = read(Cursor::new(file), which, size).expect("it is read")?;
        assert_eq!(pixels.width, pixels.height);
        let [blue, green, red, alpha] = pixels.bgra.as_chunks::<4>().0[0];
        Some((pixels.width, [red, green, blue, alpha]))
    }

    #[test]
    fn a_picture_is_the_one_icon_of_its_file() {
        let file = png(256, RED);
        assert_eq!(look(&file, 0.into(), 48), Some((48, RED)));
        assert_eq!(
            look(&png(32, GREEN), 0.into(), 48),
            Some((32, GREEN)),
            "it is never made larger"
        );
        assert_eq!(look(&file[..40], 0.into(), 48), None, "it ends too soon");
    }

    #[test]
    fn a_programs_icons_are_found_by_place_and_by_id() {
        for wide in [false, true] {
            let file = program(wide, &[(2, &[picture(32, 32, RED)]), (107, &[picture(32, 32, GREEN)])]);
            assert_eq!(look(&file, 0.into(), 32), Some((32, RED)));
            assert_eq!(look(&file, 1.into(), 32), Some((32, GREEN)));
            assert_eq!(look(&file, (-107).into(), 32), Some((32, GREEN)));
            assert_eq!(look(&file, 2.into(), 32), None);
            assert_eq!(look(&file, (-3).into(), 32), None);
            assert_eq!(look(&file, i32::MIN.into(), 32), None);
        }
    }

    #[test]
    fn what_has_no_icons_has_none() {
        // A program with other resources, and one without any.
        let version = with_resources(true, &[(16, vec![(1, vec![1, 2, 3])])]);
        assert_eq!(look(&version, 0.into(), 32), None);
        let mut bare = version.clone();
        bare[0x40 + 24 + 112 + 16..][..4].fill(0);
        assert_eq!(look(&bare, 0.into(), 32), None);
        // One for 16-bit Windows, and other files.
        let mut old = version;
        old[0x40..0x44].copy_from_slice(b"NE\0\0");
        assert_eq!(look(&old, 0.into(), 32), None);
        assert_eq!(look(b"no program at all", 0.into(), 32), None);
        // A film, and an animated pointer whose pictures are no files of their own.
        assert_eq!(look(b"RIFF\x04\0\0\0AVI ", 0.into(), 32), None);
        assert_eq!(look(&animated(&[b"a bitmap"]), 0.into(), 32), None);
    }

    /// Issue #147.
    #[test]
    fn a_pointer_is_shown_by_its_picture_for_the_size_wherever_it_points() {
        // The smallest picture points the furthest down, which an icon would say of the one with the most colors.
        let one = pointer(&[(picture(32, 0, RED), (5, 7)), (picture(128, 0, GREEN), (0, 1))]);
        assert_eq!(look(&one, 0.into(), 128), Some((128, GREEN)));
        assert_eq!(look(&one, 0.into(), 32), Some((32, RED)));
        // Of two of one size, the one with more colors has more bytes.
        let few = bitmap((32, 32), 8, &[[0, 0, 255, 0]], &[0; 32 * 32], &[0; 4 * 32]);
        let both = pointer(&[((32, 0, few), (0, 0)), (picture(32, 0, GREEN), (0, 0))]);
        assert_eq!(look(&both, 0.into(), 32), Some((32, GREEN)));

        // The first of an animated one's stands for it, after the parts that say what it is called and how it plays.
        let green = pointer(&[(picture(32, 0, GREEN), (0, 0))]);
        let moves = animated(&[&one, &green]);
        assert_eq!(look(&moves, 0.into(), 32), Some((32, RED)));
        for len in [10, 40, moves.len() - green.len() - one.len()] {
            let cut = read(Cursor::new(&moves[..len]), 0.into(), 32);
            assert!(matches!(cut, Err(Error::Broken)), "{len}");
        }
    }

    #[test]
    fn an_icon_is_shown_by_its_picture_for_the_size() {
        /// Tells the sizes apart: a color for each.
        fn of(side: u32) -> [u8; 4] {
            let shade = u8::try_from(side.min(255)).expect("it is a byte");
            [shade, 0, 0, 255]
        }
        let sizes = |sides: &[u32]| {
            let pictures: Vec<Picture> = sides.iter().map(|&side| picture(side, 32, of(side))).collect();
            icon_file(&pictures)
        };
        let usual = sizes(&[256, 48, 32, 16]);
        for (size, from) in [
            (16, 16),
            (32, 32),
            (48, 48),
            (256, 256),
            (20, 48),
            (24, 48),
            (64, 256),
            (188, 256),
        ] {
            assert_eq!(look(&usual, 0.into(), size), Some((size, of(from))), "at {size}");
        }
        // One that is a little smaller is shown as it is, and none is ever made larger.
        assert_eq!(look(&sizes(&[256, 60]), 0.into(), 64), Some((60, of(60))));
        assert_eq!(look(&usual, 0.into(), 512), Some((256, of(256))));
        assert_eq!(look(&sizes(&[16, 32]), 0.into(), 48), Some((32, of(32))));
    }

    #[test]
    fn the_picture_with_the_most_colors_is_shown_and_one_that_cannot_be_read_is_not() {
        let dull = picture(32, 4, GREEN);
        let file = icon_file(&[dull.clone(), picture(32, 32, RED), picture(32, 8, GREEN)]);
        assert_eq!(look(&file, 0.into(), 32), Some((32, RED)));
        let broken = (32, 32, vec![7; 500]);
        assert_eq!(
            look(&icon_file(&[dull, broken.clone()]), 0.into(), 32),
            Some((32, GREEN))
        );
        assert_eq!(look(&icon_file(&[broken]), 0.into(), 32), None);
    }

    /// A program and an icon file, each with an icon of two pictures.
    fn both() -> [Vec<u8>; 2] {
        let pictures = [picture(16, 32, RED), picture(32, 32, GREEN)];
        [program(true, &[(1, &pictures)]), icon_file(&pictures)]
    }

    #[test]
    fn a_file_that_is_cut_off_is_broken_or_shows_what_is_left() {
        for file in both() {
            for len in (0..file.len()).step_by(7) {
                match read(Cursor::new(&file[..len]), Which::Place(0), 32) {
                    Err(Error::Broken) | Ok(None) => {}
                    Ok(Some(pixels)) => assert_eq!(pixels.width, 16, "the smaller one comes first, at {len}"),
                    Err(Error::Io(error)) => panic!("{error} at {len}"),
                }
            }
        }
    }

    #[test]
    fn directories_that_lead_in_a_circle_are_left() {
        let mut file = both()[0].clone();
        // Every type leads back to the types.
        for entry in 0..2 {
            let at = 0x200 + 16 + entry * 8 + 4;
            file[at..at + 4].copy_from_slice(&DIRECTORY.to_le_bytes());
        }
        assert!(matches!(
            read(Cursor::new(file), Which::Place(0), 32),
            Err(Error::Broken)
        ));
    }

    proptest! {
        /// A broken file has no icon, or another: it never ends Glint, or takes more memory than it has bytes.
        #[test]
        fn a_file_with_wrong_bytes_is_read_to_its_end(
            which in any::<i32>(),
            size in 16_u32..=1024,
            wrong in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..12),
            heads_only in any::<bool>(),
        ) {
            for mut file in both() {
                // The bytes that say where things are, or any.
                let most = if heads_only { 0x300 } else { file.len() };
                for (at, byte) in &wrong {
                    file[at.index(most)] = *byte;
                }
                let _ = read(Cursor::new(file), which.into(), size);
            }
        }
    }
}
