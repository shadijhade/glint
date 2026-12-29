//! Writing archives: Compress to zip (Deflate, as Explorer's own zip folders use, with the files'
//! dates; zip64 only where an entry needs it), to 7z (LZMA2) and to tar.zst (Zstandard, fast). A zip
//! or a 7z can be password-protected with AES-256; a 7z's file names are encrypted too, so nothing of
//! what's in it shows without the password. File Explorer's own Compress to can't encrypt.

use super::codec::Codec;
use super::pack::{
    Counted, Gathered, HIDDEN_ENTRY, Item, Tally, check_read, gather, left_out, marks_entries, marks_lines, zip_time,
};
use super::passwords::{Kept, Text};
use super::read::{Format, KeyInUse};
use super::staging::{CompressRequest, Packed};
use super::whole::held_whole;
use super::{Failure, Skipped};
use crate::said;
use glint_model::archives::CompressFormat;
use glint_model::english;
use sevenz_rust2::{ArchiveEntry, ArchiveWriter, NtTime};
use std::cell::Cell;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufWriter, IntoInnerError, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// Why an archive couldn't be made. Glint's words are in the interface's language, Windows' and the writers' as they
/// give them.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The tab stopped the compression, which the window doesn't show.
    #[error("{}", crate::cancel::CANCELLED)]
    Cancelled,
    /// No file could be read and none was reported as left out.
    #[error("{}", said(english!("Nothing could be read"), &[]))]
    NothingRead,
    /// No file could be read. This is the first item that was left out.
    #[error("{}", unreadable(&.0.path, &.0.reason))]
    NoneRead(Skipped),
    /// A file went, was locked or got shorter while it was read, or a folder went before a tar took it in.
    #[error("{}", unreadable(.path.display(), crate::fsx::words(.error)))]
    Read {
        /// The file or folder that was being read.
        path: PathBuf,
        /// What the read failed with.
        error: std::io::Error,
    },
    /// The thread that compresses panicked.
    #[error("{}", said(english!("the compressor failed"), &[]))]
    CompressorPanicked,
    /// The new archive didn't read back as it was written.
    #[error("{}", said(english!("The new archive didn't read back as it was written"), &[]))]
    Mismatch,
    /// The zip writer failed.
    #[error(transparent)]
    Zip(#[from] zip::result::ZipError),
    /// The 7z writer failed.
    #[error(transparent)]
    SevenZ(#[from] sevenz_rust2::Error),
    /// The archive file couldn't be created or written.
    #[error("{}", crate::fsx::words(.0))]
    Io(#[from] std::io::Error),
}

/// That the file at `path` couldn't be read, and why, as one sentence in the interface's language.
fn unreadable(path: impl std::fmt::Display, why: impl std::fmt::Display) -> String {
    said(
        english!("Couldn't read “{path}”: {error}"),
        &[("path", &path.to_string()), ("error", &why.to_string())],
    )
}

/// Makes the archive that `request` asks for at `dest`, which exists (empty), and with [`CompressRequest::check`] reads it
/// back. Reports (bytes read, bytes in all) as it goes; stops when `cancel` is set. Files that can't be read (in use, no
/// permission) are left out and reported.
///
/// # Errors
///
/// When the archive can't be created or written, a file can't be read to its end, no file could be read, the archive
/// doesn't read back, or `cancel` is set.
pub(super) fn compress(
    request: &CompressRequest,
    dest: &str,
    cancel: &AtomicBool,
    progress: &dyn Fn(u64, u64),
) -> Result<Packed, super::Error> {
    let paths: Vec<PathBuf> = request.paths.iter().map(PathBuf::from).collect();
    let mut gathered = gather(&paths);
    gathered.name_in("", HashSet::new());
    let bytes = gathered.bytes();
    let read_back = if request.check { bytes } else { 0 };
    let tally = Tally::new(bytes + read_back, cancel, progress);
    let archive = Path::new(dest);
    {
        let password = request.password.as_ref().map(Text::of).transpose()?;
        write(&mut gathered, archive, request.format, password.as_deref(), &tally)?;
    }
    let whole = if request.check {
        let format = match request.format {
            CompressFormat::Zip => Format::Zip,
            CompressFormat::SevenZ => Format::SevenZ,
            CompressFormat::TarZst => Format::Tar(Codec::Zst),
        };
        let password = request.password.clone();
        let password = password.map(|password| Arc::new(Kept::new(password, dest.to_string())));
        held_whole(archive, format, password.as_ref(), &gathered, &tally).map_err(|failure| match failure {
            Failure::Cancelled => Error::Cancelled,
            _ => Error::Mismatch,
        })?
    } else {
        Vec::new()
    };
    tally.finish();
    Ok(gathered.packed(dest.to_string(), whole))
}

/// Writes what was `gathered` into the archive at `dest`, encrypted with `password` (a zip or a 7z) when there is one.
/// What can't be opened goes to what was skipped.
///
/// # Errors
///
/// When the archive can't be created or written, a file can't be read to its end, no file could be read, or the tab
/// cancels.
fn write(
    gathered: &mut Gathered,
    dest: &Path,
    format: CompressFormat,
    password: Option<&str>,
    tally: &Tally,
) -> Result<(), Error> {
    let password = password.filter(|p| !p.is_empty());
    let Gathered { items, skipped, .. } = gathered;
    match format {
        CompressFormat::Zip => zip(items, skipped, dest, password, tally),
        CompressFormat::SevenZ => seven_z(items, skipped, dest, password, tally),
        CompressFormat::TarZst => tar_zst(items, skipped, dest, tally),
    }
}

/// A zip (Deflate), its files encrypted with AES-256 when there's a password.
///
/// # Errors
///
/// When the archive can't be created or written, a file can't be read to its end, no file could be read, or the tab
/// cancels.
fn zip(
    items: &[Item],
    skipped: &mut Vec<Skipped>,
    dest: &Path,
    password: Option<&str>,
    tally: &Tally,
) -> Result<(), Error> {
    let mut zip = ZipWriter::new(BufWriter::new(File::create(dest)?));
    let written = zip_items(&mut zip, items, password, tally, skipped)?;
    check_read(written, items, skipped)?;
    zip_marks(&mut zip, marks_entries(marks_lines(items)), password)?;
    zip.finish()?
        .into_inner()
        .map_err(IntoInnerError::into_error)?
        .sync_all()?;
    Ok(())
}

/// Writes `items` into `zip` with Deflate (zip64 only for a file past 4 GiB) and each one's date, encrypted with
/// AES-256 when there's a password. A file that can't be opened goes to `skipped`. Returns how many files were written.
///
/// # Errors
///
/// When the zip can't be written, a file can't be read to its end, or the tab cancels.
pub(super) fn zip_items<W: Write + Seek>(
    zip: &mut ZipWriter<W>,
    items: &[Item],
    password: Option<&str>,
    tally: &Tally,
    skipped: &mut Vec<Skipped>,
) -> Result<usize, Error> {
    let mut written = 0usize;
    let mut buf = vec![0u8; 1 << 20];
    for item in items {
        let mut options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .large_file(item.size >= u64::from(u32::MAX));
        if let Some(password) = password {
            options = options.with_aes_encryption(zip::AesMode::Aes256, password);
        }
        if item.dir {
            let date = match fs::metadata(&item.path) {
                Ok(meta) => meta.modified().ok().and_then(zip_time),
                // As a file that can't be opened: left out and reported.
                Err(e) => {
                    skipped.push(left_out(&item.path, &e));
                    continue;
                }
            };
            if let Some(time) = date {
                options = options.last_modified_time(time);
            }
            zip.add_directory(item.name.as_str(), options)?;
            continue;
        }
        let mut file = match File::open(&item.path) {
            Ok(file) => file,
            Err(e) => {
                skipped.push(left_out(&item.path, &e));
                continue;
            }
        };
        // The open file's date, not the path's: a swap after the listing mustn't date these bytes as another file.
        if let Some(time) = file.metadata().and_then(|m| m.modified()).ok().and_then(zip_time) {
            options = options.last_modified_time(time);
        }
        zip.start_file(item.name.as_str(), options)?;
        loop {
            if tally.stopped() {
                return Err(Error::Cancelled);
            }
            let n = match file.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                // Gone or locked halfway: what's in the zip of it is cut short, so the zip fails.
                Err(error) => {
                    let path = item.path.clone();
                    return Err(Error::Read { path, error });
                }
            };
            #[expect(clippy::indexing_slicing, reason = "a read gives at most `buf.len()` bytes")]
            zip.write_all(&buf[..n])?;
            tally.add(n as u64);
        }
        written += 1;
    }
    Ok(written)
}

/// Writes each `.glint-marks` entry, given as (name, bytes), into `zip` as a hidden file dated now, encrypted with
/// AES-256 when there's a password.
///
/// # Errors
///
/// When the zip can't be written.
pub(super) fn zip_marks<W: Write + Seek>(
    zip: &mut ZipWriter<W>,
    marks: Vec<(String, Vec<u8>)>,
    password: Option<&str>,
) -> Result<(), Error> {
    for (name, bytes) in marks {
        let mut options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .system(zip::System::Dos)
            .external_attributes(HIDDEN_ENTRY);
        if let Some(password) = password {
            options = options.with_aes_encryption(zip::AesMode::Aes256, password);
        }
        if let Some(time) = zip_time(SystemTime::now()) {
            options = options.last_modified_time(time);
        }
        zip.start_file(name.as_str(), options)?;
        zip.write_all(&bytes)?;
    }
    Ok(())
}

/// How often a 7z's password is hashed to make its key, as a power of two: half a million times, as 7-Zip does it. That
/// is what a guess at the password costs, and sevenz-rust2 on its own hashes it 256 times.
const KEY_CYCLES: u8 = 19;

/// A 7z (LZMA2), its contents and its list of files encrypted with AES-256 when there's a password.
///
/// # Errors
///
/// When the archive can't be created or written, a file can't be read to its end, no file could be read, or the tab
/// cancels.
fn seven_z(
    items: &[Item],
    skipped: &mut Vec<Skipped>,
    dest: &Path,
    password: Option<&str>,
    tally: &Tally,
) -> Result<(), Error> {
    use sevenz_rust2::EncoderMethod;
    use sevenz_rust2::encoder_options::AesEncoderOptions;
    let _key = password.map(|_| KeyInUse::new());
    let mut archive = ArchiveWriter::new(BufWriter::new(File::create(dest)?))?;
    if let Some(password) = password {
        let mut encryption = AesEncoderOptions::new(password.into());
        encryption.num_cycles_power = KEY_CYCLES;
        archive.set_content_methods(vec![encryption.into(), EncoderMethod::LZMA2.into()]);
        archive.set_encrypt_header(true);
    }
    let written = seven_z_items(&mut archive, items, tally, skipped)?;
    check_read(written, items, skipped)?;
    seven_z_marks(&mut archive, marks_entries(marks_lines(items)))?;
    archive
        .finish()?
        .into_inner()
        .map_err(IntoInnerError::into_error)?
        .sync_all()?;
    Ok(())
}

/// Writes `items` into `archive` with its content methods (LZMA2 unless set otherwise), each with its dates. A file
/// that can't be opened goes to `skipped`. Returns how many files were written.
///
/// # Errors
///
/// When the 7z can't be written, a file can't be read to its end, a folder can't be read, or the tab cancels.
pub(super) fn seven_z_items<W: Write + Seek>(
    archive: &mut ArchiveWriter<W>,
    items: &[Item],
    tally: &Tally,
    skipped: &mut Vec<Skipped>,
) -> Result<usize, Error> {
    let mut written = 0usize;
    for item in items {
        if item.dir {
            // Read here rather than by `from_path`, which makes a folder that has gone an empty file.
            let meta = match fs::metadata(&item.path) {
                Ok(meta) => meta,
                // As a file that can't be opened: left out and reported, as the zip does.
                Err(error) => {
                    skipped.push(left_out(&item.path, &error));
                    continue;
                }
            };
            let folder = ArchiveEntry::new_directory(item.name.trim_end_matches('/'));
            archive.push_archive_entry::<File>(with_dates(folder, &meta), None)?;
            continue;
        }
        let file = match File::open(&item.path) {
            Ok(file) => file,
            Err(e) => {
                skipped.push(left_out(&item.path, &e));
                continue;
            }
        };
        seven_z_file(archive, item, file, tally)?;
        written += 1;
    }
    Ok(written)
}

/// Writes `file`, opened from `item`'s path, into `archive` as `item`, with the dates of the file that is open.
///
/// # Errors
///
/// When the file's metadata can't be read, the 7z can't be written, the file can't be read to its end, or the tab
/// cancels.
fn seven_z_file<W: Write + Seek>(
    archive: &mut ArchiveWriter<W>,
    item: &Item,
    file: File,
    tally: &Tally,
) -> Result<(), Error> {
    // The open file's, as a folder may have taken its path since, and a folder's entry leaves the file's bytes out.
    let meta = file.metadata().map_err(|error| Error::Read {
        path: item.path.clone(),
        error,
    })?;
    let entry = with_dates(ArchiveEntry::new_file(&item.name), &meta);
    let mut source = Source::new(file, &item.path, tally);
    archive
        .push_archive_entry(entry, Some(&mut source))
        .map_err(|e| source.failure(e))?;
    Ok(())
}

/// `entry` with the dates of `meta` that [`nt_date`] keeps.
fn with_dates(mut entry: ArchiveEntry, meta: &fs::Metadata) -> ArchiveEntry {
    if let Some(date) = nt_date(meta.modified()) {
        (entry.last_modified_date, entry.has_last_modified_date) = (date, true);
    }
    if let Some(date) = nt_date(meta.created()) {
        (entry.creation_date, entry.has_creation_date) = (date, true);
    }
    if let Some(date) = nt_date(meta.accessed()) {
        (entry.access_date, entry.has_access_date) = (date, true);
    }
    entry
}

/// `time` as a 7z date. None when it can't be read, or when it is zero, which Windows gives for a date the file
/// system doesn't keep.
fn nt_date(time: std::io::Result<SystemTime>) -> Option<NtTime> {
    time.ok()
        .and_then(|time| NtTime::try_from(time).ok())
        .filter(|date| u64::from(*date) != 0)
}

/// A file read into a tar or a 7z that keeps why a read of it failed, since the writers give back a failed read as
/// they give a failed write.
struct Source<'a> {
    file: Counted<'a, File>,
    path: &'a Path,
    /// The read that failed, of which the writer gets a copy with the same kind and words.
    failed: Option<std::io::Error>,
}

