//! Going through an archive in its preview: into its folders, from file to file, and in Quick Look.

use super::*;
use crate::components::preview::archive::ArchiveCard;
use crate::dialogs::password;
use crate::explorer::{ArchiveJob, ExplorerEvent, Handoff, ListKind};
use glint_win::security::secret::Secret;

/// Selects `pack.zip`, which holds the folders "docs", with two files, and "empty", three files and an archive with
/// one.
fn open_pack(env: &mut Env) -> String {
    let pack = env.path("pack.zip");
    let [docs, empty, inner] = ["docs", "empty", "inner.zip"].map(|name| format!("{pack}\\{name}"));
    let files = |place: &str, names: &[&str]| -> Vec<FileEntry> {
        let numbered = names.iter().zip(1..);
        numbered.map(|(name, at)| file(place, name, 10, at)).collect()
    };
    let mut held = files(&pack, &["a.txt", "b.txt", "c.txt", "inner.zip"]);
    held.extend([folder(&pack, "docs"), folder(&pack, "empty")]);
    env.disk
        .archive_folder(&pack, &pack, held)
        .archive_folder(&docs, &pack, files(&docs, &["one.txt", "two.txt"]))
        .archive_folder(&empty, &pack, Vec::new())
        .archive_folder(&inner, &pack, files(&inner, &["deep.txt"]));
    env.select("pack.zip");
    pack
}

/// The folder of the archive on screen in the pane, by its bar.
fn place(env: &mut Env) -> Option<String> {
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        let name = window.try_find("preview-walk-name")?;
        name.label().map(str::to_string)
    })
}

/// Clicks the row `row` of the pane's list.
fn click_row(env: &mut Env, row: usize) {
    env.click(("preview-inside-row", row));
    env.settle();
}

/// Whether the element is in Quick Look. The pane under it may show the same.
fn is_looked_at(element: &ElementSnapshot) -> bool {
    element.path().contains(&"quick-look-entry".into())
}

/// The names in Quick Look's list.
fn looked_into(env: &mut Env) -> Vec<String> {
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        let rows = (0_usize..).map_while(|row| {
            let found = window.find_all(("preview-inside-row", row));
            found.into_iter().find(is_looked_at)
        });
        rows.filter_map(|row| row.label().map(str::to_string)).collect()
    })
}

/// What a screen reader says where the keyboard is.
fn heard(env: &mut Env) -> String {
    testing::heard(&mut env.visual)
}

/// The files in the archive that were to be copied or opened, in order.
fn asked_for(env: &Env) -> (Rc<RefCell<Vec<String>>>, impl Sized + use<>) {
    let asked = Rc::new(RefCell::new(Vec::new()));
    let into = asked.clone();
    let subscription = env.visual.cx.update(|cx| {
        cx.subscribe(&env.explorer, move |_, event: &ExplorerEvent, _| match event {
            ExplorerEvent::FromArchive(ArchiveJob::ToClipboard { paths }) => {
                into.borrow_mut()
                    .extend(paths.iter().map(|path| format!("copy {path}")));
            }
            ExplorerEvent::Handoff(Handoff::ArchivedFile(entry)) => {
                into.borrow_mut().push(format!("open {}", entry.path.display()));
            }
            _ => {}
        })
    });
    (asked, subscription)
}

/// Every password is the right one.
struct Opens;

impl password::Backend for Opens {
    fn unlock(&self, _: String, _: Secret) -> password::Fut<()> {
        Box::pin(async { Ok(()) })
    }
}

/// Types a password into the box under `asks`, the one in Quick Look while that is open, and presses Enter. `opened`
/// puts on the disk what is read with it.
fn give_password(env: &mut Env, asks: &str, opened: impl FnOnce(&Env)) {
    let at = env.visual.update(|window, cx| {
        window.render_frame(cx);
        let boxes = window.find_all_by_label("Password");
        let looked = boxes.iter().find(|found| is_looked_at(found));
        let found = looked.or_else(|| boxes.first());
        found.map(|found| found.bounds().center())
    });
    env.visual
        .simulate_click(at.expect("it asks for a password"), Modifiers::none());
    env.type_in("secret");
    opened(env);
    env.press("enter");
    env.until("the password opens it", |env| {
        env.visual.update(|window, _| window.find_all_by_label(asks).is_empty())
    });
    env.settle();
}

