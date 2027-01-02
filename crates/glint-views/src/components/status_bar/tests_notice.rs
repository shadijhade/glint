//! The notices on the bar (`notice.rs`), and what a notice over the files says and has for the keyboard.

use super::tests_aware::a_quiet_index;
use super::{Ends, StatusBar};
use crate::explorer;
use crate::explorer::fake::FakeDisk;
use crate::kit::NotificationType;
use crate::kit::prelude::*;
use crate::state;
use crate::testing::{self, has_id};
use glint_model::location::Location;
use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// The bar at the foot of a window.
struct Frame {
    bar: Entity<StatusBar>,
}

impl Render for Frame {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        col().size_full().justify_end().child(self.bar.clone())
    }
}

/// A window with the bar, whose notices are on it once that is chosen.
fn window(cx: &mut TestAppContext, on_bar: bool) -> VisualTestContext {
    window_and_bar(cx, on_bar).0
}

fn window_and_bar(cx: &mut TestAppContext, on_bar: bool) -> (VisualTestContext, Entity<StatusBar>) {
    cx.update(testing::init);
    let disk = FakeDisk::new();
    disk.folder("C:\\a", Vec::new());
    cx.update(|cx| {
        explorer::init_with(cx, disk.source());
        super::init_with(cx, a_quiet_index());
    });
    let (mut visual, frame) = testing::open_window(cx, |window, cx| {
        let bar = cx.new(|cx| StatusBar::new(window, cx));
        cx.new(|_| Frame { bar })
    });
    visual.update(|_, cx| {
        state::update(cx, |settings| settings.status.notices = on_bar);
        let here = Location::parse("C:\\a");
        explorer::explorer(cx).update(cx, |e, cx| e.navigate(here, explorer::NavOptions::default(), cx));
    });
    visual.run_until_parked();
    let bar = frame.read_with(&visual, |frame, _| frame.bar.clone());
    (visual, bar)
}

fn say(visual: &mut VisualTestContext, note: Notification) {
    visual.update(|window, cx| window.push_notification(note, cx));
    wait(visual, 300);
}

/// Lets `ms` pass, with a frame for what changes in it.
fn wait(visual: &mut VisualTestContext, ms: u64) {
    for _ in 0..ms.div_ceil(100) {
        testing::frame_after(visual, Duration::from_millis(100));
    }
    testing::frame_after(visual, Duration::ZERO);
}

/// Whether a notice is over the files, and what the one on the bar says.
fn seen(visual: &mut VisualTestContext) -> (bool, Option<String>) {
    testing::frame_after(visual, Duration::ZERO);
    let over = has_id(visual, "notification");
    let on_bar = has_id(visual, "status-notice").then(|| {
        let note = testing::by_id(visual, "status-notice");
        note.label().unwrap_or_default().to_string()
    });
    (over, on_bar)
}

fn on_bar(words: &str) -> (bool, Option<String>) {
    (false, Some(words.to_owned()))
}

#[gpui_kit::test]
fn notices_are_over_the_files_until_the_bar_is_chosen_for_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx, false);
    say(&mut visual, Notification::success("Copied 3 items"));
    assert_eq!(seen(&mut visual), (true, None));
    visual.update(|_, cx| state::update(cx, |settings| settings.status.notices = true));
    assert_eq!(seen(&mut visual), on_bar("Copied 3 items"));
    // It leaves by itself, as it would over the files.
    wait(&mut visual, 6000);
    assert_eq!(seen(&mut visual), (false, None));
}

#[gpui_kit::test]
fn a_notice_on_the_bar_has_its_button_and_one_that_closes_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx, true);
    let undone = Rc::new(Cell::new(0));
    let offer = |undone: &Rc<Cell<usize>>| {
        let undone = undone.clone();
        Notification::success("Moved 3 items").action(move |_, _, _| {
            let undone = undone.clone();
            Button::new("undo")
                .label("Undo")
                .on_click(move |_, _, _| undone.set(undone.get() + 1))
        })
    };
    say(&mut visual, offer(&undone));
    assert_eq!(seen(&mut visual), on_bar("Moved 3 items"));
    testing::click(&mut visual, "undo");
    assert_eq!(undone.get(), 1);
    testing::click(&mut visual, "status-notice-close");
    assert_eq!(seen(&mut visual), (false, None));
    // Tab gets to both.
    say(&mut visual, offer(&undone));
    for button in ["undo", "status-notice-close"] {
        visual.update(|window, cx| {
            if window.focused(cx).is_none() {
                window.focus_next(cx);
            }
        });
        let reached = (0..40).any(|_| {
            let is_on = testing::by_id(&mut visual, button).has_keyboard();
            if !is_on {
                testing::press(&mut visual, "tab");
            }
            is_on
        });
        assert!(reached, "{button}");
    }
    testing::press(&mut visual, "enter");
    assert_eq!(seen(&mut visual), (false, None));
}

/// The newest is on the bar. What went wrong before it is marked beside it, and comes back once the newer one is gone.
#[gpui_kit::test]
fn what_went_wrong_waits_behind_a_newer_notice(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx, true);
    say(
        &mut visual,
        Notification::error("The disk is full").title("Couldn't copy"),
    );
    assert_eq!(seen(&mut visual), on_bar("Couldn't copy\nThe disk is full"));
    assert!(!has_id(&mut visual, "status-notices-unfold"));
    say(&mut visual, Notification::success("Renamed"));
    assert_eq!(seen(&mut visual), on_bar("Renamed"));
    assert!(has_id(&mut visual, "status-notices-unfold"));
    wait(&mut visual, 5500);
    assert_eq!(seen(&mut visual), on_bar("Couldn't copy\nThe disk is full"));
    wait(&mut visual, 6000);
    assert_eq!(seen(&mut visual), (false, None));
}

