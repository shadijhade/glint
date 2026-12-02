//! Checksums of files: making them, and checking a folder's files against a sums file (`SHA256SUMS`, `foo.sha256`).
//!
//! Aware uses [`digest`] to compare a file with a checksum copied from a download page; the "Check files in this
//! folder" row uses [`check`] on a `.sha256`, `.sha512` or `.b3sum` file. Hashing is RustCrypto's SHA-2 and
//! BLAKE3, which the engine already builds for File X-Ray. MD5 and SHA-1, which no such
//! crate makes, are made by Windows' own CNG (`bcrypt.dll`).

use crate::host::async_runtime::{JoinError, spawn_blocking};
use glint_model::aware::{Algo, Sums, SumsWant};
use rayon::prelude::*;
use sha2::{Digest, Sha256, Sha512};
use std::fmt::Write as _;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// How much of a file is read at once; `stop` is looked at between pieces.
const PIECE: usize = 1024 * 1024;

/// MD5 and SHA-1 by Windows' CNG, a piece at a time. Every failure is a `None`, never a panic.
mod cng {
    use windows::Win32::Security::Cryptography::{
        BCRYPT_ALG_HANDLE, BCRYPT_HASH_HANDLE, BCRYPT_MD5_ALGORITHM, BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS,
        BCRYPT_SHA1_ALGORITHM, BCryptCloseAlgorithmProvider, BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash,
        BCryptHashData, BCryptOpenAlgorithmProvider,
    };
    use windows::core::PCWSTR;

    /// One hash being made, and the provider it comes from; both are given back when it is dropped.
    pub struct Hasher {
        provider: BCRYPT_ALG_HANDLE,
        hash: BCRYPT_HASH_HANDLE,
        /// How long the finished hash is.
        len: usize,
    }

    impl Hasher {
        /// MD5 (`md5`) or SHA-1.
        pub fn new(md5: bool) -> Option<Hasher> {
            let (name, len): (PCWSTR, usize) = if md5 {
                (BCRYPT_MD5_ALGORITHM, 16)
            } else {
                (BCRYPT_SHA1_ALGORITHM, 20)
            };
            let mut provider = BCRYPT_ALG_HANDLE::default();
            // SAFETY: `provider` is a valid place for the handle, `name` is one of CNG's static algorithm names
            // and a null implementation asks for the default one.
            let opened = unsafe {
                BCryptOpenAlgorithmProvider(
                    &raw mut provider,
                    name,
                    PCWSTR::null(),
                    BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
                )
            };
            if opened.is_err() {
                return None;
            }
            let mut hash = BCRYPT_HASH_HANDLE::default();
            // SAFETY: `provider` was opened above; CNG allocates the hash object itself when no buffer is given.
            let created = unsafe { BCryptCreateHash(provider, &raw mut hash, None, None, 0) };
            if created.is_err() {
                // SAFETY: `provider` is open and nothing else uses it.
                let _ = unsafe { BCryptCloseAlgorithmProvider(provider, 0) };
                return None;
            }
            Some(Hasher { provider, hash, len })
        }

        /// Adds `piece`; false when CNG refuses it.
        pub fn update(&mut self, piece: &[u8]) -> bool {
            // SAFETY: `self.hash` is a live hash handle and `piece` is a valid slice for the call.
            unsafe { BCryptHashData(self.hash, piece, 0) }.is_ok()
        }

        /// The hash of everything added, or None when CNG can't finish it.
        pub fn finish(self) -> Option<Vec<u8>> {
            let mut out = vec![0u8; self.len];
            // SAFETY: `self.hash` is live and `out` is exactly the hash's length.
            unsafe { BCryptFinishHash(self.hash, &mut out, 0) }
                .is_ok()
                .then_some(out)
        }
    }

