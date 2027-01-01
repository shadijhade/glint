//! Quick Look: opening it, its keys and its buttons, the previewer it takes from the pane, and what is done to the item
//! in it.

mod place;
mod window;

use super::frame::at;
use super::*;
use crate::components::preview::player::fake::plays_all;
use crate::components::preview::previewer::Previewer;
use crate::components::preview::quick_look::{self, QuickLook};
use crate::explorer::{Deleting, FileOp, Wider};
use glint_model::aware::ClipboardMode;
use glint_model::paths::RECYCLE_BIN;
use gpui_kit::accesskit::Live;
use gpui_kit::test::TestEventExt as _;
use gpui_kit::{Bounds, size};

impl Env {
    /// Opens a folder of text files with these names, and Quick Look on the one named `on`.
    fn look_in(&mut self, names: &[&'static str], on: &str) {
        self.open_folder("texts", |dir| names.iter().map(|name| file(dir, name, 10, 1)).collect());
        self.select(on);
        self.look();
    }

    /// Selects these files, with the keyboard on the first.
    fn pick(&mut self, names: &[&str]) {
        let paths = Vec::from_iter(names.iter().map(|name| self.path(name)));
        self.explorer.update(&mut self.visual, |e, cx| {
            e.set_selection(&paths, None, Some(Path::new(&paths[0])), cx);
        });
        self.settle();
    }

    /// The names of the files selected, in the order of the list.
    fn picked(&self) -> Vec<String> {
        self.explorer.read_with(&self.visual, |e, _| {
            let tab = e.active_tab().expect("a folder is open");
            let chosen = tab.rows.chosen(&tab.selection);
            chosen.iter().map(|entry| entry.name.clone()).collect()
        })
    }

    /// Waits for what Quick Look shows after a step, and says its name and place as the header does.
    fn stands_at(&mut self) -> (String, String) {
        self.settle();
        let name = self.looked_at().expect("it is open");
        let position = testing::by_id(&mut self.visual, "quick-look-position");
        (name, position.label().unwrap_or_default().to_owned())
    }

    fn bounds(&mut self, id: &'static str) -> Bounds<Pixels> {
        testing::bounds_of(&mut self.visual, id)
    }

    /// Another program leaves these files in the folder.
    fn leave(&mut self, names: &[&'static str]) {
        let folder = self.folder.clone();
        let files = names.iter().map(|name| file(&folder, name, 10, 1)).collect();
        self.disk.folder(&folder, files);
        self.explorer
            .update(&mut self.visual, |e, cx| e.reload_folder(&folder, cx));
        self.settle();
    }

    /// Presses a key in Quick Look, and says which item is in it then; none once it is closed.
    pub(super) fn after(&mut self, key: &str) -> Option<String> {
        self.press(key);
        self.settle();
        self.looked_at()
    }

    /// Where `id` is in Quick Look, if it is there. The pane under it may show the same.
    fn in_look(&mut self, id: &'static str) -> Option<Bounds<Pixels>> {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            let found = window.find_all(id).into_iter();
            let mut looked = found.filter(|element| element.path().contains(&"quick-look-entry".into()));
            looked.next().map(|element| element.bounds())
        })
    }
}

#[gpui_kit::test]
fn space_opens_quick_look_on_the_focused_item_and_space_or_escape_closes_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let first = env.path("notes.txt");
    env.explorer
        .update(&mut env.visual, |e, cx| e.select_only(Some(Path::new(&first)), cx));
    env.visual.run_until_parked();
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    assert!(env.dialog_open());
    assert!(env.explorer.read_with(&env.visual, |e, _| e.quick_look()));
    let ql = env.visual.update(|_, cx| quick_look::current(cx)).expect("it is open");
    assert_eq!(ql.read_with(&env.visual, |q, cx| q.entry(cx).name), "notes.txt");
    assert!(env.has("Quick Look: notes.txt"));
    // The same previewer, large, with a Close button and Maximize.
    assert!(env.has_id("quick-look-close") || env.has("Close"));
    assert!(env.has("Maximize preview"));

    // Space closes it.
    env.press("space");
    assert!(!env.dialog_open(), "Space closes it");
    assert!(!env.explorer.read_with(&env.visual, |e, _| e.quick_look()));
    // Escape too.
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    assert!(env.dialog_open());
    env.press("escape");
    assert!(!env.dialog_open(), "Escape closes it");
    assert!(!env.explorer.read_with(&env.visual, |e, _| e.quick_look()));
}

/// The arrows go through the list while Space is held. After a tap the next key may be down before Space is up, which
/// closes nothing.
#[gpui_kit::test]
fn the_space_that_opened_quick_look_closes_it_only_if_it_was_held(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_folder("texts", |dir| {
        ["a.txt", "b.txt"].map(|name| file(dir, name, 10, 1)).to_vec()
    });
    for (held_for, stays) in [(700, false), (80, true)] {
        env.select("a.txt");
        env.visual.update(quick_look::toggle);
        env.visual.run_until_parked();
        env.press("right");
        env.executor.advance_clock(Duration::from_millis(held_for));
        env.visual.update(|window, cx| window.key_up("space", cx));
        env.settle();
        assert_eq!(env.dialog_open(), stays, "after {held_for} ms");
        let on = env.explorer.read_with(&env.visual, |e, _| quick_look::looked(e));
        assert_eq!(on.expect("there is one").name, "b.txt");
    }
}

