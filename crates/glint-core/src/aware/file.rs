//! What can be found out about one file: one function per part ([`super::Part`]).
//!
//! Each takes what it needs and returns an `Option`: `None` is "not known", which the window draws as nothing
//! (only what is known is said). None of them panics, whatever the path, and none of them reads a cloud
//! file that isn't on the disk: the probe doesn't ask them to.

use super::{Media, Origin, Signer, Text};
use crate::sign::State;
use glint_model::aware::{Sums, SumsWant};
use glint_model::num::usize_from_u64;
use glint_model::paths::into_text;
use glint_win::files::metadata;
use glint_win::shell::associations;
use glint_win::time::unix_ms;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// The names of the apps that have the file open, each once, in the order Windows lists them. `Some(empty)`
/// means nobody has it open; `None` that Windows couldn't be asked.
#[must_use]
pub fn locked_by(path: &Path) -> Option<Vec<String>> {
    let report = crate::locks::who_locks_now(&[path.to_path_buf()]).ok()?;
    let mut names: Vec<String> = Vec::new();
    for process in report.processes {
        if !process.name.is_empty() && !names.contains(&process.name) {
            names.push(process.name);
        }
    }
    Some(names)
}

/// Whether any app has any of these files open, in one question. `None` when Windows couldn't be asked.
#[must_use]
pub fn any_locked(paths: &[PathBuf]) -> Option<bool> {
    Some(!crate::locks::who_locks_now(paths).ok()?.processes.is_empty())
}

/// Where the file came from, from its Mark of the Web. `None` when it has no mark.
pub fn origin(path: &Path) -> Option<Origin> {
    let zone = crate::xray::zone_info(path)?;
    let host = zone
        .host_url
        .as_deref()
        .and_then(host_of)
        .or_else(|| zone.referrer_url.as_deref().and_then(host_of))
        .unwrap_or_default();
    Some(Origin {
        host,
        blocked: zone.zone_id >= 3,
    })
}

/// The host of an address, without a leading "www.".
fn host_of(address: &str) -> Option<String> {
    let url = url::Url::parse(address.trim()).ok()?;
    let host = url.host_str()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    (!host.is_empty()).then(|| host.to_string())
}

/// Who signed it: `Signed(name)` when Windows says the signature holds, `Unsigned` when there is none, and
/// `Broken` or `Revoked` for the two answers Windows is certain of that matter before a program runs. Anything
/// else (expired, untrusted, not sure) is `None`: Glint doesn't say what it isn't sure of.
#[must_use]
pub fn signer(path: &Path) -> Option<Signer> {
    let signature = crate::sign::verify(path);
    shown(signature.state, signature.signer)
}

/// What is said of a signature in `state`, with the signer's name when Windows gave one.
fn shown(state: State, signer: Option<String>) -> Option<Signer> {
    match state {
        State::Valid => signer.filter(|name| !name.is_empty()).map(Signer::Signed),
        State::Unsigned => Some(Signer::Unsigned),
        State::Invalid => Some(Signer::Broken),
        State::Revoked => Some(Signer::Revoked),
        // An expired certificate may belong to an old program that is fine; untrusted and unknown are not judged.
        State::Untrusted | State::Expired | State::Unknown => None,
    }
}

/// The checksums `want` asks for, made of the file at `path` in one pass; `most` is the biggest file read. None
/// when it can't be read, is bigger, or `stop` was set while it was read.
pub fn sums(path: &Path, want: SumsWant, most: u64, stop: &AtomicBool) -> Option<Sums> {
    crate::checksums::digest(path, want, Some(most), stop)
}

/// The folder an archive at `path` was extracted to: the one beside it that has its name (`foo.zip` and `foo`; for
/// `foo.tar.gz` too, `foo`), as Extract here makes it. `Some(None)` when there is no such folder; `None` for a
/// path with no name or no folder to look in.
#[must_use]
pub fn extracted(path: &Path) -> Option<Option<String>> {
    let (parent, stem) = (path.parent()?, Path::new(path.file_stem()?));
    let stem = match stem.extension() {
        Some(tar) if tar.eq_ignore_ascii_case("tar") => stem.file_stem().map_or(stem, Path::new),
        _ => stem,
    };
    let folder = parent.join(stem);
    // The window opens the folder by its path as text.
    Some(folder.is_dir().then(|| into_text(folder)))
}