    impl Drop for Hasher {
        fn drop(&mut self) {
            // SAFETY: both handles were made by `new` and are given back once, here.
            unsafe {
                let _ = BCryptDestroyHash(self.hash);
                let _ = BCryptCloseAlgorithmProvider(self.provider, 0);
            }
        }
    }
}

/// The checksums `want` asks for, made in one pass over the file, in lower-case hexadecimal. None when the file
/// can't be read, isn't `most` bytes long or less (when given), changed length while it was read, `stop` was set,
/// or nothing was asked for.
pub fn digest(path: &Path, want: SumsWant, most: Option<u64>, stop: &AtomicBool) -> Option<Sums> {
    if want.is_empty() {
        return None;
    }
    let mut file = std::fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    if most.is_some_and(|most| size > most) {
        return None;
    }
    let (mut sha256, mut sha512, mut blake3) = (Sha256::new(), Sha512::new(), blake3::Hasher::new());
    // A provider that can't be opened is a file that can't be checked.
    let mut md5 = if want.md5 { Some(cng::Hasher::new(true)?) } else { None };
    let mut sha1 = if want.sha1 {
        Some(cng::Hasher::new(false)?)
    } else {
        None
    };
    let mut buffer = vec![0u8; PIECE];
    let mut total: u64 = 0;
    loop {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let read = file.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        let piece = buffer.get(..read)?;
        if want.sha256 {
            sha256.update(piece);
        }
        if want.sha512 {
            sha512.update(piece);
        }
        if want.blake3 {
            blake3.update(piece);
        }
        for cng in [md5.as_mut(), sha1.as_mut()].into_iter().flatten() {
            if !cng.update(piece) {
                return None;
            }
        }
        total = total.saturating_add(read as u64);
    }
    // A file that grew or shrank while it was read has no checksum worth comparing.
    if total != size {
        return None;
    }
    Some(Sums {
        md5: match md5 {
            Some(hasher) => Some(hex(&hasher.finish()?)),
            None => None,
        },
        sha1: match sha1 {
            Some(hasher) => Some(hex(&hasher.finish()?)),
            None => None,
        },
        sha256: want.sha256.then(|| hex(&sha256.finalize())),
        sha512: want.sha512.then(|| hex(&sha512.finalize())),
        blake3: want.blake3.then(|| blake3.finalize().to_hex().to_string()),
    })
}

/// Bytes as lower-case hexadecimal text.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// The checksum of the one kind `algo` is, for `want`'s pick.
pub(crate) fn want_of(algo: Algo) -> SumsWant {
    SumsWant {
        md5: algo == Algo::Md5,
        sha1: algo == Algo::Sha1,
        sha256: algo == Algo::Sha256,
        sha512: algo == Algo::Sha512,
        blake3: algo == Algo::Blake3,
    }
}

/// The way a sums file's name says its checksums were made: by its extension. None for what can't be checked here.
#[must_use]
pub fn algo_of(sums_file: &Path) -> Option<Algo> {
    let ext = sums_file.extension()?.to_string_lossy().to_lowercase();
    match ext.as_str() {
        "md5" | "md5sum" => Some(Algo::Md5),
        "sha1" | "sha1sum" => Some(Algo::Sha1),
        "sha256" | "sha256sum" => Some(Algo::Sha256),
        "sha512" | "sha512sum" => Some(Algo::Sha512),
        "b3sum" | "blake3" => Some(Algo::Blake3),
        _ => None,
    }
}

/// Whether Glint offers to check the files of a sums file with this name: one whose checksums it can make.
#[must_use]
pub fn is_sums_file(name: &str) -> bool {
    algo_of(Path::new(name)).is_some()
}

/// One line of a sums file: a checksum, and the file it is for (relative to the sums file's folder).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub hex: String,
    pub name: String,
}