#[gpui_kit::test]
fn space_with_ctrl_shift_or_alt_doesnt_close_quick_look(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    for key in ["ctrl-space", "shift-space", "ctrl-shift-space", "alt-space"] {
        env.look();
        // Letting go of the Space that opened it would close it by now.
        env.executor.advance_clock(Duration::from_secs(1));
        assert_eq!(env.after(key).as_deref(), Some("notes.txt"), "{key}");
        assert_eq!(env.after("escape"), None);
    }
}

/// What a person has other keys for in the files has them here, and those that open Quick Look close it as Space does.
#[gpui_kit::test]
fn quick_look_goes_by_the_keys_that_a_person_chose(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_folder("texts", |dir| {
        ["a.txt", "b.txt", "c.txt"].map(|name| file(dir, name, 10, 1)).to_vec()
    });
    env.visual.update(|_, cx| {
        testing::choose_keys(cx, r#"{"QuickLook":["Ctrl+Y"],"Redo":[],"Delete":["Ctrl+D"]}"#);
    });
    env.select("a.txt");
    for key in ["ctrl-y", "space"] {
        env.look();
        assert_eq!(env.after(key), None, "{key}");
    }
    // Held, the key that opened it shows the file for only as long. Ctrl is let go of first here.
    env.look();
    env.executor.advance_clock(Duration::from_secs(1));
    env.visual.update(|window, cx| window.key_up("y", cx));
    env.settle();
    assert!(!env.dialog_open());
    env.look();
    assert_eq!(env.after("delete").as_deref(), Some("a.txt"));
    assert_eq!(env.after("ctrl-d").as_deref(), Some("b.txt"));
}

#[gpui_kit::test]
fn the_arrows_in_quick_look_move_through_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let first = env.path("notes.txt");
    env.explorer
        .update(&mut env.visual, |e, cx| e.select_only(Some(Path::new(&first)), cx));
    env.visual.run_until_parked();
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    let ql = env.visual.update(|_, cx| quick_look::current(cx)).expect("it is open");
    let rows: Vec<String> = env.explorer.read_with(&env.visual, |e, _| {
        e.active_tab()
            .map(|t| t.rows.iter().map(|r| r.name.clone()).collect())
            .unwrap_or_default()
    });
    let at = rows.iter().position(|n| n == "notes.txt").expect("listed");
    // The first step shows at once.
    env.press("down");
    assert_eq!(ql.read_with(&env.visual, |q, cx| q.entry(cx).name), rows[at + 1]);
    // The list underneath moved with it.
    let selected = env.explorer.read_with(&env.visual, |e, _| {
        e.active_tab()
            .and_then(|t| t.selection.iter().next().map(|p| p.to_str().unwrap().to_owned()))
    });
    assert_eq!(selected, Some(env.path(&rows[at + 1])));
    // A step right after it waits for the 70 ms to pass (a held key shows an item each 70 ms, not every row).
    env.press("right");
    assert_eq!(ql.read_with(&env.visual, |q, cx| q.entry(cx).name), rows[at + 1]);
    env.settle();
    assert_eq!(ql.read_with(&env.visual, |q, cx| q.entry(cx).name), rows[at + 2]);
    // Steps while it waits: the row the keyboard is on when the wait is over is the one shown.
    env.press("up");
    env.press("left");
    env.settle();
    assert_eq!(ql.read_with(&env.visual, |q, cx| q.entry(cx).name), "notes.txt");
    // At the first row there is no previous: it stays.
    env.explorer.update(&mut env.visual, |e, cx| {
        e.select_only(Some(Path::new(&format!("{}\\{}", env.folder, rows[0]))), cx);
    });
    env.settle();
    env.press("up");
    assert_eq!(ql.read_with(&env.visual, |q, cx| q.entry(cx).name), rows[0]);
    // The pane beside it settles on the same item once it closes.
    env.press("escape");
    env.until("the pane on the last item", |env| {
        env.shown_name().as_ref() == Some(&rows[0])
    });
}

#[gpui_kit::test]
fn the_pane_reads_nothing_under_quick_look_and_shows_its_last_item_after_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_folder("texts", |dir| {
        ["a.txt", "b.txt", "c.txt", "d.txt"]
            .map(|name| file(dir, name, 10, 1))
            .to_vec()
    });
    env.select("a.txt");
    env.look();
    let read = |env: &mut Env, name: &str| env.fake.count(&format!("text {}", env.path(name)));
    assert_eq!(read(&mut env, "a.txt"), 2, "one read for each place it is shown in");
    for name in ["b.txt", "c.txt", "d.txt"] {
        env.press("down");
        env.until("the next item in Quick Look", |env| {
            env.looked_at().as_deref() == Some(name)
        });
        env.settle();
        assert_eq!(read(&mut env, name), 1, "{name} is read for Quick Look alone");
        assert_eq!(
            env.shown_name().as_deref(),
            Some("a.txt"),
            "the pane keeps what it shows"
        );
    }
    env.press("escape");
    env.until("the pane on the last item", |env| {
        env.shown_name().as_deref() == Some("d.txt")
    });
    assert_eq!(
        ["b.txt", "c.txt", "d.txt"].map(|name| read(&mut env, name)),
        [1, 1, 2],
        "the pane reads only the item it closed on"
    );
}

/// An item picked just before Quick Look opens is on its way to the pane, which doesn't read it under Quick Look: it is
/// there after it.
#[gpui_kit::test]
fn an_item_on_its_way_to_the_pane_comes_after_quick_look(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let path = env.path("notes.txt");
    env.explorer
        .update(&mut env.visual, |e, cx| e.select_only(Some(Path::new(&path)), cx));
    env.look();
    env.settle();
    assert_eq!(env.shown(), Shown::Nothing);
    assert_eq!(env.fake.count("text "), 1, "Quick Look's");
    env.press("escape");
    env.until("the pane's preview", |env| {
        env.shown_name().as_deref() == Some("notes.txt")
    });
}

