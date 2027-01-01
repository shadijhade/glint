//! The files that fonts come in: a mere font (TTF, OTF), several in one (TTC, OTC), and the two that are packed for the web
//! (WOFF, WOFF2). Whichever it is, what is in it are tables.

use super::bytes::{Part, Tag, byte, size_at, u16_at};
use super::pack;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::say;
use glint_plugin::unpack::{Wrapped, unpack};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

/// The largest file that is read.
pub const LARGEST: f64 = 48.0 * 1_048_576.0;

/// The most bytes that a packed font is unpacked to.
const MOST_UNPACKED: usize = 96 << 20;

/// The most bytes of a font's description that is packed beside it.
const MOST_ABOUT: usize = 1 << 20;

/// How large a file is at most of which all is read, though only its facts are wanted.
const SMALL: f64 = 384.0 * 1_024.0;

/// How much is read at the beginning of a larger one, and the most of one of its tables.
const HEAD: u64 = 4_096;
const LARGE_TABLE: usize = 2 << 20;

/// The tables that say what there is to know of a font, but for its drawings.
const FACTS: [&[u8; 4]; 10] = [
    b"head", b"hhea", b"maxp", b"name", b"OS/2", b"post", b"fvar", b"GSUB", b"GPOS", b"cmap",
];

/// What the tables are called that WOFF2 has numbers for. 63 stands for another name, which follows.
#[rustfmt::skip]
const KNOWN: [&[u8; 4]; 63] = [
    b"cmap", b"head", b"hhea", b"hmtx", b"maxp", b"name", b"OS/2", b"post", b"cvt ", b"fpgm", b"glyf", b"loca", b"prep",
    b"CFF ", b"VORG", b"EBDT", b"EBLC", b"gasp", b"hdmx", b"kern", b"LTSH", b"PCLT", b"VDMX", b"vhea", b"vmtx", b"BASE",
    b"GDEF", b"GPOS", b"GSUB", b"EBSC", b"JSTF", b"MATH", b"CBDT", b"CBLC", b"COLR", b"CPAL", b"SVG ", b"sbix", b"acnt",
    b"avar", b"bdat", b"bloc", b"bsln", b"cvar", b"fdsc", b"feat", b"fmtx", b"fvar", b"gvar", b"hsty", b"just", b"lcar",
    b"mort", b"morx", b"opbd", b"prop", b"trak", b"Zapf", b"Silf", b"Glat", b"Gloc", b"Feat", b"Sill",
];

/// What kind of file a font is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    /// One font with TrueType's drawings.
    Ttf,
    /// One with `PostScript`'s.
    Otf,
    /// Several with TrueType's.
    Ttc,
    /// Several with `PostScript`'s.
    Otc,
    /// Packed for the web, each table by itself.
    Woff,
    /// The same with all of them together.
    Woff2,
}

impl Format {
    /// What it is called where it is a file's type.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Ttf => "ttf",
            Self::Otf => "otf",
            Self::Ttc => "ttc",
            Self::Otc => "otc",
            Self::Woff => "woff",
            Self::Woff2 => "woff2",
        }
    }

    /// What people call it.
    #[must_use]
    pub fn name(self) -> String {
        self.id().to_uppercase()
    }
}

/// How a font's drawings are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Outlines {
    /// As TrueType has them.
    TrueType,
    /// As `PostScript` does.
    Cff,
    /// In a way that nobody knows here.
    Unknown,
}

impl Outlines {
    /// Those of a font that begins with this number.
    fn of(flavor: Option<usize>) -> Self {
        match flavor {
            // 1.0, "true" and "typ1".
            Some(0x0001_0000 | 0x7472_7565 | 0x7479_7031) => Self::TrueType,
            // "OTTO".
            Some(0x4f54_544f) => Self::Cff,
            _ => Self::Unknown,
        }
    }

    fn known(flavor: Option<usize>) -> Done<Self> {
        match Self::of(flavor) {
            Self::Unknown => Err(Fault::said(say!(
                "This file does not start with a recognized font header"
            ))),
            known => Ok(known),
        }
    }
}

/// Where a table is, and how long it is once it is unpacked.
#[derive(Debug, Clone)]
struct Entry {
    at: Range<usize>,
    length: usize,
}

