//! Export marks…: everything marked below a folder into one file, Glint's JSON Lines or an
//! `XYplorerTag.dat` that XYplorer's `tagload` merges.

use super::{Sidecars, World, find, real};
use crate::fsx::{lowercase, trim_end_separators};
use crate::host::async_runtime::{JoinError, spawn_blocking};
use glint_model::english;
use glint_model::format::{plural, plural_sentence};
use glint_model::marks::lines::{Export, Line, write_export};
use glint_model::marks::xyplorer::{self, XyItem};
use glint_model::marks::{BESIDE_NAME, Label, MAX_LABELS, Marks, label_of};
use glint_model::paths::into_text;
use rayon::iter::Either;
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The format an export is written in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    /// JSON Lines: the labels first, then a line per item, by path under the folder.
    #[default]
    Glint,
    /// An `XYplorerTag.dat`: version 5, storage 3.
    Xyplorer,
}

/// Why an export couldn't be written.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The export was stopped, before anything was written.
    #[error("{}", crate::said(english!("The export was stopped, and nothing was written."), &[]))]
    Stopped,
    /// The file's name is XYplorer's own data file.
    #[error(
        "{}",
        crate::said(english!("Glint never writes XYplorer's own tag.dat: choose another name, and load it there with tagload"), &[])
    )]
    TagDat,
    /// The file would be outside the folder to export (named here) and every folder above it. The window refuses such
    /// a file with the same words before it asks for the export.
    #[error(
        "{}",
        crate::said(english!("Keep the file in “{name}” or a folder above it: the paths in it are written from where it is"), &[("name", .0.as_str())])
    )]
    Outside(String),
    /// The marks of these items may be on lines of `.glint-marks` files that can't be read. Nothing was written, as
    /// the file would leave them out without a word.
    #[error("{}", unread_words(.items, .error))]
    Unread {
        /// The items, as text.
        items: Vec<String>,
        /// Why the first one's `.glint-marks` couldn't be read.
        error: Arc<std::io::Error>,
    },
    /// These folders couldn't be listed whole, so the marks of what is in them aren't known. Nothing was written, as
    /// the file would leave those items out without a word.
    #[error("{}", unlisted_words(.folders, .error))]
    Unlisted {
        /// The folders.
        folders: Vec<PathBuf>,
        /// Why the first one couldn't be listed.
        error: std::io::Error,
    },
    /// The file couldn't be written.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// What [`Error::Unread`] says, naming the first item by its path with how many there are and why.
fn unread_words(items: &[String], error: &std::io::Error) -> String {
    let (first, message) = (items.first().map_or("", String::as_str), error.to_string());
    if items.len() > 1 {
        plural_sentence(
            items.len(),
            "Couldn't read the marks of {n} item, among them “{path}”, so nothing was exported: {message}",
            "Couldn't read the marks of {n} items, among them “{path}”, so nothing was exported: {message}",
            &[("path", first), ("message", &message)],
        )
    } else {
        crate::said(
            english!("Couldn't read the marks of “{path}”, so nothing was exported: {message}"),
            &[("path", first), ("message", &message)],
        )
    }
}

/// What [`Error::Unlisted`] says, naming the first folder by its path with how many there are and why.
fn unlisted_words(folders: &[PathBuf], error: &std::io::Error) -> String {
    let first = folders
        .first()
        .map(|folder| folder.display().to_string())
        .unwrap_or_default();
    let message = error.to_string();
    if folders.len() > 1 {
        crate::said(
            english!("Couldn't read {what}, among them “{path}”, so nothing was exported: {message}"),
            &[
                ("what", &plural(folders.len(), "folder")),
                ("path", &first),
                ("message", &message),
            ],
        )
    } else {
        crate::said(
            english!("Couldn't read the folder “{path}”, so nothing was exported: {message}"),
            &[("path", &first), ("message", &message)],
        )
    }
}

/// The color of a label XYplorer's file gets for a label this PC's list lacks.
const XY_GRAY: u32 = 0xB5_B5B5;

