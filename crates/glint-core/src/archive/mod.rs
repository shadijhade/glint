//! Archives opened like folders, read-only: zip, 7z, RAR, cabinets, installer packages, tar and single compressed
//! files. A path goes on into an archive the way it goes into a folder (`C:\Downloads\photos.zip\2024\summer`), and
//! archives inside archives open the same way. An archive's list of entries is read once, without extracting anything,
//! into a tree of folders kept in memory while it's in use.
//!
//! Entries are extracted only when something needs their bytes: one at a time for previews, thumbnails and opening a
//! file (see `extract`), or a selection at a time into a staging folder that Windows' file engine copies from.
//!
//! Safety: names are kept inside the folder they're extracted to (no "zip slip"), each entry is cut off at its declared
//! size, bombs and extractions that wouldn't fit are refused, and a damaged archive is an error, never a crash: an
//! archive's bytes are reached with `get`, never by indexing, and `clippy::indexing_slicing` holds the code to it.

#![deny(clippy::indexing_slicing)]

mod add;
pub use add::Error as AddError;
mod cab;
mod codec;
mod compress;
pub use compress::Error as CompressError;
mod copies;
pub use copies::{ExtractPurpose, archive_extract, read_prefix, thumbnail_source};
mod damage;
pub use damage::{Bomb, Damage};
pub(crate) mod extract;
mod image;
mod listing;
pub use listing::{Peek, archive_peek, list, resolve};
mod locate;
pub use locate::{Located, is_archive_name, is_inside, is_read_only, locate, maybe_inside, sniff};
mod msi;
mod open;
pub use open::{ReadProgress, archive_progress, cancel_archive_read};
mod pack;
mod passwords;
pub use passwords::{Forgotten, PasswordsInUse, forget_passwords};
mod promised;
pub use promised::{clipboard_promises, clipboard_stage, dropped_stage, receive};
pub(crate) mod rar;
mod read;
mod search;
pub use search::search;
mod sizes;
pub use sizes::{Sizes, Usage, folder_sizes, usage};
mod staging;
pub use staging::{
    AddRequest, CompressRequest, Packed, Skipped, StagePurpose, Staged, archive_add, archive_compress,
    archive_extract_here, archive_stage, archive_unstage, cancel_archive_stage,
};
mod stream;
mod tar;
pub(crate) mod tree;
pub(crate) use tree::clean_name;
mod unlock;
pub use unlock::archive_unlock;
mod whole;

use crate::host::async_runtime::JoinError;
use crate::{fsx, said};
use glint_model::english;
use glint_model::format::{format_count, format_size, plural_sentence};
use glint_model::num::usize_from_u64;
use passwords::Kept;
pub use read::Format;
use read::Source;
use std::collections::HashMap;
use std::fmt;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};
use tree::Tree;

/// An entry expanding more than this many times over what's stored of it...
const MAX_RATIO: u64 = 1_000;
/// ...is taken for a bomb once it's bigger than this (smaller ones can't fill a disk).
const RATIO_FLOOR: u64 = 64 << 20;
/// How much a thumbnail may take to extract (its size, plus what comes before it in a solid 7z block).
const THUMB_BUDGET: u64 = 64 << 20;
/// What the preview pane, Quick Look and text previews may take: they extract as you select.
const PREVIEW_BUDGET: u64 = 1 << 30;
/// An archive inside an archive is extracted to open it, up to this size.
const NESTED_MAX: u64 = 4 << 30;
/// Entries kept in memory across the archives opened, most recently used kept first.
const CACHE_NODES: usize = 3_000_000;
/// How often the archives that nothing asked for since the time before are let go of ([`State::let_go_unused`]):
/// one stays in memory for one to two of these after its last use.
const REST: std::time::Duration = std::time::Duration::from_secs(120);
/// An archive that took longer to read than this many milliseconds does not rest: reading it again would be a wait,
/// so it stays within [`CACHE_NODES`].
const SOON_READ_AGAIN: f64 = 250.0;
/// Extracted copies for previews, thumbnails and opening, kept for reuse while the app runs.
const COPIES_KEPT: usize = 2_000;

