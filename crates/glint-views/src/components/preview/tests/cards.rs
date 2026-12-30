//! The cards: folders, archives, the Gallery and Recent, and the files that can't be read.

use super::*;
use crate::components::preview::{cards, pane};
use crate::explorer::ExplorerEvent;

#[gpui_kit::test]
fn a_folder_shows_what_is_directly_inside_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("sub");
    assert_eq!(env.body(), Some(Body::Folder));
    assert!(env.has("1 folder and 2 files"));
    assert!(env.has("2.9 KB in files directly inside"));
}

/// It said "2.9 KB in files directly inside" and "2.9 KB in total", or offered to measure what it had just counted.
#[gpui_kit::test]
fn a_folder_with_no_folder_in_it_says_its_size_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let holds = |env: &mut Env, folders, files, bytes| {
        *env.fake.counts.borrow_mut() = Some(Ok(Counts { folders, files, bytes }));
        env.select("a.txt");
        env.select("sub");
    };
    holds(&mut env, 0, 3, 3000);
    assert!(env.has("3 files"));
    assert!(env.has("2.9 KB in total"));
    assert!(!env.has_id("preview-folder-bytes"));
    assert!(!env.has("Calculate folder sizes"), "it is known");
    holds(&mut env, 0, 0, 0);
    assert!(env.has("Empty"));
    assert!(!env.has_id("preview-folder-total") && !env.has("Calculate folder sizes"));
    holds(&mut env, 1, 0, 0);
    assert!(env.has("1 folder") && env.has("Calculate folder sizes"));
}

/// Bug: a log in the folder grew, the list said so once the sizes were measured again, and the card beside it didn't.
#[gpui_kit::test]
fn a_folder_that_was_measured_to_be_another_size_is_counted_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let holds = |env: &Env, bytes| {
        let counts = Counts {
            folders: 0,
            files: 1,
            bytes,
        };
        *env.fake.counts.borrow_mut() = Some(Ok(counts));
    };
    holds(&env, 1024);
    env.select("sub");
    assert!(env.has("1.0 KB in total"));
    holds(&env, 4096);
    let measured = |sub| Measured {
        total: 8192,
        sizes: vec![("sub".to_string(), sub)],
        elapsed: 3.0,
        engine: "pdu".to_string(),
        on_disk: None,
    };
    env.disk.set_measured(&env.folder.clone(), measured(4096));
    let asked = env.fake.count("count ");
    env.explorer.update(&mut env.visual, Explorer::calc_sizes);
    env.until("it is counted again", |env| env.has("4.0 KB in total"));
    assert_eq!(env.fake.count("count "), asked + 1);
    // Bug: a size that its files never come to was counted for again with each folder that was measured.
    env.disk.set_measured(&env.folder.clone(), measured(5000));
    for _ in 0..3 {
        env.explorer.update(&mut env.visual, Explorer::calc_sizes);
        env.settle();
    }
    assert_eq!(env.fake.count("count "), asked + 2);
    // Bug: one that they had agreed on since wasn't, when it was measured to be so once more.
    for (size, times) in [(4096, 2), (5000, 3)] {
        env.disk.set_measured(&env.folder.clone(), measured(size));
        env.explorer.update(&mut env.visual, Explorer::calc_sizes);
        env.settle();
        assert_eq!(env.fake.count("count "), asked + times);
    }
}

