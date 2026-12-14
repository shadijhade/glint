//! Headless tests of the peek card: when it opens and closes, what it says from what is known, and that it never
//! takes the keyboard.

use super::*;
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::explorer::{self, NavOptions};
use crate::testing;
use glint_kit::testing::passes_on;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{TestAppContext, VisualTestContext};

const ARABIC: &str = "تقارير";

fn disk() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\",
        vec![folder("C:\\", "a"), folder("C:\\", "b"), folder("C:\\", ARABIC)],
    );
    disk.folder(
        "C:\\a",
        vec![
            folder("C:\\a", "inner"),
            file("C:\\a", "one.txt", 1_000, 1),
            file("C:\\a", "two.jpg", 2_000, 2),
        ],
    );
    disk.folder("C:\\b", vec![file("C:\\b", "x.txt", 1, 1)]);
    disk.folder("C:\\تقارير", vec![file("C:\\تقارير", "ملف.txt", 10, 1)]);
    disk
}

struct Host {
    peek: Entity<PeekHost>,
    /// The elements with a card that it draws (with no size, so the test pointer is on none of them).
    drawn: Vec<Target>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let elements: Vec<_> = self
            .drawn
            .iter()
            .map(|target| hover(div().id(target.element.clone()), &self.peek, target.clone(), cx))
            .collect();
        div().size_full().children(elements).child(self.peek.clone())
    }
}

struct Rig {
    visual: VisualTestContext,
    host: Entity<Host>,
    peek: Entity<PeekHost>,
    explorer: Entity<Explorer>,
}

fn rig(cx: &mut TestAppContext) -> Rig {
    cx.update(testing::init);
    let disk = disk();
    cx.update(|cx| explorer::init_with(cx, disk.source()));
    let explorer = cx.update(|cx| explorer::explorer(cx));
    let task = explorer.update(cx, |e, cx| {
        e.navigate_task(Location::from_path("C:\\b"), NavOptions::default(), cx)
    });
    cx.foreground_executor().block_test(task);
    let (visual, host) = testing::open_window(cx, {
        let explorer = explorer.clone();
        move |_, cx| {
            let peek = cx.new(|cx| PeekHost::new(explorer, cx));
            cx.new(|_| Host {
                peek,
                drawn: Vec::new(),
            })
        }
    });
    let peek = host.read_with(&visual, |host, _| host.peek.clone());
    Rig {
        visual,
        host,
        peek,
        explorer,
    }
}

fn target(path: &str, name: &str, element: &str) -> Target {
    Target {
        key: SharedString::from(format!("card-{path}")),
        element: SharedString::from(element.to_string()),
        location: Location::parse(path),
        name: SharedString::from(name.to_string()),
        hint: None,
        read_ahead: true,
    }
}

impl Rig {
    /// The pointer comes onto the element of `target`, which the host draws from now on.
    fn enter(&mut self, target: Target) {
        let (host, peek) = (self.host.clone(), self.peek.clone());
        self.visual.update(|window, cx| {
            host.update(cx, |host, cx| {
                if !host.drawn.contains(&target) {
                    host.drawn.push(target.clone());
                    cx.notify();
                }
            });
            peek.update(cx, |peek, cx| peek.enter(target, window, cx));
        });
    }

    /// The element stops being drawn with the pointer on it (its tab was closed, say).
    fn undraw(&mut self, element: &str) {
        let host = self.host.clone();
        self.visual.update(|_, cx| {
            host.update(cx, |host, cx| {
                host.drawn.retain(|target| target.element != element);
                cx.notify();
            });
        });
    }

    fn leave(&mut self, element: &str) {
        let peek = self.peek.clone();
        self.visual
            .update(|_, cx| peek.update(cx, |peek, cx| peek.leave(element, cx)));
    }

    fn pass(&mut self, ms: u64) {
        self.visual.executor().advance_clock(Duration::from_millis(ms));
        self.visual.run_until_parked();
        self.visual.update(TestWindowExt::render_frame);
    }