/// When the file or folder was made, in ms since 1970. `None` where its file system doesn't say.
#[must_use]
pub fn created(path: &Path) -> Option<i64> {
    unix_ms(metadata(path).ok()?.created)
}

/// A picture's or video's size, a video's or song's length and a video's frame rate, as the media reader has them (zero for
/// what it doesn't say). `None` when it says neither how large nor how long it is.
#[must_use]
pub fn media(path: &Path) -> Option<Media> {
    let details = crate::media::details_now(path)?;
    if details.width.is_none() && details.height.is_none() && details.duration.is_none() {
        return None;
    }
    let seconds = details.duration.filter(|s| s.is_finite() && *s > 0.0).unwrap_or(0.0);
    Some(Media {
        width: details.width.unwrap_or(0),
        height: details.height.unwrap_or(0),
        seconds,
        frame_rate: details.frame_rate.unwrap_or(0),
    })
}

/// How much of a text file is read at a time.
const PIECE: usize = 1 << 20;
/// How much of its start is looked at for a zero byte, which says it isn't text.
const SNIFF: usize = 8 << 10;

/// Reads until `buf` is full or the file ends; how many bytes it got.
///
/// # Errors
///
/// When reading the file fails (being interrupted doesn't count).
fn fill(file: &mut std::fs::File, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut got = 0;
    while got < buf.len() {
        match file.read(&mut buf[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(got)
}

/// A file's lines, counted with SIMD in 1 MB pieces, or `binary` when a zero byte is in its first 8 KB. `None`
/// when it can't be read or `stop` was set.
pub fn text(path: &Path, stop: &AtomicBool) -> Option<Text> {
    let mut file = std::fs::File::open(path).ok()?;
    let cap = file
        .metadata()
        .map_or(PIECE, |m| usize_from_u64(m.len().min(PIECE as u64).max(1)));
    let mut buf = vec![0u8; cap];
    let mut lines = 0u64;
    let mut last = None;
    let mut first = true;
    loop {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let got = fill(&mut file, &mut buf).ok()?;
        let piece = buf.get(..got)?;
        if piece.is_empty() {
            break;
        }
        if first {
            first = false;
            if memchr::memchr(0, piece.get(..SNIFF.min(piece.len()))?).is_some() {
                return Some(Text { lines: 0, binary: true });
            }
        }
        lines += memchr::memchr_iter(b'\n', piece).count() as u64;
        last = piece.last().copied();
        if got < buf.len() {
            break;
        }
    }
    // A last line with no end of line still counts.
    if last.is_some_and(|byte| byte != b'\n') {
        lines += 1;
    }
    Some(Text { lines, binary: false })
}

/// A PDF's page count, from Windows' own reader. `None` for one with a password or one Windows can't read.
///
/// The reader's calls are waited on, which Windows allows only in the multithreaded apartment. The probe lanes'
/// threads are in it already (`pool::begin_thread`), so there the work runs where it is; any other thread (a
/// lane that couldn't be made, a test) gets a scoped thread of its own, as ocr.rs does.
#[must_use]
pub fn pages(path: &Path) -> Option<u32> {
    use windows::core::HSTRING;

    let path = HSTRING::from(path);
    let count = if super::pool::in_mta() {
        count_pages(&path)
    } else {
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    glint_win::com::mta();
                    count_pages(&path)
                })
                .join()
                .ok()
        })?
    };
    count.ok()?.filter(|&n| n > 0)
}

/// The page count of the PDF at `path`; `Ok(None)` when it has a password. Must run in the MTA.
///
/// # Errors
///
/// When Windows can't open the file as a PDF or count its pages.
fn count_pages(path: &windows::core::HSTRING) -> windows::core::Result<Option<u32>> {
    use windows::Data::Pdf::PdfDocument;
    use windows::Storage::StorageFile;

    let file = StorageFile::GetFileFromPathAsync(path)?.join()?;
    let document = PdfDocument::LoadFromFileAsync(&file)?.join()?;
    if document.IsPasswordProtected()? {
        return Ok(None);
    }
    Ok(Some(document.PageCount()?))
}

/// Where a shortcut, a symbolic link or a junction points, as text for the window.
#[must_use]
pub fn target(path: &Path) -> Option<String> {
    let is_shortcut = path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"));
    let target = if is_shortcut {
        crate::recent::link_target(path)
    } else {
        crate::fsx::link_target(path)
    };
    target
        .map(into_text)
        // A drive that is mounted in a folder has only a long number for a name.
        .filter(|target| !target.is_empty() && !target.starts_with(r"\\?\Volume{"))
}

