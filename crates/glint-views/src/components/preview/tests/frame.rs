//! What the frame around a previewer does: which previewer it makes, the views it offers, its buttons and its
//! "…" menu, and the details under it.

use super::*;
use crate::components::preview::{Found, FoundAt, Passage, Quoted, SheetRow, quick_look, spot};
use crate::explorer::{FileOp, MoveItem, Taken};
use glint_model::file_types::DataFormat;
use glint_model::quote::Quote;
use glint_model::text::Segment;

#[gpui_kit::test]
fn a_file_that_is_empty_or_unreadable_is_told_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let path = env.path("notes.txt");
    env.fake.texts.borrow_mut().insert(path, Ok(read_of("")));
    env.select("notes.txt");
    assert!(env.has("This file is empty."));
    let path = env.path("readme.md");
    env.fake
        .texts
        .borrow_mut()
        .insert(path, Err(|| Unread::Read(std::io::Error::from_raw_os_error(5).into())));
    env.select("readme.md");
    assert!(env.has("Can't show this file · You don't have permission to read this file."));
}

#[gpui_kit::test]
fn markdown_is_rendered_and_can_be_shown_as_written_or_as_bytes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("readme.md");
    assert_eq!(env.body(), Some(Body::Markdown));
    // The "Show" group, with Rendered chosen.
    assert!(env.has("Show"));
    let on = |env: &mut Env| ["Rendered", "Source", "Hex"].map(|view| env.element(view).checked());
    assert_eq!(on(&mut env), [Some(true), Some(false), Some(false)]);
    env.click("preview-views-1");
    assert_eq!(env.body(), Some(Body::Text));
    assert_eq!(on(&mut env), [Some(false), Some(true), Some(false)]);
    env.click("preview-views-2");
    assert_eq!(env.body(), Some(Body::Hex));
    // The choice is kept from file to file; a file without that view is shown as it is.
    env.select("notes.txt");
    assert_eq!(env.body(), Some(Body::Hex), "a text file has bytes too");
    env.explorer.update(&mut env.visual, |e, cx| e.select_only(None, cx));
    env.select("sub");
    assert_eq!(env.body(), Some(Body::Folder), "a folder has no bytes");
    let view = env.visual.update(|_, cx| chosen(cx));
    view.update(&mut env.visual, |c, _| c.view = None);
}

/// At the foot of the sidebar there is little room. The file has it: one view, its details on a line, and no marks,
/// which the list has too.
#[gpui_kit::test]
fn at_the_foot_of_the_sidebar_the_file_has_the_room(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    assert!(env.has("Show") && env.has_id("preview-marks-block") && env.has_id("text-status"));
    let move_pane = |env: &mut Env| {
        env.visual.update(|_, cx| crate::components::preview::move_pane(cx));
        env.settle();
    };
    move_pane(&mut env);
    for around in ["preview-views", "preview-marks-block", "text-status"] {
        assert!(!env.has_id(around), "{around}");
    }
    // What the pointer brings is there for the keyboard and a screen reader all the same.
    assert!(env.has_id("text-toolbar") && env.has("Details"));
    // Another view chosen keeps the way back to the file's own.
    env.show_as(View::Hex);
    assert!(env.has("Show"));
    env.show_as(View::File);
    assert!(!env.has("Show"));
    move_pane(&mut env);
    assert!(env.has("Show") && env.has_id("preview-marks-block"));
}

