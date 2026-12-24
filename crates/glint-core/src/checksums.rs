//! Checksums of files: making them, and checking a folder's files against a sums file (`SHA256SUMS`, `foo.sha256`).
//!
//! Aware uses [`digest`] to compare a file with a checksum copied from a download page; the "Check files in this
//! folder" row uses [`check`] on a `.sha256`, `.sha512` or `.b3sum` file. Hashing is RustCrypto's SHA-2 and
//! BLAKE3, which the engine already builds for File X-Ray. MD5 and SHA-1, which no such
//! crate makes, are made by Windows' own CNG (`bcrypt.dll`).

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::{fsx, said, textenc};
use glint_model::aware::{Algo, Sums, SumsWant};
use glint_model::english;
pub(crate) use glint_model::hex::to_hex as hex;
use glint_win::security::cryptography;
use rayon::prelude::*;
use sha2::{Digest, Sha256, Sha512};
use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// How much of a file is read at once; `stop` is looked at between pieces.
const PIECE: usize = 1024 * 1024;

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
    let mut md5 = if want.has(Algo::Md5) {
        Some(cryptography::Hasher::new(cryptography::Algorithm::Md5).ok()?)
    } else {
        None
    };
    let mut sha1 = if want.has(Algo::Sha1) {
        Some(cryptography::Hasher::new(cryptography::Algorithm::Sha1).ok()?)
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
        if want.has(Algo::Sha256) {
            sha256.update(piece);
        }
        if want.has(Algo::Sha512) {
            sha512.update(piece);
        }
        if want.has(Algo::Blake3) {
            blake3.update(piece);
        }
        for cng in [md5.as_mut(), sha1.as_mut()].into_iter().flatten() {
            if cng.update(piece).is_err() {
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
            Some(hasher) => Some(hex(&hasher.finish().ok()?)),
            None => None,
        },
        sha1: match sha1 {
            Some(hasher) => Some(hex(&hasher.finish().ok()?)),
            None => None,
        },
        sha256: want.has(Algo::Sha256).then(|| hex(&sha256.finalize())),
        sha512: want.has(Algo::Sha512).then(|| hex(&sha512.finalize())),
        blake3: want.has(Algo::Blake3).then(|| blake3.finalize().to_hex().to_string()),
    })
}

/// How the checksums in the sums file at `path` were made. None for what can't be checked here.
pub(crate) fn algo_of(path: &Path) -> Option<Algo> {
    Algo::of_sums_file(path.file_name()?.to_str()?)
}

/// One line of a sums file: a checksum, and the file it is for (relative to the sums file's folder).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// The checksum in lowercase hex.
    pub hex: String,
    /// The file's name, relative to the sums file's folder.
    pub name: String,
}

/// What a sums file has in it.
#[derive(Debug)]
pub(crate) struct Sheet {
    /// How its checksums were made.
    pub(crate) algo: Algo,
    /// The files it lists.
    pub(crate) lines: Vec<Line>,
    /// How many of its lines weren't read, as [`parse`] counts them.
    pub(crate) skipped: usize,
    /// The checksum, where there is nothing else in it. `lines` then has the file that it is for, if the sums file's name
    /// says it.
    pub(crate) alone: Option<String>,
}

/// Reads the sums file at `path`. How its checksums were made is what its name says (`named`), or else what they are as
/// long as: "checksums.txt" may list any.
///
/// # Errors
///
/// When it can't be read.
pub(crate) fn read(path: &Path, named: Algo) -> io::Result<Sheet> {
    // Windows PowerShell writes UTF-16. One of megabytes lists a very large folder, and that is fine too.
    let text = textenc::decode(&std::fs::read(path)?, false).text;
    let only = text.trim();
    let others = [Algo::Sha256, Algo::Sha512, Algo::Sha1, Algo::Md5, Algo::Blake3];
    let fits = |algo: &Algo| is_checksum(only, *algo) || !parse(&text, *algo).0.is_empty();
    let algo = std::iter::once(named).chain(others).find(fits).unwrap_or(named);
    let (mut lines, mut skipped) = parse(&text, algo);
    let alone = is_checksum(only, algo).then(|| only.to_ascii_lowercase());
    if let Some(hex) = &alone
        && let Some(name) = named_after(path)
    {
        lines.push(Line { hex: hex.clone(), name });
        skipped = 0;
    }
    Ok(Sheet {
        algo,
        lines,
        skipped,
        alone,
    })
}