#[gpui_kit::test]
fn the_old_preview_stays_in_quick_look_until_the_next_one_is_ready(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_files(
        "pictures",
        &[("a.bmp", &bmp(4, 2, [1, 2, 3])), ("b.bmp", &bmp(4, 2, [4, 5, 6]))],
    );
    env.select("a.bmp");
    env.look();
    let (release, gate) = async_channel::bounded(1);
    *env.fake.media_gate.borrow_mut() = Some(gate);
    env.press("down");
    assert_eq!(
        env.looked_at().as_deref(),
        Some("a.bmp"),
        "no empty frame between two pictures"
    );
    assert!(env.has("Quick Look: a.bmp"));
    release.try_send(()).expect("the gate opens");
    env.until("the next picture", |env| env.looked_at().as_deref() == Some("b.bmp"));
    assert!(env.has("Quick Look: b.bmp"));
}

/// The wait isn't started anew by each item: with none ready, a held arrow key still shows one each time it is over.
#[gpui_kit::test]
fn a_held_arrow_key_goes_on_showing_items_that_are_slow_to_get_ready(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let names: Vec<String> = (0..12).map(|n| format!("{n:02}.bmp")).collect();
    let picture = bmp(4, 2, [1, 2, 3]);
    let files: Vec<(&str, &[u8])> = names.iter().map(|name| (name.as_str(), picture.as_slice())).collect();
    env.open_files("pictures", &files);
    env.select("00.bmp");
    env.look();
    let mut gates = Vec::new();
    let mut seen = vec![env.looked_at().expect("open")];
    // 10 steps, 70 ms apart, and no item's details ever arrive.
    for _ in 0..10 {
        let (never, gate) = async_channel::bounded::<()>(1);
        gates.push(never);
        *env.fake.media_gate.borrow_mut() = Some(gate);
        env.press("down");
        env.executor.advance_clock(Duration::from_millis(70));
        env.visual.run_until_parked();
        let now = env.looked_at().expect("open");
        if seen.last() != Some(&now) {
            seen.push(now);
        }
    }
    assert!(seen.len() >= 4, "one each 150 ms of the 700: {seen:?}");
}

/// Quick Look maximized stays so from item to item, and the next item's button says what it does.
#[gpui_kit::test]
fn the_next_item_in_a_maximized_quick_look_offers_to_restore_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    env.look();
    env.click("quick-look-maximize");
    env.press("down");
    env.until("the next item", |env| env.looked_at().as_deref() != Some("notes.txt"));
    assert!(env.has("Restore size") && !env.has("Maximize preview"));
}

/// A recording has nothing to look at, and its list is what one goes on with: it plays on a card, with the list in
/// sight around it (issue #100). The box is large again on the next item that isn't one.
#[gpui_kit::test]
fn a_recording_plays_on_a_card_over_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let _stop = env.visual.update(|_, cx| plays_all(cx));
    env.look_in(&["a.mp3", "b.txt"], "a.mp3");
    let resize = |env: &mut Env, width: f32, height: f32| {
        env.visual.simulate_resize(size(px(width), px(height)));
        testing::frames(&mut env.visual);
    };
    for (width, height) in [(1200., 800.), (640., 500.)] {
        resize(&mut env, width, height);
        let card = env.bounds("quick-look");
        assert!(card.size.height < px(340.) && card.right() <= px(width), "{card:?}");
        let parts = ["player-cover", "player-waveform", "player-controls", "quick-look-below"];
        let [cover, wave, controls, strip] = parts.map(|part| env.in_look(part).expect(part));
        assert!(cover.right() < wave.left() && cover.right() < controls.left());
        assert!(wave.bottom() < controls.top());
        assert!(
            strip.bottom() <= card.bottom(),
            "all of it is in the card: {strip:?} in {card:?}"
        );
    }

    // The rows of the details open upwards: the button that opened them is where it was.
    resize(&mut env, 1200., 800.);
    let folded = env.bounds("quick-look");
    assert!(
        (folded.center().y - px(400.)).abs() < px(2.),
        "in the middle: {folded:?}"
    );
    env.open_details();
    testing::frames(&mut env.visual);
    let open = env.bounds("quick-look");
    assert!(open.top() < folded.top(), "{open:?} after {folded:?}");
    assert!(
        (open.bottom() - folded.bottom()).abs() < px(1.),
        "{open:?} after {folded:?}"
    );

    env.press("down");
    env.stands_at();
    let large = env.bounds("quick-look");
    assert!(
        large.size.width > open.size.width && large.size.height > px(700.),
        "{large:?}"
    );
}

/// A card is as high as what is in it, and what there is to say of a recording that can't be played is little.
#[gpui_kit::test]
fn a_card_is_no_lower_for_a_recording_that_cannot_be_played(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let stop = env.visual.update(|_, cx| plays_all(cx));
    env.look_in(&["a.mp3"], "a.mp3");
    assert!(env.in_look("player").is_some());
    let plays = env.bounds("quick-look");
    stop();
    env.settle();
    assert!(env.in_look("player").is_none());
    let told = env.bounds("quick-look");
    assert!(told.size.height >= plays.size.height, "{told:?} after {plays:?}");
}

