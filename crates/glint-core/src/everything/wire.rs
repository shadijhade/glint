//! What is said on Everything's pipe, byte by byte.
//!
//! Every message is a code and the length of what follows it, both 32 bits. An answer comes as one message with [`DONE`],
//! or as several with [`MORE`] and a last one with [`DONE`]; any other code is a refusal. Numbers are little-endian, and
//! texts are UTF-8 with their length before them. This is the protocol of Everything 1.5, as voidtools' own SDK for it
//! speaks it (`Everything3.c` in `github.com/voidtools/everything_sdk3`).

use glint_index::wtf8;
use std::ffi::OsString;

/// More of the answer follows.
pub(super) const MORE: u32 = 100;
/// The answer ends with this.
pub(super) const DONE: u32 = 200;
/// Everything knows nothing of what was asked about.
pub(super) const NOT_FOUND: u32 = 404;

/// The length of a message's head.
pub(super) const HEAD: usize = 8;

/// Says that the lengths in a search are 64 bits wide, in the question and in the answer.
const WIDE: u32 = 0x4000;
/// Says that the answer has the size of all that was found in its head.
const TOTAL_SIZE: u32 = 0x800;
/// Says that a result is a folder.
const FOLDER: u8 = 1;

/// The longest path that Windows has, in bytes: 32,767 characters of up to three bytes each.
const LONGEST_PATH: usize = 32_767 * 3;
/// The most orders and properties that the head of an answer can speak of: each is there because it was asked for.
const MOST_IN_HEAD: usize = 64;

/// What can be asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(super) enum Ask {
    /// The first number of its version.
    Major = 1,
    /// The second one.
    Minor = 2,
    /// The third one.
    Revision = 3,
    /// The last one.
    Build = 4,
    /// The files that match a text ([`search`]).
    Search = 7,
    /// Whether it has read its index.
    IsLoaded = 8,
    /// Whether it has a property of every file in its index.
    IsIndexed = 9,
    /// The size of a folder, by its path. All ones when it doesn't know.
    FolderSize = 18,
    /// The attributes of a file or folder, by its path.
    Attributes = 19,
}

/// What Everything knows of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(super) enum Property {
    /// Its name.
    Name = 0,
    /// Its size.
    Size = 2,
    /// When it was last written.
    Modified = 5,
    /// Its attributes.
    Attributes = 8,
    /// Its whole path.
    Path = 240,
}

impl Property {
    fn of(id: u32) -> Option<Self> {
        [Self::Name, Self::Size, Self::Modified, Self::Attributes, Self::Path]
            .into_iter()
            .find(|property| *property as u32 == id)
    }
}

/// How a property is written in a result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Text,
    Half,
    Whole,
}

impl Kind {
    /// The kind called `kind`. Only those that the properties here have are known.
    fn of(kind: u8) -> Option<Self> {
        match kind {
            // A text of its own, and one that the index keeps for a name, a folder, or either.
            8 | 10 | 14 | 15 => Some(Self::Text),
            3 => Some(Self::Half),
            5 => Some(Self::Whole),
            _ => None,
        }
    }
}

/// A message that asks `ask` about `data`. `None` when that is too long for one.
pub(super) fn message(ask: Ask, data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(HEAD + data.len());
    out.extend((ask as u32).to_le_bytes());
    out.extend(u32::try_from(data.len()).ok()?.to_le_bytes());
    out.extend(data);
    Some(out)
}

/// The code and the length in the head of a message.
pub(super) fn head(bytes: [u8; HEAD]) -> (u32, u32) {
    let mut halves = bytes.as_chunks().0.iter().map(|half| u32::from_le_bytes(*half));
    (halves.next().unwrap_or_default(), halves.next().unwrap_or_default())
}