/// The file that the sums file at `path` is named after: "tool.zip" of "tool.zip.sha256", and of "setup.sha256" the one
/// file beside it that is called "setup", such as "setup.exe". None for "SHA256SUMS" and `tool_1.2_checksums.txt`.
fn named_after(path: &Path) -> Option<String> {
    let path = match path.extension() {
        Some(extension) if extension.eq_ignore_ascii_case("txt") => path.with_extension(""),
        _ => path.to_path_buf(),
    };
    Algo::of_extension(path.extension()?.to_str()?)?;
    let stem = path.file_stem()?.to_str()?;
    if glint_model::file_types::is_known_name(stem) || path.with_extension("").is_file() {
        return Some(stem.to_owned());
    }
    let is_named_so = |name: &OsString| {
        let name = Path::new(name);
        let called = name.file_stem().unwrap_or_default();
        fsx::lowercase(called) == fsx::lowercase(OsStr::new(stem)) && algo_of(name).is_none()
    };
    let there = std::fs::read_dir(path.parent()?).ok()?.flatten();
    let files = there.filter(|item| item.file_type().is_ok_and(|kind| kind.is_file()));
    let mut named_so = files.map(|file| file.file_name()).filter(is_named_so);
    let Some(first) = named_so.next() else {
        // The end of "tool-1.2" is a number, not an extension.
        let first = Path::new(stem).extension()?.as_encoded_bytes().first()?;
        return first.is_ascii_alphabetic().then(|| stem.to_owned());
    };
    // Of several nobody knows which one it is for.
    first.into_string().ok().filter(|_| named_so.next().is_none())
}

