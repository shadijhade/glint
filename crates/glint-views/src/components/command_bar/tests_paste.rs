//! Tests of what follows the clipboard: Paste's words, and the copied path's button.
//!
//! The words are plain functions, tested on their own. The window tests open the bar beside an Aware entity whose
//! clipboard is a fake the test holds.

use super::tests::{WIDE, settle_bar, widen};
use super::*;
use crate::explorer::NavOptions;
use crate::explorer::fake::{FakeDisk, file};
use crate::testing::{self, Board};
use glint_model::aware::ClipboardMode;
use glint_model::store::AppState;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
use gpui_kit::{TestAppContext, VisualTestContext};

fn files(count: usize, mode: ClipboardMode, from: Option<&str>, names: &[&str]) -> Clip {
    Clip::Files {
        count,
        mode,
        from: from.map(str::to_string),
        names: names.iter().map(ToString::to_string).collect(),
    }
}

/// Files copied with Ctrl+C.
fn copied(count: usize, from: Option<&str>, names: &[&str]) -> Clip {
    files(count, ClipboardMode::Copy, from, names)
}

/// Files cut with Ctrl+X.
fn cut(count: usize, from: Option<&str>, names: &[&str]) -> Clip {
    files(count, ClipboardMode::Cut, from, names)
}

#[test]
fn paste_says_how_many_files_it_would_paste_or_move() {
    let _guard = testing::lock();
    let said = |clip: &Clip| paste::paste_words(clip).map(|words| words.to_string());
    assert_eq!(said(&copied(3, None, &[])).as_deref(), Some("Paste 3 files"));
    assert_eq!(said(&copied(1, None, &[])).as_deref(), Some("Paste 1 file"));
    assert_eq!(said(&cut(3, None, &[])).as_deref(), Some("Move 3 files here"));
    assert_eq!(said(&cut(1, None, &[])).as_deref(), Some("Move 1 file here"));
    assert_eq!(said(&copied(1204, None, &[])).as_deref(), Some("Paste 1,204 files"));
}

#[test]
fn a_picture_says_paste_picture_and_text_or_nothing_has_no_paste_words() {
    let _guard = testing::lock();
    assert_eq!(paste::paste_words(&Clip::Picture).as_deref(), Some("Paste picture"));
    assert_eq!(paste::paste_words(&Clip::Promised).as_deref(), Some("Paste files"));
    assert!(paste::paste_words(&Clip::Text(None)).is_none());
    assert!(paste::paste_words(&Clip::Path("C:\\a".into())).is_none());
    assert!(paste::paste_words(&Clip::Empty).is_none());
}

#[test]
fn the_paste_tooltip_names_the_files_and_where_they_are_from() {
    let _guard = testing::lock();
    let tip = |clip: &Clip| paste::paste_tip(clip, "Ctrl+V").to_string();
    let from = Some("C:\\Users\\me\\Downloads");
    assert_eq!(
        tip(&copied(2, from, &["a.txt", "b.txt"])),
        "Paste (Ctrl+V): a.txt and b.txt, from Downloads"
    );
    // Five files name three, and say how many more.
    assert_eq!(
        tip(&copied(5, from, &["a", "b", "c", "d", "e"])),
        "Paste (Ctrl+V): a, b, c and 2 more, from Downloads"
    );
    // A cut says it moves.
    assert_eq!(
        tip(&cut(2, from, &["a.txt", "b.txt"])),
        "Move here (Ctrl+V): a.txt and b.txt, from Downloads"
    );
    // Without a folder, there is nothing to say about where from.
    assert_eq!(tip(&copied(1, None, &["a.txt"])), "Paste (Ctrl+V): a.txt");
    assert_eq!(tip(&cut(1, None, &["a.txt"])), "Move here (Ctrl+V): a.txt");
    // A drive's root is named whole.
    assert_eq!(
        tip(&copied(1, Some("C:\\"), &["a.txt"])),
        "Paste (Ctrl+V): a.txt, from C:\\"
    );
    assert_eq!(tip(&Clip::Empty), "Paste (Ctrl+V)");
    assert_eq!(tip(&Clip::Text(None)), "Paste text as a new file (Ctrl+V)");
    assert_eq!(tip(&Clip::Path("C:\\a".into())), "Paste text as a new file (Ctrl+V)");
    assert_eq!(tip(&Clip::Picture), "Paste picture as a new PNG file (Ctrl+V)");
}

