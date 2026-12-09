//! Engine actions for contextual file-on-file drops ("File Lego"): single-file checksum verification
//! against a sums sidecar file.

use crate::checksums;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use glint_model::aware::{Algo, SumsWant};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// The answer to whether a file matches its sums file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SingleCheckResult {
    /// Whether the file's checksum is the one listed.
    pub matched: bool,
    /// A sentence for the window, giving the file's name and whether it matches, with the algorithm.
    pub message: String,
}

/// Why a file couldn't be checked against a checksum file.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The path isn't a file.
    #[error("Target item is not a file")]
    NotAFile,
    /// The sums file's name doesn't say which algorithm it uses.
    #[error("Unsupported checksum file format")]
    UnknownKind,
    /// The sums file couldn't be read.
    #[error("Couldn't read checksum file: {0}")]
    ReadSums(io::Error),
    /// The sums file has no usable line.
    #[error("No valid checksum entries found in this file")]
    NoEntries,
    /// The sums file doesn't list the file.
    #[error("“{name}” is not listed in this {algo} file")]
    NotListed {
        /// The file's name.
        name: String,
        /// The sums file's algorithm.
        algo: &'static str,
    },
    /// The file couldn't be read to compute its checksum.
    #[error("Couldn't read the file to compute its checksum")]
    ReadFile,
    /// The checksum's kind.
    #[error("Couldn't compute {0}")]
    NoDigest(&'static str),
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

fn algo_label(algo: Algo) -> &'static str {
    match algo {
        Algo::Md5 => "MD5",
        Algo::Sha1 => "SHA-1",
        Algo::Sha256 => "SHA-256",
        Algo::Sha512 => "SHA-512",
        Algo::Blake3 => "BLAKE3",
    }
}

/// Checks `file` against its entry in `sums_file`.
///
/// # Errors
///
/// When `file` isn't a file, the sums file's kind is unknown or it can't be read, it has no entry for `file`, or
/// `file` can't be read.
pub(crate) fn verify_single_sync(file: &Path, sums_file: &Path) -> Result<SingleCheckResult, Error> {
    if !file.is_file() {
        return Err(Error::NotAFile);
    }
    let algo = checksums::algo_of(sums_file).ok_or(Error::UnknownKind)?;
    let bytes = std::fs::read(sums_file).map_err(Error::ReadSums)?;
    let text = String::from_utf8_lossy(&bytes);
    let (lines, _) = checksums::parse(&text, algo);
    if lines.is_empty() {
        return Err(Error::NoEntries);
    }
    let sums_dir: PathBuf = sums_file.parent().map(Path::to_path_buf).unwrap_or_default();
    // Compared with every unit, so a name with an unpaired surrogate is never the listed name with U+FFFD in its place.
    let file_name = file.file_name().map(crate::fsx::lowercase).unwrap_or_default();
    let file_lower = crate::fsx::lowercase(file.as_os_str());

    let found = lines.iter().find(|line| {
        let listed = sums_dir.join(line.name.replace('/', "\\"));
        crate::fsx::lowercase(listed.as_os_str()) == file_lower || file_name == *line.name.to_lowercase()
    });

    let Some(entry) = found else {
        return Err(Error::NotListed {
            name: file.file_name().map(|n| n.display().to_string()).unwrap_or_default(),
            algo: algo_label(algo),
        });
    };

    let stop = AtomicBool::new(false);
    let sums = checksums::digest(file, SumsWant::of(algo), None, &stop).ok_or(Error::ReadFile)?;
    let actual = sums.get(algo).ok_or_else(|| Error::NoDigest(algo_label(algo)))?;
    let name = file.file_name().map(|n| n.display().to_string()).unwrap_or_default();
    let label = algo_label(algo);
    if actual.eq_ignore_ascii_case(&entry.hex) {
        Ok(SingleCheckResult {
            matched: true,
            message: format!("{name} matches {label}"),
        })
    } else {
        Ok(SingleCheckResult {
            matched: false,
            message: format!("{name} does NOT match {label}"),
        })
    }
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
        assert!(ok.matched, "{}", ok.message);

        // Mutate payload -> mismatch
        std::fs::write(&target, b"tampered").unwrap();
        let bad = verify_single_sync(&target, &sums).unwrap();
        assert!(!bad.matched, "{}", bad.message);

        // A file the checksum file doesn't list.
        let other = dir.join("other.bin");
        std::fs::write(&other, b"other").unwrap();
        let missing = verify_single_sync(&other, &sums);
        assert!(
            matches!(&missing, Err(Error::NotListed { name, algo: "SHA-256" }) if name == "other.bin"),
            "{missing:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
