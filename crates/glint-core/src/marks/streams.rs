//! A file's own marks: its `glint.tags`, `glint.label` and `glint.comment` streams, each plain
//! UTF-8 a script can read (`Get-Content f -Stream glint.comment`). Read with one listing of the file's streams,
//! then one open for each `glint.*` it has, so a file with none costs one open and one query; written with the
//! file's dates kept. `glint.tags` keeps 0.16's name and format.

use glint_model::marks::Marks;
use glint_model::paths::into_text;
use std::path::{Path, PathBuf};

/// Why marks couldn't be written into a file's streams.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The label is over its limit.
    #[error("A label's name can be 256 bytes at most")]
    LongLabel,
    /// The tags together are over their limit.
    #[error("These are more tags than a file can hold (4 KB)")]
    TooManyTags,
    /// The comment is over its limit.
    #[error("A comment can be 64 KB at most")]
    LongComment,
    /// The path is a drive's root, which can't be marked.
    #[error("A drive itself can't be marked")]
    Drive,
    /// The streams couldn't be read or written. Those written before the one that failed were put back as they were.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// A stream couldn't be written, and those written before it couldn't all be put back as they were: the item
    /// holds some of the new marks and some of the old.
    #[error("Some of the marks changed and some didn't: {0}")]
    Partly(std::io::Error),
}

impl From<Error> for glint_model::marks::NotMarked {
    fn from(error: Error) -> Self {
        match error {
            Error::LongLabel => Self::LongLabel,
            Error::TooManyTags => Self::TooManyTags,
            Error::LongComment => Self::LongComment,
            Error::Drive => Self::Drive,
            Error::Io(e) => Self::Streams {
                kind: e.kind(),
                message: e.to_string(),
            },
            Error::Partly(ref e) => Self::Streams {
                kind: e.kind(),
                message: error.to_string(),
            },
        }
    }
}

/// The marks in `path`'s streams; None when it has no `glint.*` stream, or they can't be read.
#[must_use]
pub fn read(path: &Path) -> Option<Marks> {
    use glint_model::marks::{COMMENT_CAP, LABEL_CAP};
    if is_root(path) {
        return None;
    }
    let found = listing(path)?;
    let tags = if found[0] { crate::tags::read(path) } else { Vec::new() };
    let label = if found[1] {
        read_stream(path, STREAM_LABEL, LABEL_CAP).and_then(|b| label_of(&b))
    } else {
        None
    };
    let comment = if found[2] {
        read_stream(path, STREAM_COMMENT, COMMENT_CAP).and_then(|b| comment_of(&b))
    } else {
        None
    };
    let marks = Marks { label, tags, comment };
    (!marks.is_empty()).then_some(marks)
}

