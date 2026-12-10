use super::*;
use crate::testing;
use crate::updater::installer::LaunchError;
use crate::updater::model::Policy;
use crate::updater::tests::{Rig, SIG_GOOD, Setup, build_rig, build_rig_with};
use crate::updater::{RELEASES, set_shared};
use gpui_kit::test::TestWindowExt as _;
use std::sync::Arc;
use std::time::Duration;

/// A bar that draws the header's Update button, as the toolbar does.
struct Bar;

impl Render for Bar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().children(update_button(cx))
    }
}

/// The header's update button as the window shows it.
#[derive(Debug, PartialEq)]
enum Button {
    Absent,
    Unlabelled,
    Labelled(String),
}

fn button(visual: &mut VisualTestContext) -> Button {
    visual.update(|window, cx| {
        window.render_frame(cx);
        match window.try_find("update") {
            None => Button::Absent,
            Some(element) => element
                .label()
                .map_or(Button::Unlabelled, |label| Button::Labelled(label.to_string())),
        }
    })
}

fn wait_for(visual: &mut VisualTestContext, rig: &Rig, done: impl Fn(&Updater) -> bool) {
    for _ in 0..400 {
        visual.run_until_parked();
        if visual.update(|_, cx| done(rig.updater.read(cx))) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the updater never got there");
}

#[gpui_kit::test]
fn the_header_button_shows_only_while_an_update_waits(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.executor().allow_parking();
    cx.update(testing::init);
    let (mut visual, bar) = testing::open_window(cx, |_, cx| cx.new(|_| Bar));
    let rig = visual.update(|_, cx| {
        let rig = build_rig(cx, Policy::SelfUpdating, "0.9.5", false);
        set_shared(cx, rig.updater.clone());
        rig
    });
    let redraw = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| bar.update(cx, |_, cx| cx.notify()));
        visual.run_until_parked();
    };
    assert_eq!(button(&mut visual), Button::Absent, "nothing newer is known: no button");
    rig.fake.serve("0.99.0", SIG_GOOD);
    visual.update(|_, cx| rig.updater.update(cx, |u, cx| u.check(true, cx)));
    wait_for(&mut visual, &rig, |u| u.available().is_some());
    redraw(&mut visual);
    assert_eq!(button(&mut visual), Button::Labelled("Update".to_string()));
}

#[gpui_kit::test]
fn the_header_button_restarts_once_the_update_is_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.executor().allow_parking();
    cx.update(testing::init);
    let (mut visual, bar) = testing::open_window(cx, |_, cx| cx.new(|_| Bar));
    let rig = visual.update(|_, cx| {
        let rig = build_rig_with(cx, Setup::new(Policy::SelfUpdating, "0.9.5").auto());
        set_shared(cx, rig.updater.clone());
        rig
    });
    rig.fake.serve("0.99.0", SIG_GOOD);
    visual.update(|_, cx| rig.updater.update(cx, |u, cx| u.check(false, cx)));
    wait_for(&mut visual, &rig, |u| u.install_state() == Install::Ready);
    visual.update(|_, cx| bar.update(cx, |_, cx| cx.notify()));
    visual.run_until_parked();
    assert_eq!(button(&mut visual), Button::Labelled("Restart to update".to_string()));
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click(SharedString::from("update"), cx);
    });
    for _ in 0..200 {
        visual.run_until_parked();
        if *rig.quit.borrow() == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(*rig.quit.borrow(), 1, "a click restarts into it");
}

#[gpui_kit::test]
fn a_replaced_download_takes_its_progress_notice_away_even_unseen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.executor().allow_parking();
    cx.update(testing::init);
    let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Bar));
    let count = |visual: &mut VisualTestContext| visual.update(|window, cx| window.notifications(cx).len());
    let downloading = UpdaterEvent::Downloading {
        version: "0.98.0".into(),
        percent: Some(40),
    };
    visual.update(|window, cx| show(&downloading, window, cx));
    testing::settle_notifications(&mut visual);
    assert_eq!(count(&mut visual), 1);
    // The window went to the tray before a newer version took the download's place.
    pretend_hidden(true);
    visual.update(|window, cx| show(&UpdaterEvent::Replaced, window, cx));
    testing::settle_notifications(&mut visual);
    pretend_hidden(false);
    assert_eq!(count(&mut visual), 0, "no progress stays behind for when it is back");
}

