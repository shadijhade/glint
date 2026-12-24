//! Engine actions for contextual file-on-file drops ("File Lego"): single-file checksum verification
//! against a sums sidecar file.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::{checksums, said};
use glint_model::aware::{Algo, SumsWant};
use glint_model::english;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// The answer to whether a file matches its sums file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SingleCheckResult {
    /// Whether the file's checksum is the one listed.
    pub matched: bool,
    /// The sums file's algorithm.
    pub algo: Algo,
}

/// Why a file couldn't be checked against a checksum file.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The path isn't a file.
    #[error("{}", said(english!("Only a file has a checksum, and this item isn't one."), &[]))]
    NotAFile,
    /// The sums file's name doesn't say which algorithm it uses.
    #[error("{}", said(english!("Glint can't check this kind of checksum file."), &[]))]
    UnknownKind,
    /// The sums file couldn't be read.
    #[error("{}", said(english!("Couldn't read the checksum file: {error}"), &[("error", &.0.to_string())]))]
    ReadSums(io::Error),
    /// The sums file has no usable line.
    #[error("{}", said(english!("This checksum file has no checksum Glint can read."), &[]))]
    NoEntries,
    /// The sums file doesn't list the file.
    #[error(
        "{}",
        said(english!("“{name}” isn't listed in this {kind} file."), &[("name", &.name.display().to_string()), ("kind", .algo.name())])
    )]
    NotListed {
        /// The file's name.
        name: OsString,
        /// The sums file's algorithm.
        algo: Algo,
    },
    /// The file couldn't be read to compute its checksum.
    #[error("{}", said(english!("Couldn't read the file to compute its checksum."), &[]))]
    ReadFile,
    /// The checksum's kind.
    #[error("{}", said(english!("Couldn't compute the file's {kind} checksum."), &[("kind", .0.name())]))]
    NoDigest(Algo),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Verifies `file` against its entry in `sums_file` (`.sha256`, `.sha512`, `.sha1`, `.md5`, `.b3sum`).
///
/// # Errors
///
/// Any error from `verify_single_sync`, or from the task that runs it.
pub async fn verify_single_against_sums(file: PathBuf, sums_file: PathBuf) -> Result<SingleCheckResult, Error> {
    spawn_blocking(move || verify_single_sync(&file, &sums_file)).await?
}