/// Where the tables of a font are to be had.
#[derive(Debug)]
enum Source {
    /// In the bytes of the file, or in those of all tables that were unpacked together.
    Whole(Arc<Vec<u8>>),
    /// Each packed by itself. Those that were asked for are kept.
    Packed(Arc<Vec<u8>>, RefCell<BTreeMap<Tag, Part>>),
    /// Only these have been read.
    Some(BTreeMap<Tag, Part>),
}

/// A font as it comes in its file.
#[derive(Debug)]
pub struct Container {
    /// What kind of file that is.
    pub format: Format,
    /// How its drawings are written.
    pub outlines: Outlines,
    /// How many fonts there are in the file.
    pub faces: usize,
    /// How many bytes the file has, and how many the font has without being packed.
    pub size: f64,
    /// See `size`.
    pub unpacked: f64,
    /// What a font for the web says of itself beside its tables, as XML.
    pub about: String,
    /// Whether WOFF2 has written its drawings and its widths in a way of its own.
    pub has_own_drawings: bool,
    /// See `has_own_drawings`.
    pub has_own_widths: bool,
    entries: BTreeMap<Tag, Entry>,
    source: Source,
}

/// The `face` that there is for a number that was asked for, among so many.
fn face_of(face: usize, faces: usize) -> usize {
    face.min(faces.saturating_sub(1))
}

fn size_of(bytes: usize) -> f64 {
    glint_num::nearest_f64(bytes)
}

/// Looks whether a font can have so many tables.
fn checked_count(count: Option<u16>, wrong: impl Fn() -> String) -> Done<usize> {
    match count {
        Some(count @ 1..=256) => Ok(usize::from(count)),
        _ => Err(Fault::Said(wrong())),
    }
}

impl Container {
    /// The font with the number `face` in a file with these `bytes`.
    ///
    /// # Errors
    ///
    /// With words for the person, when it is none.
    pub fn read(bytes: Vec<u8>, face: usize) -> Done<Self> {
        match bytes.get(..12).and_then(|head| head.first_chunk::<4>()) {
            None => Err(Fault::said(say!("This file is too small to be a font"))),
            Some(b"wOFF") => Self::woff(Arc::new(bytes)),
            Some(b"wOF2") => Self::woff2(&bytes, face),
            Some(b"ttcf") => {
                let faces = size_at(&bytes, 8).filter(|faces| (1..=512).contains(faces));
                let faces = faces.ok_or_else(|| Fault::said(say!("The font collection header is damaged")))?;
                let at = size_at(&bytes, 12 + face_of(face, faces) * 4);
                let at = at.ok_or_else(|| Fault::said(say!("The font collection is incomplete")))?;
                Self::plain(Arc::new(bytes), at, Some(faces))
            }
            Some(_) => Self::plain(Arc::new(bytes), 0, None),
        }
    }

    /// The table that is called so.
    #[must_use]
    pub(super) fn table(&self, name: [u8; 4]) -> Option<Part> {
        let tag = Tag(name);
        match &self.source {
            Source::Some(tables) => tables.get(&tag).cloned(),
            Source::Whole(all) => {
                let entry = self.entries.get(&tag)?;
                Some(Part::of(all, entry.at.clone()))
            }
            Source::Packed(all, unpacked) => {
                if let Some(table) = unpacked.borrow().get(&tag) {
                    return Some(table.clone());
                }
                let entry = self.entries.get(&tag)?;
                let packed = Part::of(all, entry.at.clone());
                let table = if entry.at.len() < entry.length {
                    unpack(&packed, Wrapped::Zlib, entry.length.max(64)).bytes.into()
                } else {
                    packed
                };
                unpacked.borrow_mut().insert(tag, table.clone());
                Some(table)
            }
        }
    }