/// Why something in an archive couldn't be read or extracted. The text is a sentence about the entry or the archive,
/// in the interface's language.
#[derive(Debug, Clone)]
pub enum Failure {
    /// The entry is password-protected, and its archive has no password yet.
    Encrypted,
    /// A 7z or RAR whose list of entries is itself encrypted: the archive as the UI writes it, once
    /// `opened` knows it.
    EncryptedList(String),
    /// The password given for the archive doesn't open it: the archive as the UI writes it, when it's
    /// its list of entries that didn't open.
    WrongPassword(String),
    /// Compressed with a method Glint doesn't have ("MP3", "Quantum").
    Unsupported(String),
    /// Something else Glint doesn't read, and what.
    Unreadable(Unreadable),
    /// A disk image or an installer, which 7-Zip reads, before 7-Zip is installed.
    NoSevenZip,
    /// The archive is cut short or a check on it failed: what is wrong.
    Damaged(Damage),
    /// The entry expands far beyond what is stored of it: how.
    Bomb(Bomb),
    /// Bigger (or deeper in a solid block) than `refused` may extract.
    TooBig {
        /// The entry's size in bytes.
        size: u64,
        /// What it was to be extracted for, each with its own sentence.
        refused: Refused,
    },
    /// The drive that receives the files is too full.
    NoSpace {
        /// The bytes the extraction needs.
        need: u64,
        /// The bytes free on the drive.
        free: u64,
    },
    /// The number of entries the archive lists.
    TooManyEntries(usize),
    /// The entry isn't in the archive.
    NotFound,
    /// The entry is a file, where a folder was needed.
    NotAFolder,
    /// The window or the tab stopped the read.
    Cancelled,
    /// The process that reads RAR archives couldn't be started.
    NoRarReader(Arc<io::Error>),
    /// Any other read error, as Windows or the reader gave it.
    Io(Arc<io::Error>),
}

/// A failure's source is the I/O error behind it, when there is one.
impl std::error::Error for Failure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Failure::NoRarReader(error) | Failure::Io(error) => Some(&**error),
            _ => None,
        }
    }
}

impl fmt::Display for Failure {
    /// The sentence in the interface's language, the phrase of a damaged archive or a bomb in it too. The text of
    /// another reader or of Windows goes in as it was given.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sentence = match self {
            Failure::Encrypted => said(
                english!("It's password-protected: its preview takes the password."),
                &[],
            ),
            Failure::EncryptedList(_) => said(
                english!("This archive is password-protected, its list of files included."),
                &[],
            ),
            Failure::WrongPassword(_) => said(english!("The password doesn't open it."), &[]),
            Failure::Unsupported(method) => said(
                english!("It's compressed with {method}, which Glint can't read."),
                &[("method", method)],
            ),
            Failure::Unreadable(why) => return fmt::Display::fmt(why, f),
            Failure::NoSevenZip => said(
                english!("Glint needs 7-Zip to open it, and Settings → Tools installs 7-Zip in one click."),
                &[],
            ),
            Failure::Damaged(what) => said(
                english!("The archive is damaged: {what}."),
                &[("what", &what.to_string())],
            ),
            Failure::Bomb(what) => said(
                english!("Glint won't extract it, because it looks like a zip bomb: {what}."),
                &[("what", &what.to_string())],
            ),
            Failure::TooBig { size, refused } => {
                let size = format_size(*size);
                match refused {
                    Refused::Preview => said(
                        english!("It's too big to preview from inside the archive ({size}). Copy it out first."),
                        &[("size", &size)],
                    ),
                    Refused::Open => said(
                        english!("It's too big to open from inside the archive ({size}). Copy it out first."),
                        &[("size", &size)],
                    ),
                    Refused::OnDevice => said(
                        english!("It's too big to preview on the device ({size}). Copy it to this PC first."),
                        &[("size", &size)],
                    ),
                }
            }
            Failure::NoSpace { need, free } => said(
                english!("There isn't enough free space: it needs {need}, and {free} is free."),
                &[("need", &format_size(*need)), ("free", &format_size(*free))],
            ),
            Failure::TooManyEntries(count) => plural_sentence(
                *count,
                "This archive has {n} entry, more than Glint opens ({most}).",
                "This archive has {n} entries, more than Glint opens ({most}).",
                &[("most", &format_count(read::MAX_ENTRIES))],
            ),
            Failure::NotFound => said(english!("It isn't there (anymore)."), &[]),
            Failure::NotAFolder => said(english!("It's a file, not a folder."), &[]),
            // A stop, which the window doesn't show.
            Failure::Cancelled => return f.write_str(crate::cancel::CANCELLED),
            // For translators: {error} is why, in Windows' words.
            Failure::NoRarReader(error) => said(
                english!("Glint couldn't start the process that reads RAR archives: {error}"),
                &[("error", &fsx::words(error))],
            ),
            Failure::Io(error) => return f.write_str(&fsx::words(error)),
        };
        f.write_str(&sentence)
    }
}

