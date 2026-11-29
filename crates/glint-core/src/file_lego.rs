//! Engine actions for contextual file-on-file drops ("File Lego"): single-file checksum verification
//! against a sums sidecar file.

use crate::checksums;
use crate::fsx::blocking;
use glint_model::aware::{Algo, SumsWant};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SingleCheckResult {
    pub matched: bool,
    pub message: String,
}

/// Verifies `file` against its entry in `sums_file` (`.sha256`, `.sha512`, `.sha1`, `.md5`, `.b3sum`).
pub async fn verify_single_against_sums(file: String, sums_file: String) -> Result<SingleCheckResult, String> {
    blocking(move || verify_single_sync(Path::new(&file), &sums_file)).await
}

fn want_of(algo: Algo) -> SumsWant {
    SumsWant {
        md5: algo == Algo::Md5,
        sha1: algo == Algo::Sha1,
        sha256: algo == Algo::Sha256,
        sha512: algo == Algo::Sha512,
        blake3: algo == Algo::Blake3,
    }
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

pub(crate) fn verify_single_sync(file: &Path, sums_file: &str) -> Result<SingleCheckResult, String> {
    if !file.is_file() {
        return Err("Target item is not a file".into());
    }
    let algo = checksums::algo_of(sums_file).ok_or_else(|| "Unsupported checksum file format".to_string())?;
    let bytes = std::fs::read(sums_file).map_err(|e| format!("Couldn't read checksum file: {e}"))?;
    let text = String::from_utf8_lossy(&bytes);
    let (lines, _) = checksums::parse(&text, algo);
    if lines.is_empty() {
        return Err("No valid checksum entries found in this file".into());
    }
    let sums_dir: PathBuf = Path::new(sums_file).parent().map(Path::to_path_buf).unwrap_or_default();
    let file_name = file
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let file_lower = file.to_string_lossy().to_lowercase();

    let found = lines.iter().find(|line| {
        let listed = sums_dir.join(line.name.replace('/', "\\"));
        let listed_lower = listed.to_string_lossy().to_lowercase();
        listed_lower == file_lower || line.name.to_lowercase() == file_name
    });

    let Some(entry) = found else {
        return Err(format!(
            "“{}” is not listed in this {} file",
            file.file_name().map(|n| n.to_string_lossy()).unwrap_or_default(),
            algo_label(algo)
        ));
    };

    let stop = AtomicBool::new(false);
    let sums = checksums::digest(file, want_of(algo), None, &stop)
        .ok_or_else(|| "Couldn't read the file to compute its checksum".to_string())?;
    let actual = sums
        .get(algo)
        .ok_or_else(|| format!("Couldn't compute {}", algo_label(algo)))?;
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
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
    fn verifies_single_file_against_sha256_sidecar() {
        let dir = std::env::temp_dir().join(format!("glint-file-lego-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let target = dir.join("hello.bin");
        std::fs::write(&target, b"glint-lego-payload").unwrap();
        let digest = checksums::digest(&target, want_of(Algo::Sha256), None, &AtomicBool::new(false)).unwrap();
        let hex = digest.get(Algo::Sha256).unwrap();

        let sums = dir.join("SHA256SUMS.sha256");
        std::fs::write(&sums, format!("{hex}  hello.bin\n")).unwrap();

        let ok = verify_single_sync(&target, &sums.to_string_lossy()).unwrap();
        assert!(ok.matched, "{}", ok.message);

        // Mutate payload -> mismatch
        std::fs::write(&target, b"tampered").unwrap();
        let bad = verify_single_sync(&target, &sums.to_string_lossy()).unwrap();
        assert!(!bad.matched, "{}", bad.message);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