/// The lines of a sums file made with `algo`: GNU's (`<hex> <name>`, `<hex> *<name>`) and BSD's (`SHA256 (<name>) =
/// <hex>`). Blank lines and `#` comments are skipped. `skipped` counts the lines that were neither: a checksum of the
/// wrong length or kind, or a name that isn't a file below the sums file's folder.
#[must_use]
pub fn parse(text: &str, algo: Algo) -> (Vec<Line>, usize) {
    let (mut lines, mut skipped) = (Vec::new(), 0);
    for raw in text.trim_start_matches('\u{feff}').lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let parsed = parse_gnu(line, algo).or_else(|| parse_bsd(line, algo));
        match parsed {
            Some(line) if below(&line.name) => lines.push(line),
            _ => skipped += 1,
        }
    }
    (lines, skipped)
}

fn parse_gnu(line: &str, algo: Algo) -> Option<Line> {
    // sha256sum writes a backslash first when a name needs escaping; such names aren't read.
    let (hex, rest) = line.split_once(char::is_whitespace)?;
    if hex.len() != algo.hex_len() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    // One space and then a space (text) or an asterisk (binary), or a tab.
    let name = rest
        .strip_prefix(' ')
        .or_else(|| rest.strip_prefix('\t'))
        .unwrap_or(rest);
    let name = name.strip_prefix(['*', ' ']).unwrap_or(name);
    (!name.is_empty()).then(|| Line {
        hex: hex.to_ascii_lowercase(),
        name: name.to_string(),
    })
}

fn parse_bsd(line: &str, algo: Algo) -> Option<Line> {
    let (tag, rest) = line.split_once(" (")?;
    let tag = tag.trim().replace('-', "").to_ascii_uppercase();
    let wanted = match algo {
        Algo::Md5 => "MD5",
        Algo::Sha1 => "SHA1",
        Algo::Sha256 => "SHA256",
        Algo::Sha512 => "SHA512",
        Algo::Blake3 => "BLAKE3",
    };
    if tag != wanted {
        return None;
    }
    let (name, hex) = rest.rsplit_once(") = ")?;
    if hex.len() != algo.hex_len() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) || name.is_empty() {
        return None;
    }
    Some(Line {
        hex: hex.to_ascii_lowercase(),
        name: name.to_string(),
    })
}

/// Whether `name` is a relative path that stays below the folder it is read in: no drive, no network path, no
/// `..`. A sums file is somebody else's text, and it doesn't get to make Glint read anywhere else.
fn below(name: &str) -> bool {
    let name = name.replace('/', "\\");
    if name.starts_with('\\') || name.contains(':') {
        return false;
    }
    name.split('\\').all(|part| !part.is_empty() && part != "..")
}

/// What checking a sums file's files found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// How the checksums were made.
    pub algo: Option<Algo>,
    /// The files it lists.
    pub listed: usize,
    /// Those whose checksum is the listed one.
    pub ok: usize,
    /// Those whose checksum isn't (names as the sums file gives them).
    pub mismatched: Vec<String>,
    /// Those that aren't there.
    pub missing: Vec<String>,
    /// Those that are there and couldn't be read.
    pub unreadable: Vec<String>,
    /// Lines that weren't checked: not a checksum for this kind of file, or a name outside the folder.
    pub skipped: usize,
}

impl Report {
    /// Everything it lists is there and matches (and something was listed).
    #[must_use]
    pub fn all_good(&self) -> bool {
        self.listed > 0
            && self.ok == self.listed
            && self.mismatched.is_empty()
            && self.missing.is_empty()
            && self.unreadable.is_empty()
    }
}

/// How one listed file turned out.
enum Outcome {
    Ok,
    Mismatch,
    Missing,
    Unreadable,
    /// `stop` was set.
    Stopped,
}

