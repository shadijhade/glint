use super::toasts::{ToolInstall, ToolInstaller, closed_words, notice_for, reading_key, reading_percent, where_it_is};
use super::tray_settings::{
    ShortcutAsk, configure_tray, follow_start_with_windows, one_at_a_time, refused_words, shortcut_set,
};
use super::*;
use crate::components::settings::Backend;
use crate::components::settings::tests::{Fake, click, go_to, open_settings, press_notice};
use crate::components::settings::transfer::Transfer;
use crate::explorer::fake::{FakeDisk, file, path_with_unit};
use crate::explorer::{ClipboardMode, Notice, ReadingNote, init_with};
use crate::persistence::{Part, SettingsFile};
use crate::testing::{self, Scratch};
use glint_core::index::Elsewhere;
use glint_model::paths::into_text;
use glint_model::store::{AppState, FolderViewPatch, ViewMode};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// A window with nothing in it but the notification and dialog layers, standing in for the main window.
struct Blank;

impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// The explorer on a fake disk (a closed folder, a folder with a disc image), the stand-in main window, and
/// what the fake tool installer was asked to install.
struct World {
    cx: TestAppContext,
    disk: FakeDisk,
    window: VisualTestContext,
    installs: Arc<Mutex<Vec<String>>>,
}

fn world(cx: &mut TestAppContext) -> World {
    cx.update(testing::init);
    let disk = FakeDisk::new();
    disk.folder("C:\\", vec![]);
    disk.folder("C:\\secret", vec![file("C:\\secret", "plans.txt", 5, 5)]);
    disk.deny("C:\\secret");
    disk.folder("C:\\images", vec![file("C:\\images", "a.iso", 5, 5)]);
    cx.update(|cx| init_with(cx, disk.source()));
    let (mut window, _) = testing::open_window(cx, |_, cx| cx.new(|_| Blank));
    window.update(|window, cx| cx.set_global(MainWindow(window.window_handle())));
    let opened = cx.update(|cx| explorer::explorer(cx).update(cx, |e, cx| e.init_explorer(Vec::new(), cx)));
    window.foreground_executor().block_test(opened);
    World {
        cx: cx.clone(),
        disk,
        window,
        installs: Arc::new(Mutex::new(Vec::new())),
    }
}

impl World {
    fn path(&mut self) -> String {
        self.cx
            .update(|cx| explorer::explorer(cx).read(cx).current_location().text().into_owned())
    }

    fn tab(&mut self) -> explorer::TabId {
        self.cx.update(|cx| explorer::explorer(cx).read(cx).active_tab_id())
    }

    fn closed_tab(&mut self) -> bool {
        self.cx.update(|cx| {
            explorer::explorer(cx)
                .read(cx)
                .active_tab()
                .is_some_and(|t| t.no_access().is_some())
        })
    }

    fn go(&mut self, path: &str) {
        let task = self.cx.update(|cx| {
            explorer::explorer(cx).update(cx, |e, cx| {
                e.navigate_task(Location::parse(path), explorer::NavOptions::default(), cx)
            })
        });
        self.window.foreground_executor().block_test(task);
    }

    fn say(&mut self, notice: &Notice) {
        self.cx.update(|cx| show_notice(cx, notice));
        self.settle();
    }

    /// The explorer tells the archive-reading notice `note`, as its navigation does.
    fn reading(&mut self, note: ReadingNote) {
        self.cx.update(|cx| {
            explorer::explorer(cx).update(cx, |_, cx| cx.emit(explorer::ExplorerEvent::Reading(note)));
        });
        self.settle();
    }

    fn notifications(&mut self) -> usize {
        self.window.update(|window, cx| window.notifications(cx).len())
    }

    fn dialog(&mut self) -> bool {
        self.window.update(WindowExt::has_active_dialog)
    }

    /// Whether a control of that name is on screen (the notifications' buttons are).
    fn has(&mut self, label: &str) -> bool {
        testing::has(&mut self.window, label)
    }

    fn press(&mut self, label: &str) {
        testing::click_label(&mut self.window, label);
        self.settle();
    }

    /// Lets what is under way finish, and the notifications that were taken down leave.
    fn settle(&mut self) {
        testing::settle_notifications(&mut self.window);
    }

    /// Installs end with `answer`, and are recorded.
    fn install_with(&mut self, answer: Result<(), CallError>) {
        let seen = self.installs.clone();
        let installer: ToolInstaller = Arc::new(move |id, progress| {
            if let Ok(mut seen) = seen.lock() {
                seen.push(id);
            }
            let _ = progress.try_send(Fetch {
                stage: "Downloading".into(),
                done: 1,
                total: 2,
            });
            let answer = answer.clone();
            Box::pin(async move { answer })
        });
        self.cx.update(|cx| cx.set_global(ToolInstall(installer)));
    }

    fn installed(&self) -> Vec<String> {
        self.installs.lock().map(|seen| seen.clone()).unwrap_or_default()
    }
}

fn closed(tab: explorer::TabId, can_get_access: bool) -> Notice {
    Notice::Closed {
        path: "C:\\secret".into(),
        tab,
        from_index: false,
        can_get_access,
    }
}

