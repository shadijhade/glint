//! The Marks block over a made-up backend, by itself, in the pane and in Quick Look.

use super::*;
use crate::components::preview::handover::HOLD;
use crate::components::preview::picture::PictureView;
use crate::components::preview::quick_look;
use crate::components::preview::tests::{Env as PaneEnv, setup as pane_setup};
use crate::explorer::FakeUndoRunner;
use crate::explorer::tags::{Backend, Fut};
use crate::t;
use crate::testing::{self, marks as marked};
use glint_model::i18n::{Language, speaking};
use glint_model::marks::{COMMENT_CAP, NotMarked, Outcome, default_labels};
use gpui_kit::accesskit::Live;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// A marks backend over a map (by path in lower case): it logs what it is asked and applies each change.
#[derive(Default)]
struct Recorder {
    marks: Mutex<HashMap<String, Marks>>,
    reads: Mutex<Vec<Vec<String>>>,
    sets: Mutex<Vec<(Vec<String>, Change)>>,
    /// Answers wait until the other end of it is let go of.
    gate: Mutex<Option<async_channel::Receiver<()>>>,
    /// Reads fail, until a test says otherwise.
    unreadable: AtomicBool,
    /// Nothing can be changed, until a test says otherwise.
    read_only: AtomicBool,
    in_use: Mutex<Vec<(String, u64)>>,
}

impl Recorder {
    fn with(items: &[(&str, Marks)]) -> Arc<Self> {
        let fake = Recorder::default();
        for (path, marks) in items {
            fake.put(path, marks.clone());
        }
        Arc::new(fake)
    }

    fn put(&self, path: &str, marks: Marks) {
        if let Ok(mut map) = self.marks.lock() {
            map.insert(path.to_lowercase(), marks);
        }
    }

    /// Nothing is answered before what this gives is dropped.
    fn hold(&self) -> async_channel::Sender<()> {
        let (held, gate) = async_channel::bounded(1);
        if let Ok(mut slot) = self.gate.lock() {
            *slot = Some(gate);
        }
        held
    }

    fn sets(&self) -> Vec<(Vec<String>, Change)> {
        self.sets.lock().map(|s| s.clone()).unwrap_or_default()
    }

    fn reads(&self) -> usize {
        self.reads
            .lock()
            .map(|r| r.iter().map(Vec::len).sum())
            .unwrap_or_default()
    }
}

impl Backend for Recorder {
    fn read(&self, _: Vec<String>) -> Fut<Vec<Vec<String>>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn set(&self, _: Vec<String>, _: Vec<String>, _: Vec<String>) -> Fut<Vec<(String, NotMarked)>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn read_marks(&self, paths: Vec<String>) -> Fut<Vec<Marks>> {
        if let Ok(mut reads) = self.reads.lock() {
            reads.push(paths.clone());
        }
        let unreadable = self.unreadable.load(Ordering::Relaxed);
        let known = self.marks.lock().map(|m| m.clone()).unwrap_or_default();
        let gate = self.gate.lock().map(|gate| gate.clone()).unwrap_or_default();
        Box::pin(async move {
            if let Some(gate) = gate {
                // Nothing is ever sent: it ends with the other side.
                gate.recv().await.ok();
            }
            if unreadable {
                return Err(core_bridge::panicked("the drive went away"));
            }
            Ok(paths
                .iter()
                .map(|p| known.get(&p.to_lowercase()).cloned().unwrap_or_default())
                .collect())
        })
    }

    fn set_marks(&self, paths: Vec<String>, change: Change) -> Fut<Vec<Outcome>> {
        if let Ok(mut sets) = self.sets.lock() {
            sets.push((paths.clone(), change.clone()));
        }
        let mut out = Vec::new();
        if let Ok(mut map) = self.marks.lock() {
            for path in &paths {
                let before = map.get(&path.to_lowercase()).cloned().unwrap_or_default();
                let too_long = matches!(&change, Change::Comment(Some(text)) if text.len() > COMMENT_CAP);
                let after = if self.read_only.load(Ordering::Relaxed) {
                    Err(NotMarked::Streams {
                        kind: std::io::ErrorKind::PermissionDenied,
                        message: "Access is denied".to_string(),
                    })
                } else if too_long {
                    Err(NotMarked::LongComment)
                } else {
                    let after = change.apply(&before);
                    map.insert(path.to_lowercase(), after.clone());
                    Ok((after, Home::Stream))
                };
                out.push(Outcome {
                    path: path.clone(),
                    before,
                    after,
                });
            }
        }
        let gate = self.gate.lock().map(|gate| gate.clone()).unwrap_or_default();
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.recv().await.ok();
            }
            Ok(out)
        })
    }

    fn tags_in_use(&self) -> Fut<Vec<(String, u64)>> {
        let in_use = self.in_use.lock().map(|tags| tags.clone()).unwrap_or_default();
        let gate = self.gate.lock().map(|gate| gate.clone()).unwrap_or_default();
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.recv().await.ok();
            }
            Ok(in_use)
        })
    }
}

const A: &str = "C:\\x\\a.conf";
const B: &str = "C:\\x\\b.conf";
const C: &str = "C:\\x\\c.conf";

struct Env {
    visual: VisualTestContext,
    block: Entity<MarksBlock>,
    rec: Arc<Recorder>,
}

impl Env {
    fn has(&mut self, label: &str) -> bool {
        testing::has(&mut self.visual, label)
    }

    fn element(&mut self, label: &str) -> test::ElementSnapshot {
        testing::element(&mut self.visual, label).unwrap_or_else(|| panic!("nothing on screen is called {label:?}"))
    }

    fn click(&mut self, id: impl Into<ElementId>) {
        testing::click(&mut self.visual, id);
    }

    fn press(&mut self, key: &str) {
        testing::press(&mut self.visual, key);
    }

    fn comment_box(&self) -> Entity<crate::kit::TextareaState> {
        self.block.read_with(&self.visual, |b, _| b.comment.input().clone())
    }

    fn tag_box(&self) -> Entity<InputState> {
        self.block
            .read_with(&self.visual, |b, cx| b.add_tag.read(cx).input().clone())
    }

    /// Focuses the comment box and types `text` after what is there.
    fn type_comment(&mut self, text: &str) {
        let comment = self.comment_box();
        self.visual.update(|window, cx| {
            comment.update(cx, |input, cx| input.focus(window, cx));
            window.render_frame(cx);
            window.press("ctrl-end", cx);
            window.input(text, cx);
        });
        self.visual.run_until_parked();
    }

    fn type_tag(&mut self, text: &str) {
        self.enter_tag_box();
        self.visual.update(|window, cx| window.input(text, cx));
        self.visual.run_until_parked();
    }

    fn enter_tag_box(&mut self) {
        let tag_box = self.tag_box();
        self.visual.update(|window, cx| {
            tag_box.update(cx, |input, cx| input.focus(window, cx));
            window.render_frame(cx);
        });
        self.visual.run_until_parked();
    }

    /// The focus leaves the boxes for the block (a click elsewhere in the pane).
    fn leave(&mut self) {
        let focus = self.block.read_with(&self.visual, |b, _| b.focus.clone());
        self.visual.update(|window, cx| {
            window.focus(&focus, cx);
            window.render_frame(cx);
        });
        self.visual.run_until_parked();
    }

    fn comment(&mut self) -> String {
        let comment = self.comment_box();
        comment.read_with(&self.visual, |c, _| c.value().to_string())
    }

    fn set_comment(&mut self, text: &str) {
        let comment = self.comment_box();
        let text = text.to_string();
        self.visual.update(|window, cx| {
            comment.update(cx, |input, cx| {
                input.focus(window, cx);
                input.set_value(text, window, cx);
            });
            window.render_frame(cx);
        });
        self.visual.run_until_parked();
    }

    fn tag_text(&mut self) -> String {
        let tag_box = self.tag_box();
        tag_box.read_with(&self.visual, |c, _| c.value().to_string())
    }

    /// Someone else changed the marks of `path`.
    fn say_changed(&mut self, path: &str) {
        let paths = vec![path.to_string()];
        self.visual.update(|_, cx| {
            tags::hub(cx).update(cx, |_, cx| cx.emit(TagsChanged { paths }));
        });
    }

    /// Lets the app settle until `done`: what goes through the backend comes back from core's threads.
    fn until(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        testing::until(self, what, |env| env.visual.run_until_parked(), |env| done(env));
    }