/// What an entry too big for it was to be extracted for ([`Failure::TooBig`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// A preview (or a thumbnail): what the preview's budget allows.
    Preview,
    /// Opening it, or an archive inside it.
    Open,
    /// A preview of a file on a phone or a camera, which has to be copied from there first.
    OnDevice,
}

/// What Glint doesn't read, of an archive or of one of its entries ([`Failure::Unreadable`]). Each says it as a
/// sentence in the interface's language.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Unreadable {
    /// A cabinet split across several files.
    SplitCabinet,
    /// A cabinet in a format version other than 1.
    CabinetVersion {
        /// The format's major version.
        major: u8,
        /// The format's minor version.
        minor: u8,
    },
    /// A 7z in a format version the reader doesn't know.
    SevenZipVersion {
        /// The format's major version.
        major: u8,
        /// The format's minor version.
        minor: u8,
    },
    /// A zip split into several files.
    SplitZip,
    /// Something else the zip reader doesn't read, as it says it.
    Zip(&'static str),
    /// A sparse file in a tar (GNU tar's `--sparse`).
    SparseTarFile,
    /// A tar entry split across several tar volumes.
    SplitTar,
    /// A RAR entry that goes on in the next volume, which isn't there: the volume's name.
    NextVolumeMissing(String),
    /// A RAR entry that begins in the volume before, which isn't there.
    VolumeBeforeMissing,
    /// A Windows Installer patch.
    InstallerPatch,
    /// A Windows Installer transform.
    InstallerTransform,
    /// A file that isn't a Windows Installer package.
    NotAnInstaller,
    /// An installer's entry in a cabinet that isn't next to the package: the cabinet's name.
    CabinetNotBeside(String),
    /// An installer's entry installed from a file next to the package, which isn't there: the file's path there.
    SourceMissing(String),
    /// An installer's entry installed from a file next to the package that isn't the size the package says: the
    /// file's path there.
    SourceWrongSize(String),
    /// What 7-Zip doesn't read.
    SevenZipCantOpen,
    /// An entry 7-Zip couldn't extract.
    SevenZipCantExtract,
    /// An entry whose name leads outside the archive.
    LeadsOutside,
}

