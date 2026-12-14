//! What the frame around a previewer does: which previewer it makes, the views it offers, its buttons and its
//! "…" menu, and the details under it.

use super::*;
use crate::components::preview::quick_look;
use glint_model::file_types::DataFormat;

#[gpui_kit::test]
fn a_file_that_is_empty_or_unreadable_is_told_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let path = env.path("notes.txt");
    env.fake.texts.borrow_mut().insert(path, Ok(read_of("")));
    env.select("notes.txt");
    assert!(env.has("This file is empty."));
    let path = env.path("readme.md");
    env.fake.texts.borrow_mut().insert(
        path,
        Err(|| Unread::Read(std::io::Error::other("Access is denied. (os error 5)").into())),
    );
    env.select("readme.md");
    assert!(env.has("Access is denied. (os error 5)"));
}

#[gpui_kit::test]
fn markdown_is_rendered_and_can_be_shown_as_written_or_as_bytes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("readme.md");
    assert_eq!(env.body(), Some(Body::Markdown));
    // The "Show" group, with Rendered chosen.
    assert!(env.has("Show"));
    assert!(env.has("Rendered") && env.has("Source") && env.has("Hex"));
    env.click(("preview-view", 1usize));
    assert_eq!(env.body(), Some(Body::Text));
    env.click(("preview-view", 2usize));
    assert_eq!(env.body(), Some(Body::Hex));
    // The choice is kept from file to file; a file without that view is shown as it is.
    env.select("notes.txt");
    assert_eq!(env.body(), Some(Body::Hex), "a text file has bytes too");
    env.explorer.update(&mut env.visual, |e, cx| e.select_only(None, cx));
    env.select("sub");
    assert_eq!(env.body(), Some(Body::Folder), "a folder has no bytes");
    let view = env.visual.update(|_, cx| chosen(cx));
    view.update(&mut env.visual, |c, _| c.view = View::File);
}

#[gpui_kit::test]
fn json_is_a_tree_with_a_text_view(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("data.json");
    assert_eq!(env.body(), Some(Body::Tree(DataFormat::Json)));
    assert!(env.has("Tree") && env.has("Text"));
    env.click(("preview-view", 1usize));
    assert_eq!(env.body(), Some(Body::Text));
    let view = env.visual.update(|_, cx| chosen(cx));
    view.update(&mut env.visual, |c, _| c.view = View::File);
}

#[gpui_kit::test]
fn a_workbook_is_built_as_a_table(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("sheet.xlsx");
    assert_eq!(env.body(), Some(Body::Sheet));
    assert!(env.body_as::<SheetPreview>().is_some());
}

#[gpui_kit::test]
fn a_workbook_shows_a_table_or_windows_previewer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("sheet.xlsx");
    assert!(env.has("Table") && env.has("Previewer") && env.has("Hex"));
    // Previewer is the second button: Windows' own, over the icon.
    env.click(("preview-view", 1usize));
    assert_eq!(env.body(), Some(Body::Shell));
    assert!(
        env.fake
            .logged()
            .contains(&format!("show {PANE} {}", env.path("sheet.xlsx")))
    );
    let view = env.visual.update(|_, cx| chosen(cx));
    view.update(&mut env.visual, |c, _| c.view = View::File);
}

#[gpui_kit::test]
fn x_ray_is_offered_for_files_on_disk_and_opens_its_dialog(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    assert!(
        !env.has_id("preview-compare"),
        "one file alone has nothing to compare with"
    );
    // File X-Ray is rare: it is under the header's "…", after Show in File Explorer.
    assert_eq!(env.more_rows(), ["Show in File Explorer", "File X-Ray"]);
    env.click("preview-more");
    env.click(("menu-row", 1usize));
    assert!(env.dialog_open());
    // Not for a folder, a file in an archive or the Recycle Bin.
    env.visual.update(WindowExt::close_dialog);
    for name in ["sub", "inside.txt", "gone.txt"] {
        env.select(name);
        assert!(!env.more_rows().iter().any(|row| row.contains("X-Ray")), "{name}");
    }
}

