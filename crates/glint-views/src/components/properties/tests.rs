//! Tests of Glint's own Properties: what its rows say, over made-up facts, and what its window reads and changes, over
//! scratch files.

use super::*;
use crate::explorer::fake::{file, folder};
use crate::testing::{self, Scratch, by_id, click, has, has_id, notices, settle};
use glint_core::fsx::{Unreported, unreported};
use glint_model::entries::FileEntry;
use glint_win::security::{Extent, Right};
use glint_win::shell::Detail;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::fs;
use std::path::Path;

/// 2026-12-30, 12:00 UTC.
const DAY: i64 = 1_798_632_000_000;

fn known(entries: Vec<FileEntry>) -> Known {
    let item = |entry: FileEntry| Item {
        on_disk: entry.size.next_multiple_of(4096),
        entry,
        created: DAY,
        accessed: 0,
    };
    Known {
        basics: Basics::new(entries.into_iter().map(item).collect()),
        ..Known::default()
    }
}

fn counted(files: u64, folders: u64, size: u64) -> Contents {
    Contents {
        files,
        folders,
        size,
        on_disk: size,
        ..Contents::default()
    }
}

/// The labels and values of `rows`.
fn said(rows: &[crate::components::preview::details::Row]) -> Vec<(&str, &str)> {
    rows.iter()
        .map(|row| (row.label.as_ref(), row.value.as_str()))
        .collect()
}

fn value<'a>(rows: &'a [crate::components::preview::details::Row], label: &str) -> Option<&'a str> {
    rows.iter()
        .find(|row| row.label.as_ref() == label)
        .map(|row| row.value.as_str())
}

#[test]
fn a_file_says_where_it_is_how_large_and_since_when() {
    let _guard = testing::lock();
    let mut known = known(vec![file(r"C:\Trip", "Notes.txt", 1536, DAY)]);
    known.contents = Some((counted(1, 0, 1536), true));
    assert_eq!(rows::name(&known), "Notes.txt");
    assert_eq!(rows::line(&known), "TXT file · 1.5 KB");
    let general = rows::general(&known);
    assert_eq!(value(&general, "Location"), Some(r"C:\Trip"));
    assert_eq!(value(&general, "Size"), Some("1.5 KB (1,536 bytes)"));
    assert!(value(&general, "Created").is_some_and(|date| date.contains("2026")));
    // Nothing is said of what isn't known, and nothing of folders.
    for label in [
        "Accessed",
        "Opens with",
        "Points to",
        "Signature",
        "Contains",
        "Not counted",
    ] {
        assert_eq!(value(&general, label), None, "{label}");
    }
}

#[test]
fn a_folder_says_what_was_counted_so_far_until_all_of_it_was() {
    let _guard = testing::lock();
    let mut known = known(vec![folder(r"C:\Trip", "Photos")]);
    assert_eq!(rows::line(&known), "File folder");
    assert_eq!(value(&rows::general(&known), "Size"), None);
    known.contents = Some((counted(4178, 480, 3 << 30), false));
    let general = rows::general(&known);
    assert_eq!(value(&general, "Size"), Some("3.0 GB so far…"));
    assert_eq!(value(&general, "Size on disk"), None);
    assert_eq!(value(&general, "Contains"), Some("4,178 files and 480 folders"));
    let mut all = counted(4179, 480, 3 << 30);
    all.unread = 1;
    known.contents = Some((all, true));
    let general = rows::general(&known);
    assert_eq!(value(&general, "Size"), Some("3.0 GB (3,221,225,472 bytes)"));
    assert_eq!(value(&general, "Not counted"), Some("1 folder that can't be opened"));
    assert_eq!(rows::line(&known), "File folder · 3.0 GB · 4,179 files and 480 folders");
    known.contents = Some((counted(0, 0, 0), true));
    assert_eq!(value(&rows::general(&known), "Contains"), Some("0 files"));
}