#[test]
fn a_secondary_window_opens_its_own_folder_whole_and_a_launch_what_it_names() {
    let odd = Location::from_path(path_with_unit("C:\\Work\\a", 0xDC00, ""));
    let window = secondary::SecondaryWindow {
        folder: odd.clone(),
        ..secondary::window_on("")
    };
    assert_eq!(
        first_targets(Some(&window), Vec::new()),
        [explorer::LaunchTarget {
            path: odd,
            select: None
        }]
    );
    let named = launch::Target {
        path: "C:\\Work".into(),
        select: Some("C:\\Work\\notes.txt".into()),
    };
    assert_eq!(
        first_targets(None, vec![named]),
        [explorer::LaunchTarget {
            path: Location::from_path("C:\\Work"),
            select: Some(PathBuf::from("C:\\Work\\notes.txt"))
        }]
    );
}

#[test]
fn a_secondary_window_brings_up_only_the_file_dialog_jump_for_its_own_folder() {
    assert_eq!(services(true), &[Service::DialogJump]);
    assert_eq!(services(false), Service::ALL, "the main window has every one");
}

#[gpui_kit::test]
fn a_closed_folders_notice_offers_get_access_and_the_button_opens_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.go("C:\\secret");
    assert!(w.closed_tab());
    let tab = w.tab();
    // Where Get access can't help (a remote, or Windows already refused) there is no button.
    w.say(&closed(tab, false));
    assert_eq!(w.notifications(), 1);
    assert!(!w.has("Get access"));
    // Where it can, the notice replaces that one (one at a time) and its button asks Windows.
    w.say(&closed(tab, true));
    assert_eq!(w.notifications(), 1);
    assert!(w.has("Get access"));
    w.press("Get access");
    assert!(!w.closed_tab(), "the folder opens in place");
    assert_eq!(w.path(), "C:\\secret");
    assert_eq!(w.notifications(), 0, "the notice goes with the click");
}

#[gpui_kit::test]
fn a_disc_image_before_7zip_offers_to_install_it_and_opens_again_once_it_is_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.go("C:\\");
    let tab = w.tab();
    let offer = || Notice::NeedsSevenZip {
        path: Location::from_path("C:\\images"),
        tab,
        select: Some(vec!["C:\\images\\a.iso".into()]),
    };
    w.say(&offer());
    assert_eq!(w.notifications(), 1);
    assert!(w.has("Install 7-Zip"));
    w.install_with(Ok(()));
    w.press("Install 7-Zip");
    assert_eq!(w.installed(), ["7zip"]);
    assert_eq!(w.path(), "C:\\images", "opened again once it was installed");
    assert_eq!(
        w.notifications(),
        1,
        "'7-Zip is installed', and the offer and the progress are gone"
    );

    // Failing says why and leaves the folder where it was.
    w.go("C:\\");
    w.say(&offer());
    w.install_with(Err(CallError::Failed("No network".into())));
    w.press("Install 7-Zip");
    assert_eq!(w.installed(), ["7zip", "7zip"]);
    assert_eq!(w.path(), "C:\\");
    assert_eq!(w.notifications(), 2, "the earlier 'installed' and the failure");

    // Stopping it says nothing.
    let before = w.notifications();
    w.say(&offer());
    w.install_with(Err(CallError::Cancelled));
    w.press("Install 7-Zip");
    assert_eq!(w.path(), "C:\\");
    assert_eq!(w.notifications(), before);
}

#[gpui_kit::test]
fn a_change_that_only_a_server_can_make_is_told(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.say(&Notice::SharedBy { server: "nas".into() });
    assert_eq!(w.notifications(), 1);
}

#[gpui_kit::test]
fn what_a_phone_does_not_do_is_told(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let device = || "Pixel 8".to_owned();
    w.say(&Notice::StoragesOf { device: device() });
    w.say(&Notice::NotOnDevice { device: device() });
    assert_eq!(w.notifications(), 2);
}

#[gpui_kit::test]
fn where_a_folder_that_is_gone_went_is_told_instead_and_is_one_press_away(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.disk.folder("C:\\New", vec![]);
    w.disk.on_resolve("C:\\New", "C:\\New", true);
    for (now, place) in [(Some("C:\\New"), "C:\\New"), (None, "shell:RecycleBinFolder")] {
        let (path, tab) = ("C:\\Old".to_owned(), w.tab());
        let elsewhere = Elsewhere {
            item: PathBuf::from(&path),
            now: now.map(PathBuf::from),
        };
        w.say(&Notice::NoLongerAvailable { path: path.clone() });
        w.say(&Notice::Elsewhere { path, tab, elsewhere });
        assert_eq!(
            w.notifications(),
            1,
            "it takes the place of the one that says it isn't there"
        );
        w.press("Go there");
        assert_eq!((w.path().as_str(), w.notifications()), (place, 0));
    }
    let said = |now: Option<&str>| {
        let words = where_it_is(&Elsewhere {
            item: "c:\\WORK\\Old".into(),
            now: now.map(PathBuf::from),
        });
        words.replace(['\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}'], "")
    };
    assert_eq!(said(Some("C:\\Work\\New")), "“Old” is now “New”");
    assert_eq!(said(Some("C:\\Archive\\New")), "“Old” is now “New” in “Archive”");
    assert_eq!(said(Some("C:\\Archive\\Old")), "“Old” is now in “Archive”");
    assert_eq!(said(None), "“Old” is in the Recycle Bin");
}