/// Why a checksum file couldn't be checked at all.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Glint can't check this kind of checksum file")]
    UnknownKind,
    #[error("Couldn't read the checksum file: {0}")]
    Read(io::Error),
    #[error("Stopped")]
    Stopped,
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Checks every file the sums file at `sums_file` lists, in its folder.
///
/// # Errors
///
/// When the sums file's kind is unknown or it can't be read, or when `stop` is set ([`Error::Stopped`]).
pub fn check(sums_file: &Path, stop: &AtomicBool) -> Result<Report, Error> {
    let algo = algo_of(sums_file).ok_or(Error::UnknownKind)?;
    let bytes = std::fs::read(sums_file).map_err(Error::Read)?;
    // A real sums file is a few kilobytes; one of megabytes lists a very large folder, and that is fine too.
    let text = String::from_utf8_lossy(&bytes);
    let (lines, skipped) = parse(&text, algo);
    let folder: PathBuf = sums_file.parent().map(Path::to_path_buf).unwrap_or_default();
    let want = want_of(algo);
    let outcomes: Vec<Outcome> = lines
        .par_iter()
        .map(|line| {
            let path = folder.join(line.name.replace('/', "\\"));
            if !path.exists() {
                return Outcome::Missing;
            }
            if stop.load(Ordering::Relaxed) {
                return Outcome::Stopped;
            }
            match digest(&path, want, None, stop) {
                Some(made) => match made.get(algo) {
                    Some(sum) if sum == line.hex => Outcome::Ok,
                    _ => Outcome::Mismatch,
                },
                None if stop.load(Ordering::Relaxed) => Outcome::Stopped,
                None => Outcome::Unreadable,
            }
        })
        .collect();
    if outcomes.iter().any(|outcome| matches!(outcome, Outcome::Stopped)) {
        return Err(Error::Stopped);
    }
    let mut report = Report {
        algo: Some(algo),
        listed: lines.len(),
        skipped,
        ..Report::default()
    };
    for (line, outcome) in lines.into_iter().zip(outcomes) {
        match outcome {
            Outcome::Ok => report.ok += 1,
            Outcome::Mismatch => report.mismatched.push(line.name),
            Outcome::Missing => report.missing.push(line.name),
            Outcome::Unreadable => report.unreadable.push(line.name),
            Outcome::Stopped => {}
        }
    }
    Ok(report)
}

