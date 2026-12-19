//! Copying what is small between this PC's SSDs several files at a time, where Windows' copy engine copies one after
//! another and takes some ten times as long for small files.
//!
//! Only what the engine would copy without a question, and to the same outcome, is done here. The rest is left to it, and
//! so is what is big, as it shows how far it is and can be stopped.

use super::file_op::{Begun, carry_to_copies};
use super::move_by_rename::{ELSEWHERE, plain_folder};
use super::{Done, FileOp};
use crate::fsx;
use crate::queue::{clear_read_only, key, look_like, workers};
use crate::recycle::{is_connected, root_of};
use glint_model::entries::attr::{ENCRYPTED, READONLY, SYSTEM};
use glint_win::files::{ExposedPlaceholders, copy_new};
use glint_win::volumes::{self, DriveType};
use std::collections::{HashMap, HashSet};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// The longest this may take. An item not copied by then is the engine's.
const MOST_TIME: Duration = Duration::from_secs(5);

/// The most copied here at once.
const MOST: Room = Room {
    items: 5_000,
    bytes: 256 << 20,
};

/// How many files and folders, and how many bytes, can still be copied here.
#[derive(Clone, Copy, Debug)]
struct Room {
    items: usize,
    bytes: u64,
}

impl Room {
    /// Takes one item of `bytes` from it. `None` when it doesn't fit.
    fn take(&mut self, bytes: u64) -> Option<()> {
        self.items = self.items.checked_sub(1)?;
        self.bytes = self.bytes.checked_sub(bytes)?;
        Some(())
    }
}

/// An item to copy, with everything in it.
#[derive(Debug, Default)]
struct Item {
    /// Its folders, each before those in it, and where their copies go.
    folders: Vec<(PathBuf, PathBuf)>,
    /// Its files, and where their copies go.
    files: Vec<(PathBuf, PathBuf)>,
}

/// Copies each of `sources` into the folder `dest` that is small and needs no question.
pub(super) fn copy_into(sources: Vec<PathBuf>, dest: PathBuf) -> Begun {
    copy_within(sources, dest, MOST, Instant::now() + MOST_TIME)
}

/// [`copy_into`], for what fits in `room` and is copied by `until`.
fn copy_within(sources: Vec<PathBuf>, dest: PathBuf, room: Room, until: Instant) -> Begun {
    let found = find(&sources, &dest, room);
    let items: Vec<&Item> = found.iter().flatten().collect();
    let mut whole = copy(&items, until).into_iter();
    let (mut done, mut left) = (Vec::new(), Vec::new());
    for (source, item) in sources.into_iter().zip(&found) {
        match source.file_name() {
            Some(name) if item.is_some() && whole.next() == Some(true) => done.push(Done {
                to: Some(dest.join(name)),
                from: source,
            }),
            _ => left.push(source),
        }
    }
    Begun {
        uncarried: carry_to_copies(&done),
        done,
        rest: (!left.is_empty()).then_some(FileOp::Copy { sources: left, dest }),
    }
}

/// What is in each of `sources`, or `None` for one that is left to the engine.
fn find(sources: &[PathBuf], dest: &Path, mut room: Room) -> Vec<Option<Item>> {
    // Cloud files are known by their placeholders, which Windows hides from a thread that doesn't ask.
    let _exposed = ExposedPlaceholders::on_this_thread();
    let none = || sources.iter().map(|_| None).collect();
    // Nothing is copied when an item is missing: the engine then says which.
    if !plain_folder(dest) || sources.iter().any(|source| fsx::stat(source).is_none()) {
        return none();
    }
    let Ok(real_dest) = std::fs::canonicalize(dest) else {
        return none();
    };
    let (mut drives, mut names) = (HashMap::new(), HashSet::new());
    let before = room.bytes;
    let found: Vec<Option<Item>> = sources
        .iter()
        .map(|source| {
            let to = dest.join(source.file_name()?);
            let quick = [source, &to].into_iter().all(|path| {
                root_of(path).is_some_and(|root| *drives.entry(root).or_insert_with_key(|root| is_quick(root)))
            });
            // Two items of one name: the engine asks about the second.
            if !quick || !names.insert(key(&to)) || fsx::stat(&to).is_some() {
                return None;
            }
            // The engine says that a folder can't go into itself.
            if std::fs::canonicalize(source).map_or(true, |real| real_dest.starts_with(real)) {
                return None;
            }
            let mut left = room;
            let item = read(source, to, &mut left)?;
            room = left;
            Some(item)
        })
        .collect();
    // The engine says that there isn't the space.
    if volumes::space(dest).is_ok_and(|space| space.available > before - room.bytes) {
        found
    } else {
        none()
    }
}