const ZIP: &str = "C:\\Work\\pack.zip";
/// An archive that Glint can read and not write.
const RAR: &str = "C:\\Work\\old.rar";

/// The window's content: the bar in a box of a width the test sets.
struct Shell {
    bar: Entity<CommandBar>,
    width: Pixels,
}

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(self.width)
            .on_action(cx.listener(|_: &mut Shell, _: &actions::Paste, _, _| {}))
            .on_action(cx.listener(|_: &mut Shell, _: &actions::Delete, _, _| {}))
            .on_action(cx.listener(|_: &mut Shell, _: &actions::GoToCopied, _, cx| {
                explorer::explorer(cx).update(cx, |_, cx| Explorer::go_to_copied(cx).detach());
            }))
            .child(self.bar.clone())
    }
}

struct Rig {
    cx: VisualTestContext,
    shell: Entity<Shell>,
    bar: Entity<CommandBar>,
    board: Board,
}

fn disk() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\Work",
        vec![
            file("C:\\Work", "pack.zip", 5000, 0),
            file("C:\\Work", "a.txt", 120, 0),
            file("C:\\Work", "b.txt", 80, 0),
        ],
    );
    disk.folder("C:\\Other", vec![file("C:\\Other", "x.txt", 7, 0)]);
    disk.on_resolve("C:\\Other", "C:\\Other", true);
    for archive in [ZIP, RAR] {
        disk.archive_folder(archive, archive, vec![file(archive, "inner.txt", 4, 0)]);
    }
    disk
}

/// The bar and an Aware entity over a fake disk, opened in `C:\Work`, `width` pixels wide.
fn open(cx: &mut TestAppContext, width: f32) -> Rig {
    cx.update(testing::init);
    testing::set_rtl(false);
    let disk = disk();
    cx.update(|cx| explorer::init_with(cx, disk.source()));
    let explorer = cx.update(|cx| explorer::explorer(cx));
    let task = explorer.update(cx, |e, cx| {
        e.navigate_task(Location::from_path("C:\\Work"), NavOptions::default(), cx)
    });
    cx.foreground_executor().block_test(task);
    let board = Board::default();
    cx.update(|cx| {
        crate::persistence::init_with(cx, AppState::default());
        aware::init_with(cx, board.sources());
    });
    let (mut visual, shell) = testing::open_window(cx, move |window, cx| {
        let bar = cx.new(|cx| CommandBar::with_sources(window, cx, Sources::empty()));
        cx.new(|_| Shell { bar, width: px(width) })
    });
    let bar = shell.read_with(&visual, |shell, _| shell.bar.clone());
    widen(&visual);
    visual.update(|window, _| window.activate_window());
    let mut rig = Rig {
        cx: visual,
        shell,
        bar,
        board,
    };
    rig.settle();
    rig
}

impl Rig {
    /// Draws until the bar stops changing (it measures, folds and draws again).
    fn settle(&mut self) {
        settle_bar(&mut self.cx, &self.bar);
    }

    fn width(&mut self, width: f32) {
        self.shell.update(&mut self.cx, |shell, cx| {
            shell.width = px(width);
            cx.notify();
        });
        self.settle();
    }

    fn click(&mut self, id: &'static str) {
        testing::click(&mut self.cx, id);
        self.settle();
    }

    fn go(&mut self, path: &str) {
        let location = Location::parse(path);
        let explorer = self.cx.update(|_, cx| explorer::explorer(cx));
        explorer.update(&mut self.cx, move |e, cx| {
            e.navigate(location, NavOptions::default(), cx);
        });
        self.cx.run_until_parked();
        self.settle();
    }