#[gpui_kit::test]
fn an_archives_folders_are_gone_through_in_the_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let pack = open_pack(&mut env);
    assert!(env.has("3 items"), "the card is over the list");
    assert!(env.has("docs") && env.has("c.txt") && env.has("inner.zip"));

    click_row(&mut env, 0);
    assert_eq!(place(&mut env).as_deref(), Some("docs"));
    assert!(env.has("one.txt") && !env.has("a.txt"));
    assert_eq!(env.header().as_deref(), Some("pack.zip"));
    let tab = env.explorer.read_with(&env.visual, |explorer, _| {
        explorer.active_tab().map(|tab| tab.location.clone())
    });
    assert!(
        tab.is_some_and(|at| at.same(&Location::parse(&env.folder))),
        "the tab stays where it is"
    );

    // Back it goes to the folder it was in, with the keyboard.
    env.click("preview-walk-back");
    env.settle();
    assert_eq!(place(&mut env), None);
    assert!(
        heard(&mut env).starts_with("docs, ListBoxOption"),
        "{}",
        heard(&mut env)
    );

    // An archive in the archive is gone into as a folder is.
    env.press("end");
    env.press("enter");
    env.settle();
    assert_eq!(place(&mut env).as_deref(), Some("inner.zip"));
    assert!(env.has("deep.txt"));
    env.press("backspace");
    env.settle();
    assert!(
        heard(&mut env).starts_with("inner.zip, ListBoxOption"),
        "{}",
        heard(&mut env)
    );

    // From a folder in it, it opens there.
    click_row(&mut env, 0);
    env.click("preview-walk-open");
    env.settle();
    let tab = env.explorer.read_with(&env.visual, |explorer, _| {
        explorer.active_tab().map(|tab| tab.location.clone())
    });
    assert!(tab.is_some_and(|at| at.same(&Location::parse(&format!("{pack}\\docs")))));
}

#[gpui_kit::test]
fn a_file_in_an_archive_is_shown_in_the_pane_and_the_next_one_after_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    open_pack(&mut env);
    click_row(&mut env, 2);
    assert_eq!(env.header().as_deref(), Some("a.txt"));
    assert_eq!(place(&mut env).as_deref(), Some("pack.zip"));
    assert!(env.has("1 of 3"), "folders and archives aren't among the files");

    env.click("preview-walk-next");
    env.settle();
    assert_eq!(env.header().as_deref(), Some("b.txt"));
    // After the mouse the bar has the keyboard, and the arrows go on.
    for (key, name, at) in [
        ("right", "c.txt", "3 of 3"),
        ("down", "c.txt", "3 of 3"),
        ("home", "a.txt", "1 of 3"),
        ("down", "b.txt", "2 of 3"),
        ("left", "a.txt", "1 of 3"),
        ("end", "c.txt", "3 of 3"),
    ] {
        env.press(key);
        env.settle();
        assert_eq!(env.header().as_deref(), Some(name), "{key}");
        assert!(env.has(at), "{key}");
    }

    env.press("backspace");
    env.settle();
    assert_eq!(env.header().as_deref(), Some("pack.zip"));
    assert!(
        heard(&mut env).starts_with("c.txt, ListBoxOption"),
        "{}",
        heard(&mut env)
    );
}

/// The one file of a folder has nowhere to go to.
#[gpui_kit::test]
fn a_file_alone_in_its_folder_has_no_buttons_to_others(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    open_pack(&mut env);
    click_row(&mut env, 5);
    click_row(&mut env, 0);
    assert_eq!(env.header().as_deref(), Some("deep.txt"));
    assert_eq!(place(&mut env).as_deref(), Some("inner.zip"));
    assert!(!env.has_id("preview-walk-next") && !env.has_id("preview-walk-position"));
    env.click("preview-walk-back");
    env.settle();
    env.click("preview-walk-back");
    env.settle();
    assert!(
        heard(&mut env).starts_with("inner.zip, ListBoxOption"),
        "{}",
        heard(&mut env)
    );
}