/// Ctrl and an arrow seek in what plays (issue #78): neither goes to another item, whatever is shown.
#[gpui_kit::test]
fn ctrl_and_the_arrows_stay_on_the_item(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    env.look();
    let shown = |env: &mut Env| env.looked().read_with(&env.visual, |view, _| view.entry().name.clone());
    let before = shown(&mut env);
    for key in ["ctrl-right", "ctrl-left"] {
        env.press(key);
        testing::frames(&mut env.visual);
        assert_eq!(shown(&mut env), before, "{key}");
    }
    env.press("right");
    testing::frames(&mut env.visual);
    assert_ne!(shown(&mut env), before, "the arrow alone does");
}

#[gpui_kit::test]
fn quick_look_can_be_maximized_and_closed_with_its_buttons(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    let ql = env.visual.update(|_, cx| quick_look::current(cx)).expect("open");
    assert!(!ql.read_with(&env.visual, QuickLook::is_maximized));
    env.click("quick-look-maximize");
    assert!(ql.read_with(&env.visual, QuickLook::is_maximized));
    assert!(env.has("Restore size"));
    env.click("quick-look-close");
    assert!(!env.dialog_open());
}

/// The pane's preview in the log is 1, Quick Look's 2, and the pane's is 3 when it's asked for again.
fn quick_look_borrows_windows_previewer(cx: &mut TestAppContext, the_panes_was_ready: bool) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("report.doc");
    let path = env.path("report.doc");
    assert_eq!(env.fake.count(&format!("show 1 {path}")), 1);
    if the_panes_was_ready {
        env.fake.say(Event::Ready);
    }
    env.look();
    env.fake.say(Event::Ready);
    testing::frames(&mut env.visual);
    assert_eq!(env.fake.count(&format!("show 2 {path}")), 1, "{:?}", env.fake.logged());
    // The pane's own is covered by the dialog and doesn't fight for the host.
    assert_eq!(env.fake.count("show"), 2);
    if !the_panes_was_ready {
        assert_eq!(env.host(), State::Waiting, "no spinner turns where nobody sees it");
    }
    env.press("space");
    testing::frames(&mut env.visual);
    let log = env.fake.logged();
    let at = |line: &str| log.iter().position(|logged| logged == line);
    let (gone, back) = (at("unload 2"), at(&format!("show 3 {path}")));
    assert!(
        gone.is_some() && back > gone,
        "the pane's previewer is shown again once Quick Look's is gone: {log:?}"
    );
    assert_eq!(env.fake.count("show"), 3);
}

#[gpui_kit::test]
fn quick_look_takes_windows_previewer_from_the_pane_and_gives_it_back(cx: &mut TestAppContext) {
    quick_look_borrows_windows_previewer(cx, true);
}

#[gpui_kit::test]
fn quick_look_takes_windows_previewer_while_the_panes_is_starting_and_gives_it_back(cx: &mut TestAppContext) {
    quick_look_borrows_windows_previewer(cx, false);
}

#[gpui_kit::test]
fn the_models_flag_opens_and_closes_quick_look_through_sync(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    env.explorer.update(&mut env.visual, |e, cx| e.set_quick_look(true, cx));
    env.visual.update(quick_look::sync);
    env.visual.run_until_parked();
    assert!(env.dialog_open());
    // Another tab coming forward clears the flag: Quick Look goes.
    env.explorer.update(&mut env.visual, |e, cx| {
        e.set_quick_look(false, cx);
        cx.notify();
    });
    env.visual.run_until_parked();
    assert!(!env.dialog_open());
}

#[gpui_kit::test]
fn quick_look_does_nothing_without_an_item(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.explorer.update(&mut env.visual, |e, cx| e.select_only(None, cx));
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    assert!(!env.dialog_open());
    assert!(!env.explorer.read_with(&env.visual, |e, _| e.quick_look()));
}

/// Another view of the file takes the place of the one that has the keyboard: Quick Look has it then, or no key would
/// do anything any more, Escape least of all.
#[gpui_kit::test]
fn the_keys_still_work_after_the_view_that_had_the_keyboard_is_gone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = setup(cx);
    env.open_files("data", &[("a.txt", b"text"), ("b.txt", b"text")]);
    env.select("a.txt");
    env.show_as(View::Hex);
    env.look();
    let bytes = env.looked_as::<super::super::hex::HexPreview>();
    env.focus(&bytes);
    env.show_as(View::File);
    assert_eq!(env.looked().read_with(&env.visual, |view, _| view.body()), Body::Text);
    env.press("down");
    env.settle();
    assert_eq!(env.looked_at().as_deref(), Some("b.txt"), "the arrows are Quick Look's");
    env.press("escape");
    assert_eq!(env.looked_at(), None);
}

/// The header's menu has its own keys while it is open.
#[gpui_kit::test]
fn the_menu_open_in_quick_look_takes_the_arrows_and_escape(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = setup(cx);
    env.select("notes.txt");
    env.look();
    env.click("quick-look-more");
    env.press("down");
    env.settle();
    assert_eq!(
        env.looked_at().as_deref(),
        Some("notes.txt"),
        "the arrow moved in the menu"
    );
    env.press("escape");
    assert_eq!(env.looked_at().as_deref(), Some("notes.txt"), "Escape closed the menu");
    env.press("escape");
    assert_eq!(env.looked_at(), None, "and the next one Quick Look");
}