/// They keep the pointer from the preview they lie over, which it is on all the same.
#[gpui_kit::test]
fn the_tools_that_come_with_the_pointer_stay_under_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let shows = |env: &mut Env, tools: &'static str, at: Point<Pixels>| {
        env.visual.simulate_mouse_move(at, None, Modifiers::none());
        testing::frames(&mut env.visual);
        // What they stand on is painted before them.
        testing::fills_in(&mut env.visual, tools)[0].a > 0.
    };
    let nowhere = point(px(1.), px(1.));
    // Over a picture there is one however much room there is.
    env.select("photo.bmp");
    let space = env.picture().read_with(&env.visual, |picture, _| picture.space());
    let button = testing::bounds_of(&mut env.visual, "preview-corner").center();
    assert!(!shows(&mut env, "preview-corner", nowhere));
    assert!(shows(&mut env, "preview-corner", space.center()));
    assert!(shows(&mut env, "preview-corner", button));

    env.visual.update(|_, cx| crate::components::preview::move_pane(cx));
    env.settle();
    for (file, all) in [
        ("photo.bmp", &["preview-corner", "preview-foot"][..]),
        ("notes.txt", &["text-toolbar"]),
    ] {
        env.select(file);
        for under in all {
            let on_it = testing::bounds_of(&mut env.visual, under).center();
            for tools in all {
                assert!(!shows(&mut env, tools, nowhere), "{tools}");
                assert!(shows(&mut env, tools, on_it), "{tools} with the pointer on {under}");
            }
        }
    }
}

#[gpui_kit::test]
fn json_is_a_tree_with_a_text_view(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("data.json");
    assert_eq!(env.body(), Some(Body::Tree(DataFormat::Json)));
    assert!(env.has("Tree") && env.has("Text"));
    env.click("preview-views-1");
    assert_eq!(env.body(), Some(Body::Text));
    let view = env.visual.update(|_, cx| chosen(cx));
    view.update(&mut env.visual, |c, _| c.view = None);
}

/// The bytes chosen for every file give way to it, as they do to the text for a line of that.
#[gpui_kit::test]
fn what_a_search_found_on_a_page_or_in_a_sheet_is_shown_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let files: [(&str, &[u8]); 4] = [
        ("a.pdf", b"%PDF"),
        ("b.pdf", b"%PDF"),
        ("c.xlsx", b"PK"),
        ("d.docx", b"PK"),
    ];
    env.open_files("paper", &files);
    env.show_as(View::Hex);
    let passage = Passage {
        page: 1,
        line: 1,
        first: 0..1,
        words: "a".into(),
    };
    let row = SheetRow {
        sheet: "Sales".into(),
        row: 1,
        first: Some(0..1),
        words: "a".into(),
    };
    let words = Segment {
        text: "a".into(),
        hit: true,
    };
    let quoted = Quoted {
        slide: None,
        line: Quote::new(&[words], 0).expect("there are words in it"),
    };
    for (name, at, body) in [
        ("a.pdf", FoundAt::Page(passage), Body::Pdf),
        ("c.xlsx", FoundAt::Row(row), Body::Sheet),
        ("d.docx", FoundAt::Quote(quoted), Body::Document),
    ] {
        env.select(name);
        assert_eq!(env.body(), Some(Body::Hex));
        let path = env.path(name);
        env.visual.update(|_, cx| spot(cx, Found { path, at }));
        env.settle();
        assert_eq!(env.body(), Some(body));
    }
    env.select("b.pdf");
    assert_eq!(env.body(), Some(Body::Hex));
    let view = env.visual.update(|_, cx| chosen(cx));
    view.update(&mut env.visual, |c, _| c.view = None);
}

