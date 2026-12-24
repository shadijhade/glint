//! Tags kept in the file itself: an NTFS (or ReFS) stream of its own, `file:glint.tags`, one tag per line.
//! They go wherever the file goes on such a drive (a move, a rename, a copy by Windows' file engine),
//! and the instant search service reads them in the same pass as the names: a small stream sits in
//! the file's own MFT record, so `tag:work` searches every drive in milliseconds. Tagging leaves a
//! file's dates as they were. FAT and exFAT drives have no streams, so nothing there can be tagged.

use crate::host::async_runtime::{JoinError, spawn_blocking};
#[cfg(test)]
use crate::marks::streams::stream_of;
use crate::marks::streams::{HOLD_WAIT, read_stream};
use glint_index::client;
use glint_model::marks::NotMarked;
use glint_query::is_mark;
use std::fs;
use std::path::Path;
use std::time::Duration;

/// The stream's name, after the file's: `C:\notes.txt:glint.tags`.
const STREAM: &str = "glint.tags";
/// More is never read from a stream that says it holds tags.
const MAX_BYTES: usize = 4096;

/// Why the tags in use couldn't be listed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The index service couldn't be asked.
    #[error(transparent)]
    Index(#[from] client::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// A file's tags (none when it has no tags stream, or it can't be read).
#[must_use]
pub fn read(path: &Path) -> Vec<String> {
    read_within(path, HOLD_WAIT)
}

/// [`read()`], waiting out another program's hold on the stream for up to `patience`, as a virus scanner or an indexer
/// reading the stream just written holds it.
pub(crate) fn read_within(path: &Path, patience: Duration) -> Vec<String> {
    let Some(bytes) = read_stream(path, STREAM, MAX_BYTES, patience) else {
        return Vec::new();
    };
    // The cap may cut the last character: what is left of it is dropped and the tags before it kept.
    let text = match std::str::from_utf8(&bytes) {
        Ok(text) => text,
        Err(error) => std::str::from_utf8(&bytes[..error.valid_up_to()]).unwrap_or_default(),
    };
    parse(text)
}

fn parse(text: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in text.lines().map(str::trim).filter(|t| is_mark(t)) {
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
        match fs::remove_file(stream_of(path, STREAM)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    } else {
        fs::File::create(stream_of(path, STREAM))
            .and_then(|mut f| f.write_all(format!("{}\n", tags.join("\n")).as_bytes()))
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
    use windows::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
    let file = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(path)
        .ok()?;
    let dates = glint_win::files::dates(&file).ok()?;
    Some(move || {
        // Dates that don't go back leave the item as the write left it.
        let _ = glint_win::files::set_dates(&file, &dates);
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
) -> Result<Vec<(String, NotMarked)>, JoinError> {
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
        std::thread::sleep(Duration::from_millis(20));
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

    /// A stream longer than the cap keeps the tags before it, even when the cap cuts a character in two.
    #[test]
    fn a_stream_past_the_cap_keeps_the_tags_before_it() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("glint-tags-cap-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("long.txt");
        fs::write(&file, "x").unwrap();
        let mut text = String::new();
        while text.len() < MAX_BYTES - 2 {
            text.push_str("work\n");
        }
        // A three-byte character that starts before the cap and ends past it.
        text.push('€');
        text.push_str("later\n");
        let mut stream = fs::File::create(stream_of(&file, STREAM)).unwrap();
        stream.write_all(text.as_bytes()).unwrap();
        drop(stream);
        assert_eq!(read(&file), ["work"]);
        let _ = fs::remove_dir_all(&dir);
    }
}