#[gpui_kit::test]
fn an_archive_with_a_password_is_asked_for_in_a_dialog_not_told_in_a_notice(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let tab = w.tab();
    let notice = Notice::ArchivePassword {
        path: Location::from_path("C:\\secret.7z"),
        tab,
        select: None,
        message: "needs a password".into(),
    };
    assert!(notice_for(&notice).is_none());
    w.say(&notice);
    assert!(w.dialog(), "the password question");
    assert_eq!(w.notifications(), 0);
}

#[gpui_kit::test]
fn the_other_notices_are_plain_notifications(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.say(&Notice::InRecycleBin);
    w.say(&Notice::ReadOnly);
    w.say(&Notice::Message("Can't find “x”.".into()));
    assert_eq!(w.notifications(), 3);
    assert!(!w.dialog());
}

#[gpui_kit::test]
fn a_failed_save_says_why_in_a_whole_sentence_for_each_kind(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    // A folder Windows can't make, as no name can hold `<`, and a file with no folder to go in. Nothing is written.
    let folder = std::env::temp_dir().join("glint<save>");
    let refused = persistence::write_atomic(&folder.join("state.json"), b"{}").expect_err("no folder can be named so");
    let unplaced = persistence::write_atomic(std::path::Path::new(""), b"{}").expect_err("\"\" has no folder");
    let windows = std::io::Error::from_raw_os_error(123).to_string();
    let unencodable = serde_json::from_str::<u8>("x").expect_err("x isn't a number");
    let cases = [
        (
            persistence::SaveError::Write(refused),
            format!("Couldn't write in {}: {windows}", into_text(folder)),
        ),
        (
            persistence::SaveError::Write(unplaced),
            "Couldn't write the settings file.".to_string(),
        ),
        (
            persistence::SaveError::Encode(unencodable),
            "Glint couldn't write them out as text.".to_string(),
        ),
        (
            persistence::SaveError::NoWorker(std::io::Error::from_raw_os_error(8)),
            "Glint couldn't start saving them as they change. They will be saved when Glint quits.".to_string(),
        ),
    ];
    for (shown, (why, said)) in (1..).zip(cases) {
        assert_eq!(save_failed_words(&why).to_string(), said, "for {why:?}");
        w.cx.update(|cx| notify_save_failed(cx, &why));
        w.settle();
        assert_eq!(w.notifications(), shown, "each failure is said");
    }
}

#[test]
fn a_run_that_saves_nothing_says_why() {
    let _pretended = glint_core::portable::testing::as_portable(r"E:\Glint");
    let said = |why| {
        let (title, text) = unsaved_words(why).expect("it is told");
        (title.to_string(), text.to_string())
    };
    let (title, text) = said(persistence::Unsaved::Unreadable);
    assert_eq!(title, "Your saved settings couldn't be read");
    assert!(text.ends_with("What you change now won't be saved."), "{text}");
    let (title, text) = said(persistence::Unsaved::InUse);
    assert_eq!(title, "Changes won't be saved");
    assert!(text.contains("on this PC or on another one"), "{text}");
    assert_eq!(
        said(persistence::Unsaved::ReadOnly),
        (
            "Changes won't be saved".into(),
            r"Glint can't write in E:\Glint\data.".into()
        )
    );
    assert_eq!(
        unsaved_words(persistence::Unsaved::Missing),
        None,
        "that is asked about"
    );
}

/// Settings that can't be read, in a folder that can't be written: why everything looks new, and why it stays so.
#[gpui_kit::test]
fn each_reason_that_a_run_saves_nothing_is_told(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.cx.update(|cx| {
        persistence::init_unsaved(cx, &[persistence::Unsaved::ReadOnly, persistence::Unsaved::Unreadable]);
        notify_settings_trouble(cx);
    });
    w.settle();
    assert_eq!(w.notifications(), 2);
}

#[gpui_kit::test]
fn the_archive_reading_notice_comes_with_stop_follows_the_read_and_goes_when_it_ends(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.cx.update(|cx| {
        let explorer = explorer::explorer(cx);
        follow_explorer(cx, &explorer);
    });
    let progress = |done| ReadingNote::Progress {
        target: "C:\\big.tar.gz".into(),
        archive: "C:\\big.tar.gz".into(),
        done,
        total: 100,
    };
    w.reading(progress(10));
    assert_eq!(w.notifications(), 1);
    assert!(w.has("Stop"));
    // Asked again as it goes: the same notice, not another.
    w.reading(progress(60));
    assert_eq!(w.notifications(), 1);
    // The read ends: it goes.
    w.reading(ReadingNote::Ended {
        target: "C:\\BIG.tar.gz".into(),
        shown: true,
    });
    assert_eq!(w.notifications(), 0, "found by the folder in any case");
    // Stop takes the notice down by itself.
    w.reading(progress(30));
    w.press("Stop");
    assert_eq!(w.notifications(), 0);
}

