//! File X-Ray: a file's SHA-256, BLAKE3 and CRC32 in one pass; and the download mark (`:Zone.Identifier`) that
//! the menus and the preview read and Unblock takes off.

use crate::checksums::hex;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::marks::caps::keeps_streams;
use crate::said;
use glint_model::english;
use glint_model::paths::into_text;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// Bytes hashed when the X-Ray opens (256 MB), so a multi-GB ISO doesn't keep it waiting; asked for, the
/// whole file is hashed.
const MAX_HASH_BYTES: u64 = 256 * 1024 * 1024;

/// The stream that holds the mark Windows puts on a file from elsewhere.
const MARK: &str = "Zone.Identifier";

/// The most bytes of a mark that are read: more than its zone and two addresses take, each at most 2,083 characters.
const LONGEST_MARK: u64 = 16 * 1024;

/// The zone of the internet.
pub(crate) const INTERNET: u32 = 3;

/// An NTFS alternate data stream of a file.
#[derive(Clone, Debug)]
pub struct NtfsStream {
    /** Stream name such as ":Zone.Identifier:$DATA" */
    pub name: String,
    /** Clean stream identifier without ":$DATA", e.g. "Zone.Identifier" */
    pub clean_name: String,
    /// The stream's size in bytes.
    pub size: u64,
    /** Text preview if the stream is small UTF-8 text (e.g. Zone.Identifier). */
    pub preview: Option<String>,
}

/// The `ZoneIdentifier` stream of a downloaded file, parsed.
#[derive(Clone, Debug)]
pub struct ZoneIdentifier {
    /// The URL security zone: 0 My Computer, 1 Local intranet, 2 Trusted sites, 3 Internet, 4 Restricted sites.
    pub zone_id: u32,
    /// The zone's name as the window shows it.
    pub zone_label: String,
    /// The address the file was downloaded from, when the stream has one.
    pub host_url: Option<String>,
    /// The page that linked to it, when the stream has one.
    pub referrer_url: Option<String>,
}

/// A file's hashes.
#[derive(Clone, Debug)]
pub struct FileXRayReport {
    /// The file's path.
    pub path: String,
    /// SHA-256 as lowercase hex.
    pub sha256: String,
    /// BLAKE3 as lowercase hex.
    pub blake3: String,
    /// CRC32 as eight lowercase hex digits.
    pub crc32: String,
    /// Whether the hashes cover the whole file. False when it was cut at the limit for a quick look.
    pub hashes_complete: bool,
    /// How long hashing took, in milliseconds.
    pub elapsed_ms: f64,
}

/// Why a file couldn't be hashed, or a stream couldn't be removed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The hashing was stopped.
    #[error("{}", crate::cancel::CANCELLED)]
    Cancelled,
    /// The stream name has a character that can't be part of one.
    #[error("{}", said(english!("That isn't a name an NTFS stream can have."), &[]))]
    BadName,
    /// The file has no stream of this name.
    #[error("{}", said(english!("This file has no “:{name}” stream."), &[("name", .0.as_str())]))]
    NoStream(String),
    /// Windows refused to remove the stream.
    #[error(
        "{}",
        said(english!("Couldn't remove the stream “:{name}”: {error}"), &[("name", .name.as_str()), ("error", &.error.to_string())])
    )]
    Remove {
        /// The stream's name.
        name: String,
        /// Why it couldn't be removed.
        error: io::Error,
    },
    /// The file couldn't be read or the stream couldn't be listed.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Hashes a file on a thread of the engine's, as [`analyze_file`] does. Setting `stop` stops this hashing, and no
/// other.
///
/// # Errors
///
/// Any error from [`analyze_file`], or from the task that runs it.
pub async fn inspect_file_xray(path: PathBuf, full: bool, stop: Arc<AtomicBool>) -> Result<FileXRayReport, Error> {
    spawn_blocking(move || analyze_file(&path, full, &stop)).await?
}

/// Deletes one named stream of a file, on a thread of the engine's.
///
/// # Errors
///
/// Any error from removing the stream, or from the task that runs it.
pub async fn remove_ntfs_stream(path: PathBuf, stream_name: String) -> Result<(), Error> {
    spawn_blocking(move || delete_ads(&path, &stream_name)).await?
}