    fn find(&mut self, label: &str) -> Option<(bool, Bounds<Pixels>)> {
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            window
                .try_find_by_label(label)
                .map(|e| (e.disabled().unwrap_or(false), e.bounds()))
        })
    }

    fn present(&mut self, label: &str) -> bool {
        self.find(label).is_some()
    }

    fn signature(&mut self) -> u64 {
        self.bar
            .update_in(&mut self.cx, |bar, window, cx| bar.signature(window, cx))
    }

    /// Puts `clip` on the fake clipboard and waits for the Aware entity to read it.
    fn put_on_clipboard(&mut self, clip: Clip) {
        self.board.put(clip);
        self.cx.executor().advance_clock(Duration::from_millis(800));
        self.cx.run_until_parked();
        self.settle();
    }
}

#[gpui_kit::test]
fn files_on_the_clipboard_give_paste_words_and_keep_its_name(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, WIDE);
    rig.go("C:\\Other");
    let clip = copied(3, Some("C:\\Work"), &["a.txt", "b.txt", "pack.zip"]);
    rig.put_on_clipboard(clip.clone());
    // The words are a fact about the clipboard...
    assert_eq!(paste::paste_words(&clip).as_deref(), Some("Paste 3 files"));
    assert_eq!(rig.bar.read_with(&rig.cx, |bar, _| bar.clip.clone()), clip);
    // ...and the button is still found by the name the end-to-end checks use, and can be pressed.
    let (disabled, _) = rig.find("Paste (Ctrl+V)").expect("Paste keeps its name");
    assert!(!disabled);
    // Without a selection the island holds Paste alone of the edits.
    assert!(!rig.present("Paste 3 files"), "the visible words are not its name");
}

#[gpui_kit::test]
fn in_an_archive_paste_says_what_it_would_add_only_where_it_can(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, WIDE);
    for (archive, adds) in [(ZIP, true), (RAR, false)] {
        rig.go(archive);
        rig.put_on_clipboard(Clip::Empty);
        let (_, plain) = rig.find("Paste (Ctrl+V)").expect("Paste");
        rig.put_on_clipboard(copied(3, None, &["a", "b", "c"]));
        let (disabled, bounds) = rig.find("Paste (Ctrl+V)").expect("Paste");
        assert_eq!(!disabled, adds, "{archive}");
        // The words make it wider.
        assert_eq!(bounds.size.width > plain.size.width, adds, "{archive}");
    }
}

#[gpui_kit::test]
fn paste_with_words_is_wider_than_without(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, WIDE);
    rig.go("C:\\Other");
    let (_, plain) = rig.find("Paste (Ctrl+V)").expect("Paste");
    rig.put_on_clipboard(copied(3, None, &["a", "b", "c"]));
    let (_, worded) = rig.find("Paste (Ctrl+V)").expect("Paste");
    assert!(worded.size.width > plain.size.width, "{worded:?} vs {plain:?}");
}

#[gpui_kit::test]
fn the_signature_changes_with_files_or_a_path_on_the_clipboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, WIDE);
    let none = rig.signature();
    rig.put_on_clipboard(copied(3, None, &["a", "b", "c"]));
    let with_clip = rig.signature();
    assert_ne!(none, with_clip);
    rig.put_on_clipboard(Clip::Empty);
    assert_eq!(rig.signature(), none);
    rig.put_on_clipboard(Clip::Path("C:\\Other".into()));
    assert_ne!(rig.signature(), none, "a button more");
}

const GO: &str = "Go to copied path";

