//! The NTFS streams of a file or folder, each with its name and size, and the names an open one lists.

use super::FindHandle;
use crate::text::wide_path;
use glint_num::size_u32;
use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsHandle, AsRawHandle};
use std::path::Path;
use windows::Win32::Foundation::{ERROR_HANDLE_EOF, ERROR_MORE_DATA, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FileStreamInfo, FindFirstStreamW, FindNextStreamW, FindStreamInfoStandard, GetFileInformationByHandleEx,
    WIN32_FIND_STREAM_DATA,
};
use windows::core::PCWSTR;

/// The largest stream listing read, in bytes.
const LONGEST_LISTING: usize = 256 * 1024;

/// A stream of a file or folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stream {
    /// Its name as Windows gives it, such as `:Zone.Identifier:$DATA`, or `::$DATA` for a file's own contents.
    pub name: OsString,
    /// Its size in bytes.
    pub size: u64,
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
        Ok(handle) => FindHandle(handle),
        Err(e) if e.code() == ERROR_HANDLE_EOF.to_hresult() => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut streams = Vec::new();
    loop {
        streams.push(stream(&data));
        data = WIN32_FIND_STREAM_DATA::default();
        // SAFETY: the search is open, and `data` is a local of the type the call fills.
        match unsafe { FindNextStreamW(search.0, (&raw mut data).cast()) } {
            Ok(()) => {}
            Err(error) if ends_streams(&error) => return Ok(streams),
            Err(error) => return Err(error.into()),
        }
    }
}

/// Whether `error` from `FindNextStreamW` is the end of the streams, which is the only error that is not a failure.
fn ends_streams(error: &windows::core::Error) -> bool {
    error.code() == ERROR_HANDLE_EOF.to_hresult()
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

/// Calls `each` with the name of each stream of the open file or folder `file`, as the UTF-16LE bytes Windows lists,
/// such as `:Zone.Identifier:$DATA`. One query reads the listing of nearly every file.
///
/// # Errors
///
/// When Windows can't list the streams, as for a folder with none (`ERROR_HANDLE_EOF`) or a handle opened without the
/// right to read attributes, or when the listing is longer than 256 KB.
pub fn each_stream_name(file: &impl AsHandle, mut each: impl FnMut(&[u8])) -> io::Result<()> {
    // 4 KB on the stack, as `u64`s for the 8-byte alignment `FILE_STREAM_INFO` wants.
    let mut stack = [0u64; 512];
    match stream_listing(file, &mut stack) {
        Ok(()) => {
            each_name(bytes_of(&stack), &mut each);
            return Ok(());
        }
        Err(error) if is_more_data(&error) => {}
        Err(error) => return Err(error),
    }
    let mut size = 16 * 1024;
    loop {
        let mut heap = vec![0u64; size / 8];
        match stream_listing(file, &mut heap) {
            Ok(()) => {
                each_name(bytes_of(&heap), &mut each);
                return Ok(());
            }
            Err(error) if is_more_data(&error) && size < LONGEST_LISTING => size *= 4,
            Err(error) => return Err(error),
        }
    }
}

/// Fills `buffer` with the stream listing of `file`, as `FILE_STREAM_INFO` entries.
///
/// # Errors
///
/// When Windows can't list the streams, or `ERROR_MORE_DATA` when they don't fit.
fn stream_listing(file: &impl AsHandle, buffer: &mut [u64]) -> io::Result<()> {
    let size = size_u32::<u64>().saturating_mul(u32::try_from(buffer.len()).unwrap_or(u32::MAX));
    // SAFETY: the handle is open while `file` is borrowed, which lasts through the call, and `buffer` has the `size`
    // bytes the call is told, aligned to 8 as an array of `u64`.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_handle().as_raw_handle()),
            FileStreamInfo,
            buffer.as_mut_ptr().cast(),
            size,
        )
    }?;
    Ok(())
}

/// Whether `error` says the listing didn't fit.
fn is_more_data(error: &io::Error) -> bool {
    error.raw_os_error() == i32::try_from(ERROR_MORE_DATA.0).ok()
}

/// `buffer` as its bytes.
pub(super) fn bytes_of(buffer: &[u64]) -> &[u8] {
    // SAFETY: the same memory, as long as `buffer` is borrowed: a `u64` has no padding, and a `u8` needs no alignment.
    unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), size_of_val(buffer)) }
}