/// Writes `marks` into `path`'s streams, each alone (an empty one's stream goes), with the file's dates kept. When a
/// stream can't be written, those written before it are put back as they were.
///
/// # Errors
///
/// `Error::LongLabel`, `TooManyTags` or `LongComment` when a mark is over its limit, `Drive` for a drive's root, an I/O
/// error when a stream can't be written, and `Partly` when the streams written before it can't all be put back.
pub fn write(path: &Path, marks: &Marks) -> Result<(), Error> {
    use glint_model::marks::{COMMENT_CAP, LABEL_CAP, TAGS_CAP};
    if marks.label.as_ref().is_some_and(|l| l.len() > LABEL_CAP) {
        return Err(Error::LongLabel);
    }
    let tags: Vec<String> = marks
        .tags
        .iter()
        .map(|t| t.replace(['\r', '\n'], " ").trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    let tags_text = if tags.is_empty() {
        None
    } else {
        Some(format!("{}\n", tags.join("\n")))
    };
    if tags_text.as_ref().is_some_and(|t| t.len() > TAGS_CAP) {
        return Err(Error::TooManyTags);
    }
    if marks.comment.as_ref().is_some_and(|c| c.len() > COMMENT_CAP) {
        return Err(Error::LongComment);
    }
    if is_root(path) {
        return Err(Error::Drive);
    }
    // What is written always reads back: a label is one line, a comment has plain line ends.
    let label_text = marks
        .label
        .as_ref()
        .map(|l| l.replace(['\r', '\n'], " ").trim().to_string())
        .filter(|l| !l.is_empty())
        .map(|l| format!("{l}\n"));
    let comment_text = marks
        .comment
        .as_ref()
        .map(|c| c.replace("\r\n", "\n").trim_end().to_string())
        .filter(|c| !c.trim().is_empty())
        .map(|c| format!("{c}\n"));

    let now = read(path).unwrap_or_default();
    let now_tags: Vec<String> = now.tags.clone();
    let mut jobs: Vec<(&str, Option<String>)> = Vec::new();
    if tags != now_tags {
        jobs.push((STREAM_TAGS, tags_text));
    }
    if label_text.as_deref().map(str::trim_end) != now.label.as_deref() {
        jobs.push((STREAM_LABEL, label_text));
    }
    if comment_text.as_deref().map(str::trim_end) != now.comment.as_deref() {
        jobs.push((STREAM_COMMENT, comment_text));
    }
    if jobs.is_empty() {
        return Ok(());
    }
    // Creating a stream of an item that isn't there would make an empty file with its name.
    if let Err(e) = std::fs::metadata(path)
        && e.kind() == std::io::ErrorKind::NotFound
    {
        return Err(e.into());
    }
    // The file's dates are taken once before the first stream is written and put back once after the last.
    let restore = crate::tags::keep_times(path);
    let result = put_all(path, jobs, put);
    if let Some(restore) = restore {
        restore();
    }
    result
}

/// The most of a stream's bytes held to put it back: far past every mark's limit, so only a stream another program
/// wrote can hold more.
const HELD_MAX: u64 = 1 << 20;

/// What a stream held before it was written.
enum Was {
    /// No such stream.
    Nothing,
    /// Its bytes.
    Bytes(Vec<u8>),
    /// More than `HELD_MAX` bytes, not held: it can't be put back.
    TooLong,
}

/// Writes each of `jobs`' streams of `path` (`None`: the stream goes) with `put_new`, one after the other. When one
/// can't be written, it and those written before it are put back as they were.
///
/// # Errors
///
/// The error of the stream that couldn't be read or written, as `Error::Io` when the streams it changed were all put
/// back and as `Error::Partly` when they weren't.
fn put_all(
    path: &Path,
    jobs: Vec<(&str, Option<String>)>,
    put_new: impl Fn(&Path, Option<&[u8]>) -> Result<(), Unwritten>,
) -> Result<(), Error> {
    let mut changed: Vec<(PathBuf, Was)> = Vec::new();
    for (stream, text) in jobs {
        let target = stream_of(path, stream);
        let error = match held(&target) {
            Err(error) => error,
            Ok(was) => match put_new(&target, text.as_deref().map(str::as_bytes)) {
                Ok(()) => {
                    changed.push((target, was));
                    continue;
                }
                Err(unwritten) => {
                    if unwritten.emptied {
                        changed.push((target, was));
                    }
                    unwritten.error
                }
            },
        };
        let mut all_back = true;
        for (target, was) in changed.iter().rev() {
            all_back &= match was {
                Was::Nothing => put(target, None).is_ok(),
                Was::Bytes(bytes) => put(target, Some(bytes)).is_ok(),
                Was::TooLong => false,
            };
        }
        return Err(if all_back {
            Error::Io(error)
        } else {
            Error::Partly(error)
        });
    }
    Ok(())
}

/// A stream that couldn't be written.
#[derive(Debug)]
struct Unwritten {
    error: std::io::Error,
    /// Whether the stream was opened before the write failed. Opening it to write empties it.
    emptied: bool,
}

/// What the stream `target` holds now, to put it back.
///
/// # Errors
///
/// When the stream is there but can't be read.
fn held(target: &Path) -> std::io::Result<Was> {
    use std::io::Read;
    let file = match std::fs::File::open(target) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Was::Nothing),
        Err(e) => return Err(e),
    };
    let mut bytes = Vec::new();
    file.take(HELD_MAX + 1).read_to_end(&mut bytes)?;
    Ok(if bytes.len() as u64 > HELD_MAX {
        Was::TooLong
    } else {
        Was::Bytes(bytes)
    })
}

/// Makes the stream `target` hold `bytes`, or removes it for `None`.
///
/// # Errors
///
/// When the stream can't be written or removed.
fn put(target: &Path, bytes: Option<&[u8]>) -> Result<(), Unwritten> {
    use std::io::Write;
    let unopened = |error| Unwritten { error, emptied: false };
    match bytes {
        None => match std::fs::remove_file(target) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(unopened(e)),
            _ => Ok(()),
        },
        Some(bytes) => std::fs::File::create(target)
            .map_err(unopened)?
            .write_all(bytes)
            .map_err(|error| Unwritten { error, emptied: true }),
    }
}