/// Whether `text` is a checksum as `algo` makes it.
fn is_checksum(text: &str, algo: Algo) -> bool {
    text.len() == algo.hex_len() && text.bytes().all(|b| b.is_ascii_hexdigit())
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
    if !is_checksum(hex, algo) {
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
    if !is_checksum(hex, algo) || name.is_empty() {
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
}

/// Why a checksum file couldn't be checked at all.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The file's name doesn't say which algorithm its sums use.
    #[error("{}", said(english!("Glint can't check this kind of checksum file."), &[]))]
    UnknownKind,
    /// The sums file couldn't be read.
    #[error("{}", said(english!("Couldn't read the checksum file: {error}"), &[("error", &.0.to_string())]))]
    Read(io::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Checks every file the sums file at `sums_file` lists, in its folder.
///
/// # Errors
///
/// When the sums file's kind is unknown or it can't be read.
pub fn check(sums_file: &Path) -> Result<Report, Error> {
    let named = algo_of(sums_file).ok_or(Error::UnknownKind)?;
    let Sheet {
        algo, lines, skipped, ..
    } = read(sums_file, named).map_err(Error::Read)?;
    let folder: PathBuf = sums_file.parent().map(Path::to_path_buf).unwrap_or_default();
    let want = SumsWant::of(algo);
    // Nothing stops a check: a window that closes meanwhile just stops waiting for it.
    let no_stop = AtomicBool::new(false);
    let outcomes: Vec<Outcome> = lines
        .par_iter()
        .map(|line| {
            let path = folder.join(line.name.replace('/', "\\"));
            if !path.exists() {
                return Outcome::Missing;
            }
            match digest(&path, want, None, &no_stop) {
                Some(made) => match made.get(algo) {
                    Some(sum) if sum == line.hex => Outcome::Ok,
                    _ => Outcome::Mismatch,
                },
                None => Outcome::Unreadable,
            }
        })
        .collect();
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
        }
    }
    Ok(report)
}

/// [`check`] on a thread of the engine's, for a window to wait for (closing the window just stops waiting).
///
/// # Errors
///
/// Any error from [`check`], or from the task that runs it.
pub async fn check_sums(sums_file: PathBuf) -> Result<Report, Error> {
    spawn_blocking(move || check(&sums_file)).await?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;

    /// Numbers the test folders. Process-wide, as tests run at once on threads of this process.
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
        let all = SumsWant::of(Algo::Md5)
            .with(Algo::Sha1)
            .with(Algo::Sha256)
            .with(Algo::Sha512)
            .with(Algo::Blake3);
        let made = digest(&file, all, None, &never()).expect("readable");
        assert_eq!(made.md5.as_deref(), Some(MD5_ABC), "one pass makes CNG's too");
        assert_eq!(made.sha1.as_deref(), Some(SHA1_ABC));
        assert_eq!(made.sha256.as_deref(), Some(SHA256_ABC));
        assert_eq!(made.sha512.as_deref(), Some(SHA512_ABC));
        assert_eq!(made.blake3.as_deref(), Some(BLAKE3_ABC));
        let one = digest(&file, SumsWant::of(Algo::Blake3), None, &never());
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
        let want = SumsWant::of(Algo::Sha256);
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
        let made = digest(&file, SumsWant::of(Algo::Sha256).with(Algo::Blake3), None, &never());
        let made = made.expect("readable");
        assert_eq!(made.sha256.as_deref(), Some(hex(&Sha256::digest(&bytes)).as_str()));
        assert_eq!(made.blake3.as_deref(), Some(blake3::hash(&bytes).to_hex().as_str()));
        // CNG's, fed piece by piece, agree with CNG's fed the whole file at once.
        let both = SumsWant::of(Algo::Md5).with(Algo::Sha1);
        let cng = digest(&file, both, None, &never()).expect("readable");
        let mut whole = cryptography::Hasher::new(cryptography::Algorithm::Md5).expect("CNG");
        assert!(whole.update(&bytes).is_ok());
        assert_eq!(cng.md5, whole.finish().ok().map(|h| hex(&h)));
        assert_eq!(cng.sha1.as_deref().map(str::len), Some(40));
    }

    /// Bug: one with nothing but the checksum, as many projects publish it, had "Nothing to check".
    #[test]
    fn a_checksum_alone_is_for_the_file_that_its_own_file_is_named_after() {
        let dir = Scratch::new();
        dir.write("abc.txt", b"abc");
        let checked = |name: &str, bytes: &[u8]| check(&dir.write(name, bytes)).expect("a sums file");
        for name in ["abc.txt.sha256", "abc.txt.sha256sum.txt"] {
            assert!(checked(name, format!("{SHA256_ABC}\n").as_bytes()).all_good(), "{name}");
        }
        // As Windows PowerShell's `>` writes it.
        let wide = format!("\u{feff}{}\r\n", MD5_ABC.to_uppercase());
        let wide: Vec<u8> = wide.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(checked("abc.txt.md5", &wide).all_good());
        assert_eq!(
            checked("abc.txt.sha1", "0".repeat(40).as_bytes()).mismatched,
            ["abc.txt"]
        );
        assert_eq!(checked("gone.zip.sha256", SHA256_ABC.as_bytes()).missing, ["gone.zip"]);
        // Bug: this one was taken to be for a file called "setup", which then was missing.
        dir.write("Setup.exe", b"abc");
        assert!(checked("setup.sha256.txt", SHA256_ABC.as_bytes()).all_good());
        dir.write("tool-1.2.zip", b"abc");
        assert!(checked("tool-1.2.sha512", SHA512_ABC.as_bytes()).all_good());
        // Bug: the end of this name was taken for an extension, and the file for a missing one.
        dir.write("App.Setup.exe", b"abc");
        assert!(checked("App.Setup.sha256", SHA256_ABC.as_bytes()).all_good());
        dir.write("gone.zip.asc", b"signed");
        for name in ["gone.zip", "Gone.Setup"] {
            let report = checked(&format!("{name}.sha256"), SHA256_ABC.as_bytes());
            assert_eq!(report.missing, [name]);
        }
        // These are named after no file, or after two.
        dir.write("setup.msi", b"abc");
        for name in ["SHA256SUMS", "tool_1.2.0_checksums.txt", "none.sha256", "setup.sha256"] {
            let nothing = checked(name, SHA256_ABC.as_bytes());
            assert_eq!((nothing.listed, nothing.skipped), (0, 1), "{name}");
        }
    }

    /// Bug: one that listed SHA-512 had "Nothing to check", as its name doesn't say it.
    #[test]
    fn checksums_are_known_by_their_length_where_the_name_does_not_say_how_they_were_made() {
        let dir = Scratch::new();
        dir.write("abc.txt", b"abc");
        for (algo, sum) in [
            (Algo::Sha256, SHA256_ABC),
            (Algo::Sha512, SHA512_ABC),
            (Algo::Sha1, SHA1_ABC),
            (Algo::Md5, MD5_ABC),
        ] {
            let report =
                check(&dir.write("checksums.txt", format!("{sum}  abc.txt\n").as_bytes())).expect("a sums file");
            assert_eq!((report.algo, report.ok, report.skipped), (Some(algo), 1, 0));
        }
        let tagged = format!("BLAKE3 (abc.txt) = {BLAKE3_ABC}\n");
        assert!(
            check(&dir.write("checksums.txt", tagged.as_bytes()))
                .expect("a sums file")
                .all_good()
        );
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
        let report = check(&sums).expect("a sums file");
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
        let good = check(&sums).expect("a sums file");
        assert!(good.all_good(), "{good:?}");
        let mixed = dir.write("dir.sha256", format!("{SHA256_ABC}  folder\n").as_bytes());
        let report = check(&mixed).expect("a sums file");
        assert_eq!(report.unreadable, ["folder"]);
        let empty = dir.write("none.sha256", b"# nothing\n");
        assert!(
            !check(&empty).expect("a sums file").all_good(),
            "nothing listed is not good"
        );
    }

    #[test]
    fn blake3_sums_files_are_checked_and_what_cannot_be_checked_is_an_error() {
        let dir = Scratch::new();
        dir.write("abc.txt", b"abc");
        let b3 = dir.write("x.b3sum", format!("{BLAKE3_ABC}  abc.txt\n").as_bytes());
        assert!(check(&b3).expect("a sums file").all_good());
        let md5 = dir.write("x.md5", b"900150983cd24fb0d6963f7d28e17f72  abc.txt\n");
        assert!(check(&md5).expect("a sums file").all_good());
        let sha1 = dir.write("x.sha1", b"SHA1 (abc.txt) = a9993e364706816aba3e25717850c26c9cd0d89d\n");
        assert!(check(&sha1).expect("a sums file").all_good());
        let bad = dir.write("y.md5", b"900150983cd24fb0d6963f7d28e17f73  abc.txt\n");
        assert_eq!(check(&bad).expect("a sums file").mismatched, ["abc.txt"]);
        let txt = dir.write("x.txt", b"x");
        assert!(matches!(check(&txt), Err(Error::UnknownKind)));
        let gone = check(&dir.0.join("gone.sha256"));
        assert!(matches!(gone, Err(Error::Read(_))), "{gone:?}");
    }

    /// Why a sums file's files couldn't be checked is said in the interface's language; Windows' words go in as
    /// Windows gives them.
    #[test]
    fn why_the_files_were_not_checked_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || {
            [Error::UnknownKind, Error::Read(io::Error::other("Access is denied."))].map(|error| error.to_string())
        });
        for text in &said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
        assert!(said[1].contains("Access is denied."), "{}", said[1]);
    }
}