/// The explorer in `C:\b` on a fake disk, with the stand-in main window: what [`Paste::start`] pastes into.
struct Paste {
    window: VisualTestContext,
    disk: FakeDisk,
}

impl Paste {
    fn open(cx: &mut TestAppContext) -> Paste {
        cx.update(testing::init);
        let disk = FakeDisk::new();
        disk.folder("C:\\", vec![]);
        disk.folder("C:\\a", vec![file("C:\\a", "one.txt", 1, 1)]);
        disk.folder("C:\\b", vec![]);
        cx.update(|cx| init_with(cx, disk.source()));
        let (mut window, _) = testing::open_window(cx, |_, cx| cx.new(|_| Blank));
        window.update(|window, cx| cx.set_global(MainWindow(window.window_handle())));
        let opened = cx.update(|cx| explorer::explorer(cx).update(cx, |e, cx| e.init_explorer(Vec::new(), cx)));
        window.foreground_executor().block_test(opened);
        let went = cx.update(|cx| {
            explorer::explorer(cx).update(cx, |e, cx| {
                e.navigate_task(Location::from_path("C:\\b"), explorer::NavOptions::default(), cx)
            })
        });
        window.foreground_executor().block_test(went);
        Paste { window, disk }
    }

    /// Starts pasting `C:\a\one.txt`, which stays under way until the gate given back closes.
    fn start(&mut self, cx: &mut TestAppContext) -> (async_channel::Sender<()>, Task<()>) {
        let gate = self.disk.hold_ops();
        self.disk.set_clipboard(&["C:\\a\\one.txt"], ClipboardMode::Copy);
        let pasting = cx.update(|cx| explorer::explorer(cx).update(cx, |e, cx| e.paste(None, cx)));
        self.window.run_until_parked();
        assert_eq!(cx.update(|cx| explorer::explorer(cx).read(cx).busy_count()), 1);
        (gate, pasting)
    }
}

#[gpui_kit::test]
fn an_update_waits_for_a_file_operation_to_end_and_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut paste = Paste::open(cx);

    // Nothing running: it goes ahead at once, with no notice.
    let ran = Rc::new(std::cell::Cell::new(0));
    let again = ran.clone();
    cx.update(|cx| when_operations_done(cx, Box::new(move |_| again.set(again.get() + 1))));
    assert_eq!(ran.get(), 1);

    // A paste under way: what is asked for meanwhile waits, and the notice says why.
    let (gate, pasting) = paste.start(cx);
    let window = &mut paste.window;
    for _ in 0..2 {
        let again = ran.clone();
        cx.update(|cx| when_operations_done(cx, Box::new(move |_| again.set(again.get() + 1))));
    }
    window.run_until_parked();
    assert_eq!(ran.get(), 1, "waiting");
    let said = window.update(|window, cx| window.notifications(cx).len());
    assert_eq!(said, 1, "a notice says what it waits for");

    // The paste ends: each goes ahead once, the notice goes, and nothing listens to the explorer for them any more.
    gate.close();
    window.foreground_executor().block_test(pasting);
    testing::settle(window, "each wait ran once the operation ended", |_| ran.get() == 3);
    assert_eq!(ran.get(), 3, "each ran once, not more");
    assert!(cx.update(|cx| !cx.has_global::<OperationsWait>()), "the wait is over");
    // The notice leaves once its exit has played.
    window.executor().advance_clock(Duration::from_millis(500));
    window.run_until_parked();
    let said = window.update(|window, cx| window.notifications(cx).len());
    assert_eq!(said, 0, "the notice is gone");
}

/// Bug: the first window closing cut short what was copied in another one.
#[gpui_kit::test]
fn a_window_goes_with_the_first_one_only_once_its_copy_is_done(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut paste = Paste::open(cx);
    let went = Rc::new(std::cell::Cell::new(0));
    let go = |cx: &mut TestAppContext| {
        let went = went.clone();
        cx.update(|cx| once_nothing_copies(cx, move |_| went.set(went.get() + 1)));
        cx.run_until_parked();
    };
    go(cx);
    assert_eq!(went.get(), 1, "at once, as nothing is copied");
    let (gate, pasting) = paste.start(cx);
    go(cx);
    cx.executor().advance_clock(Duration::from_secs(5));
    assert_eq!(went.get(), 1, "the copy goes on");
    gate.close();
    paste.window.foreground_executor().block_test(pasting);
    cx.executor().advance_clock(COPIES_ASKED_EVERY);
    cx.run_until_parked();
    assert_eq!(went.get(), 2);
}

