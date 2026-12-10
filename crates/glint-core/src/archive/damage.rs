//! What is wrong with a damaged archive ([`Damage`]) and why an entry looks like a zip bomb ([`Bomb`]): each a phrase
//! said in the interface's language, inside [`Failure::Damaged`](super::Failure::Damaged) and
//! [`Failure::Bomb`](super::Failure::Bomb). Another reader's words, where a phrase holds them, go in as it gave them.

use crate::said;
use glint_model::english;
use glint_model::format::{format_count, format_size};
use glint_model::num::usize_from_u64;
use std::fmt;

/// What is wrong with a damaged archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Damage {
    /// It ends too early: it may not be complete.
    EndsEarly,
    /// It ends before its header.
    EndsBeforeHeader,
    /// It ends before an entry's data: it may not be complete.
    EndsBeforeData,
    /// An entry ends after `written` of its `declared` bytes.
    EndsAfter {
        /// The bytes it held.
        written: u64,
        /// The bytes the archive says it holds.
        declared: u64,
    },
    /// A reader of Glint's couldn't make sense of it (it panicked).
    Senseless,
    /// An entry's data doesn't match its checksum.
    Checksum,
    /// An entry's data can't be decompressed: the decompressor's words.
    EntryUndecompressable(String),
    /// It can't be decompressed: the decompressor's words.
    Undecompressable(String),
    /// An entry's name, which leads outside where it is extracted.
    UnsafeName(String),
    /// An entry is a link to a name that isn't in the archive.
    LinkToNothing(String),
    /// An entry reaches past what any disk holds.
    PastAnyDisk,
    /// It isn't a tar archive or a compressed file Glint reads.
    NotTarOrCompressed,
    /// A zip whose list of files, at its end, is missing: cut short, or not a zip.
    ZipListMissing,
    /// What the zip reader says is wrong, as it says it.
    Zip(String),
    /// Its entries overlap each other or its list of files.
    Overlapping,
    /// It isn't a 7z archive.
    NotSevenZip,
    /// It ends before its list of files: it may not be complete.
    EndsBeforeList,
    /// Its list of files can't be read.
    ListUnreadable,
    /// The list of files of a 7z doesn't match its checksum.
    ListChecksum,
    /// A checksum in a 7z doesn't match.
    SomeChecksum,
    /// What the 7z reader says is wrong, as it says it.
    SevenZip(String),
    /// A 7z's list of files names a block it doesn't have.
    MissingBlock,
    /// One of a 7z's blocks is cut short or doesn't match its list of files.
    BlockCutShort,
    /// What 7-Zip says is wrong, as it says it.
    SevenZipSays(String),
    /// 7-Zip can't open it and says nothing more.
    SevenZipCantOpen,
    /// Its Zstandard data can't be decompressed: the decompressor's words.
    Zstandard(String),
    /// A skippable frame of its Zstandard data ends early.
    SkippableFrame,
    /// Its Zstandard checksum doesn't match.
    ZstandardChecksum,
    /// Its CRC32 checksum doesn't match.
    Crc32,
    /// It isn't a cabinet file.
    NotCabinet,
    /// A cabinet ends in its header.
    EndsInHeader,
    /// A cabinet ends in its list of folders.
    EndsInFolders,
    /// A cabinet ends in its list of files: it may not be complete.
    EndsInFiles,
    /// A cabinet ends in the middle of a name in its list of files: it may not be complete.
    EndsInName,
    /// A name in a cabinet's list of files is far too long.
    NameTooLong,
    /// A cabinet's list of files is past its end.
    ListPastEnd,
    /// A file's folder isn't in the cabinet.
    FolderMissing,
    /// A cabinet has files but no folders.
    NoFolders,
    /// A cabinet's data goes on in the next cabinet file.
    NextCabinet,
    /// A cabinet's data block is bigger than cabinets allow.
    BlockTooBig,
    /// A cabinet's data block doesn't match its checksum.
    BlockChecksum,
    /// A stored data block holds more or less than it says.
    StoredBlockSize,
    /// An MSZIP block doesn't start with its signature.
    MsZipSignature,
    /// An MSZIP block can't be decompressed: the decompressor's words.
    MsZip(String),
    /// An MSZIP block holds more or less than it says.
    MsZipSize,
    /// An LZX block can't be decompressed: the decompressor's words.
    Lzx(String),
    /// An LZX block holds more or less than it says.
    LzxSize,
    /// An installer's tables can't be read: the reader's words.
    InstallerTables(String),
    /// An installer's cabinet can't be read.
    InstallerCabinet {
        /// The cabinet's name.
        cabinet: String,
        /// The reader's words.
        why: String,
    },
    /// An installer's entry isn't in the cabinet the package says holds it.
    NotInItsCabinet,
    /// A RAR's data doesn't match its checksum.
    RarChecksum,
    /// It isn't a RAR archive UnRAR can read.
    NotRar,
    /// An error UnRAR gives only as its number.
    Unrar(i32),
    /// A RAR ends before an entry.
    EndsBeforeEntry,
    /// UnRAR stopped while reading it.
    UnrarStopped,
    /// A tar entry reaches past what any disk holds.
    TarPastAnyDisk,
    /// A tar entry's PAX header has no size.
    PaxNoSize,
    /// A tar header doesn't match its checksum.
    TarChecksum,
    /// A tar header has no size.
    TarNoSize,
    /// It ends in the middle of a tar header: it may not be complete.
    EndsInTarHeader,
}