impl<'a> Source<'a> {
    fn new(file: File, path: &'a Path, tally: &'a Tally<'a>) -> Self {
        Source {
            file: Counted { inner: file, tally },
            path,
            failed: None,
        }
    }

    /// Why the file couldn't go into the archive once the writer failed with `written`. The tab's cancel comes first,
    /// then the read that failed, which names the file, and the writer's own error only when neither applies.
    fn failure(self, written: impl Into<Error>) -> Error {
        let tally = self.file.tally;
        tally.cancelled_or(match self.failed {
            Some(error) => Error::Read {
                path: self.path.to_path_buf(),
                error,
            },
            None => written.into(),
        })
    }

    /// Why the file couldn't go into a tar once it ended before the length of its header. The tab's cancel comes
    /// first, as in [`Source::failure`].
    fn shrank(self) -> Error {
        let error = std::io::Error::new(std::io::ErrorKind::UnexpectedEof, Shrank);
        self.file.tally.cancelled_or(Error::Read {
            path: self.path.to_path_buf(),
            error,
        })
    }
}

impl Read for Source<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self.file.read(buf) {
            // An interrupted read is one to ask again, not a failure.
            Err(error) if error.kind() != std::io::ErrorKind::Interrupted => {
                let copy = std::io::Error::new(error.kind(), crate::fsx::words(&error));
                self.failed = Some(error);
                Err(copy)
            }
            read => read,
        }
    }
}

