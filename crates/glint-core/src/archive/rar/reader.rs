//! RAR archives read with the `rars` crate, which is Rust alone. Only the worker process calls it (worker.rs).
//!
//! It reads an archive's files into frames and never writes one. A damaged archive is read for what it still holds: its
//! list goes on past a damaged header, and a file that fails doesn't stop the ones after it.
//!
//! An archive's entries are numbered as they come, a file split over volumes once. Listing and reading find them the
//! same way, so an entry's number in the list is its number here.

use super::super::read::zip_name;
use super::worker::{Ask, Header, Link, Say, Trouble, What, data, say};
use glint_model::paths::into_text;
use glint_win::security::secret::{Plain, Secret};
use rars::read_session::ReadSession;
use rars::volume_name::{self, VolumeNaming};
use rars::{
    Archive, ArchiveFamily, ArchiveMember, ArchiveMemberRef, ArchiveReadOptions, ArchiveReader, AttrSource, Error,
    ErrorKind, ExtractionErrorAction, rar15_40, rar50,
};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{self, Write};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The largest dictionary read with, as in WinRAR, which asks before it uses a larger one.
const MAX_DICTIONARY: u64 = 4 << 30;
/// The most memory unpacking may take: the largest dictionary, and what it needs beside it.
const MAX_WORKSPACE: u64 = MAX_DICTIONARY + (256 << 20);
/// The most headers read of a volume: twice the entries Glint lists, each of which may have one more beside it.
const MAX_HEADERS: usize = 4_000_000;
/// The longest name or link target passed on, in characters (Windows' paths stop well before).
const MAX_NAME: usize = 32 << 10;

/// Answers `ask` on `out`. The archive is closed before the last thing said, so whoever asked may then move or delete
/// it. An error is `out` gone: whoever asked has what it wanted.
///
/// # Errors
///
/// When `out` can't be written to (whoever asked is gone).
pub(super) fn answer<W: Write + Send + 'static>(ask: &Ask, mut out: W) -> io::Result<()> {
    // Plain only in the process that reads with it, which ends with the answer.
    let password = ask
        .password
        .as_ref()
        .map(|sealed| Secret::received(sealed.clone()).reveal());
    let archive = match password.transpose() {
        Ok(password) => Asked {
            first: PathBuf::from(OsString::from_wide(&ask.path)),
            password,
        },
        Err(error) => return say(&mut out, &Say::NotOpened(Trouble::Windows(error.code().0))),
    };
    match &ask.what {
        What::List => {
            let last = list(&archive, &mut out)?;
            say(&mut out, &last)
        }
        What::Read { headers, solid } => {
            let serving = Arc::new(Mutex::new(Serving {
                out,
                next: VecDeque::new(),
                now: Now::Between,
                gone: false,
            }));
            let last = read(&archive, headers, *solid, &serving)?;
            lock(&serving).say(&last)
        }
    }
}

/// Says each header. The last thing to say comes back: that the list is whole, or what ended it early.
///
/// # Errors
///
/// When `out` can't be written to.
fn list(archive: &Asked, out: &mut dyn Write) -> io::Result<Say> {
    let mut volumes = Volumes::of(archive);
    let mut damage = None;
    let mut counted = Counted::default();
    // The last header read: it waits for the parts of its file in later volumes, the last of which knows its size.
    let mut last: Option<Header> = None;
    loop {
        let volume = match volumes.next(counted.goes_on) {
            Ok(Some(volume)) => volume,
            Err(why) if volumes.read == 0 => return Ok(Say::NotOpened(why)),
            // The last file goes on where it can't be followed.
            Err(why) if counted.goes_on => {
                damage = None;
                if let Some(header) = last.take() {
                    say(out, &Say::Header(header))?;
                }
                say(out, &Say::End(Some(why)))?;
                break;
            }
            // Without its other volumes, a set's files so far are still whole.
            Ok(None) | Err(Trouble::NoVolume(_)) => break,
            Err(why) => {
                damage = Some(why);
                break;
            }
        };
        if volumes.read == 1 {
            let solid = is_solid(&volume.archive);
            say(out, &Say::Opened { solid })?;
        }
        damage = damage.or(volume.damage);
        for part in volume.archive.member_refs() {
            let (_, begins) = counted.count(part);
            let member = part.to_owned();
            match &mut last {
                Some(header) if !begins => {
                    header.packed = header.packed.saturating_add(member.meta.packed_size);
                    header.size = member.meta.unpacked_size;
                }
                _ => {
                    if let Some(header) = last.replace(header(&member)) {
                        say(out, &Say::Header(header))?;
                    }
                }
            }
        }
    }
    if let Some(header) = last {
        say(out, &Say::Header(header))?;
    }
    Ok(Say::Done(damage))
}