    /// The names of the suggestions on screen, from the top.
    fn suggested(&mut self) -> Vec<String> {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            let rows = window.find_all_by_role(Role::ListBoxOption);
            rows.iter().filter_map(|row| row.label().map(str::to_string)).collect()
        })
    }

    /// How tall the block is.
    fn height(&mut self) -> Pixels {
        self.element("Marks").bounds().size.height
    }

    /// Where the part of the block with this id is drawn.
    fn part(&mut self, id: &'static str) -> Bounds<Pixels> {
        testing::by_id(&mut self.visual, id).bounds()
    }

    fn dots_out(&mut self) -> bool {
        self.visual.update(|_, cx| state::settings(cx).strip.labels_open)
    }

    /// Brings the label dots out, as a press on the label does, unless they are.
    fn show_dots(&mut self) {
        if !self.dots_out() {
            self.click("t-marks-label-chip");
        }
    }

    fn comment_has_keyboard(&mut self) -> bool {
        let block = self.block.clone();
        self.visual
            .update(|window, cx| block.read(cx).comment.has_keyboard(window, cx))
    }

    fn tag_box_has_keyboard(&mut self) -> bool {
        let block = self.block.clone();
        self.visual
            .update(|window, cx| block.read(cx).add_tag.read(cx).has_keyboard(window, cx))
    }

    fn known(&mut self) -> bool {
        self.block
            .read_with(&self.visual, |b, _| matches!(b.known, Known::Shared(_)))
    }

    fn facts(&mut self) -> (Option<String>, Vec<String>, bool) {
        self.block.read_with(&self.visual, |b, _| {
            let facts = b.known.facts().expect("there is something to draw");
            (facts.label.clone(), facts.tags.clone(), facts.mixed)
        })
    }

    /// Waits for the backend to have been asked [n] changes, and for what follows (the read again).
    fn sets_reach(&mut self, n: usize) {
        testing::settle(&mut self.visual, "the changes asked for", |_| {
            self.rec.sets().len() >= n
        });
        self.visual.run_until_parked();
    }
}

/// A block about `paths` in a window of its own, over a backend that knows `items` and keeps the marks in `home`.
fn opened(cx: &mut TestAppContext, paths: &[&str], rec: &Arc<Recorder>, home: Option<Home>) -> Env {
    cx.update(testing::init);
    let backend: Arc<dyn Backend> = rec.clone();
    cx.update(|cx| {
        tags::init_with(cx, backend);
        init_home(cx, Rc::new(move |_| Box::pin(async move { home })));
    });
    let paths: Vec<String> = paths.iter().map(ToString::to_string).collect();
    let (visual, block) = testing::open_window(cx, move |window, cx| {
        cx.new(|cx| MarksBlock::new(paths, "t", window, cx))
    });
    let mut env = Env {
        visual,
        block,
        rec: rec.clone(),
    };
    // Focus events (and so blur) only reach an active window.
    env.visual.update(|window, _| window.activate_window());
    env
}

/// A block about `paths` that has read their marks, where those of `items` are.
fn block(cx: &mut TestAppContext, paths: &[&str], items: &[(&str, Marks)]) -> Env {
    let mut env = opened(cx, paths, &Recorder::with(items), None);
    env.until("the block knows the marks", Env::known);
    env
}

/// [`block`], whose marks are read once what comes with it is dropped.
fn waiting_block(cx: &mut TestAppContext, paths: &[&str], items: &[(&str, Marks)]) -> (Env, async_channel::Sender<()>) {
    let rec = Recorder::with(items);
    let held = rec.hold();
    (opened(cx, paths, &rec, None), held)
}

#[gpui_kit::test]
fn a_marked_item_shows_its_label_its_chips_and_its_comment(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(
        cx,
        &[A],
        &[(A, marked(Some("Red"), &["bond", "netplan"], Some("LACP, mode 4")))],
    );
    let (label, tags, mixed) = env.facts();
    assert_eq!(label.as_deref(), Some("Red"), "the Red dot is on");
    assert_eq!(tags, ["bond", "netplan"]);
    assert!(!mixed);
    assert!(env.has("Label: Red"), "the label is a chip, named by it");
    assert!(!env.has("Red") && !env.has("Green"), "its dots are folded away");
    assert!(env.has("Remove tag bond") && env.has("Remove tag netplan"), "two chips");
    assert_eq!(env.comment(), "LACP, mode 4");
    assert_eq!(env.element("Comment: LACP, mode 4").role(), Some(Role::Button));
    assert!(
        !env.has("Comment") && !env.has("Add a comment"),
        "the comment is on a line, its box folded away"
    );
    // What can be added is a glyph beside what is there.
    let add = env.element("Add a tag");
    assert_eq!(add.role(), Some(Role::Button));
    assert!(
        add.bounds().size.width <= add.bounds().size.height + px(1.),
        "{:?}",
        add.bounds()
    );
}

#[gpui_kit::test]
fn an_item_with_no_marks_shows_one_row_of_three_buttons_that_say_what_they_are_for(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[]);
    let (label, tags, _) = env.facts();
    assert_eq!((label, tags.len()), (None, 0));
    for name in ["No label", "Add a tag", "Add a comment"] {
        let button = env.element(name);
        assert_eq!(button.role(), Some(Role::Button), "{name}");
        // A glyph and a word, while there is nothing else to see.
        let drawn = button.bounds().size;
        assert!(drawn.width > drawn.height + px(10.), "{name}: {drawn:?}");
    }
    assert!(!env.has("Red") && !env.has("Comment"), "neither the dots nor a box");
    assert!(!env.has("Remove tag bond"));
    assert_eq!(env.comment(), "");
    assert_eq!(env.tag_text(), "");
    assert!(!env.has("Kept beside the file") && !env.has("Kept on this PC"));
    assert_eq!(env.height(), env.part("t-marks-label-chip").size.height, "one row");
}

#[gpui_kit::test]
fn the_block_is_as_tall_before_its_marks_are_known_as_for_an_item_with_a_label_and_a_tag(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let items = [(A, marked(Some("Red"), &["bond"], None))];
    let (mut env, held) = waiting_block(cx, &[A], &items);
    assert!(env.rec.reads() > 0, "it asked");
    assert!(!env.known());
    assert!(env.has("No label"), "no label is shown as its own yet");
    assert!(!env.has("Tag: bond") && !env.has("Reading the marks…"));
    let before = env.height();
    drop(held);
    env.until("the marks", Env::known);
    assert!(env.has("Tag: bond") && env.has("Label: Red"));
    assert_eq!(env.height(), before);
    // The hint has its place from when the tag box takes the keyboard: the first letter typed moves nothing.
    env.enter_tag_box();
    assert!(!env.has("Enter adds the tag"));
    assert_eq!(env.height(), before);
    let (field, comment) = (env.element("Add a tag").bounds(), env.part("t-marks-add-comment"));
    env.type_tag("x");
    assert!(env.has("Enter adds the tag"));
    assert_eq!(env.height(), before);
    assert_eq!(
        (env.element("Add a tag").bounds(), env.part("t-marks-add-comment")),
        (field, comment)
    );
}

#[gpui_kit::test]
fn marks_that_take_long_to_read_are_said_to(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, held) = waiting_block(cx, &[A], &[(A, marked(None, &["bond"], None))]);
    assert!(!env.block.read_with(&env.visual, |b, _| b.is_ready()));
    env.visual.executor().advance_clock(SLOW);
    env.until("the block says that it is slow", |env| env.has("Reading the marks…"));
    let said = env.element("Reading the marks…");
    assert_eq!((said.role(), said.live()), (Some(Role::Status), Some(Live::Polite)));
    assert!(
        env.block.read_with(&env.visual, |b, _| b.is_ready()),
        "nothing waits for it any longer"
    );
    drop(held);
    env.until("the marks", Env::known);
    assert!(env.has("Tag: bond") && !env.has("Reading the marks…"));
}

#[gpui_kit::test]
fn marks_that_could_not_be_read_are_said_to_and_are_read_again_when_asked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[(A, marked(None, &["bond"], Some("LACP")))]);
    env.rec.unreadable.store(true, Ordering::Relaxed);
    env.say_changed(A);
    env.until("the block says that it failed", |env| {
        env.has("Couldn't read the marks")
    });
    let said = env.element("Couldn't read the marks");
    assert_eq!((said.role(), said.live()), (Some(Role::Alert), Some(Live::Polite)));
    assert!(!env.has("Tag: bond"), "what it knew may not be so any longer");
    // Pressed with the keyboard: that stays in the block when the button goes.
    env.rec.unreadable.store(false, Ordering::Relaxed);
    let focus = env.block.read_with(&env.visual, |b, _| b.focus.clone());
    env.visual.update(|window, cx| window.focus(&focus, cx));
    let on_button = (0..20).any(|_| {
        env.press("tab");
        env.element("Try again").focused() == Some(true)
    });
    assert!(on_button, "Tab gets to the button");
    env.press("enter");
    env.until("the marks read again", Env::known);
    assert!(env.has("Tag: bond") && !env.has("Try again"));
    assert!(env.visual.update(|window, _| focus.is_focused(window)));
}