#[test]
fn several_items_say_what_they_share() {
    let _guard = testing::lock();
    let texts = || vec![file(r"C:\Trip", "a.txt", 1, DAY), file(r"C:\Trip", "b.txt", 2, DAY)];
    let alike = known(texts());
    assert_eq!(rows::name(&alike), "2 items");
    assert_eq!(rows::line(&alike), "TXT file");
    assert_eq!(value(&rows::general(&alike), "Location"), Some(r"C:\Trip"));
    assert_eq!(value(&rows::general(&alike), "Created"), None, "each has its own");
    let mut entries = texts();
    entries.push(folder(r"C:\Home", "Photos"));
    let mixed = known(entries);
    assert_eq!(rows::line(&mixed), "");
    assert_eq!(value(&rows::general(&mixed), "Location"), Some("Different folders"));
}

/// One of Windows' groups, as `System.PropGroup.Video`, with a property of this name in it.
fn group(name: &str, property: &str, value: &str) -> DetailGroup {
    DetailGroup {
        name: format!("System.PropGroup.{name}"),
        label: name.to_owned(),
        details: vec![Detail {
            name: property.to_owned(),
            label: property.rsplit('.').next().unwrap_or_default().to_owned(),
            value: value.to_owned(),
        }],
    }
}

fn read(rows: &[(&'static str, &str)], place: Option<[f64; 2]>) -> Media {
    Media {
        rows: rows
            .iter()
            .map(|(label, value)| (*label, (*value).to_owned()))
            .collect(),
        place,
        pixels: None,
    }
}

#[test]
fn what_glint_reads_of_a_video_stands_in_for_what_windows_doesnt_know() {
    let _guard = testing::lock();
    let mut known = known(vec![file(r"C:\Trip", "clip.mkv", 1, DAY)]);
    let titles = |known: &Known| {
        let sections = rows::details(known).into_iter();
        sections
            .map(|section| (section.title.to_string(), section.rows.len()))
            .collect::<Vec<_>>()
    };
    let is = |title: &str, rows| (title.to_owned(), rows);
    known.media = Some(read(&[("Dimensions", "1920 × 1080"), ("Length", "0:02")], None));
    // Only how long it is, which Glint says as well.
    known.details = vec![group("Video", "System.Media.Duration", "00:00:02")];
    assert_eq!(titles(&known), [is("Details", 2)]);
    known.details = vec![group("Video", "System.Video.FrameWidth", "1920")];
    assert_eq!(titles(&known), [is("Video", 1)]);
    known.media = None;
    known.details = vec![group("Video", "System.Media.Duration", "00:00:02")];
    assert_eq!(titles(&known), [is("Video", 1)], "Glint couldn't read it");
}

#[test]
fn where_a_photo_was_taken_leads_to_a_map() {
    let _guard = testing::lock();
    let mut known = known(vec![file(r"C:\Trip", "a.jpg", 1, DAY)]);
    known.details = vec![
        group("Image", "System.Image.Dimensions", "1920 x 1080"),
        group("GPS", "System.GPS.Latitude", "48; 51; 29.9"),
    ];
    known.media = Some(read(
        &[("Camera", "A camera"), (glint_core::media::PLACE, "48.858, 2.294")],
        Some([48.858, 2.294]),
    ));
    let sections = rows::details(&known);
    let titles: Vec<&str> = sections.iter().map(|section| section.title.as_ref()).collect();
    assert_eq!(titles, ["Details", "Image"], "the place is said once");
    assert_eq!(said(&sections[0].rows), [("Place", "48.858, 2.294")]);
    assert!(sections[0].rows[0].link.is_some());
}

#[test]
fn accounts_that_may_do_the_same_share_a_row_and_what_is_denied_comes_first() {
    let _guard = testing::lock();
    let mut known = known(vec![file(r"C:\Trip", "a.txt", 1, DAY)]);
    assert_eq!(rows::permissions(&known), None, "they couldn't be read");
    let right = |who: &str, is_allowed, extent| Right {
        who: who.to_owned(),
        is_allowed,
        extent,
    };
    known.rights = Some(Rights {
        owner: "Sam".to_owned(),
        list: Some(vec![
            right("Users", true, Extent::ReadAndRun),
            right("SYSTEM", true, Extent::Full),
            right("Guests", false, Extent::Write),
            right("Administrators", true, Extent::Full),
        ]),
    });
    let section = rows::permissions(&known).expect("they are known");
    assert_eq!(
        said(&section.rows),
        [
            ("Owner", "Sam"),
            ("Denied: Write", "Guests"),
            ("Full control", "SYSTEM and Administrators"),
            ("Read & execute", "Users"),
        ]
    );
    known.rights = Some(Rights {
        owner: "Sam".to_owned(),
        list: None,
    });
    let section = rows::permissions(&known).expect("they are known");
    assert_eq!(said(&section.rows), [("Owner", "Sam"), ("Full control", "Everyone")]);
}

#[test]
fn a_signature_is_said_of_a_program() {
    let _guard = testing::lock();
    let mut known = known(vec![file(r"C:\Trip", "setup.exe", 1, DAY)]);
    for (signer, words) in [
        (Signer::Signed("Contoso".to_owned()), "Contoso"),
        (Signer::Unsigned, "Not signed"),
        (Signer::Broken, "Signature is broken"),
        (Signer::Revoked, "Signature was revoked"),
    ] {
        known.signer = Some(signer);
        assert_eq!(value(&rows::general(&known), "Signature"), Some(words));
    }
}

#[test]
fn marks_are_for_what_can_have_some_and_not_for_very_many() {
    let _guard = testing::lock();
    let of = |entries: Vec<FileEntry>| marked(&known(entries).basics.items);
    let notes = r"C:\Trip\Notes.txt".to_owned();
    assert_eq!(of(vec![file(r"C:\Trip", "Notes.txt", 1, DAY)]), Some(vec![notes]));
    assert_eq!(of(vec![folder(r"\\nas", "photos")]), None, "a share has none");
    let many = |count: usize| vec![file(r"C:\Trip", "Notes.txt", 1, DAY); count];
    assert!(of(many(MARKS_FOR)).is_some() && of(many(MARKS_FOR + 1)).is_none());
}

/// The window of what is at `paths`, once it is there, and the view in it.
fn open(cx: &mut TestAppContext, paths: &[&Path]) -> (VisualTestContext, Entity<Properties>) {
    cx.executor().allow_parking();
    let paths = paths.iter().map(|path| path.to_path_buf()).collect();
    let basics = Basics::of(paths).expect("they are there");
    let before = cx.windows().len();
    let view = cx.update(|cx| {
        show(basics, cx);
        window::last_view(cx)
    });
    let handle = *cx.windows().get(before).expect("a window opened");
    let visual = VisualTestContext::from_window(handle, cx);
    (visual, view)
}

/// Whether the box `id` is checked.
fn is_checked(visual: &mut VisualTestContext, id: &'static str) -> bool {
    by_id(visual, id).checked() == Some(true)
}

#[gpui_kit::test]
fn its_first_row_moves_the_window_but_for_the_two_buttons(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let scratch = Scratch::new("properties-first-row");
    let notes = scratch.join("Notes.txt");
    fs::write(&notes, "a note").expect("the file is written");
    let (mut visual, _) = open(cx, &[&notes]);
    testing::assert_frame_buttons(
        &mut visual,
        "properties-title",
        "properties-minimize",
        "properties-close",
    );
}

#[gpui_kit::test]
fn a_box_changes_the_file_at_once_and_escape_closes_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let scratch = Scratch::new("properties-boxes");
    let notes = scratch.join("Notes.txt");
    fs::write(&notes, "a note").expect("the file is written");
    let is_read_only = || fs::metadata(&notes).is_ok_and(|found| found.permissions().readonly());
    let (mut visual, _) = open(cx, &[&notes]);
    assert!(has(&mut visual, "Notes.txt, TXT file · 6 B"));
    assert!(!is_checked(&mut visual, "properties-read-only"));
    click(&mut visual, "properties-read-only");
    settle(&mut visual, "the box is checked", |visual| {
        is_checked(visual, "properties-read-only")
    });
    assert!(is_read_only());
    click(&mut visual, "properties-read-only");
    settle(&mut visual, "the box is clear", |visual| {
        !is_checked(visual, "properties-read-only")
    });
    assert!(!is_read_only());
    // One that is gone meanwhile can't be changed, which is said.
    fs::remove_file(&notes).expect("the file is removed");
    click(&mut visual, "properties-hidden");
    settle(&mut visual, "why it failed is said", |visual| notices(visual) > 0);
    testing::press(&mut visual, "escape");
    assert_eq!(cx.windows().len(), 0);
}

#[gpui_kit::test]
fn a_folder_is_given_an_icon_and_is_a_plain_one_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let scratch = Scratch::new("properties-icon");
    let trip = scratch.join("Trip");
    fs::create_dir(&trip).expect("the folder is made");
    let icon = || folder_icon::of(&trip).and_then(|folder| folder.drawn());
    let (mut visual, _) = open(cx, &[&trip]);
    let can_remove = |visual: &mut VisualTestContext| by_id(visual, "properties-remove-icon").disabled() != Some(true);
    settle(&mut visual, "the buttons are there", |visual| {
        has_id(visual, "properties-change-icon")
    });
    assert!(!can_remove(&mut visual), "it has none");
    // It is chosen in a dialog over this window.
    click(&mut visual, "properties-change-icon");
    settle(&mut visual, "the folder was looked at", |visual| {
        has_id(visual, "folder-icon-save") && by_id(visual, "folder-icon-save").disabled() != Some(true)
    });
    click(&mut visual, "folder-icon-save");
    settle(&mut visual, "it has an icon", can_remove);
    assert!(icon().is_some());
    // The dialog lies over the buttons until it has gone.
    testing::settle_notifications(&mut visual);
    click(&mut visual, "properties-remove-icon");
    settle(&mut visual, "it has none any more", |visual| !can_remove(visual));
    assert_eq!(icon(), None);
}