#[gpui_kit::test]
fn quick_look_opens_on_an_item_in_the_list_and_the_list_is_back_after_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    open_pack(&mut env);
    // Onto the folder, and back: the keyboard is in the list.
    click_row(&mut env, 0);
    env.press("backspace");
    env.settle();
    env.press("down");
    env.press("down");
    env.press("space");
    env.settle();
    assert_eq!(env.looked_at().as_deref(), Some("a.txt"));
    env.press("right");
    env.settle();
    assert_eq!(env.looked_at().as_deref(), Some("b.txt"));
    env.press("escape");
    env.settle();
    assert_eq!(env.looked_at(), None);
    assert_eq!(
        env.header().as_deref(),
        Some("pack.zip"),
        "the pane has its list as before"
    );
    assert!(
        heard(&mut env).starts_with("b.txt, ListBoxOption"),
        "{}",
        heard(&mut env)
    );

    // A folder is looked into there, and the pane stays where it was.
    env.press("home");
    env.press("space");
    env.settle();
    assert_eq!(env.looked_at().as_deref(), Some("pack.zip"));
    assert_eq!(looked_into(&mut env), ["one.txt", "two.txt"]);
    env.press("escape");
    env.settle();
    assert_eq!(place(&mut env), None);
    assert!(
        heard(&mut env).starts_with("docs, ListBoxOption"),
        "{}",
        heard(&mut env)
    );
}

#[gpui_kit::test]
fn a_file_shown_in_the_pane_is_in_quick_look_too_and_both_go_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    open_pack(&mut env);
    click_row(&mut env, 2);
    env.press("space");
    env.settle();
    assert_eq!(env.looked_at().as_deref(), Some("a.txt"));
    env.press("end");
    env.settle();
    assert_eq!(env.looked_at().as_deref(), Some("c.txt"));
    env.press("space");
    env.settle();
    assert_eq!(env.looked_at(), None);
    assert_eq!(env.header().as_deref(), Some("c.txt"));
}

#[gpui_kit::test]
fn an_archive_is_gone_through_in_quick_look(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    open_pack(&mut env);
    env.look();
    let list = env.looked_as::<ArchiveCard>();
    env.tab_to(&list);
    env.press("enter");
    env.settle();
    assert_eq!(env.looked_at().as_deref(), Some("pack.zip"));
    assert_eq!(looked_into(&mut env), ["one.txt", "two.txt"]);
    // The arrows are the list's while it has the keyboard, and the box's over a file.
    env.press("down");
    env.press("enter");
    env.settle();
    assert_eq!(env.looked_at().as_deref(), Some("two.txt"));
    assert!(env.has("2 of 2"));
    env.press("left");
    env.settle();
    assert_eq!(env.looked_at().as_deref(), Some("one.txt"));
    env.click("quick-look-next");
    env.settle();
    assert_eq!(env.looked_at().as_deref(), Some("two.txt"));
    // The keyboard comes along to the list, and Backspace leads out of the folder.
    env.press("backspace");
    env.settle();
    assert!(
        heard(&mut env).starts_with("two.txt, ListBoxOption"),
        "{}",
        heard(&mut env)
    );
    env.press("backspace");
    env.settle();
    assert!(
        heard(&mut env).starts_with("docs, ListBoxOption"),
        "{}",
        heard(&mut env)
    );
    assert!(env.dialog_open());
    // Escape leaves the list first, as it does with a text or a folder's list.
    env.press("escape");
    assert!(env.dialog_open());
    env.press("escape");
    env.settle();
    assert!(!env.dialog_open());
}

/// Over a file Escape closes the box at once: the keys of its bar are the box's.
#[gpui_kit::test]
fn escape_over_a_file_in_an_archive_closes_quick_look(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    open_pack(&mut env);
    env.look();
    let list = env.looked_as::<ArchiveCard>();
    env.tab_to(&list);
    env.press("end");
    env.press("up");
    env.press("enter");
    env.settle();
    assert_eq!(env.looked_at().as_deref(), Some("c.txt"));
    env.press("escape");
    env.settle();
    assert!(!env.dialog_open());
}

#[gpui_kit::test]
fn a_file_in_an_archive_is_copied_from_its_preview(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let pack = open_pack(&mut env);
    let (asked, _subscription) = asked_for(&env);
    let copy = |name: &str| format!("copy {pack}\\{name}");
    click_row(&mut env, 2);
    env.press("ctrl-c");
    env.press("space");
    env.settle();
    env.press("right");
    env.settle();
    env.press("ctrl-c");
    env.press("escape");
    env.settle();
    env.press("backspace");
    env.settle();
    env.press("ctrl-c");
    assert_eq!(*asked.borrow(), [copy("a.txt"), copy("b.txt"), copy("b.txt")]);
}