    fn open(&self) -> bool {
        self.peek.read_with(&self.visual, |peek, _| peek.is_open())
    }

    /// The card's name for a screen reader, when it is on screen.
    fn card(&mut self) -> Option<(Option<Role>, String)> {
        testing::card(&mut self.visual)
    }
}

#[gpui_kit::test]
fn the_card_opens_after_a_rest_says_what_is_known_and_closes_when_the_pointer_leaves(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx);
    // The folder of a tab that shows it (here: the one the explorer is in) is known.
    rig.enter(target("C:\\b", "b", "tab-1"));
    rig.pass(u64::try_from(DWELL.as_millis()).unwrap() - 100);
    assert!(rig.card().is_none(), "not before the pointer has rested");
    rig.pass(150);
    let (role, label) = rig.card().expect("the card is on screen");
    assert_eq!(role, Some(Role::Tooltip));
    assert!(label.starts_with("b, C:\\b, 1 file"), "{label}");
    // The pointer leaves: it goes a moment later.
    rig.leave("tab-1");
    assert!(rig.open(), "not at once");
    rig.pass(200);
    assert!(rig.card().is_none());
}

#[gpui_kit::test]
fn leaving_before_the_rest_is_over_opens_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx);
    rig.enter(target("C:\\b", "b", "tab-1"));
    rig.pass(200);
    rig.leave("tab-1");
    rig.pass(1_000);
    assert!(!rig.open());
}

#[gpui_kit::test]
fn the_pointer_moving_between_elements_of_one_card_keeps_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx);
    let mut crumb = target("C:\\b", "b", "crumb-b");
    let mut arrow = target("C:\\b", "b", "arrow-b");
    arrow.hint = Some("Subfolders of b".into());
    rig.enter(crumb.clone());
    rig.pass(450);
    assert!(rig.open());
    // Entered the arrow before the crumb is left (either order happens), then the crumb is left.
    rig.enter(arrow.clone());
    rig.leave("crumb-b");
    rig.pass(300);
    assert!(rig.open(), "still on the arrow");
    // Leaving the arrow ends it.
    rig.leave("arrow-b");
    rig.pass(300);
    assert!(!rig.open());
    // And the other order: the crumb is left before the arrow is entered, within the grace.
    crumb.element = "crumb-b".into();
    rig.enter(crumb);
    rig.pass(450);
    rig.leave("crumb-b");
    rig.pass(30);
    rig.enter(arrow);
    rig.pass(300);
    assert!(rig.open());
}

#[gpui_kit::test]
fn escape_and_a_press_close_it_and_another_card_replaces_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx);
    rig.enter(target("C:\\b", "b", "tab-1"));
    rig.pass(450);
    assert!(rig.open());
    assert!(!passes_on(&mut rig.visual, "escape"), "the card used it");
    assert!(!rig.open(), "Escape closed it");
    assert!(passes_on(&mut rig.visual, "escape"), "with no card up it isn't taken");

    rig.enter(target("C:\\b", "b", "tab-1"));
    rig.pass(450);
    assert!(rig.open());
    // The pointer goes straight to another tab: the old card goes at once, the new one comes after its rest.
    rig.enter(target("C:\\a", "a", "tab-2"));
    assert!(!rig.open());
    rig.pass(450);
    let (_, label) = rig.card().expect("the other card");
    assert!(label.starts_with("a, C:\\a"), "{label}");
    // A press (the tab was clicked) closes it.
    let peek = rig.peek.clone();
    rig.visual.update(|_, cx| peek.update(cx, PeekHost::hide));
    assert!(!rig.open());
    rig.pass(1_000);
    assert!(!rig.open(), "and nothing is waiting to open it again");
}

