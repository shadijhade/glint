//! What is worth finding out about one item, by what kind of file it is.
//!
//! Pure: nothing here reads the disk or the clock.

use super::probed::Want;
use crate::entries::{FileEntry, is_archive_file, is_archived, is_closed, is_online_only, is_recycled};
use crate::file_types::{TYPE_GROUPS, type_group};

/// What one file is, for telling what is worth finding out about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum One {
    Archive,
    DiskImage,
    Program,
    Installer,
    Script,
    Shortcut,
    Pdf,
    Data,
    Picture,
    Video,
    Song,
    Document,
    Code,
    Font,
    Other,
}

/// The class of one file: the first row that matches wins (so a `.json` is Data, not Code).
fn class_of(e: &FileEntry) -> One {
    if is_archive_file(e) {
        return One::Archive;
    }
    match e.ext() {
        "iso" | "img" | "vhd" | "vhdx" => return One::DiskImage,
        "exe" | "com" | "scr" | "msc" => return One::Program,
        "msi" | "msix" | "msixbundle" | "appx" | "appxbundle" => return One::Installer,
        "bat" | "cmd" | "ps1" | "vbs" | "wsf" => return One::Script,
        "lnk" | "url" => return One::Shortcut,
        "pdf" => return One::Pdf,
        "csv" | "tsv" | "tab" | "psv" | "json" | "jsonl" | "ndjson" | "parquet" => return One::Data,
        _ => {}
    }
    let group = *type_group(e);
    if group == TYPE_GROUPS.images {
        One::Picture
    } else if group == TYPE_GROUPS.video {
        One::Video
    } else if group == TYPE_GROUPS.audio {
        One::Song
    } else if group == TYPE_GROUPS.documents {
        One::Document
    } else if group == TYPE_GROUPS.code {
        One::Code
    } else if group == TYPE_GROUPS.fonts {
        One::Font
    } else {
        One::Other
    }
}

/// A path that starts with a drive letter, a colon and a backslash (`C:\`).
fn on_a_drive(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\'
}

/// What is worth asking about `entry`: nothing for what isn't a plain file or folder on one of this PC's drives.
#[must_use]
pub fn want_for(entry: &FileEntry) -> Want {
    if is_archived(entry) || is_recycled(entry) || is_closed(entry) || is_online_only(entry) || !on_a_drive(&entry.path)
    {
        return Want::default();
    }
    if entry.dir {
        return Want {
            inside: true,
            ..Want::default()
        };
    }
    let class = class_of(entry);
    let small_enough = entry.size <= 64 * 1024 * 1024;
    Want {
        origin: true,
        locked_by: true,
        opens_with: true,
        signer: matches!(class, One::Program | One::Installer),
        media: matches!(class, One::Picture | One::Video | One::Song),
        text: small_enough && (class == One::Code || (class == One::Data && entry.ext() != "parquet")),
        pages: class == One::Pdf,
        target: entry.ext() == "lnk",
        extracted: class == One::Archive,
        twins: (1024..=256 * 1024 * 1024).contains(&entry.size),
        ..Want::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entries::attr;

    fn file(name: &str, size: u64) -> FileEntry {
        let lower = name.to_lowercase();
        let ext_at = crate::entries::ext_start(&lower, false);
        FileEntry {
            name: name.to_string(),
            path: format!("C:\\x\\{name}"),
            dir: false,
            size,
            modified: 0,
            attrs: 0,
            lower,
            ext_at,
            origin: None,
        }
    }

    fn folder(name: &str) -> FileEntry {
        FileEntry {
            dir: true,
            attrs: attr::DIRECTORY,
            ext_at: crate::entries::NO_EXT,
            ..file(name, 0)
        }
    }

    #[test]
    fn each_file_has_one_class_and_the_first_that_fits_wins() {
        for (name, class) in [
            ("a.zip", One::Archive),
            ("a.iso", One::DiskImage),
            ("a.exe", One::Program),
            ("a.msi", One::Installer),
            ("a.ps1", One::Script),
            ("a.lnk", One::Shortcut),
            ("a.pdf", One::Pdf),
            ("a.csv", One::Data),
            ("a.json", One::Data),
            ("a.png", One::Picture),
            ("a.mp4", One::Video),
            ("a.mp3", One::Song),
            ("a.docx", One::Document),
            ("a.rs", One::Code),
            ("a.ttf", One::Font),
            ("a.xyz", One::Other),
        ] {
            assert_eq!(class_of(&file(name, 10)), class, "{name}");
        }
    }

    #[test]
    fn want_for_asks_what_suits_the_kind() {
        let dir = want_for(&folder("d"));
        assert_eq!(
            dir,
            Want {
                inside: true,
                ..Want::default()
            }
        );
        assert!(want_for(&file("a.exe", 5000)).signer);
        let png = want_for(&file("a.png", 5000));
        assert!(png.media && !png.text);
        assert!(!want_for(&file("a.rs", 100 * 1024 * 1024)).text);
        assert!(want_for(&file("a.rs", 5000)).text);
        assert!(!want_for(&file("a.parquet", 5000)).text);
        assert!(!want_for(&file("a.txt", 100)).twins);
        assert!(want_for(&file("a.txt", 5000)).twins);
        assert!(want_for(&file("a.lnk", 5000)).target);
        assert!(want_for(&file("a.zip", 5000)).extracted && !want_for(&file("a.txt", 5000)).extracted);
        assert!(want_for(&file("a.pdf", 5000)).pages);
        let any = want_for(&file("a.txt", 5000));
        assert!(any.origin && any.locked_by && any.opens_with);
    }

    #[test]
    fn want_for_asks_nothing_for_what_is_not_a_plain_file_on_a_drive() {
        for bits in [attr::IN_ARCHIVE, attr::RECYCLED, attr::CLOSED, attr::OFFLINE] {
            let mut e = file("a.txt", 5000);
            e.attrs = bits;
            assert_eq!(want_for(&e), Want::default(), "attrs {bits:#x}");
        }
        let mut unc = file("a.txt", 5000);
        unc.path = "\\\\server\\share\\a.txt".to_string();
        assert_eq!(want_for(&unc), Want::default());
    }
}