/// Unpacks the entries wanted (`headers`, in order), sending their bytes, and in a solid archive the ones before them.
/// The last thing to say comes back: that it's done, or why the entries left weren't read.
///
/// # Errors
///
/// When the output can't be written to.
fn read<W: Write + Send + 'static>(
    archive: &Asked,
    headers: &[usize],
    solid: bool,
    serving: &Arc<Mutex<Serving<W>>>,
) -> io::Result<Say> {
    let Some(&last) = headers.last() else {
        return Ok(Say::Done(None));
    };
    let mut volumes = Volumes::of(archive);
    let mut set: Vec<Volume> = Vec::new();
    let mut counted = Counted::default();
    // Why the set's volumes ended before the last entry wanted, if they did.
    let mut ended = None;
    while counted.entries <= last || (counted.entries == last + 1 && counted.goes_on) {
        match volumes.next(counted.goes_on) {
            Ok(Some(mut volume)) => {
                volume.number(&mut counted);
                volume.keep(|entry| {
                    entry <= last && !counted.cut.contains(&entry) && (solid || headers.binary_search(&entry).is_ok())
                });
                set.push(volume);
            }
            Ok(None) => break,
            Err(why) if set.is_empty() => return Ok(Say::NotOpened(why)),
            Err(why) => {
                ended = Some(why);
                break;
            }
        }
    }
    {
        let mut entries: Vec<usize> = set.iter().flat_map(|volume| volume.entries.iter().copied()).collect();
        // A file split over volumes has a part in each.
        entries.dedup();
        lock(serving).next = entries
            .into_iter()
            .map(|entry| (entry, headers.binary_search(&entry).ok()))
            .collect();
    }
    let salvage = set.iter().any(|volume| volume.damage.is_some());
    loop {
        // Entries served, or that failed, are left out; so are the volumes before the first one left.
        let Some(first) = lock(serving).next.front().map(|&(entry, _)| entry) else {
            return Ok(Say::Done(ended));
        };
        for volume in &mut set {
            volume.keep(|entry| entry >= first);
        }
        let empty = set.iter().take_while(|volume| volume.entries.is_empty()).count();
        set.drain(..empty);
        let archives: Vec<Archive> = set.iter().map(|volume| volume.archive.clone()).collect();
        let Err(error) = unpack(
            &archives,
            archive.options().with_salvage(salvage),
            serving,
            ended.as_ref(),
        ) else {
            return Ok(Say::Done(ended));
        };
        let mut serving = lock(serving);
        if serving.gone {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        // What stopped it all is the end of the entry it was at, or about to begin.
        let why = trouble(&error, ended.as_ref());
        serving.end(Some(why.clone()))?;
        // The other entries need only their own data, except in a solid archive.
        if solid {
            return Ok(Say::Done(Some(why)));
        }
    }
}

/// Unpacks every file of `archives`, a set's volumes in order, into `serving`. `ended` is why the set isn't whole.
///
/// # Errors
///
/// When what's left can't be read: one entry's failure is that entry's end, and doesn't come back here.
fn unpack<W: Write + Send + 'static>(
    archives: &[Archive],
    options: ArchiveReadOptions<'_>,
    serving: &Arc<Mutex<Serving<W>>>,
    ended: Option<&Trouble>,
) -> rars::Result<()> {
    let failed = |_: &ArchiveMember, error: &Error| {
        let mut serving = lock(serving);
        // Without anyone left to tell, the rest needn't be read.
        Ok(if serving.gone || serving.end(Some(trouble(error, ended))).is_err() {
            ExtractionErrorAction::Abort
        } else {
            ExtractionErrorAction::Continue
        })
    };
    rars::extract_volumes_with_links(
        archives,
        options.with_member_error_handler(&failed),
        |_| {
            lock(serving).begin()?;
            Ok(Box::new(Unpacked(Arc::clone(serving))))
        },
        // An older RAR's symlink is a file whose data is its target.
        |_, link| {
            let mut serving = lock(serving);
            serving.begin()?;
            serving.data(link.target())?;
            Ok(serving.end(None)?)
        },
    )
}