impl fmt::Display for Unreadable {
    /// "Glint can't read it", and why, as one sentence in the interface's language. The zip reader's words go in as it
    /// gives them.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sentence = match self {
            Unreadable::SplitCabinet => said(
                english!("Glint can't read it: it's split across several cabinet files, which Glint doesn't read yet."),
                &[],
            ),
            Unreadable::CabinetVersion { major, minor } => said(
                english!("Glint can't read it: it's a cabinet in format version {major}.{minor}."),
                &[("major", &major.to_string()), ("minor", &minor.to_string())],
            ),
            Unreadable::SevenZipVersion { major, minor } => said(
                english!("Glint can't read it: it's a 7z in format version {major}.{minor}."),
                &[("major", &major.to_string()), ("minor", &minor.to_string())],
            ),
            Unreadable::SplitZip => said(
                english!("Glint can't read it: it's split into several files (a multi-volume zip)."),
                &[],
            ),
            Unreadable::Zip(why) => said(english!("Glint can't read it: {why}."), &[("why", why)]),
            Unreadable::SparseTarFile => said(
                english!("Glint can't read it: it's a sparse file (GNU tar's --sparse)."),
                &[],
            ),
            Unreadable::SplitTar => said(
                english!("Glint can't read it: it's split across several tar volumes."),
                &[],
            ),
            Unreadable::NextVolumeMissing(volume) => said(
                english!("Glint can't read it: it goes on in the next volume (“{volume}”), which isn't there."),
                &[("volume", volume)],
            ),
            Unreadable::VolumeBeforeMissing => said(
                english!("Glint can't read it: it begins in the volume before this one, which isn't there."),
                &[],
            ),
            Unreadable::InstallerPatch => said(
                english!(
                    "Glint can't read it: it's a Windows Installer patch, which holds changes to a package rather than its files."
                ),
                &[],
            ),
            Unreadable::InstallerTransform => said(
                english!(
                    "Glint can't read it: it's a Windows Installer transform, which holds changes to a package rather than its files."
                ),
                &[],
            ),
            Unreadable::NotAnInstaller => said(
                english!("Glint can't read it: it isn't a Windows Installer package."),
                &[],
            ),
            Unreadable::CabinetNotBeside(cabinet) => said(
                english!("Glint can't read it: it's in the cabinet “{cabinet}”, which isn't next to the package."),
                &[("cabinet", cabinet)],
            ),
            Unreadable::SourceMissing(file) => said(
                english!(
                    "Glint can't read it: it's installed from a file next to the package (“{file}”), which isn't there."
                ),
                &[("file", file)],
            ),
            Unreadable::SourceWrongSize(file) => said(
                english!(
                    "Glint can't read it: the file it's installed from, next to the package (“{file}”), isn't the size the package says."
                ),
                &[("file", file)],
            ),
            Unreadable::SevenZipCantOpen => {
                said(english!("Glint can't read it: 7-Zip doesn't read what's in it."), &[])
            }
            Unreadable::SevenZipCantExtract => said(english!("Glint can't read it: 7-Zip couldn't extract it."), &[]),
            Unreadable::LeadsOutside => said(
                english!("Glint can't read it: its name leads outside the archive."),
                &[],
            ),
        };
        f.write_str(&sentence)
    }
}

impl From<io::Error> for Failure {
    /// The failure for an I/O error. One that a reader of Glint's failed with (`Failure::into_io`) is that failure.
    /// Otherwise a missing file is [`Failure::NotFound`], a file that ends early is [`Failure::Damaged`], and anything
    /// else is [`Failure::Io`].
    fn from(e: io::Error) -> Self {
        let e = match e.downcast::<Failure>() {
            Ok(failure) => return failure,
            Err(e) => e,
        };
        match e.kind() {
            io::ErrorKind::NotFound => Failure::NotFound,
            io::ErrorKind::UnexpectedEof => Failure::Damaged(Damage::EndsEarly),
            _ => Failure::Io(Arc::new(e)),
        }
    }
}

impl Failure {
    /// Whether it failed for want of the archive's password: none yet, or the one given doesn't open it.
    #[must_use]
    pub fn wants_password(&self) -> bool {
        matches!(
            self,
            Failure::Encrypted | Failure::EncryptedList(_) | Failure::WrongPassword(_)
        )
    }

    /// This failure as an I/O error, for one of Glint's readers to fail with: whoever reads through the reader gets
    /// it back as it is from [`Failure::carried`], never from its words.
    pub(crate) fn into_io(self) -> io::Error {
        let kind = match &self {
            Failure::Damaged(_) => io::ErrorKind::InvalidData,
            Failure::NotFound => io::ErrorKind::NotFound,
            // Never `Interrupted`, even for a stop: `io::copy` would read again forever.
            Failure::Io(error) if error.kind() != io::ErrorKind::Interrupted => error.kind(),
            _ => io::ErrorKind::Other,
        };
        io::Error::new(kind, self)
    }

    /// The failure a reader of Glint's failed with inside `e` ([`Failure::into_io`]), if `e` is one.
    pub(crate) fn carried(e: &io::Error) -> Option<&Failure> {
        e.get_ref().and_then(|inner| inner.downcast_ref::<Failure>())
    }