/// Enter and Space on a button of the header press it: the dialog layer and Quick Look don't take them.
#[gpui_kit::test]
fn the_headers_buttons_are_pressed_with_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = setup(cx);
    env.select("notes.txt");
    env.look();
    let ql = env.visual.update(|_, cx| quick_look::current(cx)).expect("it is open");
    let maximized = |env: &Env| ql.read_with(&env.visual, QuickLook::is_maximized);
    let on_the_button = |env: &mut Env| {
        testing::element(&mut env.visual, "Maximize preview").and_then(|button| button.focused()) == Some(true)
    };
    for _ in 0..10 {
        if !on_the_button(&mut env) {
            env.press("tab");
        }
    }
    assert!(on_the_button(&mut env), "Tab comes to it");
    env.press("space");
    assert!(maximized(&env), "Space pressed the button");
    assert!(env.dialog_open(), "and did not close Quick Look");
    env.press("enter");
    assert!(!maximized(&env), "Enter pressed it again");
    assert!(env.dialog_open());
}

#[gpui_kit::test]
fn the_buttons_and_the_keys_go_through_the_list_and_the_header_says_where(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.look_in(&["a.txt", "b.txt", "c.txt", "d.txt"], "b.txt");
    let place = |name: &str, position: &str| (name.to_owned(), position.to_owned());
    assert_eq!(env.stands_at(), place("b.txt", "2 of 4"));
    env.click("quick-look-next");
    assert_eq!(env.stands_at(), place("c.txt", "3 of 4"));
    env.click("quick-look-previous");
    assert_eq!(env.stands_at(), place("b.txt", "2 of 4"));
    for (key, name, position) in [
        ("end", "d.txt", "4 of 4"),
        ("right", "d.txt", "4 of 4"),
        ("left", "c.txt", "3 of 4"),
        ("home", "a.txt", "1 of 4"),
        ("up", "a.txt", "1 of 4"),
        ("down", "b.txt", "2 of 4"),
    ] {
        env.press(key);
        assert_eq!(env.stands_at(), place(name, position), "{key}");
    }
    // Nothing is past the ends, and the buttons say so.
    let off = |env: &mut Env| ["Previous item", "Next item"].map(|name| env.element(name).disabled() == Some(true));
    assert_eq!(off(&mut env), [false, false]);
    env.press("home");
    env.settle();
    assert_eq!(off(&mut env), [true, false]);
    env.press("end");
    env.settle();
    assert_eq!(off(&mut env), [false, true]);
}

/// Several selected items are gone through by themselves, and they stay selected.
#[gpui_kit::test]
fn the_selected_items_are_gone_through_and_stay_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.look_in(&["a.txt", "b.txt", "c.txt", "d.txt", "e.txt"], "a.txt");
    env.press("escape");
    env.pick(&["a.txt", "c.txt", "e.txt"]);
    env.look();
    let place = |name: &str, position: &str| (name.to_owned(), position.to_owned());
    assert_eq!(env.stands_at(), place("a.txt", "1 of 3"));
    for (key, name, position) in [
        ("right", "c.txt", "2 of 3"),
        ("end", "e.txt", "3 of 3"),
        ("right", "e.txt", "3 of 3"),
        ("home", "a.txt", "1 of 3"),
        ("right", "c.txt", "2 of 3"),
    ] {
        env.press(key);
        assert_eq!(env.stands_at(), place(name, position), "{key}");
    }
    env.press("escape");
    assert_eq!(env.picked(), ["a.txt", "c.txt", "e.txt"]);
    // One deleted leaves the others selected, and what comes after it is shown.
    env.look();
    env.press("delete");
    assert_eq!(env.stands_at(), place("e.txt", "2 of 2"));
    assert_eq!(env.disk.bin_names(), ["c.txt"]);
    assert_eq!(env.picked(), ["a.txt", "e.txt"]);
    // Taken back, each is selected with the others again, also when only one of them was left.
    env.press("delete");
    assert_eq!(env.stands_at(), place("a.txt", "1 of 3"));
    env.press("ctrl-z");
    assert_eq!(env.stands_at(), place("e.txt", "2 of 2"));
    env.press("ctrl-z");
    assert_eq!(env.stands_at(), place("c.txt", "2 of 3"));
    assert_eq!(env.picked(), ["a.txt", "c.txt", "e.txt"]);
}

/// The place is the one in the list as it is now: what a filter leaves out isn't counted.
#[gpui_kit::test]
fn the_place_in_the_list_follows_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.look_in(&["a.txt", "ab.txt", "abc.txt", "z.txt"], "abc.txt");
    let filter = |env: &mut Env, text: &str| {
        env.explorer
            .update(&mut env.visual, |e, cx| e.set_filter(text, None, cx));
        env.settle();
    };
    assert_eq!(env.stands_at().1, "3 of 4");
    filter(&mut env, "ab");
    assert_eq!(env.stands_at(), ("abc.txt".to_owned(), "2 of 2".to_owned()));
    // Alone in the list it has nowhere to go, so there is nothing to say and no button.
    filter(&mut env, "abc");
    assert!(!env.has_id("quick-look-position") && !env.has_id("quick-look-next"));
    filter(&mut env, "");
    assert_eq!(env.stands_at().1, "3 of 4");
}

/// The next item is the way the text runs: on the left in Arabic, for the keys as for the buttons.
#[gpui_kit::test]
fn left_and_right_are_mirrored_in_arabic(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    testing::set_rtl(true);
    env.look_in(&["a.txt", "b.txt", "c.txt"], "b.txt");
    let (previous, next) = (env.bounds("quick-look-previous"), env.bounds("quick-look-next"));
    let name = env.bounds("quick-look-name");
    assert!(
        name.right() <= next.left() && next.right() <= previous.left(),
        "{name:?}, {next:?}, {previous:?}"
    );
    env.press("left");
    let left = env.stands_at().0;
    env.press("right");
    env.settle();
    env.press("right");
    let right = env.stands_at().0;
    testing::set_rtl(false);
    assert_eq!((left.as_str(), right.as_str()), ("c.txt", "a.txt"));
}