/// Where the reading is.
#[derive(Clone, Copy)]
enum Now {
    /// Between two entries.
    Between,
    /// In one that was asked for.
    Wanted,
    /// In one that's only read through, on the way to those.
    Passed,
}

/// What the archive's data goes to: whoever asked, one entry after another.
struct Serving<W> {
    out: W,
    /// The entries still to come, each with its place in what was asked when it's wanted (the others of a solid archive
    /// are only read through).
    next: VecDeque<(usize, Option<usize>)>,
    now: Now,
    /// Whoever asked is gone: `out` can't be written to.
    gone: bool,
}

impl<W: Write> Serving<W> {
    /// Says `what`.
    ///
    /// # Errors
    ///
    /// When `out` can't be written to.
    fn say(&mut self, what: &Say) -> io::Result<()> {
        say(&mut self.out, what).inspect_err(|_| self.gone = true)
    }

    /// The next entry's data comes now.
    ///
    /// # Errors
    ///
    /// When `out` can't be written to.
    fn begin(&mut self) -> io::Result<()> {
        if let Some((_, Some(place))) = self.next.pop_front() {
            self.now = Now::Wanted;
            self.say(&Say::Begin(place))
        } else {
            self.now = Now::Passed;
            Ok(())
        }
    }

    /// Bytes of the entry begun: sent on, or only counted when it's read through.
    ///
    /// # Errors
    ///
    /// When `out` can't be written to.
    fn data(&mut self, bytes: &[u8]) -> io::Result<()> {
        if matches!(self.now, Now::Wanted) {
            data(&mut self.out, bytes).inspect_err(|_| self.gone = true)
        } else {
            self.say(&Say::Through(bytes.len() as u64))
        }
    }

    /// The entry is done, or failed: one that did before its first byte wasn't begun.
    ///
    /// # Errors
    ///
    /// When `out` can't be written to.
    fn end(&mut self, why: Option<Trouble>) -> io::Result<()> {
        if matches!(self.now, Now::Between) {
            self.begin()?;
        }
        match std::mem::replace(&mut self.now, Now::Between) {
            Now::Wanted => self.say(&Say::End(why)),
            Now::Passed | Now::Between => Ok(()),
        }
    }
}

/// Where the reader writes an entry's bytes. It flushes once, after the last byte and once the checksum is right.
struct Unpacked<W>(Arc<Mutex<Serving<W>>>);

impl<W: Write> Write for Unpacked<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        lock(&self.0).data(bytes)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        lock(&self.0).end(None)
    }
}

fn lock<W>(serving: &Mutex<Serving<W>>) -> MutexGuard<'_, Serving<W>> {
    serving.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The entries counted so far, over the volumes read.
#[derive(Default)]
struct Counted {
    entries: usize,
    /// Whether the last one goes on in the next volume.
    goes_on: bool,
    /// The ones that begin in a volume that isn't there.
    cut: Vec<usize>,
}

impl Counted {
    /// Counts `part`, the next one in the archive: the entry it's of, and whether that entry begins with it.
    fn count(&mut self, part: ArchiveMemberRef<'_>) -> (usize, bool) {
        let begins = !(self.goes_on && part.is_split_before());
        if begins {
            if part.is_split_before() {
                self.cut.push(self.entries);
            }
            self.entries += 1;
        }
        self.goes_on = part.is_split_after();
        (self.entries - 1, begins)
    }
}

/// A volume's headers.
struct Volume {
    archive: Archive,
    /// The entry each of its files and folders is, or is a part of.
    entries: Vec<usize>,
    /// What's wrong with its headers, when it was read past damage.
    damage: Option<Trouble>,
}

impl Volume {
    /// Counts the volume's entries on from `counted`.
    fn number(&mut self, counted: &mut Counted) {
        self.entries = self.archive.member_refs().map(|part| counted.count(part).0).collect();
    }