#[gpui_kit::test]
fn the_arabic_interface_previews_arabic_names(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    testing::set_rtl(true);
    env.select("تقرير الربع.txt");
    assert_eq!(env.body(), Some(Body::Text));
    assert_eq!(env.header().as_deref(), Some("تقرير الربع.txt"));
    assert!(env.has(&format!("Location: {}", env.folder)));
    // An Arabic picture is decoded and drawn.
    env.select("صورة.bmp");
    let picture = env.picture();
    env.until("the picture decodes", |env| {
        picture.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    assert_eq!(picture.read_with(&env.visual, |p, _| p.dimensions()), Some((8, 4)));
    assert!(env.has("Picture: صورة.bmp"));
    // Quick Look names it too.
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    assert!(env.has("Quick Look: صورة.bmp"));
    env.press("escape");
    // Nothing selected: the folder's card in Arabic mirrors.
    env.explorer.update(&mut env.visual, |e, cx| e.select_only(None, cx));
    env.visual.run_until_parked();
    assert!(env.has("Select a file to preview it"));
    testing::set_rtl(false);
}

/// What is online-only would be downloaded to be read, and what is closed or locked can't be: nothing is asked of them.
#[gpui_kit::test]
fn nothing_is_read_of_an_item_that_is_not_here_to_be_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let states = [
        ("offline.jpg", attr::OFFLINE, Body::OnlineOnly),
        ("on open.jpg", attr::RECALL_ON_OPEN, Body::OnlineOnly),
        ("on data.mp4", attr::RECALL_ON_DATA_ACCESS, Body::OnlineOnly),
        ("closed.mp3", attr::CLOSED, Body::Closed),
        ("locked.jpg", attr::IN_ARCHIVE | attr::ENCRYPTED, Body::Locked),
    ];
    env.open_folder("states", |dir| {
        let with = |(name, attrs, _): &(&str, u32, Body)| FileEntry {
            attrs: *attrs,
            ..file(dir, name, 100, 1)
        };
        let mut entries: Vec<_> = states.iter().map(with).collect();
        entries.push(file(dir, "here.jpg", 100, 1));
        entries
    });
    let marks = |env: &mut Env| {
        let view = env.entry_view().expect("a preview");
        view.read_with(&env.visual, |v, _| v.marks().is_some())
    };
    for (name, _, body) in states {
        env.select(name);
        assert_eq!(env.body(), Some(body), "{name}");
        assert_eq!(env.header().as_deref(), Some(name));
        assert!(!marks(&mut env), "{name}: its marks are read from it");
    }
    assert_eq!(env.fake.count("media "), 0, "{:?}", env.fake.logged());
    // Several at once, one of them online-only.
    let paths = [env.path("here.jpg"), env.path("offline.jpg")];
    env.explorer.update(&mut env.visual, |e, cx| {
        e.set_selection(paths.iter().map(String::as_str), None, None, cx);
    });
    env.settle();
    assert!(matches!(env.shown(), Shown::Many(ref many) if many.writable && !many.readable));
    // One that is here has both.
    env.select("here.jpg");
    assert!(marks(&mut env));
    assert_eq!(env.fake.count("media "), 1);
}

#[gpui_kit::test]
fn a_photos_details_and_place_show_under_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    *env.fake.media.borrow_mut() = Some(Media {
        rows: vec![("Camera", "Canon EOS".into()), ("Place", "London".into())],
        place: Some([51.5, -0.12]),
    });
    env.select("photo.bmp");
    env.until("the details arrive", |env| env.has("Camera: Canon EOS"));
    assert!(env.has("Place: London"));
}

