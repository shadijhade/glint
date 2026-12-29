//! Headless tests of phones in the explorer: how they come and go, and what is done with what is on them.

use super::actions_tests::{Harness, harness};
use super::fake::*;
use super::types::Late;
use super::*;
use crate::testing;
use glint_core::shell::ClipboardMode;
use glint_model::archives::CompressFormat;
use glint_model::entries::{FileEntry, attr};
use gpui_kit::TestAppContext;
use std::path::{Path, PathBuf};
use std::time::Duration;

const PHONE: &str = "shell:Devices\\Pixel 8";
const STORAGE: &str = "shell:Devices\\Pixel 8\\Storage";
const DCIM: &str = "shell:Devices\\Pixel 8\\Storage\\DCIM";
const PHOTO: &str = "shell:Devices\\Pixel 8\\Storage\\DCIM\\photo.jpg";
const ONE: &str = "C:\\a\\one.txt";

/// `entry` as the lists of a phone have it.
fn on_phone(mut entry: FileEntry) -> FileEntry {
    entry.attrs |= attr::ON_DEVICE;
    entry
}

fn drive(path: &str, kind: DriveKind) -> Drive {
    Drive {
        path: path.into(),
        label: String::new(),
        kind,
        fs: String::new(),
        total: 100,
        free: 50,
    }
}

fn phone() -> Drive {
    drive(PHONE, DriveKind::Device)
}

/// A PC with a drive and a phone, which has a photo in its only storage.
fn with_a_phone(cx: &mut TestAppContext) -> Harness {
    let h = harness(cx);
    h.disk.folder(PHONE, vec![on_phone(folder(PHONE, "Storage"))]);
    h.disk.folder(STORAGE, vec![on_phone(folder(STORAGE, "DCIM"))]);
    h.disk.folder(DCIM, vec![on_phone(file(DCIM, "photo.jpg", 10, 1))]);
    h.disk.set_drives(vec![drive("C:\\", DriveKind::Fixed), phone()]);
    h.run(cx, |e, cx| e.refresh_drives(cx).detach());
    h
}

fn names(of: &[&str]) -> Vec<String> {
    of.iter().map(ToString::to_string).collect()
}

fn paths(of: &[&str]) -> Vec<PathBuf> {
    of.iter().map(PathBuf::from).collect()
}

/// What was said since the last time this was asked.
fn heard(h: &Harness) -> (Vec<Notice>, Vec<OpNotice>) {
    let heard = (h.notices(), h.operations());
    h.event_log().borrow_mut().clear();
    heard
}

fn storages() -> Vec<Notice> {
    vec![Notice::StoragesOf {
        device: "Pixel 8".into(),
    }]
}

fn not_there() -> Vec<Notice> {
    vec![Notice::NotOnDevice {
        device: "Pixel 8".into(),
    }]
}

/// Windows takes seconds to say which phones are there, so the list of the drives doesn't wait for them.
#[gpui_kit::test]
fn a_phone_comes_after_the_drives_and_takes_its_tabs_along_when_it_goes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.folder(PHONE, vec![on_phone(folder(PHONE, "Storage"))]);
    let late = h.disk.late_drives();
    let linux = "\\\\wsl.localhost\\Ubuntu";
    h.disk
        .set_drives(vec![drive("C:\\", DriveKind::Fixed), drive(linux, DriveKind::Wsl)]);
    h.run(cx, |e, cx| e.refresh_drives(cx).detach());
    let tell = |cx: &mut TestAppContext, phones: Vec<Drive>| {
        h.event_log().borrow_mut().clear();
        late.try_send(Late::Devices(phones)).expect("the list is waiting");
        cx.run_until_parked();
        let shown = |e: &Explorer| e.drives().iter().map(|drive| drive.path.clone()).collect::<Vec<_>>();
        (h.read(cx, shown), h.events().contains(&ExplorerEvent::DrivesChanged))
    };
    assert_eq!(tell(cx, vec![phone()]), (names(&["C:\\", PHONE, linux]), true));
    assert!(!tell(cx, vec![phone()]).1, "nothing new");
    assert!(h.go(cx, PHONE));
    let tab = |e: &Explorer| e.active_tab().map(|tab| e.tab_name(&tab.location));
    assert_eq!(h.read(cx, tab).as_deref(), Some("Pixel 8"));
    assert_eq!(tell(cx, vec![]), (names(&["C:\\", linux]), true));
    assert_eq!(h.path(cx), "", "This PC");
}