/// Bug: a search's line pressed in the list opened these files as a tree, a page or bytes, at their top.
#[gpui_kit::test]
fn a_line_that_a_search_found_is_shown_in_the_files_text(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_files(
        "code",
        &[("a.json", b"{}"), ("b.json", b"{}"), ("c.md", b"#"), ("d.txt", b"x")],
    );
    for name in ["a.json", "b.json", "c.md", "d.txt"] {
        let text = Ok(read_of("[\n1,\n2\n]\n"));
        env.fake.texts.borrow_mut().insert(env.path(name), text);
    }
    let press_line = |env: &mut Env, name: &str, line| {
        let path = env.path(name);
        env.visual.update(|_, cx| spot(cx, Found::line(&path, line)));
        env.settle();
    };
    let tree = Some(Body::Tree(DataFormat::Json));
    env.select("a.json");
    assert_eq!(env.body(), tree);
    press_line(&mut env, "a.json", 3);
    assert_eq!(env.body(), Some(Body::Text));
    let view = env.entry_view().expect("a preview");
    assert_eq!(env.selected_in(&view), "2");
    // Bug: the pane had shown it, so Quick Look had the tree.
    env.look();
    env.settle();
    let view = env.looked();
    assert_eq!(env.selected_in(&view), "2");
    env.press("escape");
    env.settle();
    // The switch says so, and leads back.
    assert_eq!(env.element("Text").checked(), Some(true));
    env.click("preview-views-0");
    assert_eq!(env.body(), tree);
    // It was for that file alone.
    press_line(&mut env, "a.json", 2);
    env.select("b.json");
    assert_eq!(env.body(), tree);
    // One that wasn't looked at isn't for a preview of the file after others.
    press_line(&mut env, "a.json", 3);
    env.select("d.txt");
    env.select("a.json");
    assert_eq!(env.body(), tree);

    // Bytes chosen for every file give way to it too, and so does a page, in Quick Look as well.
    env.show_as(View::Hex);
    env.select("d.txt");
    press_line(&mut env, "d.txt", 2);
    assert_eq!(env.body(), Some(Body::Text));
    env.show_as(View::File);
    press_line(&mut env, "c.md", 3);
    env.look();
    env.press("left");
    env.settle();
    assert_eq!(env.looked_at().as_deref(), Some("c.md"));
    let view = env.looked();
    assert_eq!(env.selected_in(&view), "2");
}

/// A download that broke off isn't a damaged picture or a video to convert.
#[gpui_kit::test]
fn a_file_with_nothing_in_it_is_called_empty(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_files("empty", &[("photo.jpg", b""), ("movie.mp4", b"")]);
    for name in ["photo.jpg", "movie.mp4"] {
        env.fake.texts.borrow_mut().insert(env.path(name), Ok(read_of("")));
        env.select(name);
        assert!(env.has("This file is empty."), "{name}");
    }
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
    env.click("preview-views-1");
    assert_eq!(env.body(), Some(Body::Shell));
    assert!(
        env.fake
            .logged()
            .contains(&format!("show 1 {}", env.path("sheet.xlsx")))
    );
    let view = env.visual.update(|_, cx| chosen(cx));
    view.update(&mut env.visual, |c, _| c.view = None);
}

#[gpui_kit::test]
fn a_document_shows_its_text_or_windows_previewer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_files("docs", &[("letter.docx", b"PK")]);
    env.select("letter.docx");
    assert_eq!(env.body(), Some(Body::Document));
    let path = env.path("letter.docx");
    assert_eq!(env.fake.logged(), [format!("document {path}")], "Windows isn't asked");
    let shown = ["Text", "Previewer", "Hex"].map(|view| env.element(view).checked());
    assert_eq!(shown, [Some(true), Some(false), Some(false)]);
    env.click("preview-views-1");
    assert_eq!(env.body(), Some(Body::Shell));
    assert!(env.fake.logged().contains(&format!("show 1 {path}")));
    let view = env.visual.update(|_, cx| chosen(cx));
    view.update(&mut env.visual, |c, _| c.view = None);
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
    let open = |env: &mut Env| testing::by_id(&mut env.visual, "preview-more").expanded();
    assert_eq!(open(&mut env), Some(false));
    env.click("preview-more");
    assert_eq!(open(&mut env), Some(true));
    env.choose("File X-Ray");
    assert!(env.dialog_open());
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
    assert_eq!(picture.read_with(&env.visual, |p, _| p.dimensions()), Some((8., 4.)));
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
    assert!(matches!(env.shown(), Shown::Many(ref many) if many.writable && !many.takes_marks));
    // One that is here has both.
    env.select("here.jpg");
    assert!(marks(&mut env));
    assert_eq!(env.fake.count("media "), 1);
}