/// Writes each `.glint-marks` entry, as (its name, its bytes), into `archive`, hidden.
///
/// # Errors
///
/// When the 7z can't be written.
pub(super) fn seven_z_marks<W: Write + Seek>(
    archive: &mut ArchiveWriter<W>,
    marks: Vec<(String, Vec<u8>)>,
) -> Result<(), Error> {
    for (name, bytes) in marks {
        let mut entry = ArchiveEntry::new_file(&name);
        (entry.has_windows_attributes, entry.windows_attributes) = (true, HIDDEN_ENTRY);
        archive.push_archive_entry(entry, Some(std::io::Cursor::new(bytes)))?;
    }
    Ok(())
}

/// Bytes handed from the tar being written to the Zstandard compressor on another thread.
struct Pipe(std::sync::mpsc::SyncSender<Vec<u8>>);

impl Write for Pipe {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        // The other end closes early only when the compressor has failed, and its own error is said instead.
        self.0
            .send(buf.to_vec())
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::BrokenPipe))?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The tar's bytes as the compressor reads them, which end with the tar or once the archive file can't be written.
struct Drain<'a> {
    rx: std::sync::mpsc::Receiver<Vec<u8>>,
    chunk: Vec<u8>,
    at: usize,
    /// Set by [`Sink`] when a write fails.
    stop: &'a Cell<bool>,
}

impl Read for Drain<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.stop.get() {
            return Ok(0);
        }
        while self.at == self.chunk.len() {
            match self.rx.recv() {
                Ok(chunk) => (self.chunk, self.at) = (chunk, 0),
                Err(_) => return Ok(0),
            }
        }
        // The loop above leaves `at` inside the chunk.
        let n = self.chunk.get(self.at..).unwrap_or_default().read(buf)?;
        self.at += n;
        Ok(n)
    }
}

/// The archive file under the compressor. ruzstd panics when a write fails, so the first failure is kept here and
/// every write reports success.
struct Sink<'a, W> {
    out: W,
    failed: Option<std::io::Error>,
    /// Tells [`Drain`] to end the tar once a write has failed.
    stop: &'a Cell<bool>,
}

impl<W: Write> Sink<'_, W> {
    /// Runs `write` on the file unless a write has failed, and keeps its failure.
    fn keep(&mut self, write: impl FnOnce(&mut W) -> std::io::Result<()>) {
        if self.failed.is_none()
            && let Err(error) = write(&mut self.out)
        {
            self.failed = Some(error);
            self.stop.set(true);
        }
    }
}

impl<W: Write> Write for Sink<'_, W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.keep(|out| out.write_all(buf));
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.keep(Write::flush);
        Ok(())
    }
}

/// A tar compressed with Zstandard (its fastest level, about zstd's 1), written as it's made.
///
/// # Errors
///
/// When the file can't be created or written, a file can't be read to its end, no file could be read, the compressor
/// fails, or the tab cancels.
fn tar_zst(items: &[Item], skipped: &mut Vec<Skipped>, dest: &Path, tally: &Tally) -> Result<(), Error> {
    let out = BufWriter::new(File::create(dest)?);
    let (written, out) = tar_zst_into(items, skipped, out, tally)?;
    out.into_inner().map_err(IntoInnerError::into_error)?.sync_all()?;
    check_read(written, items, skipped)
}

/// Writes `items` into `out` as a tar compressed with Zstandard on another thread, adding the files that can't be
/// opened to `skipped`, and returns how many files were written along with `out`.
///
/// # Errors
///
/// When a file can't be read to its end, `out` can't be written, the compressor panics, or the tab cancels.
fn tar_zst_into<W: Write + Send>(
    items: &[Item],
    skipped: &mut Vec<Skipped>,
    out: W,
    tally: &Tally,
) -> Result<(usize, W), Error> {
    let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(16);
    std::thread::scope(|scope| {
        let compressor = scope.spawn(move || zstd_into(rx, out));
        // The pipe closes as the tar ends, so the compressor finishes.
        let tarred = tar_into(items, skipped, Pipe(tx), tally);
        let compressed = compressor.join().map_err(|_| Error::CompressorPanicked)?;
        match (tarred, compressed) {
            (Ok(written), Ok(out)) => Ok((written, out)),
            // Cancel is never shown, so it wins over a write that failed at the same time.
            (Err(Error::Cancelled), _) => Err(Error::Cancelled),
            // A compressor that can't write stops taking the tar, so the tar's own error is only a broken pipe.
            (_, Err(error)) => Err(error.into()),
            (Err(error), Ok(_)) => Err(error),
        }
    })
}

/// Compresses what comes through `rx` into `out` with Zstandard until the tar's end closes the channel, and gives
/// `out` back.
///
/// # Errors
///
/// When `out` can't be written. The compressor then stops taking the tar, so the channel closes early.
fn zstd_into<W: Write>(rx: std::sync::mpsc::Receiver<Vec<u8>>, out: W) -> std::io::Result<W> {
    let stop = Cell::new(false);
    let drain = Drain {
        rx,
        chunk: Vec::new(),
        at: 0,
        stop: &stop,
    };
    let mut sink = Sink {
        out,
        failed: None,
        stop: &stop,
    };
    ruzstd::encoding::compress(drain, &mut sink, ruzstd::encoding::CompressionLevel::Fastest);
    match sink.failed {
        Some(error) => Err(error),
        None => Ok(sink.out),
    }
}