/// Writes the marks of everything below `root` to `to`; how many items were written. `labels` are the PC's (core
/// has no settings, so the interface hands them in), and `stop` ends it with [`Error::Stopped`] when set, leaving
/// nothing behind.
///
/// # Errors
///
/// `Error::Stopped` when `stop` is set, `TagDat` when `to` is XYplorer's own tag.dat, `Outside` when `to` isn't in
/// `root` or a folder above it, `Unlisted` when a folder can't be listed, `Unread` when an item's marks may be in a
/// `.glint-marks` that can't be read, and an I/O error when the file can't be written. Also when the task fails.
pub async fn marks_export_with(
    root: PathBuf,
    to: PathBuf,
    format: Format,
    labels: Vec<Label>,
    stop: Arc<AtomicBool>,
) -> Result<u64, Error> {
    spawn_blocking(move || real(|w| export_in(&root, &to, format, &labels, &stop, w))).await?
}

/// What `path` is below `folder`, as a marks file writes it (`Sub\Photos`; empty for `folder` itself), compared in
/// any case; None when `path` isn't `folder` or below it. Reads nothing.
#[must_use]
pub fn rest_under(folder: &str, path: &str) -> Option<String> {
    rest_below(Path::new(folder), Path::new(path))
}

/// `rest_under` for paths, with names that differ only in an unpaired surrogate kept apart. The rest is text, as a
/// marks file holds it.
fn rest_below(folder: &Path, path: &Path) -> Option<String> {
    let mut rest = path.components();
    for part in folder.components() {
        let next = rest.next()?;
        if lowercase(next.as_os_str()) != lowercase(part.as_os_str()) {
            return None;
        }
    }
    Some(rest.map(|c| into_text(c.as_os_str())).collect::<Vec<_>>().join("\\"))
}

/// `rest` written from a folder `lead` above the one exported.
fn with_lead(lead: &str, rest: &str) -> String {
    if lead.is_empty() {
        rest.to_string()
    } else {
        format!("{lead}\\{rest}")
    }
}

/// Whether a directory entry is a link or a junction: never walked into.
fn is_link(md: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const REPARSE_POINT: u32 = 0x400;
    md.file_attributes() & REPARSE_POINT != 0 || md.is_symlink()
}

/// Every item below `root`, files and folders, without following a link; a `.glint-marks` is no item.
///
/// # Errors
///
/// `Error::Stopped` when `stop` is set, and `Error::Unlisted` when a folder can't be listed whole.
fn walk(root: &Path, stop: &AtomicBool) -> Result<Vec<PathBuf>, Error> {
    let (mut items, mut todo) = (Vec::new(), vec![root.to_path_buf()]);
    let mut unlisted: Vec<(PathBuf, std::io::Error)> = Vec::new();
    while let Some(dir) = todo.pop() {
        if stop.load(Ordering::Relaxed) {
            return Err(Error::Stopped);
        }
        // A listing that fails partway would leave items out too, so a folder is read whole or named.
        let entries = match std::fs::read_dir(&dir).and_then(Iterator::collect::<Result<Vec<_>, _>>) {
            Ok(entries) => entries,
            Err(error) => {
                unlisted.push((dir, error));
                continue;
            }
        };
        for entry in entries {
            if entry.file_name().eq_ignore_ascii_case(BESIDE_NAME) {
                continue;
            }
            let path = entry.path();
            if entry.metadata().is_ok_and(|md| md.is_dir() && !is_link(&md)) {
                todo.push(path.clone());
            }
            items.push(path);
        }
    }
    let mut unlisted = unlisted.into_iter();
    if let Some((first, error)) = unlisted.next() {
        let folders = std::iter::once(first).chain(unlisted.map(|(dir, _)| dir)).collect();
        return Err(Error::Unlisted { folders, error });
    }
    Ok(items)
}