/// The buttons are the box's: one preview takes the place of another under them, and the keyboard stays on the button
/// until there is nothing further on.
#[gpui_kit::test]
fn the_keyboard_stays_on_a_step_button_from_item_to_item(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.look_in(&["a.txt", "b.txt", "c.txt", "d.txt"], "b.txt");
    let focused = |env: &mut Env, name: &str| env.element(name).focused() == Some(true);
    // Tab goes as the header reads: first these two, then the preview's own.
    env.press("tab");
    assert!(focused(&mut env, "Previous item"));
    env.press("tab");
    assert!(focused(&mut env, "Next item"));
    env.press("enter");
    assert_eq!(env.stands_at().0, "c.txt");
    assert!(focused(&mut env, "Next item"));
    env.press("space");
    assert_eq!(env.stands_at().0, "d.txt", "Space presses it, and closes nothing");
    env.press("left");
    assert_eq!(
        env.stands_at().0,
        "c.txt",
        "the box has the keyboard again, and its keys work"
    );
}

#[gpui_kit::test]
fn enter_opens_the_item_and_a_deleted_one_stays_looked_at(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let zip = env.path("pack.zip");
    env.disk.folder(&zip, vec![]);
    let home = at(&env).0;
    env.select("gone.txt");
    env.look();
    env.press("enter");
    assert!(env.dialog_open(), "it can't be opened where it is");
    env.press("escape");
    env.select("pack.zip");
    env.look();
    assert_eq!(at(&env).0, home);
    env.press("enter");
    env.visual.run_until_parked();
    assert_eq!(at(&env).0, zip);
    assert!(!env.dialog_open(), "it would be over what opened");
}

/// The keyboard stays on the box, whose name isn't read again: the name of the item it went on to is said instead.
#[gpui_kit::test]
fn the_item_stepped_to_is_said(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let live = |env: &mut Env, id: &'static str| testing::by_id(&mut env.visual, id).live();
    env.select("notes.txt");
    assert_eq!(live(&mut env, "preview-name"), None, "in the pane the list says it");
    env.look();
    assert_eq!(live(&mut env, "quick-look-name"), None, "the box says it as it opens");
    env.press("down");
    env.settle();
    assert_eq!(live(&mut env, "quick-look-name"), Some(Live::Polite));
    assert_eq!(
        live(&mut env, "quick-look-position"),
        None,
        "its place changes with every hit of a search"
    );
}

/// In a window this narrow the views go under the name, and the size is the menu's: no button is pushed out.
#[gpui_kit::test]
fn the_header_fits_a_narrow_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("readme.md");
    env.look();
    let (name, views) = (env.bounds("quick-look-name"), env.bounds("quick-look-views"));
    assert!(views.top() < name.bottom(), "one line where there is room");
    assert!(env.has_id("quick-look-maximize"));
    env.visual.simulate_resize(size(px(400.), px(500.)));
    env.visual.run_until_parked();
    let (name, views) = (env.bounds("quick-look-name"), env.bounds("quick-look-views"));
    assert!(views.top() >= name.bottom(), "and two where there is none");
    assert!(!env.has_id("quick-look-maximize"));
    let the_box = env.bounds("quick-look");
    for id in ["previous", "next", "position", "open", "more", "close", "name", "views"] {
        let part = testing::by_id(&mut env.visual, SharedString::from(format!("quick-look-{id}"))).bounds();
        assert!(
            part.left() >= the_box.left() && part.right() <= the_box.right() && part.size.width > px(20.),
            "{id}: {part:?} in {the_box:?}"
        );
    }
}

/// A double-click on the header shows the item larger: the pane's in Quick Look, and Quick Look's over the window.
#[gpui_kit::test]
fn a_double_click_on_the_header_shows_it_larger(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let double_click = |env: &mut Env, id: &'static str| {
        env.visual.update(|window, cx| window.double_click(id, cx));
        env.visual.run_until_parked();
    };
    env.select("notes.txt");
    let name = env.bounds("preview-name").center();
    testing::second_click_at(&mut env.visual, name);
    assert_eq!(env.looked_at(), None, "the header had one click");
    double_click(&mut env, "preview-name");
    assert_eq!(env.looked_at().as_deref(), Some("notes.txt"));
    env.settle();
    let ql = env.visual.update(|_, cx| quick_look::current(cx)).expect("open");
    let maximized = |env: &Env| ql.read_with(&env.visual, QuickLook::is_maximized);
    // Two quick presses of a button over the header are two steps, not a double-click on the header.
    double_click(&mut env, "quick-look-next");
    assert!(!maximized(&env));
    env.settle();
    double_click(&mut env, "quick-look-name");
    assert!(maximized(&env));
}

#[gpui_kit::test]
fn the_name_is_described_by_the_whole_path(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    for (name, path) in [
        ("notes.txt", env.path("notes.txt")),
        ("gone.txt", r"C:\Users\a\Documents\gone.txt".to_owned()),
    ] {
        env.select(name);
        let heading = testing::by_id(&mut env.visual, "preview-name");
        assert_eq!(heading.description(), Some(path.as_str()));
    }
}

