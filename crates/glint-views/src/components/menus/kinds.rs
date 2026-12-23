//! Which items a file gets in the menus: one predicate for each tool.
//!
//! The extension lists are the dialogs' own (each dialog checks what it's given again) and must stay in step with
//! them.

use glint_model::entries::{FileEntry, is_archived, is_closed, is_online_only, is_recycled};
use glint_model::paths::share_root;
use std::path::Path;

/// Pictures, by their extensions.
const PICTURES: &[&str] = &[
    "avif", "bmp", "ff", "hdr", "jpg", "jpeg", "jpe", "jfif", "jxl", "png", "ppm", "pgm", "pbm", "psd", "qoi", "svg",
    "tif", "tiff", "webp",
];
/// Pictures Windows can set as the desktop background (`WALLPAPER_EXTS`).
const WALLPAPER: &[&str] = &["jpg", "jpeg", "png", "bmp", "gif", "tif", "tiff", "jfif", "webp", "jxr"];
/// Pictures Windows reads: it finds the text in them, and puts them on the clipboard.
const READ_BY_WINDOWS: &[&str] = &["png", "jpg", "jpeg", "jpe", "bmp", "gif", "tif", "tiff", "webp"];
/// Pictures Glint turns in place, losslessly (`ROTATE_EXTS`).
const ROTATE: &[&str] = &["jpg", "jpeg", "png", "bmp", "tif", "tiff", "jfif"];

fn has(list: &[&str], ext: &str) -> bool {
    list.contains(&ext)
}

/// On disk, where Windows' own tools can reach it: not in an archive, the Recycle Bin or a closed folder.
#[must_use]
pub fn on_disk(e: &FileEntry) -> bool {
    !is_archived(e) && !is_recycled(e) && !is_closed(e)
}

/// A path that starts with a drive letter, a colon and a backslash.
pub(crate) fn on_a_drive(path: &Path) -> bool {
    matches!(
        path.as_os_str().as_encoded_bytes(),
        [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic()
    )
}

/// There to be read: on disk, and not a cloud placeholder, which would be downloaded to be.
pub(crate) fn readable(e: &FileEntry) -> bool {
    on_disk(e) && !is_online_only(e)
}

/// The server that shares it, when it is a shared folder itself (`\\nas\photos`): only that server renames, moves and
/// deletes it, or puts something beside it.
pub(crate) fn shared_by(e: &FileEntry) -> Option<&str> {
    // Asked of every item of a selection, however big: a file is never a share.
    if !e.dir {
        return None;
    }
    e.path.to_str().and_then(share_root).map(|(server, _)| server)
}

/// Its marks can be read where it is. A share has none: the folder an item is in keeps what the item itself can't.
pub(crate) fn takes_marks(e: &FileEntry) -> bool {
    readable(e) && shared_by(e).is_none()
}

/// A picture, there to be read.
pub(crate) fn is_picture_file(e: &FileEntry) -> bool {
    !e.dir && has(PICTURES, e.ext()) && readable(e)
}

/// A picture Windows reads, there to be read.
pub(crate) fn windows_reads(e: &FileEntry) -> bool {
    !e.dir && has(READ_BY_WINDOWS, e.ext()) && readable(e)
}

/// A picture Windows can set as the desktop background.
pub(crate) fn can_wallpaper(e: &FileEntry) -> bool {
    !e.dir && on_disk(e) && has(WALLPAPER, e.ext())
}

/// A picture Glint shows behind its own window (`glint_model::wallpaper::KINDS`), there to be read each time it
/// comes.
pub(crate) fn can_backdrop(e: &FileEntry) -> bool {
    !e.dir && readable(e) && glint_model::wallpaper::is_picture(&e.path)
}

/// A picture Glint turns in place.
pub(crate) fn can_rotate(e: &FileEntry) -> bool {
    !e.dir && on_disk(e) && has(ROTATE, e.ext())
}

/// Whether a file is one marks come in from, by its name alone (a menu reads nothing): XYplorer's `tag.dat` or
/// `XYplorerTag.dat`, or what Export marks… names its file (`*.glint-marks.jsonl`).
pub(crate) fn is_marks_file(name: &str) -> bool {
    let name = name.to_lowercase();
    name == "tag.dat" || name == "xyplorertag.dat" || name.ends_with(".glint-marks.jsonl")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::{file, folder};
    use glint_model::entries::attr;

    #[test]
    fn pictures_are_told_by_extension_and_where_they_are() {
        assert!(is_picture_file(&file("C:\\x", "a.PNG", 1, 0)));
        assert!(!is_picture_file(&file("C:\\x", "a.txt", 1, 0)));
        assert!(!is_picture_file(&folder("C:\\x", "pics.png")));
        let mut inside = file("C:\\x", "a.png", 1, 0);
        inside.attrs |= attr::IN_ARCHIVE;
        assert!(
            !is_picture_file(&inside),
            "what is inside an archive is not there to be read"
        );
        let mut placeholder = file("C:\\x", "a.png", 1, 0);
        placeholder.attrs |= attr::OFFLINE;
        assert!(
            !is_picture_file(&placeholder),
            "a cloud placeholder would be downloaded to be read"
        );
    }

    #[test]
    fn a_share_is_its_servers_and_takes_no_marks() {
        let share = folder(r"\\nas", "photos");
        assert_eq!(share.path, Path::new(r"\\nas\photos"));
        assert_eq!(shared_by(&share), Some("nas"));
        assert!(readable(&share) && !takes_marks(&share));
        // What is in it is like anything on a disk.
        for item in [
            folder(r"\\nas\photos", "2026"),
            file(r"\\nas\photos", "a.png", 1, 0),
            folder("C:\\x", "y"),
        ] {
            assert_eq!(shared_by(&item), None, "{}", item.name);
            assert!(takes_marks(&item), "{}", item.name);
        }
    }

    #[test]
    fn wallpapers_and_turns_are_for_pictures_on_disk() {
        assert!(can_wallpaper(&file("C:\\x", "a.jpg", 1, 0)));
        assert!(!can_wallpaper(&file("C:\\x", "a.svg", 1, 0)));
        assert!(can_rotate(&file("C:\\x", "a.png", 1, 0)));
        assert!(!can_rotate(&file("C:\\x", "a.gif", 1, 0)));
    }
}