fn clean_stream_name(name: &str) -> &str {
    name.trim_start_matches(':')
        .trim_end_matches(":$DATA")
        .trim_end_matches(":$data")
}

/// The path of the stream `name` of the file at `path`.
fn stream_path(path: &Path, name: &str) -> PathBuf {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":");
    stream.push(name);
    stream.into()
}

/// Deletes one named stream, and only one the file really has: a name that NTFS would read as the
/// file's own data (`::$DATA`, `:$DATA`…) can never get here and delete the file instead.
///
/// # Errors
///
/// When `stream_name` isn't a plain stream name ([`Error::BadName`]), the file has no such stream, or it can't be
/// removed.
fn delete_ads(path: &Path, stream_name: &str) -> Result<(), Error> {
    let clean = clean_stream_name(stream_name);
    if clean.is_empty() || clean.contains([':', '\\', '/']) || clean.eq_ignore_ascii_case("$DATA") {
        return Err(Error::BadName);
    }
    if !list_streams(path)
        .iter()
        .any(|s| s.clean_name.eq_ignore_ascii_case(clean))
    {
        return Err(Error::NoStream(clean.into()));
    }
    fs::remove_file(stream_path(path, clean)).map_err(|error| Error::Remove {
        name: clean.into(),
        error,
    })
}

pub(crate) fn list_streams(path: &Path) -> Vec<NtfsStream> {
    let mut streams = Vec::new();
    for stream in glint_win::files::streams(path).unwrap_or_default() {
        // An `NtfsStream` holds its name as text.
        let name = into_text(stream.name);
        // The unnamed stream is the file's own contents, not an extra stream.
        if name.eq_ignore_ascii_case("::$DATA") || name.is_empty() {
            continue;
        }
        let clean_name = clean_stream_name(&name).to_string();
        let size = stream.size;
        let preview = if size > 0 && size <= 4096 && !clean_name.is_empty() {
            fs::read_to_string(stream_path(path, &clean_name))
                .ok()
                .map(|s| s.trim().to_string())
        } else {
            None
        };
        streams.push(NtfsStream {
            name,
            clean_name,
            size,
            preview,
        });
    }
    streams
}

/// The zone Windows marked a downloaded file with (3: the internet, 4: restricted sites), if it was. A mark that names
/// no zone counts as the internet.
///
/// # Errors
///
/// When the mark can't be read, so that the file may be from anywhere.
pub fn zone_of(path: &Path) -> io::Result<Option<u32>> {
    Ok(read_mark(path)?.map(|mark| zone_in(&mark).unwrap_or(INTERNET)))
}

/// What Windows marked a downloaded file with: its zone and where it came from. None for a file with no mark
/// (one made on this PC), or one that can't be read.
#[must_use]
pub fn zone_info(path: &Path) -> Option<ZoneIdentifier> {
    let mark = read_mark(path).ok()??;
    parse_zone_identifier(&String::from_utf8_lossy(&mark))
}

/// The zone that `mark` names, if it does.
fn zone_in(mark: &[u8]) -> Option<u32> {
    parse_zone_identifier(&String::from_utf8_lossy(mark)).map(|zone| zone.zone_id)
}