/// Writes `items` and the `.glint-marks` entries of their marks into `pipe` as a tar, adding the files that can't be
/// opened to `skipped`, and returns how many files were written.
///
/// # Errors
///
/// When a file can't be read to its end, a folder can't be read, the pipe breaks, or the tab cancels.
fn tar_into(items: &[Item], skipped: &mut Vec<Skipped>, pipe: Pipe, tally: &Tally) -> Result<usize, Error> {
    let mut tar = tar::Builder::new(pipe);
    tar.mode(tar::HeaderMode::Deterministic);
    let mut written = 0usize;
    for item in items {
        let name = item.name.trim_end_matches('/');
        let unread = |error| Error::Read {
            path: item.path.clone(),
            error,
        };
        if item.dir {
            // Read here rather than by `append_dir`, which fails alike for the folder and for the tar.
            let meta = fs::metadata(&item.path).map_err(unread)?;
            let mut header = tar::Header::new_gnu();
            header.set_metadata_in_mode(&meta, tar::HeaderMode::Deterministic);
            // Gathered as a folder, so it goes in as one, as in a zip and a 7z. A file that has taken its name since
            // would put its length in the header with no bytes after it, which leaves every entry after it unreadable.
            header.set_entry_type(tar::EntryType::Directory);
            header.set_mode(0o755);
            header.set_size(0);
            tar.append_data(&mut header, name, std::io::empty())?;
            continue;
        }
        let file = match File::open(&item.path) {
            Ok(file) => file,
            Err(e) => {
                skipped.push(left_out(&item.path, &e));
                continue;
            }
        };
        let meta = file.metadata().map_err(unread)?;
        let mut header = tar::Header::new_gnu();
        header.set_metadata_in_mode(&meta, tar::HeaderMode::Deterministic);
        if let Ok(modified) = meta.modified() {
            header.set_mtime(
                modified
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs()),
            );
        }
        let source = Source::new(file, &item.path, tally);
        append_exactly(&mut tar, &mut header, name, meta.len(), source)?;
        written += 1;
    }
    for (name, bytes) in marks_entries(marks_lines(items)) {
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(0o644);
        header.set_mtime(
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
        );
        tar.append_data(&mut header, &name, bytes.as_slice())?;
    }
    tar.finish()?;
    Ok(written)
}

/// Appends the file that `source` reads to `tar` as the entry `name`, with `header` and exactly `len` bytes. A tar's
/// header gives its entry's length before the bytes, so a file that grows while it is read goes in at `len`.
///
/// # Errors
///
/// [`Error::Read`] when the file ends before `len` bytes or a read of it fails, or the tar's own error.
fn append_exactly<W: Write>(
    tar: &mut tar::Builder<W>,
    header: &mut tar::Header,
    name: &str,
    len: u64,
    mut source: Source<'_>,
) -> Result<(), Error> {
    header.set_size(len);
    let mut entry = source.by_ref().take(len);
    let appended = tar.append_data(header, name, &mut entry);
    let cut_short = entry.limit() > 0;
    match appended {
        Err(written) => Err(source.failure(written)),
        // Fewer bytes than the header says would make every entry after them unreadable.
        Ok(()) if cut_short => Err(source.shrank()),
        Ok(()) => Ok(()),
    }
}

/// Why a file read into a tar ended before the length its header gives.
#[derive(Debug, thiserror::Error)]
#[error("{}", said(english!("The file got shorter while it was being read."), &[]))]
struct Shrank;

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
pub(super) mod testing {
    use super::{Error, Skipped, Tally, gather, write};
    use glint_model::archives::CompressFormat;
    use glint_model::marks::Marks;
    use glint_model::marks::lines::read_beside;
    use std::fs::File;
    use std::io::Read;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::AtomicBool;

    /// Writes `paths` into the archive at `dest` in `format`, encrypted with `password` when there is one. Returns the
    /// bytes of the files and those that were left out.
    ///
    /// # Errors
    ///
    /// As [`write`].
    pub(crate) fn compress_as(
        paths: &[PathBuf],
        dest: &Path,
        format: CompressFormat,
        password: Option<&str>,
        cancel: &AtomicBool,
        progress: &dyn Fn(u64, u64),
    ) -> Result<(u64, Vec<Skipped>), Error> {
        let mut gathered = gather(paths);
        let bytes = gathered.bytes();
        write(
            &mut gathered,
            dest,
            format,
            password,
            &Tally::new(bytes, cancel, progress),
        )?;
        Ok((bytes, gathered.skipped))
    }

    /// `compress_as` a zip without a password, which nothing stops.
    ///
    /// # Errors
    ///
    /// As [`write`].
    pub(crate) fn zipped(paths: &[PathBuf], dest: &Path) -> Result<(u64, Vec<Skipped>), Error> {
        compress_as(
            paths,
            dest,
            CompressFormat::Zip,
            None,
            &AtomicBool::new(false),
            &|_, _| {},
        )
    }

    /// Gives the file or folder at `path` these marks.
    pub(crate) fn mark(path: &Path, label: Option<&str>, tags: &[&str], comment: Option<&str>) {
        let marks = Marks {
            label: label.map(Into::into),
            tags: tags.iter().map(ToString::to_string).collect(),
            comment: comment.map(Into::into),
        };
        let outcomes = crate::marks::set_many(vec![(
            path.to_string_lossy().into_owned(),
            glint_model::marks::Change::Put(marks),
        )]);
        assert!(outcomes.iter().all(|outcome| outcome.after.is_ok()), "{outcomes:?}");
    }

    /// The text of the entry named `entry` in the zip at `zip`, if it has one.
    pub(crate) fn zip_text(zip: &Path, entry: &str) -> Option<String> {
        let mut zip = zip::ZipArchive::new(File::open(zip).unwrap()).unwrap();
        let mut text = String::new();
        zip.by_name(entry).ok()?.read_to_string(&mut text).unwrap();
        Some(text)
    }

    /// The names of the zip's entries, sorted.
    pub(crate) fn zip_names(zip: &Path) -> Vec<String> {
        let zip = zip::ZipArchive::new(File::open(zip).unwrap()).unwrap();
        let mut names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
        names.sort();
        names
    }

    /// The names and marks of a `.glint-marks` text's lines.
    pub(crate) fn lines_of(text: &str) -> Vec<(String, Marks)> {
        read_beside(text).lines.into_iter().map(|l| (l.name, l.marks)).collect()
    }
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::testing::{compress_as, lines_of, mark, zip_names, zip_text, zipped};
    use super::*;

    use crate::archive::pack::SKIP_MARKS;
    use glint_model::paths::into_text;
    use std::sync::atomic::Ordering;
    use std::time::Instant;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("glint-zipmarks-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn zip_of(paths: &[&Path], dest: &Path) -> (u64, usize) {
        let paths: Vec<PathBuf> = paths.iter().map(|p| p.to_path_buf()).collect();
        let (bytes, skipped) = zipped(&paths, dest).unwrap();
        (bytes, skipped.len())
    }