#[gpui_kit::test]
fn a_photos_details_are_translated_and_its_place_still_opens_the_map(cx: &mut TestAppContext) {
    use glint_model::i18n::{Language, speaking, translate};
    let _guard = testing::lock();
    let mut env = setup(cx);
    *env.fake.media.borrow_mut() = Some(Media {
        rows: vec![
            ("Camera", "Canon EOS".into()),
            (glint_core::media::PLACE, "London".into()),
        ],
        place: Some([51.5, -0.12]),
    });
    env.select("photo.bmp");
    env.until("the details arrive", |env| env.has("Camera: Canon EOS"));
    for language in [Language::ZhHans, Language::De, Language::Ar] {
        speaking(language, || {
            env.visual.update(|window, _| window.refresh());
            let camera = crate::kit::label_and_value(translate(language, "Camera"), "Canon EOS");
            assert!(env.has(&camera), "{language:?}: {camera}");
            let place = crate::kit::label_and_value(translate(language, "Place"), "London");
            let role = env.visual.update(|window, cx| {
                window.render_frame(cx);
                window.try_find_by_label(&place).and_then(|element| element.role())
            });
            assert_eq!(role, Some(Role::Link), "{language:?}: {place}");
            env.click(("preview-detail-link", 1usize));
            assert_eq!(
                env.visual.opened_url().as_deref(),
                Some("https://www.openstreetmap.org/?mlat=51.5&mlon=-0.12#map=16/51.5/-0.12"),
                "{language:?}"
            );
        });
    }
}

/// The folder the active tab is in, and what is selected there.
fn at(env: &Env) -> (String, Vec<String>) {
    env.explorer.read_with(&env.visual, |explorer, _| {
        let tab = explorer.active_tab().expect("a tab");
        let selected = tab.selection.iter().map(|path| path.display().to_string());
        (tab.location.text().into_owned(), selected.collect())
    })
}

#[gpui_kit::test]
fn the_location_goes_to_the_items_folder_with_it_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let (home, notes) = (env.folder.clone(), env.path("notes.txt"));
    // A listing of items from elsewhere, as a search's is.
    for look in [false, true] {
        env.folder.clone_from(&home);
        env.open_folder("found", |_| vec![file(&home, "notes.txt", 200, 1_700_000_000_000)]);
        env.explorer
            .update(&mut env.visual, |e, cx| e.select_only(Some(Path::new(&notes)), cx));
        env.settle();
        let location = format!("Location: {home}");
        assert_eq!(testing::role_of(&mut env.visual, &location), Some(Role::Link));
        if look {
            env.look();
            env.click(("quick-look-detail-link", 3usize));
        } else {
            env.click(("preview-detail-link", 3usize));
        }
        env.visual.run_until_parked();
        assert_eq!(at(&env), (home.clone(), vec![notes.clone()]));
        assert!(!env.dialog_open(), "Quick Look would be over the folder");
    }
}

#[gpui_kit::test]
fn each_detail_is_copied_by_a_button_of_its_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    assert!(env.has("Copy Type") && env.has("Copy Location"));
    env.click(("preview-detail-copy", 1usize));
    assert_eq!(
        testing::clipboard_text(&mut env.visual).as_deref(),
        Some("200 B (200 bytes)")
    );
    env.click(("preview-detail-copy", 3usize));
    assert_eq!(testing::clipboard_text(&mut env.visual), Some(env.folder.clone()));
}

#[gpui_kit::test]
fn the_actions_open_reveal_and_restore(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    env.click("preview-more");
    env.click(("menu-row", 0usize));
    assert!(
        env.fake.logged().contains(&format!("reveal {}", env.path("notes.txt"))),
        "{:?}",
        env.fake.logged()
    );
}

#[gpui_kit::test]
fn an_item_in_the_recycle_bin_is_restored_not_opened(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("gone.txt");
    assert!(env.has("Restore"));
    assert!(!env.has_id("preview-open") && !env.has_id("preview-more"));
    // It was deleted from somewhere: said under it.
    assert!(
        env.has(r"Deleted from: C:\Users\a\Documents"),
        "the place it goes back to"
    );
    // A folder there comes with its size, as Windows noted it.
    env.select("old");
    assert!(env.has("121 KB in total"));
}

#[gpui_kit::test]
fn the_chips_that_fit_the_pane_stay_in_the_row_and_the_rest_go_under_the_dots(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("photo.bmp");
    let picture = env.picture();
    env.until("the picture decodes", |env| {
        picture.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    let fits = |env: &mut Env, width: f32| picture.update(&mut env.visual, |p, _| p.chips_fitting(width));
    // A 280 px pane (248 inside its padding): the size, one chip and the dots; never a second line.
    assert_eq!(fits(&mut env, 248.), 1);
    // Wider: three of the four; very narrow: none, everything under the dots.
    assert_eq!(fits(&mut env, 400.), 3);
    assert_eq!(fits(&mut env, 120.), 0);
}
