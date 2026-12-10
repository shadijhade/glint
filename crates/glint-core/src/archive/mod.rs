//! Archives opened like folders, read-only: zip, 7z, RAR, cabinets, installer packages, tar and single compressed
//! files. A path goes on into an archive the way it goes into a folder (`C:\Downloads\photos.zip\2024\summer`), and
//! archives inside archives open the same way. An archive's list of entries is read once, without extracting anything,
//! into a tree of folders kept in memory while it's in use.
//!
//! Entries are extracted only when something needs their bytes: one at a time for previews, thumbnails and opening a
//! file (see `extract`), or a selection at a time into a staging folder that Windows' file engine copies from.
//!
//! Safety: names are kept inside the folder they're extracted to (no "zip slip"), each entry is cut off at its declared
//! size, bombs and extractions that wouldn't fit are refused, and a damaged archive is an error, never a crash.

mod add;
pub use add::Error as AddError;
mod cab;
mod codec;
mod compress;
pub use compress::{Error as CompressError, Format as CompressFormat};
mod copies;
pub use copies::{archive_extract, read_prefix, thumbnail_source};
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
pub(crate) mod rar;
mod read;
mod search;
pub use search::search;
mod sizes;
pub use sizes::{Sizes, Usage, folder_sizes, usage};
mod staging;
pub use staging::{
    Skipped, Staged, archive_add, archive_compress, archive_extract_here, archive_stage, archive_unstage,
    cancel_archive_stage,
};
mod stream;
mod tar;
pub(crate) mod tree;
mod unlock;
pub use unlock::archive_unlock;

use crate::fsx;
use crate::host::async_runtime::JoinError;
use glint_model::format::format_size;
use glint_model::num::usize_from_u64;
pub use read::Format;
use read::Source;
use std::collections::HashMap;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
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
/// Extracted copies for previews, thumbnails and opening, kept for reuse while the app runs.
const COPIES_KEPT: usize = 2_000;

/// Why something in an archive couldn't be read or extracted. The text is a sentence about the entry or the archive.
#[derive(Debug, Clone, thiserror::Error)]
pub enum Failure {
    /// The entry is password-protected, and its archive has no password yet.
    #[error("It's password-protected: its preview takes the password.")]
    Encrypted,
    /// A 7z or RAR whose list of entries is itself encrypted: the archive as the UI writes it, once
    /// `opened` knows it.
    #[error("This archive is password-protected, its list of files included.")]
    EncryptedList(String),
    /// The password given for the archive doesn't open it: the archive as the UI writes it, when it's
    /// its list of entries that didn't open.
    #[error("The password doesn't open it.")]
    WrongPassword(String),
    /// Compressed with a method Glint doesn't have ("MP3", "Quantum").
    #[error("It's compressed with {0}, which Glint can't read.")]
    Unsupported(String),
    /// Something else Glint doesn't read, and what.
    #[error("Glint can't read it: {0}.")]
    Unreadable(Unreadable),
    /// A disk image or an installer, which 7-Zip reads, before 7-Zip is installed.
    #[error(
        "Glint can't read it: 7-Zip isn't installed: Settings → Tools installs it with one click, then this opens."
    )]
    NoSevenZip,
    /// The archive is cut short or a check on it failed. Holds what is wrong, as a phrase.
    #[error("The archive is damaged: {0}.")]
    Damaged(String),
    /// The entry expands far beyond what is stored of it. Holds the figures, as a phrase.
    #[error("Glint won't extract it, because it looks like a zip bomb: {0}.")]
    Bomb(String),
    /// Bigger (or deeper in a solid block) than `what` may extract.
    #[error("It's too big to {what} from inside the archive ({}). Copy it out first.", format_size(*.size))]
    TooBig {
        /// The entry's size in bytes.
        size: u64,
        /// The action that was refused, as the sentence needs it ("preview", "open").
        what: &'static str,
    },
    /// The drive that receives the files is too full.
    #[error("There isn't enough free space: it needs {}, and {} is free.", format_size(*.need), format_size(*.free))]
    NoSpace {
        /// The bytes the extraction needs.
        need: u64,
        /// The bytes free on the drive.
        free: u64,
    },
    /// The number of entries the archive lists.
    #[error(
        "This archive has {} entries, more than Glint opens ({}).",
        count_text(*.0 as u64),
        count_text(read::MAX_ENTRIES as u64)
    )]
    TooManyEntries(usize),
    /// The entry isn't in the archive.
    #[error("It isn't there (anymore).")]
    NotFound,
    /// The entry is a file, where a folder was needed.
    #[error("It's a file, not a folder.")]
    NotAFolder,
    /// The window or the tab stopped the read.
    #[error("cancelled")]
    Cancelled,
    /// Any other read error, with its text.
    #[error("{0}")]
    Io(String),
}