#[gpui_kit::test]
fn restart_now_pressed_twice_during_a_file_operation_asks_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut paste = Paste::open(cx);
    let (gate, pasting) = paste.start(cx);
    // Each go-ahead says when it runs, and holds a token that tells when it was let go.
    let went = Rc::new(RefCell::new(Vec::new()));
    let first = Rc::new(());
    for (press, token) in [(1, first.clone()), (2, Rc::new(()))] {
        let went = went.clone();
        let go = move |_: &mut App| {
            drop(token);
            went.borrow_mut().push(press);
        };
        cx.update(|cx| confirm_quit_for_update(cx, Box::new(go)));
    }
    assert_eq!(
        Rc::strong_count(&first),
        1,
        "the second press took the first one's place"
    );
    gate.close();
    paste.window.foreground_executor().block_test(pasting);
    testing::settle(&mut paste.window, "the operation ended", |_| !went.borrow().is_empty());
    paste.window.run_until_parked();
    assert_eq!(*went.borrow(), [2], "the questions came once, for the last press");
    assert!(
        cx.update(|cx| !cx.has_global::<UpdateWaiting>()),
        "nothing waits any more"
    );
}

/// "two" is typed in a preview of a file in `folder` that holds "one", and isn't saved.
fn typed_and_not_saved(w: &mut World, folder: &Scratch) {
    let path = folder.join("a.txt");
    std::fs::write(&path, "one").expect("the file is written");
    let path = into_text(&path);
    w.window
        .update(|window, cx| unsaved::typed_in(&path, "two", window.window_handle(), cx));
}

/// Bug: an update that somebody asked for closed Glint over a text that wasn't saved.
#[gpui_kit::test]
fn an_update_asks_first_while_a_text_isnt_saved(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let folder = Scratch::new("update-unsaved");
    let in_file = || std::fs::read_to_string(folder.join("a.txt")).expect("the file is there");
    // How often the update went ahead, and a token that tells when it was let go.
    let went = Rc::new(std::cell::Cell::new(0));
    let held = Rc::new(());
    let restart_now = |w: &mut World| {
        let (went, held) = (went.clone(), held.clone());
        let go = move |_: &mut App| {
            drop(held);
            went.set(went.get() + 1);
        };
        w.cx.update(|cx| confirm_quit_for_update(cx, Box::new(go)));
        w.settle();
    };

    typed_and_not_saved(&mut w, &folder);
    restart_now(&mut w);
    assert!(w.has("Save your changes first?"));
    w.press("Cancel");
    assert_eq!((went.get(), Rc::strong_count(&held)), (0, 1), "it was let go");

    restart_now(&mut w);
    w.press("Save");
    testing::settle(&mut w.window, "the text is saved", |_| went.get() == 1);
    assert_eq!(in_file(), "two");

    typed_and_not_saved(&mut w, &folder);
    restart_now(&mut w);
    w.press("Don't save");
    assert_eq!((went.get(), in_file().as_str()), (2, "one"));

    restart_now(&mut w);
    assert!(!w.dialog());
    assert_eq!(went.get(), 3, "nothing is in its way any more");
}

/// Bug: the first window closing took along what was typed in another one.
#[gpui_kit::test]
fn a_window_that_goes_with_the_first_one_asks_about_a_text_that_isnt_saved(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let folder = Scratch::new("second-window-unsaved");
    typed_and_not_saved(&mut w, &folder);
    w.cx.update(go_with_the_main_one);
    w.settle();
    assert!(w.has("Save your changes first?"));
}

#[test]
fn the_percent_is_whole_stays_below_a_hundred_until_the_end_and_is_nothing_without_a_size() {
    assert_eq!(reading_percent(0, 100), 0);
    assert_eq!(reading_percent(25, 100), 25);
    assert_eq!(reading_percent(2, 3), 66);
    assert_eq!(reading_percent(100, 100), 99);
    assert_eq!(reading_percent(200, 100), 99);
    assert_eq!(reading_percent(5, 0), 0);
    assert_eq!(reading_percent(u64::MAX, u64::MAX), 99);
}

#[test]
fn a_notices_key_is_the_same_in_any_case_and_differs_between_folders() {
    assert_eq!(reading_key("C:\\Big.tar.gz"), reading_key("c:\\big.TAR.gz"));
    assert_ne!(reading_key("C:\\a.tar.gz"), reading_key("C:\\b.tar.gz"));
}

/// A Settings opened on a saved state of its own, and the explorer on a fake disk with C:\Work and C:\Music, given
/// that saved state and saving into it as the app's start-up wires it.
fn settings_and_explorer(cx: &mut TestAppContext) -> VisualTestContext {
    settings_on_disk(cx).0
}

/// [`settings_and_explorer`], and the disk that the explorer is on.
fn settings_on_disk(cx: &mut TestAppContext) -> (VisualTestContext, FakeDisk) {
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    let disk = FakeDisk::new();
    disk.folder("C:\\", vec![]);
    disk.folder("C:\\Work", vec![file("C:\\Work", "notes.txt", 5, 5)]);
    disk.folder("C:\\Music", vec![file("C:\\Music", "song.mp3", 5, 5)]);
    visual.update(|_, cx| {
        init_with(cx, disk.source());
        let explorer = explorer::explorer(cx);
        let saved = persistence::app(cx).cloned().expect("Settings' saved state");
        explorer.update(cx, |e, cx| e.set_memory(explorer::Memory::from_app_state(saved), cx));
        follow_explorer(cx, &explorer);
    });
    let opened = visual.update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.init_explorer(Vec::new(), cx)));
    visual.foreground_executor().block_test(opened);
    (visual, disk)
}