#[gpui_kit::test]
fn a_box_says_how_many_of_several_have_it_and_gives_it_to_all(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let scratch = Scratch::new("properties-several");
    let [first, second, inside] = ["a.txt", "b.txt", "inside"].map(|name| scratch.join(name));
    for file in [&first, &second] {
        fs::write(file, "12345").expect("the file is written");
    }
    fs::create_dir(&inside).expect("the folder is made");
    let read_only = properties::set_attribute(std::slice::from_ref(&first), attr::READONLY, true);
    read_only.expect("the file is made read-only");
    let (mut visual, _) = open(cx, &[&first, &second, &inside]);
    settle(&mut visual, "the folder is counted", |visual| {
        has(visual, "3 items, 10 B · 2 files and 1 folder")
    });
    // The folder isn't asked: Windows says something else with it there.
    assert!(has(&mut visual, "Read-only (1 of 2)") && has(&mut visual, "Hidden"));
    click(&mut visual, "properties-read-only");
    settle(&mut visual, "both are read-only", |visual| has(visual, "Read-only"));
    let all = [first, second];
    assert!(
        all.iter()
            .all(|file| fs::metadata(file).is_ok_and(|found| found.permissions().readonly()))
    );
    // For what they share there are no permissions and no way to one file's checksums.
    assert!(!has(&mut visual, "Permissions") && !has_id(&mut visual, "properties-checksums"));
    let cleared = properties::set_attribute(&all, attr::READONLY, false).map_err(std::io::Error::other);
    unreported(cleared, Unreported::Scratch);
}