#[gpui_kit::test]
fn notices_wait_while_the_window_is_hidden_and_windows_says_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.executor().allow_parking();
    cx.update(testing::init);
    let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Bar));
    let count = |visual: &mut VisualTestContext| visual.update(|window, cx| window.notifications(cx).len());
    // The setup program's copy has the app identity Windows' notifications need (lib.rs sets it).
    cx.update(|cx| cx.set_app_identity(glint_core::host::IDENTIFIER, "Glint"));
    pretend_hidden(true);
    let ready = UpdaterEvent::Ready {
        version: "0.99.0".into(),
        waiting: true,
    };
    for event in [
        UpdaterEvent::Found {
            version: "0.98.0".into(),
            offer: Offer::Install,
        },
        ready.clone(),
        UpdaterEvent::Downloading {
            version: "0.99.0".into(),
            percent: Some(5),
        },
        UpdaterEvent::Updated {
            version: "0.9.5".into(),
        },
    ] {
        visual.update(|window, cx| show(&event, window, cx));
    }
    visual.run_until_parked();
    assert_eq!(count(&mut visual), 0, "nothing in a window nobody sees");
    let held = visual.update(|_, cx| cx.try_global::<Held>().map(|h| h.0.clone()).unwrap_or_default());
    assert!(
        matches!(
            held.as_slice(),
            [
                UpdaterEvent::Ready { version: offered, waiting: true },
                UpdaterEvent::Updated { version: greeted },
            ] if offered == "0.99.0" && greeted == "0.9.5"
        ),
        "the latest offer and the greeting: {held:?}"
    );
    let told = cx.shown_system_notifications();
    assert_eq!(told.len(), 2, "Windows said each offer: {told:?}");
    assert_eq!(
        told.last().map(|n| n.title.to_string()).as_deref(),
        Some("Glint 0.99.0 is ready")
    );
    // Back on screen: what waited shows.
    pretend_hidden(false);
    visual.update(show_held);
    visual.run_until_parked();
    assert_eq!(count(&mut visual), 2);
    assert!(visual.update(|_, cx| cx.try_global::<Held>().is_none_or(|h| h.0.is_empty())));
}

#[gpui_kit::test]
fn every_notice_can_be_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.executor().allow_parking();
    cx.update(testing::init);
    let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Bar));
    let mut events = vec![];
    for offer in [Offer::Install, Offer::Scoop, Offer::Download] {
        events.push(UpdaterEvent::Found {
            version: "0.99.0".into(),
            offer,
        });
    }
    events.extend([
        UpdaterEvent::Ready {
            version: "0.99.0".into(),
            waiting: true,
        },
        UpdaterEvent::Updated {
            version: "0.99.0".into(),
        },
        UpdaterEvent::Downloading {
            version: "0.99.0".into(),
            percent: Some(40),
        },
        UpdaterEvent::Downloading {
            version: "0.99.0".into(),
            percent: None,
        },
        UpdaterEvent::Ready {
            version: "0.99.0".into(),
            waiting: false,
        },
        UpdaterEvent::Replaced,
        UpdaterEvent::Installing {
            version: "0.99.0".into(),
        },
        UpdaterEvent::Failed {
            error: Arc::new(InstallError::Launch(LaunchError::Denied)),
            url: format!("{RELEASES}/tag/v0.99.0"),
        },
    ]);
    for event in &events {
        visual.update(|window, cx| {
            show(event, window, cx);
            window.render_frame(cx);
        });
        visual.run_until_parked();
    }
}