/// The export file's bytes for the marked items `found` (paths from the folder the file is in), in `format`.
fn encode(format: Format, found: Vec<(String, Marks)>, labels: &[Label]) -> Vec<u8> {
    match format {
        Format::Glint => {
            let lines = found
                .into_iter()
                .map(|(name, marks)| Line {
                    name,
                    marks,
                    ..Line::default()
                })
                .collect();
            write_export(&Export {
                labels: labels.to_vec(),
                lines,
            })
            .into_bytes()
        }
        Format::Xyplorer => {
            // A label the list lacks is added at its end, gray, up to MAX_LABELS (32): what Glint's own readers
            // take of a label list. A label past that is written without one.
            let mut list = labels.to_vec();
            let items: Vec<XyItem> = found
                .into_iter()
                .map(|(path, marks)| {
                    let label = marks.label.as_deref().map_or(0, |name| match label_of(&list, name) {
                        Some((i, _)) => i + 1,
                        None if list.len() < MAX_LABELS && !name.trim().is_empty() => {
                            list.push(Label {
                                name: name.trim().to_string(),
                                color: XY_GRAY,
                                was: Vec::new(),
                            });
                            list.len()
                        }
                        None => 0,
                    });
                    XyItem {
                        path,
                        label: u32::try_from(label).unwrap_or(0),
                        tags: marks.tags,
                        extras: Vec::new(),
                        comment: marks.comment.unwrap_or_default(),
                    }
                })
                .collect();
            xyplorer::write(&items, &list)
        }
    }
}