#[gpui_kit::test]
fn a_folder_is_counted_and_says_what_fills_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let scratch = Scratch::new("properties-folder");
    fs::create_dir(scratch.join("sub")).expect("the folder is made");
    fs::write(scratch.join("a.png"), [0; 3000]).expect("the file is written");
    fs::write(scratch.join("sub").join("b.zip"), [0; 1000]).expect("the file is written");
    let (mut visual, view) = open(cx, &[&scratch]);
    settle(&mut visual, "it is counted, and its permissions are read", |visual| {
        view.read_with(visual, |view, _| {
            let is_all = matches!(&view.known.contents, Some((found, true)) if (found.files, found.folders) == (2, 1));
            is_all && view.known.rights.is_some()
        })
    });
    assert!(has(&mut visual, "Contains: 2 files and 1 folder"));
    assert!(has(&mut visual, "What fills it: Images 2.9 KB, Archives 1000 B"));
    assert!(has(&mut visual, "Permissions") && has_id(&mut visual, "properties-disk-usage"));
    assert!(
        !has_id(&mut visual, "properties-read-only"),
        "that says something else of a folder"
    );
}

#[gpui_kit::test]
fn a_downloaded_file_says_where_from_until_it_is_unblocked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let scratch = Scratch::new("properties-downloaded");
    let setup = scratch.join("Notes.txt");
    fs::write(&setup, "a note").expect("the file is written");
    let mark = scratch.join("Notes.txt:Zone.Identifier");
    fs::write(
        &mark,
        "[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://www.example.com/n.txt\r\n",
    )
    .expect("it is marked");
    let (mut visual, _) = open(cx, &[&setup]);
    assert!(has_id(&mut visual, "properties-downloaded") && has(&mut visual, "NTFS streams"));
    fs::remove_file(&mark).expect("the mark is taken off");
    // As the main window tells once it did so.
    cx.update(|cx| crate::components::preview::shell::unblocked(std::slice::from_ref(&setup), cx));
    settle(&mut visual, "it is no longer said", |visual| {
        !has_id(visual, "properties-downloaded")
    });
    assert!(!has(&mut visual, "NTFS streams"));
}