/// How long the app Windows named for an extension is reused for other files of that kind. A whole selection costs
/// one question to Windows, and a default app changed since is asked about again soon after.
const APP_FRESH: Duration = Duration::from_secs(2);

/// What Windows answered for one extension.
struct Named {
    /// When Windows was asked.
    at: Instant,
    /// The app's name, or None when Windows named no app.
    app: Option<String>,
}

/// The apps Windows named lately, by extension.
#[derive(Default)]
struct Apps(HashMap<OsString, Named>);

impl Apps {
    /// What Windows named for `ext`, if it was asked less than [`APP_FRESH`] before `now`.
    fn fresh(&self, ext: &OsStr, now: Instant) -> Option<&Named> {
        self.0
            .get(ext)
            .filter(|named| now.saturating_duration_since(named.at) < APP_FRESH)
    }

    /// Keeps what Windows named for `ext` at `now`, and lets go of the stale answers.
    fn keep(&mut self, ext: OsString, now: Instant, app: Option<String>) {
        self.0
            .retain(|_, named| now.saturating_duration_since(named.at) < APP_FRESH);
        self.0.insert(ext, Named { at: now, app });
    }
}

/// The apps named lately, shared by the probe's threads.
static OPENS_WITH: LazyLock<Mutex<Apps>> = LazyLock::new(|| Mutex::new(Apps::default()));

/// The name of the app that opens this kind of file ("Photos"). Windows is asked again once the last answer for
/// the extension is `APP_FRESH` old.
#[must_use]
pub fn opens_with(path: &Path) -> Option<String> {
    opens_with_by(path, friendly_name)
}

/// [`opens_with`], with `ask` as what asks Windows.
fn opens_with_by(path: &Path, ask: impl FnOnce(&OsStr) -> Option<String>) -> Option<String> {
    let ext = crate::fsx::lowercase(path.extension()?);
    if ext.is_empty() {
        return None;
    }
    let apps = || OPENS_WITH.lock().unwrap_or_else(PoisonError::into_inner);
    // The lock isn't held while Windows is asked, which can take a few milliseconds.
    if let Some(named) = apps().fresh(&ext, Instant::now()) {
        return named.app.clone();
    }
    let app = ask(&ext);
    apps().keep(ext, Instant::now(), app.clone());
    app
}

/// Forgets the apps Windows named, so it is asked again for the next file of each kind. Called after the app
/// picker closes, since its "Always use this app" changes what opens every file of the kind.
pub fn forget_apps() {
    OPENS_WITH.lock().unwrap_or_else(PoisonError::into_inner).0.clear();
}

/// What Windows calls the app that opens files with the extension `ext`, or `None` when no app does.
fn friendly_name(ext: &OsStr) -> Option<String> {
    let mut dotted = OsString::from(".");
    dotted.push(ext);
    // Windows answers a kind no app opens with its app picker. Asking it to ignore unknown kinds instead
    // (ASSOCF_INIT_IGNOREUNKNOWN) names Notepad for text no app is set for, which opening such a file doesn't run.
    // Only OpenWith.exe is matched, and text keeps that name whole.
    if associations::executable(&dotted)
        .map(into_text)
        .as_deref()
        .and_then(trimmed)
        .is_some_and(|program| is_app_picker(&program))
    {
        return None;
    }
    associations::app_name(&dotted).as_deref().and_then(trimmed)
}

/// Whether `program` is Windows' app picker ("Pick an app"), OpenWith.exe.
fn is_app_picker(program: &str) -> bool {
    Path::new(program)
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("OpenWith.exe"))
}