    #[test]
    fn a_zip_holds_a_marks_file_in_each_folder_with_a_marked_item() {
        let dir = scratch("folder");
        let folder = dir.join("folder");
        fs::create_dir_all(&folder).unwrap();
        for n in ["a.txt", "b.txt", "bare.txt"] {
            fs::write(folder.join(n), "text").unwrap();
        }
        mark(&folder.join("a.txt"), Some("Red"), &[], None);
        mark(&folder.join("b.txt"), None, &["x", "y"], None);
        let dest = dir.join("out.zip");
        assert_eq!(zip_of(&[&folder], &dest), (12, 0), "the marks file counts nothing");
        let lines = lines_of(&zip_text(&dest, "folder/.glint-marks").unwrap());
        assert_eq!(
            lines.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
            ["a.txt", "b.txt"]
        );
        assert_eq!(lines[0].1.label.as_deref(), Some("Red"));
        assert_eq!(lines[1].1.tags, ["x", "y"]);
        assert!(
            zip_text(&dest, "folder/.glint-marks")
                .unwrap()
                .starts_with("{\"glint-marks\":1}\n")
        );
        assert!(
            zip_text(&dest, ".glint-marks").is_none(),
            "nothing at the top: no item there is marked"
        );
        // It is hidden, and the zip's own date is not 1980.
        let mut zip = zip::ZipArchive::new(File::open(&dest).unwrap()).unwrap();
        let entry = zip.by_name("folder/.glint-marks").unwrap();
        assert_eq!(entry.external_attributes() & 0x02, 0x02, "MS-DOS hidden");
        assert_eq!(entry.system(), zip::System::Dos);
        drop(entry);
        assert_eq!(
            zip.by_name("folder/a.txt").unwrap().external_attributes() & 0x02,
            0,
            "files are not hidden"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_folders_own_marks_are_in_its_parents_file_under_its_name() {
        let dir = scratch("own");
        let (photos, notes) = (dir.join("photos"), dir.join("notes.txt"));
        fs::create_dir_all(&photos).unwrap();
        fs::write(&notes, "n").unwrap();
        fs::write(photos.join("p.txt"), "p").unwrap();
        mark(&photos, Some("Blue"), &[], None);
        mark(&notes, None, &["top"], None);
        let dest = dir.join("out.zip");
        zip_of(&[&photos, &notes], &dest);
        let top = lines_of(&zip_text(&dest, ".glint-marks").unwrap());
        assert_eq!(
            top.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
            ["notes.txt", "photos"]
        );
        assert_eq!(top[1].1.label.as_deref(), Some("Blue"));
        assert!(
            zip_text(&dest, "photos/.glint-marks").is_none(),
            "nothing in photos itself is marked"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn two_levels_give_the_deep_folder_its_file_and_not_the_one_above() {
        let dir = scratch("deep");
        let deep = dir.join("photos").join("2026");
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("a.jpg"), "a").unwrap();
        mark(&deep.join("a.jpg"), None, &["trip"], None);
        let dest = dir.join("out.zip");
        zip_of(&[&dir.join("photos")], &dest);
        assert!(zip_text(&dest, "photos/2026/.glint-marks").is_some());
        assert!(zip_text(&dest, "photos/.glint-marks").is_none());
        assert!(zip_text(&dest, ".glint-marks").is_none());
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Bug: two items of one name, as a search finds them in several folders, failed a zip and were one entry twice in the
    /// others.
    #[test]
    fn items_of_one_name_from_several_folders_each_keep_a_name_of_their_own() {
        let dir = scratch("one-name");
        let paths = ["a/x.txt", "b/X.txt", "a/x (2).txt", "c/f", "b/f"].map(|name| dir.join(name));
        for folder in &paths[3..] {
            fs::create_dir_all(folder).unwrap();
            fs::write(folder.join("in.txt"), "in").unwrap();
        }
        fs::create_dir_all(dir.join("a")).unwrap();
        for file in &paths[..3] {
            fs::write(file, "x").unwrap();
        }
        let dest = into_text(dir.join("out.zip"));
        let request = CompressRequest {
            paths: paths.iter().map(into_text).collect(),
            folder: into_text(&dir),
            name: "out.zip".into(),
            format: CompressFormat::Zip,
            password: None,
            check: true,
        };
        let packed = compress(&request, &dest, &AtomicBool::new(false), &|_, _| {}).unwrap();
        assert_eq!(
            zip_names(Path::new(&dest)),
            [
                "X (2).txt",
                "f (2)/",
                "f (2)/in.txt",
                "f/",
                "f/in.txt",
                "x (2) (2).txt",
                "x.txt"
            ]
        );
        let names = ["x.txt", "X (2).txt", "x (2) (2).txt", "f", "f (2)"];
        assert_eq!(packed.items, names.map(|name| format!("{dest}\\{name}")));
        assert_eq!(packed.whole, paths);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_zip_of_unmarked_files_has_no_marks_file() {
        let dir = scratch("none");
        fs::create_dir_all(dir.join("f/g")).unwrap();
        fs::write(dir.join("f/g/a.txt"), "a").unwrap();
        fs::write(dir.join("f/b.txt"), "b").unwrap();
        let dest = dir.join("out.zip");
        zip_of(&[&dir.join("f")], &dest);
        assert_eq!(zip_names(&dest), ["f/", "f/b.txt", "f/g/", "f/g/a.txt"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_marks_file_on_disk_is_not_copied_and_the_zips_own_is_made_from_the_items() {
        let dir = scratch("disk");
        let folder = dir.join("f");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a.txt"), "a").unwrap();
        fs::write(folder.join("b.txt"), "b").unwrap();
        mark(&folder.join("a.txt"), Some("Red"), &[], None);
        // Whatever the folder's file says now, a line for an item that is gone stays out of the zip's.
        let beside = fs::read_to_string(folder.join(".glint-marks")).unwrap_or_default();
        fs::write(
            folder.join(".glint-marks"),
            format!("{beside}{{\"name\":\"gone.txt\",\"tags\":[\"ghost\"]}}\n"),
        )
        .unwrap();
        let dest = dir.join("out.zip");
        assert_eq!(zip_of(&[&folder], &dest), (2, 0));
        let names = zip_names(&dest);
        assert_eq!(
            names.iter().filter(|n| n.ends_with(".glint-marks")).count(),
            1,
            "{names:?}"
        );
        let text = zip_text(&dest, "f/.glint-marks").unwrap();
        assert!(!text.contains("gone.txt") && !text.contains("ghost"), "{text}");
        assert!(text.contains("a.txt"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_comment_with_a_line_break_and_an_arabic_tag_come_out_as_they_went_in() {
        let dir = scratch("text");
        fs::write(dir.join("a.txt"), "a").unwrap();
        mark(
            &dir.join("a.txt"),
            None,
            &["\u{645}\u{631}\u{62d}\u{628}\u{627}"],
            Some("one\ntwo \"quoted\""),
        );
        let dest = dir.join("out.zip");
        zip_of(&[&dir.join("a.txt")], &dest);
        let lines = lines_of(&zip_text(&dest, ".glint-marks").unwrap());
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].1.tags, ["\u{645}\u{631}\u{62d}\u{628}\u{627}"]);
        assert_eq!(lines[0].1.comment.as_deref(), Some("one\ntwo \"quoted\""));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_password_zip_encrypts_the_marks_file_too() {
        let dir = scratch("locked");
        fs::write(dir.join("a.txt"), "a").unwrap();
        mark(&dir.join("a.txt"), Some("Red"), &[], None);
        let dest = dir.join("out.zip");
        let paths = [dir.join("a.txt")];
        compress_as(
            &paths,
            &dest,
            CompressFormat::Zip,
            Some("pw"),
            &AtomicBool::new(false),
            &|_, _| {},
        )
        .unwrap();
        let mut zip = zip::ZipArchive::new(File::open(&dest).unwrap()).unwrap();
        assert!(zip.by_name(".glint-marks").is_err(), "no password, no reading");
        let mut text = String::new();
        zip.by_name_decrypt(".glint-marks", b"pw")
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(lines_of(&text).len(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_7z_and_a_tar_zst_hold_the_marks_file_too() {
        let dir = scratch("others");
        let folder = dir.join("f");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a.txt"), "a").unwrap();
        fs::write(folder.join("bare.txt"), "b").unwrap();
        mark(&folder.join("a.txt"), Some("Red"), &["t"], None);
        let paths = [folder];
        for (format, name) in [(CompressFormat::SevenZ, "o.7z"), (CompressFormat::TarZst, "o.tar.zst")] {
            let (bytes, skipped) = compress_as(
                &paths,
                &dir.join(name),
                format,
                None,
                &AtomicBool::new(false),
                &|_, _| {},
            )
            .unwrap();
            assert_eq!((bytes, skipped.len()), (2, 0), "{name}");
        }
        let mut seven = sevenz_rust2::ArchiveReader::open(dir.join("o.7z"), sevenz_rust2::Password::empty()).unwrap();
        let text = String::from_utf8(seven.read_file("f/.glint-marks").unwrap()).unwrap();
        assert_eq!(
            lines_of(&text)
                .iter()
                .map(|(n, m)| (n.as_str(), m.label.as_deref()))
                .collect::<Vec<_>>(),
            [("a.txt", Some("Red"))]
        );
        let mut tar_bytes = Vec::new();
        ruzstd::decoding::StreamingDecoder::new(File::open(dir.join("o.tar.zst")).unwrap())
            .unwrap()
            .read_to_end(&mut tar_bytes)
            .unwrap();
        let mut found = None;
        for entry in tar::Archive::new(tar_bytes.as_slice()).entries().unwrap() {
            let mut entry = entry.unwrap();
            if entry.path().unwrap().to_string_lossy().replace('\\', "/") == "f/.glint-marks" {
                let mut text = String::new();
                entry.read_to_string(&mut text).unwrap();
                found = Some(text);
            }
        }
        assert_eq!(lines_of(&found.unwrap())[0].1.tags, ["t"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Measured: `cargo test -p glint-core archive::compress::tests::measure -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement, run by hand"]
    fn measure_a_zip_of_ten_thousand_unmarked_files() {
        let dir = scratch("measure");
        let folder = dir.join("many");
        fs::create_dir_all(&folder).unwrap();
        for i in 0..10_000i32 {
            fs::write(folder.join(format!("f{i:05}.bin")), [i.to_le_bytes()[0]; 64]).unwrap();
        }
        let paths = [folder];
        let run = |skip: bool| {
            SKIP_MARKS.store(skip, Ordering::Relaxed);
            let t = Instant::now();
            zipped(&paths, &dir.join("out.zip")).unwrap();
            t.elapsed().as_millis()
        };
        let (mut before, mut after) = (Vec::new(), Vec::new());
        run(true);
        for _ in 0..5 {
            before.push(run(true));
            after.push(run(false));
        }
        SKIP_MARKS.store(false, Ordering::Relaxed);
        before.sort_unstable();
        after.sort_unstable();
        println!(
            "before (marks' step skipped) {before:?} ms, median {}; after {after:?} ms, median {}",
            before[2], after[2]
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn writes_7z_and_tar_zst_with_and_without_passwords() {
        let dir = std::env::temp_dir().join(format!("glint-compress-formats-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("photos/2024")).unwrap();
        fs::write(dir.join("photos/a.txt"), b"hello").unwrap();
        fs::write(dir.join("photos/2024/b.bin"), vec![7u8; 100_000]).unwrap();
        let paths = vec![dir.join("photos")];
        let cancel = AtomicBool::new(false);
        for (format, password, name) in [
            (CompressFormat::SevenZ, None, "plain.7z"),
            (CompressFormat::SevenZ, Some("s3cret"), "locked.7z"),
            (CompressFormat::TarZst, None, "t.tar.zst"),
            (CompressFormat::Zip, Some("s3cret"), "locked.zip"),
        ] {
            let dest = dir.join(name);
            let (bytes, skipped) = compress_as(&paths, &dest, format, password, &cancel, &|_, _| {}).unwrap();
            assert_eq!((bytes, skipped.len()), (100_005, 0), "{name}");
            assert!(fs::metadata(&dest).unwrap().len() > 0, "{name}");
        }
        // Its key costs what 7-Zip's cost, so guessing at the password isn't any cheaper.
        let locked = fs::read(dir.join("locked.7z")).unwrap();
        let properties: Vec<&[u8]> = locked
            .windows(6)
            .filter(|bytes| bytes.starts_with(&[0x06, 0xF1, 0x07, 0x01, 34]))
            .collect();
        assert!(!properties.is_empty() && properties.iter().all(|bytes| bytes[5] & 0x3F == 19));
        // The 7z reads back with its password, and not without it.
        let plain = sevenz_rust2::ArchiveReader::open(dir.join("plain.7z"), sevenz_rust2::Password::empty()).unwrap();
        assert!(plain.archive().files.iter().any(|f| f.name().ends_with("b.bin")));
        assert!(
            sevenz_rust2::ArchiveReader::open(dir.join("locked.7z"), sevenz_rust2::Password::empty()).is_err(),
            "its list of files is encrypted"
        );
        let locked = sevenz_rust2::ArchiveReader::open(dir.join("locked.7z"), "s3cret".into()).unwrap();
        assert!(locked.archive().files.iter().any(|f| f.name().ends_with("a.txt")));
        // The tar.zst decompresses to a tar holding both files.
        let tar_bytes = {
            let mut decoder =
                ruzstd::decoding::StreamingDecoder::new(File::open(dir.join("t.tar.zst")).unwrap()).unwrap();
            let mut out = Vec::new();
            decoder.read_to_end(&mut out).unwrap();
            out
        };
        let mut archive = tar::Archive::new(tar_bytes.as_slice());
        let names: Vec<String> = archive
            .entries()
            .unwrap()
            .map(|e| e.unwrap().path().unwrap().to_string_lossy().replace('\\', "/"))
            .collect();
        assert!(
            names.iter().any(|n| n == "photos/2024/b.bin") && names.iter().any(|n| n == "photos/a.txt"),
            "{names:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn zips_files_and_folders_that_read_back() {
        let dir = std::env::temp_dir().join(format!("glint-compress-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("photos").join("2026")).unwrap();
        fs::write(dir.join("photos").join("2026").join("a.txt"), "hello hello hello").unwrap();
        fs::write(dir.join("notes é.txt"), "note").unwrap();
        let dest = dir.join("out.zip");
        let paths = [dir.join("photos"), dir.join("notes é.txt")];
        let (bytes, skipped) = zipped(&paths, &dest).unwrap();
        assert_eq!((bytes, skipped.len()), (21, 0));
        let mut zip = zip::ZipArchive::new(File::open(&dest).unwrap()).unwrap();
        let mut names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
        names.sort();
        assert_eq!(names, ["notes é.txt", "photos/", "photos/2026/", "photos/2026/a.txt"]);
        let mut text = String::new();
        zip.by_name("photos/2026/a.txt")
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(text, "hello hello hello");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_cancel_ends_each_format() {
        let dir = scratch("cancel");
        fs::write(dir.join("a.txt"), "a").unwrap();
        for format in [CompressFormat::Zip, CompressFormat::SevenZ, CompressFormat::TarZst] {
            let paths = [dir.join("a.txt")];
            let dest = dir.join("out");
            let (sender, result) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let cancel = AtomicBool::new(true);
                sender.send(compress_as(&paths, &dest, format, None, &cancel, &|_, _| {}))
            });
            let stopped = result
                .recv_timeout(std::time::Duration::from_secs(60))
                .unwrap_or_else(|_| panic!("{format:?}: still running a minute after the cancel"));
            assert!(matches!(stopped, Err(Error::Cancelled)), "{format:?}: {stopped:?}");
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A file that couldn't be read is one sentence of the interface's language, with its path and why in it. The two
    /// were joined by an English ": ".
    #[test]
    fn a_file_that_couldnt_be_read_is_one_sentence_of_the_language() {
        use glint_model::i18n::{Language, speaking};
        let path = r"C:\a\locked.txt";
        let errors = || {
            [
                Error::NoneRead(Skipped {
                    path: path.into(),
                    reason: "Access is denied.".into(),
                }),
                Error::Read {
                    path: path.into(),
                    error: std::io::Error::other("Access is denied."),
                },
            ]
        };
        for said in speaking(Language::Pseudo, || errors().map(|error| error.to_string())) {
            assert!(said.starts_with('[') && said.ends_with(']'), "{said}");
            assert!(said.contains(path) && said.contains("Access is denied."), "{said}");
        }
        assert_eq!(
            speaking(Language::En, || errors().map(|error| error.to_string())),
            [r"Couldn't read “C:\a\locked.txt”: Access is denied."; 2]
        );
    }

    /// Windows' `ERROR_LOCK_VIOLATION`, which a read of a file another handle has locked fails with.
    const LOCK_VIOLATION: i32 = 33;

    /// Bug: a file that failed while it was read into a tar or a 7z was said as the writer's error, without its name.
    #[test]
    fn a_file_that_fails_while_it_is_read_is_named_in_each_format() {
        let dir = scratch("unreadable");
        let path = dir.join("locked.txt");
        fs::write(&path, "text").unwrap();
        // Opening the file still works, but each read of it fails.
        let locked = File::open(&path).unwrap();
        locked.lock().unwrap();
        for format in [CompressFormat::Zip, CompressFormat::SevenZ, CompressFormat::TarZst] {
            let dest = dir.join("out");
            let cancel = AtomicBool::new(false);
            match compress_as(std::slice::from_ref(&path), &dest, format, None, &cancel, &|_, _| {}) {
                Err(Error::Read { path: named, error }) => {
                    assert_eq!(named, path, "{format:?}");
                    assert_eq!(error.raw_os_error(), Some(LOCK_VIOLATION), "{format:?}");
                }
                other => panic!("{format:?}: {other:?}"),
            }
        }
        drop(locked);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Bug: a folder gone before a tar took it in was said as Windows' error alone, without its name.
    #[test]
    fn a_folder_gone_before_a_tar_takes_it_in_is_named() {
        let dir = scratch("gone");
        let folder = dir.join("folder");
        fs::create_dir_all(&folder).unwrap();
        let Gathered { items, mut skipped, .. } = gather(std::slice::from_ref(&folder));
        fs::remove_dir_all(&folder).unwrap();
        let cancel = AtomicBool::new(false);
        let tally = Tally::new(0, &cancel, &|_, _| {});
        match tar_zst_into(&items, &mut skipped, Vec::new(), &tally) {
            Err(Error::Read { path, .. }) => assert_eq!(path, folder),
            other => panic!("{other:?}"),
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Bug: a folder gathered for a tar that a file replaced before the tar took it in went in with that file's
    /// length in its header and no bytes after it, which left the entries after it unreadable.
    #[test]
    fn a_folder_a_file_replaced_before_a_tar_takes_it_in_goes_in_as_a_folder() {
        let dir = scratch("replaced");
        let (folder, after) = (dir.join("folder"), dir.join("after.txt"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(&after, b"after").unwrap();
        let Gathered { items, mut skipped, .. } = gather(&[folder.clone(), after]);
        fs::remove_dir_all(&folder).unwrap();
        fs::write(&folder, [b'f'; 600]).unwrap();
        let cancel = AtomicBool::new(false);
        let tally = Tally::new(0, &cancel, &|_, _| {});
        let (tx, rx) = std::sync::mpsc::sync_channel(256);
        tar_into(&items, &mut skipped, Pipe(tx), &tally).unwrap();
        let tarred: Vec<u8> = rx.try_iter().flatten().collect();
        assert_eq!(
            tar_entries(&tarred),
            [
                ("folder".to_string(), Vec::new()),
                ("after.txt".to_string(), b"after".to_vec())
            ]
        );
        let mut archive = tar::Archive::new(tarred.as_slice());
        let first = archive.entries().unwrap().next().unwrap().unwrap();
        assert_eq!(first.header().entry_type(), tar::EntryType::Directory);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A folder gone before a 7z takes it in is left out and named, as a zip leaves it out (it once went in as an
    /// empty file).
    #[test]
    fn a_folder_gone_before_a_7z_takes_it_in_is_left_out() {
        let dir = scratch("gone7z");
        let folder = dir.join("folder");
        fs::create_dir_all(&folder).unwrap();
        let Gathered { items, mut skipped, .. } = gather(std::slice::from_ref(&folder));
        fs::remove_dir_all(&folder).unwrap();
        let cancel = AtomicBool::new(false);
        let tally = Tally::new(0, &cancel, &|_, _| {});
        let mut archive = ArchiveWriter::new(std::io::Cursor::new(Vec::new())).unwrap();
        assert_eq!(seven_z_items(&mut archive, &items, &tally, &mut skipped).unwrap(), 0);
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].path, folder.to_string_lossy());
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Bug: a file whose path a folder took once the file was open went into a 7z as that folder, without the file's
    /// bytes or dates.
    #[test]
    fn a_file_whose_path_a_folder_takes_once_it_is_open_goes_into_a_7z_whole() {
        let dir = scratch("taken7z");
        let path = dir.join("a.txt");
        fs::write(&path, b"bytes").unwrap();
        let modified = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        let Gathered { items, .. } = gather(std::slice::from_ref(&path));
        let file = File::open(&path).unwrap();
        // Another program moves the open file away and makes a folder of its name.
        fs::rename(&path, dir.join("moved.txt")).unwrap();
        fs::create_dir(&path).unwrap();
        let cancel = AtomicBool::new(false);
        let tally = Tally::new(5, &cancel, &|_, _| {});
        let mut archive = ArchiveWriter::new(std::io::Cursor::new(Vec::new())).unwrap();
        seven_z_file(&mut archive, &items[0], file, &tally).unwrap();
        let made = archive.finish().unwrap().into_inner();
        let mut reader =
            sevenz_rust2::ArchiveReader::new(std::io::Cursor::new(made), sevenz_rust2::Password::empty()).unwrap();
        let entry = reader.archive().files[0].clone();
        assert_eq!((entry.name(), entry.is_directory()), ("a.txt", false));
        assert_eq!(entry.last_modified_date(), NtTime::try_from(modified).unwrap());
        assert_eq!(reader.read_file("a.txt").unwrap(), b"bytes");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A folder goes into a 7z as a folder with the dates it has on disk.
    #[test]
    fn a_folder_goes_into_a_7z_with_its_dates() {
        use std::os::windows::fs::{FileTimesExt, OpenOptionsExt};
        let dir = scratch("folder7z");
        let folder = dir.join("folder");
        fs::create_dir_all(&folder).unwrap();
        // Three different dates, so that none can pass for another (FILE_WRITE_ATTRIBUTES, FILE_FLAG_BACKUP_SEMANTICS).
        let at = |secs: u64| SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs);
        let times = fs::FileTimes::new()
            .set_created(at(1_500_000_000))
            .set_modified(at(1_600_000_000))
            .set_accessed(at(1_700_000_000));
        fs::OpenOptions::new()
            .access_mode(0x100)
            .custom_flags(0x0200_0000)
            .open(&folder)
            .unwrap()
            .set_times(times)
            .unwrap();
        let dest = dir.join("out.7z");
        let cancel = AtomicBool::new(false);
        compress_as(
            std::slice::from_ref(&folder),
            &dest,
            CompressFormat::SevenZ,
            None,
            &cancel,
            &|_, _| {},
        )
        .unwrap();
        let reader = sevenz_rust2::ArchiveReader::open(&dest, sevenz_rust2::Password::empty()).unwrap();
        let entry = reader.archive().files.iter().find(|f| f.name() == "folder").unwrap();
        assert!(entry.is_directory() && !entry.has_stream);
        assert!(entry.has_creation_date && entry.has_last_modified_date && entry.has_access_date);
        // Read once the 7z is made, as listing the folder can date its last access.
        let meta = fs::metadata(&folder).unwrap();
        let date = |time: std::io::Result<SystemTime>| NtTime::try_from(time.unwrap()).unwrap();
        assert_eq!(
            (entry.creation_date, entry.last_modified_date, entry.access_date),
            (date(meta.created()), date(meta.modified()), date(meta.accessed()))
        );
        drop(reader);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Bug: a folder's date that the file system doesn't keep, which Windows gives as zero, went into a 7z as a date
    /// of zero (1 January 1601).
    #[test]
    fn a_date_the_file_system_does_not_keep_stays_out_of_a_7z() {
        // Windows' zero, 1 January 1601, is 134,774 days before the Unix epoch.
        let zero = SystemTime::UNIX_EPOCH - std::time::Duration::from_hours(134_774 * 24);
        assert_eq!(nt_date(Ok(zero)), None);
        assert_eq!(nt_date(Err(std::io::Error::other("no date"))), None);
        assert_eq!(
            nt_date(Ok(SystemTime::UNIX_EPOCH)),
            NtTime::try_from(SystemTime::UNIX_EPOCH).ok()
        );
    }

    /// The entries of the tar `bytes`, as (name, bytes), in order.
    fn tar_entries(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
        tar::Archive::new(bytes)
            .entries()
            .unwrap()
            .map(|entry| {
                let mut entry = entry.unwrap();
                let name = entry.path().unwrap().to_string_lossy().into_owned();
                let mut data = Vec::new();
                entry.read_to_end(&mut data).unwrap();
                (name, data)
            })
            .collect()
    }

    /// Bug: a file that grew while a tar read it went in whole under a header with its old length, so the entries
    /// after it couldn't be read.
    #[test]
    fn a_file_that_grows_while_a_tar_reads_it_goes_in_at_its_headers_length() {
        let dir = scratch("grows");
        let path = dir.join("growing.log");
        fs::write(&path, [b'g'; 100]).unwrap();
        let file = File::open(&path).unwrap();
        // The length of the open file, as `tar_into` takes it, and then the file grows past the tar's next block.
        let len = file.metadata().unwrap().len();
        fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(&[b'h'; 1000])
            .unwrap();
        let cancel = AtomicBool::new(false);
        let tally = Tally::new(len, &cancel, &|_, _| {});
        let mut tar = tar::Builder::new(Vec::new());
        let source = Source::new(file, &path, &tally);
        append_exactly(&mut tar, &mut tar::Header::new_gnu(), "growing.log", len, source).unwrap();
        let mut after = tar::Header::new_gnu();
        after.set_size(5);
        tar.append_data(&mut after, "after.txt", &b"after"[..]).unwrap();
        assert_eq!(
            tar_entries(&tar.into_inner().unwrap()),
            [
                ("growing.log".to_string(), vec![b'g'; 100]),
                ("after.txt".to_string(), b"after".to_vec())
            ]
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Bug: a file that got shorter while a tar read it went in with fewer bytes than its header says, which left the
    /// entries after it unreadable in an archive that seemed made.
    #[test]
    fn a_file_that_gets_shorter_while_a_tar_reads_it_fails_and_is_named() {
        use glint_model::i18n::{Language, speaking};
        let dir = scratch("shrinks");
        let path = dir.join("shrinking.log");
        fs::write(&path, [b's'; 1000]).unwrap();
        let file = File::open(&path).unwrap();
        let len = file.metadata().unwrap().len();
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(100)
            .unwrap();
        let cancel = AtomicBool::new(false);
        let tally = Tally::new(len, &cancel, &|_, _| {});
        let mut tar = tar::Builder::new(Vec::new());
        let source = Source::new(file, &path, &tally);
        let failed = append_exactly(&mut tar, &mut tar::Header::new_gnu(), "shrinking.log", len, source).unwrap_err();
        let Error::Read { path: named, error } = &failed else {
            panic!("{failed:?}");
        };
        assert_eq!(*named, path);
        assert_eq!(error.kind(), std::io::ErrorKind::UnexpectedEof);
        assert_eq!(
            speaking(Language::En, || failed.to_string()),
            format!(
                "Couldn't read “{}”: The file got shorter while it was being read.",
                path.display()
            )
        );
        let said = speaking(Language::Pseudo, || failed.to_string());
        assert!(
            said.contains(&path.display().to_string()) && !said.contains("shorter"),
            "{said}"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    /// An archive file on a disk with no room left, which fails every write with Windows' `ERROR_DISK_FULL`.
    #[derive(Debug)]
    struct FullDisk;

    /// Windows' `ERROR_DISK_FULL`.
    const DISK_FULL: i32 = 112;

    impl Write for FullDisk {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::from_raw_os_error(DISK_FULL))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// A tar.zst that a full disk stops says the disk is full, in Windows' words. ruzstd panics when a write fails, so
    /// it said "the compressor failed".
    #[test]
    fn a_full_disk_under_a_tar_zst_says_the_disk_is_full() {
        let dir = scratch("full");
        let cancel = AtomicBool::new(false);
        // The small file's tar ends before the compressor's first write, and the large one's is still being sent when
        // that write fails.
        for (name, len) in [("small.txt", 1), ("large.bin", 1 << 20)] {
            let path = dir.join(name);
            fs::write(&path, vec![b'g'; len]).unwrap();
            let Gathered { items, mut skipped, .. } = gather(&[path]);
            let tally = Tally::new(len as u64, &cancel, &|_, _| {});
            match tar_zst_into(&items, &mut skipped, FullDisk, &tally) {
                Err(Error::Io(error)) => {
                    assert_eq!(error.raw_os_error(), Some(DISK_FULL), "{name}");
                    let windows = crate::fsx::words(&std::io::Error::from_raw_os_error(DISK_FULL));
                    assert_eq!(Error::Io(error).to_string(), windows, "{name}");
                }
                other => panic!("{name}: {other:?}"),
            }
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A compressor whose archive file can't be written stops taking the tar, so the tar stops at once rather than
    /// after every file has been read.
    #[test]
    fn a_compressor_that_cant_write_stops_taking_the_tar() {
        const CHUNKS: usize = 10_000;
        let (tx, rx) = std::sync::mpsc::sync_channel(16);
        let tar = std::thread::spawn(move || {
            let mut sent = 0;
            while sent < CHUNKS && tx.send(vec![b'g'; 1024]).is_ok() {
                sent += 1;
            }
            sent
        });
        let written = zstd_into(rx, FullDisk);
        assert!(
            matches!(&written, Err(e) if e.raw_os_error() == Some(DISK_FULL)),
            "{written:?}"
        );
        let sent = tar.join().unwrap();
        // ruzstd first writes after a 128 KiB block, which is 128 of these chunks, and the channel holds 16 more.
        assert!(sent < CHUNKS / 10, "the compressor took {sent} of {CHUNKS} chunks");
    }
}
