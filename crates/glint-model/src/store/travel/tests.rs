use super::*;
use crate::location::{Location, Moves};
use crate::store::{FolderView, OrderedMap, parse_persisted, parse_persisted_at, persisted_json};
use proptest::prelude::*;
use serde_json::json;
use std::os::windows::ffi::OsStringExt as _;

/// A stick with this serial number.
fn stick(id: &str) -> Volume {
    Volume {
        id: id.to_owned(),
        removable: true,
    }
}

/// A disk with this serial number, or a share.
fn disk(id: &str) -> Volume {
    Volume {
        removable: false,
        ..stick(id)
    }
}

/// The program on a stick at home, where the stick is `E:`.
fn at_home() -> Anchors {
    Anchors::new(Some(r"E:\Apps\Glint"), Some(stick("5C3A91F0")), Some(r"C:\Users\Alice"))
}

/// The same stick at work, where it is `F:`.
fn at_work() -> Anchors {
    Anchors::new(
        Some(r"F:\Apps\Glint"),
        Some(stick("5C3A91F0")),
        Some(r"C:\Users\a.smith"),
    )
}

/// The state with `fields`, as it is read from a file.
fn state(fields: &Value) -> AppState {
    parse_persisted(&json!({ "state": fields, "version": 0 }).to_string()).expect("a saved state")
}