#[gpui_kit::test]
fn a_label_and_a_tag_can_be_added_before_the_marks_are_known_and_a_comment_cannot_be_typed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, _held) = waiting_block(cx, &[A], &[(A, marked(None, &[], Some("LACP")))]);
    env.type_comment("over it");
    assert_eq!(
        env.comment(),
        "",
        "the comment it has isn't known, so it can't be replaced unseen"
    );
    env.leave();
    assert_eq!(env.rec.sets(), []);
    env.show_dots();
    env.click(("t-marks-label", 3usize));
    env.type_tag("work");
    env.press("enter");
    env.sets_reach(2);
    let tag = Change::Tags {
        add: vec!["work".into()],
        remove: vec![],
    };
    let asked: Vec<Change> = env.rec.sets().into_iter().map(|(_, change)| change).collect();
    assert_eq!(asked, [Change::Label(Some("Green".into())), tag]);
}

#[gpui_kit::test]
fn pressing_green_asks_for_green_and_pressing_the_label_that_is_on_takes_it_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[(A, marked(Some("Red"), &[], None))]);
    env.show_dots();
    assert_eq!(
        (env.element("Red").checked(), env.element("Green").checked()),
        (Some(true), Some(false)),
        "the dot of its label is on"
    );
    env.click(("t-marks-label", 3usize));
    env.sets_reach(1);
    assert_eq!(
        env.rec.sets(),
        [(vec![A.to_string()], Change::Label(Some("Green".into())))]
    );
    let mut env = block(cx, &[A], &[(A, marked(Some("Red"), &[], None))]);
    env.show_dots();
    env.click(("t-marks-label", 0usize));
    env.sets_reach(1);
    assert_eq!(env.rec.sets(), [(vec![A.to_string()], Change::Label(None))]);
}

#[gpui_kit::test]
fn typing_a_tag_and_enter_adds_it_and_empties_the_box(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[]);
    env.type_tag("work");
    assert_eq!(env.tag_text(), "work");
    env.press("enter");
    env.sets_reach(1);
    let add = Change::Tags {
        add: vec!["work".into()],
        remove: vec![],
    };
    assert_eq!(env.rec.sets(), [(vec![A.to_string()], add)]);
    assert_eq!(env.tag_text(), "");
}

#[gpui_kit::test]
fn a_comma_of_any_keyboard_adds_the_tag_typed_before_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for typed in ["lab,", "lab，", "lab、", "lab،"] {
        let mut env = block(cx, &[A], &[]);
        env.type_tag(typed);
        env.sets_reach(1);
        let add = Change::Tags {
            add: vec!["lab".into()],
            remove: vec![],
        };
        assert_eq!(env.rec.sets(), [(vec![A.to_string()], add)], "{typed}");
        assert_eq!(env.tag_text(), "");
    }
}

/// A block on an item that has the tag "bone", on a PC that uses some more.
fn with_tags_in_use(cx: &mut TestAppContext) -> Env {
    let env = block(cx, &[A], &[(A, marked(None, &["bone"], None))]);
    let in_use = [
        ("bone", 9),
        ("bond", 3),
        ("turbo", 20),
        ("book", 1),
        ("netplan", 5),
        ("Blue", 7),
    ];
    if let Ok(mut tags) = env.rec.in_use.lock() {
        *tags = in_use.map(|(tag, count)| (tag.to_string(), count)).to_vec();
    }
    env
}

#[gpui_kit::test]
fn typing_a_tag_suggests_those_in_use_and_enter_adds_what_is_typed_or_the_one_picked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = with_tags_in_use(cx);
    env.type_tag("bo");
    env.until("the suggestions", |env| !env.suggested().is_empty());
    assert_eq!(env.suggested(), ["bond", "book", "turbo"], "not the tag it has");
    let list = env.element("Suggested tags");
    assert_eq!(list.role(), Some(Role::ListBox));
    // Nothing picked: Enter adds what is typed, and the list is there for the next one.
    env.press("enter");
    env.sets_reach(1);
    assert_eq!(env.suggested(), ["turbo", "netplan", "bond", "book"]);
    env.type_tag("bo");
    env.press("down");
    env.press("down");
    let picked = env.element("book");
    assert_eq!((picked.selected(), picked.live()), (Some(true), Some(Live::Polite)));
    assert_eq!(env.element("bond").selected(), Some(false));
    env.press("up");
    env.press("enter");
    env.sets_reach(2);
    let added: Vec<Change> = env.rec.sets().into_iter().map(|(_, change)| change).collect();
    let tag = |tag: &str| Change::Tags {
        add: vec![tag.to_string()],
        remove: vec![],
    };
    assert_eq!(added, [tag("bo"), tag("bond")]);
    assert_eq!(env.tag_text(), "");
}

#[gpui_kit::test]
fn a_picked_suggestion_stays_picked_when_more_come_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = with_tags_in_use(cx);
    env.visual.update(|_, cx| {
        let lately = ["bond", "turbo"].map(String::from);
        tags::hub(cx).update(cx, |tags, _| tags.remember(&lately));
    });
    let held = env.rec.hold();
    env.type_tag("bo");
    assert_eq!(
        env.suggested(),
        ["bond", "turbo"],
        "those used lately, until the others are known"
    );
    env.press("down");
    env.press("down");
    drop(held);
    env.until("all the tags in use", |env| {
        env.suggested() == ["bond", "book", "turbo"]
    });
    env.press("enter");
    env.sets_reach(1);
    let add = Change::Tags {
        add: vec!["turbo".into()],
        remove: vec![],
    };
    assert_eq!(env.rec.sets(), [(vec![A.to_string()], add)]);
}

/// A block `wide` at the bottom of a window, with room beside it.
struct Corner {
    block: Entity<MarksBlock>,
    wide: Pixels,
}

impl Render for Corner {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let block = div().w(self.wide).child(self.block.clone());
        col().size_full().child(div().flex_1()).child(row_start().child(block))
    }
}

/// The bounds of the tag box and of its list in a [`Corner`], for a tag that eight in use go with.
fn suggested_in_a_corner(cx: &mut TestAppContext, wide: Pixels, rtl: bool) -> (Env, Bounds<Pixels>, Bounds<Pixels>) {
    cx.update(testing::init);
    testing::set_rtl(rtl);
    let rec = Recorder::with(&[]);
    if let Ok(mut tags) = rec.in_use.lock() {
        tags.extend((0..8).map(|n| (format!("tag {n}"), n)));
    }
    let backend: Arc<dyn Backend> = rec.clone();
    cx.update(|cx| tags::init_with(cx, backend));
    let (visual, view) = testing::open_window(cx, |window, cx| {
        let block = cx.new(|cx| MarksBlock::new(vec![A.to_string()], "t", window, cx));
        cx.new(|_| Corner { block, wide })
    });
    let block = view.read_with(&visual, |view, _| view.block.clone());
    let mut env = Env { visual, block, rec };
    env.visual.update(|window, _| window.activate_window());
    env.type_tag("tag");
    env.until("the suggestions", |env| env.suggested().len() == 8);
    let field = env.element("Add a tag").bounds();
    let list = env.element("Suggested tags").bounds();
    testing::set_rtl(false);
    (env, field, list)
}

#[gpui_kit::test]
fn a_list_wider_than_its_box_starts_where_the_box_does(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let (_, field, list) = suggested_in_a_corner(cx, px(140.), rtl);
        assert!(list.size.width > field.size.width + px(30.), "{list:?} {field:?}");
        let apart = if rtl {
            list.right() - field.right()
        } else {
            list.left() - field.left()
        };
        // What is measured of the box is the text in it, inside its border.
        assert!(apart.abs() < px(10.), "{list:?} {field:?}");
    }
}

