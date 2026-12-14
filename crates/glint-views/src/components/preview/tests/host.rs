//! Windows' own previewers: what the host is asked, and what is shown when it has none.

use super::*;
use crate::components::preview::MIN_WIDTH;
use crate::components::preview::cards::{Plain, PlainCard};

#[gpui_kit::test]
fn a_binary_file_goes_to_windows_previewer_over_its_bytes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let path = env.path("blob.zzqq");
    env.fake.probes.borrow_mut().insert(
        path.clone(),
        Ok(Probe {
            binary: true,
            empty: false,
        }),
    );
    env.select("blob.zzqq");
    let probe = env.body_as::<TextProbe>().expect("an unknown extension is probed");
    let host = probe.read_with(&env.visual, |p, _| match p.state() {
        Probed::Binary(previewer) => previewer.view().downcast::<ShellHost>().ok(),
        _ => None,
    });
    let host = host.expect("windows' previewer is asked for");
    assert!(
        env.fake.logged().contains(&format!("show {PANE} {path}")),
        "{:?}",
        env.fake.logged()
    );
    let bounds = host
        .read_with(&env.visual, |h, _| h.bounds())
        .expect("the box was measured");
    assert!(bounds.size.width > px(100.) && bounds.size.height > px(100.));
    assert_eq!(
        env.fake.rect.get().map(|r| r.size),
        Some(bounds.size),
        "the host was told the box's rectangle"
    );
}

#[gpui_kit::test]
fn the_host_follows_the_box_hides_for_dialogs_and_menus_and_lets_go_when_the_item_changes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("report.doc");
    assert_eq!(env.body(), Some(Body::Shell));
    let path = env.path("report.doc");
    assert_eq!(env.fake.count(&format!("show {PANE} {path}")), 1);
    let first = env.fake.rect.get().expect("shown over a rectangle");

    // A frame at the same size doesn't move it again.
    let moved = env.fake.count("set_rect");
    env.visual.update(TestWindowExt::render_frame);
    assert_eq!(
        env.fake.count("set_rect"),
        moved + 1,
        "set_rect is told each frame; the host ignores the same one"
    );

    // The window grows: the rectangle follows.
    env.visual.simulate_resize(size(px(1200.), px(800.)));
    env.visual.update(TestWindowExt::render_frame);
    let second = env.fake.rect.get().expect("moved");
    assert!(second.size.width > first.size.width, "{first:?} -> {second:?}");

    // A dialog covers the window: hidden, then shown again.
    env.visual.update(|window, cx| {
        crate::dialogs::confirm(
            window,
            cx,
            "Delete?".into(),
            "Sure?".into(),
            "Delete".into(),
            crate::dialogs::Question::Danger,
            |_, _| {},
        );
    });
    env.visual.run_until_parked();
    env.visual.update(TestWindowExt::render_frame);
    assert_eq!(env.fake.count(&format!("hide {PANE}")), 1, "{:?}", env.fake.logged());
    env.visual.update(WindowExt::close_dialog);
    env.visual.run_until_parked();
    env.visual.update(TestWindowExt::render_frame);
    assert_eq!(
        env.fake.count(&format!("reveal_host {PANE}")),
        1,
        "{:?}",
        env.fake.logged()
    );

    // A menu covers it too: the workspace says so.
    env.visual.update(|_, cx| shell::cover(cx));
    env.visual.update(TestWindowExt::render_frame);
    assert_eq!(env.fake.count(&format!("hide {PANE}")), 2);
    env.visual.update(|_, cx| shell::uncover(cx));
    env.visual.update(TestWindowExt::render_frame);
    assert_eq!(env.fake.count(&format!("reveal_host {PANE}")), 2);

    // Another item: the handler is unloaded.
    let unloads = env.fake.count(&format!("unload {PANE}"));
    env.select("notes.txt");
    assert_eq!(env.fake.count(&format!("unload {PANE}")), unloads + 1);
}

#[gpui_kit::test]
fn a_type_with_no_previewer_keeps_its_icon_and_the_hosts_reason(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("report.doc");
    let sender = env
        .fake
        .senders
        .borrow()
        .last()
        .cloned()
        .expect("a preview was asked for");
    sender
        .try_send(Event::Unavailable {
            reason: "Windows has no previewer for this type.".into(),
        })
        .expect("sent");
    env.until("the reason shows", |env| {
        env.has("Windows has no previewer for this type.")
    });
    // Ready is quiet.
    sender.try_send(Event::Ready).expect("sent");
    env.visual.run_until_parked();
    let host = env.body_as::<ShellHost>().expect("the host is the body");
    env.until("the host is ready", |env| {
        host.read_with(&env.visual, |h, _| *h.state() == State::Ready)
    });
}

