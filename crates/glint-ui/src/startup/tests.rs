use super::*;
use crate::explorer::fake::{FakeDisk, file};
use crate::explorer::{Notice, init_with};
use crate::testing;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::sync::Mutex;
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
        window,
        installs: Arc::new(Mutex::new(Vec::new())),
    }
}

impl World {
    fn path(&mut self) -> String {
        self.cx
            .update(|cx| explorer::explorer(cx).read(cx).current_path().to_string())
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
            explorer::explorer(cx).update(cx, |e, cx| e.navigate_task(path, explorer::NavOptions::default(), cx))
        });
        self.window.foreground_executor().block_test(task);
    }

    fn say(&mut self, notice: &Notice) {
        self.cx.update(|cx| show_notice(cx, notice));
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
        self.window.update(|window, cx| {
            window.render_frame(cx);
            window.try_find_by_label(label).is_some()
        })
    }

    fn press(&mut self, label: &str) {
        self.window.update(|window, cx| {
            window.render_frame(cx);
            let id = window
                .find_by_label(label)
                .path()
                .last()
                .cloned()
                .expect("a button with an id");
            window.click(id, cx);
        });
        self.settle();
    }

    /// Lets what is under way finish, and the notifications that were taken down leave.
    fn settle(&mut self) {
        for _ in 0..40 {
            self.window.run_until_parked();
            std::thread::sleep(Duration::from_millis(2));
        }
        self.window.executor().advance_clock(Duration::from_millis(500));
        self.window.run_until_parked();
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
        path: "C:\\images".into(),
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
fn an_archive_with_a_password_is_asked_for_in_a_dialog_not_told_in_a_notice(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let tab = w.tab();
    let notice = Notice::ArchivePassword {
        path: "C:\\secret.7z".into(),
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
fn the_archive_reading_notice_comes_with_stop_follows_the_read_and_goes_when_it_ends(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let progress = |done| ReadingNote::Progress {
        target: "C:\\big.tar.gz".into(),
        archive: "C:\\big.tar.gz".into(),
        done,
        total: 100,
    };
    w.cx.update(|cx| archive_reading(cx, progress(10)));
    w.settle();
    assert_eq!(w.notifications(), 1);
    assert!(w.has("Stop"));
    // Asked again as it goes: the same notice, not another.
    w.cx.update(|cx| archive_reading(cx, progress(60)));
    w.settle();
    assert_eq!(w.notifications(), 1);
    // The read ends: it goes.
    w.cx.update(|cx| {
        archive_reading(
            cx,
            ReadingNote::Ended {
                target: "C:\\BIG.tar.gz".into(),
                shown: true,
            },
        );
    });
    w.settle();
    assert_eq!(w.notifications(), 0, "found by the folder in any case");
    // Stop takes the notice down by itself.
    w.cx.update(|cx| archive_reading(cx, progress(30)));
    w.settle();
    w.press("Stop");
    assert_eq!(w.notifications(), 0);
}

#[gpui_kit::test]
fn an_update_waits_for_a_file_operation_to_end_and_says_so(cx: &mut TestAppContext) {
    use crate::explorer::fake::FakeDisk;
    let _guard = testing::lock();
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
            e.navigate_task("C:\\b", explorer::NavOptions::default(), cx)
        })
    });
    window.foreground_executor().block_test(went);

    // Nothing running: it goes ahead at once, with no notice.
    let ran = Rc::new(std::cell::Cell::new(0));
    let again = ran.clone();
    cx.update(|cx| when_operations_done(cx, Box::new(move |_| again.set(again.get() + 1))));
    assert_eq!(ran.get(), 1);

    // A paste under way: it waits, and the notice says why.
    let gate = disk.hold_ops();
    disk.set_clipboard(&["C:\\a\\one.txt"], false);
    let pasting = cx.update(|cx| explorer::explorer(cx).update(cx, |e, cx| e.paste(None, cx)));
    window.run_until_parked();
    assert_eq!(cx.update(|cx| explorer::explorer(cx).read(cx).busy_count()), 1);
    let again = ran.clone();
    cx.update(|cx| when_operations_done(cx, Box::new(move |_| again.set(again.get() + 1))));
    window.run_until_parked();
    assert_eq!(ran.get(), 1, "waiting");
    let said = window.update(|window, cx| window.notifications(cx).len());
    assert_eq!(said, 1, "a notice says what it waits for");

    // The paste ends: the update goes ahead, once, and the notice goes.
    gate.close();
    window.foreground_executor().block_test(pasting);
    for _ in 0..40 {
        window.run_until_parked();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(ran.get(), 2, "ran once the operation ended");
    // The notice leaves once its exit has played.
    window.executor().advance_clock(Duration::from_millis(500));
    window.run_until_parked();
    let said = window.update(|window, cx| window.notifications(cx).len());
    assert_eq!(said, 0, "the notice is gone");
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