/// What [`Ask::Search`] is asked about: all that matches `text`, by name, each with these `properties`.
pub(super) fn search(text: &str, properties: &[Property]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(WIDE.to_le_bytes());
    put_length(&mut out, text.len());
    out.extend(text.as_bytes());
    // From the first one on, all of them.
    out.extend(0_u64.to_le_bytes());
    out.extend(u64::MAX.to_le_bytes());
    let mut put = |properties: &[Property]| {
        put_length(&mut out, properties.len());
        for property in properties {
            out.extend((*property as u32).to_le_bytes());
            // Upward, or as it is.
            out.extend(0_u32.to_le_bytes());
        }
    };
    put(&[Property::Name]);
    put(properties);
    out
}

/// Writes a length: in one byte, or behind a byte of ones in two, or behind those in four.
fn put_length(out: &mut Vec<u8>, length: usize) {
    const BYTE: usize = 0xff;
    const TWO: usize = 0xffff;
    if let Some(short) = u8::try_from(length).ok().filter(|&short| short != u8::MAX) {
        out.push(short);
        return;
    }
    out.push(u8::MAX);
    let rest = length - BYTE;
    if let Some(short) = u16::try_from(rest).ok().filter(|&short| short != u16::MAX) {
        out.extend(short.to_le_bytes());
        return;
    }
    out.extend(u16::MAX.to_le_bytes());
    // Nothing that is asked is as long as four bytes can say: a message couldn't hold it.
    out.extend(u32::try_from(rest - TWO).unwrap_or(u32::MAX).to_le_bytes());
}

/// Why something couldn't be read from the bytes of an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Unread {
    /// The rest of it hasn't come yet.
    Short,
    /// It isn't what was asked for.
    Wrong,
}

/// The bytes of an answer, read from the front.
#[derive(Clone, Copy, Debug)]
pub(super) struct Bytes<'a>(pub(super) &'a [u8]);

impl<'a> Bytes<'a> {
    /// The next `length` bytes.
    ///
    /// # Errors
    ///
    /// [`Unread::Short`] when there are fewer.
    fn take(&mut self, length: usize) -> Result<&'a [u8], Unread> {
        let (taken, rest) = self.0.split_at_checked(length).ok_or(Unread::Short)?;
        self.0 = rest;
        Ok(taken)
    }

    /// # Errors
    ///
    /// [`Unread::Short`] at the end of the bytes.
    fn array<const N: usize>(&mut self) -> Result<[u8; N], Unread> {
        let (taken, rest) = self.0.split_first_chunk().ok_or(Unread::Short)?;
        self.0 = rest;
        Ok(*taken)
    }

    /// # Errors
    ///
    /// [`Unread::Short`] at the end of the bytes.
    pub(super) fn half(&mut self) -> Result<u32, Unread> {
        self.array().map(u32::from_le_bytes)
    }

    /// # Errors
    ///
    /// [`Unread::Short`] at the end of the bytes.
    pub(super) fn whole(&mut self) -> Result<u64, Unread> {
        self.array().map(u64::from_le_bytes)
    }

    /// A count, which is as wide as the answer's head says.
    ///
    /// # Errors
    ///
    /// [`Unread::Short`] at the end of the bytes.
    fn count(&mut self, is_wide: bool) -> Result<u64, Unread> {
        if is_wide {
            self.whole()
        } else {
            self.half().map(u64::from)
        }
    }

    /// A length as [`put_length`] writes it, of at most `most`.
    ///
    /// # Errors
    ///
    /// [`Unread::Short`] at the end of the bytes, and [`Unread::Wrong`] when it is longer than that.
    fn length(&mut self, most: usize) -> Result<usize, Unread> {
        let [byte] = self.array()?;
        let mut length = u64::from(byte);
        if byte == u8::MAX {
            let two = u16::from_le_bytes(self.array()?);
            length += u64::from(two);
            if two == u16::MAX {
                length += u64::from(self.half()?);
            }
        }
        usize::try_from(length)
            .ok()
            .filter(|&length| length <= most)
            .ok_or(Unread::Wrong)
    }
}

/// What the head of a search's answer says of the results that follow it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Found {
    /// How many results follow.
    pub(super) count: u64,
    /// What each of them says, in this order.
    properties: Vec<(Property, Kind)>,
}