    /// A font whose tables lie in the file as they are. Its directory begins `at` this place. In a file with several there
    /// are so many `faces`.
    fn plain(bytes: Arc<Vec<u8>>, at: usize, faces: Option<usize>) -> Done<Self> {
        if at.saturating_add(12) > bytes.len() {
            return Err(Fault::said(say!("The font header is incomplete")));
        }
        let outlines = Outlines::known(size_at(&bytes, at))?;
        let count = checked_count(u16_at(&bytes, at + 4), || say!("The font table directory is damaged"))?;
        let directory = bytes.get(at + 12..at + 12 + count * 16);
        let directory = directory.ok_or_else(|| Fault::said(say!("The font table directory is incomplete")))?;
        let entries = entries_in(directory, size_of(bytes.len()));
        let size = size_of(bytes.len());
        Ok(Self {
            format: format_of(outlines, faces.is_some()),
            outlines,
            faces: faces.unwrap_or(1),
            size,
            unpacked: size,
            about: String::new(),
            has_own_drawings: false,
            has_own_widths: false,
            entries,
            source: Source::Whole(bytes),
        })
    }

    fn woff(bytes: Arc<Vec<u8>>) -> Done<Self> {
        if bytes.len() < 44 {
            return Err(Fault::said(say!("The WOFF header is incomplete")));
        }
        let wrong = || say!("The WOFF table directory is damaged");
        let count = checked_count(u16_at(&bytes, 12), wrong)?;
        let directory = bytes.get(44..44 + count * 20).ok_or_else(|| Fault::Said(wrong()))?;
        let entries = directory.as_chunks::<20>().0.iter().filter_map(|entry| {
            let (at, packed, length) = (size_at(entry, 4)?, size_at(entry, 8)?, size_at(entry, 12)?);
            let at = at..at.checked_add(packed)?;
            let is_there = at.end <= bytes.len() && length <= MOST_UNPACKED;
            is_there.then_some((Tag::at(entry, 0)?, Entry { at, length }))
        });
        let entries: BTreeMap<Tag, Entry> = entries.collect();
        // Two can be unpacked from the same few bytes.
        if entries.values().map(|entry| entry.length).sum::<usize>() > MOST_UNPACKED {
            return Err(Fault::Said(wrong()));
        }
        let about = packed_about(&bytes, |packed, length| {
            if packed.len() < length {
                Some(unpack(packed, Wrapped::Zlib, length).bytes)
            } else {
                Some(packed.to_vec())
            }
        });
        let size = size_of(bytes.len());
        Ok(Self {
            format: Format::Woff,
            outlines: Outlines::of(size_at(&bytes, 4)),
            faces: 1,
            size,
            unpacked: size_at(&bytes, 16).filter(|size| *size > 0).map_or(size, size_of),
            about,
            has_own_drawings: false,
            has_own_widths: false,
            entries,
            source: Source::Packed(bytes, RefCell::default()),
        })
    }

    fn woff2(bytes: &[u8], face: usize) -> Done<Self> {
        if bytes.len() < 48 {
            return Err(Fault::said(say!("The WOFF2 header is incomplete")));
        }
        let count = checked_count(u16_at(bytes, 12), || say!("The WOFF2 table directory is damaged"))?;
        let mut reads = Reads { bytes, at: 48 };
        let listed = (0..count).map(|_| reads.listed()).collect::<Done<Vec<Listed>>>()?;

        let mut flavor = size_at(bytes, 4);
        let (mut faces, mut own) = (1, None);
        // "ttcf": then each font says which of the tables are its own.
        if flavor == Some(0x7474_6366) {
            (faces, flavor, own) = reads.face(face)?;
        }
        let packed = size_at(bytes, 20).unwrap_or(0);
        let packed = bytes.get(reads.at..reads.at.saturating_add(packed));
        let packed = packed.ok_or_else(|| Fault::said(say!("The WOFF2 compressed stream is truncated")))?;
        let unpacked = size_at(bytes, 16).unwrap_or(0);
        let most = unpacked.saturating_mul(2).clamp(4 << 20, MOST_UNPACKED);
        let all = pack::unpack_brotli(packed, most)?;

        // All tables lie one after another, in the order of the directory.
        let mut entries = BTreeMap::new();
        let (mut at, mut has_own_drawings, mut has_own_widths) = (0_usize, false, false);
        for (number, table) in listed.iter().enumerate() {
            let range = at..at.saturating_add(table.length);
            at = range.end;
            if own.as_ref().is_some_and(|own| !own.contains(&number)) {
                continue;
            }
            has_own_drawings |= table.tag == Tag(*b"glyf") && table.way == 0;
            has_own_widths |= table.tag == Tag(*b"hmtx") && table.way == 1;
            let entry = Entry {
                length: table.length,
                at: range,
            };
            entries.insert(table.tag, entry);
        }
        let about = packed_about(bytes, |packed, length| {
            pack::unpack_brotli(packed, length.saturating_mul(2).max(65_536)).ok()
        });
        Ok(Self {
            format: Format::Woff2,
            outlines: Outlines::of(flavor),
            faces,
            size: size_of(bytes.len()),
            unpacked: size_of(if unpacked > 0 { unpacked } else { all.len() }),
            about,
            has_own_drawings,
            has_own_widths,
            entries,
            source: Source::Whole(Arc::new(all)),
        })
    }
}