    /// Leaves out the entries that `wanted` doesn't want, and those without data: folders and links.
    fn keep(&mut self, wanted: impl Fn(usize) -> bool) {
        let kept: Vec<bool> = self
            .archive
            .member_refs()
            .zip(&self.entries)
            .map(|(part, &entry)| part.has_payload() && wanted(entry))
            .collect();
        let mut of_file = kept.iter().copied();
        let mut keep = || of_file.next().unwrap_or(false);
        match &mut self.archive {
            Archive::Rar13(archive) => archive.entries.retain(|_| keep()),
            Archive::Rar15To40(archive) => archive
                .blocks
                .retain(|block| !matches!(block, rar15_40::Block::File(_)) || keep()),
            Archive::Rar50Plus(archive) => archive
                .blocks
                .retain(|block| !matches!(block, rar50::Block::File(_)) || keep()),
            _ => {}
        }
        let mut kept = kept.into_iter();
        self.entries.retain(|_| kept.next().unwrap_or(false));
    }
}

/// An archive's volumes, read one after another.
struct Volumes<'a> {
    first: PathBuf,
    /// The first one's place in its set, by its name: the volumes before it may not be here.
    place: usize,
    options: ArchiveReadOptions<'a>,
    /// Makes an encrypted set's key only once.
    session: ReadSession<'a>,
    /// How many were read.
    read: usize,
    /// How the set names its volumes, and whether another follows the last one read, when its headers say.
    naming: VolumeNaming,
    more: Option<bool>,
}

impl<'a> Volumes<'a> {
    fn of(archive: &'a Asked) -> Volumes<'a> {
        let options = archive.options();
        Volumes {
            place: volume_name::parse(&archive.first)
                .and_then(|name| name.index)
                .unwrap_or(0),
            first: archive.first.clone(),
            options,
            session: ReadSession::new(options),
            read: 0,
            naming: VolumeNaming::Part,
            more: Some(true),
        }
    }

    /// The next volume, `None` when there's no other. `goes_on` says that a file of the last one goes on in it.
    ///
    /// # Errors
    ///
    /// When it isn't there, though it has to be, or can't be read.
    fn next(&mut self, goes_on: bool) -> Result<Option<Volume>, Trouble> {
        if self.more == Some(false) && !goes_on {
            return Ok(None);
        }
        let path = self.path();
        let (archive, damage) = match self.headers(&path) {
            Ok(headers) => headers,
            // The first one isn't there: Windows says so.
            Err(error) if self.read > 0 && is_missing(&error) => {
                return if goes_on || self.more == Some(true) {
                    Err(Trouble::NoVolume(into_text(path.file_name().unwrap_or_default())))
                } else {
                    Ok(None)
                };
            }
            Err(error) => return Err(trouble(&error, None)),
        };
        self.read += 1;
        self.naming = archive.volume_naming();
        self.more = archive.has_next_volume();
        Ok(Some(Volume {
            archive,
            entries: Vec::new(),
            damage,
        }))
    }

    /// Where the next volume is: named the set's own way, or, when that isn't there, the other way (some people
    /// rename their volumes).
    fn path(&self) -> PathBuf {
        if self.read == 0 {
            return self.first.clone();
        }
        let place = self.place + self.read;
        let part =
            volume_name::part_width(&self.first).and_then(|width| volume_name::part_style(&self.first, place, width));
        let old = volume_name::old_style(&self.first, place);
        let names = match self.naming {
            VolumeNaming::Part => [part, old],
            VolumeNaming::Old => [old, part],
        };
        let mut names = names.into_iter().flatten();
        let own = names.next().unwrap_or_else(|| self.first.clone());
        if own.is_file() {
            return own;
        }
        names.find(|other| other.is_file()).unwrap_or(own)
    }

    /// The headers of the volume at `path`. A damaged one is read again for what it still holds, and what's wrong with
    /// it comes along.
    ///
    /// # Errors
    ///
    /// When it can't be read, or has nothing left to read.
    fn headers(&mut self, path: &Path) -> rars::Result<(Archive, Option<Trouble>)> {
        let error = match self.session.read_path(path) {
            Ok(archive) => return Ok((archive, None)),
            Err(error) => error,
        };
        if !matches!(error.kind(), ErrorKind::InvalidArchive | ErrorKind::ChecksumMismatch) {
            return Err(error);
        }
        match ArchiveReader::read_path_with_options(path, self.options.with_salvage(true)) {
            Ok(archive) => Ok((archive, Some(trouble(&error, None)))),
            Err(_) => Err(error),
        }
    }
}

/// The archive that is asked about.
struct Asked {
    /// Its first volume.
    first: PathBuf,
    password: Option<Plain>,
}

impl Asked {
    /// How it's read.
    fn options(&self) -> ArchiveReadOptions<'_> {
        ArchiveReadOptions::with_optional_password(self.password.as_deref().map(str::as_bytes))
            .with_max_header_count(MAX_HEADERS as u64)
            .with_max_rar50_dictionary_bytes(MAX_DICTIONARY)
            .with_max_reader_workspace_bytes(MAX_WORKSPACE)
    }
}