/// A result of a search. What Everything doesn't know of it is `None`.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Hit {
    /// Its whole path, as Everything has it.
    pub(super) path: OsString,
    /// Whether it is a folder.
    pub(super) dir: bool,
    /// Its size in bytes.
    pub(super) size: Option<u64>,
    /// When it was last written, as a FILETIME.
    pub(super) modified: Option<u64>,
    /// Its attributes.
    pub(super) attrs: Option<u32>,
}

impl Found {
    /// Reads the head of the answer to a search that asked for `asked`.
    ///
    /// # Errors
    ///
    /// [`Unread::Short`] when not all of it has come, and [`Unread::Wrong`] when it says other things of the results than
    /// it was asked, or not their paths.
    pub(super) fn read(bytes: &mut Bytes, asked: &[Property]) -> Result<Self, Unread> {
        let flags = bytes.half()?;
        let is_wide = flags & WIDE != 0;
        // How many folders and files were found.
        bytes.count(is_wide)?;
        bytes.count(is_wide)?;
        if flags & TOTAL_SIZE != 0 {
            bytes.whole()?;
        }
        // Which of them these are: the first one, and how many.
        bytes.count(is_wide)?;
        let count = bytes.count(is_wide)?;
        for _ in 0..bytes.length(MOST_IN_HEAD)? {
            // An order: the property, and which way.
            bytes.whole()?;
        }
        let mut properties = Vec::new();
        for _ in 0..bytes.length(MOST_IN_HEAD)? {
            let property = Property::of(bytes.half()?).filter(|property| asked.contains(property));
            // How it is written out, which wasn't asked for.
            let is_plain = bytes.half()? == 0;
            let [kind] = bytes.array()?;
            let read = property.zip(Kind::of(kind)).filter(|_| is_plain);
            properties.push(read.ok_or(Unread::Wrong)?);
        }
        if !properties.contains(&(Property::Path, Kind::Text)) {
            return Err(Unread::Wrong);
        }
        Ok(Self { count, properties })
    }