#[gpui_kit::test]
fn what_the_block_says_is_translated(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[]);
    env.rec.unreadable.store(true, Ordering::Relaxed);
    env.say_changed(A);
    env.until("the block says that it failed", |env| {
        env.has("Couldn't read the marks")
    });
    let said = speaking(Language::Pseudo, || {
        env.visual.update(|window, _| window.refresh());
        env.has(&t!("Couldn't read the marks")) && env.has(&t!("Try again")) && !env.has("Couldn't read the marks")
    });
    assert!(said);
}

#[gpui_kit::test]
fn the_tag_box_says_that_its_list_is_open_and_a_click_on_a_tag_in_it_adds_that(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = with_tags_in_use(cx);
    assert_eq!(env.element("Add a tag").role(), Some(Role::Button), "folded away");
    env.type_tag("nothing like it");
    env.until("no suggestion", |env| env.suggested().is_empty());
    let field = env.element("Add a tag");
    assert_eq!(
        (field.role(), field.expanded()),
        (Some(Role::EditableComboBox), Some(false))
    );
    env.press("escape");
    env.type_tag("net");
    env.until("the suggestion", |env| env.suggested() == ["netplan"]);
    assert_eq!(env.element("Add a tag").expanded(), Some(true));
    let (field, list) = (
        env.element("Add a tag").bounds(),
        env.element("Suggested tags").bounds(),
    );
    let apart = list.top() - field.bottom();
    assert!(apart > px(0.) && apart < px(10.), "{list:?} {field:?}");
    assert!(!super::super::cover::is_covered(), "it is over no preview there");
    env.click(("t-marks-suggestion", 0usize));
    env.sets_reach(1);
    let add = Change::Tags {
        add: vec!["netplan".into()],
        remove: vec![],
    };
    assert_eq!(env.rec.sets(), [(vec![A.to_string()], add)]);
    // The box still has the keyboard, for the next tag, and the list has the others.
    assert_eq!(env.suggested(), ["turbo", "bond", "book"]);
    env.visual.update(|window, cx| window.input("x", cx));
    assert_eq!(env.tag_text(), "x");
}

/// [#49](https://github.com/shadijhade/glint/issues/49)
#[gpui_kit::test]
fn the_tag_box_offers_the_tags_used_lately_then_the_others_for_as_long_as_it_has_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = with_tags_in_use(cx);
    env.visual.update(|_, cx| {
        let lately = ["netplan", "Red", "bone", "vlan"].map(String::from);
        tags::hub(cx).update(cx, |tags, _| tags.remember(&lately));
    });
    let offered = ["netplan", "vlan", "turbo", "bond", "book"];
    env.enter_tag_box();
    env.until("the tags in use", |env| env.suggested().len() > 2);
    assert_eq!(env.suggested(), offered, "neither a label's name nor the tag it has");
    // None is picked, so Enter adds nothing, and the list stays.
    env.press("enter");
    assert_eq!(
        (env.rec.sets(), env.suggested()),
        (Vec::new(), offered.map(String::from).to_vec())
    );
    env.press("down");
    assert_eq!(env.element("netplan").selected(), Some(true));
    // What was typed and taken back again gives the same ones.
    env.type_tag("v");
    assert_eq!(env.suggested(), ["vlan"]);
    env.press("backspace");
    assert_eq!(env.suggested(), offered);
    env.leave();
    assert_eq!(env.suggested(), Vec::<String>::new());
    // Escape empties the box, and closes the list with it.
    env.type_tag("vl");
    env.press("escape");
    assert_eq!((env.tag_text(), env.suggested()), (String::new(), Vec::new()));
}

#[gpui_kit::test]
fn the_list_is_above_a_box_at_the_windows_bottom_and_covers_windows_previewers_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, field, list) = suggested_in_a_corner(cx, px(300.), false);
    let apart = env.part("t-marks-row").top() - list.bottom();
    assert!(apart > px(0.) && apart < px(10.), "{list:?} {field:?}");
    assert!(super::super::cover::is_covered());
    env.press("escape");
    assert!(!super::super::cover::is_covered());
}

/// The chips of the tags that are added take more and more room, and the row grows up from the window's bottom.
#[gpui_kit::test]
fn the_tags_that_are_added_stay_in_sight_under_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, _, before) = suggested_in_a_corner(cx, px(300.), false);
    env.press("escape");
    for (sets, tag) in ["one of two words", "another of two", "a third one"]
        .into_iter()
        .enumerate()
    {
        env.type_tag(tag);
        env.press("enter");
        env.sets_reach(sets + 1);
        let chip = format!("Tag: {tag}");
        env.until("the tag's chip", |env| env.has(&chip));
        env.visual.run_until_parked();
        let row = env.part("t-marks-row");
        let list = env.element("Suggested tags").bounds();
        let apart = row.top() - list.bottom();
        assert!(apart > px(0.) && apart < px(10.), "{list:?} {row:?}");
        let field = env.element("Add a tag").bounds();
        assert!((list.left() - field.left()).abs() < px(10.), "{list:?} {field:?}");
    }
    assert!(env.element("Suggested tags").bounds().bottom() < before.bottom() - px(20.));
    assert!(super::super::cover::is_covered());
}

/// No notice comes up for it, which a screen reader would say.
#[gpui_kit::test]
fn the_block_has_a_screen_reader_say_what_was_changed_of_its_one_item(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[]);
    let words = "Changed the tags of 1 item";
    // The same words are news again: each time another element comes with them.
    for (nth, tag) in ["bond", "turbo"].into_iter().enumerate() {
        env.type_tag(tag);
        env.press("enter");
        env.until("the answer", |env| {
            let news = env.block.read_with(&env.visual, |block, _| block.news.clone());
            news.is_some_and(|(changes, _)| changes == nth + 1)
        });
        let said = testing::by_id(&mut env.visual, ("t-marks-news", nth + 1));
        assert_eq!(
            (said.label(), said.role(), said.live()),
            (Some(words), Some(Role::Status), Some(Live::Polite))
        );
    }
    env.give(&[B]);
    assert!(!env.has(words));
    // Of several items it shows only what they share: a notice says it.
    env.give(&[A, B]);
    env.type_tag("book");
    env.press("enter");
    env.until("the tag's chip", |env| env.has("Tag: book"));
    assert!(!env.has(words) && !env.has("Changed the tags of 2 items"));
}

#[gpui_kit::test]
fn a_chips_remove_button_asks_for_that_tags_removal(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[(A, marked(None, &["bond", "netplan"], None))]);
    env.click(("t-marks-remove", 1usize));
    env.sets_reach(1);
    let remove = Change::Tags {
        add: vec![],
        remove: vec!["netplan".into()],
    };
    assert_eq!(env.rec.sets(), [(vec![A.to_string()], remove)]);
}

#[gpui_kit::test]
fn an_edited_comment_is_saved_once_when_the_focus_leaves(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[(A, marked(None, &[], Some("LACP")))]);
    env.type_comment(" mode 4");
    assert_eq!(env.comment(), "LACP mode 4");
    assert!(env.rec.sets().is_empty(), "nothing is saved while typing");
    env.leave();
    env.sets_reach(1);
    assert_eq!(
        env.rec.sets(),
        [(vec![A.to_string()], Change::Comment(Some("LACP mode 4".into())))]
    );
    env.type_comment("");
    env.leave();
    assert_eq!(env.rec.sets().len(), 1, "leaving again saves nothing more");
}

#[gpui_kit::test]
fn a_saved_comment_is_said_to_be_for_a_moment(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[]);
    env.type_comment("LACP");
    assert!(env.has("Ctrl+Enter saves"));
    env.press("ctrl-enter");
    env.until("the comment is said to be saved", |env| env.has("Saved"));
    let said = env.element("Saved");
    assert_eq!((said.role(), said.live()), (Some(Role::Status), Some(Live::Polite)));
    env.visual.executor().advance_clock(SAVED_FOR);
    env.visual.run_until_parked();
    assert!(!env.has("Saved") && !env.has("Ctrl+Enter saves"));
}

#[gpui_kit::test]
fn a_comment_that_could_not_be_saved_stays_in_the_box_and_is_sent_again_when_asked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[(A, marked(None, &[], Some("old")))]);
    env.rec.read_only.store(true, Ordering::Relaxed);
    env.set_comment("new");
    env.leave();
    let refused = t!("Not saved. Ctrl+Enter tries again.");
    env.until("the refusal", |env| env.has(&refused));
    assert_eq!(env.element(&refused).role(), Some(Role::Alert));
    // The marks are read again after every change, also one that came to nothing.
    env.until("the marks read again", |env| env.rec.reads() == 2);
    env.visual.run_until_parked();
    assert_eq!(env.comment(), "new");
    env.type_comment("");
    env.leave();
    assert_eq!(env.rec.sets().len(), 1, "leaving the box doesn't try again");
    env.rec.read_only.store(false, Ordering::Relaxed);
    env.type_comment("");
    env.press("ctrl-enter");
    env.until("the comment is said to be saved", |env| env.has("Saved"));
    assert_eq!(env.rec.sets().len(), 2);
    assert_eq!(env.comment(), "new");
}