#[gpui_kit::test]
fn escape_in_another_window_leaves_the_card(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx);
    rig.enter(target("C:\\b", "b", "tab-1"));
    rig.pass(450);
    let (mut other, _) = testing::open_window(cx, |_, cx| cx.new(|_| testing::Host));
    assert!(passes_on(&mut other, "escape"));
    assert!(rig.open());
}

#[gpui_kit::test]
fn escape_closes_the_dialog_over_a_card(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx);
    rig.enter(target("C:\\b", "b", "tab-1"));
    rig.pass(450);
    rig.visual
        .update(|window, cx| window.open_dialog(cx, |dialog, _, _| dialog));
    assert!(!passes_on(&mut rig.visual, "escape"));
    rig.visual
        .update(|window, cx| assert!(!window.has_active_dialog(cx), "one press is enough"));
    assert!(!rig.open());
}

#[gpui_kit::test]
fn the_card_goes_when_its_element_is_no_longer_drawn(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx);
    rig.enter(target("C:\\b", "b", "tab-1"));
    rig.pass(450);
    assert!(rig.open());
    // Closed under the pointer: GPUI never says the pointer left it.
    rig.undraw("tab-1");
    assert!(rig.card().is_none());
    assert!(!rig.open());
    // Gone while the card was still waiting to open: it never opens.
    rig.enter(target("C:\\a", "a", "tab-2"));
    rig.pass(200);
    rig.undraw("tab-2");
    rig.pass(1_000);
    assert!(!rig.open());
}

#[gpui_kit::test]
fn a_folder_nobody_shows_is_read_ahead_and_the_card_fills_in_when_it_arrives(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx);
    rig.enter(target("C:\\a", "a", "crumb-a"));
    rig.pass(u64::try_from(DWELL.as_millis()).unwrap() + 10);
    // The card is up at once with the name and path; what it holds comes after, without a wait for it.
    assert!(rig.open());
    testing::until(
        &mut rig,
        "the folder's contents on the card",
        |rig| rig.visual.run_until_parked(),
        |rig| rig.card().expect("the card stays open").1.contains("1 folder"),
    );
    let (_, label) = rig.card().expect("the card stays open");
    assert!(label.contains("2 files"), "{label}");
}

#[gpui_kit::test]
fn an_arabic_folder_has_a_card_too_and_the_card_never_takes_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx);
    let focused_before = rig.visual.update(|window, cx| window.focused(cx));
    rig.enter(target(&format!("C:\\{ARABIC}"), ARABIC, "tab-3"));
    rig.pass(450);
    let (_, label) = rig.card().expect("the card");
    assert!(label.starts_with(&format!("{ARABIC}, C:\\{ARABIC}")), "{label}");
    let focused_after = rig.visual.update(|window, cx| window.focused(cx));
    assert!(focused_before == focused_after, "the card took the keyboard");
    // The explorer is where it was: looking at a folder doesn't go there.
    let path = rig
        .explorer
        .read_with(&rig.visual, |e, _| e.current_location().text().into_owned());
    assert_eq!(path, "C:\\b");
}

#[test]
fn hidden_items_are_excluded_when_show_hidden_is_false() {
    use glint_model::entries::{RawEntry, attr, with_details};
    let shown = with_details(
        RawEntry {
            name: "visible.txt".into(),
            size: 100,
            ..Default::default()
        },
        "C:\\b\\visible.txt",
    );
    let hidden = with_details(
        RawEntry {
            name: ".secret".into(),
            size: 200,
            attrs: attr::HIDDEN,
            ..Default::default()
        },
        "C:\\b\\.secret",
    );
    let listed = Listed {
        path: Location::from_path("C:\\b"),
        entries: vec![shown, hidden].into(),
        archive: None,
        elapsed: 0.,
        from_index: false,
    };
    let filtered = Facts::of(&listed, false);
    assert!(filtered.words.contains("1 file"), "{}", filtered.words);
    assert!(!filtered.words.contains("2 files"), "{}", filtered.words);
    let all = Facts::of(&listed, true);
    assert!(all.words.contains("2 files"), "{}", all.words);
}