#[gpui_kit::test]
fn f5_reads_the_items_of_its_own_window_again_and_page_down_scrolls(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let scratch = Scratch::new("properties-f5");
    let files = ["a.txt", "b.txt"].map(|name| scratch.join(name));
    let write = |text: &str| {
        for file in &files {
            fs::write(file, text).expect("the file is written");
        }
    };
    write("12345");
    let (mut first, _) = open(cx, &[&files[0]]);
    let (mut second, view) = open(cx, &[&files[1]]);
    write("1234567");
    testing::press(&mut second, "f5");
    settle(&mut second, "it is read again", |second| {
        has(second, "b.txt, TXT file · 7 B")
    });
    assert!(
        has(&mut first, "a.txt, TXT file · 5 B"),
        "F5 was pressed in the other window"
    );
    second.simulate_resize(size(px(400.), px(320.)));
    testing::frames(&mut second);
    testing::press(&mut second, "pagedown");
    view.read_with(&second, |view, _| assert!(view.scroll.offset().y < px(0.)));
}

#[gpui_kit::test]
fn the_same_items_again_have_the_window_they_had(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let scratch = Scratch::new("properties-again");
    let [first, second] = ["a.txt", "b.txt"].map(|name| scratch.join(name));
    for file in [&first, &second] {
        fs::write(file, "12345").expect("the file is written");
    }
    let (mut visual, _) = open(cx, &[&first]);
    open(cx, &[&second]);
    assert_eq!(cx.windows().len(), 2);
    fs::write(&first, "1234567").expect("the file is written");
    let again = Basics::of(vec![first.clone()]).expect("it is there");
    cx.update(|cx| show(again, cx));
    assert_eq!(cx.windows().len(), 2);
    assert!(has(&mut visual, "a.txt, TXT file · 7 B"), "it was read again");
    // One that was closed is opened anew, and none of them keeps Glint open.
    testing::press(&mut visual, "escape");
    open(cx, &[&first]);
    assert_eq!(cx.windows().len(), 2);
    cx.update(|cx| assert!(cx.windows().iter().all(|window| is_one(cx, *window))));
}