#[gpui_kit::test]
fn ctrl_enter_saves_the_comment_and_leaving_afterwards_does_not_save_it_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[(A, marked(None, &[], Some("LACP")))]);
    env.type_comment("!");
    env.press("ctrl-enter");
    env.sets_reach(1);
    env.leave();
    assert_eq!(
        env.rec.sets(),
        [(vec![A.to_string()], Change::Comment(Some("LACP!".into())))]
    );
    assert_eq!(env.comment(), "LACP!", "no line break came in with the keys");
}

/// Saving takes the blanks off a comment's end, and the box keeps them: the caret is on the next line of it.
#[gpui_kit::test]
fn a_comment_saved_while_it_is_typed_stays_as_typed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[]);
    env.type_comment("first\n");
    env.press("ctrl-enter");
    env.until("the marks read again", |env| env.rec.reads() == 2);
    env.visual.run_until_parked();
    env.visual.update(|window, cx| window.input("second", cx));
    assert_eq!(env.comment(), "first\nsecond");
    env.set_comment("first \n");
    env.leave();
    assert_eq!(env.rec.sets().len(), 1, "it is the comment the file has");
}

#[gpui_kit::test]
fn the_comment_of_the_items_before_is_not_shown_for_items_whose_own_cannot_be_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[(A, marked(None, &["bond"], Some("LACP")))]);
    env.rec.unreadable.store(true, Ordering::Relaxed);
    env.give(&[B]);
    env.rest("the failure", |env| env.has("Couldn't read the marks"));
    assert_eq!(env.comment(), "");
    assert!(!env.has("Tag: bond"));
}

#[gpui_kit::test]
fn escape_puts_back_the_old_comment_asks_nothing_and_leaves_the_keyboard_on_its_line(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[(A, marked(None, &[], Some("LACP")))]);
    env.type_comment(" oops");
    // The window would take an Escape that nothing used for its own, and go to the taskbar.
    assert!(
        !glint_kit::testing::passes_on(&mut env.visual, "escape"),
        "the key is the box's"
    );
    assert_eq!(env.comment(), "LACP");
    assert!(!env.has("Comment"), "the box is folded away");
    assert_eq!(
        env.element("Comment: LACP").focused(),
        Some(true),
        "the keyboard is on the line"
    );
    // Which brings the box out again.
    env.press("enter");
    assert!(env.has("Comment") && env.comment_has_keyboard());
    env.leave();
    assert_eq!(env.rec.sets(), Vec::new());
}

#[gpui_kit::test]
fn an_unchanged_comment_that_is_left_saves_nothing_and_an_emptied_one_clears(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[(A, marked(None, &[], Some("LACP")))]);
    env.type_comment("");
    env.leave();
    assert!(env.rec.sets().is_empty(), "unchanged: nothing");
    env.set_comment("");
    env.leave();
    env.sets_reach(1);
    assert_eq!(env.rec.sets(), [(vec![A.to_string()], Change::Comment(None))]);
}

#[gpui_kit::test]
fn a_comment_over_64_kb_is_not_sent_and_the_box_says_so_and_keeps_the_text(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[]);
    let long = "x".repeat(COMMENT_CAP + 1);
    env.set_comment(&long);
    env.leave();
    assert_eq!(env.rec.sets(), Vec::new());
    assert!(env.has("A comment can be 64 KB at most"));
    // Also when the marks are read again, as after a press on a label.
    env.say_changed(A);
    env.until("the marks read again", |env| env.rec.reads() == 2);
    env.visual.run_until_parked();
    assert_eq!(env.comment().len(), long.len(), "the text is kept");
}

#[gpui_kit::test]
fn three_items_show_what_they_share_and_a_typed_comment_is_set_on_all_three(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(
        cx,
        &[A, B, C],
        &[
            (A, marked(Some("Red"), &["bond", "netplan"], Some("one"))),
            (B, marked(Some("Red"), &["bond", "dns"], Some("two"))),
            (C, marked(Some("Red"), &["bond"], None)),
        ],
    );
    let (label, tags, mixed) = env.facts();
    assert_eq!(label.as_deref(), Some("Red"), "the shared label is on");
    assert_eq!(tags, ["bond"], "only the tags all three have are chips");
    assert!(mixed, "different comments");
    assert_eq!(env.comment(), "");
    assert!(env.has("Comment: Several comments"), "the line says so");
    env.click("t-marks-comment-line");
    assert_eq!(env.element("Comment").placeholder(), Some("Several comments"));
    // Untouched, left: nothing is saved.
    env.type_comment("");
    env.leave();
    assert_eq!(env.rec.sets(), Vec::new());
    env.type_comment("same");
    env.leave();
    env.sets_reach(1);
    let all: Vec<String> = [A, B, C].iter().map(ToString::to_string).collect();
    assert_eq!(env.rec.sets(), [(all, Change::Comment(Some("same".into())))]);
}

#[gpui_kit::test]
fn three_items_with_different_labels_have_no_dot_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(
        cx,
        &[A, B],
        &[
            (A, marked(Some("Red"), &[], None)),
            (B, marked(Some("Blue"), &[], None)),
        ],
    );
    assert_eq!(env.facts().0, None);
}

impl Env {
    /// Gives the block other items, as a selection that changes does.
    fn give(&mut self, paths: &[&str]) {
        let paths: Vec<String> = paths.iter().map(ToString::to_string).collect();
        self.visual.update(|window, cx| {
            self.block.update(cx, |block, cx| block.set_paths(&paths, window, cx));
            window.render_frame(cx);
        });
    }

    /// The selection rests, and the block comes to `done`: its marks may come from core's threads.
    fn rest(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        testing::until(
            self,
            what,
            |env| {
                env.visual.executor().advance_clock(REST);
                env.visual.run_until_parked();
            },
            |env| done(env),
        );
    }
}

#[gpui_kit::test]
fn a_selection_that_grows_reads_only_the_marks_it_lacks_once_it_rests(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let of = |tags: &[&str]| marked(Some("Red"), tags, None);
    let items = [(A, of(&["bond", "dns"])), (B, of(&["vlan"])), (C, of(&["bond"]))];
    let mut env = block(cx, &[A], &items);
    let calls = |env: &Env| env.rec.reads.lock().map(|reads| reads.clone()).unwrap_or_default();
    assert_eq!(calls(&env), [[A]]);
    // The first change after a rest is every click: it waits for nothing.
    env.give(&[A, C]);
    env.visual.run_until_parked();
    assert_eq!(calls(&env), [[A], [C]], "only the one whose marks aren't known");
    env.rest("the tag both have", |env| env.facts().1 == ["bond"]);
    // One that follows another closely waits for the selection to rest.
    env.give(&[A]);
    env.visual.run_until_parked();
    env.give(&[A, B]);
    env.visual.run_until_parked();
    assert_eq!(calls(&env).len(), 2, "nothing is read while it changes");
    assert_eq!(env.facts().1, ["bond", "dns"], "what is drawn stays until then");
    env.rest("the third one's marks are read", |env| calls(env).len() == 3);
    assert_eq!(calls(&env), [[A], [C], [B]]);
    // Back to one it knows: nothing to read.
    env.give(&[A]);
    env.rest("its own tags", |env| env.facts().1 == ["bond", "dns"]);
    assert_eq!(calls(&env).len(), 3);
    // A change goes to the items it has now.
    env.give(&[A, B]);
    env.show_dots();
    env.click(("t-marks-label", 3usize));
    env.sets_reach(1);
    let both = vec![A.to_string(), B.to_string()];
    assert_eq!(env.rec.sets(), [(both, Change::Label(Some("Green".into())))]);
}