    /// Names `archive` in a failure to read its list of entries for want of the right password.
    fn of_archive(self, archive: &str) -> Failure {
        match self {
            Failure::EncryptedList(at) if at.is_empty() => Failure::EncryptedList(archive.to_string()),
            Failure::WrongPassword(at) if at.is_empty() => Failure::WrongPassword(archive.to_string()),
            other => other,
        }
    }
}

/// Why an operation on an archive failed. The window shows the text, which is in the interface's language.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The archive or an entry in it couldn't be read.
    #[error(transparent)]
    Failure(#[from] Failure),
    /// The path isn't inside an archive.
    #[error("{}", said(english!("That isn't in an archive"), &[]))]
    NotInArchive,
    /// The file isn't in a format Glint reads.
    #[error("{}", said(english!("It isn't an archive Glint reads"), &[]))]
    NotAnArchive,
    /// There is nothing to put in an archive.
    #[error("{}", said(english!("The archive is empty"), &[]))]
    Empty,
    /// A tar has no password, so only zip or 7z can have one.
    #[error("{}", said(english!("A tar can't be password-protected: choose zip or 7z"), &[]))]
    TarPassword,
    /// The folder isn't one that an extraction made.
    #[error("{}", said(english!("That isn't a folder Glint extracted to"), &[]))]
    NotExtracted,
    /// The new file or folder couldn't be made, or it would have been inside an archive.
    #[error(transparent)]
    Fsx(#[from] fsx::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
    /// A new archive couldn't be made.
    #[error(transparent)]
    Compress(#[from] CompressError),
    /// Files couldn't be added to an archive.
    #[error(transparent)]
    Add(#[from] AddError),
}

/// Why `tar_gz_member` couldn't read a file from a tool's release.
#[derive(Debug, thiserror::Error)]
pub enum MemberError {
    /// The member isn't in the tar.
    #[error("{}", said(english!("{name} isn't in the download"), &[("name", .0.as_str())]))]
    NotFound(String),
    /// The tar ends in the middle of the member.
    #[error("{}", said(english!("{name} is cut short in the download"), &[("name", .0.as_str())]))]
    CutShort(String),
    /// The file isn't a readable gzip of a tar.
    #[error(transparent)]
    Failure(#[from] Failure),
    /// The file couldn't be read.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Runs `f`, turning a panic in an archive reader into an error: a damaged archive mustn't take the app down.
///
/// # Errors
///
/// Whatever `f` returns, or `Failure::Damaged` when `f` panics.
fn guarded<T>(f: impl FnOnce() -> Result<T, Failure>) -> Result<T, Failure> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err(Failure::Damaged(Damage::Senseless)))
}

/// One file out of a gzip-compressed tar (a tool's release, checked already): its bytes. `member` is
/// its path in the tar, "./" in front or not; at most `limit` bytes of the tar are read.
///
/// # Errors
///
/// When `file` can't be read or isn't a gzip of a readable tar, or `member` isn't in it or is cut short.
pub(crate) fn tar_gz_member(file: &Path, member: &str, limit: u64) -> Result<Vec<u8>, MemberError> {
    let mut tar = Vec::new();
    flate2::read::GzDecoder::new(io::BufReader::new(std::fs::File::open(file)?))
        .take(limit)
        .read_to_end(&mut tar)?;
    let entries = tar::walk(
        &mut io::Cursor::new(&tar[..]),
        10_000,
        &mut |r: &mut io::Cursor<&[u8]>, n| tar::read_through(r, n),
    )?;
    let plain = |path: &str| path.replace('\\', "/").trim_start_matches("./").to_ascii_lowercase();
    let wanted = plain(member);
    match entries.iter().find(|e| plain(&e.item.path) == wanted).map(|e| &e.data) {
        Some(tar::Data::At { offset, size }) => tar
            .get(usize_from_u64(*offset)..usize_from_u64(*offset + *size))
            .map(<[u8]>::to_vec)
            .ok_or_else(|| MemberError::CutShort(member.into())),
        _ => Err(MemberError::NotFound(member.into())),
    }
}

/// What `packed`, the bytes of a gzip file, unpacks to, when that is no more than `most` bytes.
///
/// # Errors
///
/// When `packed` isn't a gzip file or is damaged, and [`io::ErrorKind::FileTooLarge`] when there is more in it.
pub fn gunzip(packed: &[u8], most: u64) -> io::Result<Vec<u8>> {
    let mut unpacked = Vec::new();
    flate2::bufread::MultiGzDecoder::new(packed)
        .take(most.saturating_add(1))
        .read_to_end(&mut unpacked)?;
    if unpacked.len() as u64 > most {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(unpacked)
}

/// An archive read into memory: its entries as a tree, and how to get at their bytes.
pub struct Opened {
    /// Its own path as the UI writes it: the archive file, or an entry of another archive.
    path: String,
    /// The archive file on disk everything comes from, and its size and date when this was read.
    outer: String,
    stamp: (u64, i64),
    /// Whether it's a file in another archive that only a password opens.
    protected: bool,
    /// Where its bytes are: the archive file itself, or a temp copy of an archive in another one.
    file: PathBuf,
    format: Format,
    source: Source,
    tree: Tree,
    /// How long reading its list of entries took.
    read_ms: f64,
    /// [`State::clock`] when it was last asked for.
    used: AtomicU64,
    /// The file nodes of each solid block, in tree order, made the first time one is read together:
    /// after that a block is read over its own entries, not the whole archive.
    blocks: OnceLock<HashMap<usize, Vec<u32>>>,
}

impl fmt::Debug for Opened {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Opened")
            .field("path", &self.path)
            .field("outer", &self.outer)
            .field("file", &self.file)
            .field("format", &self.format)
            .finish_non_exhaustive()
    }
}

impl Opened {
    /// Whether only a password opens the entry `item`: this archive's, or that of an archive around it.
    fn is_protected(&self, item: read::ItemIndex) -> bool {
        self.protected || self.source.encrypted(item)
    }

    /// The file nodes of `block`, in tree order: what the archive-wide scan finds, in the order it
    /// finds it, worked out once for the whole archive.
    fn block_members(&self, block: usize) -> &[u32] {
        self.blocks
            .get_or_init(|| {
                let mut blocks: HashMap<usize, Vec<u32>> = HashMap::new();
                for (i, node) in self.tree.nodes.iter().enumerate() {
                    // A folder has no bytes of its own, and its item may be no entry at all.
                    if node.dir {
                        continue;
                    }
                    if let Some(b) = self.source.block_of(node.item as read::ItemIndex) {
                        blocks.entry(b).or_default().push(tree::number(i));
                    }
                }
                blocks
            })
            .get(&block)
            .map_or(&[], Vec::as_slice)
    }
}

/// What's read in one go: an archive (lowercase path) and a 7z block in it (true, its index) or a zip entry
/// (false, its index).
type Unit = (String, (bool, usize));

/// A temp copy of a file in an archive.
struct Copied {
    file: PathBuf,
    /// Whether only a password opens the file it's of.
    protected: bool,
    /// Whether it was opened in another program, which may still have it open.
    given: bool,
    /// Whether it's an archive, to be opened like a folder.
    nested: bool,
}

impl Copied {
    /// Whether it goes as soon as its archive's password is forgotten, and not only when the app closes.
    fn goes_when_locked(&self) -> bool {
        self.protected && !self.given
    }
}

#[derive(Default)]
struct State {
    /// Archives read, least recently used first.
    opened: Vec<Arc<Opened>>,
    /// Single entries extracted for previews, thumbnails and opening, by archive, entry and stamp.
    copies: HashMap<String, Copied>,
    copy_order: Vec<String>,
    /// Copies that aren't in `copies` any more and go with their archive's password, by the same keys.
    astray: Vec<(String, Copied)>,
    /// A lock for each 7z block (or zip entry) being extracted for previews and thumbnails.
    reading: HashMap<Unit, Arc<Mutex<()>>>,
    /// Running copies out of archives, by the tab that started each, to stop them.
    stages: HashMap<String, Arc<AtomicBool>>,
    /// Files `sniff` found to be archives though their names don't say so (lowercase path), with the
    /// size and date they had then.
    sniffed: HashMap<String, ((u64, i64), Format)>,
    /// First reads in progress (a compressed tar's whole stream), by archive (lowercase path), with
    /// its path as written, for their progress and Stop.
    scans: HashMap<String, (String, Arc<stream::Scan>)>,
    /// One read of each archive at a time: the listing, the preview and folder sizes asking at once
    /// share it.
    loading: HashMap<String, Arc<Mutex<()>>>,
    /// The password given for each archive (lowercase path, as the UI writes it), until `forget_passwords` forgets it.
    /// Known limit: one password is kept per archive. An entry under another password asks again, and that one replaces
    /// it.
    passwords: HashMap<String, Arc<Kept>>,
    /// Counts the times an archive in memory was asked for.
    clock: u64,
    /// `clock` as it was when [`State::let_go_unused`] last ran.
    rested: u64,
    /// The rounds of [`State::let_go_unused`] are under way.
    resting: bool,
}

impl State {
    /// `archive` was asked for now.
    fn used(&mut self, archive: &Opened) {
        self.clock += 1;
        archive.used.store(self.clock, Ordering::Relaxed);
    }

    /// Whether `archive` goes once nothing asks for it: it is read again in a moment.
    fn rests(archive: &Opened) -> bool {
        archive.read_ms < SOON_READ_AGAIN
    }

    /// Takes out the archives that nothing asked for since the call before this one, but for those that are slow to
    /// read. A tab that is in one reads it again at its next step.
    fn let_go_unused(&mut self) -> Vec<Arc<Opened>> {
        let before = std::mem::replace(&mut self.rested, self.clock);
        let unused = |archive: &Arc<Opened>| Self::rests(archive) && archive.used.load(Ordering::Relaxed) <= before;
        let (gone, kept) = std::mem::take(&mut self.opened).into_iter().partition(unused);
        self.opened = kept;
        gone
    }

    /// Drops the archive at `key` (lowercase), and archives in it, from memory: they're read again, with the password
    /// they have then.
    fn drop_archive(&mut self, key: &str) {
        let inside = format!("{key}\\");
        self.opened.retain(|o| {
            let path = o.path.to_lowercase();
            path != key && !path.starts_with(&inside)
        });
    }
}

/// Shared by listings, previews, thumbnails and searches, which reach an archive by its path alone.
static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State::default()));

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A place in an archive: the innermost archive a path goes into and a node of its tree, whether
/// everything on the way was in memory, and how long reading what wasn't took.
struct Spot {
    archive: Arc<Opened>,
    node: u32,
    cached: bool,
    read_ms: f64,
}

impl Spot {
    fn node(&self) -> &tree::Node {
        self.archive.tree.node(self.node)
    }
}

/// At start, on a thread of its own: what earlier runs left in the temp folder goes, except copies that are or may be
/// on the clipboard.
pub fn sweep() {
    extract::sweep();
}

/// When the app closes: this run's temp copies go.
pub fn finish() {
    extract::finish();
}

/// Whether the file at `path` is a copy that Glint made itself in the temp folder: it goes once Windows' file engine has
/// copied it from there, or once it is off the clipboard.
#[must_use]
pub fn is_staged(path: &Path) -> bool {
    extract::is_ours(path)
}

/// How far a staging has come: `done` of `total` (the unit is the work's; `total` is 0 while it isn't known).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StageProgress {
    /// Units finished so far.
    pub done: u64,
    /// Units the work takes. 0 while it isn't known.
    pub total: u64,
}

impl StageProgress {
    /// The whole percent `done` of `total` is, at most 100; 0 while the total isn't known.
    #[must_use]
    pub fn percent(&self) -> u8 {
        if self.total == 0 {
            return 0;
        }
        let percent = u128::from(self.done) * 100 / u128::from(self.total);
        u8::try_from(percent.min(100)).unwrap_or(100)
    }
}

#[cfg(test)]
mod proptests;
#[cfg(test)]
mod tests;
