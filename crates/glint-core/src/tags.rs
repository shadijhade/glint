//! Tags kept in the file itself: an NTFS (or ReFS) stream of its own, `file:glint.tags`, one tag per line.
//! They go wherever the file goes on such a drive (a move, a rename, a copy by Windows' file engine),
//! and the instant search service reads them in the same pass as the names: a small stream sits in
//! the file's own MFT record, so `tag:work` searches every drive in milliseconds. Tagging leaves a
//! file's dates as they were. FAT and exFAT drives have no streams, so nothing there can be tagged.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use shadui_index::client;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// The stream's name, after the file's: `C:\notes.txt:glint.tags`.
const STREAM: &str = "glint.tags";
/// More is never read from a stream that says it holds tags.
const MAX_BYTES: u64 = 4096;

/// Why the tags in use couldn't be listed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Index(#[from] client::Error),
    #[error(transparent)]
    Task(#[from] JoinError),
}

fn stream_of(path: &Path) -> PathBuf {
    PathBuf::from(format!(
        "{}:{STREAM}",
        path.to_string_lossy().trim_end_matches(['\\', '/'])
    ))
}

/// A file's tags (none when it has no tags stream, or it can't be read).
#[must_use]
pub fn read(path: &Path) -> Vec<String> {
    let Ok(file) = fs::File::open(stream_of(path)) else {
        return Vec::new();
    };
    let mut text = String::new();
    if file.take(MAX_BYTES).read_to_string(&mut text).is_err() {
        return Vec::new();
    }
    parse(&text)
}

fn parse(text: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in text.lines().map(str::trim).filter(|t| !t.is_empty()) {
        if !tags.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
            tags.push(tag.to_string());
        }
    }
    tags
}

/// Writes `tags` as `path`'s (none: the stream goes), with the file's dates kept as they were.
///
/// # Errors
///
/// When the stream can't be written or removed.
#[cfg(test)]
fn write(path: &Path, tags: &[String]) -> std::io::Result<()> {
    use std::io::Write;
    let times = keep_times(path);
    let result = if tags.is_empty() {
        match fs::remove_file(stream_of(path)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    } else {
        fs::File::create(stream_of(path)).and_then(|mut f| f.write_all(format!("{}\n", tags.join("\n")).as_bytes()))
    };
    if let Some(restore) = times {
        restore();
    }
    result
}

/// The file's dates now, and a way to put them back (writing a stream moves "Date modified"). The marks'
/// streams are written under it too (`marks::streams`).
pub(crate) fn keep_times(path: &Path) -> Option<impl FnOnce()> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::{FILETIME, HANDLE};
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, GetFileTime, SetFileTime};
    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
    let file = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(path)
        .ok()?;
    let (mut created, mut accessed, mut written) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: the handle is open and the three out-parameters are live locals.
    unsafe {
        GetFileTime(
            HANDLE(file.as_raw_handle()),
            Some(&raw mut created),
            Some(&raw mut accessed),
            Some(&raw mut written),
        )
    }
    .ok()?;
    Some(move || {
        // SAFETY: the handle lives in this closure; the times are copies.
        let _ = unsafe {
            SetFileTime(
                HANDLE(file.as_raw_handle()),
                Some(&raw const created),
                Some(&raw const accessed),
                Some(&raw const written),
            )
        };
    })
}

/// Each path's tags, for the rows on screen.
///
/// # Errors
///
/// When the task that reads them fails.
pub async fn tags_read(paths: Vec<String>) -> Result<Vec<Vec<String>>, JoinError> {
    Ok(crate::marks::marks_read(paths)
        .await?
        .into_iter()
        .map(|m| m.tags)
        .collect())
}

/// Adds `add` to each path's tags and takes `remove` off (any case). Returns the paths that couldn't
/// be tagged, each with why.
///
/// # Errors
///
/// When the task that sets them fails; what couldn't be tagged comes back in the list.
pub async fn tags_set(
    paths: Vec<String>,
    add: Vec<String>,
    remove: Vec<String>,
) -> Result<Vec<(String, String)>, JoinError> {
    let outcomes = crate::marks::marks_set(paths, crate::marks::Change::Tags { add, remove }).await?;
    Ok(outcomes
        .into_iter()
        .filter_map(|o| o.after.err().map(|why| (o.path, why)))
        .collect())
}

/// Every tag on the drives instant search covers, with how many items have it, most used first; Err
/// when instant search is off (or from before tags).
///
/// # Errors
///
/// When instant search is off or older than tags, or the task fails.
pub async fn tags_all() -> Result<Vec<(String, u64)>, Error> {
    Ok(spawn_blocking(client::tags).await??)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_live_in_the_file_and_leave_its_dates() {
        let dir = std::env::temp_dir().join(format!("glint-tags-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("report.pdf");
        fs::write(&file, b"%PDF").unwrap();
        let before = fs::metadata(&file).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        write(&file, &["Work".into(), "Red".into()]).unwrap();
        assert_eq!(read(&file), ["Work", "Red"]);
        assert_eq!(
            fs::metadata(&file).unwrap().modified().unwrap(),
            before,
            "Date modified stays"
        );
        // The contents are untouched, and a folder takes tags too.
        assert_eq!(fs::read(&file).unwrap(), b"%PDF");
        write(&dir, &["Projects".into()]).unwrap();
        assert_eq!(read(&dir), ["Projects"]);
        write(&file, &[]).unwrap();
        assert_eq!(read(&file), Vec::<String>::new());
        assert_eq!(parse("a\n\nA\n b \n"), ["a", "b"]);
        let _ = fs::remove_dir_all(&dir);
    }
}
