//! The cards: folders, archives, the Gallery and Recent, and the files that can't be read.

use super::*;
use crate::components::preview::{cards, pane};

#[gpui_kit::test]
fn a_folder_shows_what_is_directly_inside_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("sub");
    assert_eq!(env.body(), Some(Body::Folder));
    assert!(env.has("1 folder and 2 files"));
    assert!(env.has("2.9 KB in files directly inside"));
    // A folder that can't be listed says why.
    *env.fake.counts.borrow_mut() = Some(Err(|| {
        CountError::List(glint_core::fsx::ListError::other("C:\\sub", "Access is denied."))
    }));
    env.explorer.update(&mut env.visual, |e, cx| e.select_only(None, cx));
    env.select("sub");
    // (The same folder shown again keeps its card.)
    assert_eq!(env.body(), Some(Body::Folder));
}

/// The no-access card's line sets its count apart from "No access" by the separator the language words, and says only
/// "No access" when nothing is listed.
#[test]
fn the_no_access_line_is_set_apart_by_the_languages_separator() {
    use glint_model::i18n::{Language, speaking};
    assert_eq!(speaking(Language::En, || pane::no_access_line(0)), "No access");
    let (said, items, no_access) = speaking(Language::Pseudo, || {
        (pane::no_access_line(3), cards::items(3), crate::t!("No access"))
    });
    assert_eq!(said, format!("[{items} · {no_access} ·]"));
}

/// The Gallery's and Recent's cards count their items in the interface's language, with nothing in English glued to
/// the count.
#[gpui_kit::test]
fn the_gallery_and_recent_cards_count_their_items_in_the_interfaces_language(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    for (place, folder) in [
        (Place::Gallery, glint_model::paths::GALLERY),
        (Place::Recent, glint_model::paths::RECENT),
    ] {
        env.disk
            .folder(folder, vec![file(folder, "a.jpg", 10, 0), file(folder, "b.jpg", 10, 0)]);
        env.explorer.update(&mut env.visual, |e, cx| {
            e.navigate(Location::Place(place), NavOptions::default(), cx);
        });
        env.settle();
        if place == Place::Gallery {
            pseudo_has(&mut env, || cards::items(2));
        } else {
            pseudo_has(&mut env, || {
                crate::t!("{items} opened lately", items = cards::items(2)).to_string()
            });
        }
    }
}

/// A folder's and an archive's cards are named by the item's name as it is. The isolate that keeps an Arabic name in
/// its order on screen belongs to drawn text, and what a screen reader hears needs none.
#[gpui_kit::test]
fn the_folder_and_archive_cards_are_named_without_direction_controls(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let place = format!("{}\\عربي", env.folder);
    env.disk
        .folder(&place, vec![folder(&place, "تقارير"), file(&place, "صور.zip", 700, 8)]);
    env.explorer.update(&mut env.visual, |e, cx| {
        e.navigate(Location::parse(&place), NavOptions::default(), cx);
    });
    env.settle();
    for (name, id) in [("تقارير", "preview-folder"), ("صور.zip", "preview-archive")] {
        let path = format!("{place}\\{name}");
        env.explorer
            .update(&mut env.visual, |e, cx| e.select_only(Some(Path::new(&path)), cx));
        env.settle();
        let label = env.visual.update(|window, cx| {
            window.render_frame(cx);
            window.try_find(id).and_then(|card| card.label().map(str::to_string))
        });
        assert_eq!(label.as_deref(), Some(name), "{id}");
    }
}

#[gpui_kit::test]
fn an_archive_says_what_it_holds_and_opens_like_a_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("pack.zip");
    assert_eq!(env.body(), Some(Body::Archive));
    assert!(env.has("3 items"));
    pseudo_has(&mut env, || cards::items(3));
    assert!(env.has("4.9 KB when extracted"));
    assert!(env.has("2.0 KB as a ZIP file"));
    assert!(env.has("Open like a folder"));
    // A big compressed tar keeps no list.
    *env.fake.archive.borrow_mut() = Some(Ok(ArchiveFacts {
        format: "TAR".into(),
        packed: 10_000_000,
        entries: None,
        unpacked: None,
    }));
    env.explorer.update(&mut env.visual, |e, cx| e.select_only(None, cx));
    env.select("pack.zip");
    assert!(env.has("9.5 MB as a TAR file"));
    assert!(env.has("Opening it reads it from start to end once, to list what's in it."));
}