#[gpui_kit::test]
fn a_photos_details_and_place_show_under_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_details();
    *env.fake.media.borrow_mut() = Some(Media {
        rows: vec![("Camera", "Canon EOS".into()), ("Place", "London".into())],
        place: Some([51.5, -0.12]),
        ..Media::default()
    });
    env.select("photo.bmp");
    env.until("the details arrive", |env| env.has("Camera: Canon EOS"));
    assert!(env.has("Place: London"));
}

/// The date of a photo in the Gallery is when it was taken, which isn't called when it was modified there.
#[gpui_kit::test]
fn a_photo_in_the_gallery_has_a_date_and_is_not_said_to_be_modified_then(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_details();
    let home = env.folder.clone();
    let path = env.path("photo.bmp");
    let photo = file(&home, "photo.bmp", 200, 1_590_000_000_000);
    env.disk.folder(&home, vec![photo.clone()]);
    env.disk.folder(glint_model::paths::GALLERY, vec![photo]);
    for (place, label) in [(glint_model::paths::GALLERY, "Date"), (home.as_str(), "Modified")] {
        env.explorer.update(&mut env.visual, |e, cx| {
            e.navigate(Location::parse(place), NavOptions::default(), cx);
        });
        env.settle();
        env.explorer
            .update(&mut env.visual, |e, cx| e.select_only(Some(Path::new(&path)), cx));
        env.settle();
        let date = glint_model::format::format_full_date(1_590_000_000_000);
        let shown: Vec<_> = ["Date", "Modified"]
            .into_iter()
            .filter(|label| env.has(&crate::kit::label_and_value(label, &date)))
            .collect();
        assert_eq!(shown, [label], "{place}");
    }
}

#[gpui_kit::test]
fn a_photos_details_are_translated_and_its_place_still_opens_the_map(cx: &mut TestAppContext) {
    use glint_model::i18n::{Language, speaking, translate};
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_details();
    *env.fake.media.borrow_mut() = Some(Media {
        rows: vec![
            ("Camera", "Canon EOS".into()),
            (glint_core::media::PLACE, "London".into()),
        ],
        place: Some([51.5, -0.12]),
        ..Media::default()
    });
    env.select("photo.bmp");
    env.until("the details arrive", |env| env.has("Camera: Canon EOS"));
    for language in [
        Language::ZhHans,
        Language::De,
        Language::Ar,
        Language::Ru,
        Language::Es,
        Language::Pl,
        Language::PtBr,
        Language::He,
        Language::Vi,
        Language::Uk,
    ] {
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

#[gpui_kit::test]
fn the_button_that_copies_a_detail_comes_with_the_keyboard_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_details();
    env.select("notes.txt");
    for button in ["Copy Type", "Copy Location"] {
        testing::assert_comes_with_tab(&mut env.visual, button, |cx| {
            testing::element(cx, button).expect(button)
        });
    }
}

/// The folder the active tab is in, and what is selected there.
pub(super) fn at(env: &Env) -> (String, Vec<String>) {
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
    env.open_details();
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

/// Folded to their line, the details still name the folder, and the name still leads there.
#[gpui_kit::test]
fn the_folder_on_the_details_line_goes_to_the_items_folder_with_it_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let (home, notes) = (env.folder.clone(), env.path("notes.txt"));
    for look in [false, true] {
        env.folder.clone_from(&home);
        env.open_folder("found", |_| vec![file(&home, "notes.txt", 200, 1_700_000_000_000)]);
        env.explorer
            .update(&mut env.visual, |e, cx| e.select_only(Some(Path::new(&notes)), cx));
        env.settle();
        assert!(!env.details_open() && !env.has("Copy Location"), "only the line");
        let location = format!("Location: {home}");
        assert_eq!(testing::role_of(&mut env.visual, &location), Some(Role::Link));
        if look {
            env.look();
            env.click("quick-look-details-folder");
        } else {
            env.click("preview-details-folder");
        }
        env.visual.run_until_parked();
        assert_eq!(at(&env), (home.clone(), vec![notes.clone()]));
        assert!(!env.dialog_open(), "Quick Look would be over the folder");
    }
}

#[gpui_kit::test]
fn the_details_are_a_line_that_opens_their_rows_and_they_stay_as_they_were_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    // At rest: what the file is, how big and from when, and no row.
    let line = testing::by_id(&mut env.visual, "preview-details-brief");
    let said = line.label().map(str::to_string).expect("the line says it");
    assert!(said.contains("200 B") && !said.contains("bytes"), "{said}");
    assert!(!env.has_id("preview-details") && !env.has("Copy Type"));
    let toggle = |env: &mut Env| testing::by_id(&mut env.visual, "preview-details-toggle");
    assert_eq!(
        (
            toggle(&mut env).role(),
            toggle(&mut env).label(),
            toggle(&mut env).expanded()
        ),
        (Some(Role::Button), Some("Details"), Some(false))
    );
    let at = toggle(&mut env).bounds();
    env.click("preview-details-toggle");
    assert!(env.details_open(), "kept with the settings");
    assert_eq!(toggle(&mut env).expanded(), Some(true));
    assert!(env.has("Size: 200 B (200 bytes)") && env.has("Copy Type"));
    // The rows open over the strip, so the button is still under the pointer that pressed it.
    assert_eq!(toggle(&mut env).bounds(), at);
    let rows = testing::bounds_of(&mut env.visual, "preview-details");
    assert!(rows.bottom() <= at.top(), "the rows are over it: {rows:?} {at:?}");
    // They say all of it, and the line says none of it twice.
    assert!(!env.has_id("preview-details-brief") && !env.has_id("preview-details-folder"));
    // The next file has them open, and so has Quick Look.
    env.select("readme.md");
    assert!(env.has("Copy Type"));
    env.look();
    assert!(env.has_id("quick-look-details"));
    // Folded there, they are folded in the pane too.
    let at = testing::bounds_of(&mut env.visual, "quick-look-details-toggle");
    env.click("quick-look-details-toggle");
    assert!(!env.details_open());
    assert!(!env.has_id("quick-look-details") && !env.has_id("preview-details"));
    assert_eq!(testing::bounds_of(&mut env.visual, "quick-look-details-toggle"), at);
    // The words of the line open them as the button does.
    env.click("quick-look-details-brief");
    assert!(env.details_open() && env.has_id("quick-look-details"));
}