/// Whether an entry needs the ones before it. The files' own headers say so too, when the archive's doesn't.
fn is_solid(archive: &Archive) -> bool {
    archive.is_solid() || archive.member_refs().any(ArchiveMemberRef::is_solid)
}

/// What an error means. `ended` is why the archive's volumes ended early, if they did, which names the missing one.
fn trouble(error: &Error, ended: Option<&Trouble>) -> Trouble {
    let cause = error.root_cause();
    match cause.kind() {
        ErrorKind::PasswordRequired => Trouble::NoPassword,
        ErrorKind::BadPassword => Trouble::WrongPassword,
        ErrorKind::ChecksumMismatch => Trouble::Checksum,
        ErrorKind::ResourceLimit => match cause {
            Error::HeaderCountLimitExceeded { .. } => Trouble::TooMany(MAX_HEADERS),
            _ => Trouble::NoMemory,
        },
        _ => match (cause, ended) {
            // An older RAR's file, whose password only its checksum tells: it's damaged, or has another password than
            // the entries before it.
            (Error::CorruptEncryptedData, _) => Trouble::WrongPassword,
            (Error::UnsupportedSignature, _) => Trouble::NotRar,
            (Error::MissingVolume, Some(ended)) => ended.clone(),
            _ => windows_error(cause).map_or_else(|| Trouble::Damaged(cause.to_string()), Trouble::Windows),
        },
    }
}

/// Windows' error, when reading the file failed with one.
fn windows_error(cause: &Error) -> Option<i32> {
    match cause {
        Error::Io(error) => error.source().downcast_ref::<io::Error>()?.raw_os_error(),
        _ => None,
    }
}

/// Whether a volume couldn't be read because it isn't there.
fn is_missing(error: &Error) -> bool {
    matches!(error.root_cause(), Error::Io(error) if error.kind == io::ErrorKind::NotFound)
}

/// A header, as Glint lists it.
fn header(member: &ArchiveMember) -> Header {
    let meta = &member.meta;
    let attrs = u32::try_from(meta.file_attr).unwrap_or(0);
    let link = member.readable_redirection().map(|link| {
        let target = text(&String::from_utf8_lossy(&link.target_name));
        match link.redirection_type {
            4 | 5 => Link::Same(separated(&target, meta.family)),
            _ => Link::To(target),
        }
    });
    Header {
        name: text(&separated(&zip_name(&meta.name, member.name_is_unicode()), meta.family)),
        dir: meta.is_directory,
        size: meta.unpacked_size,
        packed: meta.packed_size,
        modified: meta.modification_time().map_or(0, |time| {
            time.unix_seconds()
                .saturating_mul(1000)
                .saturating_add(i64::from(time.nanoseconds() / 1_000_000))
        }),
        attrs: match meta.attr_source() {
            AttrSource::Dos => attrs & 0x27,
            AttrSource::Unix => u32::from(attrs & 0o222 == 0),
            _ => 0,
        },
        encrypted: meta.is_encrypted,
        begins_before: meta.is_split_before,
        link,
    }
}

/// A path of the archive with Windows' separators. RAR 5 separates with `/` alone: a `\` there is a character of a name
/// Windows can't have.
fn separated(path: &str, family: ArchiveFamily) -> String {
    let path = if family == ArchiveFamily::Rar50Plus {
        path.replace('\\', "_")
    } else {
        path.to_string()
    };
    path.replace('/', "\\")
}

/// `text` as far as it's passed on.
fn text(text: &str) -> String {
    text.chars().take(MAX_NAME).collect()
}