/// Whether the drive at `root` is an SSD of this PC's that keeps all that a file has.
fn is_quick(root: &Path) -> bool {
    volumes::drive_type(root) == DriveType::Fixed
        && volumes::seeks(root).is_ok_and(|seeks| !seeks)
        && volumes::volume_names(root).is_ok_and(|names| names.file_system == "NTFS" || names.file_system == "ReFS")
}

/// What is in the item at `source`, whose copy goes to `to`. `None` when it doesn't fit in `room`, can't be read, or has
/// something the engine does more to than copy it: a link, a cloud file, an encrypted one, and a path too long for other
/// programs. It also asks about the item itself when it is a system file, and copies a web page and the folder of its
/// files together. A folder that is read-only, such as Documents, has settings of its own.
fn read(source: &Path, to: PathBuf, room: &mut Room) -> Option<Item> {
    /// The most characters in a path that every program takes, its zero included.
    const MAX_PATH: usize = 260;
    let top = fsx::stat(source)?;
    let special = if top.dir { SYSTEM | READONLY } else { SYSTEM };
    if top.attrs & special != 0 || is_connected(source, top.dir) {
        return None;
    }
    let mut item = Item::default();
    let mut waiting = vec![(source.to_path_buf(), to, top.dir, top.attrs, top.size)];
    while let Some((from, to, dir, attrs, size)) = waiting.pop() {
        if attrs & (ELSEWHERE | ENCRYPTED) != 0 || to.as_os_str().encode_wide().count() >= MAX_PATH {
            return None;
        }
        room.take(if dir { 0 } else { size })?;
        if dir {
            for found in fsx::read_dir(&from).ok()? {
                let (from, to) = (from.join(&found.name), to.join(&found.name));
                waiting.push((from, to, found.dir, found.attrs, found.size));
            }
            item.folders.push((from, to));
        } else {
            item.files.push((from, to));
        }
    }
    Some(item)
}

/// Copies `items`, several files at a time, until `until`. Says of each whether it was copied whole. What was made of
/// one that wasn't is taken away again.
fn copy(items: &[&Item], until: Instant) -> Vec<bool> {
    let failed: Vec<AtomicBool> = items.iter().map(|_| AtomicBool::new(false)).collect();
    // The folders made for each item.
    let mut folders: Vec<Vec<&Path>> = Vec::new();
    for (item, failed) in items.iter().zip(&failed) {
        let mut made = Vec::new();
        for (_, to) in &item.folders {
            // Never one that is there by now.
            if std::fs::create_dir(to).is_err() {
                failed.store(true, Ordering::Relaxed);
                break;
            }
            made.push(to.as_path());
        }
        folders.push(made);
    }
    let files: Vec<(&AtomicBool, &(PathBuf, PathBuf))> = items
        .iter()
        .zip(&failed)
        .flat_map(|(item, failed)| item.files.iter().map(move |file| (failed, file)))
        .collect();
    let made: Vec<AtomicBool> = files.iter().map(|_| AtomicBool::new(false)).collect();
    let next = AtomicUsize::new(0);
    let work = || {
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let Some(((failed, (from, to)), made)) = files.get(at).zip(made.get(at)) else {
                break;
            };
            if failed.load(Ordering::Relaxed) {
                continue;
            }
            if Instant::now() < until && copy_new(from, to).is_ok() {
                made.store(true, Ordering::Relaxed);
            } else {
                failed.store(true, Ordering::Relaxed);
            }
        }
    };
    std::thread::scope(|scope| {
        // This thread copies too, so one that can't start only leaves more to the others.
        for at in 1..workers(files.len()) {
            let builder = std::thread::Builder::new().name(format!("copy-{at}"));
            if builder.spawn_scoped(scope, work).is_err() {
                break;
            }
        }
        work();
    });
    for ((failed, (_, to)), made) in files.iter().zip(&made) {
        if failed.load(Ordering::Relaxed) && made.load(Ordering::Relaxed) {
            clear_read_only(to);
            fsx::tidy(std::fs::remove_file(to));
        }
    }
    let whole: Vec<bool> = failed.iter().map(|failed| !failed.load(Ordering::Relaxed)).collect();
    for ((item, whole), made) in items.iter().zip(&whole).zip(folders) {
        if *whole {
            for (from, to) in &item.folders {
                look_like(from, to);
            }
        } else {
            // Those inside first. One that something else has put a file in by now stays.
            for folder in made.into_iter().rev() {
                fsx::tidy(std::fs::remove_dir(folder));
            }
        }
    }
    whole
}