/// The strip was a column of dots, two boxes and a table, some 280 px of every preview.
#[gpui_kit::test]
fn at_rest_the_strip_under_a_preview_is_a_row_or_two(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    let row = testing::bounds_of(&mut env.visual, "preview-details-toggle")
        .size
        .height;
    // In the pane the marks and the line may not fit beside each other.
    let pane = testing::bounds_of(&mut env.visual, "preview-below").size.height;
    assert!(pane <= row * 2. + px(16.), "{pane:?}");
    env.look();
    let look = testing::bounds_of(&mut env.visual, "quick-look-below");
    assert!(look.size.height <= row + px(14.), "one row: {look:?}");
    // The line ends where the strip does, with the marks at the strip's start.
    let (marks, line) = (
        testing::bounds_of(&mut env.visual, "quick-look-marks-block"),
        testing::bounds_of(&mut env.visual, "quick-look-details-line"),
    );
    assert!(
        marks.right() <= line.left() && line.right() > look.right() - px(16.),
        "{marks:?} {line:?}"
    );
}

/// A photo says a good deal of itself. Its rows are scrolled where they are taller than the room, and the marks and
/// the button that folds the rows stay in sight under them.
#[gpui_kit::test]
fn in_a_low_pane_the_open_rows_scroll_over_the_marks_which_stay_in_sight(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_details();
    let said = [
        "Taken",
        "Camera",
        "Lens",
        "Exposure",
        "Dimensions",
        "Title",
        "Artist",
        "Album",
    ];
    *env.fake.media.borrow_mut() = Some(Media {
        rows: said.iter().map(|label| (*label, "Canon EOS".into())).collect(),
        ..Media::default()
    });
    env.select("photo.bmp");
    env.until("the details arrive", |env| env.has("Camera: Canon EOS"));
    env.visual.simulate_resize(size(px(900.), px(420.)));
    let frame = testing::bounds_of(&mut env.visual, "preview-entry");
    let strip = testing::bounds_of(&mut env.visual, "preview-below");
    assert!(
        strip.size.height <= frame.size.height / 2. + px(1.),
        "{strip:?} in {frame:?}"
    );
    let (rows, table) = (
        testing::bounds_of(&mut env.visual, "preview-details-rows"),
        testing::bounds_of(&mut env.visual, "preview-details"),
    );
    assert!(
        table.size.height > rows.size.height + px(20.),
        "the rows don't fit: {table:?} in {rows:?}"
    );
    let in_sight = |env: &mut Env, id: &'static str| {
        let part = testing::bounds_of(&mut env.visual, id);
        strip.top() <= part.top() && part.bottom() <= strip.bottom() && rows.bottom() <= part.top()
    };
    assert!(in_sight(&mut env, "preview-details-toggle") && in_sight(&mut env, "preview-marks-block"));
    // The last row is scrolled to.
    let last = |env: &mut Env| env.element(&format!("Location: {}", env.folder.clone())).bounds();
    assert!(last(&mut env).bottom() > rows.bottom(), "{:?}", last(&mut env));
    env.visual.update(|window, cx| {
        window.scroll(
            "preview-details-rows",
            ScrollDelta::Pixels(point(px(0.), px(-600.))),
            cx,
        );
    });
    assert!(
        last(&mut env).bottom() <= rows.bottom() + px(0.5),
        "{:?} in {rows:?}",
        last(&mut env)
    );
    assert!(
        in_sight(&mut env, "preview-details-toggle"),
        "which moves nothing under the rows"
    );
}