/// Reads only what says something of the font in `item`, and not its drawings, which can be many megabytes.
///
/// # Errors
///
/// With words for the person, when it is none.
pub async fn read_facts(item: &Item, face: usize) -> Done<Container> {
    if item.size > LARGEST {
        return Err(Fault::said(say!("The font file is larger than 48 MB")));
    }
    let is_packed = matches!(item.kind().as_str(), "woff" | "woff2");
    if item.size <= SMALL || is_packed {
        return read_all(item, face).await;
    }
    let head = item.bytes_from(0, Some(HEAD)).await?;
    let begins = head.get(..12).and_then(|head| head.first_chunk::<4>());
    let (mut at, mut faces) = (0, None);
    match begins {
        None => return Err(Fault::said(say!("This file is too small to be a font"))),
        Some(b"wOFF" | b"wOF2") => return read_all(item, face).await,
        Some(b"ttcf") => {
            let count = size_at(&head, 8).filter(|count| (1..=512).contains(count));
            let count = count.ok_or_else(|| Fault::said(say!("The font collection header is damaged")))?;
            match size_at(&head, 12 + face_of(face, count) * 4) {
                Some(place) => (at, faces) = (place, Some(count)),
                None => return read_all(item, face).await,
            }
        }
        Some(_) => {}
    }
    let mut directory = match head.get(at..).filter(|rest| rest.len() >= 12) {
        Some(rest) => rest.to_vec(),
        None => item.bytes_from(at as u64, Some(HEAD)).await?,
    };
    if directory.len() < 12 {
        return Err(Fault::said(say!("The font header is incomplete")));
    }
    let outlines = Outlines::known(size_at(&directory, 0))?;
    let count = checked_count(u16_at(&directory, 4), || say!("The font table directory is damaged"))?;
    let needed = 12 + count * 16;
    if directory.len() < needed {
        directory = item.bytes_from(at as u64, Some(needed as u64)).await?;
    }
    let listed = directory.get(12..needed.min(directory.len())).unwrap_or_default();
    let entries = entries_in(listed, item.size);
    let mut tables = BTreeMap::new();
    for name in FACTS {
        let tag = Tag(*name);
        let Some(entry) = entries
            .get(&tag)
            .filter(|entry| (1..=LARGE_TABLE).contains(&entry.length))
        else {
            continue;
        };
        let table = item
            .bytes_from(entry.at.start as u64, Some(entry.length as u64))
            .await?;
        tables.insert(tag, table.into());
    }
    Ok(Container {
        format: format_of(outlines, faces.is_some()),
        outlines,
        faces: faces.unwrap_or(1),
        size: item.size,
        unpacked: item.size,
        about: String::new(),
        has_own_drawings: false,
        has_own_widths: false,
        entries,
        source: Source::Some(tables),
    })
}

/// All of the font in `item`. It is taken apart on another thread, as one for the web has to be unpacked first.
async fn read_all(item: &Item, face: usize) -> Done<Container> {
    let bytes = item.bytes().await?;
    glint_plugin::threads::elsewhere(move || Container::read(bytes, face)).await?
}

const fn format_of(outlines: Outlines, is_one_of_many: bool) -> Format {
    match (outlines, is_one_of_many) {
        (Outlines::Cff, true) => Format::Otc,
        (Outlines::Cff, false) => Format::Otf,
        (_, true) => Format::Ttc,
        (_, false) => Format::Ttf,
    }
}