/// Calls `each` with the name in each `FILE_STREAM_INFO` entry of `listing`: the next entry's offset (u32), the name's
/// length in bytes (u32), two sizes (i64 each), then the name. An entry that runs past the end ends the walk.
fn each_name(listing: &[u8], each: &mut impl FnMut(&[u8])) {
    let u32_at = |at: usize| {
        listing
            .get(at..at.checked_add(4)?)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    let mut at = 0usize;
    while let (Some(next), Some(length)) = (u32_at(at), at.checked_add(4).and_then(u32_at)) {
        let Some(name) = at
            .checked_add(24)
            .and_then(|start| listing.get(start..start.checked_add(length)?))
        else {
            break;
        };
        each(name);
        if next == 0 {
            break;
        }
        at = match at.checked_add(next) {
            Some(next_at) => next_at,
            None => break,
        };
    }
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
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

    /// A `FILE_STREAM_INFO` entry with `name`, followed by another `next` bytes on when that isn't 0.
    fn entry(name: &str, next: u32) -> Vec<u8> {
        let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut bytes = Vec::new();
        bytes.extend(next.to_le_bytes());
        bytes.extend(u32::try_from(units.len()).expect("a short name").to_le_bytes());
        bytes.extend(7i64.to_le_bytes());
        bytes.extend(8i64.to_le_bytes());
        bytes.extend(units);
        bytes
    }

    fn names(listing: &[u8]) -> Vec<String> {
        let mut names = Vec::new();
        each_name(listing, &mut |name| {
            let units: Vec<u16> = name.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
            names.push(String::from_utf16_lossy(&units));
        });
        names
    }

    #[test]
    fn each_entry_of_a_listing_gives_its_name_and_a_cut_one_ends_it() {
        let mut first = entry("::$DATA", 40);
        first.resize(40, 0);
        let listing = [first, entry(":tags:$DATA", 0)].concat();
        assert_eq!(names(&listing), ["::$DATA", ":tags:$DATA"]);
        let cut = listing.get(..listing.len() - 2).expect("a shorter listing");
        assert_eq!(names(cut), ["::$DATA"], "a name past the end");
        assert_eq!(names(&[]), Vec::<String>::new());
        let looping = entry(":a:$DATA", u32::MAX);
        assert_eq!(names(&looping), [":a:$DATA"], "an offset past the end");
    }

    /// The end of the streams is the only error from the next entry that ends the list: a real failure is returned.
    #[test]
    fn only_the_end_of_the_streams_ends_the_list() {
        assert!(ends_streams(&windows::core::Error::from_hresult(
            ERROR_HANDLE_EOF.to_hresult()
        )));
        assert!(!ends_streams(&windows::core::Error::from_hresult(
            windows::Win32::Foundation::E_FAIL
        )));
    }

    #[test]
    fn an_open_file_lists_its_streams_names() {
        let dir = std::env::temp_dir().join(format!("glint-win-stream-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a test folder");
        let path = dir.join("file.txt");
        std::fs::write(&path, b"x").expect("a file");
        let mut stream = path.clone().into_os_string();
        stream.push(":glint.test");
        std::fs::write(&stream, vec![b'y'; 10]).expect("a named stream");
        let file = std::fs::File::open(&path).expect("the file opens");
        let mut listed = Vec::new();
        let asked = each_stream_name(&file, |name| {
            let units: Vec<u16> = name.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
            listed.push(String::from_utf16_lossy(&units));
        });
        drop(file);
        let _ = std::fs::remove_dir_all(&dir);
        asked.expect("the streams are listed");
        listed.sort();
        assert_eq!(listed, ["::$DATA", ":glint.test:$DATA"]);
    }

    /// The listing of this file is about 6 KB, past the 4 KB read on the stack first: Windows answers that it didn't
    /// fit, and it is read again in the larger buffers.
    #[test]
    fn a_listing_that_doesnt_fit_the_first_buffer_is_read_whole() {
        let dir = std::env::temp_dir().join(format!("glint-win-stream-names-grow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a test folder");
        let path = dir.join("file.txt");
        std::fs::write(&path, b"x").expect("a file");
        // 40 names of 60 UTF-16 units with the ":...:$DATA" around them: 144 bytes an entry.
        let long = "a".repeat(51);
        let mut written = Vec::new();
        for n in 0..40 {
            let name = format!("{long}{n:02}");
            let mut stream = path.clone().into_os_string();
            stream.push(format!(":{name}"));
            std::fs::write(&stream, b"y").expect("a named stream");
            written.push(format!(":{name}:$DATA"));
        }
        let file = std::fs::File::open(&path).expect("the file opens");
        let mut listed = Vec::new();
        let asked = each_stream_name(&file, |name| {
            let units: Vec<u16> = name.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
            listed.push(String::from_utf16_lossy(&units));
        });
        drop(file);
        let _ = std::fs::remove_dir_all(&dir);
        asked.expect("the streams are listed");
        listed.sort();
        written.sort();
        let mut expected = written;
        expected.push("::$DATA".to_string());
        expected.sort();
        assert_eq!(listed, expected);
    }
}
