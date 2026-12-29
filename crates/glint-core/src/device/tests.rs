//! With a folder that stands for a phone ([`StagedDevice`]).

use super::*;
use crate::archive::extract::testing::Scratch;
use crate::archive::{ExtractPurpose, Failure};
use crate::fsx::ListKind;
use crate::host::async_runtime::block_on;
use crate::shell::{Back, Confirmation, Deleting, Error, FileOp, Performed};
use glint_model::paths::into_text;
use glint_win::shell::device::stage::StagedDevice;
use std::fs;

/// A phone with a storage, and a folder of the test's own on the disk.
struct Phone {
    device: StagedDevice,
    /// By the temp folder's path, which can have an 8.3 name in it: C:\Users\RUNNER~1.
    disk: PathBuf,
    /// Where the storage is.
    storage: PathBuf,
    _scratch: Scratch,
}

impl Phone {
    /// One called `name`, whose storage has `files`, each with its name in it.
    fn with(name: &str, files: &[&str]) -> Self {
        let scratch = Scratch::new(name);
        let (storage, disk) = (scratch.join("phone\\Internal"), scratch.join("disk"));
        fs::create_dir_all(&disk).unwrap();
        for file in files {
            let file = storage.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, file.file_name().unwrap().as_encoded_bytes()).unwrap();
        }
        Phone {
            device: StagedDevice::plug_in(name, &scratch.join("phone")),
            disk,
            storage,
            _scratch: scratch,
        }
    }

    /// The path that Glint has for `path` in the storage.
    fn at(&self, path: &str) -> PathBuf {
        self.device.path().join("Internal").join(path)
    }

    /// The path that Windows has for `path` in the folder on the disk, with long names.
    fn on_disk(&self, path: &str) -> PathBuf {
        let long = fs::canonicalize(&self.disk).unwrap();
        Path::new(long.to_str().unwrap().trim_start_matches(r"\\?\")).join(path)
    }

    /// The names of what the folder `path` of the storage has.
    fn list(&self, path: &str) -> Vec<String> {
        let Ok(Listing::Folder { entries, .. }) = listing(&into_text(self.at(path)), Instant::now()) else {
            panic!("{path} is listed");
        };
        entries.into_iter().map(|entry| into_text(entry.name)).collect()
    }
}

/// Does `op` without a question.
fn done(op: FileOp) -> Performed {
    let performed = file_op(0, op).unwrap();
    assert!(performed.completed);
    performed
}

/// Where the items of `performed` went.
fn went(performed: &Performed) -> Vec<&Path> {
    performed.items.iter().filter_map(|done| done.to.as_deref()).collect()
}

#[test]
fn a_folder_is_listed_and_one_that_is_gone_is_told_apart() {
    let phone = Phone::with("Listed", &["DCIM\\b.jpg", "DCIM\\sub\\c.jpg", "DCIM\\a.jpg"]);
    let text = into_text(phone.at("DCIM"));
    let Ok(Listing::Folder { entries, path, .. }) = listing(&text, Instant::now()) else {
        panic!("it is listed");
    };
    let facts: Vec<_> = entries.iter().map(|e| (into_text(&e.name), e.dir, e.size)).collect();
    let expected = [("sub", true, 0), ("a.jpg", false, 5), ("b.jpg", false, 5)];
    assert_eq!(facts, expected.map(|(name, dir, size)| (name.to_owned(), dir, size)));
    assert!(entries.iter().all(|entry| entry.attrs & attr::ON_DEVICE != 0));
    assert_eq!(path, text);

    for gone in [
        into_text(phone.at("DCIM\\none")),
        r"shell:Devices\Nobody's\DCIM".to_owned(),
    ] {
        let error = listing(&gone, Instant::now()).expect_err("nothing is there");
        assert_eq!(error.kind, ListKind::Gone, "{gone}: {}", error.message);
    }
}

/// The name that File Explorer copies as a path needs a real device, so only its address box is tried.
#[test]
fn what_file_explorer_writes_opens_by_the_path_that_glint_has() {
    let phone = Phone::with("Written", &["DCIM\\a.jpg"]);
    let resolve = |text: &str| block_on(fsx::resolve_path(text.to_owned()));
    let folder = resolve(r"This PC\Written\Internal\DCIM\").unwrap();
    assert_eq!((folder.path, folder.dir), (into_text(phone.at("DCIM")), true));
    let photo = resolve("\"This PC\\Written\\Internal\\DCIM\\a.jpg\"").unwrap();
    assert_eq!((photo.path, photo.dir), (into_text(phone.at("DCIM\\a.jpg")), false));
    let none = r"This PC\Nobody's\DCIM";
    let error = resolve(none).expect_err("no phone is called that");
    assert!(
        matches!(&error, fsx::Error::NotFound(path) if path == none),
        "{error:?}"
    );

    let peek = |text: &str| block_on(fsx::peek_path(text.to_owned()));
    assert_eq!(
        peek(r"This PC\Written\Internal"),
        Some(into_text(phone.at("").components().collect::<PathBuf>()))
    );
    assert_eq!(peek(none), None);
}

#[test]
fn a_copy_to_look_at_is_made_once_for_a_file_as_it_is() {
    let phone = Phone::with("Looked at", &["notes.txt"]);
    let path = into_text(phone.at("notes.txt"));
    let first = copy_of(&path, ExtractPurpose::Preview).unwrap();
    assert_eq!(fs::read(&first).unwrap(), b"notes.txt");
    assert!(fs::metadata(&first).unwrap().permissions().readonly());
    assert_eq!(copy_of(&path, ExtractPurpose::Open).unwrap(), first);
    assert_eq!(head_of(&path, 5).unwrap(), (b"notes".to_vec(), true));

    fs::write(phone.storage.join("notes.txt"), "changed since").unwrap();
    let second = copy_of(&path, ExtractPurpose::Open).unwrap();
    assert_eq!(fs::read(&second).unwrap(), b"changed since");
    let is_ours = extract::is_ours(Path::new(&second));
    assert!(is_ours, "{second} goes into Windows' recent items");
    let gone = copy_of(&into_text(phone.at("none.txt")), ExtractPurpose::Preview);
    assert!(matches!(gone, Err(Failure::NotFound)), "{gone:?}");
}

/// For a program that is handed them.
#[test]
fn files_are_copied_for_a_program_under_their_names() {
    let phone = Phone::with("Handed over", &["DCIM\\1.jpg", "DCIM\\2.jpg"]);
    let paths = ["DCIM\\1.jpg", "DCIM\\2.jpg"].map(|file| into_text(phone.at(file)));
    let staged = stage(&paths, &phone.disk).unwrap();
    let copies = ["1.jpg", "2.jpg"].map(|file| into_text(phone.disk.join(file)));
    assert_eq!((staged.folder, staged.paths), (into_text(&phone.disk), copies.to_vec()));
    assert_eq!(fs::read(phone.disk.join("2.jpg")).unwrap(), b"2.jpg");
    assert!(stage(&[into_text(phone.at("none.jpg"))], &phone.disk).is_err());
}

#[test]
fn items_go_from_the_phone_to_the_disk_and_back() {
    let phone = Phone::with("Copied", &["trip\\1.jpg", "trip\\more\\2.jpg"]);
    let copied = done(FileOp::Copy {
        sources: vec![phone.at("trip")],
        dest: phone.disk.clone(),
    });
    assert_eq!(went(&copied), [phone.on_disk("trip")]);
    assert_eq!(fs::read(phone.disk.join("trip\\more\\2.jpg")).unwrap(), b"2.jpg");

    // Into the one that is there now: Undo must not take that away.
    fs::remove_file(phone.disk.join("trip\\more\\2.jpg")).unwrap();
    fs::remove_file(phone.disk.join("trip\\1.jpg")).unwrap();
    fs::write(phone.disk.join("trip\\mine.txt"), "").unwrap();
    let merged = done(FileOp::Copy {
        sources: vec![phone.at("trip")],
        dest: phone.disk.clone(),
    });
    let mut each = went(&merged);
    each.sort_unstable();
    assert_eq!(each, [phone.on_disk("trip\\1.jpg"), phone.on_disk("trip\\more\\2.jpg")]);

    // Windows would ask about the files that the phone has too.
    fs::remove_dir_all(phone.storage.join("trip")).unwrap();
    let sent = done(FileOp::Move {
        sources: vec![phone.disk.join("trip")],
        dest: phone.at(""),
    });
    assert_eq!(sent.items.len(), 1);
    assert!(!phone.disk.join("trip").exists());
    assert_eq!(phone.list("trip"), ["more", "1.jpg", "mine.txt"]);
}

/// Windows' own move of a folder there deletes it without having copied what is in it.
#[test]
fn a_folder_that_moves_on_the_phone_takes_all_that_is_in_it() {
    let phone = Phone::with("Moved", &["trip\\1.jpg", "trip\\more\\2.jpg", "kept\\3.jpg"]);
    let moved = done(FileOp::Move {
        sources: vec![phone.at("trip")],
        dest: phone.at("kept"),
    });
    assert_eq!(went(&moved), [phone.at("kept\\trip")]);
    assert_eq!(moved.items[0].from, phone.at("trip"));
    assert!(!phone.storage.join("trip").exists());
    assert_eq!(phone.list("kept\\trip"), ["more", "1.jpg"]);
    assert_eq!(
        fs::read(phone.storage.join("kept\\trip\\more\\2.jpg")).unwrap(),
        b"2.jpg"
    );

    // A copy next to the original has a name of its own.
    let again = done(FileOp::Copy {
        sources: vec![phone.at("kept\\3.jpg")],
        dest: phone.at("kept"),
    });
    let copy = went(&again)[0].file_name().unwrap().to_owned();
    assert_ne!(copy, "3.jpg");
    assert_eq!(phone.list("kept").len(), 3);
    let into = Back {
        path: phone.at("kept\\3.jpg"),
        folder: phone.at(""),
        name: "4.jpg".into(),
    };
    done(FileOp::CopyInto { items: vec![into] });
    assert_eq!(fs::read(phone.storage.join("4.jpg")).unwrap(), b"3.jpg");
}

#[test]
fn what_did_not_arrive_stays_with_the_folders_it_is_in() {
    let phone = Phone::with(
        "Stays",
        &["trip\\1.jpg", "trip\\a\\2.jpg", "trip\\a\\3.jpg", "trip\\b\\4.jpg"],
    );
    let copied = |paths: &[&str]| {
        let (top, paths) = (
            phone.at("trip"),
            paths.iter().map(|path| phone.at(path)).collect::<Vec<_>>(),
        );
        let looked = in_sta(move || {
            let copies = paths
                .iter()
                .map(|path| (lowercase(path.as_os_str()), Path::new("copy")));
            transfer::arrived(&top, &copies.collect())
        });
        let mut left = looked.unwrap();
        left.sort_unstable();
        left
    };
    let all = [
        "trip",
        "trip\\1.jpg",
        "trip\\a",
        "trip\\a\\2.jpg",
        "trip\\a\\3.jpg",
        "trip\\b",
        "trip\\b\\4.jpg",
    ];
    assert_eq!(copied(&all), [phone.at("trip")]);
    let without_one: Vec<&str> = all.into_iter().filter(|path| *path != "trip\\a\\3.jpg").collect();
    let gone = ["trip\\1.jpg", "trip\\a\\2.jpg", "trip\\b"].map(|path| phone.at(path));
    assert_eq!(copied(&without_one), gone);
    assert_eq!(copied(&["trip"]), Vec::<PathBuf>::new());
}

#[test]
fn an_item_is_made_renamed_and_deleted_there() {
    let phone = Phone::with("Edited", &["a.txt", "b.txt"]);
    let make = |item| create_numbered(&phone.at(""), "New".as_ref(), item, b"pasted".to_vec()).unwrap();
    assert_eq!(make(NewItem::Folder), phone.at("New"));
    assert_eq!(make(NewItem::Folder), phone.at("New (2)"));
    assert_eq!(make(NewItem::File), phone.at("New (3)"));
    assert_eq!(fs::read(phone.storage.join("New (3)")).unwrap(), b"pasted");

    let rename = |name: &str| FileOp::Rename {
        path: phone.at("a.txt"),
        name: name.into(),
    };
    let taken = file_op(0, rename("B.txt"));
    assert!(
        matches!(&taken, Err(Error::NameTaken(name)) if name == "B.txt"),
        "{taken:?}"
    );
    assert_eq!(went(&done(rename("A.txt"))), [phone.at("A.txt")]);

    let gone = done(FileOp::Delete {
        paths: vec![phone.at("A.txt"), phone.at("New")],
        how: Deleting::ForGood,
        confirm: Confirmation::Skip,
    });
    assert_eq!(gone.items.len(), 2);
    assert_eq!(phone.list(""), ["New (2)", "b.txt", "New (3)"]);
}