#[gpui_kit::test]
fn a_folder_that_cannot_be_listed_says_why_and_is_counted_again_on_request(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    *env.fake.counts.borrow_mut() = Some(Err(|| {
        CountError::List(glint_core::fsx::ListError::other("C:\\sub", "Access is denied."))
    }));
    env.select("sub");
    assert!(env.has("Can't open this folder · Access is denied."));
    assert!(env.has_id("preview-folder"), "the rest of the card stays");
    *env.fake.counts.borrow_mut() = None;
    env.click("preview-try-again");
    assert!(env.has("1 folder and 2 files"));
    assert!(!env.has_id("preview-trouble"));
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

/// A password opened its list of files, which stayed on screen when Glint had forgotten that.
#[gpui_kit::test]
fn an_archive_is_read_again_once_its_password_is_forgotten(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("pack.zip");
    assert!(env.has("3 items"));
    *env.fake.archive.borrow_mut() = Some(Err(|| glint_core::archive::Error::from(Failure::Encrypted).into()));
    let [this, other] = ["PACK.ZIP", "pack.zip.7z"].map(|name| env.path(name));
    for (forgotten, is_shown) in [(other, true), (this, false)] {
        env.explorer
            .update(&mut env.visual, |_, cx| cx.emit(ExplorerEvent::Locked(vec![forgotten])));
        env.settle();
        assert_eq!(env.has("3 items"), is_shown);
    }
}

#[gpui_kit::test]
fn an_archive_that_cannot_be_listed_says_why_and_still_opens(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    *env.fake.archive.borrow_mut() = Some(Err(|| {
        let locked = std::io::Error::from_raw_os_error(32);
        glint_core::archive::Error::from(Failure::Io(locked.into())).into()
    }));
    env.select("pack.zip");
    assert!(env.has("Can't show this file · Another app is using this file, so it can't be read right now."));
    assert!(env.has("Open like a folder"));
    *env.fake.archive.borrow_mut() = None;
    env.click("preview-try-again");
    assert!(env.has("3 items"));
}

/// A card that is taller than its place is scrolled there, rather than cut off at its top and bottom.
#[gpui_kit::test]
fn a_card_scrolls_where_the_pane_is_too_low_for_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("pack.zip");
    let open = |env: &mut Env| {
        let button = testing::by_id(&mut env.visual, "preview-archive-open").bounds();
        let card = testing::by_id(&mut env.visual, "preview-archive").bounds();
        (card.top() <= button.top() && button.bottom() <= card.bottom(), button)
    };
    assert!(open(&mut env).0, "all of it fits");
    env.visual.simulate_resize(size(px(900.), px(230.)));
    let (inside, at_first) = open(&mut env);
    assert!(!inside, "{at_first:?}");
    env.visual.update(|window, cx| {
        window.scroll("preview-archive", ScrollDelta::Pixels(point(px(0.), px(-400.))), cx);
    });
    let (inside, then) = open(&mut env);
    assert!(inside, "{at_first:?} -> {then:?}");
}

#[gpui_kit::test]
fn a_file_in_a_closed_folder_offers_access_to_the_folder_on_screen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let secret = "C:\\secret";
    let plans = || file(secret, "plans.txt", 5, 5);
    let closed = || {
        let mut entry = plans();
        entry.attrs |= attr::CLOSED;
        entry
    };
    // Found by a search, the file is in another folder than the one on screen.
    env.open_folder("found", |_| vec![closed()]);
    env.folder = secret.to_string();
    env.select("plans.txt");
    assert!(env.has_id("preview-closed"));
    assert!(!env.has_id("preview-get-access"));

    env.disk.index_folder(secret, vec![closed()]);
    env.explorer.update(&mut env.visual, |e, cx| {
        e.navigate(Location::parse(secret), NavOptions::default(), cx);
    });
    env.settle();
    env.select("plans.txt");
    assert!(env.has_id("preview-closed"));
    // Windows lets this account in.
    env.disk.folder(secret, vec![plans()]);
    env.click("preview-get-access");
    env.settle();
    assert!(!env.has_id("preview-closed"));
    assert_eq!(env.body(), Some(Body::Text));
}

#[gpui_kit::test]
fn a_file_kept_online_is_read_once_it_is_downloaded(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let sky = |attrs| FileEntry {
        attrs,
        ..file("C:\\sky", "cloud.txt", 400, 4)
    };
    env.disk.folder("C:\\sky", vec![sky(attr::RECALL_ON_DATA_ACCESS)]);
    env.folder = "C:\\sky".to_string();
    env.explorer.update(&mut env.visual, |e, cx| {
        e.navigate(Location::parse("C:\\sky"), NavOptions::default(), cx);
    });
    env.settle();
    env.select("cloud.txt");
    assert_eq!(env.body(), Some(Body::OnlineOnly));
    assert!(env.has("This file is online-only. Opening it downloads it."));
    // Its time of writing stays as it was.
    env.disk.folder("C:\\sky", vec![sky(0)]);
    env.explorer
        .update(&mut env.visual, |e, cx| e.reload(None, cx).detach());
    env.settle();
    assert_eq!(env.body(), Some(Body::Text));
}

