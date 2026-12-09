//! The NTFS streams of a file or folder, each with its name and size.

use crate::text::wide_path;
use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;
use windows::Win32::Foundation::{ERROR_HANDLE_EOF, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FindClose, FindFirstStreamW, FindNextStreamW, FindStreamInfoStandard, WIN32_FIND_STREAM_DATA,
};
use windows::core::PCWSTR;

/// A stream of a file or folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stream {
    /// Its name as Windows gives it, such as `:Zone.Identifier:$DATA`, or `::$DATA` for a file's own contents.
    pub name: OsString,
    /// Its size in bytes.
    pub size: u64,
}

/// A search for streams, closed when dropped.
struct Search(HANDLE);

impl Drop for Search {
    fn drop(&mut self) {
        // SAFETY: the handle came from `FindFirstStreamW` and is closed once, here.
        let _ = unsafe { FindClose(self.0) };
    }
}

/// The streams of the file or folder at `path`, as far as Windows lists them; none for a folder that has none.
///
/// # Errors
///
/// When the streams can't be listed, as when nothing is at `path`.
pub fn streams(path: &Path) -> io::Result<Vec<Stream>> {
    let path = wide_path(path);
    let mut data = WIN32_FIND_STREAM_DATA::default();
    // SAFETY: `path` ends in a NUL and outlives the call, and `data` is the structure `FindStreamInfoStandard` fills.
    let first = unsafe {
        FindFirstStreamW(
            PCWSTR(path.as_ptr()),
            FindStreamInfoStandard,
            (&raw mut data).cast(),
            None,
        )
    };
    let search = match first {
        Ok(handle) => Search(handle),
        Err(e) if e.code() == ERROR_HANDLE_EOF.to_hresult() => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut streams = Vec::new();
    loop {
        streams.push(stream(&data));
        data = WIN32_FIND_STREAM_DATA::default();
        // SAFETY: the search is open, and `data` is a local of the type the call fills.
        if unsafe { FindNextStreamW(search.0, (&raw mut data).cast()) }.is_err() {
            return Ok(streams);
        }
    }
}

/// The stream that `data` describes.
fn stream(data: &WIN32_FIND_STREAM_DATA) -> Stream {
    let name = &data.cStreamName;
    let len = name.iter().position(|&unit| unit == 0).unwrap_or(name.len());
    Stream {
        name: OsString::from_wide(name.get(..len).unwrap_or_default()),
        size: data.StreamSize.max(0).cast_unsigned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_has_its_own_stream_and_the_ones_written_beside_it_and_an_empty_folder_has_none() {
        let folder = std::env::temp_dir().join(format!("glint-win-streams-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("the folder is made");
        let file = folder.join("a.txt");
        std::fs::write(&file, b"four").expect("the file is written");
        std::fs::write(folder.join("a.txt:extra"), b"twelve bytes").expect("a stream is written beside it");
        let found = streams(&file);
        let empty = streams(&folder);
        let missing = streams(&folder.join("no such file"));
        std::fs::remove_dir_all(&folder).expect("the folder is removed");
        let mut found = found.expect("the file's streams");
        found.sort_by(|a, b| a.name.cmp(&b.name));
        let named = |name: &str, size| Stream {
            name: name.into(),
            size,
        };
        assert_eq!(found, [named("::$DATA", 4), named(":extra:$DATA", 12)]);
        assert_eq!(empty.expect("a folder's streams"), []);
        assert!(missing.is_err());
    }

    #[test]
    fn a_file_past_max_path_has_its_streams_listed() {
        let folder = std::env::temp_dir().join(format!("glint-win-streams-long-{}", std::process::id()));
        let deep = folder.join("a".repeat(120)).join("b".repeat(120));
        std::fs::create_dir_all(&deep).expect("the folders are made");
        let file = deep.join("long.txt");
        std::fs::write(&file, b"four").expect("the file is written");
        let found = streams(&file);
        std::fs::remove_dir_all(&folder).expect("the folders are removed");
        let own = Stream {
            name: "::$DATA".into(),
            size: 4,
        };
        assert_eq!(found.expect("the file's streams"), [own]);
    }
}