/// What Glint doesn't read, of an archive or of one of its entries ([`Failure::Unreadable`]). Each says it as a
/// phrase about the entry or the archive.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Unreadable {
    /// A cabinet split across several files.
    #[error("it's split across several cabinet files, which Glint doesn't read yet")]
    SplitCabinet,
    /// A cabinet in a format version other than 1.
    #[error("it's a cabinet in format version {major}.{minor}")]
    CabinetVersion {
        /// The format's major version.
        major: u8,
        /// The format's minor version.
        minor: u8,
    },
    /// A 7z in a format version the reader doesn't know.
    #[error("it's a 7z in format version {major}.{minor}")]
    SevenZipVersion {
        /// The format's major version.
        major: u8,
        /// The format's minor version.
        minor: u8,
    },
    /// A zip split into several files.
    #[error("it's split into several files (a multi-volume zip)")]
    SplitZip,
    /// Something else the zip reader doesn't read, as it says it.
    #[error("{0}")]
    Zip(&'static str),
    /// A sparse file in a tar (GNU tar's `--sparse`).
    #[error("it's a sparse file (GNU tar's --sparse)")]
    SparseTarFile,
    /// A tar entry split across several tar volumes.
    #[error("it's split across several tar volumes")]
    SplitTar,
    /// A RAR entry that goes on in the next volume, which isn't there: the volume's name.
    #[error("it goes on in the next volume (“{0}”), which isn't there")]
    NextVolumeMissing(String),
    /// A RAR entry that begins in the volume before, which isn't there.
    #[error("it begins in the volume before this one, which isn't there")]
    VolumeBeforeMissing,
    /// A symbolic link from an older RAR, whose target UnRAR doesn't pass on.
    #[error("it's a symbolic link from an older RAR, whose target UnRAR doesn't pass on")]
    OldRarLink,
    /// A Windows Installer patch.
    #[error("it's a Windows Installer patch, which holds changes to a package rather than its files")]
    InstallerPatch,
    /// A Windows Installer transform.
    #[error("it's a Windows Installer transform, which holds changes to a package rather than its files")]
    InstallerTransform,
    /// A file that isn't a Windows Installer package.
    #[error("it isn't a Windows Installer package")]
    NotAnInstaller,
    /// An installer's entry in a cabinet that isn't next to the package: the cabinet's name.
    #[error("it's in the cabinet “{0}”, which isn't next to the package")]
    CabinetNotBeside(String),
    /// An installer's entry installed from a file next to the package, which isn't there: the file's path there.
    #[error("it's installed from a file next to the package (“{0}”), which isn't there")]
    SourceMissing(String),
    /// An installer's entry installed from a file next to the package that isn't the size the package says: the
    /// file's path there.
    #[error("the file it's installed from, next to the package (“{0}”), isn't the size the package says")]
    SourceWrongSize(String),
    /// What 7-Zip doesn't read.
    #[error("7-Zip doesn't read what's in it")]
    SevenZipCantOpen,
    /// An entry 7-Zip couldn't extract.
    #[error("7-Zip couldn't extract it")]
    SevenZipCantExtract,
    /// An entry whose name leads outside the archive.
    #[error("its name leads outside the archive")]
    LeadsOutside,
}