#[gpui_kit::test]
fn files_that_cannot_be_read_say_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    // Password-protected in an archive: the password box is there.
    env.select("locked.txt");
    assert_eq!(env.body(), Some(Body::Locked));
    assert!(env.has("This file is password-protected."));
    assert!(env.has("Password"), "the password box is labelled");
    // Unreadable for another reason: the archive's own words.
    env.select("stuck.txt");
    let missing = "Glint can't read it: it goes on in the next volume (“pack.r00”), which isn't there.";
    let line = format!("Can't show this file · {missing}");
    env.until("the reason arrives", |env| env.has(&line));
    // The volume may be put beside it.
    assert_eq!(env.fake.count("why_locked"), 1);
    env.click("preview-try-again");
    env.until("the reason arrives again", |env| env.has(&line));
    assert_eq!(env.fake.count("why_locked"), 2);
}

#[gpui_kit::test]
fn a_file_in_an_archive_that_asks_for_a_password_shows_the_password_box(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let path = env.path("inside.txt");
    env.fake
        .texts
        .borrow_mut()
        .insert(path, Err(|| Unread::Read(Failure::Encrypted.into())));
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
            on_disk: None,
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
fn a_folder_says_what_it_takes_up_on_the_disk_where_settings_has_it_said(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.disk.set_measured(
        &env.folder.clone(),
        Measured {
            total: 8192,
            sizes: vec![("sub".to_string(), 4096)],
            elapsed: 3.0,
            engine: "index".to_string(),
            on_disk: Some(glint_core::sizes::SizesOnDisk::Known {
                total: 2048,
                sizes: vec![1024],
            }),
        },
    );
    let say = |env: &mut Env, on| {
        env.visual
            .update(|_, cx| crate::state::update(cx, |settings| settings.say_on_disk(on)));
        env.settle();
    };
    say(&mut env, true);
    env.select("sub");
    env.explorer.update(&mut env.visual, Explorer::calc_sizes);
    env.until("the size arrives", |env| env.has("4.0 KB in total"));
    assert!(env.has("1.0 KB on disk"));
    say(&mut env, false);
    env.until("switched off", |env| !env.has("1.0 KB on disk"));
    assert!(env.has("4.0 KB in total"));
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
fn a_folders_picture_is_small_where_the_card_would_be_cut(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let env = setup(cx);
    let (mut visual, _card) = testing::open_window(cx, |_, cx| {
        cx.new(|cx| cards::FolderCard::new(folder(r"C:\elsewhere", "far"), cx))
    });
    let mut last_line = |high: f32| {
        visual.simulate_resize(size(px(360.), px(high)));
        for _ in 0..3 {
            visual.update(TestWindowExt::render_frame);
            visual.run_until_parked();
        }
        visual.update(|window, _| f32::from(window.find("preview-folder-bytes").bounds().bottom()))
    };
    let whole = last_line(500.) - 250.;
    assert!(last_line(205.) <= 205., "all of it is there");
    assert!(
        (last_line(500.) - 250. - whole).abs() < 1.,
        "with more room it is as it was"
    );
    drop(env);
}

#[gpui_kit::test]
fn a_folder_that_is_not_where_the_tab_is_has_no_calculate_button(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let env = setup(cx);
    // A search result's folder is somewhere else than the folder on screen: sizing here would not reach it.
    let (mut visual, _card) = testing::open_window(cx, |_, cx| {
        cx.new(|cx| cards::FolderCard::new(folder(r"C:\elsewhere", "far"), cx))
    });
    visual.run_until_parked();
    let found = visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find_by_label("Calculate folder sizes").is_some()
    });
    assert!(!found);
    drop(env);
}