fn open_folder(visual: &mut VisualTestContext, path: &str) {
    let went = visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.navigate_task(Location::from_path(path), explorer::NavOptions::default(), cx)
        })
    });
    visual.foreground_executor().block_test(went);
    visual.run_until_parked();
}

/// The folders Ctrl+K ranks: as the saved state has them, and as the explorer (and so Frequent folders) does.
fn visits(visual: &mut VisualTestContext) -> (Vec<String>, Vec<String>) {
    visual.update(|_, cx| {
        let saved = persistence::app(cx).map_or_else(Vec::new, |app| {
            app.visits
                .keys()
                .map(|key| Location::from_map_key(key).text().into_owned())
                .collect()
        });
        let kept = explorer::explorer(cx)
            .read(cx)
            .memory()
            .visits()
            .map(|(folder, _)| folder.text().into_owned())
            .collect();
        (saved, kept)
    })
}

#[gpui_kit::test]
fn the_folders_cleared_in_settings_stay_cleared_when_the_next_folder_opens(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = settings_and_explorer(cx);
    open_folder(&mut visual, "C:\\Work");
    assert_eq!(
        visits(&mut visual),
        (vec!["C:\\Work".to_owned()], vec!["C:\\Work".to_owned()])
    );
    go_to(&mut visual, "history");
    click(&mut visual, "settings-button-visits-clear");
    assert_eq!(visits(&mut visual), (Vec::new(), Vec::new()), "cleared in both");
    open_folder(&mut visual, "C:\\Music");
    let music = vec!["C:\\Music".to_owned()];
    assert_eq!(
        visits(&mut visual),
        (music.clone(), music),
        "the cleared folder stays out"
    );
}

#[gpui_kit::test]
fn the_tabs_closed_go_with_the_folders_cleared_in_settings_and_come_back_with_undo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = settings_and_explorer(cx);
    open_folder(&mut visual, "C:\\Work");
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.new_tab(Some(Location::from_path("C:\\Music")), cx);
            e.close_tab(None, cx);
        });
    });
    visual.run_until_parked();
    let closed = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| {
            let session = persistence::app(cx).and_then(|app| app.session.as_ref());
            let saved = session.map_or(0, |session| session.closed.len());
            (saved, explorer::explorer(cx).read(cx).can_reopen_tab())
        })
    };
    assert_eq!(closed(&mut visual), (1, true));
    go_to(&mut visual, "history");
    click(&mut visual, "settings-button-visits-clear");
    assert_eq!(closed(&mut visual), (0, false));
    press_notice(&mut visual, "settings-undo-clear");
    visual.run_until_parked();
    assert_eq!(closed(&mut visual), (1, true));
}

#[gpui_kit::test]
fn the_recent_files_cleared_in_settings_come_back_with_undo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, disk) = settings_on_disk(cx);
    let offers_undo = |visual: &mut VisualTestContext| testing::has_id(visual, "settings-undo-clear-recent");
    go_to(&mut visual, "history");
    assert!(testing::has(&mut visual, "0 remembered files"));
    click(&mut visual, "settings-button-recent-clear");
    assert!(!offers_undo(&mut visual), "there is nothing to clear");
    // They are counted when the page is opened.
    disk.hold_recent(b"one\ntwo\n");
    go_to(&mut visual, "about");
    go_to(&mut visual, "history");
    assert!(testing::has(&mut visual, "2 remembered files"));
    click(&mut visual, "settings-button-recent-clear");
    assert_eq!(disk.recent_held(), b"", "Glint's own list is emptied");
    assert!(testing::has(&mut visual, "0 remembered files"));
    // A file is opened before Undo: it stays beside what comes back.
    disk.hold_recent(b"three\n");
    press_notice(&mut visual, "settings-undo-clear-recent");
    visual.run_until_parked();
    assert_eq!(disk.recent_held(), b"three\none\ntwo\n");
    assert!(testing::has(&mut visual, "3 remembered files"));
    testing::settle_notifications(&mut visual);
    assert_eq!(testing::notices(&mut visual), 0);

    // What couldn't be cleared is said, and nothing is offered to undo.
    disk.fail_action("clear_recent", "The list is in use");
    click(&mut visual, "settings-button-recent-clear");
    assert_eq!(disk.recent_held(), b"three\none\ntwo\n");
    assert!(testing::has(&mut visual, "3 remembered files"));
    assert_eq!(testing::notices(&mut visual), 1);
    assert!(!offers_undo(&mut visual));
}