#[gpui_kit::test]
fn a_comment_being_typed_is_saved_on_its_own_items_when_the_selection_changes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A, B], &[(C, marked(None, &[], Some("kept")))]);
    env.type_comment("typed");
    env.type_tag("half");
    env.give(&[C]);
    env.sets_reach(1);
    let typed = [(
        vec![A.to_string(), B.to_string()],
        Change::Comment(Some("typed".into())),
    )];
    assert_eq!(env.rec.sets(), typed);
    env.rest("the next item's comment", |env| env.comment() == "kept");
    assert_eq!(env.tag_text(), "");
    env.leave();
    assert_eq!(env.rec.sets(), typed, "and nothing of it on the next ones");
}

/// A comment too long to be saved belongs to the items it was typed for, and the next ones' isn't it. It is gone then,
/// which the notification of its refusal says.
#[gpui_kit::test]
fn a_comment_too_long_to_save_is_refused_rather_than_carried_to_the_next_items(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[]);
    env.set_comment(&"x".repeat(COMMENT_CAP + 1));
    env.give(&[B]);
    assert!(!env.has("A comment can be 64 KB at most"));
    env.rest("the next item's comment, which it has none of", |env| {
        env.comment().is_empty()
    });
    env.until("the refusal", |env| testing::notices(&mut env.visual) == 1);
    env.leave();
    let asked: Vec<Vec<String>> = env.rec.sets().into_iter().map(|(paths, _)| paths).collect();
    assert_eq!(asked, [[A]], "and nothing on the next one");
}

/// A label renamed in Settings is the items' by its new name at once.
#[gpui_kit::test]
fn a_label_renamed_in_settings_stays_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[(A, marked(Some("Red"), &[], None))]);
    env.visual.update(|_, cx| {
        state::update(cx, |settings| {
            let red = settings.labels.iter_mut().find(|label| label.name == "Red");
            let red = red.expect("there is a Red label");
            red.was.push(std::mem::replace(&mut red.name, "Urgent".into()));
        });
    });
    env.visual.run_until_parked();
    assert_eq!(env.facts().0.as_deref(), Some("Urgent"));
    assert!(env.has("Label: Urgent") && !env.has("Label: Red"));
    env.show_dots();
    assert!(env.has("Urgent") && !env.has("Red"), "and its dot");
}

/// Without labels in Settings there is none to choose. A file that has one from before still says so.
#[gpui_kit::test]
fn with_no_labels_in_settings_only_an_items_own_is_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A, B], &[(A, marked(Some("Red"), &[], None))]);
    env.visual
        .update(|_, cx| state::update(cx, |settings| settings.labels.clear()));
    env.give(&[B]);
    env.rest("the item without a label", |env| env.has("Add a tag"));
    assert!(!env.has("No label") && env.has("Add a comment"));
    env.give(&[A]);
    env.rest("the item with one", |env| env.has("Label: Red"));
}

#[gpui_kit::test]
fn where_the_marks_are_kept_is_said_only_for_beside_and_this_pc(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let said = |cx: &mut TestAppContext, home: Home, marks: Marks| -> (bool, bool) {
        // Where marks are kept is asked only of a marked item.
        let known = (!marks.is_empty()).then_some(home);
        let mut env = opened(cx, &[A], &Recorder::with(&[(A, marks)]), Some(home));
        env.until("the block knows where the marks are kept", |env| {
            env.known() && env.block.read_with(&env.visual, |b, _| b.home == known)
        });
        (env.has("Kept beside the file"), env.has("Kept on this PC"))
    };
    let tagged = marked(None, &["bond"], None);
    assert_eq!(said(cx, Home::Beside, tagged.clone()), (true, false));
    assert_eq!(said(cx, Home::Ledger, tagged.clone()), (false, true));
    assert_eq!(said(cx, Home::Stream, tagged), (false, false));
    assert_eq!(
        said(cx, Home::Beside, Marks::default()),
        (false, false),
        "no marks, nothing said"
    );
}

#[gpui_kit::test]
fn a_mark_changed_elsewhere_shows_once_read_again_without_touching_a_box_being_typed_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[(A, marked(None, &["bond"], Some("LACP")))]);
    env.type_comment(" typed");
    env.rec
        .put(A, marked(Some("Blue"), &["bond", "vlan"], Some("elsewhere")));
    env.say_changed(A);
    testing::until(
        &mut env,
        "the tags read again",
        |env| env.visual.run_until_parked(),
        |env| env.facts().1.len() == 2,
    );
    let (label, tags, _) = env.facts();
    assert_eq!(label.as_deref(), Some("Blue"));
    assert_eq!(tags, ["bond", "vlan"]);
    assert!(env.has("Remove tag vlan"));
    assert_eq!(env.comment(), "LACP typed", "what is being typed is left alone");
}

#[gpui_kit::test]
fn an_arabic_name_tag_and_comment_mirror_with_everything_named_and_nothing_overlapping(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(
        cx,
        &[A],
        &[(A, marked(Some("Red"), &["شبكة", "bond"], Some("ملاحظة عن الربط")))],
    );
    // After the window: opening one starts from the English interface.
    testing::set_rtl(true);
    env.show_dots();
    assert!(env.has("Remove tag شبكة"));
    assert_eq!(env.comment(), "ملاحظة عن الربط");
    let (unnamed, pressable) = env.visual.update(|window, cx| {
        window.render_frame(cx);
        let elements = window.elements();
        let named = |e: &test::ElementSnapshot| e.label().is_some_and(|l| !l.trim().is_empty());
        let pressable: Vec<_> = elements
            .iter()
            .filter(|e| {
                e.role()
                    .is_some_and(|r| [Role::Button, Role::EditableComboBox, Role::MultilineTextInput].contains(&r))
            })
            .collect();
        (pressable.iter().filter(|e| !named(e)).count(), pressable.len())
    });
    assert_eq!(unnamed, 0, "every pressable thing has a name");
    // The label, its seven dots, the two remove buttons, the tag button and the comment's line.
    assert!(pressable >= 12, "all of them were seen: {pressable}");
    // Right to left: the row starts at the right edge, and each thing is to the left of the one before it.
    let row = [
        env.part("t-marks-label-chip"),
        env.part("t-marks-labels"),
        testing::by_id(&mut env.visual, ("t-marks-chip", 0usize)).bounds(),
        testing::by_id(&mut env.visual, ("t-marks-chip", 1usize)).bounds(),
        env.part("t-marks-add-tag"),
    ];
    let block = env.element("Marks").bounds();
    assert!(row[0].right() >= block.right() - px(2.), "{row:?} in {block:?}");
    for pair in row.windows(2) {
        assert!(pair[1].right() <= pair[0].left() + px(0.5), "{row:?}");
    }
    // The comment is on a line of its own under them, its glyph at the right.
    let line = env.part("t-marks-comment-line");
    assert!(line.top() >= row[0].bottom() - px(0.5), "{line:?} {row:?}");
    let words = env.part("t-marks-comment-said");
    assert!(
        words.right() < line.right() - px(12.),
        "the glyph is before the words: {words:?} in {line:?}"
    );
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_label_brings_out_its_dots_which_stay_out_for_the_next_items_until_it_is_pressed_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A, B], &[(A, marked(Some("Red"), &[], None))]);
    env.give(&[A]);
    env.rest("its label", |env| env.has("Label: Red"));
    let chip = env.element("Label: Red");
    assert_eq!((chip.role(), chip.expanded()), (Some(Role::Button), Some(false)));
    assert!(!env.has("Label") && !env.dots_out());
    env.click("t-marks-label-chip");
    assert_eq!(env.element("Label: Red").expanded(), Some(true));
    assert_eq!(env.element("Label").role(), Some(Role::Group), "the dots, as a group");
    assert!(env.dots_out(), "kept with the settings");
    // The next item has them out from the start.
    env.give(&[B]);
    env.rest("the next item, which has no label", |env| env.has("No label"));
    assert_eq!(env.element("No label").expanded(), Some(true));
    assert_eq!(env.element("Red").checked(), Some(false));
    env.click("t-marks-label-chip");
    assert!(!env.has("Label") && !env.dots_out(), "folded away again");
    assert_eq!(env.element("No label").expanded(), Some(false));
    assert_eq!(env.rec.sets(), [], "which changes no mark");
}