    /// Reads the next result.
    ///
    /// # Errors
    ///
    /// [`Unread::Short`] when not all of it has come, and [`Unread::Wrong`] when its path isn't one.
    pub(super) fn next(&self, bytes: &mut Bytes) -> Result<Hit, Unread> {
        let [flags] = bytes.array()?;
        let mut hit = Hit {
            path: OsString::new(),
            dir: flags & FOLDER != 0,
            size: None,
            modified: None,
            attrs: None,
        };
        for &(property, kind) in &self.properties {
            let (mut text, mut number) = (None, None);
            match kind {
                Kind::Text => {
                    let length = bytes.length(LONGEST_PATH)?;
                    text = Some(bytes.take(length)?);
                }
                Kind::Half => number = Some(bytes.half()?).filter(|&half| half != u32::MAX).map(u64::from),
                Kind::Whole => number = Some(bytes.whole()?).filter(|&whole| whole != u64::MAX),
            }
            match property {
                Property::Name => {}
                Property::Path => hit.path = text.and_then(wtf8::to_os_string).ok_or(Unread::Wrong)?,
                Property::Size => hit.size = number,
                Property::Modified => hit.modified = number,
                Property::Attributes => hit.attrs = number.and_then(|number| u32::try_from(number).ok()),
            }
        }
        Ok(hit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_length_is_as_short_as_it_can_be() {
        for (length, expected) in [
            (0, vec![0]),
            (254, vec![254]),
            (255, vec![255, 0, 0]),
            (256, vec![255, 1, 0]),
            (255 + 0xfffe, vec![255, 0xfe, 0xff]),
            (255 + 0xffff, vec![255, 0xff, 0xff, 0, 0, 0, 0]),
            (300_000, vec![255, 0xff, 0xff, 0xe2, 0x92, 3, 0]),
        ] {
            let mut out = Vec::new();
            put_length(&mut out, length);
            assert_eq!(out, expected, "{length}");
            let mut bytes = Bytes(&out);
            assert_eq!(bytes.length(length), Ok(length));
            assert_eq!(bytes.0, b"");
            assert_eq!(Bytes(&out[..out.len() - 1]).length(length), Err(Unread::Short));
            if length > 0 {
                assert_eq!(
                    Bytes(&out).length(length - 1),
                    Err(Unread::Wrong),
                    "longer than allowed"
                );
            }
        }
    }

    #[test]
    fn a_question_is_written_as_everything_reads_it() {
        assert_eq!(
            message(Ask::FolderSize, br"C:\a").unwrap(),
            [&[18, 0, 0, 0, 4, 0, 0, 0][..], br"C:\a"].concat()
        );
        let mut expected = vec![0, 0x40, 0, 0, 2];
        expected.extend(b"ab");
        expected.extend([0; 8]);
        expected.extend([0xff; 8]);
        // By name, upward.
        expected.extend([1, 0, 0, 0, 0, 0, 0, 0, 0]);
        // The path and the size.
        expected.extend([2, 240, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(search("ab", &[Property::Path, Property::Size]), expected);
    }

    /// An answer with a folder and a file, with narrow lengths, as a 32-bit Everything gives one.
    fn an_answer() -> Vec<u8> {
        let mut out = Vec::new();
        for half in [0_u32, 1, 1, 0, 2] {
            out.extend(half.to_le_bytes());
        }
        out.extend([0, 3]);
        for (property, kind) in [(240_u32, 10), (2, 5), (8, 3)] {
            out.extend(property.to_le_bytes());
            out.extend(0_u32.to_le_bytes());
            out.push(kind);
        }
        for (flags, path, size, attrs) in [(1, r"D:\Ab", u64::MAX, 0x10_u32), (0, r"D:\é.txt", 5, u32::MAX)] {
            out.push(flags);
            put_length(&mut out, path.len());
            out.extend(path.as_bytes());
            out.extend(size.to_le_bytes());
            out.extend(attrs.to_le_bytes());
        }
        out
    }

    const ASKED: [Property; 4] = [Property::Path, Property::Size, Property::Modified, Property::Attributes];

    #[test]
    fn an_answer_is_read() {
        let answer = an_answer();
        let mut bytes = Bytes(&answer);
        let found = Found::read(&mut bytes, &ASKED).unwrap();
        assert_eq!(found.count, 2);
        let folder = found.next(&mut bytes).unwrap();
        assert_eq!((folder.path.to_str(), folder.dir), (Some(r"D:\Ab"), true));
        assert_eq!((folder.size, folder.modified, folder.attrs), (None, None, Some(0x10)));
        let file = found.next(&mut bytes).unwrap();
        assert_eq!((file.path.to_str(), file.dir), (Some(r"D:\é.txt"), false));
        assert_eq!((file.size, file.modified, file.attrs), (Some(5), None, None));
        assert_eq!(bytes.0, b"");
    }

    #[test]
    fn an_answer_cut_anywhere_is_short() {
        let answer = an_answer();
        for end in 0..answer.len() {
            let mut bytes = Bytes(&answer[..end]);
            let read = Found::read(&mut bytes, &ASKED)
                .and_then(|found| found.next(&mut bytes).and_then(|_| found.next(&mut bytes)));
            assert_eq!(read.unwrap_err(), Unread::Short, "{end}");
        }
    }

    #[test]
    fn what_wasnt_asked_for_isnt_an_answer() {
        let answer = an_answer();
        let read = |answer: &[u8], asked: &[Property]| Found::read(&mut Bytes(answer), asked).map(|_| ());
        assert_eq!(
            read(&answer, &ASKED[..1]),
            Err(Unread::Wrong),
            "a size nobody asked for"
        );
        // The place of the first property's number, of its flags and of its kind.
        let first = 5 * 4 + 2;
        for (at, byte) in [(first, 1), (first + 4, 1), (first + 8, 5), (first + 8, 2)] {
            let mut changed = answer.clone();
            changed[at] = byte;
            assert_eq!(read(&changed, &ASKED), Err(Unread::Wrong), "{at}");
        }
    }
}