/// The start of the mark on the file at `path`, or `None` when it has none.
///
/// # Errors
///
/// When there may be a mark, and it can't be read.
fn read_mark(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let mut mark = Vec::new();
    let read = File::open(stream_path(path, MARK)).and_then(|stream| stream.take(LONGEST_MARK).read_to_end(&mut mark));
    match read {
        Ok(_) => Ok(Some(mark)),
        // No such stream, or a volume such as a FAT one, where the stream's path is no name at all.
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::InvalidFilename) => Ok(None),
        // Some shares and drives of other programs say it in another way, but know that they keep no streams.
        Err(_) if keeps_streams(path).is_ok_and(|keeps| !keeps) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Marks the file at `path` as one from the internet, so that Windows asks before it runs.
///
/// # Errors
///
/// As [`DownloadMark::put_on`].
pub(crate) fn mark_downloaded(path: &Path) -> io::Result<()> {
    DownloadMark::of_zone(INTERNET).put_on(path)
}

/// The mark that Windows puts on a file from elsewhere, for the files that come out of one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DownloadMark(Vec<u8>);

impl DownloadMark {
    /// The mark on the file at `path`, as it is, with where the file came from. `None` when it has none.
    ///
    /// One that is too long to be Windows' is only its zone. One that names no zone, or can't be read, is the
    /// internet's: the file may be from anywhere.
    pub(crate) fn on(path: &Path) -> Option<Self> {
        let mark = match read_mark(path) {
            Ok(mark) => mark?,
            Err(error) => {
                crate::crash::note(format_args!(
                    "couldn't read the download mark of {}: {error}",
                    path.display()
                ));
                return Some(Self::of_zone(INTERNET));
            }
        };
        match zone_in(&mark) {
            Some(_) if (mark.len() as u64) < LONGEST_MARK => Some(Self(mark)),
            zone => Some(Self::of_zone(zone.unwrap_or(INTERNET))),
        }
    }

    /// A mark that says only `zone`.
    fn of_zone(zone: u32) -> Self {
        Self(format!("[ZoneTransfer]\r\nZoneId={zone}\r\n").into_bytes())
    }

    /// Marks the file at `path` with it, which changes the file's date. Where files have no streams, they have no marks
    /// either.
    ///
    /// # Errors
    ///
    /// When Windows can't write the mark.
    pub(crate) fn put_on(&self, path: &Path) -> io::Result<()> {
        match fs::write(stream_path(path, MARK), &self.0) {
            Err(_) if keeps_streams(path).is_ok_and(|keeps| !keeps) => Ok(()),
            marked => marked,
        }
    }
}

fn parse_zone_identifier(text: &str) -> Option<ZoneIdentifier> {
    let mut zone_id = None;
    let mut host_url = None;
    let mut referrer_url = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some((k, v)) = line.split_once('=') {
            match k.trim() {
                "ZoneId" => zone_id = v.trim().parse::<u32>().ok(),
                "HostUrl" => host_url = Some(v.trim().to_string()),
                "ReferrerUrl" => referrer_url = Some(v.trim().to_string()),
                _ => {}
            }
        }
    }
    let zid = zone_id?;
    let label = match zid {
        0 => "Local Machine (Zone 0)",
        1 => "Local Intranet (Zone 1)",
        2 => "Trusted Sites (Zone 2)",
        3 => "Internet Download (Zone 3 — Blocked)",
        4 => "Restricted Sites (Zone 4 — Blocked)",
        _ => "Unknown Security Zone",
    };
    Some(ZoneIdentifier {
        zone_id: zid,
        zone_label: label.to_string(),
        host_url,
        referrer_url,
    })
}

