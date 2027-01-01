//! Glint's file operations on real files, through Windows' copy engine: what each one changes and which items it
//! reports. Each test has its own folder. When the test ends, even if it fails, that folder and everything the test
//! put in the Recycle Bin are deleted.

// A test panics when it fails. clippy.toml's check-private-items, there so that private unsafe functions document
// their safety, also makes missing_panics_doc ask every test function for a section saying so.
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]
#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]

use glint_core::fsx::{self, Listing};
use glint_core::host::{AppHandle, Window, async_runtime};
use glint_core::shell::{Back, Confirmation, Deleting, Error, FileOp, Mover, Performed, Taken, file_op};
use glint_core::{marks, recycle};
use glint_model::marks::{Change, Home};
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Runs an operation as the window does. These tests never need a dialog, and nobody could answer one, so this fails
/// after a minute instead of waiting for an answer.
///
/// # Errors
///
/// Any error from the operation.
fn run(op: FileOp) -> Result<Performed, Error> {
    let app = AppHandle::new(|_| {}, |task| task(), |_| {});
    let window = Window::new(app, "test", 0, || 1.0);
    let (sender, result) = mpsc::channel();
    std::thread::spawn(move || sender.send(async_runtime::block_on(file_op(window, op, Mover::default()))));
    result
        .recv_timeout(Duration::from_secs(60))
        .expect("the operation didn't end within a minute, so Windows is probably showing a dialog")
}

/// An item's old path and new path, as an operation reports them.
type Kept = (PathBuf, Option<PathBuf>);

/// An item's old path and new path as text, for the tests whose names are all Unicode.
type Item = (String, Option<String>);

/// Runs an operation that has to succeed. Returns the items it reports, sorted by their old paths.
fn kept(op: FileOp) -> Vec<Kept> {
    let performed = run(op).expect("the operation has to succeed");
    assert!(performed.completed);
    let mut items: Vec<Kept> = performed.items.into_iter().map(|item| (item.from, item.to)).collect();
    items.sort();
    items
}

/// [`kept`], as text.
fn done(op: FileOp) -> Vec<Item> {
    let text = |path: PathBuf| path.into_os_string().into_string().expect("the path is Unicode");
    kept(op)
        .into_iter()
        .map(|(from, to)| (text(from), to.map(text)))
        .collect()
}

fn paths(paths: &[&str]) -> Vec<PathBuf> {
    paths.iter().map(PathBuf::from).collect()
}

fn copy(sources: &[&str], dest: &str) -> FileOp {
    FileOp::Copy {
        sources: paths(sources),
        dest: dest.into(),
    }
}

fn move_to(sources: &[&str], dest: &str) -> FileOp {
    FileOp::Move {
        sources: paths(sources),
        dest: dest.into(),
    }
}

fn rename(path: &str, name: &str) -> FileOp {
    FileOp::Rename {
        path: path.into(),
        name: name.into(),
    }
}

/// Moves items to the Recycle Bin without asking.
fn delete(items: &[&str]) -> FileOp {
    FileOp::Delete {
        paths: paths(items),
        how: Deleting::ToRecycleBin,
        confirm: Confirmation::Skip,
    }
}

/// Moves items to the Recycle Bin without asking, and nothing that Windows would take along with them.
fn delete_alone(items: &[&str]) -> FileOp {
    FileOp::Delete {
        paths: paths(items),
        how: Deleting::ToRecycleBinAlone,
        confirm: Confirmation::Skip,
    }
}

/// Moves a folder that was emptied to the Recycle Bin.
fn emptied(folder: &str) -> FileOp {
    delete_alone(&[folder])
}

/// The item at `path`, to be moved or copied to `to`.
fn back(path: impl AsRef<Path>, to: impl AsRef<Path>) -> Back {
    let to = to.as_ref();
    Back {
        path: path.as_ref().into(),
        folder: to.parent().expect("a path has a folder").into(),
        name: to.file_name().expect("a path has a name").into(),
    }
}

/// What undoes a move or a deletion: each item goes back to its old folder and gets its old name back.
fn undo<P: AsRef<Path>>(items: &[(P, Option<P>)]) -> Vec<Back> {
    items
        .iter()
        .map(|(from, to)| back(to.as_ref().expect("an item that moved has a new path"), from))
        .collect()
}

/// Brings items back from the Recycle Bin, but none whose name is taken.
fn restore(items: Vec<Back>) -> FileOp {
    FileOp::Restore {
        items,
        taken: Taken::Ask,
    }
}

fn read(path: &str) -> String {
    fs::read_to_string(path).expect("the file can be read")
}

/// The names in a folder as they are on the disk, sorted.
fn names(folder: &str) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .expect("the folder can be listed")
        .map(|item| {
            item.expect("an item can be read")
                .file_name()
                .into_string()
                .expect("a name is Unicode")
        })
        .collect();
    names.sort();
    names
}