/// Checks `file` against its entry in `sums_file`.
///
/// # Errors
///
/// When `file` isn't a file, the sums file's kind is unknown or it can't be read, it has no entry for `file` (one that has
/// nothing but a checksum is taken to be for `file`, unless it is named after another one that is there), or `file`
/// can't be read.
pub(crate) fn verify_single_sync(file: &Path, sums_file: &Path) -> Result<SingleCheckResult, Error> {
    if !file.is_file() {
        return Err(Error::NotAFile);
    }
    let named = checksums::algo_of(sums_file).ok_or(Error::UnknownKind)?;
    let checksums::Sheet { algo, lines, alone, .. } = checksums::read(sums_file, named).map_err(Error::ReadSums)?;
    let sums_dir: PathBuf = sums_file.parent().map(Path::to_path_buf).unwrap_or_default();
    // Compared with every unit, so a name with an unpaired surrogate is never the listed name with U+FFFD in its place.
    let file_name = file.file_name().map(crate::fsx::lowercase).unwrap_or_default();
    let file_lower = crate::fsx::lowercase(file.as_os_str());

    let place = |line: &checksums::Line| sums_dir.join(line.name.replace('/', "\\"));
    let found = lines.iter().find(|line| {
        crate::fsx::lowercase(place(line).as_os_str()) == file_lower || file_name == *line.name.to_lowercase()
    });
    let is_for_another = || lines.iter().any(|line| place(line).exists());
    let hex = match (found, alone) {
        (Some(line), _) => line.hex.clone(),
        (None, Some(hex)) if !is_for_another() => hex,
        (None, None) if lines.is_empty() => return Err(Error::NoEntries),
        (None, _) => {
            return Err(Error::NotListed {
                name: file.file_name().map(ToOwned::to_owned).unwrap_or_default(),
                algo,
            });
        }
    };

    let stop = AtomicBool::new(false);
    let sums = checksums::digest(file, SumsWant::of(algo), None, &stop).ok_or(Error::ReadFile)?;
    let actual = sums.get(algo).ok_or(Error::NoDigest(algo))?;
    Ok(SingleCheckResult {
        matched: actual.eq_ignore_ascii_case(&hex),
        algo,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_with_an_unpaired_surrogate_is_not_the_listed_name_with_a_replacement_character() {
        let dir = std::env::temp_dir().join(format!("glint-file-lego-surrogates-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let folder = dir.join(crate::testing::name_with("d", 0xDC00, "x"));
        std::fs::create_dir_all(&folder).unwrap();
        let (target, plain) = (
            folder.join(crate::testing::name_with("a", 0xD800, "b.bin")),
            folder.join("c.bin"),
        );
        std::fs::write(&target, b"payload").unwrap();
        std::fs::write(&plain, b"payload").unwrap();
        let digest = checksums::digest(&target, SumsWant::of(Algo::Sha256), None, &AtomicBool::new(false)).unwrap();
        let hex = digest.get(Algo::Sha256).unwrap();
        let sums = folder.join("SHA256SUMS.sha256");
        std::fs::write(&sums, format!("{hex}  a\u{FFFD}b.bin\n{hex}  c.bin\n")).unwrap();

        let found = verify_single_sync(&target, &sums);
        assert!(matches!(found, Err(Error::NotListed { .. })), "{found:?}");
        // In a folder named with one, a listed name is found.
        assert!(verify_single_sync(&plain, &sums).unwrap().matched);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn verifies_single_file_against_sha256_sidecar() {
        let dir = std::env::temp_dir().join(format!("glint-file-lego-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let target = dir.join("hello.bin");
        std::fs::write(&target, b"glint-lego-payload").unwrap();
        let digest = checksums::digest(&target, SumsWant::of(Algo::Sha256), None, &AtomicBool::new(false)).unwrap();
        let hex = digest.get(Algo::Sha256).unwrap();

        let sums = dir.join("SHA256SUMS.sha256");
        std::fs::write(&sums, format!("{hex}  hello.bin\n")).unwrap();

        let ok = verify_single_sync(&target, &sums).unwrap();
        assert_eq!(
            ok,
            SingleCheckResult {
                matched: true,
                algo: Algo::Sha256
            }
        );

        // Mutate payload -> mismatch
        std::fs::write(&target, b"tampered").unwrap();
        let bad = verify_single_sync(&target, &sums).unwrap();
        assert_eq!(
            bad,
            SingleCheckResult {
                matched: false,
                algo: Algo::Sha256
            }
        );

        // A file the checksum file doesn't list.
        let other = dir.join("other.bin");
        std::fs::write(&other, b"other").unwrap();
        let missing = verify_single_sync(&other, &sums);
        assert!(
            matches!(&missing, Err(Error::NotListed { name, algo: Algo::Sha256 }) if name == "other.bin"),
            "{missing:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Bug: a file wasn't "listed" in one that has nothing but its checksum, or that lists checksums of another length
    /// than its name lets one think.
    #[test]
    fn a_checksum_alone_is_for_the_file_it_is_dropped_on() {
        let dir = crate::testing::Scratch::new("lego-alone");
        let put = |name: &str, text: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, text).unwrap();
            path
        };
        let setup = put("setup.exe", "payload");
        let sums = checksums::digest(&setup, SumsWant::of(Algo::Sha512), None, &AtomicBool::new(false)).unwrap();
        let hex = sums.get(Algo::Sha512).unwrap().to_owned();
        let checked = |name: &str, text: &str| verify_single_sync(&setup, &put(name, text));
        for name in ["setup.sha512", "SHA512SUMS", "checksums.txt", "setup (1).exe.sha512"] {
            let found = checked(name, &hex).unwrap();
            assert_eq!((found.matched, found.algo), (true, Algo::Sha512), "{name}");
        }
        assert!(
            checked("checksums.txt", &format!("{hex}  setup.exe\n"))
                .unwrap()
                .matched
        );
        // This one says that it is for another file, which is there.
        put("other.exe", "other");
        let other = checked("other.exe.sha512", &hex);
        assert!(matches!(other, Err(Error::NotListed { .. })), "{other:?}");
        assert!(matches!(checked("checksums.txt", "none"), Err(Error::NoEntries)));
    }

    /// Why a file couldn't be checked against its sums file is said in the interface's language; Windows' words and
    /// the file's name go in as they are.
    #[test]
    fn why_a_file_was_not_checked_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || {
            [
                Error::NotAFile,
                Error::UnknownKind,
                Error::ReadSums(io::Error::other("Access is denied.")),
                Error::NoEntries,
                Error::NotListed {
                    name: "setup.exe".into(),
                    algo: Algo::Sha256,
                },
                Error::ReadFile,
                Error::NoDigest(Algo::Sha256),
            ]
            .map(|error| error.to_string())
        });
        for text in &said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
        assert!(said[2].contains("Access is denied."), "{}", said[2]);
        assert!(
            said[4].contains("“setup.exe”") && said[4].contains("SHA-256"),
            "{}",
            said[4]
        );
    }
}