/// [`check`] on a thread of the engine's, for a window to wait for (nothing here is slow enough to hold the UI
/// thread, and nothing here is asked to be stopped: closing the window just stops waiting).
///
/// # Errors
///
/// Any error from [`check`], or from the task that runs it.
pub async fn check_sums(sums_file: PathBuf) -> Result<Report, Error> {
    spawn_blocking(move || check(&sums_file, &AtomicBool::new(false))).await?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    /// A folder of the test's own, removed when it goes out of scope.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Scratch {
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let dir = std::env::temp_dir().join(format!("glint-checksums-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let _ = std::fs::create_dir_all(&dir);
            Scratch(dir)
        }

        fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.0.join(name);
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&path, bytes);
            path
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const SHA256_ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const BLAKE3_ABC: &str = "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85";
    const MD5_ABC: &str = "900150983cd24fb0d6963f7d28e17f72";
    const SHA1_ABC: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";
    const SHA512_ABC: &str = "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f";

    fn never() -> AtomicBool {
        AtomicBool::new(false)
    }

    #[test]
    fn one_pass_makes_the_checksums_asked_for_and_only_those() {
        let dir = Scratch::new();
        let file = dir.write("abc.txt", b"abc");
        let all = SumsWant {
            md5: true,
            sha1: true,
            sha256: true,
            sha512: true,
            blake3: true,
        };
        let made = digest(&file, all, None, &never()).expect("readable");
        assert_eq!(made.md5.as_deref(), Some(MD5_ABC), "one pass makes CNG's too");
        assert_eq!(made.sha1.as_deref(), Some(SHA1_ABC));
        assert_eq!(made.sha256.as_deref(), Some(SHA256_ABC));
        assert_eq!(made.sha512.as_deref(), Some(SHA512_ABC));
        assert_eq!(made.blake3.as_deref(), Some(BLAKE3_ABC));
        let one = digest(
            &file,
            SumsWant {
                blake3: true,
                ..SumsWant::default()
            },
            None,
            &never(),
        );
        assert_eq!(
            one,
            Some(Sums {
                blake3: Some(BLAKE3_ABC.into()),
                ..Sums::default()
            })
        );
        assert_eq!(
            digest(&file, SumsWant::default(), None, &never()),
            None,
            "nothing asked"
        );
    }

    #[test]
    fn a_file_too_big_missing_or_stopped_has_no_checksum() {
        let dir = Scratch::new();
        let file = dir.write("abc.txt", b"abc");
        let want = SumsWant {
            sha256: true,
            ..SumsWant::default()
        };
        assert!(
            digest(&file, want, Some(3), &never()).is_some(),
            "exactly the most is allowed"
        );
        assert_eq!(digest(&file, want, Some(2), &never()), None);
        assert_eq!(digest(&dir.0.join("gone.txt"), want, None, &never()), None);
        assert_eq!(digest(&file, want, None, &AtomicBool::new(true)), None);
    }

    #[test]
    fn a_file_of_several_pieces_is_hashed_the_same_as_in_one() {
        let dir = Scratch::new();
        let bytes: Vec<u8> = (0..(PIECE * 2 + 17)).map(|i| u8::try_from(i % 251).unwrap()).collect();
        let file = dir.write("big.bin", &bytes);
        let made = digest(
            &file,
            SumsWant {
                sha256: true,
                blake3: true,
                ..SumsWant::default()
            },
            None,
            &never(),
        );
        let made = made.expect("readable");
        assert_eq!(made.sha256.as_deref(), Some(hex(&Sha256::digest(&bytes)).as_str()));
        assert_eq!(made.blake3.as_deref(), Some(blake3::hash(&bytes).to_hex().as_str()));
        // CNG's, fed piece by piece, agree with CNG's fed the whole file at once.
        let both = SumsWant {
            md5: true,
            sha1: true,
            ..SumsWant::default()
        };
        let cng = digest(&file, both, None, &never()).expect("readable");
        let mut whole = cng::Hasher::new(true).expect("CNG");
        assert!(whole.update(&bytes));
        assert_eq!(cng.md5, whole.finish().map(|h| hex(&h)));
        assert_eq!(cng.sha1.as_deref().map(str::len), Some(40));
    }

    #[test]
    fn sums_files_are_told_by_their_extension() {
        let algo = |name: &str| algo_of(Path::new(name));
        assert_eq!(algo("C:\\d\\a.SHA256"), Some(Algo::Sha256));
        assert_eq!(algo("a.sha512"), Some(Algo::Sha512));
        assert_eq!(algo("a.b3sum"), Some(Algo::Blake3));
        assert_eq!(algo("a.md5"), Some(Algo::Md5));
        assert_eq!(algo("a.SHA1SUM"), Some(Algo::Sha1));
        for no in ["a.txt", "SHA256SUMS", ""] {
            assert_eq!(algo(no), None, "{no}");
            assert!(!is_sums_file(no));
        }
    }

    #[test]
    fn gnu_and_bsd_lines_are_read_and_comments_and_foreign_names_are_not() {
        let text = format!(
            "# made by hand\n\n{SHA256_ABC}  abc.txt\n{} *sub/dir/b.bin\nSHA256 (c d.txt) = {}\nSHA512 (x) = {SHA512_ABC}\n\
             {SHA256_ABC}  ..\\up.txt\n{SHA256_ABC}  C:\\win.txt\n{SHA256_ABC}  \\\\srv\\share\\f\n{SHA256_ABC}  /abs\n\
             tooshort  f\n{SHA256_ABC}\n",
            SHA256_ABC.to_uppercase(),
            "0".repeat(64),
        );
        let (lines, skipped) = parse(&text, Algo::Sha256);
        let names: Vec<&str> = lines.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["abc.txt", "sub/dir/b.bin", "c d.txt"]);
        assert_eq!(lines[1].hex, SHA256_ABC, "capitals are lowered");
        assert_eq!(
            skipped, 7,
            "another kind of sum, four names outside the folder, two broken lines"
        );
    }

    #[test]
    fn a_folder_is_checked_against_its_sums_file_and_every_kind_of_trouble_is_named() {
        let dir = Scratch::new();
        dir.write("abc.txt", b"abc");
        dir.write("sub\\inner.txt", b"abc");
        dir.write("changed.txt", b"not abc");
        dir.write("locked-ish", b"abc");
        let wrong = "1".repeat(64);
        let sums = dir.write(
            "pack.sha256",
            format!(
                "{SHA256_ABC}  abc.txt\n{SHA256_ABC}  sub/inner.txt\n{SHA256_ABC}  changed.txt\n{SHA256_ABC}  gone.txt\n{wrong}  locked-ish\n{SHA256_ABC}  ..\\x\nbad line\n"
            )
            .as_bytes(),
        );
        let report = check(&sums, &never()).expect("a sums file");
        assert_eq!(report.algo, Some(Algo::Sha256));
        assert_eq!((report.listed, report.ok, report.skipped), (5, 2, 2));
        assert_eq!(report.mismatched, ["changed.txt", "locked-ish"]);
        assert_eq!(report.missing, ["gone.txt"]);
        assert_eq!(report.unreadable, Vec::<String>::new());
        assert!(!report.all_good());
    }

    #[test]
    fn a_folder_that_all_matches_is_all_good_and_a_directory_in_a_file_name_is_unreadable() {
        let dir = Scratch::new();
        dir.write("abc.txt", b"abc");
        let _ = std::fs::create_dir_all(dir.0.join("folder"));
        let sums = dir.write("ok.sha256", format!("{SHA256_ABC}  abc.txt\n").as_bytes());
        let good = check(&sums, &never()).expect("a sums file");
        assert!(good.all_good(), "{good:?}");
        let mixed = dir.write("dir.sha256", format!("{SHA256_ABC}  folder\n").as_bytes());
        let report = check(&mixed, &never()).expect("a sums file");
        assert_eq!(report.unreadable, ["folder"]);
        let empty = dir.write("none.sha256", b"# nothing\n");
        assert!(
            !check(&empty, &never()).expect("a sums file").all_good(),
            "nothing listed is not good"
        );
    }

    #[test]
    fn blake3_sums_files_are_checked_and_what_cannot_be_checked_is_an_error() {
        let dir = Scratch::new();
        dir.write("abc.txt", b"abc");
        let b3 = dir.write("x.b3sum", format!("{BLAKE3_ABC}  abc.txt\n").as_bytes());
        assert!(check(&b3, &never()).expect("a sums file").all_good());
        let md5 = dir.write("x.md5", b"900150983cd24fb0d6963f7d28e17f72  abc.txt\n");
        assert!(check(&md5, &never()).expect("a sums file").all_good());
        let sha1 = dir.write("x.sha1", b"SHA1 (abc.txt) = a9993e364706816aba3e25717850c26c9cd0d89d\n");
        assert!(check(&sha1, &never()).expect("a sums file").all_good());
        let bad = dir.write("y.md5", b"900150983cd24fb0d6963f7d28e17f73  abc.txt\n");
        assert_eq!(check(&bad, &never()).expect("a sums file").mismatched, ["abc.txt"]);
        let txt = dir.write("x.txt", b"x");
        assert!(matches!(check(&txt, &never()), Err(Error::UnknownKind)));
        let gone = check(&dir.0.join("gone.sha256"), &never());
        assert!(matches!(gone, Err(Error::Read(_))), "{gone:?}");
        let sums = dir.write("s.sha256", format!("{SHA256_ABC}  abc.txt\n").as_bytes());
        assert!(matches!(check(&sums, &AtomicBool::new(true)), Err(Error::Stopped)));
    }
}