/// A test's own folder.
struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        Self::on(&std::env::temp_dir(), test)
    }

    /// One in the folder `top`.
    fn on(top: &Path, test: &str) -> Self {
        let path = top.join(format!("glint-file-ops-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("the folder can be made");
        // Windows reports long paths, but the temp folder's path can be a short one, such as C:\Users\RUNNER~1.
        let long = fs::canonicalize(&path).expect("the folder exists");
        Self(
            long.to_str()
                .expect("the path is Unicode")
                .trim_start_matches(r"\\?\")
                .into(),
        )
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().expect("the path is Unicode").into()
    }

    /// Makes a folder and returns its path.
    fn folder(&self, name: &str) -> String {
        let path = self.path(name);
        fs::create_dir_all(&path).expect("the folder can be made");
        path
    }

    /// Writes a file, after making its folder, and returns its path.
    fn file(&self, name: &str, text: &str) -> String {
        let path = self.path(name);
        fs::create_dir_all(Path::new(&path).parent().expect("the file has a folder")).expect("the folder can be made");
        fs::write(&path, text).expect("the file can be written");
        path
    }

    /// Makes a file `a\u{D800}b.txt` holding "kept" and a folder `dir\u{DC00}x` holding `inside.txt`, and returns their
    /// paths. Windows allows an unpaired surrogate in a name, and a `String` can't hold one.
    fn surrogates(&self) -> (PathBuf, PathBuf) {
        let units = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
        let file = self.0.join(OsString::from_wide(
            &[units("a"), vec![0xD800], units("b.txt")].concat(),
        ));
        let folder = self
            .0
            .join(OsString::from_wide(&[units("dir"), vec![0xDC00], units("x")].concat()));
        fs::write(&file, "kept").expect("the file can be written");
        fs::create_dir(&folder).expect("the folder can be made");
        fs::write(folder.join("inside.txt"), "inside").expect("the file can be written");
        (file, folder)
    }

    /// The Recycle Bin's records of items that were in this folder. A record is a `$I` file that contains the item's
    /// old path as UTF-16. The item itself is the `$R` file or folder whose name ends the same way.
    fn records(&self) -> Vec<PathBuf> {
        let path: Vec<u8> = self.path("").encode_utf16().flat_map(u16::to_le_bytes).collect();
        let bin = self
            .0
            .ancestors()
            .last()
            .expect("a path has a root")
            .join("$Recycle.Bin");
        // Each user has a folder in there. The other users' folders can't be read.
        let users = fs::read_dir(bin).into_iter().flatten().flatten();
        users
            .filter_map(|user| fs::read_dir(user.path()).ok())
            .flat_map(Iterator::flatten)
            .filter(|item| item.file_name().to_string_lossy().starts_with("$I"))
            .map(|item| item.path())
            .filter(|record| fs::read(record).is_ok_and(|bytes| bytes.windows(path.len()).any(|part| part == path)))
            .collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        for record in self.records() {
            let name = record.file_name().unwrap_or_default().to_string_lossy();
            let item = record.with_file_name(name.replacen("$I", "$R", 1));
            let _ = fs::remove_file(&item).or_else(|_| fs::remove_dir_all(&item));
            let _ = fs::remove_file(&record);
        }
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn copies_files_and_folders() {
    let folder = Folder::new("copy");
    let (note, album) = (folder.file("note.txt", "a note"), folder.path("album"));
    let song = folder.file(r"album\1\song.txt", "a song");
    let to = folder.folder("to");
    let items = done(copy(&[&note, &album], &to));
    // What's inside the folder isn't reported.
    let copies = [
        (album, Some(folder.path(r"to\album"))),
        (note.clone(), Some(folder.path(r"to\note.txt"))),
    ];
    assert_eq!(items, copies);
    assert_eq!(names(&to), ["album", "note.txt"]);
    assert_eq!(read(&folder.path(r"to\note.txt")), "a note");
    assert_eq!(read(&folder.path(r"to\album\1\song.txt")), "a song");
    assert_eq!((read(&note), read(&song)), ("a note".into(), "a song".into()));
}

#[test]
fn a_copy_in_the_same_folder_gets_a_new_name() {
    let folder = Folder::new("duplicate");
    let (note, album) = (folder.file("note.txt", "a note"), folder.path("album"));
    let song = folder.file(r"album\song.txt", "a song");
    let items = done(copy(&[&note, &album], &folder.path("")));
    // The new names depend on Windows' language.
    let [(from_album, Some(new_album)), (from_note, Some(new_note))] = &items[..] else {
        panic!("{items:?}")
    };
    assert_eq!((from_album, from_note), (&album, &note));
    assert_eq!(names(&folder.path("")).len(), 4);
    assert_eq!(read(new_note), "a note");
    assert_eq!(read(&format!(r"{new_album}\song.txt")), "a song");
    assert_eq!((read(&note), read(&song)), ("a note".into(), "a song".into()));
}

#[test]
fn copies_items_under_new_names() {
    let folder = Folder::new("copy-into");
    let (note, album) = (folder.file("note.txt", "a note"), folder.path("album"));
    folder.file(r"album\song.txt", "a song");
    let new_note = format!(r"{}\new.txt", folder.folder("one"));
    let new_album = format!(r"{}\new", folder.folder("two"));
    let items = vec![back(&note, &new_note), back(&album, &new_album)];
    assert_eq!(
        done(FileOp::CopyInto { items }),
        [(album, Some(new_album.clone())), (note.clone(), Some(new_note.clone()))]
    );
    assert_eq!((read(&note), read(&new_note)), ("a note".into(), "a note".into()));
    assert_eq!(read(&format!(r"{new_album}\song.txt")), "a song");
}

#[test]
fn moves_items_and_moves_them_back() {
    let folder = Folder::new("move");
    let (note, album) = (folder.file("note.txt", "a note"), folder.path("album"));
    let song = folder.file(r"album\song.txt", "a song");
    let to = folder.folder("to");
    let (new_note, new_album) = (folder.path(r"to\note.txt"), folder.path(r"to\album"));
    let items = done(move_to(&[&note, &album], &to));
    assert_eq!(
        items,
        [
            (album.clone(), Some(new_album.clone())),
            (note.clone(), Some(new_note.clone()))
        ]
    );
    assert_eq!(names(&folder.path("")), ["to"]);
    assert_eq!(read(&new_note), "a note");
    assert_eq!(read(&format!(r"{new_album}\song.txt")), "a song");

    let items = done(FileOp::MoveBack { items: undo(&items) });
    assert_eq!(items, [(new_album, Some(album)), (new_note, Some(note.clone()))]);
    assert_eq!(names(&to), Vec::<String>::new());
    assert_eq!((read(&note), read(&song)), ("a note".into(), "a song".into()));
}

/// As Undo and Redo do it: each moves back what the one before it moved, and it is the same items each time.
#[test]
fn moved_items_go_back_and_forth() {
    let folder = Folder::new("back-and-forth");
    let here = [folder.file("note.txt", "a note"), folder.path("album")];
    folder.file(r"album\song.txt", "a song");
    let to = folder.folder("to");
    let there = [folder.path(r"to\note.txt"), folder.path(r"to\album")];
    let at = |paths: &[String; 2]| paths.each_ref().map(|path| fsx::fingerprint(Path::new(path)));
    let items_are = at(&here);
    assert!(items_are.iter().all(Option::is_some));
    let mut moved = done(move_to(&here.each_ref().map(String::as_str), &to));
    for (old, new) in [(&there, &here), (&here, &there), (&there, &here)] {
        moved = done(FileOp::MoveBack { items: undo(&moved) });
        assert_eq!((at(old), at(new)), ([None, None], items_are));
        assert_eq!(read(&format!(r"{}\song.txt", new[1])), "a song");
    }
}

/// What Undo does after items were put in a new folder: they come out, and the folder, empty then, goes to the Recycle Bin.
#[test]
fn a_new_folder_of_items_goes_once_they_are_back() {
    let folder = Folder::new("gather");
    let (note, song) = (
        folder.file("note.txt", "a note"),
        folder.file(r"album\song.txt", "a song"),
    );
    let new = folder.folder("New folder");
    let items = done(move_to(&[&note, &folder.path("album")], &new));
    assert_eq!((items.len(), names(&new)), (2, vec!["album".into(), "note.txt".into()]));
    done(FileOp::MoveBack { items: undo(&items) });
    assert_eq!(names(&new), Vec::<String>::new());
    done(emptied(&new));
    assert_eq!(names(&folder.path("")), ["album", "note.txt"]);
    assert_eq!((read(&note), read(&song)), ("a note".into(), "a song".into()));
}

/// Everything is taken out of a folder that has one of its own name in it, and all of it is taken back: the empty folder
/// comes out of the Recycle Bin first, and has its own name last, when the one inside is out of the way again.
#[test]
fn what_came_out_of_a_folder_goes_back_into_it() {
    let folder = Folder::new("take-out");
    let song = folder.file(r"photos\photos\song.txt", "a song");
    let note = folder.file(r"photos\note.txt", "a note");
    let (photos, aside) = (folder.path("photos"), folder.path("photos (2)"));
    done(rename(&photos, "photos (2)"));
    let inside = [folder.path(r"photos (2)\photos"), folder.path(r"photos (2)\note.txt")];
    let out = done(move_to(&inside.each_ref().map(String::as_str), &folder.path("")));
    assert_eq!(names(&folder.path("")), ["note.txt", "photos", "photos (2)"]);
    assert_eq!(names(&photos), ["song.txt"]);
    let gone = done(emptied(&aside));
    assert_eq!(names(&folder.path("")), ["note.txt", "photos"]);

    done(restore(undo(&gone)));
    done(FileOp::MoveBack { items: undo(&out) });
    done(rename(&aside, "photos"));
    assert_eq!(names(&folder.path("")), ["photos"]);
    assert_eq!(names(&photos), ["note.txt", "photos"]);
    assert_eq!((read(&note), read(&song)), ("a note".into(), "a song".into()));
}

/// As above where no Recycle Bin kept the folder: the move back makes it again. A comment goes along that is kept in a file
/// beside its item, as on a drive that has no other place for it. A read-only file's is kept so on every drive.
#[test]
fn a_move_back_makes_a_folder_that_is_gone() {
    let folder = Folder::new("take-out-gone");
    let note = folder.file(r"photos\note.txt", "a note");
    let song = folder.file(r"photos\album\song.txt", "a song");
    let mut only_read = fs::metadata(&note).expect("the file is there").permissions();
    only_read.set_readonly(true);
    fs::set_permissions(&note, only_read).expect("the file can be made read-only");
    let comment = Change::Comment(Some("the best one".into()));
    let marked = marks::set_many(vec![(note.clone(), comment)]);
    assert!(matches!(marked[0].after, Ok((_, Home::Beside))), "{marked:?}");

    let out = done(move_to(&[&note, &folder.path(r"photos\album")], &folder.path("")));
    fs::remove_dir_all(folder.path("photos")).expect("the folder can go");
    done(FileOp::MoveBack { items: undo(&out) });
    assert_eq!(names(&folder.path("photos")), [".glint-marks", "album", "note.txt"]);
    assert_eq!(marks::read(&note).comment.as_deref(), Some("the best one"));
    assert_eq!((read(&note), read(&song)), ("a note".into(), "a song".into()));
}

#[test]
fn a_move_back_makes_no_folder_when_an_item_is_missing() {
    let folder = Folder::new("move-back-missing");
    let (note, gone) = (folder.file("note.txt", "a note"), folder.path("gone.txt"));
    let items = vec![
        back(note, folder.path(r"photos\note.txt")),
        back(gone, folder.path(r"photos\gone.txt")),
    ];
    assert!(run(FileOp::MoveBack { items }).is_err());
    assert_eq!(names(&folder.path("")), ["note.txt"]);
}

/// A folder goes into one of its name that is there, and so does one inside it. What went in is told one by one, so taking
/// that back leaves what was there before.
#[test]
fn what_goes_into_a_folder_that_was_there_is_told_one_by_one() {
    for moving in [true, false] {
        let folder = Folder::new("merge");
        for older in [r"2024\old.txt", r"2024\jan\old.txt"] {
            folder.file(older, "old");
        }
        let news = ["new.txt", r"jan\new.txt", r"feb\new.txt"].map(|name| format!(r"photos\2024\{name}"));
        let news = news.map(|name| folder.file(&name, "new"));
        let sources = [&*folder.path(r"photos\2024")];
        let there = folder.path("");
        let items = done(if moving {
            move_to(&sources, &there)
        } else {
            copy(&sources, &there)
        });
        let went = |name: &str| {
            let to = folder.path(&format!(r"2024\{name}"));
            (folder.path(&format!(r"photos\2024\{name}")), Some(to))
        };
        assert_eq!(items, [went("feb"), went(r"jan\new.txt"), went("new.txt")]);
        if moving {
            assert_eq!(names(&folder.path("photos")), Vec::<String>::new());
            done(FileOp::MoveBack { items: undo(&items) });
        } else {
            let copies: Vec<&str> = items.iter().filter_map(|(_, to)| to.as_deref()).collect();
            done(delete(&copies));
        }
        assert_eq!(names(&folder.path("2024")), ["jan", "old.txt"]);
        assert_eq!(names(&folder.path(r"2024\jan")), ["old.txt"]);
        assert_eq!(news.map(|path| read(&path)), ["new", "new", "new"]);
    }
}

/// One folder goes into one of its name in one place and is new in another: what went in is told one by one only where
/// taking the whole folder back would take what was there before.
#[test]
fn a_folder_copied_into_several_is_told_one_by_one_only_where_one_of_its_name_was() {
    let folder = Folder::new("merge-one");
    folder.file(r"a\PHOTOS\old.txt", "old");
    folder.folder("b");
    folder.file(r"photos\new.txt", "new");
    let photos = folder.path("photos");
    let items = [r"a\photos", r"b\photos"].map(|to| back(&photos, folder.path(to)));
    let items = done(FileOp::CopyInto { items: items.into() });
    let mut copies: Vec<&str> = items.iter().filter_map(|(_, to)| to.as_deref()).collect();
    copies.sort_unstable();
    let expected = [r"a\photos\new.txt", r"b\photos"].map(|to| folder.path(to).to_lowercase());
    assert_eq!(copies.iter().map(|to| to.to_lowercase()).collect::<Vec<_>>(), expected);
    done(delete(&copies));
    assert_eq!(names(&folder.path(r"a\PHOTOS")), ["old.txt"]);
    assert_eq!(names(&folder.path("b")), Vec::<String>::new());
}

#[test]
fn a_move_into_the_same_folder_does_nothing() {
    let folder = Folder::new("move-nowhere");
    let note = folder.file("note.txt", "a note");
    assert_eq!(done(move_to(&[&note], &folder.path(""))), []);
    assert_eq!(names(&folder.path("")), ["note.txt"]);
    assert_eq!(read(&note), "a note");
}

#[test]
fn renames_an_item() {
    let folder = Folder::new("rename");
    let note = folder.file("note.txt", "a note");
    let mut path = note.clone();
    // The second new name differs from the first only in case, and the third is the old one.
    for name in ["new.txt", "NEW.txt", "note.txt"] {
        let new = folder.path(name);
        assert_eq!(done(rename(&path, name)), [(path, Some(new.clone()))]);
        assert_eq!(names(&folder.path("")), [name]);
        path = new;
    }
    assert_eq!(read(&note), "a note");
}

/// A USB stick keeps no streams, so what is copied or moved there leaves its marks behind unless Glint takes them along, and
/// Windows asks about each file that has some, where nobody answers in a test. Such a drive also takes a name in another case
/// for the one that is there. No PC that builds Glint has one, so this runs by hand, or in Windows Sandbox.
#[test]
#[ignore = "GLINT_PLAIN_DRIVE has to be a folder on a drive with exFAT or FAT32"]
fn marks_go_along_to_a_drive_without_streams_and_back() {
    let drive = std::env::var_os("GLINT_PLAIN_DRIVE").expect("the folder on such a drive");
    let (here, there) = (Folder::new("plain"), Folder::on(Path::new(&drive), "plain"));
    let label = |path: &str, label: &str| {
        let red = marks::Marks {
            label: Some(label.into()),
            comment: Some(format!("{label} it is")),
            ..Default::default()
        };
        let outcomes = marks::set_many(vec![(path.into(), Change::Put(red))]);
        assert!(outcomes.iter().all(|outcome| outcome.after.is_ok()), "{outcomes:?}");
    };
    let labels = |folder: &Folder, names: &[&str]| -> Vec<Option<String>> {
        names.iter().map(|name| marks::read(&folder.path(name)).label).collect()
    };
    let expected = |labels: &[Option<&str>]| -> Vec<Option<String>> {
        labels.iter().map(|label| label.map(str::to_owned)).collect()
    };
    let inside = [r"album\a.txt", r"album\b.txt", r"album\disc\c.txt", "album", "note.txt"];
    let colors = [Some("Red"), None, Some("Blue"), Some("Green"), Some("Red")];
    for (name, color) in inside.into_iter().zip(colors) {
        if name != "album" {
            here.file(name, "text");
        }
        if let Some(color) = color {
            label(&here.path(name), color);
        }
    }
    let both = [here.path("album"), here.path("note.txt")];
    let both = both.each_ref().map(String::as_str);

    assert_eq!(done(copy(&both, &there.folder("copied"))).len(), 2);
    let copied = inside.map(|name| format!(r"copied\{name}"));
    let copied = copied.each_ref().map(String::as_str);
    assert_eq!(labels(&there, &copied), expected(&colors), "copied");
    assert_eq!(labels(&here, &inside), expected(&colors), "the originals keep theirs");

    assert_eq!(done(move_to(&both, &there.folder("moved"))).len(), 2);
    let moved = inside.map(|name| format!(r"moved\{name}"));
    let moved = moved.each_ref().map(String::as_str);
    assert_eq!(labels(&there, &moved), expected(&colors), "moved");
    assert_eq!(names(&here.path("")), Vec::<String>::new());

    let back = [there.path(moved[3]), there.path(moved[4])];
    done(move_to(&back.each_ref().map(String::as_str), &here.path("")));
    assert_eq!(labels(&here, &inside), expected(&colors), "and back");

    let note = there.path(copied[4]);
    done(rename(&note, "NOTE.txt"));
    assert_eq!(names(&there.path("copied")), [".glint-marks", "NOTE.txt", "album"]);
}

#[test]
fn recycles_items_and_restores_them() {
    let folder = Folder::new("restore");
    let (note, album) = (folder.file("note.txt", "a note"), folder.path("album"));
    let song = folder.file(r"album\song.txt", "a song");
    let items = done(delete(&[&note, &album]));
    let [(from_album, Some(in_bin_album)), (from_note, Some(in_bin_note))] = &items[..] else {
        panic!("{items:?}")
    };
    assert_eq!((from_album, from_note), (&album, &note));
    assert_eq!(names(&folder.path("")), Vec::<String>::new());
    assert_eq!(read(in_bin_note), "a note");
    assert_eq!(read(&format!(r"{in_bin_album}\song.txt")), "a song");
    assert_eq!(folder.records().len(), 2);

    let restored = done(restore(undo(&items)));
    let mut expected = [
        (in_bin_album.clone(), Some(album)),
        (in_bin_note.clone(), Some(note.clone())),
    ];
    expected.sort();
    assert_eq!(restored, expected);
    assert_eq!((read(&note), read(&song)), ("a note".into(), "a song".into()));
    assert!(!Path::new(in_bin_album).exists() && !Path::new(in_bin_note).exists());
    assert_eq!(folder.records(), Vec::<PathBuf>::new());
}

/// As Undo and Redo do it: what came back is recycled again, and it is the same items each time.
#[test]
fn restored_items_are_recycled_again_and_come_back_again() {
    let folder = Folder::new("recycle-again");
    let items = [folder.file("note.txt", "a note"), folder.path("album")];
    let song = folder.file(r"album\song.txt", "a song");
    let now = || items.each_ref().map(|path| fsx::fingerprint(Path::new(path)));
    let items_are = now();
    assert!(items_are.iter().all(Option::is_some));
    for _ in 0..3 {
        let recycled = done(delete(&items.each_ref().map(String::as_str)));
        assert_eq!((now(), folder.records().len()), ([None, None], 2));
        done(restore(undo(&recycled)));
        assert_eq!((now(), folder.records().len()), (items_are, 0));
        assert_eq!((read(&items[0]), read(&song)), ("a note".into(), "a song".into()));
    }
}

/// A folder that comes back goes into one of its name that was made meanwhile, and so does one inside it. What came
/// back is told one by one, so recycling that again leaves what was there, and it can come back once more.
#[test]
fn what_is_restored_into_a_folder_that_is_there_is_told_one_by_one() {
    let folder = Folder::new("restore-merge");
    let (album, both) = (folder.path("album"), folder.path(r"album\both"));
    let old = ["alone", r"both\old.txt", "old.txt"].map(|name| format!(r"{album}\{name}"));
    for name in [r"album\alone\old.txt", r"album\both\old.txt", r"album\old.txt"] {
        folder.file(name, "old");
    }
    let mut recycled = done(delete(&[&album]));
    for name in [r"album\both\new.txt", r"album\new.txt"] {
        folder.file(name, "new");
    }
    for _ in 0..2 {
        let restored = done(restore(undo(&recycled)));
        // The Recycle Bin had nothing but the folder at first.
        let was_in_bin = |path: &String| recycled.iter().any(|(_, in_bin)| in_bin.as_ref() == Some(path));
        assert!(restored.iter().all(|(from, _)| was_in_bin(from)), "{restored:?}");
        let mut back: Vec<&str> = restored.iter().filter_map(|(_, to)| to.as_deref()).collect();
        back.sort_unstable();
        assert_eq!(back, old);
        assert_eq!(names(&album), ["alone", "both", "new.txt", "old.txt"]);
        assert_eq!(names(&both), ["new.txt", "old.txt"]);
        assert_eq!(folder.records(), Vec::<PathBuf>::new());

        recycled = done(delete(&back));
        assert_eq!(names(&album), ["both", "new.txt"]);
        assert_eq!(names(&both), ["new.txt"]);
        assert_eq!(folder.records().len(), 3);
    }
}

/// Nothing goes into the folder that is there, and the Recycle Bin forgets the empty one.
#[test]
fn an_empty_folder_restored_into_one_that_is_there_leaves_the_recycle_bin() {
    let folder = Folder::new("restore-empty");
    let album = folder.folder("album");
    let recycled = done(delete(&[&album]));
    folder.file(r"album\new.txt", "new");
    assert_eq!(done(restore(undo(&recycled))), Vec::<Item>::new());
    assert_eq!(names(&album), ["new.txt"]);
    assert_eq!(folder.records(), Vec::<PathBuf>::new());
}

/// Windows brings back a file, the folder it was in and another folder of that name, all at once. That folder wasn't
/// there without them, so recycling what came back leaves nothing of it.
#[test]
fn a_folder_that_only_a_restore_brings_is_told_whole() {
    let folder = Folder::new("restore-together");
    // Windows recycles a web page and the folder of one's files, and so it restores them too.
    folder.file("album.htm", "a page");
    let (album, song) = (
        folder.path("album_files"),
        folder.file(r"album_files\song.htm", "a song"),
    );
    let mut recycled = Vec::new();
    for (gone, made) in [(&song, r"album_files\note.txt"), (&album, r"album_files\new.txt")] {
        recycled.extend(done(emptied(gone)));
        folder.file(made, "made");
    }
    recycled.extend(done(emptied(&album)));
    let restored = done(restore(undo(&recycled)));
    let mut back: Vec<&str> = restored.iter().filter_map(|(_, to)| to.as_deref()).collect();
    back.sort_unstable();
    assert_eq!(back, [&album, &album, &song]);
    assert_eq!(names(&album), ["new.txt", "note.txt", "song.htm"]);
    done(delete_alone(&back));
    assert_eq!(names(&folder.path("")), ["album.htm"]);
}

/// What Glint knows of the folder goes along with it, so it has to be told of, unlike when it is moved there at first.
#[test]
fn a_folder_moved_back_into_one_that_is_there_is_told_whole() {
    let folder = Folder::new("move-back-merge");
    let (album, moved) = (folder.path("album"), folder.path(r"to\album"));
    folder.file(r"album\new.txt", "new");
    folder.file(r"to\album\old.txt", "old");
    let items = undo(&[(&album, Some(&moved))]);
    assert_eq!(done(FileOp::MoveBack { items }), [(moved, Some(album.clone()))]);
    assert_eq!(names(&album), ["new.txt", "old.txt"]);
}

/// As when a search found both and all of it is deleted.
#[test]
fn recycles_a_folder_whole_with_an_item_in_it_also_asked_for() {
    let folder = Folder::new("inside");
    let (album, song) = (folder.path("album"), folder.file(r"album\song.txt", "a song"));
    for both in [[&album, &song], [&song, &album]] {
        let items = done(delete(&both.map(String::as_str)));
        assert_eq!(items.len(), 1, "{items:?}");
        assert_eq!((&items[0].0, names(&folder.path("")).len()), (&album, 0));
        done(restore(undo(&items)));
        assert_eq!(read(&song), "a song");
    }
}

/// Windows recycles a web page and the folder of its files together.
#[test]
fn a_recycled_web_page_comes_back_with_its_files() {
    let folder = Folder::new("page");
    let (page, files) = (folder.file("page.htm", "a page"), folder.path("page_files"));
    let picture = folder.file(r"page_files\picture.txt", "a picture");
    let items = done(delete(&[&page]));
    let gone: Vec<&String> = items.iter().map(|(from, _)| from).collect();
    assert_eq!(gone, [&page, &files]);
    assert_eq!(names(&folder.path("")), Vec::<String>::new());
    done(restore(undo(&items)));
    assert_eq!((read(&page), read(&picture)), ("a page".into(), "a picture".into()));
    assert_eq!(folder.records(), Vec::<PathBuf>::new());
}

/// It would go along with the folder of its files, but none of them is in it any more.
#[test]
fn a_web_page_stays_when_the_folder_of_its_files_was_emptied() {
    let folder = Folder::new("page-emptied");
    let (page, files) = (folder.file("page.htm", "a page"), folder.path("page_files"));
    let picture = folder.file(r"page_files\picture.txt", "a picture");
    let out = done(move_to(&[&picture], &folder.path("")));
    let gone = done(emptied(&files));
    assert_eq!(names(&folder.path("")), ["page.htm", "picture.txt"]);
    done(restore(undo(&gone)));
    done(FileOp::MoveBack { items: undo(&out) });
    assert_eq!(names(&folder.path("")), ["page.htm", "page_files"]);
    assert_eq!((read(&page), read(&picture)), ("a page".into(), "a picture".into()));
}

/// Only the page is in an archive when it was packed by itself, so the folder of its files has to stay.
#[test]
fn a_web_page_can_go_without_the_folder_of_its_files() {
    let folder = Folder::new("page-alone");
    let (page, note) = (folder.file("page.htm", "a page"), folder.file("note.txt", "a note"));
    folder.file(r"page_files\picture.txt", "a picture");
    let gone = done(delete_alone(&[&page, &note]));
    assert_eq!(names(&folder.path("")), ["page_files"]);
    done(restore(undo(&gone)));
    assert_eq!(names(&folder.path("")), ["note.txt", "page.htm", "page_files"]);
    assert_eq!((read(&page), read(&note)), ("a page".into(), "a note".into()));
}

/// The one that is there stays until it is said what to do with it.
#[test]
fn an_item_whose_name_is_taken_waits_and_the_rest_comes_back() {
    let folder = Folder::new("taken");
    let (note, other) = (folder.file("note.txt", "old"), folder.file("other.txt", "other"));
    let items = done(delete(&[&note, &other]));
    folder.file("note.txt", "new");
    let Err(Error::Incomplete { done, error }) = run(restore(undo(&items))) else {
        panic!("a name is taken")
    };
    let back: Vec<_> = done.iter().filter_map(|done| done.to.as_deref()).collect();
    assert_eq!(back, [Path::new(&other)]);
    let waiting: Vec<_> = error
        .taken()
        .unwrap_or_default()
        .iter()
        .map(|item| &item.name)
        .collect();
    assert_eq!(waiting, ["note.txt"]);
    assert_eq!((read(&note), read(&other)), ("new".into(), "other".into()));
    assert_eq!(folder.records().len(), 1);
}

#[test]
fn an_item_whose_name_is_taken_replaces_the_one_there_or_gets_a_number() {
    let folder = Folder::new("answers");
    let note = folder.file("note.txt", "first");
    let first = done(delete(&[&note]));
    folder.file("note.txt", "second");
    let replaced = done(FileOp::Restore {
        items: undo(&first),
        taken: Taken::Replace,
    });
    // Both are told about: the one that came back, and the one that is in the Recycle Bin for it.
    assert_eq!((replaced.len(), read(&note)), (2, "first".into()));
    let second: Vec<Item> = replaced.into_iter().filter(|(from, _)| *from == note).collect();
    assert_eq!((second.len(), folder.records().len()), (1, 1));
    let both = done(FileOp::Restore {
        items: undo(&second),
        taken: Taken::KeepBoth,
    });
    assert_eq!(both[0].1, Some(folder.path("note (2).txt")));
    assert_eq!(read(&folder.path("note (2).txt")), "second");
    assert_eq!((read(&note), folder.records().len()), ("first".into(), 0));
}

#[test]
fn restoring_makes_the_folder_again() {
    let folder = Folder::new("restore-folder");
    let note = folder.file(r"one\two\note.txt", "a note");
    let items = done(delete(&[&note]));
    fs::remove_dir_all(folder.path("one")).unwrap();
    done(restore(undo(&items)));
    assert_eq!(read(&note), "a note");
    assert_eq!(folder.records(), Vec::<PathBuf>::new());
}

#[test]
fn deletes_recycled_items_for_good() {
    let folder = Folder::new("purge");
    let (note, album) = (folder.file("note.txt", "a note"), folder.path("album"));
    folder.file(r"album\song.txt", "a song");
    let items = done(delete(&[&note, &album]));

    // Glint's Recycle Bin lists each item with its old name, its old folder and the path to delete it by.
    let Ok(Listing::Items { entries, origins, .. }) = recycle::listing(Instant::now()) else {
        panic!("the Recycle Bin is a list of items")
    };
    let mut listed: Vec<Item> = entries
        .into_iter()
        .zip(origins)
        .filter(|(_, origin)| *origin == folder.0)
        .map(|(entry, origin)| {
            (
                origin.join(&entry.name).display().to_string(),
                entry.path.map(|path| path.display().to_string()),
            )
        })
        .collect();
    listed.sort();
    assert_eq!(listed, items);

    let paths: Vec<String> = listed.into_iter().filter_map(|(_, path)| path).collect();
    let mut deleted: Vec<Item> = paths.iter().map(|path| (path.clone(), None)).collect();
    deleted.sort();
    let purge = FileOp::Purge {
        paths: paths.iter().map(PathBuf::from).collect(),
    };
    assert_eq!(done(purge), deleted);
    assert!(paths.iter().all(|path| !Path::new(path).exists()));
    assert_eq!(folder.records(), Vec::<PathBuf>::new());
}

#[test]
fn copies_moves_and_renames_names_that_are_not_unicode() {
    let folder = Folder::new("surrogates-copy");
    let (file, dir) = folder.surrogates();
    let name = |path: &Path| path.file_name().expect("the item has a name").to_os_string();
    let to = PathBuf::from(folder.folder("to"));
    let (file_copy, dir_copy) = (to.join(name(&file)), to.join(name(&dir)));
    let sources = vec![file.clone(), dir.clone()];
    let items = kept(FileOp::Copy {
        sources: sources.clone(),
        dest: to.clone(),
    });
    assert_eq!(
        items,
        [
            (file.clone(), Some(file_copy.clone())),
            (dir.clone(), Some(dir_copy.clone()))
        ]
    );
    assert_eq!(fs::read_to_string(&file_copy).unwrap(), "kept");
    assert_eq!(fs::read_to_string(dir_copy.join("inside.txt")).unwrap(), "inside");

    // To a plain name, and back to the old one, as undoing that rename does.
    let renamed = to.join("renamed.txt");
    let items = kept(FileOp::Rename {
        path: file_copy.clone(),
        name: "renamed.txt".into(),
    });
    assert_eq!(items, [(file_copy.clone(), Some(renamed.clone()))]);
    let items = kept(FileOp::Rename {
        path: renamed.clone(),
        name: name(&file),
    });
    assert_eq!(items, [(renamed, Some(file_copy.clone()))]);
    assert_eq!(fs::read_to_string(&file_copy).unwrap(), "kept");

    let moved = PathBuf::from(folder.folder("moved"));
    let (file_moved, dir_moved) = (moved.join(name(&file)), moved.join(name(&dir)));
    let items = kept(FileOp::Move { sources, dest: moved });
    assert_eq!(
        items,
        [
            (file.clone(), Some(file_moved.clone())),
            (dir.clone(), Some(dir_moved.clone()))
        ]
    );
    assert!(!file.exists() && !dir.exists());
    let items = kept(FileOp::MoveBack { items: undo(&items) });
    assert_eq!(
        items,
        [(file_moved, Some(file.clone())), (dir_moved, Some(dir.clone()))]
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "kept");
    assert_eq!(fs::read_to_string(dir.join("inside.txt")).unwrap(), "inside");
}

#[test]
fn recycles_restores_and_deletes_names_that_are_not_unicode() {
    let folder = Folder::new("surrogates-recycle");
    let (file, dir) = folder.surrogates();
    let recycle = || FileOp::Delete {
        paths: vec![file.clone(), dir.clone()],
        how: Deleting::ToRecycleBin,
        confirm: Confirmation::Skip,
    };
    let items = kept(recycle());
    let [(from_file, Some(bin_file)), (from_dir, Some(bin_dir))] = &items[..] else {
        panic!("{items:?}")
    };
    assert_eq!((from_file, from_dir), (&file, &dir));
    assert!(!file.exists() && !dir.exists());
    assert_eq!(fs::read_to_string(bin_file).unwrap(), "kept");
    assert_eq!(fs::read_to_string(bin_dir.join("inside.txt")).unwrap(), "inside");
    assert_eq!(folder.records().len(), 2);

    let mut restored = vec![
        (bin_file.clone(), Some(file.clone())),
        (bin_dir.clone(), Some(dir.clone())),
    ];
    restored.sort();
    assert_eq!(kept(restore(undo(&items))), restored);
    assert_eq!(fs::read_to_string(&file).unwrap(), "kept");
    assert_eq!(fs::read_to_string(dir.join("inside.txt")).unwrap(), "inside");
    assert_eq!(folder.records(), Vec::<PathBuf>::new());

    // Glint's Recycle Bin lists each with the name and the folder it had, and deletes it for good by its path there.
    let items = kept(recycle());
    let Ok(Listing::Items { entries, origins, .. }) = recycle::listing(Instant::now()) else {
        panic!("the Recycle Bin is a list of items")
    };
    let mut listed: Vec<Kept> = entries
        .into_iter()
        .zip(origins)
        .filter(|(_, origin)| *origin == folder.0)
        .map(|(entry, origin)| (origin.join(&entry.name), entry.path))
        .collect();
    listed.sort();
    assert_eq!(listed, items);
    let paths: Vec<PathBuf> = listed.into_iter().filter_map(|(_, path)| path).collect();
    let mut deleted: Vec<Kept> = paths.iter().map(|path| (path.clone(), None)).collect();
    deleted.sort();
    assert_eq!(kept(FileOp::Purge { paths: paths.clone() }), deleted);
    assert!(paths.iter().all(|path| !path.exists()));
    assert_eq!(folder.records(), Vec::<PathBuf>::new());
}

#[test]
fn a_missing_item_stops_the_whole_operation() {
    let folder = Folder::new("missing");
    let (note, missing) = (folder.file("note.txt", "a note"), folder.path("missing"));
    let to = folder.folder("to");
    let both = [note.as_str(), missing.as_str()];
    let items = || both.map(|path| back(path, path.replace(&folder.path(""), &folder.path(r"to\"))));
    for (name, op) in [
        ("copy", copy(&both, &to)),
        ("copy to a missing folder", copy(&[&note], &missing)),
        ("copy under a new name", FileOp::CopyInto { items: items().into() }),
        ("move", move_to(&both, &to)),
        ("move to a missing folder", move_to(&[&note], &missing)),
        ("move back", FileOp::MoveBack { items: items().into() }),
        ("rename", rename(&missing, "new.txt")),
        ("delete", delete(&both)),
        ("restore", restore(items().into())),
        ("delete for good", FileOp::Purge { paths: paths(&both) }),
    ] {
        let error = run(op).unwrap_err();
        assert!(
            matches!(&error, Error::Item { path, .. } if *path == missing),
            "{name}: {error:?}"
        );
    }
    assert_eq!(names(&folder.path("")), ["note.txt", "to"]);
    assert_eq!(names(&to), Vec::<String>::new());
    assert_eq!(read(&note), "a note");
    assert_eq!(folder.records(), Vec::<PathBuf>::new());
}

/// Every operation that would change the item at `item` or add something to its folder, and a name for each. `file` and
/// `to` are a normal file and folder.
fn changes(item: &str, file: &str, to: &str) -> Vec<(&'static str, FileOp)> {
    let (folder, _) = item.rsplit_once('\\').expect("a path has a folder");
    let into = || {
        vec![Back {
            path: file.into(),
            folder: folder.into(),
            name: "new.txt".into(),
        }]
    };
    let out = || vec![back(item, format!(r"{to}\new.txt"))];
    vec![
        ("copy in", copy(&[file], folder)),
        ("copy in under a new name", FileOp::CopyInto { items: into() }),
        ("sync in", FileOp::Sync { items: into() }),
        ("move in", move_to(&[file], folder)),
        ("move out", move_to(&[item], to)),
        ("move back in", FileOp::MoveBack { items: into() }),
        ("move back out", FileOp::MoveBack { items: out() }),
        ("rename", rename(item, "new.txt")),
        ("delete", delete(&[item])),
        ("restore in", restore(into())),
        ("restore out", restore(out())),
        ("delete for good", FileOp::Purge { paths: paths(&[item]) }),
    ]
}

#[test]
fn archives_cannot_be_changed() {
    let folder = Folder::new("archive");
    let (note, archive) = (folder.file("note.txt", "a note"), folder.path("archive.zip"));
    let to = folder.folder("to");
    let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("item.txt", options).unwrap();
    zip.write_all(b"an item").unwrap();
    zip.finish().unwrap();
    let before = fs::read(&archive).unwrap();

    let item = format!(r"{archive}\item.txt");
    let mut refused = changes(&item, &note, &to);
    // Glint extracts an item before copying it out, so Windows' copy engine never reads an archive.
    let items = vec![back(&item, folder.path(r"to\new.txt"))];
    refused.push(("copy out", copy(&[&item], &to)));
    refused.push(("copy out under a new name", FileOp::CopyInto { items }));
    for (name, op) in refused {
        let error = run(op).unwrap_err();
        assert!(
            matches!(error, Error::Fsx(fsx::Error::ReadOnlyArchive)),
            "{name}: {error:?}"
        );
    }
    assert_eq!(fs::read(&archive).unwrap(), before);
    assert_eq!(read(&note), "a note");
    assert_eq!(names(&to), Vec::<String>::new());

    // The archive itself is a normal file.
    let new = folder.path(r"to\archive.zip");
    assert_eq!(done(copy(&[&archive], &to)), [(archive, Some(new.clone()))]);
    assert_eq!(fs::read(new).unwrap(), before);
}

#[test]
fn what_a_server_shares_cannot_be_changed() {
    let folder = Folder::new("share");
    let (note, to) = (folder.file("note.txt", "a note"), folder.folder("to"));
    // Only the paths are checked, so no server has to answer.
    let refused = changes(r"\\no such server.invalid\photos", &note, &to);
    // What is restored comes out of a Recycle Bin, which a server's list of shares doesn't have.
    for (name, op) in refused.into_iter().filter(|(name, _)| *name != "restore out") {
        let error = run(op).unwrap_err();
        assert!(
            matches!(&error, Error::Fsx(fsx::Error::OnlyOnServer(server)) if server == "no such server.invalid"),
            "{name}: {error:?}"
        );
    }
    let made = fsx::create_numbered(r"\\no such server.invalid", "New folder", fsx::NewItem::Folder).unwrap_err();
    assert!(matches!(made, fsx::Error::OnlyOnServer(_)), "{made:?}");
    assert_eq!(read(&note), "a note");
    assert_eq!(names(&to), Vec::<String>::new());
}

#[test]
fn shadow_copies_cannot_be_changed() {
    let folder = Folder::new("shadow");
    let (note, to) = (folder.file("note.txt", "a note"), folder.folder("to"));
    // Only the path is checked, so this shadow copy doesn't have to exist.
    let item = r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy999\Users\item.txt";
    for (name, op) in changes(item, &note, &to) {
        let error = run(op).unwrap_err();
        assert!(matches!(error, Error::ReadOnlyShadowCopy), "{name}: {error:?}");
    }
    assert_eq!(read(&note), "a note");
    assert_eq!(names(&to), Vec::<String>::new());
}