#[gpui_kit::test]
fn the_switch_in_settings_stops_glint_keeping_the_files_that_are_opened(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, disk) = settings_on_disk(cx);
    assert_eq!(disk.recent_kept(), [true]);
    go_to(&mut visual, "history");
    click(&mut visual, "settings-switch-keep-recent-files");
    assert_eq!(disk.recent_kept(), [true, false]);
    assert!(!visual.update(|_, cx| state::settings(cx).recent.keeps));
    click(&mut visual, "settings-switch-keep-recent-files");
    assert_eq!(disk.recent_kept(), [true, false, true]);
}

#[gpui_kit::test]
fn what_an_import_brings_applies_at_once_and_stays_when_the_next_folder_opens(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = settings_and_explorer(cx);
    let music = Location::from_path("C:\\Music");
    // Another PC's file: C:\Music shown as tiles there, and a tag used there.
    let mut there = AppState::default();
    let grid = FolderViewPatch {
        view: Some(ViewMode::Grid),
        ..FolderViewPatch::default()
    };
    there.set_folder_view(&music, Some(grid), 1);
    there.recent_tags = vec!["holiday".to_owned()];
    let text = persistence::export_settings(&there, &[Part::FolderViews, Part::Labels], 1).expect("exported");
    let file = SettingsFile::parse(&text).expect("the file reads back");
    // The tags' model is there before, as the window's panes make it at start.
    let before = visual.update(|_, cx| explorer::tags::hub(cx).read(cx).recent().to_vec());
    assert!(before.is_empty(), "{before:?}");
    let fake: Arc<dyn Backend> = Arc::new(Fake::new());
    let transfer = visual.update(|_, cx| cx.new(|_| Transfer::new(fake)));
    visual.update(|window, cx| {
        transfer.update(cx, |transfer, cx| {
            transfer.offer("there.json".into(), file);
            assert_eq!(transfer.ticked(), [Part::FolderViews, Part::Labels]);
            transfer.take(false, window, cx);
        });
    });
    visual.run_until_parked();
    let saved_view = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| {
            persistence::app(cx)
                .and_then(|app| app.folder_view(&music))
                .and_then(|v| v.view)
        })
    };
    assert_eq!(saved_view(&mut visual), Some(ViewMode::Grid));
    // The folder opens as the file says, at once: the explorer has the view too.
    open_folder(&mut visual, "C:\\Music");
    let shown = visual.update(|_, cx| explorer::explorer(cx).read(cx).active_tab().map(|tab| tab.view));
    assert_eq!(shown, Some(ViewMode::Grid));
    open_folder(&mut visual, "C:\\Work");
    assert_eq!(
        saved_view(&mut visual),
        Some(ViewMode::Grid),
        "still saved after the next folder"
    );
    // The tags' own list has the tag taken, so the next tag added saves it along.
    let (saved_tags, kept_tags) = visual.update(|_, cx| {
        let saved = persistence::recent_tags(cx);
        let kept = explorer::tags::hub(cx).read(cx).recent().to_vec();
        (saved, kept)
    });
    assert!(saved_tags.iter().any(|tag| tag == "holiday"), "{saved_tags:?}");
    assert_eq!(kept_tags, saved_tags);
}

/// What a stand-in for Windows was asked, as it was asked.
fn asked_of(asked: &Mutex<Vec<bool>>) -> Vec<bool> {
    asked.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

#[gpui_kit::test]
fn windows_refusing_start_with_windows_says_why_and_puts_the_switch_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    // A stand-in for Windows that refuses to start Glint at sign-in, as a policy can.
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    w.cx.update(|cx| {
        state::update(cx, |s| s.startup.keep_in_tray = true);
        follow_start_with_windows(cx, move |wanted| {
            seen.lock().unwrap_or_else(PoisonError::into_inner).push(wanted);
            if wanted {
                Err(tray::StartupError::Refused)
            } else {
                Ok(())
            }
        });
    });
    w.settle();
    assert_eq!(asked_of(&asked), [false], "at start, as Settings says");
    w.cx.update(|cx| state::update(cx, |s| s.startup.start_with_windows = true));
    w.settle();
    assert_eq!(w.notifications(), 1, "the refusal is said");
    assert!(
        !w.cx.update(|cx| state::settings(cx).startup.start_with_windows),
        "the switch is back off"
    );
    assert_eq!(
        asked_of(&asked),
        [false, true],
        "the switch going back asks Windows nothing more"
    );
}

#[test]
fn a_refused_start_with_windows_is_said_with_windows_reason() {
    let (title, reason) = refused_words(true, &tray::StartupError::Refused);
    assert_eq!(title, "Couldn't start Glint with Windows");
    assert_eq!(reason, "Windows doesn't let Glint start when you sign in");
    let (title, reason) = refused_words(false, &tray::StartupError::TurnedOff);
    assert_eq!(title, "Couldn't stop Glint starting with Windows");
    assert_eq!(
        reason,
        "Glint is turned off in Windows' Startup apps (Settings \u{2192} Apps \u{2192} Startup)"
    );
}