#[gpui_kit::test]
fn a_copied_path_has_a_button_after_paste_while_it_leads_out_of_the_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, WIDE);
    assert!(!rig.present(GO), "nothing is copied");
    rig.put_on_clipboard(Clip::Path("C:\\Other".into()));
    let (_, go) = rig.find(GO).expect("the button");
    let (_, paste) = rig.find("Paste (Ctrl+V)").expect("Paste");
    assert!(go.left() >= paste.right(), "{go:?} after {paste:?}");
    let said = rig
        .cx
        .update(|window, _| window.find("go-to-copied").description().map(str::to_string));
    assert_eq!(said.as_deref(), Some("Go to copied path (Ctrl+Shift+L): C:\\Other"));
    rig.click("go-to-copied");
    let here = rig
        .cx
        .update(|_, cx| explorer::explorer(cx).read(cx).current_location().text().into_owned());
    assert_eq!(here, "C:\\Other");
    assert!(!rig.present(GO), "it goes once there");
    // The path of an item here was most likely copied here.
    rig.put_on_clipboard(Clip::Path("C:\\Other\\x.txt".into()));
    assert!(!rig.present(GO));
    rig.go("C:\\Work");
    assert!(rig.present(GO));
    rig.put_on_clipboard(Clip::Text(None));
    assert!(!rig.present(GO), "other text is no path");
}

/// The second press of a double click on the button lands on whatever the new folder put there, so it presses nothing.
#[gpui_kit::test]
fn a_double_click_on_the_copied_paths_button_presses_nothing_else(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, WIDE);
    rig.put_on_clipboard(Clip::Path("C:\\Other".into()));
    rig.click("go-to-copied");
    let (_, tools) = rig.find("Tools").expect("Tools");
    let opens = |rig: &mut Rig, click_count: usize| {
        testing::press_at(&mut rig.cx, tools.center(), click_count);
        rig.bar.read_with(&rig.cx, |bar, _| bar.menu_open())
    };
    assert!(!opens(&mut rig, 2), "the same double click");
    assert!(opens(&mut rig, 1), "a press of its own");
}

/// The button changes nothing in the folder on screen, so it is there where Paste is greyed out or missing. On This PC
/// it leads to a drive too, though the drives are on screen there.
#[gpui_kit::test]
fn the_copied_paths_button_is_in_every_place_but_the_recycle_bin(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, WIDE);
    rig.put_on_clipboard(Clip::Path("D:\\".into()));
    rig.go(RAR);
    assert!(rig.find("Paste (Ctrl+V)").is_some_and(|(disabled, _)| disabled));
    assert!(rig.find(GO).is_some_and(|(disabled, _)| !disabled));
    rig.go(glint_model::paths::THIS_PC);
    assert!(!rig.present("Paste (Ctrl+V)") && rig.present(GO));
    rig.go(glint_model::paths::RECYCLE_BIN);
    assert!(rig.present("Restore") && !rig.present(GO));
}

/// It has its words wherever it is: on the button, then in the menu of the "…".
#[gpui_kit::test]
fn the_copied_paths_button_folds_into_the_menu_with_its_words(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, WIDE);
    rig.put_on_clipboard(Clip::Path("C:\\Other".into()));
    let mut seen = Vec::new();
    for width in (200..=3200u16).rev().step_by(100) {
        rig.width(f32::from(width));
        let fold = rig.bar.read_with(&rig.cx, |bar, _| bar.fold());
        assert_eq!(rig.present(GO), fold < Fold::More, "at {width}, {fold:?}");
        if fold < Fold::More || seen.contains(&fold) {
            continue;
        }
        seen.push(fold);
        rig.click("edits");
        let rows = rig.bar.read_with(&rig.cx, |bar, cx| {
            let nodes = bar.menu_view().expect("the menu is open").read(cx).nodes();
            nodes
                .iter()
                .filter_map(|node| match node {
                    Node::Item(row) => Some(row.label.to_string()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        });
        let every: &[&str] = if fold < Fold::Edits { &[GO] } else { &["Paste", GO] };
        assert_eq!(rows, every, "at {fold:?}");
        rig.cx.update(|window, cx| window.press("escape", cx));
        // A press on the button right after its menu closed is the one that closed it.
        rig.cx.executor().advance_clock(SAME_PRESS * 2);
    }
    assert!(seen.contains(&Fold::More) && seen.contains(&Fold::Edits), "{seen:?}");
}