#[gpui_kit::test]
fn only_windows_copies_to_or_from_a_phone_and_only_a_copy_off_it_can_be_taken_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = with_a_phone(cx);
    cx.update(|cx| crate::state::update(cx, |s| s.file_ops.copy_queue = true));
    let pasted = |cx: &mut TestAppContext, what: &str, mode: ClipboardMode, into: &str| {
        assert!(h.go(cx, into));
        h.disk.set_clipboard(&[what], mode);
        h.event_log().borrow_mut().clear();
        h.task(cx, |e, cx| e.paste(None, cx));
        assert_eq!(h.disk.queued(), [], "the queue can't reach a phone");
        match &heard(&h).1[..] {
            [OpNotice::Copied { undo, .. } | OpNotice::Moved { undo, .. }] => undo.is_some(),
            other => panic!("{other:?}"),
        }
    };
    assert!(pasted(cx, PHOTO, ClipboardMode::Copy, "C:\\b"), "off the phone");
    assert!(
        !pasted(cx, ONE, ClipboardMode::Copy, DCIM),
        "onto it, where no Recycle Bin is"
    );
    assert!(!pasted(cx, "C:\\a\\pic.jpg", ClipboardMode::Cut, DCIM));
    assert!(!pasted(cx, PHOTO, ClipboardMode::Cut, "C:\\a\\big"));
    assert_eq!(h.disk.names(DCIM), ["one.txt", "pic.jpg"]);
    // What went off the phone and is still there is all that Undo has left.
    h.task(cx, |e, cx| e.undo(None, cx));
    assert!(!h.disk.exists("C:\\b\\photo.jpg"));
    assert_eq!(h.next_undo(cx), None);
}

#[gpui_kit::test]
fn a_phone_has_its_storages_and_nothing_else(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = with_a_phone(cx);
    assert!(h.go(cx, PHONE));
    h.disk.set_clipboard(&[ONE], ClipboardMode::Copy);
    let before = h.disk.names(PHONE);
    heard(&h);
    h.task(cx, |e, cx| e.paste(None, cx));
    assert_eq!(heard(&h), (storages(), vec![]));
    h.task(cx, |e, cx| e.new_folder_named("New folder", cx));
    assert_eq!(heard(&h).0, storages());
    h.task(cx, |e, cx| {
        e.delete_paths(paths(&[STORAGE]), Deleting::ForGood, None, cx)
    });
    assert_eq!(heard(&h), (storages(), vec![]));
    h.run(cx, |e, cx| e.begin_rename(Some(Path::new(STORAGE)), cx));
    assert_eq!(heard(&h).0, storages());
    assert_eq!((h.disk.names(PHONE), h.disk.ops()), (before, vec![]));
}

#[gpui_kit::test]
fn what_needs_a_disk_says_so_on_a_phone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = with_a_phone(cx);
    assert!(h.go(cx, DCIM));
    heard(&h);
    let photo = || paths(&[PHOTO]);
    h.run(cx, |e, cx| {
        let tab = e.active_tab_id();
        e.apply_selection(tab, Selection::of(photo().iter().map(PathBuf::as_path)), cx);
        e.batch_rename(cx);
    });
    assert_eq!(heard(&h), (not_there(), vec![]), "renaming several");
    h.task(cx, |e, cx| e.compress(names(&[PHOTO]), CompressFormat::Zip, None, cx));
    assert_eq!(heard(&h), (not_there(), vec![]), "compressing");
    h.disk.set_clipboard(&[PHOTO], ClipboardMode::Copy);
    h.task(cx, |e, cx| e.paste_as_links(Some(Path::new("C:\\b")), cx));
    assert_eq!(heard(&h), (not_there(), vec![]), "a link to what is on it");
    h.disk.set_clipboard(&[ONE], ClipboardMode::Copy);
    h.task(cx, |e, cx| e.paste_as_links(None, cx));
    assert_eq!(heard(&h), (not_there(), vec![]), "a link on it");
    h.disk.folder("C:\\z", vec![file("C:\\z", "old.zip", 9, 1)]);
    h.task(cx, |_, cx| {
        Explorer::drop_files(photo(), Path::new("C:\\z\\old.zip"), DropAction::Copy, cx)
    });
    assert_eq!(heard(&h), (not_there(), vec![]), "adding to an archive");
    let asked = (
        h.disk.compressions().len(),
        h.disk.linked().len(),
        h.disk.additions().len(),
    );
    assert_eq!(asked, (0, 0, 0));
}

/// Every folder of it is asked for by itself, and slowly: what is shown is narrowed as it is typed, and nothing goes below.
#[gpui_kit::test]
fn nothing_goes_through_the_folders_of_a_phone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = with_a_phone(cx);
    assert!(h.go(cx, STORAGE));
    let find = |cx: &mut TestAppContext, what: &'static str| {
        h.event_log().borrow_mut().clear();
        h.task(cx, |e, cx| e.run_find(what, &Wider::default(), cx));
        let told = h.events().into_iter().filter_map(|event| match event {
            ExplorerEvent::Find(notice) => Some(notice),
            _ => None,
        });
        told.collect::<Vec<_>>()
    };
    let told = FindNotice::NothingBelowDevice {
        device: "Pixel 8".into(),
    };
    assert_eq!((find(cx, "photo"), h.disk.finds()), (vec![told], vec![]));
    h.task(cx, Explorer::toggle_flat_view);
    assert!(h.read(cx, |e| !e.can_flatten(e.active_tab_id())) && h.disk.finds().is_empty());
    let dcim = on_phone(folder(STORAGE, "DCIM"));
    assert!(h.read(cx, |e| !e.can_take_out(&dcim)));
    // A drive that is typed is searched from there as from anywhere else.
    find(cx, "photo C:\\");
    let roots = h
        .disk
        .finds()
        .iter()
        .map(|asked| asked.roots.clone())
        .collect::<Vec<_>>();
    assert_eq!(roots, [names(&["C:\\"])]);
}