use glint_model::marks::{STREAM_COMMENT, STREAM_LABEL, STREAM_TAGS};

/// The path of one of the item's streams: `C:\notes.txt:glint.tags`. Every unit of the item's path is kept.
pub(crate) fn stream_of(path: &Path, stream: &str) -> PathBuf {
    let mut target = crate::fsx::trim_end_separators(path.as_os_str());
    target.push(format!(":{stream}"));
    target.into()
}

/// A drive's root (`C:\`, `\\server\share\`): it takes no marks. The text is enough, as an unpaired surrogate never
/// stands for a separator.
fn is_root(path: &Path) -> bool {
    let text = into_text(path);
    let p = text.trim_end_matches(['\\', '/']);
    if let Some(unc) = p.strip_prefix(r"\\") {
        return !unc.starts_with(['?', '.']) && unc.split(['\\', '/']).filter(|s| !s.is_empty()).count() <= 2;
    }
    let b = p.as_bytes();
    b.len() == 2 && b[1] == b':'
}

/// The label from a stream's bytes: its first line with anything in it.
fn label_of(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    text.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_string)
}

/// The comment from a stream's bytes (cut at the cap, so a broken last character goes).
fn comment_of(bytes: &[u8]) -> Option<String> {
    let text = match std::str::from_utf8(bytes) {
        Ok(t) => t.to_string(),
        Err(e) if e.error_len().is_none() => String::from_utf8_lossy(bytes.get(..e.valid_up_to())?).into_owned(),
        Err(_) => String::from_utf8_lossy(bytes).into_owned(),
    };
    let text = text.replace("\r\n", "\n");
    let text = text.trim_end();
    (!text.is_empty()).then(|| text.to_string())
}

/// At most `cap` bytes of one of the item's streams.
fn read_stream(path: &Path, stream: &str, cap: usize) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(stream_of(path, stream))
        .ok()?
        .take(cap as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

/// Which of [tags, label, comment] the item has a stream for: one query of its stream listing.
fn listing(path: &Path) -> Option<[bool; 3]> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    let file = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(path)
        .ok()?;
    let mut found = [false; 3];
    // Compared as the UTF-16 it is: every file has its unnamed `::$DATA`, and rows are read by the screenful. An item
    // with no streams at all fails with ERROR_HANDLE_EOF, which reads as None.
    glint_win::files::each_stream_name(&file, |raw| {
        for (i, stream) in [STREAM_TAGS, STREAM_LABEL, STREAM_COMMENT].into_iter().enumerate() {
            if names_stream(raw, stream) {
                found[i] = true;
            }
        }
    })
    .ok()?;
    Some(found)
}