/// What Delete and Ctrl+C are for is on screen: the archive isn't, while a folder in it is.
#[gpui_kit::test]
fn quick_look_on_a_folder_in_an_archive_has_no_keys_for_the_archive(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let pack = open_pack(&mut env);
    let (asked, _subscription) = asked_for(&env);
    click_row(&mut env, 0);
    env.press("backspace");
    env.settle();
    env.press("space");
    env.settle();
    assert_eq!(looked_into(&mut env), ["one.txt", "two.txt"]);
    for key in ["delete", "ctrl-c"] {
        env.press(key);
        env.settle();
    }
    assert!(env.disk.bin_names().is_empty() && env.dialog_open());
    assert_eq!(*asked.borrow(), [format!("copy {pack}\\docs")]);

    // At its top it is the archive that is looked at.
    env.press("backspace");
    env.settle();
    env.press("escape");
    env.press("delete");
    env.settle();
    assert_eq!(env.disk.bin_names(), ["pack.zip"]);
}

/// It is opened as from the archive's folder in the files, and File Explorer shows the archive, which is on the disk.
#[gpui_kit::test]
fn a_file_in_an_archive_is_opened_from_its_preview(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let pack = open_pack(&mut env);
    let (asked, _subscription) = asked_for(&env);
    click_row(&mut env, 2);
    env.press("enter");
    env.click("preview-open");
    assert_eq!(
        *asked.borrow(),
        [format!("open {pack}\\a.txt"), format!("open {pack}\\a.txt")]
    );
    env.choose_from_menu("Show the archive in File Explorer");
    assert_eq!(env.disk.revealed(), [vec![PathBuf::from(pack)]]);
}

/// A press on the file itself gives it the keyboard, for the arrows to go on from there.
#[gpui_kit::test]
fn a_press_on_a_file_in_an_archive_gives_it_the_keys(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    open_pack(&mut env);
    click_row(&mut env, 2);
    env.visual.update(|window, cx| {
        window.blur(cx);
        window.render_frame(cx);
    });
    env.click("preview-name");
    env.press("down");
    env.settle();
    assert_eq!(env.header().as_deref(), Some("b.txt"));
}

#[gpui_kit::test]
fn a_folder_in_an_archive_that_cannot_be_listed_says_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let pack = open_pack(&mut env);
    let docs = format!("{pack}\\docs");
    env.disk.fail_listing(&docs, ListKind::Other, "It broke");
    click_row(&mut env, 0);
    assert_eq!(place(&mut env).as_deref(), Some("docs"));
    assert!(env.has("Can't open this folder · It broke"));
    env.disk
        .archive_folder(&docs, &pack, vec![file(&docs, "one.txt", 10, 1)]);
    env.click("preview-try-again");
    env.settle();
    assert!(
        heard(&mut env).starts_with("one.txt, ListBoxOption"),
        "{}",
        heard(&mut env)
    );

    // Whatever is in the list's place, Backspace leads out of it.
    env.press("backspace");
    env.settle();
    click_row(&mut env, 1);
    assert!(env.has("This folder is empty"));
    env.press("backspace");
    env.settle();
    assert!(
        heard(&mut env).starts_with("empty, ListBoxOption"),
        "{}",
        heard(&mut env)
    );
}

/// The names in some archives need its password too, which Glint may have forgotten since it was given.
#[gpui_kit::test]
fn a_folder_in_an_archive_asks_for_the_password_it_is_listed_with(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let pack = open_pack(&mut env);
    let docs = format!("{pack}\\docs");
    click_row(&mut env, 0);
    assert!(env.has("one.txt"));
    let asks = "This archive is password-protected, its list of files included.";
    env.disk.fail_listing(&docs, ListKind::Password, asks);
    env.explorer.update(&mut env.visual, |_, cx| {
        cx.emit(ExplorerEvent::Locked(vec![pack.clone()]));
    });
    env.settle();
    assert_eq!(place(&mut env).as_deref(), Some("docs"));
    assert!(env.has(asks) && !env.has("one.txt"));
    // It was given, wherever that was.
    env.disk
        .archive_folder(&docs, &pack, vec![file(&docs, "one.txt", 10, 1)]);
    env.visual
        .update(|_, cx| password::unlocks(cx).update(cx, |_, cx| cx.notify()));
    env.settle();
    assert!(env.has("one.txt") && !env.has(asks));
}