/// The tables in a `directory` of 16 bytes for each, but for those that aren't in a file of this `size`.
fn entries_in(directory: &[u8], size: f64) -> BTreeMap<Tag, Entry> {
    let entries = directory.as_chunks::<16>().0.iter().filter_map(|entry| {
        let (at, length) = (size_at(entry, 8)?, size_at(entry, 12)?);
        let at = at..at.checked_add(length)?;
        (size_of(at.end) <= size).then_some((Tag::at(entry, 0)?, Entry { at, length }))
    });
    entries.collect()
}

/// What a font for the web says of itself beside its tables. It can be without, and it is without when that is broken.
fn packed_about(bytes: &[u8], unpacks: impl Fn(&[u8], usize) -> Option<Vec<u8>>) -> String {
    let (at, packed, length) = (size_at(bytes, 28), size_at(bytes, 32), size_at(bytes, 36));
    let (Some(at @ 1..), Some(packed @ 1..), Some(length @ ..=MOST_ABOUT)) = (at, packed, length) else {
        return String::new();
    };
    let about = bytes
        .get(at..at.saturating_add(packed))
        .and_then(|packed| unpacks(packed, length));
    let about = about.unwrap_or_default();
    let about = about.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&about);
    String::from_utf8_lossy(about).into_owned()
}

/// A table as the directory of a WOFF2 lists it.
struct Listed {
    tag: Tag,
    /// How many bytes it has among those that were unpacked.
    length: usize,
    /// The way in which it was written there.
    way: u8,
}

/// Reads the directory of a WOFF2, whose numbers have as many bytes as they need.
struct Reads<'a> {
    bytes: &'a [u8],
    at: usize,
}

/// How many fonts there are in a WOFF2, and the number that the wanted one begins with and the numbers of its tables.
type Face = (usize, Option<usize>, Option<BTreeSet<usize>>);

impl Reads<'_> {
    fn listed(&mut self) -> Done<Listed> {
        let incomplete = || Fault::said(say!("The WOFF2 table directory is incomplete"));
        let flags = byte(self.bytes, self.at).ok_or_else(incomplete)?;
        self.at += 1;
        let (number, way) = (flags & 0x3f, flags >> 6);
        let tag = if let Some(known) = KNOWN.get(usize::from(number)) {
            Tag(**known)
        } else {
            let tag = Tag::at(self.bytes, self.at).ok_or_else(incomplete)?;
            self.at += 4;
            tag
        };
        let length = self.number()?;
        // The drawings and where they are have a way of their own unless they say otherwise, and all others have none.
        let is_drawn = matches!(&tag.0, b"glyf" | b"loca");
        let has_way = (way == 0) == is_drawn;
        let length = if has_way { self.number()? } else { length };
        Ok(Listed { tag, length, way })
    }

    /// The font with the number `face`, of those that are listed here.
    fn face(&mut self, face: usize) -> Done<Face> {
        if self.at + 4 > self.bytes.len() {
            return Err(Fault::said(say!("The WOFF2 collection header is incomplete")));
        }
        self.at += 4;
        let faces = self.number()?.max(1);
        let wanted = face_of(face, faces);
        let mut found = (faces, size_at(self.bytes, 4), None);
        for number in 0..faces {
            let count = self.number()?;
            let flavor = size_at(self.bytes, self.at);
            let flavor = flavor.ok_or_else(|| Fault::said(say!("The WOFF2 collection entry is incomplete")))?;
            self.at += 4;
            let mut own = BTreeSet::new();
            for _ in 0..count {
                own.insert(self.number()?);
            }
            if number == wanted {
                found = (faces, Some(flavor), Some(own));
            }
        }
        Ok(found)
    }

    /// The next number. Each of its bytes has seven bits of it, and says whether another one follows.
    fn number(&mut self) -> Done<usize> {
        let damaged = || Fault::said(say!("The WOFF2 header is damaged"));
        let mut number = 0_u32;
        for nth in 0..5 {
            let next = byte(self.bytes, self.at);
            let next = next.ok_or_else(|| Fault::said(say!("The font file ended unexpectedly")))?;
            self.at += 1;
            if (nth == 0 && next == 0x80) || number & 0xfe00_0000 != 0 {
                return Err(damaged());
            }
            number = (number << 7) | u32::from(next & 0x7f);
            if next & 0x80 == 0 {
                return usize::try_from(number).map_err(|_| damaged());
            }
        }
        Err(damaged())
    }
}