/// A label's chip is as wide as its name, and the dots come after it. While they are out it keeps one width, or the
/// dot under the pointer would be another one after every press.
#[gpui_kit::test]
fn a_press_on_a_dot_moves_no_dot_from_under_the_pointer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[(A, marked(None, &["bond"], None))]);
    let folded = env.part("t-marks-label-chip");
    env.show_dots();
    let dots = |env: &mut Env| -> Vec<Bounds<Pixels>> {
        let dot = |i: usize| testing::by_id(&mut env.visual, ("t-marks-label", i)).bounds();
        (0..7).map(dot).collect()
    };
    let (out, before) = (env.part("t-marks-label-chip"), dots(&mut env));
    assert_eq!(
        out.origin, folded.origin,
        "the button itself stays under the pointer that pressed it"
    );
    assert!(out.right() <= before[0].left(), "{out:?} {before:?}");
    for (press, name, sets) in [(3usize, "Label: Green", 1), (5, "Label: Purple", 2), (5, "No label", 3)] {
        env.click(("t-marks-label", press));
        env.sets_reach(sets);
        env.until("the label is as pressed", |env| env.has(name));
        assert_eq!(dots(&mut env), before, "{name}");
        assert_eq!(env.part("t-marks-label-chip"), out, "{name}");
    }
    // Folded, a label's chip is as wide as its name.
    env.click(("t-marks-label", 0usize));
    env.sets_reach(4);
    env.until("the label is as pressed", |env| env.has("Label: Red"));
    env.click("t-marks-label-chip");
    let red = env.part("t-marks-label-chip");
    assert!(red.size.width < out.size.width, "{red:?} {out:?}");
}

#[gpui_kit::test]
fn the_tag_button_brings_out_the_box_which_folds_away_when_it_is_left_empty(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[]);
    env.click("t-marks-add-tag");
    assert_eq!(env.element("Add a tag").role(), Some(Role::EditableComboBox));
    assert!(env.tag_box_has_keyboard());
    // Enter adds the tag, and the box stays for the next one.
    env.type_tag("work");
    env.press("enter");
    env.sets_reach(1);
    env.until("the tag as a chip", |env| env.has("Remove tag work"));
    assert!(env.tag_box_has_keyboard());
    assert_eq!(env.element("Add a tag").role(), Some(Role::EditableComboBox));
    // Left with half a tag in it, it stays out with that.
    env.type_tag("ha");
    env.leave();
    assert_eq!(env.element("Add a tag").role(), Some(Role::EditableComboBox));
    assert_eq!(env.tag_text(), "ha");
    // Escape empties it and folds it away, with the keyboard on the button that brings it out again.
    env.enter_tag_box();
    assert!(
        !glint_kit::testing::passes_on(&mut env.visual, "escape"),
        "the key is the box's"
    );
    let button = env.element("Add a tag");
    assert_eq!((button.role(), button.focused()), (Some(Role::Button), Some(true)));
    assert_eq!(env.tag_text(), "");
    env.press("enter");
    assert!(env.tag_box_has_keyboard(), "Enter on the button");
    // Left empty, it folds away.
    env.leave();
    assert_eq!(env.element("Add a tag").role(), Some(Role::Button));
    assert_eq!(env.rec.sets().len(), 1, "only the tag that Enter added");
}

#[gpui_kit::test]
fn the_comment_button_brings_out_its_box_which_folds_to_a_line_when_it_is_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[]);
    assert!(!env.has("Comment"));
    let one_row = env.height();
    env.click("t-marks-add-comment");
    assert_eq!(env.element("Comment").role(), Some(Role::MultilineTextInput));
    assert!(env.comment_has_keyboard());
    assert!(!env.has("Add a comment"), "the box is there in the button's stead");
    env.type_comment("LACP,\nmode 4");
    env.leave();
    env.sets_reach(1);
    assert_eq!(
        env.rec.sets(),
        [(vec![A.to_string()], Change::Comment(Some("LACP,\nmode 4".into())))]
    );
    assert!(
        !env.has("Comment") && !env.has("Add a comment"),
        "left, the box folds to a line"
    );
    let line = env.part("t-marks-comment-line");
    assert_eq!(line.size.height, one_row, "{line:?}");
    assert_eq!(env.height(), one_row * 2. + px(2.), "a row and a line");
    // That it was saved is said at the line's end, for a moment.
    env.until("the comment is said to be saved", |env| env.has("Saved"));
    let saved = env.element("Saved").bounds();
    assert!(line.contains(&saved.center()), "{saved:?} in {line:?}");
    env.visual.executor().advance_clock(SAVED_FOR);
    env.visual.run_until_parked();
    assert!(!env.has("Saved"));
    // A press on the line brings the box out again, with all of the comment.
    env.click("t-marks-comment-line");
    assert!(env.comment_has_keyboard());
    assert_eq!(env.comment(), "LACP,\nmode 4");
}

#[gpui_kit::test]
fn the_comments_box_stays_out_while_what_is_in_it_could_not_be_saved(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = block(cx, &[A], &[(A, marked(None, &[], Some("old")))]);
    env.rec.read_only.store(true, Ordering::Relaxed);
    env.set_comment("new");
    env.leave();
    let refused = t!("Not saved. Ctrl+Enter tries again.");
    env.until("the refusal", |env| env.has(&refused));
    assert!(
        env.has("Comment") && !env.comment_has_keyboard(),
        "left, and still there"
    );
    // The refusal is under the box, not beside the buttons.
    let (said, row) = (env.element(&refused).bounds(), env.part("t-marks-row"));
    assert!(said.top() >= row.bottom(), "{said:?} {row:?}");
}

/// A block in a column `wide`, as in a pane dragged narrow.
fn narrow_block(cx: &mut TestAppContext, wide: Pixels, items: &[(&str, Marks)], rtl: bool) -> Env {
    cx.update(testing::init);
    let rec = Recorder::with(items);
    let backend: Arc<dyn Backend> = rec.clone();
    cx.update(|cx| tags::init_with(cx, backend));
    let (visual, view) = testing::open_window(cx, |window, cx| {
        let block = cx.new(|cx| MarksBlock::new(vec![A.to_string()], "t", window, cx));
        cx.new(|_| Corner { block, wide })
    });
    let block = view.read_with(&visual, |view, _| view.block.clone());
    let mut env = Env { visual, block, rec };
    env.visual.update(|window, _| window.activate_window());
    testing::set_rtl(rtl);
    env.until("the block knows the marks", Env::known);
    env
}

#[gpui_kit::test]
fn in_a_narrow_pane_long_marks_are_cut_and_nothing_is_drawn_outside_the_block(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let long = "a tag with a name far longer than any pane is wide, as an import can bring";
    let comment = "a comment that says a good deal more than one line of a narrow pane can hold";
    for rtl in [false, true] {
        let items = [(A, marked(Some("Red"), &[long, "bond"], Some(comment)))];
        let mut env = narrow_block(cx, px(200.), &items, rtl);
        env.show_dots();
        env.enter_tag_box();
        let outside = env.visual.update(|window, cx| {
            window.render_frame(cx);
            let block = window.find_by_label("Marks").bounds();
            let out = |b: &Bounds<Pixels>| b.left() < block.left() - px(0.5) || b.right() > block.right() + px(0.5);
            let drawn = window.elements().into_iter().filter(|e| e.role().is_some());
            let drawn = drawn.filter(|e| e.path().iter().any(|id| *id == ElementId::from("t-marks-block")));
            drawn
                .filter(|e| out(&e.bounds()))
                .map(|e| format!("{:?} {:?} {:?}", e.role(), e.label(), e.bounds()))
                .collect::<Vec<_>>()
        });
        testing::set_rtl(false);
        assert_eq!(outside, Vec::<String>::new(), "rtl {rtl}");
        assert_eq!(env.element("Marks").bounds().size.width, px(200.));
        // Its chips are still told apart, and still come off.
        assert!(env.has(&format!("Tag: {long}")) && env.has(&format!("Remove tag {long}")));
    }
}

/// Selects a file of the pane's folder and lets the pane settle on it.
fn select(env: &mut PaneEnv, name: &str) {
    env.select(name);
}

/// Types "keep me" in the comment box of notes.txt's block in the pane, the keyboard left in the box (no
/// Ctrl+Enter, no click elsewhere), then lets `then` change the selection: what the marks were set to, once
/// anything was.
fn typed_then(cx: &mut TestAppContext, then: impl FnOnce(&mut PaneEnv)) -> (String, Vec<(Vec<String>, Change)>) {
    let mut env = pane_setup(cx);
    let rec = Recorder::with(&[]);
    let backend: Arc<dyn Backend> = rec.clone();
    env.visual.update(|window, cx| {
        window.activate_window();
        tags::init_with(cx, backend);
    });
    select(&mut env, "notes.txt");
    let notes = env.path("notes.txt");
    {
        let view = env.entry_view().expect("one file is shown");
        let block = view
            .read_with(&env.visual, |v, _| v.marks().cloned())
            .expect("the block is there");
        testing::settle(&mut env.visual, "the block's marks", |visual| {
            block.read_with(visual, |b, _| b.is_ready())
        });
        let comment = block.read_with(&env.visual, |b, _| b.comment.input().clone());
        env.visual.update(|window, cx| {
            comment.update(cx, |input, cx| input.focus(window, cx));
            window.render_frame(cx);
            window.input("keep me", cx);
        });
        env.visual.run_until_parked();
        assert!(rec.sets().is_empty(), "nothing is saved while the box has the keyboard");
    }
    // Only the pane holds the block now, as in the app.
    then(&mut env);
    env.until("the comment typed saved", |_| !rec.sets().is_empty());
    (notes, rec.sets())
}