/// Whether `raw` (a stream's name as `FILE_STREAM_INFO` gives it: UTF-16LE) is `:{stream}:$DATA`, in any case.
fn names_stream(raw: &[u8], stream: &str) -> bool {
    let (units, rest) = raw.as_chunks::<2>();
    let wanted = [":", stream, ":$DATA"].into_iter().flat_map(str::bytes);
    rest.is_empty()
        && units.len() == stream.len() + 7
        && units
            .iter()
            .zip(wanted)
            .all(|(unit, b)| u16::from_le_bytes(*unit) < 0x80 && unit[0].eq_ignore_ascii_case(&b))
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;
    use crate::marks::caps;
    use glint_model::marks::{COMMENT_CAP, LABEL_CAP};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Numbers the test folders. Process-wide, as tests run at once on threads of this process.
    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    /// A folder of the test's own, removed when it drops (a test that makes a file in it read-only
    /// makes it writable again).
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// A fresh folder, or None when the temp drive keeps no streams (the test then skips).
    fn scratch() -> Option<Scratch> {
        let dir = std::env::temp_dir().join(format!(
            "glint-streams-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&dir).ok()?;
        let s = Scratch(dir);
        caps::has_streams(&s.0).then_some(s)
    }

    fn make(s: &Scratch, name: &str) -> String {
        let p = s.0.join(name);
        fs::write(&p, b"contents").unwrap();
        p.to_string_lossy().into_owned()
    }

    fn all() -> Marks {
        Marks {
            label: Some("Important".into()),
            tags: vec!["Work".into(), "Red".into()],
            comment: Some("mode 4\nLACP rate fast".into()),
        }
    }

    /// The text of the stream `name` of `path`.
    ///
    /// # Errors
    ///
    /// When the stream isn't there or can't be read.
    fn stream(path: &str, name: &str) -> std::io::Result<String> {
        fs::read_to_string(format!("{path}:{name}"))
    }

    #[test]
    fn marks_of_a_name_with_an_unpaired_surrogate_go_in_its_own_streams() {
        let Some(s) = scratch() else { return };
        let (file, _) = crate::testing::surrogate_names(&s.0);
        let path = s.0.join(&file);
        write(&path, &all()).unwrap();
        assert_eq!(read(&path), Some(all()));
        // Not a file of its own named with U+FFFD, which the stream's path made before.
        assert_eq!(fs::read_dir(&s.0).unwrap().count(), 2);
    }

    #[test]
    fn three_marks_written_are_read_back_and_the_file_is_untouched() {
        let Some(s) = scratch() else { return };
        let path = make(&s, "a.txt");
        let before = fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        write(Path::new(&path), &all()).unwrap();
        assert_eq!(read(Path::new(&path)), Some(all()));
        assert_eq!(
            fs::metadata(&path).unwrap().modified().unwrap(),
            before,
            "Date modified stays"
        );
        assert_eq!(fs::read(&path).unwrap(), b"contents");
        assert_eq!(stream(&path, "glint.tags").unwrap(), "Work\nRed\n");
        assert_eq!(stream(&path, "glint.label").unwrap(), "Important\n");
        assert_eq!(stream(&path, "glint.comment").unwrap(), "mode 4\nLACP rate fast\n");
    }

    /// The stream `target` opened as another program might, letting no one else open it while it is held.
    fn hold(target: &str) -> fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new().read(true).share_mode(0).open(target).unwrap()
    }

    /// The label's stream is held by another program, so the tags are written and then the label can't be: the tags
    /// are put back, and the error means the item's marks are as they were.
    #[test]
    fn a_write_that_fails_partway_puts_back_the_streams_written_before() {
        let Some(s) = scratch() else { return };
        let path = make(&s, "a.txt");
        let before = Marks {
            label: Some("Old".into()),
            tags: vec!["Blue".into()],
            comment: None,
        };
        write(Path::new(&path), &before).unwrap();
        let held = hold(&format!("{path}:glint.label"));
        let result = write(Path::new(&path), &all());
        drop(held);
        assert!(matches!(result, Err(Error::Io(_))), "{result:?}");
        assert_eq!(read(Path::new(&path)), Some(before));
        assert_eq!(stream(&path, "glint.tags").unwrap(), "Blue\n");
    }

    /// The label's stream is opened, which empties it, and its write then fails, as on a full disk. It is put back
    /// with the tags written before it, and the error means the item's marks are as they were. When it holds more than
    /// a write holds to put back, the error says the item holds some of the new marks.
    #[test]
    fn a_stream_emptied_by_a_write_that_fails_is_put_back() {
        let Some(s) = scratch() else { return };
        let path = make(&s, "a.txt");
        let before = Marks {
            label: Some("Old".into()),
            tags: vec!["Blue".into()],
            comment: None,
        };
        write(Path::new(&path), &before).unwrap();
        let jobs = || {
            vec![
                (STREAM_TAGS, Some("Work\n".into())),
                (STREAM_LABEL, Some("New\n".into())),
            ]
        };
        let full = |target: &Path, bytes: Option<&[u8]>| {
            if !target.to_string_lossy().ends_with(STREAM_LABEL) {
                return put(target, bytes);
            }
            fs::File::create(target).unwrap();
            Err(Unwritten {
                error: std::io::ErrorKind::StorageFull.into(),
                emptied: true,
            })
        };
        let result = put_all(Path::new(&path), jobs(), full);
        assert!(matches!(result, Err(Error::Io(_))), "{result:?}");
        assert_eq!(read(Path::new(&path)), Some(before));
        let long = "Old\n".repeat(usize::try_from(HELD_MAX).unwrap() / 4 + 1);
        fs::write(format!("{path}:glint.label"), long).unwrap();
        let result = put_all(Path::new(&path), jobs(), full);
        assert!(matches!(result, Err(Error::Partly(_))), "{result:?}");
        assert_eq!(stream(&path, "glint.tags").unwrap(), "Blue\n");
    }

    /// The tags another program wrote are longer than a write holds to put back, so once they are written and the
    /// label can't be, the error says the item holds some of the new marks.
    #[test]
    fn a_write_that_fails_partway_and_cannot_put_back_says_so() {
        let Some(s) = scratch() else { return };
        let path = make(&s, "a.txt");
        let old = Marks {
            label: Some("Old".into()),
            ..Marks::default()
        };
        write(Path::new(&path), &old).unwrap();
        let long = "Blue\n".repeat(usize::try_from(HELD_MAX).unwrap() / 5 + 1);
        fs::write(format!("{path}:glint.tags"), long).unwrap();
        let held = hold(&format!("{path}:glint.label"));
        let result = write(Path::new(&path), &all());
        drop(held);
        let Err(error @ Error::Partly(_)) = result else {
            panic!("{result:?}");
        };
        let refused = glint_model::marks::NotMarked::from(error);
        assert!(
            refused
                .to_string()
                .starts_with("Some of the marks changed and some didn't: "),
            "{refused}"
        );
        assert_eq!(stream(&path, "glint.tags").unwrap(), "Work\nRed\n");
        assert_eq!(stream(&path, "glint.label").unwrap(), "Old\n");
    }

    #[test]
    fn a_file_with_no_marks_and_a_missing_path_read_as_none() {
        let Some(s) = scratch() else { return };
        let path = make(&s, "a.txt");
        assert_eq!(read(Path::new(&path)), None);
        assert_eq!(read(&s.0.join("nope.txt")), None);
    }

    #[test]
    fn marks_for_an_item_that_is_not_there_make_no_file() {
        let Some(s) = scratch() else { return };
        let path = s.0.join("gone.txt");
        let error = write(&path, &all()).unwrap_err();
        assert!(
            matches!(&error, Error::Io(e) if e.kind() == std::io::ErrorKind::NotFound),
            "{error}"
        );
        assert!(!path.exists());
    }

    #[test]
    fn writing_nothing_takes_all_three_streams_away() {
        let Some(s) = scratch() else { return };
        let path = make(&s, "a.txt");
        write(Path::new(&path), &all()).unwrap();
        write(Path::new(&path), &Marks::default()).unwrap();
        for name in ["glint.tags", "glint.label", "glint.comment"] {
            let e = fs::File::open(format!("{path}:{name}")).unwrap_err();
            assert_eq!(e.kind(), std::io::ErrorKind::NotFound, "{name}");
        }
        assert_eq!(read(Path::new(&path)), None);
    }

    #[test]
    fn only_what_differs_is_written() {
        let Some(s) = scratch() else { return };
        let path = make(&s, "a.txt");
        write(Path::new(&path), &all()).unwrap();
        let writable = fs::metadata(&path).unwrap().permissions();
        let mut read_only = writable.clone();
        read_only.set_readonly(true);
        fs::set_permissions(&path, read_only).unwrap();
        assert!(write(Path::new(&path), &all()).is_ok());
        let other = Marks {
            label: Some("Pending".into()),
            ..all()
        };
        let rewritten = write(Path::new(&path), &other);
        fs::set_permissions(&path, writable).unwrap();
        assert!(rewritten.is_err());
    }

    #[test]
    fn changing_the_label_leaves_the_comments_stream_as_it_was() {
        let Some(s) = scratch() else { return };
        let path = make(&s, "a.txt");
        write(Path::new(&path), &all()).unwrap();
        let before = fs::read(format!("{path}:glint.comment")).unwrap();
        write(
            Path::new(&path),
            &Marks {
                label: Some("Pending".into()),
                ..all()
            },
        )
        .unwrap();
        assert_eq!(fs::read(format!("{path}:glint.comment")).unwrap(), before);
        assert_eq!(read(Path::new(&path)).unwrap().label.as_deref(), Some("Pending"));
    }

    #[test]
    fn a_folder_takes_marks_too() {
        let Some(s) = scratch() else { return };
        let folder = s.0.join("sub");
        fs::create_dir_all(&folder).unwrap();
        let path = folder.to_string_lossy().into_owned();
        write(Path::new(&path), &all()).unwrap();
        assert_eq!(read(Path::new(&path)), Some(all()));
        assert_eq!(read(Path::new(&format!("{path}\\"))), Some(all()));
    }

    #[test]
    fn what_a_script_wrote_reads_tidy() {
        let Some(s) = scratch() else { return };
        let path = make(&s, "a.txt");
        fs::write(format!("{path}:glint.comment"), "one\r\ntwo").unwrap();
        fs::write(format!("{path}:glint.label"), "  Pending  \r\nmore\r\n").unwrap();
        let m = read(Path::new(&path)).unwrap();
        assert_eq!(m.comment.as_deref(), Some("one\ntwo"));
        assert_eq!(m.label.as_deref(), Some("Pending"));
    }

    #[test]
    fn tags_are_0_16s_both_ways() {
        let Some(s) = scratch() else { return };
        let path = make(&s, "a.txt");
        write(
            Path::new(&path),
            &Marks {
                tags: vec!["a".into(), "b".into()],
                ..Marks::default()
            },
        )
        .unwrap();
        assert_eq!(crate::tags::read(Path::new(&path)), ["a", "b"]);
        fs::write(format!("{path}:glint.tags"), "x\ny\n").unwrap();
        assert_eq!(read(Path::new(&path)).unwrap().tags, ["x", "y"]);
    }

    #[test]
    fn too_much_is_refused_with_words_and_nothing_is_written() {
        let Some(s) = scratch() else { return };
        let path = make(&s, "a.txt");
        let e = write(
            Path::new(&path),
            &Marks {
                comment: Some("x".repeat(COMMENT_CAP + 1)),
                ..Marks::default()
            },
        )
        .unwrap_err();
        assert_eq!(e.to_string(), "A comment can be 64 KB at most");
        assert!(fs::File::open(format!("{path}:glint.comment")).is_err());
        let e = write(
            Path::new(&path),
            &Marks {
                label: Some("x".repeat(LABEL_CAP + 1)),
                ..Marks::default()
            },
        )
        .unwrap_err();
        assert_eq!(e.to_string(), "A label's name can be 256 bytes at most");
        let e = write(
            Path::new(&path),
            &Marks {
                tags: vec!["t".repeat(5000)],
                ..Marks::default()
            },
        )
        .unwrap_err();
        assert_eq!(e.to_string(), "These are more tags than a file can hold (4 KB)");
    }

    #[test]
    fn a_long_comment_written_by_something_else_is_cut_on_a_whole_character() {
        let Some(s) = scratch() else { return };
        let path = make(&s, "a.txt");
        let mut bytes = vec![b'a'; COMMENT_CAP - 1];
        bytes.extend("\u{e9}".as_bytes()); // two bytes across the cap
        bytes.resize(70_000, b'b');
        fs::write(format!("{path}:glint.comment"), &bytes).unwrap();
        let c = read(Path::new(&path)).unwrap().comment.unwrap();
        assert!(c.len() <= COMMENT_CAP);
        assert!(c.ends_with('a') && !c.contains('\u{fffd}'));
    }

    #[test]
    fn a_stream_named_in_another_case_is_the_label() {
        let Some(s) = scratch() else { return };
        let path = make(&s, "a.txt");
        fs::write(format!("{path}:Glint.Label"), "Red\n").unwrap();
        assert_eq!(read(Path::new(&path)).unwrap().label.as_deref(), Some("Red"));
    }

    #[test]
    fn an_arabic_name_and_a_long_path_work() {
        let Some(s) = scratch() else { return };
        let arabic = make(&s, "\u{645}\u{644}\u{641}.txt");
        write(Path::new(&arabic), &all()).unwrap();
        assert_eq!(read(Path::new(&arabic)), Some(all()));
        let mut deep = s.0.clone();
        while deep.to_string_lossy().len() < 300 {
            deep.push("d".repeat(40));
        }
        if fs::create_dir_all(&deep).is_err() {
            return;
        }
        let file = deep.join("f.txt");
        if fs::write(&file, b"x").is_err() {
            return;
        }
        let path = file.to_string_lossy().into_owned();
        write(Path::new(&path), &all()).unwrap();
        assert_eq!(read(Path::new(&path)), Some(all()));
    }

    #[test]
    fn eighty_other_streams_do_not_hide_the_marks() {
        let Some(s) = scratch() else { return };
        let path = make(&s, "a.txt");
        for i in 0..80 {
            fs::write(format!("{path}:{i:0>60}"), b"x").unwrap();
        }
        write(Path::new(&path), &all()).unwrap();
        assert_eq!(read(Path::new(&path)), Some(all()));
    }

    #[test]
    fn a_drive_itself_is_not_marked() {
        assert_eq!(read(Path::new("C:\\")), None);
        assert!(write(Path::new("C:\\"), &all()).is_err());
        assert!(write(Path::new(r"\\server\share\"), &all()).is_err());
    }
}