/// A phone has no Recycle Bin, so nothing takes back what is made there.
#[gpui_kit::test]
fn a_folder_made_on_a_phone_is_no_step_for_undo_and_a_name_given_there_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = with_a_phone(cx);
    assert!(h.go(cx, DCIM));
    h.task(cx, |e, cx| e.new_folder_named("Trip", cx));
    assert!(h.disk.exists(&format!("{DCIM}\\Trip")));
    assert_eq!(h.next_undo(cx), None);
    h.run(cx, |e, cx| e.begin_rename(Some(Path::new(PHOTO)), cx));
    h.task(cx, |e, cx| e.commit_rename("sea.jpg", cx));
    assert_eq!(h.disk.names(DCIM), ["Trip", "sea.jpg"]);
    h.task(cx, |e, cx| e.undo(None, cx));
    assert_eq!(h.disk.names(DCIM), ["Trip", "photo.jpg"]);
}

/// Windows tells nobody what changes on a phone.
#[gpui_kit::test]
fn a_tab_that_shows_a_phone_is_read_again_after_what_was_done_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = with_a_phone(cx);
    assert!(h.go(cx, DCIM));
    let reads = |h: &Harness| h.disk.listed().iter().filter(|path| *path == DCIM).count();
    let before = reads(&h);
    // From a folder that no tab shows.
    h.task(cx, |_, cx| {
        Explorer::drop_files(paths(&[ONE]), Path::new(DCIM), DropAction::Copy, cx)
    });
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(h.names(cx), ["one.txt", "photo.jpg"]);
    assert!(reads(&h) > before);
    let after = reads(&h);
    cx.executor().advance_clock(Duration::from_secs(60));
    cx.run_until_parked();
    assert_eq!(reads(&h), after, "and then left alone");
}

/// Until the person unlocks it, a phone tells of no storage, and then only those who ask, and of one after another.
#[gpui_kit::test]
fn a_locked_phone_is_asked_again_until_it_shows_what_it_has(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = with_a_phone(cx);
    h.disk.folder(PHONE, vec![]);
    assert!(h.go(cx, PHONE));
    assert_eq!(h.names(cx), Vec::<String>::new());
    let reads = |h: &Harness| h.disk.listed().iter().filter(|path| *path == PHONE).count();
    let before = reads(&h);
    let wait = |cx: &mut TestAppContext, seconds: usize| {
        for _ in 0..seconds {
            cx.executor().advance_clock(Duration::from_secs(1));
            cx.run_until_parked();
        }
    };
    wait(cx, 10);
    assert_eq!(reads(&h) - before, 3, "every three seconds");
    let storage = |name| on_phone(folder(PHONE, name));
    h.disk.folder(PHONE, vec![storage("Storage")]);
    wait(cx, 3);
    assert_eq!(h.names(cx), ["Storage"]);
    h.disk.folder(PHONE, vec![storage("Storage"), storage("Card")]);
    wait(cx, 3);
    assert_eq!(h.names(cx), ["Card", "Storage"]);
    wait(cx, 3);
    let after = reads(&h);
    wait(cx, 10);
    assert_eq!(reads(&h), after, "all is there now");
    // A tab that has gone elsewhere waits for nothing.
    h.disk.folder(PHONE, vec![]);
    h.task(cx, |e, cx| e.reload(None, cx));
    assert!(h.go(cx, "C:\\a"));
    let gone = reads(&h);
    wait(cx, 10);
    assert_eq!(reads(&h), gone);
}

#[gpui_kit::test]
fn a_file_on_a_phone_opens_as_a_copy_of_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = with_a_phone(cx);
    assert!(h.go(cx, DCIM));
    let photo = on_phone(file(DCIM, "photo.jpg", 10, 1));
    h.event_log().borrow_mut().clear();
    h.task(cx, |e, cx| e.open_entry(&photo, cx));
    let handed = |event| match event {
        ExplorerEvent::Handoff(handoff) => Some(handoff),
        _ => None,
    };
    let handed: Vec<Handoff> = h.events().into_iter().filter_map(handed).collect();
    assert!(matches!(&handed[..], [Handoff::ArchivedFile(entry)] if entry.path == Path::new(PHOTO)));
    h.task(cx, |_, cx| Explorer::open_archived(&photo, cx));
    let (extracted, opened) = (h.disk.extracted_files(), h.disk.opened());
    assert_eq!(extracted, [PHOTO]);
    assert!(
        opened.iter().all(|(copy, _)| copy != Path::new(PHOTO)) && opened.len() == 1,
        "{opened:?}"
    );
    // One that only looks like an archive or a disk image isn't gone into: no program can read it where it is.
    let zip = on_phone(file(DCIM, "photos.zip", 10, 1));
    h.event_log().borrow_mut().clear();
    h.task(cx, |e, cx| e.open_entry(&zip, cx));
    assert_eq!(h.path(cx), DCIM);
}
