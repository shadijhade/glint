//! Contextual file-on-file drop recipes ("File Lego").
//!
//! Determines what deterministic action makes sense when dragging one or more files onto a target
//! file row or tile (verify a checksum file, pack into an archive, or open a side-by-side / pixel
//! comparison).

use crate::archives::archive_in_path;
use crate::paths::{into_text, is_gallery, is_recent, is_recycle_bin, is_shadow_path, parent_path, same_path};
use std::path::{Path, PathBuf};

/// Deterministic action proposed when dropping file(s) onto another file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LegoAction {
    /// Open the two files side by side, or as a pixel comparison for pictures.
    CompareFiles {
        /// The file dropped onto.
        left: PathBuf,
        /// The file dropped.
        right: PathBuf,
    },
    /// Check a file against a checksum file.
    VerifyChecksum {
        /// The file to check.
        file: PathBuf,
        /// The checksum file that lists its checksum.
        sums_file: PathBuf,
    },
    /// Add the files to a `.zip` or `.7z` archive.
    PackArchive {
        /// The files dropped.
        files: Vec<PathBuf>,
        /// The archive dropped onto.
        target_archive: PathBuf,
    },
}

fn ext_lower(path: &Path) -> String {
    match path.extension().and_then(|ext| ext.to_str()) {
        Some(ext) => ext.to_ascii_lowercase(),
        // A name that isn't text can't be one of the extensions known here.
        None => String::new(),
    }
}

fn is_checksum(path: &Path) -> bool {
    matches!(
        ext_lower(path).as_str(),
        "sha256" | "sha512" | "sha1" | "md5" | "b3sum" | "sha256sum" | "md5sum"
    )
}

fn is_packable_archive(path: &Path) -> bool {
    matches!(ext_lower(path).as_str(), "zip" | "7z")
}

fn is_image(path: &Path) -> bool {
    matches!(
        ext_lower(path).as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "tif" | "tiff" | "avif" | "ico" | "jxl"
    )
}

fn is_text_or_code(path: &Path) -> bool {
    matches!(
        ext_lower(path).as_str(),
        "txt"
            | "md"
            | "markdown"
            | "rs"
            | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "json"
            | "toml"
            | "yaml"
            | "yml"
            | "xml"
            | "html"
            | "css"
            | "scss"
            | "py"
            | "go"
            | "c"
            | "cpp"
            | "h"
            | "hpp"
            | "cs"
            | "java"
            | "kt"
            | "sh"
            | "ps1"
            | "sql"
            | "csv"
            | "tsv"
            | "log"
            | "ini"
            | "cfg"
            | "env"
    )
}

fn is_virtual_or_readonly_location(path: &Path) -> bool {
    // These are shell place names, read as text: they only decide whether a recipe exists.
    let text = into_text(path);
    is_recycle_bin(&text)
        || is_gallery(&text)
        || is_recent(&text)
        || is_shadow_path(&text)
        || archive_in_path(&parent_path(&text))
}

/// Classifies dropping `sources` onto a non-directory item at `target_path`.
///
/// Returns `None` if `target_is_dir`, `sources` is empty, `target_path` is among `sources`, or
/// the target resides in an archive or a virtual shell location.
#[must_use]
pub fn classify_drop(sources: &[PathBuf], target_path: &Path, target_is_dir: bool) -> Option<LegoAction> {
    if target_is_dir || sources.is_empty() || target_path.as_os_str().is_empty() {
        return None;
    }
    if is_virtual_or_readonly_location(target_path) {
        return None;
    }
    // Comparing paths is a text rule (case and a trailing separator); the action keeps the paths themselves.
    let target_text = into_text(target_path);
    if sources.iter().any(|s| same_path(&into_text(s), &target_text)) {
        return None;
    }

    // 2. Single-source pair recipes.
    if sources.len() == 1 {
        let src = sources[0].as_path();

        // 2a. Checksum verification (either direction).
        if is_checksum(target_path) && !is_checksum(src) {
            return Some(LegoAction::VerifyChecksum {
                file: src.to_path_buf(),
                sums_file: target_path.to_path_buf(),
            });
        }
        if is_checksum(src) && !is_checksum(target_path) {
            return Some(LegoAction::VerifyChecksum {
                file: target_path.to_path_buf(),
                sums_file: src.to_path_buf(),
            });
        }
    }

    // 3. Drop onto `.zip` / `.7z` archive -> pack together beside it.
    if is_packable_archive(target_path) {
        return Some(LegoAction::PackArchive {
            files: sources.to_vec(),
            target_archive: target_path.to_path_buf(),
        });
    }

    // 4. Compare two comparable files (images or text/code).
    if sources.len() == 1 {
        let src = sources[0].as_path();
        let comparable =
            (is_image(target_path) && is_image(src)) || (is_text_or_code(target_path) && is_text_or_code(src));
        if comparable {
            return Some(LegoAction::CompareFiles {
                left: target_path.to_path_buf(),
                right: src.to_path_buf(),
            });
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sources(paths: &[&str]) -> Vec<PathBuf> {
        paths.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn verifies_checksum_and_packs_archives() {
        let sum = classify_drop(
            &sources(&[r"C:\dl\setup.exe"]),
            Path::new(r"C:\dl\SHA256.sha256"),
            false,
        )
        .unwrap();
        assert!(matches!(sum, LegoAction::VerifyChecksum { .. }));

        let pack = classify_drop(
            &sources(&[r"C:\a\notes.txt", r"C:\a\photo.png"]),
            Path::new(r"C:\a\bundle.zip"),
            false,
        )
        .unwrap();
        assert!(matches!(pack, LegoAction::PackArchive { .. }));
    }

    #[test]
    fn compares_text_or_images_and_rejects_self_or_dirs() {
        let cmp_txt = classify_drop(&sources(&[r"C:\a\v2.rs"]), Path::new(r"C:\a\v1.rs"), false).unwrap();
        assert!(matches!(cmp_txt, LegoAction::CompareFiles { .. }));

        let cmp_img = classify_drop(&sources(&[r"C:\a\b.webp"]), Path::new(r"C:\a\a.png"), false).unwrap();
        assert!(matches!(cmp_img, LegoAction::CompareFiles { .. }));

        assert!(classify_drop(&sources(&[r"C:\a\a.png"]), Path::new(r"C:\A\a.png"), false).is_none());
        assert!(classify_drop(&sources(&[r"C:\a\a.png"]), Path::new(r"C:\a\folder"), true).is_none());
        assert!(classify_drop(&sources(&[r"C:\a\a.png"]), Path::new(r"C:\a\pack.zip\b.png"), false).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn a_path_that_is_not_unicode_is_kept_whole() {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        // A name Windows allows and text cannot hold: x, an unpaired surrogate, .txt
        let name = OsString::from_wide(&[0x0078, 0xD800, 0x002E, 0x0074, 0x0078, 0x0074]);
        let path = PathBuf::from(name);
        let recipe = classify_drop(std::slice::from_ref(&path), Path::new(r"C:\a\bundle.zip"), false).unwrap();
        assert_eq!(
            recipe,
            LegoAction::PackArchive {
                files: vec![path],
                target_archive: PathBuf::from(r"C:\a\bundle.zip"),
            }
        );
    }
}