/// The work of `marks_export_with`.
///
/// # Errors
///
/// The same as `marks_export_with`'s, but for the task.
fn export_in(
    root: &Path,
    to: &Path,
    format: Format,
    labels: &[Label],
    stop: &AtomicBool,
    w: &World<'_>,
) -> Result<u64, Error> {
    if to.file_name().is_some_and(|name| name.eq_ignore_ascii_case("tag.dat")) {
        return Err(Error::TagDat);
    }
    // A drive's root keeps its separator: `C:` alone is the drive's current folder.
    let mut root = trim_end_separators(root.as_os_str());
    if root.as_encoded_bytes().ends_with(b":") {
        root.push("\\");
    }
    let root = PathBuf::from(root);
    // The paths are written from the folder the file is in (as XYplorer's storage 3 is, and as Import marks… reads
    // them back): the file goes in the folder exported, or in one above it.
    let lead = to
        .parent()
        .filter(|base| !base.as_os_str().is_empty())
        .and_then(|base| rest_below(base, &root));
    let Some(lead) = lead else {
        let name = root
            .file_name()
            .map_or_else(|| root.display().to_string(), |n| n.display().to_string());
        return Err(Error::Outside(name));
    };
    let stopped = || stop.load(Ordering::Relaxed);
    if stopped() {
        return Err(Error::Stopped);
    }
    let items = walk(&root, stop)?;

    // The marks of each item, from the first home that has any; a folder's sidecar is read once. An item whose marks
    // may be on a line of a sidecar that can't be read is kept apart, with why.
    let sidecars = Sidecars::default();
    let (mut found, unread): (Vec<_>, Vec<_>) = items
        .par_iter()
        .filter_map(|p| {
            if stopped() {
                return None;
            }
            // A marks file holds text.
            let rel = p
                .strip_prefix(&root)
                .ok()?
                .components()
                .map(|c| into_text(c.as_os_str()))
                .collect::<Vec<_>>();
            // Marks take a path as text.
            let path = into_text(p);
            let got = find(&path, w, &sidecars);
            if let Some(error) = got.unread {
                return Some(Either::Right((path, error)));
            }
            (!got.marks.is_empty()).then(|| Either::Left((with_lead(&lead, &rel.join("\\")), got.marks)))
        })
        .partition_map(|read| read);
    if stopped() {
        return Err(Error::Stopped);
    }
    if let Some((_, error)) = unread.first() {
        let error = Arc::clone(error);
        let items = unread.into_iter().map(|(path, _)| path).collect();
        return Err(Error::Unread { items, error });
    }

    // What waits in the ledger for an item that isn't there. The lines below the folder are copied out before each
    // item is looked for, so a slow drive doesn't hold up everything else that reads the ledger meanwhile.
    if !w.ledger_empty() {
        let below: Vec<(String, String, Marks)> = w
            .ledger()
            .lines()
            .filter(|line| !line.marks.is_empty())
            .filter_map(|line| {
                let path = line.name.replace('/', "\\");
                let rest = rest_below(&root, Path::new(&path)).filter(|rest| !rest.is_empty())?;
                Some((path, rest, line.marks.clone()))
            })
            .collect();
        for (path, rest, marks) in below {
            if std::fs::symlink_metadata(&path).is_err() {
                found.push((with_lead(&lead, &rest), glint_model::marks::tidy(&marks)));
            }
        }
    }
    if found.is_empty() {
        return Ok(0);
    }
    found.sort_by_cached_key(|(rel, _)| (rel.to_lowercase(), rel.clone()));
    let count = found.len() as u64;

    let bytes = encode(format, found, labels);
    if stopped() {
        return Err(Error::Stopped);
    }
    // Whole or not at all: to a temporary file beside `to` that then takes its name.
    crate::replace_contents(to, &bytes)?;
    Ok(count)
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;
    use crate::marks::ledger::Ledger;
    use crate::marks::{caps, streams, work};
    use crate::testing::name_with;
    use glint_model::marks::lines::read_export;
    use glint_model::marks::{Change, Why, default_labels};
    use std::sync::Mutex;
    use std::sync::atomic::AtomicUsize;

    fn folder() -> PathBuf {
        // Process-wide, as tests run at once on threads of this process.
        static N: AtomicUsize = AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!(
            "glint-export-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn none(_: &Path) -> bool {
        false
    }

    fn ledger_in(dir: &Path) -> Mutex<Ledger> {
        Mutex::new(Ledger::open(Some(dir.join("ledger.jsonl"))))
    }

    fn world(ledger: &Mutex<Ledger>) -> World<'_> {
        World {
            streams: &none,
            ledger,
            empty: None,
            now: 1_000,
        }
    }

    fn file(dir: &Path, rel: &str) -> String {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"x").unwrap();
        p.to_string_lossy().into_owned()
    }

    fn dir(root: &Path, rel: &str) -> String {
        let p = root.join(rel);
        std::fs::create_dir_all(&p).unwrap();
        p.to_string_lossy().into_owned()
    }

    fn marks(label: &str, tags: &[&str], comment: Option<&str>) -> Marks {
        Marks {
            label: (!label.is_empty()).then(|| label.to_string()),
            tags: tags.iter().map(ToString::to_string).collect(),
            comment: comment.map(String::from),
        }
    }

    /// Marks put beside their items (the test's world has no streams).
    fn mark(w: &World<'_>, path: &str, m: Marks) {
        work(vec![(path.to_string(), Change::Put(m))], w);
    }

    /// Exports `root` to `to` with the error as text.
    ///
    /// # Errors
    ///
    /// The message of any error from `export_in`.
    fn run(root: &Path, to: &Path, format: Format, labels: &[Label], w: &World<'_>) -> Result<u64, String> {
        export_in(root, to, format, labels, &AtomicBool::new(false), w).map_err(|e| e.to_string())
    }

    /// Whether a write left its temporary file in `dir`.
    fn temp_in(dir: &Path) -> bool {
        std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().ends_with(".glint-tmp"))
    }

    fn two_labels() -> Vec<Label> {
        default_labels()
            .into_iter()
            .filter(|l| l.name == "Red" || l.name == "Blue")
            .collect()
    }

    #[test]
    fn a_tree_of_three_folders_exports_every_marked_item_sorted_and_reads_back_the_same() {
        let (root, out) = (folder(), folder());
        let l = ledger_in(&out);
        let w = world(&l);
        let items = [
            ("a.txt", marks("Red", &["one", "two"], Some("line one\nline two"))),
            ("sub", marks("Blue", &[], None)),
            ("sub\\b.txt", marks("", &["only"], None)),
            ("sub\\deep\\c.txt", marks("", &[], Some("just words"))),
        ];
        for (rel, m) in &items {
            let path = if *rel == "sub" {
                dir(&root, rel)
            } else {
                file(&root, rel)
            };
            mark(&w, &path, m.clone());
        }
        file(&root, "unmarked.txt");
        let labels = two_labels();
        let to = root.join("all.glint-marks.jsonl");
        assert_eq!(run(&root, &to, Format::Glint, &labels, &w), Ok(4));
        let read = read_export(&std::fs::read_to_string(&to).unwrap()).unwrap();
        assert_eq!(read.labels, labels);
        let got: Vec<(&str, Marks)> = read.lines.iter().map(|l| (l.name.as_str(), l.marks.clone())).collect();
        let want: Vec<(&str, Marks)> = items.iter().map(|(n, m)| (*n, m.clone())).collect();
        assert_eq!(got, want);
        // A second export replaces the first.
        assert_eq!(run(&root, &to, Format::Glint, &labels, &w), Ok(4));
        assert!(!temp_in(&root));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn items_in_all_three_homes_are_exported_and_a_sidecar_is_no_item() {
        let (root, out) = (folder(), folder());
        let l = ledger_in(&out);
        let w = world(&l);
        mark(&w, &file(&root, "beside.txt"), marks("Red", &[], None));
        let gone = root.join("gone.txt").to_string_lossy().into_owned();
        l.lock().unwrap().put(&gone, &marks("Blue", &[], None), Why::Away, 1);
        let want = if caps::has_streams(&root) {
            streams::write(Path::new(&file(&root, "streamed.txt")), &marks("Red", &["s"], None)).unwrap();
            vec!["beside.txt", "gone.txt", "streamed.txt"]
        } else {
            vec!["beside.txt", "gone.txt"]
        };
        assert!(root.join(BESIDE_NAME).exists());
        let to = root.join("e.jsonl");
        assert_eq!(run(&root, &to, Format::Glint, &two_labels(), &w), Ok(want.len() as u64));
        let read = read_export(&std::fs::read_to_string(&to).unwrap()).unwrap();
        assert_eq!(read.lines.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), want);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn xyplorers_format_reads_back_with_each_label_its_place_and_a_missing_label_added_at_the_end() {
        let (root, out) = (folder(), folder());
        let l = ledger_in(&out);
        let w = world(&l);
        mark(&w, &file(&root, "a.txt"), marks("Blue", &["t"], Some("one\ntwo")));
        mark(&w, &file(&root, "d\\b.txt"), marks("red", &[], None));
        mark(&w, &file(&root, "d\\c.txt"), marks("Purple", &[], None));
        let to = root.join("XYplorerTag.dat");
        assert_eq!(run(&root, &to, Format::Xyplorer, &two_labels(), &w), Ok(3));
        let xy = xyplorer::read(&std::fs::read(&to).unwrap()).unwrap();
        assert_eq!((xy.version, xy.storage), (5, 3));
        let names: Vec<&str> = xy.labels.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Red", "Blue", "Purple"]);
        assert_eq!(xy.labels[2].back, XY_GRAY);
        let got: Vec<(&str, u32)> = xy.items.iter().map(|i| (i.path.as_str(), i.label)).collect();
        assert_eq!(got, [("a.txt", 2), ("d\\b.txt", 1), ("d\\c.txt", 3)]);
        assert_eq!(xy.items[0].comment, "one¶two");
        assert_eq!(xy.items[0].tags, ["t"]);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn a_junction_or_link_inside_the_root_is_not_walked_into() {
        let (root, other, out) = (folder(), folder(), folder());
        let l = ledger_in(&out);
        let w = world(&l);
        mark(&w, &file(&other, "outside.txt"), marks("Red", &[], None));
        mark(&w, &file(&root, "inside.txt"), marks("Red", &[], None));
        let link = root.join("link");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&other)
            .output()
            .is_ok_and(|o| o.status.success())
            || std::os::windows::fs::symlink_dir(&other, &link).is_ok();
        if made {
            let to = root.join("e.jsonl");
            assert_eq!(run(&root, &to, Format::Glint, &two_labels(), &w), Ok(1));
            let read = read_export(&std::fs::read_to_string(&to).unwrap()).unwrap();
            assert_eq!(
                read.lines.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
                ["inside.txt"]
            );
            // A junction is removed as a folder, which leaves its target alone.
            let _ = std::fs::remove_dir(&link);
        } else {
            eprintln!("skipped: no junction or symbolic link could be made here");
        }
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&other);
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn a_stop_set_before_it_starts_answers_stopped_and_leaves_no_file_and_no_temporary_file() {
        let (root, out) = (folder(), folder());
        let l = ledger_in(&out);
        let w = world(&l);
        mark(&w, &file(&root, "a.txt"), marks("Red", &[], None));
        let stop = AtomicBool::new(true);
        let to = root.join("e.jsonl");
        let got = export_in(&root, &to, Format::Glint, &[], &stop, &w);
        assert!(matches!(got, Err(Error::Stopped)), "{got:?}");
        assert!(!to.exists() && !temp_in(&root));
        assert_eq!(std::fs::read_dir(&out).unwrap().flatten().count(), 0);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn a_file_in_a_folder_that_differs_only_in_an_unpaired_surrogate_is_outside_and_not_written() {
        let (dir, out) = (folder(), folder());
        let l = ledger_in(&out);
        let w = world(&l);
        let (root, twin) = (
            dir.join(name_with("a", 0xD800, "b")),
            dir.join(name_with("a", 0xDBFF, "b")),
        );
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&twin).unwrap();
        let to = twin.join("e.jsonl");
        let got = export_in(&root, &to, Format::Glint, &[], &AtomicBool::new(false), &w);
        assert!(matches!(got, Err(Error::Outside(_))), "{got:?}");
        assert!(!to.exists());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn a_target_named_tag_dat_in_any_case_is_refused_and_nothing_is_written() {
        let (root, out) = (folder(), folder());
        let l = ledger_in(&out);
        let w = world(&l);
        mark(&w, &file(&root, "a.txt"), marks("Red", &[], None));
        let to = out.join("TAG.DAT");
        let got = run(&root, &to, Format::Xyplorer, &two_labels(), &w);
        assert_eq!(
            got,
            Err(
                "Glint never writes XYplorer's own tag.dat: choose another name, and load it there with tagload"
                    .to_string()
            )
        );
        assert_eq!(std::fs::read_dir(&out).unwrap().flatten().count(), 0);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn a_file_above_the_folder_writes_its_paths_from_there_and_one_beside_it_is_refused() {
        let (top, out) = (folder(), folder());
        let l = ledger_in(&out);
        let w = world(&l);
        let root = top.join("Photos");
        mark(&w, &file(&root, "d\\a.txt"), marks("Red", &[], None));
        let gone = root.join("gone.txt").to_string_lossy().into_owned();
        l.lock().unwrap().put(&gone, &marks("Blue", &[], None), Why::Away, 1);
        let to = top.join("e.jsonl");
        assert_eq!(run(&root, &to, Format::Glint, &two_labels(), &w), Ok(2));
        let read = read_export(&std::fs::read_to_string(&to).unwrap()).unwrap();
        assert_eq!(
            read.lines.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
            ["Photos\\d\\a.txt", "Photos\\gone.txt"]
        );
        // Beside the folder, not above it: refused, in words that name the folder, and nothing written.
        let beside = out.join("e.jsonl");
        let got = run(&root, &beside, Format::Xyplorer, &two_labels(), &w);
        assert!(got.as_ref().is_err_and(|e| e.contains("“Photos”")), "{got:?}");
        assert!(!beside.exists());
        assert_eq!(rest_under("C:\\", "c:\\Docs\\a"), Some("Docs\\a".to_string()));
        assert_eq!(rest_under("C:\\Docs\\", "C:\\docs"), Some(String::new()));
        assert_eq!(rest_under("C:\\Docs", "C:\\Docs2\\a"), None);
        let _ = std::fs::remove_dir_all(&top);
        let _ = std::fs::remove_dir_all(&out);
    }

    /// An item whose marks may be on a line of a `.glint-marks` that can't be read is named, and nothing is written.
    /// The export left it out without a word.
    #[test]
    fn an_item_behind_a_sidecar_that_cannot_be_read_is_named_and_nothing_is_written() {
        let (root, out) = (folder(), folder());
        let l = ledger_in(&out);
        let w = world(&l);
        mark(&w, &file(&root, "a.txt"), marks("Red", &[], None));
        let hidden = file(&root, "d\\b.txt");
        mark(&w, &hidden, marks("Blue", &[], None));
        let sidecar = root.join("d").join(BESIDE_NAME);
        let to = root.join("e.jsonl");
        // Everyone (S-1-1-0) may delete it but not read it, as on a share where another account wrote it.
        crate::testing::icacls(&sidecar, &["/deny", "*S-1-1-0:(RD)"]);
        let got = export_in(&root, &to, Format::Glint, &two_labels(), &AtomicBool::new(false), &w);
        crate::testing::icacls(&sidecar, &["/remove:d", "*S-1-1-0"]);
        assert!(
            matches!(&got, Err(Error::Unread { items, error })
                if *items == [hidden.clone()] && error.kind() == std::io::ErrorKind::PermissionDenied),
            "{got:?}"
        );
        assert!(!to.exists() && !temp_in(&root));
        // Readable again, it is written whole.
        assert_eq!(run(&root, &to, Format::Glint, &two_labels(), &w), Ok(2));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&out);
    }

    /// A folder below the one exported that can't be listed is named, and nothing is written. The export left the
    /// marks of what is in it out without a word.
    #[test]
    fn a_folder_that_cannot_be_listed_is_named_and_nothing_is_written() {
        let (root, out) = (folder(), folder());
        let l = ledger_in(&out);
        let w = world(&l);
        mark(&w, &file(&root, "a.txt"), marks("Red", &[], None));
        mark(&w, &file(&root, "d\\b.txt"), marks("Blue", &[], None));
        let unlisted = root.join("d");
        let to = root.join("e.jsonl");
        // Everyone (S-1-1-0) may delete it but not list it, as on a share where another account made it.
        crate::testing::icacls(&unlisted, &["/deny", "*S-1-1-0:(RD)"]);
        let got = export_in(&root, &to, Format::Glint, &two_labels(), &AtomicBool::new(false), &w);
        crate::testing::icacls(&unlisted, &["/remove:d", "*S-1-1-0"]);
        assert!(
            matches!(&got, Err(Error::Unlisted { folders, error })
                if *folders == [unlisted.clone()] && error.kind() == std::io::ErrorKind::PermissionDenied),
            "{got:?}"
        );
        assert!(!to.exists() && !temp_in(&root));
        // Listed again, it is written whole.
        assert_eq!(run(&root, &to, Format::Glint, &two_labels(), &w), Ok(2));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn what_an_export_that_left_folders_out_says_names_the_first_and_how_many() {
        let unlisted = |folders: &[&str]| Error::Unlisted {
            folders: folders.iter().map(PathBuf::from).collect(),
            error: std::io::Error::other("Access is denied."),
        };
        assert_eq!(
            unlisted(&["C:\\d"]).to_string(),
            "Couldn't read the folder “C:\\d”, so nothing was exported: Access is denied."
        );
        assert_eq!(
            unlisted(&["C:\\d", "C:\\e"]).to_string(),
            "Couldn't read 2 folders, among them “C:\\d”, so nothing was exported: Access is denied."
        );
    }

    #[test]
    fn what_an_export_that_left_items_out_says_names_the_first_and_how_many() {
        let unread = |items: &[&str]| Error::Unread {
            items: items.iter().map(ToString::to_string).collect(),
            error: Arc::new(std::io::Error::other("Access is denied.")),
        };
        assert_eq!(
            unread(&["C:\\d\\b.txt"]).to_string(),
            "Couldn't read the marks of “C:\\d\\b.txt”, so nothing was exported: Access is denied."
        );
        assert_eq!(
            unread(&["C:\\d\\b.txt", "C:\\d\\c.txt"]).to_string(),
            "Couldn't read the marks of 2 items, among them “C:\\d\\b.txt”, so nothing was exported: Access is denied."
        );
        // The count is part of the sentence, so a language words it with the rest.
        let (said, item) = glint_model::i18n::speaking(glint_model::i18n::Language::Pseudo, || {
            (unread(&["C:\\d\\b.txt", "C:\\d\\c.txt"]).to_string(), plural(2, "item"))
        });
        assert!(!said.contains(&item), "{said}");
    }

    #[test]
    fn nothing_marked_is_zero_and_no_file() {
        let (root, out) = (folder(), folder());
        let l = ledger_in(&out);
        let w = world(&l);
        file(&root, "a.txt");
        for format in [Format::Glint, Format::Xyplorer] {
            let to = root.join("e.out");
            assert_eq!(run(&root, &to, format, &two_labels(), &w), Ok(0));
            assert!(!to.exists());
        }
        assert_eq!(std::fs::read_dir(&out).unwrap().flatten().count(), 0);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn an_arabic_name_tag_and_comment_come_through_both_formats() {
        let (root, out) = (folder(), folder());
        let l = ledger_in(&out);
        let w = world(&l);
        let m = marks("Red", &["وسم"], Some("تعليق\nسطر ثان"));
        mark(&w, &file(&root, "ملفات\\تقرير.txt"), m.clone());
        let to = root.join("e.jsonl");
        assert_eq!(run(&root, &to, Format::Glint, &two_labels(), &w), Ok(1));
        let read = read_export(&std::fs::read_to_string(&to).unwrap()).unwrap();
        assert_eq!(
            (read.lines[0].name.as_str(), &read.lines[0].marks),
            ("ملفات\\تقرير.txt", &m)
        );
        let to = root.join("XYplorerTag.dat");
        assert_eq!(run(&root, &to, Format::Xyplorer, &two_labels(), &w), Ok(1));
        let xy = xyplorer::read(&std::fs::read(&to).unwrap()).unwrap();
        let item = &xy.items[0];
        assert_eq!(
            (item.path.as_str(), item.label, item.tags.clone()),
            ("ملفات\\تقرير.txt", 1, vec!["وسم".to_string()])
        );
        assert_eq!(item.comment, "تعليق¶سطر ثان");
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    #[ignore = "a measurement: 10,000 marked files in 100 folders"]
    fn ten_thousand_marked_files_in_a_hundred_folders_time() {
        let (root, out) = (folder(), folder());
        let l = ledger_in(&out);
        let w = world(&l);
        for d in 0..100 {
            let items: Vec<(String, Change)> = (0..100)
                .map(|f| {
                    (
                        file(&root, &format!("d{d}\\f{f}.txt")),
                        Change::Put(marks("Red", &["t"], Some("c"))),
                    )
                })
                .collect();
            work(items, &w);
        }
        for (format, name) in [(Format::Glint, "e.jsonl"), (Format::Xyplorer, "XYplorerTag.dat")] {
            let start = std::time::Instant::now();
            let n = run(&root, &root.join(name), format, &two_labels(), &w).unwrap();
            println!("{format:?}: {n} items in {} ms", start.elapsed().as_millis());
            assert_eq!(n, 10_000);
        }
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&out);
    }

    /// Why an export wrote nothing is said in the interface's language, a stop included, as the export dialog shows
    /// it; the folder's name goes in as it is.
    #[test]
    fn why_marks_were_not_exported_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || {
            [Error::Stopped, Error::TagDat, Error::Outside("Docs".into())].map(|error| error.to_string())
        });
        for text in &said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
        assert!(said[2].contains("“Docs”"), "{}", said[2]);
    }
}
