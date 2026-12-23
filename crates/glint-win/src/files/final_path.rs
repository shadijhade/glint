//! Where an open file really is, whatever links led to it.

use crate::text::from_wide;
use std::io;
use std::os::windows::io::{AsHandle, AsRawHandle};
use std::path::PathBuf;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    FILE_NAME_NORMALIZED, FILE_NAME_OPENED, GETFINALPATHNAMEBYHANDLE_FLAGS, GetFinalPathNameByHandleW, VOLUME_NAME_NT,
};

/// The path of the open file or folder `file` with every link on the way followed, and its names as they are on the
/// disk. It begins with the volume as the system calls it (`\Device\HarddiskVolume3\Pictures\beach.jpg`,
/// `\Device\Mup\server\share\list.txt`), so it is one path whatever drive letter led there, and good for comparing with
/// another one of these. It isn't one to open.
///
/// # Errors
///
/// When Windows can't tell.
pub fn final_path(file: &impl AsHandle) -> io::Result<PathBuf> {
    // The names as they are on the disk come from the folders they are in, which some servers don't let everyone read.
    path_of(file, FILE_NAME_NORMALIZED).or_else(|_| path_of(file, FILE_NAME_OPENED))
}

/// The path of `file` with its names as `names` says.
///
/// # Errors
///
/// When Windows can't tell.
fn path_of(file: &impl AsHandle, names: GETFINALPATHNAMEBYHANDLE_FLAGS) -> io::Result<PathBuf> {
    let mut path = vec![0_u16; 512];
    loop {
        // SAFETY: the handle is open while `file` is borrowed, which lasts through the call; `path` is a buffer of its
        // own, whose length the call is given with it.
        let length = unsafe {
            GetFinalPathNameByHandleW(
                HANDLE(file.as_handle().as_raw_handle()),
                &mut path,
                GETFINALPATHNAMEBYHANDLE_FLAGS(names.0 | VOLUME_NAME_NT.0),
            )
        } as usize;
        match path.get(..length) {
            Some([]) => return Err(io::Error::last_os_error()),
            Some(path) => return Ok(PathBuf::from(from_wide(path))),
            // It is longer, and this is the length it needs.
            None => path.resize(length, 0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::make_junction;
    use std::fs::{self, File, OpenOptions};
    use std::os::windows::fs::OpenOptionsExt as _;
    use std::path::Path;
    use windows::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;

    fn open(path: &Path) -> File {
        let mut options = OpenOptions::new();
        options.read(true).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0);
        options.open(path).expect("it is there")
    }

    #[test]
    fn it_is_one_path_whatever_way_led_there() {
        let dir = std::env::temp_dir().join(format!("glint-win-final-path-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Real folder")).expect("a test folder");
        let file = dir.join(r"Real folder\File.txt");
        fs::write(&file, "").expect("a file");
        make_junction(&dir.join("link"), &dir.join("Real folder")).expect("a junction");
        let place = final_path(&open(&file)).expect("its place");
        assert!(place.ends_with(r"Real folder\File.txt"), "{}", place.display());
        assert!(place.starts_with(final_path(&open(&dir)).expect("the folder's place")));
        for way in [
            r"link\File.txt",
            r"REAL FOLDER\file.TXT",
            r"link\..\Real folder\File.txt",
        ] {
            assert_eq!(final_path(&open(&dir.join(way))).expect(way), place, "{way}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_long_path_is_whole() {
        let dir = std::env::temp_dir().join(format!("glint-win-final-long-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let deep = (0..4).fold(dir.clone(), |deep, _| deep.join("n".repeat(200)));
        fs::create_dir_all(&deep).expect("a deep folder");
        let place = final_path(&open(&deep)).expect("its place");
        let long = |part: &std::ffi::OsStr| part.len() == 200;
        assert_eq!(place.iter().filter(|part| long(part)).count(), 4);
        let _ = fs::remove_dir_all(&dir);
    }
}