#[gpui_kit::test]
fn all_notices_unfold_over_the_files_and_go_back_to_the_bar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx, true);
    // More than the bar has room for.
    let words = "One after another ".repeat(40);
    let words = words.trim_end();
    say(&mut visual, Notification::info(words.to_owned()).autohide(false));
    testing::click(&mut visual, "status-notices-unfold");
    assert_eq!(seen(&mut visual), (true, None));
    testing::click(&mut visual, "status-notices-fold");
    assert_eq!(seen(&mut visual), on_bar(words));
    // The next ones are on the bar again after all have gone from over the files.
    testing::click(&mut visual, "status-notices-unfold");
    visual.update(WindowExt::clear_notifications);
    wait(&mut visual, 500);
    say(&mut visual, Notification::info("Three"));
    assert_eq!(seen(&mut visual), on_bar("Three"));
}

/// Beside the toolbar in a window of an ordinary width a notice has one button of the bar's at its end: what shows all of
/// it, or if there is no more to it what closes it.
#[gpui_kit::test]
fn where_the_room_is_tight_a_notice_has_one_button_at_its_end(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, bar) = window_and_bar(cx, true);
    let mut ends_at = |rems: f32, note: Notification| {
        visual.update(|window, cx| {
            WindowExt::clear_notifications(window, cx);
            let room = f32::from(window.rem_size()) * rems;
            bar.update(cx, |bar, cx| {
                bar.ends().set(Ends {
                    each: room,
                    meet: false,
                });
                cx.notify();
            });
        });
        wait(&mut visual, 1_000);
        say(&mut visual, note);
        ["status-notices-unfold", "status-notice-close"].map(|id| has_id(&mut visual, id))
    };
    let failure = || Notification::error("The disk is full").title("Couldn't copy");
    assert_eq!(ends_at(30., failure()), [false, true]);
    assert_eq!(ends_at(12., failure()), [true, false]);
    assert_eq!(ends_at(12., Notification::success("Moved")), [false, true]);
    // Narrower still it is over the files.
    assert_eq!(ends_at(9., failure()), [false, false]);
}

/// Where the bar can't show a notice, it is over the files.
#[gpui_kit::test]
fn a_notice_is_over_the_files_where_the_bar_has_no_place_for_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx, true);
    let wide = visual.update(|window, _| window.viewport_size());
    say(&mut visual, Notification::warning("Look out").autohide(false));
    assert_eq!(seen(&mut visual), on_bar("Look out"));
    // In a narrow window.
    visual.simulate_resize(size(px(300.), wide.height));
    assert_eq!(seen(&mut visual), (true, None));
    visual.simulate_resize(wide);
    assert_eq!(seen(&mut visual), on_bar("Look out"));
    // Under a dialog.
    visual.update(|window, cx| {
        window.open_dialog(cx, |dialog, _, _| dialog.title("Properties"));
    });
    assert_eq!(seen(&mut visual), (true, None));
    visual.update(WindowExt::close_all_dialogs);
    testing::settle_notifications(&mut visual);
    assert_eq!(seen(&mut visual), on_bar("Look out"));
    // One that is more than words.
    let rich = Notification::info("Which?").content(|_, _, _| div().child("One of these").into_any_element());
    say(&mut visual, rich);
    assert_eq!(seen(&mut visual), (true, Some("Look out".to_owned())));
}

#[gpui_kit::test]
fn a_notice_under_the_pointer_stays_and_no_newer_one_takes_its_place(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx, true);
    say(&mut visual, Notification::success("Deleted"));
    let on_it = testing::bounds_of(&mut visual, "status-notice").center();
    visual.simulate_mouse_move(on_it, None, Modifiers::none());
    wait(&mut visual, 9000);
    say(&mut visual, Notification::success("Copied").autohide(false));
    assert_eq!(seen(&mut visual), on_bar("Deleted"));
    visual.simulate_mouse_move(point(px(5.), px(5.)), None, Modifiers::none());
    assert_eq!(seen(&mut visual), on_bar("Copied"));
}

/// Work that goes on changes its words where they are.
#[gpui_kit::test]
fn the_percent_of_work_changes_on_the_bar(cx: &mut TestAppContext) {
    struct Work;
    let _guard = testing::lock();
    let mut visual = window(cx, true);
    for percent in [40, 41] {
        let note = Notification::info(format!("{percent}%")).id1::<Work>(1_usize);
        visual.update(|window, cx| crate::notices::corner::show_under_way(note, window, cx));
        assert_eq!(seen(&mut visual), on_bar(&format!("{percent}%")));
    }
}

/// Over the files, Tab gets to the button that closes a notice and shows it, and a screen reader is told what it says.
#[gpui_kit::test]
fn a_notice_over_the_files_is_named_and_closes_from_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx, false);
    say(
        &mut visual,
        Notification::error("The disk is full")
            .title("Couldn't copy")
            .with_type(NotificationType::Error)
            .autohide(false),
    );
    let note = testing::by_id(&mut visual, "notification");
    assert_eq!(note.label(), Some("Couldn't copy\nThe disk is full"));
    testing::assert_comes_with_tab(&mut visual, "the button that closes it", |visual| {
        testing::by_id(visual, "close")
    });
    // Back to it from where Tab has gone on.
    testing::press(&mut visual, "shift-tab");
    testing::press(&mut visual, "enter");
    testing::settle_notifications(&mut visual);
    assert_eq!(seen(&mut visual), (false, None));
}
