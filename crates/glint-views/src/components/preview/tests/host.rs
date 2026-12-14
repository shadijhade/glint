//! Windows' own previewers: what the host is asked, and what is shown when it has none.

use super::*;
use crate::components::preview::cards::{Plain, PlainCard};
use crate::components::preview::shell::PATIENCE;
use crate::components::preview::{Cover, MIN_WIDTH, Place};
use crate::state;
use glint_model::store::{Settings, Theme};

impl Env {
    /// How the host stands for the preview that is the body.
    fn host(&mut self) -> State {
        self.visual.run_until_parked();
        let host = self.body_as::<ShellHost>().expect("the host is the body");
        host.read_with(&self.visual, |host, _| host.state().clone())
    }

    /// Draws a frame, and gives how often the host was told of the box and asked for a preview until now.
    fn frame(&mut self) -> (usize, usize) {
        self.visual.update(TestWindowExt::render_frame);
        self.visual.run_until_parked();
        (self.fake.count("set_rect"), self.fake.count("show"))
    }
}

#[gpui_kit::test]
fn a_binary_file_goes_to_windows_previewer_over_its_bytes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let path = env.path("blob.zzqq");
    env.fake.texts.borrow_mut().insert(path.clone(), Ok(bytes()));
    env.select("blob.zzqq");
    let probe = env.body_as::<TextProbe>().expect("an unknown extension is probed");
    let host = probe.read_with(&env.visual, |p, _| match p.state() {
        Probed::Binary(previewer) => previewer.view().downcast::<ShellHost>().ok(),
        _ => None,
    });
    let host = host.expect("windows' previewer is asked for");
    assert!(
        env.fake.logged().contains(&format!("show 1 {path}")),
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
fn the_bytes_are_searched_until_windows_previewer_is_over_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_files("bytes", &[("blob.zzqq", b"\0\0 a needle \0")]);
    env.fake.texts.borrow_mut().insert(env.path("blob.zzqq"), Ok(bytes()));
    env.select("blob.zzqq");
    let view = env.entry_view().expect("an item is shown");
    assert!(view.update_in(&mut env.visual, EntryView::find));
    env.type_in("needle");
    env.until("the bytes are searched", |env| {
        let status = view.read_with(&env.visual, EntryView::find_status);
        status.is_some_and(|status| status.text == "1 of 1")
    });
    assert!(env.has("1 of 1"), "the bar follows the bytes under the previewer");
    // What Windows draws can't be searched from here.
    env.fake.say(Event::Ready);
    env.settle();
    assert!(!env.has_id("preview-find"));
    assert!(!view.update_in(&mut env.visual, EntryView::find));
}

#[gpui_kit::test]
fn the_host_follows_the_box_hides_for_dialogs_and_menus_and_lets_go_when_the_item_changes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("report.doc");
    assert_eq!(env.body(), Some(Body::Shell));
    let path = env.path("report.doc");
    assert_eq!(env.fake.count(&format!("show 1 {path}")), 1);
    let first = env.fake.rect.get().expect("shown over a rectangle");

    // A frame at the same size doesn't move it again.
    let (moved, _) = env.frame();
    assert_eq!(
        env.frame(),
        (moved + 1, 1),
        "set_rect is told each frame; the host ignores the same one"
    );

    // The window grows: the rectangle follows.
    env.visual.simulate_resize(size(px(1200.), px(800.)));
    env.frame();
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
    env.frame();
    assert_eq!(env.fake.count("hide 1"), 1, "{:?}", env.fake.logged());
    env.visual.update(WindowExt::close_dialog);
    env.frame();
    assert_eq!(env.fake.count("reveal_host 1"), 1, "{:?}", env.fake.logged());

    // Another item: the handler is unloaded.
    assert_eq!(env.fake.count("unload"), 0);
    env.select("notes.txt");
    assert_eq!(env.fake.count("unload 1"), 1);
}

/// The window is drawn anew for each change, without anything else asking for a frame.
#[gpui_kit::test]
fn the_host_hides_until_the_last_menu_or_drawer_over_it_is_gone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("report.doc");
    let menu = env.visual.update(|_, cx| Cover::new(cx));
    env.visual.run_until_parked();
    assert_eq!(env.fake.count("hide 1"), 1);
    let drawer = env.visual.update(|_, cx| Cover::new(cx));
    drop(menu);
    env.frame();
    assert_eq!(env.fake.count("reveal_host"), 0, "the drawer is still open");
    drop(drawer);
    env.visual.run_until_parked();
    assert_eq!(env.fake.count("reveal_host 1"), 1);
    assert_eq!(env.fake.count("hide"), 1, "it was hidden already");
}

#[gpui_kit::test]
fn a_type_with_no_previewer_keeps_its_icon_and_the_hosts_reason(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("report.doc");
    env.fake.say(Event::Unavailable {
        reason: "Windows has no previewer for this type.".into(),
    });
    env.until("the reason shows", |env| {
        env.has("Windows has no previewer for this type.")
    });
    assert!(!env.has_id("preview-unblock"));

    // There is nothing left to place, hide or end.
    let before = env.frame();
    env.visual.simulate_resize(size(px(1200.), px(800.)));
    assert_eq!(env.frame(), before);
    let menu = env.visual.update(|_, cx| Cover::new(cx));
    env.frame();
    drop(menu);
    assert_eq!(env.frame(), before);
    env.select("notes.txt");
    for call in ["hide", "reveal_host", "unload"] {
        assert_eq!(env.fake.count(call), 0, "{call}");
    }
}