impl From<io::Error> for Failure {
    fn from(e: io::Error) -> Self {
        Failure::from_io(&e)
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

    /// The failure for an I/O error. One that a reader of Glint's failed with (`Failure::into_io`) is that failure.
    /// Otherwise a missing file is [`Failure::NotFound`], a file that ends early is [`Failure::Damaged`], and anything
    /// else is [`Failure::Io`].
    #[must_use]
    pub fn from_io(e: &io::Error) -> Failure {
        if let Some(failure) = Failure::carried(e) {
            return failure.clone();
        }
        match e.kind() {
            io::ErrorKind::NotFound => Failure::NotFound,
            io::ErrorKind::UnexpectedEof => Failure::Damaged("it ends too early (is it complete?)".into()),
            _ => Failure::Io(e.to_string()),
        }
    }

    /// This failure as an I/O error, for one of Glint's readers to fail with: whoever reads through the reader gets
    /// it back as it is from [`Failure::carried`], never from its words.
    pub(crate) fn into_io(self) -> io::Error {
        let kind = match self {
            Failure::Damaged(_) => io::ErrorKind::InvalidData,
            Failure::NotFound => io::ErrorKind::NotFound,
            // Never `Interrupted`, even for a stop: `io::copy` would read again forever.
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

/// Why an operation on an archive failed. The window shows the text.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The archive or an entry in it couldn't be read.
    #[error(transparent)]
    Failure(#[from] Failure),
    /// The path isn't inside an archive.
    #[error("That isn't in an archive")]
    NotInArchive,
    /// The file isn't in a format Glint reads.
    #[error("It isn't an archive Glint reads")]
    NotAnArchive,
    /// There is nothing to put in an archive.
    #[error("The archive is empty")]
    Empty,
    /// A tar has no password, so only zip or 7z can have one.
    #[error("A tar can't be password-protected: choose zip or 7z")]
    TarPassword,
    /// The folder isn't one that an extraction made.
    #[error("That isn't a folder Glint extracted to")]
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
    #[error("{0} isn't in the download")]
    NotFound(String),
    /// The tar ends in the middle of the member.
    #[error("{0} is cut short in the download")]
    CutShort(String),
    /// The file isn't a readable gzip of a tar.
    #[error(transparent)]
    Failure(#[from] Failure),
    /// The file couldn't be read.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// "17,543,859".
fn count_text(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Runs `f`, turning a panic in an archive reader into an error: a damaged archive mustn't take the app down.
///
/// # Errors
///
/// Whatever `f` returns, or `Failure::Damaged` when `f` panics.
fn guarded<T>(f: impl FnOnce() -> Result<T, Failure>) -> Result<T, Failure> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err(Failure::Damaged("Glint couldn't make sense of it".into())))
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

/// An archive read into memory: its entries as a tree, and how to get at their bytes.
pub struct Opened {
    /// Its own path as the UI writes it: the archive file, or an entry of another archive.
    path: String,
    /// The archive file on disk everything comes from, and its size and date when this was read.
    outer: String,
    stamp: (u64, i64),
    /// Where its bytes are: the archive file itself, or a temp copy of an archive in another one.
    file: PathBuf,
    format: Format,
    source: Source,
    tree: Tree,
    /// How long reading its list of entries took.
    read_ms: f64,
}

impl std::fmt::Debug for Opened {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Opened")
            .field("path", &self.path)
            .field("outer", &self.outer)
            .field("file", &self.file)
            .field("format", &self.format)
            .finish_non_exhaustive()
    }
}

/// What's read in one go: an archive (lowercase path) and a 7z block in it (true, its index) or a zip entry (false, its index).
type Unit = (String, (bool, usize));

#[derive(Default)]
struct State {
    /// Archives read, least recently used first.
    opened: Vec<Arc<Opened>>,
    /// Single entries extracted for previews, thumbnails and opening, by archive, entry and stamp.
    copies: HashMap<String, PathBuf>,
    copy_order: Vec<String>,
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
    /// The password given for each archive (lowercase path, as the UI writes it), while the app runs.
    /// Known limit: one password is kept per archive. An entry under another password asks again, and that one replaces
    /// it.
    passwords: HashMap<String, String>,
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

/// At start: what earlier runs left in the temp folder goes (on a thread of its own).
pub fn sweep(on_clipboard: &[String]) {
    extract::sweep(on_clipboard);
}

/// When the app closes: this run's temp copies go.
pub fn finish() {
    extract::finish();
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
mod tests;