/// What is selected in the preview is copied instead, for as long as something is.
#[gpui_kit::test]
fn ctrl_c_copies_the_file_shown_unless_something_in_it_is_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_files("texts", &[("a.txt", b"text"), ("b.txt", b"text")]);
    env.select("a.txt");
    env.look();
    env.press("right");
    env.settle();
    env.press("ctrl-c");
    env.settle();
    let copied = env.disk.clipboard().expect("a file is on the clipboard");
    assert_eq!(
        (copied.paths, copied.mode),
        (vec![PathBuf::from(env.path("b.txt"))], ClipboardMode::Copy)
    );

    env.press("left");
    env.settle();
    let text = env.looked_as::<TextProbe>();
    text.update_in(&mut env.visual, Previewer::select_all);
    env.press("ctrl-c");
    env.settle();
    assert_eq!(testing::clipboard_text(&mut env.visual).as_deref(), Some("text"));
    let files = env.disk.clipboard().expect("it is as it was");
    assert!(files.paths[0].ends_with("b.txt"), "no other file is copied");
}

/// Delete is the list's own, for the item shown alone. It goes on to the next item, from the last to the one before, and
/// there is nothing to look at after the only one.
#[gpui_kit::test]
fn delete_sends_the_item_to_the_recycle_bin_and_goes_on_to_the_next(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.look_in(&["a.txt", "b.txt", "c.txt"], "b.txt");
    env.press("delete");
    assert_eq!(env.stands_at(), ("c.txt".to_owned(), "2 of 2".to_owned()));
    assert_eq!(env.disk.bin_names(), ["b.txt"]);
    assert_eq!(env.after("delete").as_deref(), Some("a.txt"));
    assert_eq!(env.after("delete"), None);
    assert_eq!(env.disk.bin_names(), ["a.txt", "b.txt", "c.txt"]);
    let recycles =
        |op: &FileOp| matches!(op, FileOp::Delete { paths, how: Deleting::ToRecycleBin, .. } if paths.len() == 1);
    assert!(env.disk.ops().iter().all(recycles));
}

/// A key held goes on repeating when the next item is there, and one pressed twice may come before it: neither deletes an
/// item that nobody chose.
#[gpui_kit::test]
fn a_press_of_delete_is_for_the_item_on_screen_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let picture = bmp(4, 2, [1, 2, 3]);
    env.open_files(
        "pictures",
        &["a.bmp", "b.bmp", "c.bmp"].map(|name| (name, picture.as_slice())),
    );
    env.select("a.bmp");
    env.look();
    let (release, gate) = async_channel::bounded(1);
    *env.fake.media_gate.borrow_mut() = Some(gate);
    env.press("delete");
    assert_eq!(env.looked_at().as_deref(), Some("a.bmp"), "the next one isn't ready");
    env.press("delete");
    assert_eq!(env.disk.bin_names(), ["a.bmp"]);
    release.try_send(()).expect("the gate opens");
    env.settle();
    assert_eq!(env.looked_at().as_deref(), Some("b.bmp"));
    env.visual.update(|window, cx| window.key_down("delete", true, cx));
    env.settle();
    assert_eq!(env.looked_at().as_deref(), Some("b.bmp"), "the key is still held");
    // While Windows is at work a second press has nothing to add, and there is nothing to take back yet.
    let working = env.disk.hold_ops();
    for key in ["delete", "delete", "ctrl-z"] {
        env.press(key);
    }
    drop(working);
    env.settle();
    assert_eq!(env.looked_at().as_deref(), Some("c.bmp"));
    assert_eq!(env.disk.ops().len(), 2);
}

#[gpui_kit::test]
fn an_item_that_isnt_deleted_stays_in_quick_look(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.look_in(&["a.txt", "b.txt"], "a.txt");
    // The answer to Windows' question was no.
    env.disk.cancel_next();
    assert_eq!(env.after("delete").as_deref(), Some("a.txt"));
    env.disk.fail_next("The file is in use");
    assert_eq!(env.after("delete").as_deref(), Some("a.txt"));
    assert_eq!(env.disk.bin_names(), Vec::<String>::new());
    assert_eq!(env.after("delete").as_deref(), Some("b.txt"), "it can be tried again");
}

/// Whoever closes it right after Delete finds the next item selected in the list, as after Delete there.
#[gpui_kit::test]
fn a_deletion_goes_on_when_quick_look_is_closed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.look_in(&["a.txt", "b.txt"], "a.txt");
    let working = env.disk.hold_ops();
    assert_eq!(env.after("delete").as_deref(), Some("a.txt"));
    assert_eq!(env.after("escape"), None);
    drop(working);
    env.settle();
    assert_eq!(env.disk.bin_names(), ["a.txt"]);
    let selected = env.explorer.read_with(&env.visual, |e, _| quick_look::looked(e));
    assert_eq!(selected.expect("there is one").name, "b.txt");
}

/// The folder changes on disk with each deletion, so it is read again, maybe before the deletion is over.
#[gpui_kit::test]
fn quick_look_goes_on_when_the_folder_is_read_again_during_a_deletion(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.look_in(&["a.txt", "b.txt", "c.txt"], "a.txt");
    // The model would go on to the last one selected.
    env.pick(&["a.txt", "b.txt", "c.txt"]);
    let reading = env.disk.hold(&env.folder);
    env.press("delete");
    assert_eq!(env.disk.bin_names(), ["a.txt"]);
    let folder = env.folder.clone();
    env.explorer
        .update(&mut env.visual, |e, cx| e.reload_folder(&folder, cx));
    drop(reading);
    assert_eq!(env.stands_at(), ("b.txt".to_owned(), "1 of 2".to_owned()));
}