#[gpui_kit::test]
fn the_details_line_is_reached_and_pressed_with_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    let on = |env: &mut Env, id: &'static str| testing::by_id(&mut env.visual, id).focused() == Some(true);
    let reached = |env: &mut Env, id: &'static str| {
        (0..200).any(|_| {
            env.press("tab");
            on(env, id)
        })
    };
    // In a window just opened nothing has the keyboard, and a key goes nowhere.
    env.visual.update(|window, cx| {
        if window.focused(cx).is_none() {
            window.focus_next(cx);
        }
    });
    assert!(reached(&mut env, "preview-details-folder"), "Tab gets to the folder");
    assert!(reached(&mut env, "preview-details-toggle"), "and then to the button");
    env.press("enter");
    assert!(env.details_open());
    assert!(on(&mut env, "preview-details-toggle"), "the keyboard stays on it");
    env.press("space");
    assert!(!env.details_open());
}

#[gpui_kit::test]
fn each_detail_is_copied_by_a_button_of_its_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    assert!(!env.has("Copy Type"), "the rows are folded to their line");
    env.open_details();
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
fn an_item_in_the_recycle_bin_is_restored_not_opened(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("gone.txt");
    assert!(env.has("Restore"));
    assert!(!env.has_id("preview-open"));
    // It was deleted from somewhere: said under it.
    assert!(
        env.has(r"Deleted from: C:\Users\a\Documents"),
        "the place it goes back to"
    );
    env.click("preview-restore");
    // It has left the list. Deleted again, it is there for the menu's row.
    env.disk.folder(&env.folder, entries(&env.folder));
    env.explorer
        .update(&mut env.visual, |e, cx| e.reload(None, cx).detach());
    env.select("gone.txt");
    env.choose_from_menu("Restore");
    let back = FileOp::Restore {
        items: vec![MoveItem {
            path: env.path("gone.txt").into(),
            folder: r"C:\Users\a\Documents".into(),
            name: "gone.txt".into(),
        }],
        taken: Taken::Ask,
    };
    assert_eq!(
        env.disk.ops(),
        [back.clone(), back],
        "by its button, and by the menu's row"
    );
    // A folder there comes with its size, as Windows noted it.
    env.select("old");
    assert!(env.has("121 KB in total"));
}