#[gpui_kit::test]
fn a_window_without_a_handle_has_no_previewer_and_says_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.fake.no_window.set(true);
    env.select("report.doc");
    assert_eq!(env.host(), State::Unavailable(SharedString::default()));
    assert!(!env.has_id("preview-shell-note"));
}

#[gpui_kit::test]
fn a_host_that_never_answers_is_given_up_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("report.doc");
    env.executor.advance_clock(PATIENCE / 2);
    assert!(matches!(env.host(), State::Starting(_)));
    env.executor.advance_clock(PATIENCE);
    env.visual.run_until_parked();
    assert!(env.has("This kind of file's previewer stopped responding. Open it to see it."));
    assert_eq!(env.fake.count("unload 1"), 1, "one that comes late isn't shown");
    env.frame();
    assert_eq!(env.fake.count("show"), 1);
}

#[gpui_kit::test]
fn a_preview_the_host_lost_leaves_the_icon(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("report.doc");
    env.fake.lose();
    assert_eq!(env.host(), State::Unavailable(SharedString::default()));
    env.frame();
    assert_eq!(env.fake.count("show"), 1, "it isn't asked for over and over");
    assert!(!env.has_id("preview-shell-note"));
}

/// A rename, move or delete takes the file from the previewer, which holds it open. It is still there afterwards when
/// Windows refused, or when an earlier version was put in its place.
#[gpui_kit::test]
fn a_file_glint_took_back_is_previewed_again_once_it_is_returned(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("report.doc");
    let path = env.path("report.doc");
    env.fake.say(Event::Ready);
    assert!(matches!(env.host(), State::Ready(_)));
    env.fake.say(Event::Released);
    assert_eq!(env.host(), State::Released);
    let before = env.frame();
    assert_eq!(env.frame(), before, "Glint has the file");
    env.fake.say(Event::Returned);
    env.visual.run_until_parked();
    assert_eq!(env.fake.count(&format!("show 2 {path}")), 1);
    env.fake.say(Event::Ready);
    assert!(matches!(env.host(), State::Ready(_)));
}

#[gpui_kit::test]
fn the_host_is_asked_again_when_the_theme_or_the_switch_in_settings_changes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let change = |env: &mut Env, change: fn(&mut Settings)| {
        env.visual.update(|_, cx| state::update(cx, change));
        env.frame();
        let asked = env.fake.asked.borrow();
        let (_, options) = *asked.last().expect("a preview was asked for");
        (asked.len(), options.dark, options.allowed)
    };
    env.visual.update(|_, cx| state::update(cx, |s| s.theme = Theme::Light));
    env.select("report.doc");
    env.fake.say(Event::Ready);
    assert_eq!(change(&mut env, |s| s.show_hidden = true), (1, false, true));
    assert_eq!(change(&mut env, |s| s.theme = Theme::Dark), (2, true, true));
    assert_eq!(
        change(&mut env, |s| s.preview.windows_previewers = false),
        (3, true, false)
    );
    env.fake.say(Event::Unavailable { reason: "Off".into() });
    assert_eq!(env.host(), State::Unavailable("Off".into()));
    assert_eq!(
        change(&mut env, |s| s.preview.windows_previewers = true),
        (4, true, true)
    );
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
    env.fake.say(Event::Downloaded);
    env.until("the refusal shows", |env| env.has(DOWNLOADED));
    assert!(env.has("Unblock"), "the refusal offers to unblock the file");
    let refused = env.frame();
    assert_eq!(env.frame(), refused, "there is nothing to place");
    // Another file unblocked changes nothing here.
    env.visual
        .update(|_, cx| shell::unblocked(&[format!("{}\\notes.txt", env.folder)], cx));
    assert_eq!(env.frame(), refused);
    assert!(env.has(DOWNLOADED));

    env.click("preview-unblock");
    assert_eq!(env.fake.count("unblock"), 1);
    assert!(env.fake.logged().contains(&format!("unblock {path}")));
    // Unblocked, the file's preview is asked for again, and the refusal goes with its button.
    env.until("the preview is asked for again", |env| {
        env.fake.count(&format!("show 2 {path}")) == 1
    });
    assert!(!env.has(DOWNLOADED) && !env.has_id("preview-unblock"));
    env.fake.say(Event::Ready);
    assert!(matches!(env.host(), State::Ready(_)));
    assert!(
        !env.has_id("preview-shell-note"),
        "a preview that is there needs no words"
    );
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
                    let host = cx.new(|cx| ShellHost::new(&entry, Place::Pane, false, under, cx));
                    Boxed { host, width }
                })
            });
            visual.update(TestWindowExt::render_frame);
            fake.say(Event::Downloaded);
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
    assert!(env.fake.logged().contains(&format!("show 1 {}", env.path("book.mobi"))));
}