fn kept(notes: String) -> Vec<(Vec<String>, Change)> {
    vec![(vec![notes], Change::Comment(Some("keep me".to_owned())))]
}

#[gpui_kit::test]
fn a_comment_typed_is_saved_when_the_selection_is_cleared_before_the_box_lets_go(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (notes, sets) = typed_then(cx, |env| {
        env.explorer.update(&mut env.visual, |e, cx| e.select_only(None, cx));
    });
    assert_eq!(sets, kept(notes));
}

#[gpui_kit::test]
fn a_comment_typed_is_saved_when_another_file_is_selected_before_the_box_lets_go(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (notes, sets) = typed_then(cx, |env| select(env, "readme.md"));
    assert_eq!(sets, kept(notes));
}

#[gpui_kit::test]
fn a_comment_typed_is_saved_when_two_files_are_selected_before_the_box_lets_go(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (notes, sets) = typed_then(cx, |env| {
        let paths = [env.path("notes.txt"), env.path("readme.md")];
        env.explorer.update(&mut env.visual, |e, cx| {
            e.set_selection(paths.iter().map(String::as_str), None, None, cx);
        });
    });
    assert_eq!(sets, kept(notes));
}

#[gpui_kit::test]
fn in_quick_look_what_is_typed_in_the_comment_is_no_key_of_the_box_or_the_picture(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = pane_setup(cx);
    let rec = Recorder::with(&[]);
    let backend: Arc<dyn Backend> = rec;
    env.visual.update(|window, cx| {
        window.activate_window();
        tags::init_with(cx, backend);
    });
    select(&mut env, "photo.bmp");
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    assert!(env.dialog_open());
    let ql = env.visual.update(|_, cx| quick_look::current(cx)).expect("it is open");
    let view = ql.read_with(&env.visual, quick_look::QuickLook::view);
    let block = view
        .read_with(&env.visual, |v, _| v.marks().cloned())
        .expect("the block is there");
    testing::settle(&mut env.visual, "the block's marks", |visual| {
        block.read_with(visual, |b, _| b.is_ready())
    });
    let picture = env.looked_as::<PictureView>();
    let comment = block.read_with(&env.visual, |b, _| b.comment.input().clone());
    env.focus(&comment);
    // The box is out, and the picture has the room that leaves it.
    let placed = picture.read_with(&env.visual, |p, _| p.placed());
    env.type_in("1 + 1");
    assert!(env.dialog_open(), "Space did not close Quick Look");
    assert_eq!(comment.read_with(&env.visual, |c, _| c.value().to_string()), "1 + 1");
    assert_eq!(
        picture.read_with(&env.visual, |p, _| p.placed()),
        placed,
        "nothing zoomed"
    );
    // Escape in the box is the box's: it does not close Quick Look either.
    env.press("escape");
    assert!(env.dialog_open(), "Escape in the box leaves Quick Look open");
    env.press("escape");
    assert!(!env.dialog_open(), "Escape outside the box closes it");
}

#[gpui_kit::test]
fn the_pane_waits_a_moment_for_the_marks_of_the_next_file_and_no_longer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = pane_setup(cx);
    let rec = Recorder::with(&[(&env.path("readme.md"), marked(None, &["bond"], None))]);
    let backend: Arc<dyn Backend> = rec.clone();
    env.visual.update(|_, cx| tags::init_with(cx, backend));
    select(&mut env, "notes.txt");
    let held = rec.hold();
    env.select_without_settling("readme.md");
    assert_eq!(
        env.shown_name().as_deref(),
        Some("notes.txt"),
        "its marks would push what is under them"
    );
    drop(held);
    testing::until(
        &mut env,
        "the next file",
        |env| env.visual.run_until_parked(),
        |env| env.shown_name().as_deref() == Some("readme.md"),
    );
    assert!(env.has("Tag: bond"), "its tag is there from the start");
    // Never known: after the hold the file is shown without.
    let _held = rec.hold();
    env.select_without_settling("photo.bmp");
    assert_eq!(env.shown_name().as_deref(), Some("readme.md"));
    env.executor.advance_clock(HOLD);
    env.visual.run_until_parked();
    assert_eq!(env.shown_name().as_deref(), Some("photo.bmp"));
}

#[gpui_kit::test]
fn the_pane_shows_the_block_for_a_file_and_not_for_an_item_in_an_archive(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = pane_setup(cx);
    let rec = Recorder::with(&[]);
    let backend: Arc<dyn Backend> = rec;
    env.visual.update(|_, cx| tags::init_with(cx, backend));
    select(&mut env, "notes.txt");
    let view = env.entry_view().expect("one file is shown");
    assert!(view.read_with(&env.visual, |v, _| v.marks().is_some()));
    assert!(env.has("Marks"));
    select(&mut env, "inside.txt");
    let view = env.entry_view().expect("one item is shown");
    assert!(
        view.read_with(&env.visual, |v, _| v.marks().is_none()),
        "an item in an archive has none"
    );
    select(&mut env, "gone.txt");
    let view = env.entry_view().expect("one item is shown");
    assert!(
        view.read_with(&env.visual, |v, _| v.marks().is_none()),
        "nor one in the Recycle Bin"
    );
    select(&mut env, "sub");
    let view = env.entry_view().expect("a folder is shown");
    assert!(
        view.read_with(&env.visual, |v, _| v.marks().is_some()),
        "a folder has one"
    );
}

/// The keys that label the selection in the list label the item in Quick Look, whatever else is selected, and Ctrl+Z takes
/// that back.
#[gpui_kit::test]
fn alt_and_a_digit_label_the_item_in_quick_look_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = pane_setup(cx);
    let rec = Recorder::with(&[]);
    let backend: Arc<dyn Backend> = rec.clone();
    let undone = env.visual.update(|_, cx| {
        state::update(cx, |settings| settings.labels = default_labels());
        tags::init_with(cx, backend);
        FakeUndoRunner::install(cx)
    });
    let (notes, readme) = (env.path("notes.txt"), env.path("readme.md"));
    env.explorer.update(&mut env.visual, |e, cx| {
        e.set_selection([&notes, &readme], None, Some(Path::new(&notes)), cx);
    });
    env.look();
    let label = |name: Option<&str>| (vec![notes.clone()], Change::Label(name.map(str::to_owned)));
    env.press("alt-2");
    env.until("the label in the strip", |env| env.has("Label: Orange"));
    // The same key takes it off, and there is no eighth label.
    env.press("alt-2");
    env.until("no label in the strip", |env| !env.has("Label: Orange"));
    // On a button of the header the key isn't the box's, which has the keyboard again after Escape.
    for key in ["alt-8", "tab", "alt-2", "escape", "alt-3"] {
        env.press(key);
    }
    env.until("another label in the strip", |env| env.has("Label: Yellow"));
    env.press("alt-0");
    env.until("no label in the strip", |env| !env.has("Label: Yellow"));
    assert_eq!(
        rec.sets(),
        [label(Some("Orange")), label(None), label(Some("Yellow")), label(None)]
    );
    // From another item it goes back to this one, whose label was the last thing changed.
    env.press("down");
    env.settle();
    assert_ne!(env.looked_at().as_deref(), Some("notes.txt"));
    env.press("ctrl-z");
    env.settle();
    assert_eq!(env.looked_at().as_deref(), Some("notes.txt"));
    let once = [[(notes.clone(), marked(Some("Yellow"), &[], None))]];
    assert_eq!(undone.marks_put(), once);
    // A label can take a while to be written. Until then there is nothing to take back but what was done before it.
    let writing = rec.hold();
    env.press("alt-2");
    env.press("ctrl-z");
    drop(writing);
    env.until("a label in the strip once more", |env| env.has("Label: Orange"));
    assert_eq!(undone.marks_put(), once);
}