#[cfg(test)]
mod tests {
    use super::super::{Mover, transfer};
    use super::*;
    use glint_model::entries::attr::HIDDEN;
    use glint_win::files::{attributes, make_junction, set_attributes};
    use std::ffi::OsString;
    use std::fs::{self, File};
    use std::os::windows::fs::OpenOptionsExt;
    use std::process::Command;

    /// A folder for a test, deleted with everything in it at its end. Items are copied from its folder `from` to `to`.
    struct Scratch(PathBuf);

    impl Scratch {
        /// `None` where the temp folder is on no SSD, as nothing is copied here then.
        fn new(test: &str) -> Option<Scratch> {
            let folder = std::env::temp_dir().join(format!("glint-copy-{test}-{}", std::process::id()));
            for name in ["from", "to"] {
                fs::create_dir_all(folder.join(name)).unwrap();
            }
            // The temp folder may be named by a short path.
            let folder = fs::canonicalize(folder).unwrap();
            let scratch = Scratch(PathBuf::from(folder.to_str().unwrap().trim_start_matches(r"\\?\")));
            let root = root_of(&scratch.0)?;
            if !is_quick(&root) {
                eprintln!("skipped: {} is no SSD", root.display());
                return None;
            }
            Some(scratch)
        }

        fn to(&self) -> PathBuf {
            self.0.join("to")
        }

        /// A file at `name` in this folder, with its name in it, and the folders it is in.
        fn file(&self, name: &str) -> PathBuf {
            let file = self.0.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, name).unwrap();
            file
        }

        fn copy(&self, sources: &[&PathBuf], room: Room, until: Instant) -> Begun {
            copy_within(sources.iter().copied().cloned().collect(), self.to(), room, until)
        }

        fn take(&self, sources: &[&PathBuf]) -> Begun {
            self.copy(sources, MOST, later())
        }

        /// The names in the folder that items are copied to.
        fn copied(&self) -> Vec<OsString> {
            let found = fs::read_dir(self.to()).unwrap();
            let mut names: Vec<OsString> = found.map(|found| found.unwrap().file_name()).collect();
            names.sort();
            names
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            fsx::tidy(fs::remove_dir_all(&self.0));
        }
    }

    fn later() -> Instant {
        Instant::now() + Duration::from_secs(60)
    }

    /// The items left to the engine.
    fn left(begun: &Begun) -> Vec<&PathBuf> {
        match &begun.rest {
            Some(FileOp::Copy { sources, .. }) => sources.iter().collect(),
            _ => Vec::new(),
        }
    }

    #[test]
    fn files_and_folders_are_copied_with_what_they_have() {
        let Some(scratch) = Scratch::new("whole") else { return };
        for n in 0..40 {
            scratch.file(&format!(r"from\album\disc\{n}"));
        }
        let (notes, album) = (scratch.file(r"from\notes.txt"), scratch.0.join(r"from\album"));
        fs::create_dir(album.join("empty")).unwrap();
        fs::write(album.join(r"disc\7:stream"), "more").unwrap();
        set_attributes(&album.join(r"disc\8"), READONLY).unwrap();
        set_attributes(&album.join("disc"), HIDDEN | READONLY).unwrap();
        let begun = scratch.take(&[&notes, &album]);
        assert_eq!((begun.done.len(), left(&begun).len()), (2, 0));
        let copy = scratch.to().join("album");
        assert_eq!(begun.done[1].to.as_ref(), Some(&copy));
        for n in 0..40 {
            let text = fs::read_to_string(copy.join(format!(r"disc\{n}"))).unwrap();
            assert_eq!(text, format!(r"from\album\disc\{n}"));
        }
        assert!(copy.join("empty").is_dir() && notes.exists());
        assert_eq!(fs::read(copy.join(r"disc\7:stream")).unwrap(), b"more");
        assert_eq!(attributes(&copy.join(r"disc\8")).unwrap() & READONLY, READONLY);
        let kept = HIDDEN | READONLY;
        assert_eq!(attributes(&copy.join("disc")).unwrap() & kept, kept);
        // So that the folders can be deleted.
        for folder in [&copy, &album] {
            set_attributes(&folder.join("disc"), 0).unwrap();
        }
    }

    #[test]
    fn what_windows_asks_about_or_does_more_to_is_left_to_the_engine() {
        let Some(scratch) = Scratch::new("left") else { return };
        scratch.file(r"to\taken");
        let (taken, system) = (scratch.file(r"from\taken"), scratch.file(r"from\system"));
        set_attributes(&system, SYSTEM).unwrap();
        let (page, plain) = (scratch.file(r"from\page.htm"), scratch.file(r"from\plain"));
        // A folder with a link in it, and one that the copies would go into.
        let linked = scratch.0.join(r"from\linked");
        fs::create_dir(&linked).unwrap();
        make_junction(&linked.join("link"), &scratch.to()).unwrap();
        let whole = scratch.0.clone();
        let again = scratch.file(r"from\other\plain");
        let begun = scratch.take(&[&taken, &system, &page, &linked, &whole, &plain, &again]);
        assert_eq!(left(&begun), [&taken, &system, &page, &linked, &whole, &again]);
        assert_eq!(scratch.copied(), ["plain", "taken"]);
        assert_eq!(fs::read(scratch.to().join("taken")).unwrap(), br"to\taken");
        assert_eq!(fs::read(scratch.to().join("plain")).unwrap(), br"from\plain");
        let missing = scratch.0.join(r"from\missing");
        assert_eq!(left(&scratch.take(&[&page, &missing])).len(), 2);
    }

    /// What there is of each item in `folder`: its path there, attributes, the date it was changed if it is a file, its
    /// streams, and its rights.
    fn described(folder: &Path) -> Vec<String> {
        let mut described = Vec::new();
        let mut waiting = vec![folder.to_path_buf()];
        while let Some(path) = waiting.pop() {
            let found = fs::symlink_metadata(&path).unwrap();
            if found.is_dir() {
                waiting.extend(fs::read_dir(&path).unwrap().map(|found| found.unwrap().path()));
            }
            let changed = found.is_file().then(|| found.modified().unwrap());
            let icacls = Command::new("icacls").arg(&path).output().unwrap();
            let rights = String::from_utf8_lossy(&icacls.stdout).replace(path.to_str().unwrap(), "");
            // It indents the lines as far as the path is long.
            let rights: Vec<&str> = rights.split_whitespace().collect();
            let (name, attributes) = (path.strip_prefix(folder).unwrap(), attributes(&path).unwrap());
            let streams = glint_win::files::streams(&path).unwrap_or_default();
            described.push(format!("{name:?} {attributes:x} {changed:?} {streams:?} {rights:?}"));
        }
        described.sort();
        described
    }

    #[test]
    fn a_copy_is_what_windows_makes_of_it() {
        let Some(scratch) = Scratch::new("same") else { return };
        let item = scratch.0.join(r"from\item");
        for name in [
            "plain",
            "hidden",
            "read-only",
            "system",
            r"icon\desktop.ini",
            r"empty\deep\file",
        ] {
            scratch.file(&format!(r"from\item\{name}"));
        }
        fs::remove_file(item.join(r"empty\deep\file")).unwrap();
        fs::write(item.join("plain:Zone.Identifier"), "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
        let old = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        let plain = File::options().write(true).open(item.join("plain")).unwrap();
        plain.set_modified(old).unwrap();
        drop(plain);
        // Rights of their own, which a copy doesn't get.
        for path in [&item.join("plain"), &item.join("icon")] {
            crate::testing::icacls(path, &["/grant", "*S-1-5-32-546:R"]);
        }
        let marked = [
            ("hidden", HIDDEN),
            ("read-only", READONLY),
            ("system", SYSTEM),
            (r"icon\desktop.ini", HIDDEN | SYSTEM),
            ("icon", READONLY),
            ("empty", HIDDEN | SYSTEM),
        ];
        for (name, attributes) in marked {
            set_attributes(&item.join(name), attributes).unwrap();
        }
        let copies = ["glint", "windows"].map(|name| scratch.0.join(name));
        for (dest, mover) in copies.iter().zip([Mover::Glint, Mover::Windows]) {
            fs::create_dir(dest).unwrap();
            let (sources, dest) = (vec![item.clone()], dest.clone());
            if mover == Mover::Glint {
                let begun = copy_within(sources, dest, MOST, later());
                assert_eq!((begun.done.len(), left(&begun).len()), (1, 0));
            } else {
                assert!(transfer(0, FileOp::Copy { sources, dest }, mover).unwrap().completed);
            }
        }
        let [by_glint, by_windows] = copies.each_ref().map(|copy| described(&copy.join("item")));
        // So that the folders can be deleted.
        for folder in copies.iter().map(|copy| copy.join("item")).chain([item]) {
            for (name, _) in marked {
                set_attributes(&folder.join(name), 0).unwrap();
            }
        }
        assert_eq!(by_glint.len(), 9);
        assert_eq!(by_glint, by_windows);
    }

    #[test]
    fn nothing_stays_of_an_item_that_cant_be_copied_whole() {
        let Some(scratch) = Scratch::new("held") else { return };
        let (file, held) = (scratch.file(r"from\file"), scratch.file(r"from\folder\held"));
        for n in 0..30 {
            let file = scratch.file(&format!(r"from\folder\deep\{n}"));
            set_attributes(&file, READONLY).unwrap();
        }
        // Open without leave to read it.
        let open = File::options().read(true).share_mode(0).open(&held).unwrap();
        let folder = scratch.0.join(r"from\folder");
        let begun = scratch.take(&[&folder, &file]);
        drop(open);
        assert_eq!(left(&begun), [&folder]);
        assert_eq!(scratch.copied(), ["file"]);
    }

    #[test]
    fn what_is_big_or_takes_too_long_is_left_to_the_engine() {
        let Some(scratch) = Scratch::new("big") else { return };
        let (file, inside) = (scratch.file(r"from\file"), scratch.file(r"from\folder\inside"));
        let folder = inside.parent().unwrap().to_path_buf();
        for room in [Room { items: 1, bytes: 1000 }, Room { items: 9, bytes: 12 }] {
            let begun = scratch.copy(&[&folder, &file], room, later());
            assert_eq!(left(&begun), [&folder]);
            fs::remove_file(scratch.to().join("file")).unwrap();
        }
        let begun = scratch.copy(&[&folder, &file], MOST, Instant::now());
        assert_eq!(left(&begun), [&folder, &file]);
        assert_eq!(scratch.copied(), Vec::<OsString>::new());
    }
}