/// A file's SHA-256, BLAKE3 and CRC32, of its first 256 MB, or of all of it when `full`.
///
/// # Errors
///
/// When `path` can't be read, or `cancel` is set ([`Error::Cancelled`]).
pub fn analyze_file(path: &Path, full: bool, cancel: &AtomicBool) -> Result<FileXRayReport, Error> {
    let started = Instant::now();
    let meta = fs::metadata(path)?;
    let logical_size = meta.len();
    let limit = if full { u64::MAX } else { MAX_HASH_BYTES };
    let mut sha256 = Sha256::new();
    let mut blake3 = blake3::Hasher::new();
    let mut crc32 = crc32fast::Hasher::new();
    let mut bytes_hashed = 0u64;
    if !meta.is_dir() && logical_size > 0 {
        let mut file = File::open(path)?;
        let mut buf = vec![0u8; 64 * 1024];
        while bytes_hashed < limit {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            let n = match file.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error.into()),
            };
            let slice = &buf[..n];
            sha256.update(slice);
            blake3.update(slice);
            crc32.update(slice);
            bytes_hashed += n as u64;
        }
    }
    Ok(FileXRayReport {
        path: path.display().to_string(),
        sha256: hex(&sha256.finalize()),
        blake3: blake3.finalize().to_hex().to_string(),
        crc32: format!("{:08x}", crc32.finalize()),
        hashes_complete: bytes_hashed >= logical_size,
        elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own for one test, with a file in it, deleted at the end.
    struct Sample(PathBuf);

    impl Sample {
        fn new(test: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("glint_xray_{test}_{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("report.docx"), b"x").unwrap();
            Self(dir)
        }

        fn file(&self) -> PathBuf {
            self.0.join("report.docx")
        }

        /// Marks the file with `text`. False where the volume keeps no streams.
        fn mark(&self, text: &[u8]) -> bool {
            fs::write(stream_path(&self.file(), MARK), text).is_ok()
        }
    }

    impl Drop for Sample {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn reports_standard_checksums() {
        let dir = std::env::temp_dir().join(format!("glint_xray_sums_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // NIST's "abc", and the IEEE 802.3 check value of "123456789".
        let abc = dir.join("abc.txt");
        fs::write(&abc, b"abc").unwrap();
        let report = analyze_file(&abc, false, &AtomicBool::new(false)).unwrap();
        assert_eq!(
            report.sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // BLAKE3's own reference value for "abc".
        assert_eq!(
            report.blake3,
            "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
        );
        assert!(report.hashes_complete);
        let stopped = analyze_file(&abc, false, &AtomicBool::new(true));
        assert!(matches!(stopped, Err(Error::Cancelled)), "{stopped:?}");
        let digits = dir.join("digits.txt");
        fs::write(&digits, b"123456789").unwrap();
        assert_eq!(
            analyze_file(&digits, false, &AtomicBool::new(false)).unwrap().crc32,
            "cbf43926"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_hashing_is_stopped_by_its_own_flag_alone() {
        let dir = std::env::temp_dir().join(format!("glint_xray_stops_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("data.bin");
        fs::write(&file, b"data").unwrap();
        let inspect = |stop: &Arc<AtomicBool>| {
            crate::host::async_runtime::block_on(inspect_file_xray(file.clone(), false, stop.clone()))
        };
        let (stopped, other) = (Arc::new(AtomicBool::new(true)), Arc::new(AtomicBool::new(false)));
        let first = inspect(&stopped);
        assert!(matches!(first, Err(Error::Cancelled)), "{first:?}");
        // One that starts after it isn't stopped by it, and doesn't clear its flag.
        assert!(inspect(&other).is_ok_and(|report| report.hashes_complete));
        assert!(stopped.load(Ordering::Relaxed));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_cant_be_read_says_why_instead_of_hashing_part_of_it() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let dir = std::env::temp_dir().join(format!("glint_xray_held_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("held.bin");
        fs::write(&file, b"data").unwrap();
        // Held open with no sharing, as a program that locks its file does.
        let held = fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
        let report = analyze_file(&file, false, &AtomicBool::new(false));
        drop(held);
        let _ = fs::remove_dir_all(&dir);
        assert!(matches!(report, Err(Error::Io(_))), "{report:?}");
    }

    #[test]
    fn never_deletes_the_file_itself() {
        let dir = std::env::temp_dir().join(format!("glint_xray_main_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("keep.txt");
        fs::write(&file, b"still here").unwrap();
        for name in ["::$DATA", ":$DATA", "$DATA", "", ":", "x:y"] {
            let refused = delete_ads(&file, name);
            assert!(matches!(refused, Err(Error::BadName)), "{name:?}: {refused:?}");
        }
        let missing = delete_ads(&file, "Zone.Identifier");
        assert!(
            matches!(&missing, Err(Error::NoStream(name)) if name == "Zone.Identifier"),
            "{missing:?}"
        );
        assert_eq!(fs::read(&file).unwrap(), b"still here");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_the_download_mark_and_takes_it_off() {
        let dir = std::env::temp_dir().join(format!("glint_xray_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sample.bin");
        fs::write(&path, b"Hello from Glint X-Ray!").unwrap();
        assert!(zone_info(&path).is_none(), "made here: no mark");
        // The mark Windows writes on a download.
        let marked = fs::write(
            stream_path(&path, "Zone.Identifier"),
            "[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://example.com/file.zip\r\n",
        )
        .is_ok();
        if marked {
            let zone = zone_info(&path).unwrap();
            assert_eq!(zone.zone_id, 3);
            assert_eq!(zone.host_url.as_deref(), Some("https://example.com/file.zip"));
            assert_eq!(zone_of(&path).unwrap(), Some(3));
            delete_ads(&path, "Zone.Identifier").unwrap();
            assert!(zone_info(&path).is_none());
            assert_eq!(zone_of(&path).unwrap(), None);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// What says whether a file may be given to Windows' previewers: no mark, however odd, lets one through that
    /// Windows marked.
    #[test]
    fn a_mark_without_a_zone_is_from_the_internet_and_an_endless_one_is_read_no_further_than_one_can_be() {
        let sample = Sample::new("odd_mark");
        let path = sample.file();
        if !sample.mark(b"[ZoneTransfer]\r\n") {
            return;
        }
        assert_eq!(zone_of(&path).unwrap(), Some(INTERNET));

        let mut endless = vec![b' '; 10 * 1024 * 1024];
        endless.extend_from_slice(b"\r\nZoneId=0\r\n");
        assert!(sample.mark(&endless));
        assert_eq!(zone_of(&path).unwrap(), Some(INTERNET), "its end isn't read");
        assert!(zone_info(&path).is_none());
    }

    #[test]
    fn what_comes_out_of_a_file_gets_its_mark_as_it_is_or_the_zone_that_an_odd_one_stands_for() {
        let sample = Sample::new("handed_on");
        let (path, out) = (sample.file(), sample.0.join("out.txt"));
        assert_eq!(DownloadMark::on(&path), None, "made here");
        if !sample.mark(b"x") {
            return;
        }
        fs::write(&out, b"x").unwrap();
        let handed_on = |mark: &[u8]| {
            assert!(sample.mark(mark));
            DownloadMark::on(&path).unwrap().put_on(&out).unwrap();
            fs::read(stream_path(&out, MARK)).unwrap()
        };
        let browsers =
            b"[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl=https://example.com/\r\nHostUrl=https://example.com/\xE9\r\n";
        assert_eq!(handed_on(browsers), browsers, "where it came from too");
        assert_eq!(handed_on(b"[ZoneTransfer]\r\n"), b"[ZoneTransfer]\r\nZoneId=3\r\n");
        let mut endless = b"[ZoneTransfer]\r\nZoneId=4\r\n".to_vec();
        endless.resize(10 * 1024 * 1024, b' ');
        assert_eq!(handed_on(&endless), b"[ZoneTransfer]\r\nZoneId=4\r\n");
    }

    #[test]
    fn a_mark_that_cannot_be_read_is_an_error_and_not_a_file_without_one() {
        let sample = Sample::new("denied_mark");
        let path = sample.file();
        if !sample.mark(b"[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://example.com/\r\n") {
            return;
        }
        crate::testing::icacls(&path, &["/deny", "*S-1-1-0:(RD)"]);
        let (refused, handed_on) = (zone_of(&path), DownloadMark::on(&path));
        crate::testing::icacls(&path, &["/remove:d", "*S-1-1-0"]);
        assert_eq!(refused.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(handed_on, Some(DownloadMark::of_zone(INTERNET)));
        assert_eq!(zone_of(&path).unwrap(), Some(INTERNET));
        assert_eq!(zone_of(&path.with_file_name("no such file")).unwrap(), None);
    }

    /// Why a file's stream couldn't be found or removed is said in the interface's language; the stream's name and
    /// Windows' words go in as they are, and a stop keeps its plain word, which the window says in its own.
    #[test]
    fn why_a_stream_was_not_removed_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || {
            [
                Error::BadName,
                Error::NoStream("Zone.Identifier".into()),
                Error::Remove {
                    name: "Zone.Identifier".into(),
                    error: io::Error::other("Access is denied."),
                },
            ]
            .map(|error| error.to_string())
        });
        for text in &said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
        assert!(said[1].contains("“:Zone.Identifier”"), "{}", said[1]);
        assert!(said[2].contains("Access is denied."), "{}", said[2]);
        assert_eq!(speaking(Language::Pseudo, || Error::Cancelled.to_string()), "cancelled");
    }
}