#[gpui_kit::test]
fn delete_goes_on_among_the_results_of_a_search(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_folder("texts", |dir| {
        ["a.txt", "b.md", "c.txt"].map(|name| file(dir, name, 10, 1)).to_vec()
    });
    env.explorer.update(&mut env.visual, |e, cx| {
        e.run_find("txt", &Wider::default(), cx).detach();
    });
    env.select("a.txt");
    env.look();
    assert_eq!(env.after("delete").as_deref(), Some("c.txt"));
}

/// Windows can take its time. Whoever goes on meanwhile stays where they went.
#[gpui_kit::test]
fn quick_look_isnt_taken_back_from_the_item_gone_on_to(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let while_at_work = |env: &mut Env, keys: &[&str]| {
        let working = env.disk.hold_ops();
        for key in keys {
            env.after(key);
        }
        drop(working);
        env.stands_at()
    };
    let place = |name: &str, position: &str| (name.to_owned(), position.to_owned());
    env.look_in(&["a.txt", "b.txt", "c.txt", "d.txt"], "a.txt");
    assert_eq!(
        while_at_work(&mut env, &["delete", "right", "right"]),
        place("c.txt", "2 of 3")
    );
    assert_eq!(while_at_work(&mut env, &["ctrl-z", "left"]), place("b.txt", "2 of 4"));
    // Among the results of a search too.
    env.press("escape");
    env.explorer.update(&mut env.visual, |e, cx| {
        e.run_find("txt", &Wider::default(), cx).detach();
    });
    env.select("a.txt");
    env.look();
    assert_eq!(
        while_at_work(&mut env, &["delete", "right", "right"]),
        place("c.txt", "2 of 3")
    );
}

/// It goes on by itself after its own Delete alone. When another program takes the item away, the box closes.
#[gpui_kit::test]
fn quick_look_closes_when_its_item_goes_by_itself(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.look_in(&["a.txt", "b.txt", "c.txt"], "a.txt");
    assert_eq!(env.after("delete").as_deref(), Some("b.txt"));
    assert_eq!(env.after("right").as_deref(), Some("c.txt"));
    env.leave(&["b.txt"]);
    assert_eq!(env.looked_at(), None);
}

/// Shift+Delete deletes for good in the list, and never here. On a button of the header the keys aren't the box's.
#[gpui_kit::test]
fn the_item_is_changed_by_the_boxs_own_keys_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.look_in(&["a.txt", "b.txt", "c.txt"], "a.txt");
    env.press("delete");
    for key in ["shift-delete", "ctrl-delete", "ctrl-shift-z", "tab", "delete", "ctrl-z"] {
        assert_eq!(env.after(key).as_deref(), Some("b.txt"), "{key}");
    }
    assert_eq!(env.disk.bin_names(), ["a.txt"]);
}

/// Ctrl+Z goes back through what was done in the box and no further: what was deleted before it opened may be long
/// forgotten.
#[gpui_kit::test]
fn ctrl_z_brings_back_what_was_deleted_in_quick_look_and_shows_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.look_in(&["a.txt", "b.txt", "c.txt", "d.txt"], "a.txt");
    assert_eq!(env.after("delete").as_deref(), Some("b.txt"));
    env.press("escape");
    env.look();
    assert_eq!(env.after("delete").as_deref(), Some("c.txt"));
    assert_eq!(env.after("delete").as_deref(), Some("d.txt"));
    let place = |name: &str, position: &str| (name.to_owned(), position.to_owned());
    env.press("ctrl-z");
    assert_eq!(env.stands_at(), place("c.txt", "1 of 2"));
    env.press("ctrl-z");
    assert_eq!(env.stands_at(), place("b.txt", "1 of 3"));
    env.press("ctrl-z");
    assert_eq!(env.stands_at(), place("b.txt", "1 of 3"));
    assert_eq!(env.disk.bin_names(), ["a.txt"]);
}

#[gpui_kit::test]
fn an_item_that_couldnt_be_brought_back_isnt_waited_for(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.look_in(&["a.txt", "b.txt"], "a.txt");
    env.after("delete");
    env.disk.fail_next("The file is in use");
    assert_eq!(env.after("ctrl-z").as_deref(), Some("b.txt"));
    env.leave(&["a.txt", "b.txt"]);
    assert_eq!(env.looked_at().as_deref(), Some("b.txt"), "that is another file");
}

/// There Delete in the list deletes for good, after a question. In Quick Look the key only ever moves things to where these
/// are already.
#[gpui_kit::test]
fn delete_in_quick_look_does_nothing_in_the_recycle_bin(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.look_in(&["a.txt", "b.txt"], "a.txt");
    env.press("delete");
    env.settle();
    env.press("escape");
    env.explorer.update(&mut env.visual, |e, cx| {
        e.navigate(Location::parse(RECYCLE_BIN), NavOptions::default(), cx);
    });
    env.settle();
    let deleted = env.explorer.read_with(&env.visual, |e, _| {
        e.active_tab()
            .and_then(|tab| tab.rows.get(0))
            .map(|row| row.path.clone())
    });
    env.explorer
        .update(&mut env.visual, |e, cx| e.select_only(deleted.as_deref(), cx));
    env.look();
    assert_eq!(env.after("delete").as_deref(), Some("a.txt"));
    assert_eq!(env.disk.ops().len(), 1);
    assert_eq!(env.disk.bin_names(), ["a.txt"]);
}