impl fmt::Display for Damage {
    /// The phrase in the interface's language, without a capital or a stop: it goes inside a sentence.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let phrase = match self {
            Damage::EndsEarly => said(english!("it ends too early (is it complete?)"), &[]),
            Damage::EndsBeforeHeader => said(english!("it ends before its header"), &[]),
            Damage::EndsBeforeData => said(english!("it ends before this file's data (is it complete?)"), &[]),
            Damage::EndsAfter { written, declared } => said(
                english!("it ends after {written} of its {declared} bytes"),
                &[("written", &count(*written)), ("declared", &count(*declared))],
            ),
            Damage::Senseless => said(english!("Glint couldn't make sense of it"), &[]),
            Damage::Checksum => said(english!("its checksum doesn't match"), &[]),
            Damage::EntryUndecompressable(why) => said(
                english!("this file's data can't be decompressed ({why})"),
                &[("why", why)],
            ),
            Damage::Undecompressable(why) => said(english!("it can't be decompressed ({why})"), &[("why", why)]),
            Damage::UnsafeName(name) => said(english!("an entry has the unsafe name “{name}”"), &[("name", name)]),
            Damage::LinkToNothing(target) => said(
                english!("it's a link to “{target}”, which isn't in the archive"),
                &[("target", target)],
            ),
            Damage::PastAnyDisk => said(english!("it reaches past what any disk holds"), &[]),
            Damage::NotTarOrCompressed => {
                said(english!("it isn't a tar archive or a compressed file Glint reads"), &[])
            }
            Damage::ZipListMissing => said(
                english!(
                    "its list of files, at the end of the file, is missing (is it complete, and is it a zip file?)"
                ),
                &[],
            ),
            Damage::Zip(why) | Damage::SevenZip(why) | Damage::SevenZipSays(why) => return f.write_str(why),
            Damage::Overlapping => said(english!("its entries overlap each other or its list of files"), &[]),
            Damage::NotSevenZip => said(english!("it isn't a 7z archive"), &[]),
            Damage::EndsBeforeList => said(english!("it ends before its list of files (is it complete?)"), &[]),
            Damage::ListUnreadable => said(english!("its list of files can't be read"), &[]),
            Damage::ListChecksum => said(english!("the list of files doesn't match its checksum"), &[]),
            Damage::SomeChecksum => said(english!("a checksum doesn't match"), &[]),
            Damage::MissingBlock => said(english!("its list of files names a block it doesn't have"), &[]),
            Damage::BlockCutShort => said(
                english!("one of its blocks is cut short or doesn't match its list of files"),
                &[],
            ),
            Damage::SevenZipCantOpen => said(english!("7-Zip can't open it"), &[]),
            Damage::Zstandard(why) => said(
                english!("its Zstandard data can't be decompressed ({why})"),
                &[("why", why)],
            ),
            Damage::SkippableFrame => said(english!("a skippable frame of its Zstandard data ends early"), &[]),
            Damage::ZstandardChecksum => said(english!("its Zstandard checksum doesn't match"), &[]),
            Damage::Crc32 => said(english!("its CRC32 checksum doesn't match"), &[]),
            Damage::NotCabinet => said(english!("it isn't a cabinet file"), &[]),
            Damage::EndsInHeader => said(english!("it ends in its header"), &[]),
            Damage::EndsInFolders => said(english!("it ends in its list of folders"), &[]),
            Damage::EndsInFiles => said(english!("it ends in its list of files (is it complete?)"), &[]),
            Damage::EndsInName => said(
                english!("it ends in the middle of its list of files (is it complete?)"),
                &[],
            ),
            Damage::NameTooLong => said(english!("a name in its list of files is far too long"), &[]),
            Damage::ListPastEnd => said(english!("its list of files is past its end"), &[]),
            Damage::FolderMissing => said(english!("a file's folder isn't in the cabinet"), &[]),
            Damage::NoFolders => said(english!("it has files but no folders"), &[]),
            Damage::NextCabinet => said(english!("its data goes on in the next cabinet file"), &[]),
            Damage::BlockTooBig => said(english!("a data block is bigger than cabinets allow"), &[]),
            Damage::BlockChecksum => said(english!("a data block's checksum doesn't match"), &[]),
            Damage::StoredBlockSize => said(english!("a stored data block holds more or less than it says"), &[]),
            Damage::MsZipSignature => said(english!("an MSZIP block doesn't start with its signature"), &[]),
            Damage::MsZip(why) => said(
                english!("an MSZIP block can't be decompressed ({why})"),
                &[("why", why)],
            ),
            Damage::MsZipSize => said(english!("an MSZIP block holds more or less than it says"), &[]),
            Damage::Lzx(why) => said(english!("an LZX block can't be decompressed ({why})"), &[("why", why)]),
            Damage::LzxSize => said(english!("an LZX block holds more or less than it says"), &[]),
            Damage::InstallerTables(why) => said(english!("its tables can't be read ({why})"), &[("why", why)]),
            Damage::InstallerCabinet { cabinet, why } => said(
                english!("its cabinet “{cabinet}” can't be read ({why})"),
                &[("cabinet", cabinet), ("why", why)],
            ),
            Damage::NotInItsCabinet => said(english!("it isn't in the cabinet the package says holds it"), &[]),
            Damage::RarChecksum => said(english!("its data doesn't match its checksum"), &[]),
            Damage::NotRar => said(english!("it isn't a RAR archive UnRAR can read"), &[]),
            Damage::Unrar(code) => said(english!("UnRAR error {code}"), &[("code", &code.to_string())]),
            Damage::EndsBeforeEntry => said(english!("it ends before this file"), &[]),
            Damage::UnrarStopped => said(english!("UnRAR stopped while reading it"), &[]),
            Damage::TarPastAnyDisk => said(english!("a tar entry reaches past what any disk holds"), &[]),
            Damage::PaxNoSize => said(english!("a tar entry's PAX header has no size"), &[]),
            Damage::TarChecksum => said(english!("a tar header's checksum doesn't match"), &[]),
            Damage::TarNoSize => said(english!("a tar header has no size"), &[]),
            Damage::EndsInTarHeader => said(english!("it ends in the middle of a tar header (is it complete?)"), &[]),
        };
        f.write_str(&phrase)
    }
}

