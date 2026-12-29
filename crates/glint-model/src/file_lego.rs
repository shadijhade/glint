//! Contextual file-on-file drop recipes ("File Lego").
//!
//! Determines what deterministic action makes sense when dragging one or more files onto a target
//! file row or tile (verify a checksum file, pack into an archive, open a side-by-side / pixel
//! comparison, or open the files in a program).

use crate::archives::archive_in_path;
use crate::aware::Algo;
use crate::paths::{
    base_name, into_text, is_gallery, is_network_path, is_recent, is_recycle_bin, is_shadow_path, parent_path,
    same_path, split_extension,
};
use std::ffi::OsStr;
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
    /// Open the files in a program, as File Explorer does.
    OpenIn {
        /// The files and folders dropped.
        files: Vec<PathBuf>,
        /// The program dropped onto, or a shortcut to one.
        program: PathBuf,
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
    let name = path.file_name().and_then(OsStr::to_str);
    name.is_some_and(|name| Algo::of_sums_file(name).is_some())
}

/// Whether files can be added to the archive at `path`, by its name: to a .zip or a .7z.
#[must_use]
pub fn is_packable_archive(path: &Path) -> bool {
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

/// Whether files can be dropped on `target` at all: it isn't one of `sources`, and is a file on disk.
fn takes(sources: &[PathBuf], target: &Path) -> bool {
    if sources.is_empty() || target.as_os_str().is_empty() || is_virtual_or_readonly_location(target) {
        return false;
    }
    // Comparing paths is a text rule (case and a trailing separator); the action keeps the paths themselves.
    let target = into_text(target);
    !sources.iter().any(|source| same_path(&into_text(source), &target))
}

/// What dropping `sources` on the file at `target` does when it starts `program`: that is the file itself, or what it is
/// a shortcut to.
///
/// Returns `None` for a script, whose files say nothing of what it does with them, and for a program on the network.
#[must_use]
pub fn open_in(sources: &[PathBuf], target: &Path, program: &Path) -> Option<LegoAction> {
    let starts = ext_lower(program) == "exe" && !is_network_path(&into_text(program));
    (starts && takes(sources, target) && takes(sources, program)).then(|| LegoAction::OpenIn {
        files: sources.to_vec(),
        program: target.to_path_buf(),
    })
}

/// What the program at `path`, or the shortcut to one, is called: the file's name without its extension.
#[must_use]
pub fn program_name(path: &Path) -> String {
    let path = into_text(path);
    split_extension(base_name(&path), false).0.to_owned()
}

/// Classifies dropping `sources`, which are packed into the file at `target_path` if that is an archive. It is all that
/// folders can do on a file.
#[must_use]
pub fn pack_into(sources: &[PathBuf], target_path: &Path) -> Option<LegoAction> {
    (takes(sources, target_path) && is_packable_archive(target_path)).then(|| LegoAction::PackArchive {
        files: sources.to_vec(),
        target_archive: target_path.to_path_buf(),
    })
}

/// Classifies dropping `sources` onto a non-directory item at `target_path`.
///
/// Returns `None` if `target_is_dir`, `sources` is empty, `target_path` is among `sources`, or
/// the target resides in an archive or a virtual shell location.
#[must_use]
pub fn classify_drop(sources: &[PathBuf], target_path: &Path, target_is_dir: bool) -> Option<LegoAction> {
    if target_is_dir || !takes(sources, target_path) {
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
    if let Some(packs) = pack_into(sources, target_path) {
        return Some(packs);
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
        // Bug: this one, which has no extension, was compared with what was dropped on it.
        let (setup, list) = (r"C:\dl\setup.exe", r"C:\dl\SHA256SUMS");
        for (dropped, on) in [(setup, list), (list, setup)] {
            let sum = classify_drop(&sources(&[dropped]), Path::new(on), false);
            let checked = LegoAction::VerifyChecksum {
                file: setup.into(),
                sums_file: list.into(),
            };
            assert_eq!(sum, Some(checked), "{dropped}");
        }
        // A folder of that name is packed, as folders always are.
        let folder = sources(&[r"C:\a\checksums"]);
        let on = Path::new(r"C:\a\bundle.zip");
        let packed = pack_into(&folder, on);
        assert!(matches!(packed, Some(LegoAction::PackArchive { .. })), "{packed:?}");
        assert_eq!(pack_into(&folder, Path::new(r"C:\a\notes.txt")), None);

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

    #[test]
    fn a_program_or_a_shortcut_to_one_opens_what_is_dropped_on_it() {
        let photo = sources(&[r"C:\a\photo.png", r"C:\a\folder"]);
        let on = |target: &str, program: &str| open_in(&photo, Path::new(target), Path::new(program));
        let opens = |program: &str| {
            Some(LegoAction::OpenIn {
                files: photo.clone(),
                program: program.into(),
            })
        };
        let (paint, link) = (r"C:\tools\Paint.EXE", r"C:\Users\me\Desktop\Paint.lnk");
        assert_eq!(on(paint, paint), opens(paint));
        assert_eq!(on(link, paint), opens(link), "Windows follows the shortcut");
        for other in [
            r"C:\tools\build.cmd",
            r"C:\tools\setup.msi",
            r"C:\a",
            r"\\nas\tools\paint.exe",
            "",
        ] {
            assert_eq!(on(link, other), None, "{other}");
        }
        assert_eq!(on(r"C:\a\pack.zip\paint.exe", r"C:\a\pack.zip\paint.exe"), None);
        let itself = sources(&[paint]);
        assert_eq!(open_in(&itself, Path::new(paint), Path::new(paint)), None);
        assert_eq!(open_in(&itself, Path::new(link), Path::new(paint)), None);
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