#[gpui_kit::test]
fn files_that_cannot_be_read_say_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    // Online-only: opening it downloads it.
    env.select("cloud.txt");
    assert_eq!(env.body(), Some(Body::OnlineOnly));
    assert!(env.has("This file is online-only. Opening it downloads it."));
    // Password-protected in an archive: the password box is there.
    env.select("locked.txt");
    assert_eq!(env.body(), Some(Body::Locked));
    assert!(env.has("This file is password-protected."));
    assert!(env.has("Password"), "the password box is labelled");
    // Unreadable for another reason: the archive's own words.
    env.select("stuck.txt");
    env.until("the reason arrives", |env| {
        env.has("This archive needs its other volume.")
    });
}

#[gpui_kit::test]
fn a_file_in_an_archive_that_asks_for_a_password_shows_the_password_box(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let path = env.path("inside.txt");
    env.fake.probes.borrow_mut().insert(
        path,
        Err(|| Unread::Read(glint_core::archive::Failure::Encrypted.into())),
    );
    env.select("inside.txt");
    assert!(env.has("It's password-protected: its preview takes the password."));
    assert!(env.has("Password"), "the box that asks for it");
    // Inside an archive Windows' previewer is never asked for, and it is shown from the archive: there is no
    // "Show in File Explorer" for the item itself (it shows the archive).
    assert_eq!(env.fake.count("show"), 0);
}

#[gpui_kit::test]
fn a_folder_offers_to_calculate_folder_sizes_and_shows_its_size_once_measured(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.disk.set_measured(
        &env.folder.clone(),
        Measured {
            total: 8192,
            sizes: vec![("sub".to_string(), 4096)],
            elapsed: 3.0,
            engine: "pdu".to_string(),
        },
    );
    env.select("sub");
    assert!(env.has("Calculate folder sizes"));
    assert!(!env.has("4.0 KB in total"));
    env.click("preview-folder-sizes");
    env.until("the size arrives", |env| env.has("4.0 KB in total"));
    assert!(
        !env.has("Calculate folder sizes"),
        "a measured folder has its size instead"
    );
    // Nothing selected: the folder's card says what the whole folder came to.
    env.explorer.update(&mut env.visual, |e, cx| e.select_only(None, cx));
    env.until("the folder's total", |env| env.has("25 items · 8.0 KB in total"));
    // Set apart by the separator the language words, which the pseudo-language marks.
    pseudo_has(&mut env, || {
        crate::i18n::join(
            &[
                cards::items(25),
                crate::t!("{size} in total", size = glint_model::format::format_size(8192)).to_string(),
            ],
            crate::i18n::Separator::Dot,
        )
    });
}

#[gpui_kit::test]
fn a_folder_in_the_recycle_bin_has_its_own_size_and_no_button(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("old");
    let size = glint_model::format::format_size(123_456);
    assert!(env.has(&format!("{size} in total")));
    assert!(!env.has("Calculate folder sizes"));
}

#[gpui_kit::test]
fn a_folder_that_is_not_where_the_tab_is_has_no_calculate_button(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let env = setup(cx);
    // A search result's folder is somewhere else than the folder on screen: sizing here would not reach it.
    let (mut visual, _card) = testing::open_window(cx, |window, cx| {
        cx.new(|cx| cards::FolderCard::new(folder(r"C:\elsewhere", "far"), window, cx))
    });
    visual.run_until_parked();
    let found = visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find_by_label("Calculate folder sizes").is_some()
    });
    assert!(!found);
    drop(env);
}