/// The box that a password was typed in is gone after it. The keyboard is on what came in its place, be that the list
/// or a file, or the next key would be the tab's.
#[gpui_kit::test]
fn a_password_leaves_the_keyboard_in_the_archive(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for in_quick_look in [false, true] {
        let mut env = setup(cx);
        env.visual.update(|_, cx| password::init_with(cx, Arc::new(Opens)));
        let pack = open_pack(&mut env);
        let docs = format!("{pack}\\docs");
        let files = |locked: bool| {
            let mut one = file(&docs, "one.txt", 10, 1);
            one.attrs |= if locked { attr::ENCRYPTED } else { 0 };
            vec![one, file(&docs, "two.txt", 10, 2)]
        };
        let asks = "This archive is password-protected, its list of files included.";
        env.disk.fail_listing(&docs, ListKind::Password, asks);
        if in_quick_look {
            env.look();
            let list = env.looked_as::<ArchiveCard>();
            env.focus(&list);
            env.press("enter");
            env.settle();
        } else {
            click_row(&mut env, 0);
        }
        give_password(&mut env, asks, |env| {
            env.disk.archive_folder(&docs, &pack, files(true));
        });
        assert!(
            heard(&mut env).starts_with("one.txt, ListBoxOption"),
            "{}",
            heard(&mut env)
        );

        env.press("enter");
        env.settle();
        give_password(&mut env, "This file is password-protected.", |env| {
            env.disk.archive_folder(&docs, &pack, files(false));
        });
        assert_eq!(heard(&mut env), "Preview of one.txt, Group");
        env.press("down");
        env.settle();
        assert_eq!(heard(&mut env), "Preview of two.txt, Group");
    }
}

/// An archive can hide the names of its files too. The password is asked for where they would be.
#[gpui_kit::test]
fn an_archive_whose_list_is_locked_asks_for_the_password(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.visual.update(|_, cx| password::init_with(cx, Arc::new(Opens)));
    let pack = env.path("pack.zip");
    let asks = "This archive is password-protected, its list of files included.";
    env.disk.fail_listing(&pack, ListKind::Password, asks);
    *env.fake.archive.borrow_mut() = Some(Err(|| glint_core::archive::Error::from(Failure::Encrypted).into()));
    env.select("pack.zip");
    assert!(env.has(asks) && !env.has("Open like a folder"));

    *env.fake.archive.borrow_mut() = None;
    give_password(&mut env, asks, |env| {
        env.disk.archive_folder(&pack, &pack, vec![file(&pack, "a.txt", 10, 1)]);
    });
    assert!(env.has("3 items") && env.has("Open like a folder"));
    assert!(
        heard(&mut env).starts_with("a.txt, ListBoxOption"),
        "{}",
        heard(&mut env)
    );
}

#[gpui_kit::test]
fn an_archive_with_a_locked_list_that_cannot_be_read_says_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let pack = env.path("pack.zip");
    env.disk.fail_listing(&pack, ListKind::Other, "It was taken away.");
    *env.fake.archive.borrow_mut() = Some(Err(|| glint_core::archive::Error::from(Failure::Encrypted).into()));
    env.select("pack.zip");
    assert!(env.has("Can't show this file · It was taken away.") && env.has("Open like a folder"));

    *env.fake.archive.borrow_mut() = None;
    env.disk.archive_folder(&pack, &pack, vec![file(&pack, "a.txt", 10, 1)]);
    env.click("preview-try-again");
    env.settle();
    assert!(env.has("3 items") && env.has("a.txt"));
}

/// No tab is in the archive, but somebody looks at it.
#[gpui_kit::test]
fn a_password_is_kept_while_its_archive_is_looked_at_in_the_preview(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let docs = format!("{}\\docs", open_pack(&mut env));
    env.explorer.update(&mut env.visual, Explorer::password_given);
    env.visual.update(|window, _| window.activate_window());
    let is_looked_at = |env: &mut Env| {
        env.disk.forget_next(&[], true);
        env.executor.advance_clock(Duration::from_mins(1));
        env.visual.run_until_parked();
        let (looked_at, _) = env.disk.forgettings().pop().expect("they are looked for each minute");
        looked_at.contains(&docs)
    };
    assert!(!is_looked_at(&mut env));
    click_row(&mut env, 0);
    assert!(is_looked_at(&mut env));
    env.select("a.txt");
    assert!(!is_looked_at(&mut env));
}