/// A state with a path in every part that holds one: in `glint`, the program's folder, on `drive`, and in `home`.
fn state_everywhere(glint: &str, drive: &str, home: &str) -> AppState {
    let projects = format!(r"{drive}\Projects");
    let notes = format!(r"{home}\Notes");
    let pane = json!({
        "paths": [projects, notes, r"C:\Windows"],
        "active": 0,
        "sets": [{ "tab": 1, "own": 0, "set": { "folders": { "paths": [notes, format!(r"{drive}\")], "active": 0 } } }],
    });
    state(&json!({
        "query": "todo",
        "path": projects,
        "history": [{ "query": projects, "path": notes, "timestamp": 1 }],
        "settings": {
            "editorPath": format!(r"{glint}\npp\npp.exe"),
            "galleryFolders": [format!(r"{home}\Pictures"), format!(r"{drive}\Photos")],
            "wallpaper": { "pictures": [format!(r"{drive}\Photos\sea.jpg")] },
            "customCommands": [{
                "id": "cmd-1",
                "label": "Hash",
                "program": format!(r"{glint}\data\hash.exe"),
                "args": [projects, "{path}"],
            }],
        },
        "pinned": [projects, notes, r"\\nas\photos", r"D:\Music", glint, home, format!(r"{drive}\")],
        "pinNames": { (projects.clone()): "Work", (r"D:\Music"): "Songs" },
        "quickPins": [projects, notes],
        "savedSearches": [{ "query": "*.rs", "folder": projects }],
        "remotes": [{ "id": "nas", "name": "NAS", "kind": "smb", "endpoint": r"\\nas\photos", "user": "alice" }],
        "lastFolder": notes,
        "session": { "dual": false, "activePane": 0, "panes": [pane] },
        "workspaces": [{
            "id": "ws-1",
            "name": "Work",
            "session": { "dual": false, "activePane": 0, "panes": [pane] },
            "scrolls": [[{ "key": format!("dir:{projects}"), "top": 0.1 }, { "key": format!("dir:{home}:grid"), "top": 40.5 }]],
        }],
        "pinnedSets": [{ "id": "set-1", "set": { "folders": { "paths": [projects, r"D:\Music"], "active": 1 } } }],
        "visits": {
            (r"D:\Music"): { "count": 1, "last": 9 },
            (projects.clone()): { "count": 3, "last": 8 },
            (format!(r"\\?\{notes}")): { "count": 2, "last": 7 },
        },
        "folderViews": {
            (projects.to_lowercase()): { "view": "grid", "at": 5 },
            (notes.to_lowercase()): { "view": "list", "at": 4 },
            (r"d:\music"): { "view": "list", "at": 3 },
        },
        "fileDialogs": { "programs": [{ "program": "paint.exe", "folders": [format!(r"{drive}\Photos")] }] },
    }))
}

/// `text`, read on the PC with the anchors `here`.
fn read(text: &str, here: Anchors) -> (AppState, Travel) {
    parse_persisted_at(text, here).expect("a saved state")
}

fn places(texts: &[&str]) -> Vec<Location> {
    texts.iter().map(Location::from_path).collect()
}

/// The view of the folder that is this key.
fn views(key: &str) -> OrderedMap<FolderView> {
    let mut views = OrderedMap::new();
    views.insert(key.to_owned(), FolderView::default());
    views
}

/// A state with these places pinned, saved on the PC with the anchors `here`.
fn pinned(texts: &[&str], here: Anchors) -> String {
    let state = AppState {
        pinned: places(texts),
        ..AppState::default()
    };
    Travel::new(here).json(&state).unwrap()
}

/// The `state` in a saved text.
fn saved_state(text: &str) -> Value {
    serde_json::from_str::<Value>(text).unwrap()["state"].take()
}

#[test]
fn every_path_on_the_stick_and_in_the_persons_folder_is_found_on_the_next_pc() {
    let home = state_everywhere(r"E:\Apps\Glint", "E:", r"C:\Users\Alice");
    let text = Travel::new(at_home()).json(&home).unwrap();
    let state = saved_state(&text).to_string();
    for start in [r#""E:"#, r#""e:"#, "dir:E:", "Alice", r"alice\"] {
        assert!(!state.contains(start), "{start} is left in {state}");
    }

    let (at_work, mut travel) = read(&text, at_work());
    assert_eq!(at_work, state_everywhere(r"F:\Apps\Glint", "F:", r"C:\Users\a.smith"));
    // Saved there, it is what it was, and at home again nothing has changed.
    let back = travel.json(&at_work).unwrap();
    assert_eq!(saved_state(&back), saved_state(&text));
    assert_eq!(read(&back, at_home()).0, home);
}

#[test]
fn a_mark_is_in_place_of_the_longest_folder() {
    let text = pinned(
        &[
            r"E:\Apps\Glint\npp",
            r"E:\Apps\Glint2",
            r"E:\",
            r"C:\Users\Alice",
            r"C:\Users\Alice Smith",
            r"D:\Music",
            r"\\nas\photos",
        ],
        at_home(),
    );
    assert_eq!(
        saved_state(&text)["pinned"],
        json!([
            r"<glint>\npp",
            r"<drive>\Apps\Glint2",
            r"<drive>\",
            "<home>",
            r"C:\Users\Alice Smith",
            r"D:\Music",
            r"\\nas\photos",
        ])
    );
    assert_eq!(
        serde_json::from_str::<Value>(&text).unwrap()["at"],
        json!({
            "glint": r"E:\Apps\Glint",
            "drive": "E:",
            "volume": "5C3A91F0",
            "removable": true,
            "home": r"C:\Users\Alice",
        })
    );
}

/// The stick at a PC where it has the letter of the disk at home.
fn as_d() -> Anchors {
    Anchors::new(
        Some(r"D:\Apps\Glint"),
        Some(stick("5C3A91F0")),
        Some(r"C:\Users\a.smith"),
    )
}

#[test]
fn a_path_of_the_pc_at_home_stays_its_own_where_the_stick_has_its_letter() {
    let text = pinned(&[r"E:\Projects", r"D:\Work"], at_home());
    let (mut state, mut travel) = read(&text, as_d());
    assert_eq!(state.pinned, places(&[r"D:\Projects", r"D:\Work"]));

    // At work it is given a name and put in Quick access, and a folder of the stick is pinned.
    let work = Location::from_path(r"D:\Work").map_key().into_owned();
    state.pin_names.insert(work.clone(), "Old".to_owned());
    state.quick_pins.insert(work);
    state.pinned.push(Location::from_path(r"D:\New"));
    let text = travel.json(&state).unwrap();
    let saved = saved_state(&text);
    assert_eq!(
        saved["pinned"],
        json!([r"<drive>\Projects", r"D:\Work", r"<drive>\New"])
    );
    assert_eq!(saved["pinNames"], json!({ (r"D:\Work"): "Old" }));
    assert_eq!(saved["quickPins"], json!([r"D:\Work"]));

    // The next run at work knows it from the file alone.
    let (state, mut travel) = read(&text, as_d());
    let text = travel.json(&state).unwrap();
    assert_eq!(
        read(&text, at_home()).0.pinned,
        places(&[r"E:\Projects", r"D:\Work", r"E:\New"])
    );
}

#[test]
fn a_folder_opened_on_the_pc_takes_no_pin_from_the_stick() {
    let mut state = AppState {
        pinned: places(&[r"E:\", r"E:\Photos"]),
        ..AppState::default()
    };
    for opened in [r"D:\", r"D:\Photos"] {
        let key = Location::from_path(opened).map_key().into_owned();
        state.visits.insert(key, crate::rank::Visit { count: 1, last: 1 });
    }
    let text = Travel::new(at_home()).json(&state).unwrap();
    let (at_work, mut travel) = read(&text, as_d());
    assert_eq!(at_work.pinned, places(&[r"D:\", r"D:\Photos"]));
    let text = travel.json(&at_work).unwrap();
    // The PC's own folders are still those that were opened there.
    assert_eq!(read(&text, at_home()).0, state);
}

#[test]
fn a_folder_of_the_stick_and_one_of_the_pc_can_be_one_path_and_are_pinned_once() {
    for home in [[r"E:\Work", r"D:\Work"], [r"D:\Work", r"E:\Work"]] {
        let (state, mut travel) = read(&pinned(&home, at_home()), as_d());
        assert_eq!(state.pinned, places(&[r"D:\Work"]));
        // It leads to the stick's at work, so that is the one that stays.
        let text = travel.json(&state).unwrap();
        assert_eq!(read(&text, at_home()).0.pinned, places(&[r"E:\Work"]));
    }
}

#[test]
fn a_folder_that_is_pinned_again_is_the_one_that_is_here() {
    let (mut state, mut travel) = read(&pinned(&[r"D:\Work"], at_home()), as_d());
    let pins = std::mem::take(&mut state.pinned);
    travel.json(&state).unwrap();
    state.pinned = pins;
    let text = travel.json(&state).unwrap();
    assert_eq!(read(&text, at_home()).0.pinned, places(&[r"E:\Work"]));
}

#[test]
fn the_drive_is_known_by_its_volume_not_by_its_letter() {
    let on_disk = Anchors::new(Some(r"D:\Glint"), Some(disk("11111111")), Some(r"C:\Users\Alice"));
    let text = pinned(&[r"D:\Work", r"D:\Glint\npp"], on_disk.clone());
    // Copied to a stick, which has another letter, or by chance the same.
    for (folder, npp) in [(r"E:\Glint", r"E:\Glint\npp"), (r"D:\Glint", r"D:\Glint\npp")] {
        let on_stick = Anchors::new(Some(folder), Some(stick("22222222")), Some(r"C:\Users\Alice"));
        let (state, mut travel) = read(&text, on_stick);
        assert_eq!(state.pinned, places(&[r"D:\Work", npp]));
        // It stays the disk's.
        let text = travel.json(&state).unwrap();
        assert_eq!(saved_state(&text)["pinned"], json!([r"D:\Work", r"<glint>\npp"]));
        assert_eq!(
            read(&text, on_disk.clone()).0.pinned,
            places(&[r"D:\Work", r"D:\Glint\npp"])
        );
    }
    // The same disk with another letter.
    let moved = Anchors::new(Some(r"G:\Glint"), Some(disk("11111111")), None);
    assert_eq!(read(&text, moved).0.pinned, places(&[r"G:\Work", r"G:\Glint\npp"]));
}

#[test]
fn a_new_stick_takes_the_place_of_the_old_one() {
    // All that was on the old one was copied to it, and it has its letter.
    let new = |letter: &str| Anchors::new(Some(&format!(r"{letter}\Apps\Glint")), Some(stick("33333333")), None);
    let (state, mut travel) = read(&pinned(&[r"E:\Work"], at_home()), new("E:"));
    let text = travel.json(&state).unwrap();
    assert_eq!(read(&text, new("F:")).0.pinned, places(&[r"F:\Work"]));
    // With another letter it can be a second one, and the first is still there.
    let (state, _) = read(&pinned(&[r"E:\Work"], at_home()), new("F:"));
    assert_eq!(state.pinned, places(&[r"E:\Work"]));
}

#[test]
fn of_two_folders_that_are_one_path_the_sticks_keeps_its_view_and_its_name() {
    let home = |first: &str, second: &str| {
        let name = |path: &str| if path.starts_with("E:") { "Stick" } else { "Disk" };
        let view = |path: &str| if path.starts_with("E:") { "grid" } else { "list" };
        state(&json!({
            "pinned": [first, second],
            "pinNames": { (first): name(first), (second): name(second) },
            "folderViews": { (first.to_lowercase()): { "view": view(first) }, (second.to_lowercase()): { "view": view(second) } },
        }))
    };
    for home in [home(r"E:\Work", r"D:\Work"), home(r"D:\Work", r"E:\Work")] {
        let text = Travel::new(at_home()).json(&home).unwrap();
        let (at_work, _) = read(&text, as_d());
        assert_eq!(
            at_work,
            state(&json!({
                "pinned": [r"D:\Work"],
                "pinNames": { (r"D:\Work"): "Stick" },
                "folderViews": { (r"d:\work"): { "view": "grid" } },
            }))
        );
    }
}

#[test]
fn a_run_that_cannot_tell_its_drive_leaves_its_paths_as_they_were() {
    let mapped = |letter: &str| {
        let folder = format!(r"{letter}\Glint");
        Anchors::new(Some(&folder), Some(disk(r"\\nas\tools")), Some(r"C:\Users\Alice"))
    };
    let text = pinned(&[r"Z:\Projects", r"Z:\Glint\npp"], mapped("Z:"));
    // Started once by the name of the share.
    let by_name = Anchors::new(Some(r"\\nas\tools\Glint"), None, Some(r"C:\Users\Alice"));
    let (state, mut travel) = read(&text, by_name);
    assert_eq!(state.pinned, places(&[r"Z:\Projects", r"\\nas\tools\Glint\npp"]));
    let text = travel.json(&state).unwrap();
    assert_eq!(
        read(&text, mapped("Y:")).0.pinned,
        places(&[r"Y:\Projects", r"Y:\Glint\npp"])
    );
}

#[test]
fn the_address_of_a_connection_is_the_same_everywhere() {
    let share = Anchors::new(Some(r"\\nas\Glint"), None, Some(r"C:\Users\Alice"));
    let home = state(&json!({
        "remotes": [{ "id": "nas", "name": "NAS", "kind": "smb", "endpoint": r"\\nas\Glint", "user": "alice" }],
        "pinned": [r"\\nas\Glint\Docs"],
    }));
    let text = Travel::new(share).json(&home).unwrap();
    let (at_work, _) = read(&text, at_work());
    assert_eq!(at_work.remotes, home.remotes);
    assert_eq!(at_work.pinned, places(&[r"F:\Apps\Glint\Docs"]));
}

#[test]
fn a_person_who_has_no_folder_of_that_name_keeps_another_persons() {
    // Two people of one PC use the same copy, and the first has pinned the second's folder.
    let alice = Anchors::new(Some(r"C:\Glint"), Some(disk("11111111")), Some(r"C:\Users\Alice"));
    let bob = Anchors::new(Some(r"C:\Glint"), Some(disk("11111111")), Some(r"C:\Users\Bob"));
    let text = pinned(&[r"C:\Users\Bob\Shared", r"C:\Users\Alice\Notes"], alice.clone());
    let (state, mut travel) = read(&text, bob);
    assert_eq!(state.pinned, places(&[r"C:\Users\Bob\Shared", r"C:\Users\Bob\Notes"]));
    let text = travel.json(&state).unwrap();
    assert_eq!(
        read(&text, alice).0.pinned,
        places(&[r"C:\Users\Bob\Shared", r"C:\Users\Alice\Notes"])
    );
}

#[test]
fn a_program_in_the_top_folder_of_a_drive_takes_no_path_of_the_drive_along() {
    let top = Anchors::new(Some(r"E:\"), Some(stick("5C3A91F0")), None);
    let text = pinned(&[r"E:\", r"E:\Projects"], top.clone());
    assert_eq!(saved_state(&text)["pinned"], json!([r"<drive>\", r"<drive>\Projects"]));
    // Moved into a folder, and the other way round.
    assert_eq!(read(&text, at_work()).0.pinned, places(&[r"F:\", r"F:\Projects"]));
    let text = pinned(&[r"F:\Apps\Glint", r"F:\Apps\Glint\npp"], at_work());
    assert_eq!(read(&text, top).0.pinned, places(&[r"E:\", r"E:\npp"]));
}

#[test]
fn a_copy_on_a_share_has_no_drive() {
    let share = Anchors::new(
        Some(r"\\nas\tools\Glint"),
        Some(stick("unused")),
        Some(r"C:\Users\Alice"),
    );
    let state = AppState {
        pinned: places(&[r"\\nas\tools\Glint\npp", r"\\nas\tools", r"C:\Users\Alice\Notes"]),
        folder_views: views(r"\\nas\tools\glint\npp"),
        ..AppState::default()
    };
    let text = Travel::new(share).json(&state).unwrap();
    assert_eq!(
        saved_state(&text)["pinned"],
        json!([r"<glint>\npp", r"\\nas\tools", r"<home>\Notes"])
    );
    let (state, _) = read(&text, at_work());
    assert_eq!(state.pinned[0], Location::from_path(r"F:\Apps\Glint\npp"));
    assert!(state.folder_views.contains_key(r"f:\apps\glint\npp"));
}

#[test]
fn folders_are_known_however_windows_spells_them() {
    let plain = Anchors::new(Some(r"E:\Glint"), Some(stick("1")), Some(r"C:\Users\Alice"));
    for (glint, home) in [
        (r"E:\Glint\", r"C:\Users\Alice\"),
        (r"\\?\E:\Glint", r"\\?\C:\Users\Alice"),
        (r"e:\Glint", r"c:\Users\Alice"),
    ] {
        assert_eq!(
            Anchors::new(Some(glint), Some(stick("1")), Some(home)),
            plain,
            "{glint}"
        );
    }
    assert_eq!(
        Anchors::new(Some(r"\\?\UNC\nas\tools\Glint"), None, None),
        Anchors::new(Some(r"\\nas\tools\Glint"), None, None)
    );
    // Nothing is known, or it names no folder.
    assert_eq!(Anchors::new(None, Some(stick("1")), Some("")), Anchors::default());
}

#[test]
fn a_state_without_anchors_has_no_marks() {
    // What an installed Glint saved: a text that reads as a mark is the person's.
    let state = AppState {
        query: r"<home>\x".to_owned(),
        pinned: places(&[r"E:\Projects", r"F:\Data"]),
        ..AppState::default()
    };
    let (read_in, mut travel) = read(&persisted_json(&state).unwrap(), at_work());
    assert_eq!(read_in, state);
    // The copy it was brought into saves it, and what is on its own drive travels from now on.
    let text = travel.json(&read_in).unwrap();
    let saved = saved_state(&text);
    assert_eq!(saved["query"], r"<><home>\x");
    assert_eq!(saved["pinned"], json!([r"E:\Projects", r"<drive>\Data"]));
    assert_eq!(read(&text, at_work()).0, state);
}

#[test]
fn an_installed_glint_reads_what_a_portable_one_saved() {
    let text = pinned(
        &[r"E:\Projects", r"E:\Apps\Glint\npp", r"C:\Users\Alice\Notes"],
        at_home(),
    );
    let installed = Anchors::new(None, None, Some(r"C:\Users\a.smith"));
    assert_eq!(
        read(&text, installed).0.pinned,
        places(&[r"E:\Projects", r"E:\Apps\Glint\npp", r"C:\Users\a.smith\Notes"])
    );
    // Where nothing is known, all is as it was saved.
    assert_eq!(
        parse_persisted(&text).unwrap().pinned,
        places(&[r"E:\Projects", r"E:\Apps\Glint\npp", r"C:\Users\Alice\Notes"])
    );
}

#[test]
fn a_file_that_does_not_say_all_its_anchors_is_read_by_those_here() {
    for at in [json!({}), json!(null), json!("E:"), json!({ "glint": 7, "volume": [] })] {
        let text = json!({
            "state": { "pinned": [r"<drive>\Projects", r"<glint>\npp", r"<home>\Notes"] },
            "version": 0,
            "at": at,
        })
        .to_string();
        assert_eq!(
            read(&text, at_work()).0.pinned,
            places(&[r"F:\Projects", r"F:\Apps\Glint\npp", r"C:\Users\a.smith\Notes"]),
            "{at}"
        );
        // Without any on either side the text stays, rather than a path that isn't it.
        assert_eq!(
            parse_persisted(&text).unwrap().pinned[0],
            Location::from_path(r"<drive>\Projects")
        );
    }
}

#[test]
fn a_path_that_is_not_valid_unicode_travels_too() {
    /// `start` followed by a name with an unpaired surrogate.
    fn odd(start: &str) -> Location {
        let mut units: Vec<u16> = start.encode_utf16().collect();
        units.extend([0x61, 0xD800, 0x62]);
        Location::from_path(OsString::from_wide(&units))
    }
    let on = |drive: &str, home: &str| AppState {
        pinned: vec![odd(&format!(r"{drive}\")), odd(&format!(r"{home}\")), odd(home)],
        quick_pins: [odd(&format!(r"{drive}\")).map_key().into_owned()].into(),
        folder_views: views(&odd(&format!(r"{drive}\Sub\")).lower_key()),
        ..AppState::default()
    };
    let home = on("E:", r"C:\Users\Alice");
    let text = Travel::new(at_home()).json(&home).unwrap();
    let (state, mut travel) = read(&text, at_work());
    // The last one is another folder beside the person's, so it stays.
    let mut expected = on("F:", r"C:\Users\a.smith");
    expected.pinned[2] = odd(r"C:\Users\Alice");
    assert_eq!(state, expected);
    assert_eq!(read(&travel.json(&state).unwrap(), at_home()).0, home);
}

/// Text as the saved state has it: paths on the drives and in the folders of the tests, in either case, and what can
/// stand around them or read as a mark.
fn any_text() -> impl Strategy<Value = String> {
    const PIECES: &[&str] = &[
        "C:",
        "c:",
        "D:",
        "E:",
        "e:",
        "F:",
        r"\",
        "/",
        r"\Users\",
        "Alice",
        "alice",
        "a.smith",
        r"C:\Users\Alice",
        r"c:\users\alice",
        r"C:\Users\a.smith",
        r"E:\Apps\Glint",
        r"e:\apps\glint",
        r"F:\Apps\Glint",
        r"D:\Apps\Glint",
        "<",
        ">",
        "<>",
        "<glint>",
        "<home>",
        "<drive>",
        "<drive:lower>",
        "<home:lower>",
        "dir:",
        r"\\?\",
        r"\\nas\",
        "wide:",
        "wide:0045003ad800",
        ":grid",
        ":",
        "Work",
        "公司",
        "İ",
        "Σ",
        " ",
        ".",
    ];
    prop::collection::vec(prop::sample::select(PIECES), 0..6).prop_map(|pieces| pieces.concat())
}

/// A state as JSON, with texts as values and as keys.
fn any_state() -> impl Strategy<Value = Value> {
    let texts = || prop::collection::vec(any_text(), 0..6);
    (texts(), texts()).prop_map(|(values, keys)| {
        let map: Map<String, Value> = keys.into_iter().map(|key| (key, json!(1))).collect();
        json!({ "pinned": values, "visits": map })
    })
}

/// PCs that a stick, or a copy of it, can be at.
fn any_pc() -> impl Strategy<Value = Anchors> {
    prop::sample::select(vec![
        at_home(),
        at_work(),
        Anchors::new(Some(r"D:\Apps\Glint"), Some(stick("5C3A91F0")), Some(r"C:\Users\Alice")),
        // Another drive, by its volume.
        Anchors::new(Some(r"E:\Apps\Glint"), Some(stick("00000000")), Some(r"C:\Users\Alice")),
        Anchors::new(Some(r"C:\Users\Alice"), Some(disk("00000001")), Some(r"C:\Users\Alice")),
        Anchors::new(
            Some(r"C:\Users\a.smith\Glint"),
            Some(disk("00000001")),
            Some(r"C:\Users\a.smith"),
        ),
        Anchors::new(Some(r"\\nas\tools\glint"), None, Some(r"C:\Users\Alice")),
    ])
}

proptest! {
    #[test]
    fn on_one_pc_a_save_and_a_load_change_nothing(state in any_state(), here in any_pc()) {
        let mut travelled = state.clone();
        Travel::new(here.clone()).mark(&mut travelled);
        let saved = travelled.clone();
        let mut travel = Travel::new(here.clone());
        travel.read(&mut travelled, &here);
        prop_assert_eq!(&travelled, &state);
        travel.mark(&mut travelled);
        prop_assert_eq!(travelled, saved);
    }

    #[test]
    fn a_path_comes_home_from_every_pc_as_it_was(path in any_text(), other in any_text(), home in any_pc(), trip in prop::collection::vec(any_pc(), 1..4)) {
        let volume = |pc: &Anchors| pc.drive.as_ref().map(|(_, volume)| volume.clone());
        // What is in another part of the state says nothing of it.
        let mut state = json!({ "pinned": [path], "session": [other] });
        Travel::new(home.clone()).mark(&mut state);
        // Copied to another drive, the state has the drive's paths by the letter they had last, so those stay on the stick,
        // or on a PC that can't tell the drive.
        let on_drive = state.to_string().contains("<drive");
        let trip = trip
            .into_iter()
            .filter(|pc| !on_drive || volume(pc).is_none() || volume(pc) == volume(&home));
        let mut was = home.clone();
        for pc in trip {
            let mut travel = Travel::new(pc.clone());
            travel.read(&mut state, &was);
            travel.mark(&mut state);
            was = Anchors::read(&travel.marks.saved());
        }
        Travel::new(home).read(&mut state, &was);
        // Where the program's folder has no capitals, a path in it can't be told from a key.
        for (came, went) in [(&state["pinned"][0], &path), (&state["session"][0], &other)] {
            let came = came.as_str().unwrap();
            prop_assert!(came.eq_ignore_ascii_case(went), "{went} came back as {came}");
        }
    }
}

#[test]
fn a_folder_that_moved_takes_all_that_is_saved_of_it_there_and_back() {
    let before = state_everywhere(r"E:\Apps\Glint", "E:", r"C:\Users\Alice");
    let mut state = before.clone();
    // One whose name only starts alike stays.
    for near in [r"E:\Projects2", r"E:\Projects (old)\in"] {
        state.pinned.push(Location::parse(near));
        state.record_visit(&Location::parse(near), 10);
    }
    // One whose name isn't valid Unicode goes along with the folder it is in.
    let odd = |folder: &str| {
        let units: Vec<u16> = folder.encode_utf16().chain([0xDC00]).collect();
        Location::from_path(OsString::from_wide(&units))
    };
    state.pinned.push(odd(r"E:\Projects\"));
    state.record_visit(&odd(r"E:\Projects\"), 11);
    let with_more = state.clone();

    // As another program may spell it.
    assert!(state.follow(&Moves::from_iter([(r"e:\PROJECTS", r"D:\Archive\Work")])));
    let mut saved = serde_json::to_value(&state).unwrap();
    assert_eq!(state.settings, before.settings);
    saved.as_object_mut().unwrap().remove("settings");
    let text = saved.to_string().to_lowercase();
    assert!(
        !text.contains(r#"e:\\projects""#) && !text.contains(r"e:\\projects\\"),
        "{text}"
    );
    let there = Location::parse(r"D:\Archive\Work");
    assert_eq!((&state.pinned[0], &state.path), (&there, &there));
    assert_eq!(state.pin_names[r"D:\Archive\Work"], "Work");
    assert!(state.quick_pins.contains(r"D:\Archive\Work"));
    assert_eq!(state.saved_searches[0].folder, there);
    assert_eq!(state.visits.get(r"D:\Archive\Work").unwrap().count, 3);
    assert!(state.folder_view(&there).is_some_and(|own| own.view.is_some()));
    assert!(
        text.contains(r#""dir:d:\\archive\\work""#),
        "how far a workspace's tab was scrolled"
    );
    assert!(state.pinned.contains(&odd(r"D:\Archive\Work\")));
    assert!(state.pinned.contains(&Location::parse(r"E:\Projects2")));

    assert!(state.follow(&Moves::from_iter([(r"D:\Archive\Work", r"E:\Projects")])));
    assert_eq!(persisted_json(&state).unwrap(), persisted_json(&with_more).unwrap());
}

#[test]
fn a_pin_whose_name_isnt_valid_unicode_goes_along_when_nothing_else_does() {
    let odd = |folder: &str| {
        let units: Vec<u16> = folder.encode_utf16().chain([0xDC00]).collect();
        Location::from_path(OsString::from_wide(&units))
    };
    let moves = Moves::from_iter([(r"E:\Projects", r"D:\Work")]);
    let mut pinned = state(&json!({}));
    pinned.pinned.push(odd(r"E:\Projects\"));
    let mut visited = state(&json!({}));
    visited.record_visit(&odd(r"E:\Projects\"), 1);
    assert!(pinned.follow(&moves) && visited.follow(&moves));
    assert_eq!(pinned.pinned, [odd(r"D:\Work\")]);
    assert!(visited.visits.get(&odd(r"D:\Work\").map_key()).is_some());
}

#[test]
fn nothing_of_the_state_changes_for_a_folder_that_isnt_in_it() {
    let before = state_everywhere(r"E:\Apps\Glint", "E:", r"C:\Users\Alice");
    let mut state = before.clone();
    let moves = [
        (r"E:\Project", r"E:\x"),
        (r"E:\Projects\one.txt", r"E:\Projects\two.txt"),
    ];
    assert!(!state.follow(&Moves::from_iter(moves)));
    assert_eq!(state, before);
}

#[test]
fn a_folder_that_takes_the_place_of_a_pinned_one_is_pinned_once() {
    let mut state = state_everywhere(r"E:\Apps\Glint", "E:", r"C:\Users\Alice");
    let pinned = state.pinned.len();
    assert!(state.follow(&Moves::from_iter([(r"E:\Projects", r"D:\Music")])));
    assert_eq!(state.pinned.len(), pinned - 1);
    assert_eq!(state.pin_names[r"D:\Music"], "Work");
    assert_eq!(
        (state.visits.get(r"D:\Music").unwrap().count, state.visits.len()),
        (3, 2)
    );
}

#[test]
fn a_pinned_file_follows_its_folder_and_its_own_new_name() {
    let mut state = state(&json!({
        "pinnedFiles": [r"E:\Tools\paint.exe", r"E:\plan.docx"],
        "pinNames": { (r"E:\Tools\paint.exe"): "Paint" },
        "quickPins": [r"E:\Tools\paint.exe"],
    }));
    assert!(state.follow(&Moves::from_iter([(r"E:\Tools", r"D:\Apps")])));
    let paint = Location::parse(r"D:\Apps\paint.exe");
    assert_eq!(state.pinned_files[0], paint);
    assert_eq!(state.pin_name(&paint), Some("Paint"));
    assert!(state.quick_pins.contains(r"D:\Apps\paint.exe"));
    assert!(state.follow(&Moves::from_iter([(r"E:\plan.docx", r"E:\plan 2.docx")])));
    assert_eq!(state.pinned_files, places(&[r"D:\Apps\paint.exe", r"E:\plan 2.docx"]));
}