#[gpui_kit::test]
fn changes_sent_while_one_is_made_wait_for_it_and_only_the_last_is_made(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let made = Arc::new(Mutex::new(Vec::new()));
    let heard = Rc::new(RefCell::new(Vec::new()));
    let sender: Arc<Mutex<Option<async_channel::Sender<u32>>>> = Arc::default();
    let asks = w.cx.update(|cx| {
        let (made, sender, heard) = (made.clone(), sender.clone(), heard.clone());
        one_at_a_time(
            cx,
            move |n: u32| {
                made.lock().unwrap_or_else(PoisonError::into_inner).push(n);
                // Two more changes are sent while the first is being made.
                if n == 1
                    && let Some(asks) = sender.lock().unwrap_or_else(PoisonError::into_inner).as_ref()
                {
                    assert!(asks.try_send(2).is_ok() && asks.try_send(3).is_ok());
                }
                if n == 3 { Err("refused") } else { Ok(()) }
            },
            move |_, n, result| heard.borrow_mut().push((n, result)),
        )
    });
    *sender.lock().unwrap_or_else(PoisonError::into_inner) = Some(asks.clone());
    assert!(asks.try_send(1).is_ok());
    w.settle();
    let made_now = || made.lock().unwrap_or_else(PoisonError::into_inner).clone();
    assert_eq!(made_now(), [1, 3], "2 was overtaken by 3 before its turn");
    assert_eq!(
        *heard.borrow(),
        [(3, Err("refused"))],
        "only how the last one went is heard"
    );
    assert!(asks.try_send(4).is_ok());
    w.settle();
    assert_eq!(made_now(), [1, 3, 4]);
    assert_eq!(*heard.borrow(), [(3, Err("refused")), (4, Ok(()))]);
}

/// The shortcut that another app has is said, but not as a portable copy starts: beside the PC's own Glint it would be said
/// at every start.
#[gpui_kit::test]
fn a_portable_copy_starts_without_a_word_about_a_shortcut_that_is_taken(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let mut said = |at_start| {
        let ask = ShortcutAsk {
            keys: Some("Ctrl+Alt+Space".into()),
            at_start,
        };
        let taken = tray::HotkeyError::Taken {
            shortcut: "Ctrl+Alt+Space".into(),
            source: None,
        };
        w.cx.update(|cx| shortcut_set(cx, ask, Err(taken)));
        w.settle();
        w.notifications()
    };
    assert_eq!(said(true), 1);
    let _pretended = glint_core::portable::testing::as_portable(r"E:\Glint");
    assert_eq!(said(true), 1, "nothing more as it starts");
    assert_eq!(said(false), 2, "one chosen in Settings is answered");
}

#[gpui_kit::test]
fn a_tray_icon_that_cant_be_made_keeps_the_window_closing_to_a_quit_and_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    // No tray window is made in a test, so the icon can't be shown.
    w.cx.update(|cx| {
        state::update(cx, |settings| settings.startup.keep_in_tray = true);
        configure_tray(cx, false);
    });
    assert!(!tray::keep_running(), "with no tray icon, closing the window quits");
    assert_eq!(w.notifications(), 1, "and the person is told why");
}

#[gpui_kit::test]
fn a_hidden_tray_icon_leaves_glint_running_and_is_wanted_again_once_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    // No tray window is made in a test, so asking for the icon is an error the person is told of.
    w.cx.update(|cx| {
        state::update(cx, |settings| {
            settings.startup.keep_in_tray = true;
            settings.tray.hide_icon = true;
        });
        configure_tray(cx, false);
    });
    assert!(tray::keep_running(), "closing the window still hides it");
    assert_eq!(w.notifications(), 0, "no icon was asked for");
    w.cx.update(|cx| {
        state::update(cx, |settings| settings.tray.hide_icon = false);
        configure_tray(cx, false);
    });
    assert_eq!(w.notifications(), 1, "the icon is asked for again");
    tray::set_keep_running(false);
}

#[gpui_kit::test]
fn a_start_in_the_tray_shows_the_icon_while_keep_running_is_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.cx.update(|cx| {
        state::update(cx, |settings| settings.tray.hide_icon = true);
        configure_tray(cx, true);
    });
    assert_eq!(
        w.notifications(),
        1,
        "hiding the icon counts only with Keep running in the tray"
    );
}

#[test]
fn a_closed_folders_notice_joins_its_sentences_as_the_language_does() {
    use glint_model::i18n::{Language, Separator, join, speaking};
    // In Chinese the catalog runs two sentences together, so a hand-written space shows.
    for language in [Language::En, Language::ZhHans, Language::Pseudo] {
        let (said, joined) = speaking(language, || {
            let said = closed_words(false, true);
            let parts = [
                t!("Your account may not open or change anything there.").to_string(),
                t!("Get access to open it.").to_string(),
            ];
            (said, join(&parts, Separator::Sentence))
        });
        assert_eq!(said, joined, "{language:?}");
    }
    // Nothing to join when Windows offers no way in.
    let alone = speaking(Language::ZhHans, || closed_words(true, false));
    let why = speaking(Language::ZhHans, || {
        t!("Glint shows what's in it from instant search, but your account may not open or change anything there.")
            .to_string()
    });
    assert_eq!(alone, why);
}
