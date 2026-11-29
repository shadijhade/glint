//! Which items a file gets in the menus: one predicate for each tool.
//!
//! The extension lists are the dialogs' own (each dialog checks what it's given again) and must stay in step with
//! them.

use glint_model::entries::{FileEntry, is_archived, is_closed, is_online_only, is_recycled, is_remote};

/// Pictures, by their extensions.
const PICTURES: &[&str] = &[
    "avif", "bmp", "ff", "hdr", "jpg", "jpeg", "jpe", "jfif", "jxl", "png", "ppm", "pgm", "pbm", "psd", "qoi", "svg",
    "tif", "tiff", "webp",
];
/// What FFmpeg reads as video.
const VIDEO: &[&str] = &[
    "mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "flv", "ts", "mts", "m2ts", "mpg", "mpeg", "3gp", "ogv", "vob",
    "asf", "f4v",
];
/// What FFmpeg reads as audio.
const AUDIO: &[&str] = &[
    "mp3", "m4a", "aac", "wav", "flac", "ogg", "opus", "wma", "amr", "aiff", "aif", "ape", "mka", "ac3", "dts", "caf",
];
/// Pictures Windows can set as the desktop background (`WALLPAPER_EXTS`).
const WALLPAPER: &[&str] = &["jpg", "jpeg", "png", "bmp", "gif", "tif", "tiff", "jfif", "webp", "jxr"];
/// Pictures Glint turns in place, losslessly (`ROTATE_EXTS`).
const ROTATE: &[&str] = &["jpg", "jpeg", "png", "bmp", "tif", "tiff", "jfif"];

fn has(list: &[&str], ext: &str) -> bool {
    list.contains(&ext)
}

/// On disk, where Windows' own tools can reach it: not in an archive, a remote, the Recycle Bin or a closed
/// folder.
pub fn on_disk(e: &FileEntry) -> bool {
    !is_archived(e) && !is_remote(e) && !is_recycled(e) && !is_closed(e)
}

/// A path that starts with a drive letter and a backslash.
pub fn on_a_drive(path: &str) -> bool {
    let mut chars = path.chars();
    matches!(
        (chars.next(), chars.next(), chars.next()),
        (Some(letter), Some(':'), Some('\\')) if letter.is_ascii_alphabetic()
    )
}

/// There to be read: on disk, and not a cloud placeholder.
fn readable(e: &FileEntry) -> bool {
    !is_archived(e) && !is_closed(e) && !is_recycled(e) && !is_online_only(e)
}

/// A picture, there to be read.
pub fn is_picture_file(e: &FileEntry) -> bool {
    !e.dir && has(PICTURES, e.ext()) && readable(e)
}

/// Files and folders Compress in place takes: on the PC itself.
pub fn can_compress_in_place(e: &FileEntry) -> bool {
    readable(e) && !is_remote(e) && !e.path.starts_with("\\\\")
}

/// A video FFmpeg reads, on disk.
pub fn is_video_file(e: &FileEntry) -> bool {
    !e.dir && readable(e) && has(VIDEO, e.ext())
}

/// A video or a recording FFmpeg reads, on disk.
pub fn is_media_file(e: &FileEntry) -> bool {
    is_video_file(e) || (!e.dir && readable(e) && has(AUDIO, e.ext()))
}

/// A picture Windows can set as the desktop background.
pub fn can_wallpaper(e: &FileEntry) -> bool {
    !e.dir && on_disk(e) && has(WALLPAPER, e.ext())
}

/// A picture Glint turns in place.
pub fn can_rotate(e: &FileEntry) -> bool {
    !e.dir && on_disk(e) && has(ROTATE, e.ext())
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
    fn media_is_video_or_audio_and_wallpapers_are_pictures_on_disk() {
        assert!(is_video_file(&file("C:\\x", "a.mkv", 1, 0)));
        assert!(!is_video_file(&file("C:\\x", "a.mp3", 1, 0)));
        assert!(is_media_file(&file("C:\\x", "a.mp3", 1, 0)));
        assert!(can_wallpaper(&file("C:\\x", "a.jpg", 1, 0)));
        assert!(!can_wallpaper(&file("C:\\x", "a.svg", 1, 0)));
        assert!(can_rotate(&file("C:\\x", "a.png", 1, 0)));
        assert!(!can_rotate(&file("C:\\x", "a.gif", 1, 0)));
        let mut remote = file("C:\\x", "a.jpg", 1, 0);
        remote.attrs |= attr::REMOTE;
        assert!(!can_wallpaper(&remote) && !can_rotate(&remote));
    }

    #[test]
    fn compress_in_place_wants_a_drive_folder() {
        let mut share = folder("C:\\x", "docs");
        share.path = "\\\\server\\share\\docs".into();
        assert!(!can_compress_in_place(&share));
    }
}