#[gpui_kit::test]
fn a_window_without_a_handle_has_no_previewer_and_says_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.fake.no_window.set(true);
    env.select("report.doc");
    let host = env.body_as::<ShellHost>().expect("the host is the body");
    host.read_with(&env.visual, |h, _| {
        assert_eq!(*h.state(), State::Unavailable(String::new()));
    });
    assert!(!host.read_with(&env.visual, |h, _| h.is_shown()));
    assert!(!env.has_id("preview-shell-note"));
}

/// The text shown for a file that Windows' previewers refuse because it was downloaded from the internet.
const DOWNLOADED: &str =
    "Downloaded from the internet: like File Explorer, Glint doesn't preview these. Open it to see it.";

#[gpui_kit::test]
fn a_download_windows_wont_preview_can_be_unblocked_and_is_previewed_then(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("report.doc");
    let path = env.path("report.doc");
    let shows = format!("show {PANE} {path}");
    assert_eq!(env.fake.count(&shows), 1);
    let sender = env
        .fake
        .senders
        .borrow()
        .last()
        .cloned()
        .expect("a preview was asked for");
    // Another reason has no button.
    sender
        .try_send(Event::Unavailable {
            reason: "Windows has no previewer for this type.".into(),
        })
        .expect("sent");
    env.until("the reason shows", |env| {
        env.has("Windows has no previewer for this type.")
    });
    assert!(!env.has_id("preview-unblock"));
    sender.try_send(Event::Downloaded).expect("sent");
    env.until("the refusal shows", |env| env.has(DOWNLOADED));
    assert!(env.has("Unblock"), "the refusal offers to unblock the file");
    // Another file unblocked changes nothing here.
    env.visual
        .update(|_, cx| shell::unblocked(&[format!("{}\\notes.txt", env.folder)], cx));
    env.visual.update(TestWindowExt::render_frame);
    assert_eq!(env.fake.count(&shows), 1);
    assert!(env.has(DOWNLOADED));

    env.click("preview-unblock");
    assert_eq!(env.fake.count("unblock"), 1);
    assert!(env.fake.logged().contains(&format!("unblock {path}")));
    // Unblocked, the file's preview is asked for again, and the refusal goes with its button.
    env.until("the preview is asked for again", |env| env.fake.count(&shows) == 2);
    assert!(!env.has(DOWNLOADED) && !env.has_id("preview-unblock"));
    let sender = env.fake.senders.borrow().last().cloned().expect("asked for again");
    sender.try_send(Event::Ready).expect("sent");
    let host = env.body_as::<ShellHost>().expect("the host is the body");
    env.until("the host is ready", |env| {
        host.read_with(&env.visual, |h, _| *h.state() == State::Ready)
    });
}

/// A host in a box this wide, as a preview pane has it.
struct Boxed {
    host: Entity<ShellHost>,
    width: f32,
}

impl Render for Boxed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        col().w(px(self.width)).h(px(480.)).child(self.host.clone())
    }
}

#[gpui_kit::test]
fn the_refusal_and_its_unblock_button_fit_a_preview_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let fake = Rc::new(Fake::default());
    cx.update(|cx| sources::init_with(cx, fake.sources()));
    let entry = file("C:\\x", "report.doc", 4096, 3);
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        for width in [MIN_WIDTH, 290., 448.] {
            let (mut visual, _) = testing::open_window(cx, |_, cx| {
                cx.new(|cx| {
                    let under = cx.new(|_| PlainCard::new(entry.clone(), Plain::Icon)).into();
                    let host = cx.new(|cx| ShellHost::new(&entry, PANE, false, under, cx));
                    Boxed { host, width }
                })
            });
            visual.update(TestWindowExt::render_frame);
            let sender = fake.senders.borrow().last().cloned().expect("a preview was asked for");
            sender.try_send(Event::Downloaded).expect("sent");
            visual.run_until_parked();
            let [words, button] = visual.update(|window, cx| {
                window.render_frame(cx);
                [DOWNLOADED, "Unblock"].map(|label| window.find_by_label(label).bounds())
            });
            for (what, bounds) in [("the words", words), ("the button", button)] {
                let (left, right) = (f32::from(bounds.left()), f32::from(bounds.right()));
                assert!(
                    left >= 0. && right <= width,
                    "{what} at {width} px, right to left: {rtl}: {left} to {right}"
                );
            }
            if width == MIN_WIDTH {
                assert!(
                    button.top() >= words.bottom(),
                    "under the words in the narrowest pane, right to left: {rtl}: {words:?} {button:?}"
                );
            }
        }
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn an_e_book_is_left_to_windows_previewer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    // Glint has no book reader: Windows' previewer is asked, over the file's icon.
    env.select("book.mobi");
    assert_eq!(env.body(), Some(Body::Shell));
    assert!(
        env.fake
            .logged()
            .contains(&format!("show {PANE} {}", env.path("book.mobi")))
    );
}
