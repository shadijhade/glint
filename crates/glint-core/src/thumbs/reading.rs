//! Large pictures are read from their drive in one go before their thumbnails are made. Windows holds what was read of a
//! file in memory, where the thumbnail handler then finds it.
//!
//! Some handlers ask for a few kilobytes at a time, as Google Drive's does with a PNG, and wait for the drive each time.
//! A hard disk goes back and forth between pictures that are read at the same time, which takes longer than to read them.

use crate::recycle::root_of;
use glint_win::volumes;
use std::fs::File;
use std::io::Read as _;
use std::ops::RangeInclusive;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use windows::Win32::Storage::FileSystem::FILE_FLAG_SEQUENTIAL_SCAN;

/// The extensions of pictures whose thumbnail takes the whole file. A camera's RAW has a smaller picture in it.
const WHOLE: [&str; 9] = ["jpg", "jpeg", "jpe", "jfif", "png", "gif", "bmp", "dib", "webp"];

/// How many bytes the pictures have that are read in one go. A smaller one is there at once, and a larger file is hardly
/// a picture.
const SIZES: RangeInclusive<u64> = 4 << 20..=512 << 20;

/// How many bytes are asked for at a time.
const PIECE: usize = 1 << 20;

/// Reads the picture at `path` in one go, where its thumbnail comes sooner for it. `by_windows` says that Windows' own
/// provider makes it.
pub(super) fn in_one_go(path: &Path, by_windows: bool) {
    /// Held by the one that reads from a hard disk: this PC has few of them, and one is enough for a row of pictures.
    static HARD_DISK: Mutex<()> = Mutex::new(());
    if !takes_the_whole_file(path) || !std::fs::metadata(path).is_ok_and(|file| SIZES.contains(&file.len())) {
        return;
    }
    // A USB stick and a folder on a network can't tell.
    let seeks = root_of(path).is_some_and(|root| volumes::seeks(&root).unwrap_or(false));
    if by_windows && !seeks {
        return;
    }
    let _turn = seeks.then(|| HARD_DISK.lock().unwrap_or_else(PoisonError::into_inner));
    let mut options = File::options();
    options.read(true).custom_flags(FILE_FLAG_SEQUENTIAL_SCAN.0);
    // What can't be read here is for the handler to say.
    let Ok(mut file) = options.open(path) else {
        return;
    };
    let mut piece = vec![0; PIECE];
    while file.read(&mut piece).is_ok_and(|read| read > 0) {}
}

/// Whether the thumbnail of a picture with the name of `path` is made of all that is in it.
fn takes_the_whole_file(path: &Path) -> bool {
    let extension = path.extension().and_then(|extension| extension.to_str());
    extension.is_some_and(|extension| WHOLE.iter().any(|whole| whole.eq_ignore_ascii_case(extension)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_raw_photo_is_not_read_for_the_small_picture_in_it() {
        let is_read = |name: &str| takes_the_whole_file(Path::new(name));
        assert!(is_read(r"D:\Photos\a.JPG") && is_read("a.png") && is_read("a.webp"));
        assert!(!is_read("a.nef") && !is_read("a.tif") && !is_read("a.mp4") && !is_read("jpg"));
    }

    #[test]
    fn a_picture_that_is_gone_is_left_to_the_handler() {
        in_one_go(Path::new(r"C:\no\such\file.png"), false);
    }
}