/// `text` without the spaces around it; `None` when nothing is left.
fn trimmed(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;
    use std::fmt::Write as _;
    use std::sync::atomic::AtomicU32;

    /// Numbers the test folders. Process-wide, as tests run at once on threads of this process.
    static COUNTER: AtomicU32 = AtomicU32::new(0);

    /// A folder of the test's own, removed when it goes out of scope.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Scratch {
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let dir = std::env::temp_dir().join(format!("glint-aware-file-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let _ = std::fs::create_dir_all(&dir);
            Scratch(dir)
        }

        fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.0.join(name);
            let _ = std::fs::write(&path, bytes);
            path
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn lines_of(bytes: &[u8]) -> Option<Text> {
        let dir = Scratch::new();
        let path = dir.write("t.txt", bytes);
        text(&path, &AtomicBool::new(false))
    }

    #[test]
    fn an_archive_named_with_an_unpaired_surrogate_finds_the_folder_it_was_extracted_to() {
        let dir = Scratch::new();
        for (archive, folder) in [("a", "b.zip"), ("c", "d.tar.gz")].map(|(before, after)| {
            let archive = dir.0.join(crate::testing::name_with(before, 0xD800, after));
            let stem = after.split_once('.').map_or(after, |(stem, _)| stem);
            (archive, dir.0.join(crate::testing::name_with(before, 0xD800, stem)))
        }) {
            std::fs::write(&archive, b"PK").unwrap();
            assert_eq!(extracted(&archive), Some(None));
            std::fs::create_dir(&folder).unwrap();
            assert_eq!(extracted(&archive), Some(Some(into_text(folder))));
        }
    }

    #[test]
    fn windows_is_asked_about_an_extension_with_its_unpaired_surrogate() {
        let dir = Scratch::new();
        let file = dir.0.join(crate::testing::name_with("a.X", 0xD800, "Y"));
        std::fs::write(&file, b"x").unwrap();
        let mut asked = None;
        let app = opens_with_by(&file, |ext| {
            asked = Some(ext.to_owned());
            Some("App".into())
        });
        assert_eq!(app.as_deref(), Some("App"));
        assert_eq!(asked, Some(crate::testing::name_with("x", 0xD800, "y")));
    }

    #[test]
    fn a_text_file_has_a_line_for_each_end_of_line_and_one_more_for_an_unended_last_line() {
        assert_eq!(
            lines_of(b"a\nb\n"),
            Some(Text {
                lines: 2,
                binary: false
            })
        );
        assert_eq!(
            lines_of(b"a\nb"),
            Some(Text {
                lines: 2,
                binary: false
            })
        );
        assert_eq!(
            lines_of(b""),
            Some(Text {
                lines: 0,
                binary: false
            })
        );
    }

    #[test]
    fn lines_are_counted_right_across_the_pieces() {
        let mut line = vec![b'x'; 99];
        line.push(b'\n');
        let big: Vec<u8> = line.iter().copied().cycle().take(100 * 30_000).collect();
        assert!(big.len() > 2 * PIECE);
        assert_eq!(
            lines_of(&big),
            Some(Text {
                lines: 30_000,
                binary: false
            })
        );
    }

    #[test]
    fn a_file_with_a_zero_byte_near_its_start_is_binary() {
        let mut bytes = b"MZ\0\0 some program".to_vec();
        bytes.extend(std::iter::repeat_n(b'\n', 50));
        assert_eq!(lines_of(&bytes), Some(Text { lines: 0, binary: true }));
    }

    #[test]
    fn a_stop_flag_set_before_the_call_gives_nothing() {
        let dir = Scratch::new();
        let path = dir.write("t.txt", b"a\nb\n");
        assert_eq!(text(&path, &AtomicBool::new(true)), None);
        assert_eq!(text(&dir.0.join("missing.txt"), &AtomicBool::new(false)), None);
    }

    /// A one-page PDF Windows' reader accepts (its cross-reference table is written out properly).
    fn tiny_pdf() -> Vec<u8> {
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] >>",
        ];
        let mut pdf = String::from(
            "%PDF-1.4
",
        );
        let mut offsets = Vec::new();
        for (n, body) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            let _ = write!(
                pdf,
                "{} 0 obj
{body}
endobj
",
                n + 1
            );
        }
        let table = pdf.len();
        let _ = write!(
            pdf,
            "xref
0 {}
0000000000 65535 f 
",
            objects.len() + 1
        );
        for offset in offsets {
            let _ = writeln!(pdf, "{offset:010} 00000 n ");
        }
        let _ = write!(
            pdf,
            "trailer
<< /Size {} /Root 1 0 R >>
startxref
{table}
%%EOF
",
            objects.len() + 1
        );
        pdf.into_bytes()
    }

    #[test]
    fn a_pdfs_pages_are_counted_on_a_lane_thread_and_on_any_other() {
        let dir = Scratch::new();
        let path = dir.write("one.pdf", &tiny_pdf());
        let not_pdf = dir.write("not.pdf", b"just words");
        // On a thread of its own (a test thread isn't in the MTA): the scoped-thread path.
        assert!(!super::super::pool::in_mta());
        let elsewhere = pages(&path);
        assert_eq!(pages(&not_pdf), None);
        assert_eq!(pages(&dir.0.join("missing.pdf")), None);
        // On a lane's thread: straight on it.
        let on_lane = super::super::pool::install(super::super::Lane::Now, || (pages(&path), pages(&not_pdf)));
        assert_eq!(on_lane, (elsewhere, None));
        assert_eq!(elsewhere, Some(1));
    }

    fn mark(dir: &Scratch, name: &str, zone: &str) -> Option<PathBuf> {
        let path = dir.write(name, b"data");
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        std::fs::write(stream, zone).ok()?;
        Some(path)
    }

    #[test]
    fn a_file_from_the_internet_says_where_from_and_is_blocked() {
        let dir = Scratch::new();
        let zone = "[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://www.example.com/a/file.zip\r\n";
        let Some(path) = mark(&dir, "a.zip", zone) else { return };
        assert_eq!(
            origin(&path),
            Some(Origin {
                host: "example.com".into(),
                blocked: true
            })
        );
        let Some(path) = mark(&dir, "b.zip", "[ZoneTransfer]\r\nZoneId=1\r\n") else {
            return;
        };
        assert_eq!(
            origin(&path),
            Some(Origin {
                host: String::new(),
                blocked: false
            })
        );
    }

    #[test]
    fn the_referrer_stands_in_when_there_is_no_host_url() {
        let dir = Scratch::new();
        let zone = "[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl=https://github.com/x/y/releases\r\n";
        let Some(path) = mark(&dir, "a.zip", zone) else { return };
        assert_eq!(
            origin(&path),
            Some(Origin {
                host: "github.com".into(),
                blocked: true
            })
        );
    }

    #[test]
    fn a_file_with_no_mark_has_no_origin() {
        let dir = Scratch::new();
        let path = dir.write("plain.txt", b"hi");
        assert_eq!(origin(&path), None);
    }

    #[test]
    fn a_file_nobody_has_open_is_locked_by_nobody_and_a_missing_one_does_not_panic() {
        let dir = Scratch::new();
        let path = dir.write("free.txt", b"hi");
        if let Some(names) = locked_by(&path) {
            assert!(names.is_empty(), "{names:?}");
        }
        let _ = locked_by(&dir.0.join("missing.txt"));
    }

    #[test]
    fn a_plain_text_file_is_unsigned_and_notepad_is_not() {
        let dir = Scratch::new();
        let path = dir.write("t.txt", b"hello");
        assert_eq!(signer(&path), Some(Signer::Unsigned));
        let notepad = r"C:\Windows\System32\notepad.exe";
        assert_ne!(signer(Path::new(notepad)), Some(Signer::Unsigned));
    }

    #[test]
    fn a_broken_or_revoked_signature_has_its_own_line_and_the_uncertain_ones_have_none() {
        let named = || Some("Acme Ltd".to_string());
        assert_eq!(shown(State::Valid, named()), Some(Signer::Signed("Acme Ltd".into())));
        assert_eq!(shown(State::Valid, None), None, "a name is all a valid one says");
        assert_eq!(shown(State::Unsigned, None), Some(Signer::Unsigned));
        assert_eq!(shown(State::Invalid, named()), Some(Signer::Broken));
        assert_eq!(shown(State::Revoked, named()), Some(Signer::Revoked));
        for state in [State::Untrusted, State::Expired, State::Unknown] {
            assert_eq!(shown(state, named()), None, "{state:?}");
        }
    }

    #[test]
    fn a_name_with_no_extension_opens_with_nothing_and_asking_twice_agrees() {
        assert_eq!(opens_with(Path::new("README")), None);
        assert_eq!(opens_with(Path::new("C:\\x\\")), None);
        assert_eq!(opens_with(Path::new("a.txt")), opens_with(Path::new("b.TXT")));
    }

    #[test]
    fn a_kind_of_file_no_app_opens_has_no_app_and_none_is_named_after_the_app_picker() {
        assert_eq!(friendly_name(OsStr::new("glint-no-app-opens-this")), None);
        // Which kinds have an app differs by machine (GitHub's Windows runners have none for text or consoles), so
        // these are only checked never to be named after the picker, which is what Windows names for a kind no app
        // opens.
        let picker = associations::app_name(OsStr::new(".glint-no-app-opens-this"))
            .as_deref()
            .and_then(trimmed);
        for ext in ["txt", "msc"] {
            let name = friendly_name(OsStr::new(ext));
            assert!(
                name.is_none() || name != picker,
                "{ext} is named after the app picker: {name:?}"
            );
        }
    }

    #[test]
    #[ignore = "needs a machine where an app opens text; GitHub's Windows runners have none"]
    fn a_kind_of_file_an_app_opens_is_named_after_it() {
        assert!(friendly_name(OsStr::new("txt")).is_some(), "Notepad opens text");
    }

    #[test]
    fn only_the_app_picker_is_the_app_picker() {
        assert!(is_app_picker(r"C:\Windows\System32\OpenWith.exe"));
        assert!(is_app_picker(r"c:\windows\system32\openwith.EXE"));
        assert!(!is_app_picker(r"C:\Windows\System32\notepad.exe"));
        assert!(!is_app_picker(r"C:\Tools\NotOpenWith.exe"));
        assert!(!is_app_picker(""));
    }

    #[test]
    fn an_app_windows_named_is_used_until_it_is_stale_and_then_asked_for_again() {
        let mut apps = Apps::default();
        let start = Instant::now();
        let app = |apps: &Apps, ext: &str, now| apps.fresh(OsStr::new(ext), now).map(|named| named.app.clone());
        assert_eq!(app(&apps, "txt", start), None, "never asked");
        apps.keep("txt".into(), start, Some("Notepad".into()));
        apps.keep("xyz".into(), start, None);
        assert_eq!(app(&apps, "txt", start + APP_FRESH / 2), Some(Some("Notepad".into())));
        assert_eq!(app(&apps, "xyz", start), Some(None), "no app is an answer too");
        assert_eq!(app(&apps, "txt", start + APP_FRESH), None, "stale, so asked again");
        apps.keep("pdf".into(), start + APP_FRESH, Some("Edge".into()));
        assert_eq!(apps.0.len(), 1, "the stale answers were let go of");
    }

    #[test]
    fn forgotten_apps_are_asked_for_again() {
        let apps = || OPENS_WITH.lock().unwrap_or_else(PoisonError::into_inner);
        // Kept as if asked an hour from now, so that it isn't let go of as stale when another test keeps an answer.
        let (ext, now) = (
            OsStr::new("glint-forget-test"),
            Instant::now() + Duration::from_secs(3600),
        );
        apps().keep(ext.into(), now, Some("Notepad".into()));
        assert!(apps().fresh(ext, now).is_some());
        forget_apps();
        assert!(apps().fresh(ext, now).is_none());
    }

    #[test]
    fn an_archive_whose_folder_is_beside_it_was_extracted_and_one_without_was_not() {
        let dir = Scratch::new();
        let zip = dir.write("pack.zip", b"PK");
        assert_eq!(extracted(&zip), Some(None), "no folder yet");
        let _ = std::fs::create_dir_all(dir.0.join("pack"));
        assert_eq!(
            extracted(&zip),
            Some(Some(dir.0.join("pack").to_string_lossy().into_owned()))
        );
        // A file with the folder's name is not an extraction.
        let other = dir.write("other.zip", b"PK");
        dir.write("other", b"x");
        assert_eq!(extracted(&other), Some(None));
    }

    #[test]
    fn a_tar_archive_is_named_without_its_tar_as_extract_here_names_it() {
        let dir = Scratch::new();
        let tgz = dir.write("src.tar.gz", b"x");
        let bare = dir.write(".tar", b"x");
        assert_eq!(extracted(&tgz), Some(None));
        let _ = std::fs::create_dir_all(dir.0.join("src"));
        assert_eq!(
            extracted(&tgz),
            Some(Some(dir.0.join("src").to_string_lossy().into_owned()))
        );
        assert_eq!(
            extracted(&bare),
            Some(None),
            "a name that is only an extension has no stem to strip"
        );
        assert_eq!(extracted(Path::new("")), None);
    }

    #[test]
    fn a_junction_says_which_folder_it_leads_to() {
        let scratch = Scratch::new();
        let (real, way) = (scratch.0.join("real"), scratch.0.join("way"));
        std::fs::create_dir(&real).unwrap();
        glint_win::files::make_junction(&way, &real).unwrap();
        assert_eq!(target(&way), Some(into_text(&real)));
        assert_eq!(target(&real), None);
        std::fs::remove_dir(&way).unwrap();
    }

    #[test]
    fn hosts_lose_their_www() {
        assert_eq!(host_of("https://www.example.com/a"), Some("example.com".into()));
        assert_eq!(host_of("https://cdn.example.com/a"), Some("cdn.example.com".into()));
        assert_eq!(host_of("not an address"), None);
    }
}