/// Why an entry looks like a zip bomb.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bomb {
    /// It would expand `ratio` times over, to `size` bytes.
    Expands {
        /// How many times over.
        ratio: u64,
        /// The bytes it would expand to.
        size: u64,
    },
    /// It expands more than a thousand times over.
    ThousandTimes,
    /// It holds more data than the archive says.
    MoreThanSaid,
    /// Its entries overlap each other, as in zip bombs.
    Overlapping,
    /// It was compressed with a Zstandard window bigger than Glint allows: both in MB.
    ZstandardWindow {
        /// The window's size, in MB.
        mb: u64,
        /// The most Glint allows, in MB.
        most: u64,
    },
    /// It needs more memory to unpack than there is (UnRAR).
    NoMemory,
    /// It needs more memory to unpack than allowed (7z).
    TooMuchMemory,
    /// A 7z's list of files is this many bytes.
    ListSize(u64),
    /// A 7z's list of files unpacks to this many bytes.
    ListUnpacks(u64),
    /// A tar entry says its name is this many bytes long.
    TarName(u64),
    /// A tar entry's extended header is this many bytes.
    TarHeader(u64),
}

impl fmt::Display for Bomb {
    /// The phrase in the interface's language, without a capital or a stop: it goes inside a sentence.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let phrase = match self {
            Bomb::Expands { ratio, size } => said(
                english!("it would expand {ratio} times over, to {size}"),
                &[("ratio", &count(*ratio)), ("size", &format_size(*size))],
            ),
            Bomb::ThousandTimes => said(english!("it expands more than a thousand times over"), &[]),
            Bomb::MoreThanSaid => said(english!("it holds more data than the archive says"), &[]),
            Bomb::Overlapping => said(english!("its entries overlap each other, as in zip bombs"), &[]),
            Bomb::ZstandardWindow { mb, most } => said(
                english!("it was compressed with a {window} MB window, more than Glint allows ({most} MB)"),
                &[("window", &count(*mb)), ("most", &count(*most))],
            ),
            Bomb::NoMemory => said(english!("it needs more memory to unpack than there is"), &[]),
            Bomb::TooMuchMemory => said(english!("it needs more memory to unpack than allowed"), &[]),
            Bomb::ListSize(size) => said(
                english!("its list of files is {size} bytes"),
                &[("size", &count(*size))],
            ),
            Bomb::ListUnpacks(size) => said(
                english!("its list of files unpacks to {size} bytes"),
                &[("size", &count(*size))],
            ),
            Bomb::TarName(size) => said(
                english!("a tar entry says its name is {size} bytes long"),
                &[("size", &count(*size))],
            ),
            Bomb::TarHeader(size) => said(
                english!("a tar entry's extended header is {size} bytes"),
                &[("size", &count(*size))],
            ),
        };
        f.write_str(&phrase)
    }
}

/// A count in the person's own digit grouping, as every count Glint shows.
pub(super) fn count(n: u64) -> String {
    format_count(usize_from_u64(n))
}