/// A view that is chosen for the file on screen isn't one for the archive behind it, whose list is there for the way
/// back.
#[gpui_kit::test]
fn the_view_chosen_for_a_file_leaves_the_archives_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    open_pack(&mut env);
    click_row(&mut env, 2);
    env.show_as(View::Hex);
    assert_eq!(env.body(), Some(Body::Hex));
    env.click("preview-walk-back");
    env.settle();
    assert_eq!(env.body(), Some(Body::Archive));
    assert!(env.has("docs"));
    env.show_as(View::File);
}

#[gpui_kit::test]
fn an_archive_begins_at_its_top_when_it_is_selected_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    open_pack(&mut env);
    click_row(&mut env, 0);
    click_row(&mut env, 0);
    assert_eq!(env.header().as_deref(), Some("one.txt"));
    env.select("notes.txt");
    assert_eq!(env.header().as_deref(), Some("notes.txt"));
    assert_eq!(place(&mut env), None, "the bar is the archive's");
    env.select("pack.zip");
    assert_eq!(env.header().as_deref(), Some("pack.zip"));
    assert!(place(&mut env).is_none() && env.has("docs"));
}

/// What is hidden in a folder is hidden in an archive too, and is listed as soon as the switch is on.
#[gpui_kit::test]
fn the_list_of_an_archive_goes_by_the_settings(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let pack = env.path("pack.zip");
    let mut hidden = file(&pack, "a.tmp", 10, 1);
    hidden.attrs |= attr::HIDDEN;
    let held = vec![hidden, file(&pack, "b.txt", 10, 1), folder(&pack, "docs")];
    env.disk.archive_folder(&pack, &pack, held);
    env.select("pack.zip");
    assert!(env.has("b.txt") && !env.has("a.tmp"));
    for shown in [true, false] {
        env.visual
            .update(|_, cx| crate::state::update(cx, |settings| settings.show_hidden = shown));
        env.settle();
        assert_eq!(env.has("a.tmp"), shown);
    }
}

/// It takes a moment to list a big archive in the archive. The folder before it stays until then, and Back gives it up.
#[gpui_kit::test]
fn a_folder_on_its_way_can_be_given_up(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let pack = open_pack(&mut env);
    let gate = env.disk.hold(&format!("{pack}\\inner.zip"));
    click_row(&mut env, 5);
    assert_eq!(place(&mut env), None);
    assert!(env.has("docs"), "the list stays until the next one is there");
    env.press("backspace");
    drop(gate);
    env.settle();
    assert_eq!(place(&mut env), None);
    assert!(env.has("docs") && !env.has("deep.txt"));
    click_row(&mut env, 5);
    assert_eq!(place(&mut env).as_deref(), Some("inner.zip"));
}

/// A big compressed tar would be read from start to end for its list.
#[gpui_kit::test]
fn an_archive_that_keeps_no_list_is_not_read_for_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    *env.fake.archive.borrow_mut() = Some(Ok(ArchiveFacts {
        format: "TAR".into(),
        packed: 10_000_000,
        entries: None,
        unpacked: None,
    }));
    let pack = open_pack(&mut env);
    assert!(env.has("9.5 MB as a TAR file"));
    assert!(!env.has_id("preview-inside"));
    assert!(!env.disk.listed().contains(&pack));
}

/// Right to left the arrow that points on leads on.
#[gpui_kit::test]
fn the_bars_arrows_go_by_the_way_the_language_is_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    open_pack(&mut env);
    testing::mirror(&mut env.visual, true);
    click_row(&mut env, 2);
    env.press("left");
    env.settle();
    assert_eq!(env.header().as_deref(), Some("b.txt"));
    env.press("right");
    env.settle();
    assert_eq!(env.header().as_deref(), Some("a.txt"));
}

#[gpui_kit::test]
fn the_bar_over_a_file_says_where_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    open_pack(&mut env);
    click_row(&mut env, 2);
    env.press("down");
    env.settle();
    assert_eq!(heard(&mut env), "Preview of b.txt, Group");
    let whole = testing::by_id(&mut env.visual, "preview-entry");
    assert_eq!(whole.description(), Some("2 of 3"));
    assert!(env.has("Back to pack.zip") && env.has("Next item") && env.has("Previous item"));
}
