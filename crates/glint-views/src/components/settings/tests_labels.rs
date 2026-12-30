//! Tests of Settings → Labels: the section's rows, the edits through
//! the page, the switch, taking back the last import through a fake source, search, the keyboard and Arabic.

use super::labels::{self, PALETTE, Source, TakeBackFailed};
use super::tests::*;
use super::*;
use crate::explorer;
use crate::explorer::fake::FakeDisk;
use crate::explorer::tags::{self, TagsChanged};
use crate::explorer::{Explorer, FakeUndoRunner, UndoAction, UndoWhat};
use crate::testing;
use glint_core::host::async_runtime::JoinError;
use glint_core::marks::LastImport;
use glint_core::marks::apply::TakenBack;
use glint_model::marks::{Home, Label, MAX_LABELS, Marks, NotMarked, Outcome, default_labels};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// A source with a canned last import, remembering what it was asked.
struct FakeSource {
    last: Mutex<Option<LastImport>>,
    asked: Mutex<u32>,
    taken: Mutex<Vec<PathBuf>>,
    /// The items a take back puts back.
    paths: Vec<String>,
    /// The items whose marks a take back can't put back.
    refused: Mutex<Vec<String>>,
    /// The items a take back leaves as they are, as their marks may have changed since.
    left: Mutex<Vec<String>>,
    /// When set, a take back answers only once this lets it.
    gate: Mutex<Option<async_channel::Receiver<()>>>,
    /// When set, a take back fails instead of putting the marks back.
    fails: Mutex<bool>,
}

impl FakeSource {
    fn new(last: Option<LastImport>) -> Arc<Self> {
        Arc::new(Self {
            last: Mutex::new(last),
            asked: Mutex::new(0),
            taken: Mutex::new(Vec::new()),
            paths: vec!["C:\\a.txt".into(), "C:\\b.txt".into()],
            refused: Mutex::new(Vec::new()),
            left: Mutex::new(Vec::new()),
            gate: Mutex::new(None),
            fails: Mutex::new(false),
        })
    }
}

/// What became of an item a take back put back (`Ok`) or couldn't (`Err`).
fn outcome(path: &str, after: Result<(), NotMarked>) -> Outcome {
    Outcome {
        path: path.into(),
        before: Marks::default(),
        after: after.map(|()| (Marks::default(), Home::Stream)),
    }
}

fn denied() -> NotMarked {
    NotMarked::Streams {
        kind: std::io::ErrorKind::PermissionDenied,
        message: "Access is denied.".into(),
    }
}

impl Source for FakeSource {
    fn last_import(&self) -> Fut<Option<LastImport>, JoinError> {
        *lock(&self.asked) += 1;
        ready(Ok(lock(&self.last).clone()))
    }

    fn take_back(&self, journal: PathBuf) -> Fut<TakenBack, TakeBackFailed> {
        lock(&self.taken).push(journal);
        if std::mem::take(&mut *lock(&self.fails)) {
            // The journal is still there: the import stays the last one to take back.
            return ready(Err(TakeBackFailed::Core(
                glint_core::marks::apply::TakeBackError::NotAJournal,
            )));
        }
        *lock(&self.last) = None;
        let back = self.paths.iter().map(|path| outcome(path, Ok(())));
        let refused = lock(&self.refused)
            .iter()
            .map(|path| outcome(path, Err(denied())))
            .collect::<Vec<_>>();
        let taken = TakenBack {
            outcomes: back.chain(refused).collect(),
            left: lock(&self.left).clone(),
            ..TakenBack::default()
        };
        let gate = lock(&self.gate).take();
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.recv().await.ok();
            }
            Ok(taken)
        })
    }
}

fn an_import() -> LastImport {
    LastImport {
        journal: "j1".into(),
        source: "C:\\Users\\me\\tag.dat".into(),
        at: 1_700_000_000_000,
        items: 3,
        ..LastImport::default()
    }
}

/// Settings on the Files page, over a fake source.
fn open_labels(
    cx: &mut TestAppContext,
    last: Option<LastImport>,
) -> (VisualTestContext, Entity<SettingsView>, Arc<FakeSource>) {
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let source = FakeSource::new(last);
    let given = source.clone();
    visual.update(|_, cx| labels::set_source(cx, given));
    // Focus events (and so blur) only reach an active window.
    visual.update(|window, _| window.activate_window());
    go_to(&mut visual, "labels");
    settle(&mut visual, |_| true);
    (visual, view, source)
}

fn labels_now(cx: &mut VisualTestContext) -> Vec<Label> {
    settings(cx).labels
}

fn names_now(cx: &mut VisualTestContext) -> Vec<String> {
    labels_now(cx).into_iter().map(|l| l.name).collect()
}

fn name_box(cx: &mut VisualTestContext, i: usize) -> Entity<InputState> {
    cx.update(|_, cx| {
        labels::open_panels(cx)
            .and_then(|(rows, _)| rows.read(cx).input(i))
            .expect("a name box")
    })
}

fn press(cx: &mut VisualTestContext, key: &str) {
    cx.update(|window, cx| window.press(key, cx));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn the_section_draws_a_row_a_label_in_order_each_with_its_name(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, _) = open_labels(cx, None);
    assert_eq!(
        visual.update(|_, cx| view.read(cx).sections().to_vec()),
        ["labels", "label-signs", "marks"]
    );
    for (i, label) in default_labels().iter().enumerate() {
        let row = visual.update(|window, cx| {
            window.render_frame(cx);
            window
                .try_find(format!("settings-labelrow-{i}"))
                .map(|e| (e.role(), e.label().map(str::to_string)))
        });
        assert_eq!(row, Some((Some(Role::Group), Some(label.name.clone()))), "row {i}");
        let input = name_box(&mut visual, i);
        assert_eq!(visual.update(|_, cx| input.read(cx).value().to_string()), label.name);
    }
    assert!(has(&mut visual, "Labels") && has(&mut visual, "Marks"));
}

#[gpui_kit::test]
fn a_name_typed_in_the_box_renames_on_enter_and_on_leaving_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, _) = open_labels(cx, None);
    reveal(&mut visual, &view, "settings-labelrow-0");
    let first = name_box(&mut visual, 0);
    type_into(&mut visual, &first, "Important");
    press(&mut visual, "enter");
    let labels = labels_now(&mut visual);
    assert_eq!(
        (labels[0].name.as_str(), labels[0].was.clone()),
        ("Important", vec!["Red".to_string()])
    );
    reveal(&mut visual, &view, "settings-labelrow-1");
    let second = name_box(&mut visual, 1);
    type_into(&mut visual, &second, "Urgent");
    leave(&mut visual, &view);
    assert_eq!(names_now(&mut visual)[1], "Urgent", "leaving the box renames too");
    assert!(has(&mut visual, "Undo"), "a change says so, with Undo");
}

#[gpui_kit::test]
fn a_refusal_shows_its_words_under_the_box_and_changes_nothing_and_escape_puts_the_name_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, _) = open_labels(cx, None);
    reveal(&mut visual, &view, "settings-labelrow-1");
    let second = name_box(&mut visual, 1);
    type_into(&mut visual, &second, "green");
    press(&mut visual, "enter");
    assert_eq!(
        role_of(&mut visual, "Another label is or was called that"),
        Some(Role::Alert)
    );
    assert_eq!(labels_now(&mut visual), default_labels(), "nothing changed");
    visual.update(|window, cx| {
        second.update(cx, |input, cx| input.focus(window, cx));
        window.press("ctrl-a", cx);
        window.press("backspace", cx);
    });
    press(&mut visual, "enter");
    assert!(has(&mut visual, "Give the label a name"));
    assert_eq!(labels_now(&mut visual), default_labels());
    // Escape: the box has its name back and the words go.
    type_into(&mut visual, &second, "Nope");
    press(&mut visual, "escape");
    assert_eq!(visual.update(|_, cx| second.read(cx).value().to_string()), "Orange");
    assert!(!has(&mut visual, "Give the label a name"));
    assert_eq!(labels_now(&mut visual), default_labels());
}

#[gpui_kit::test]
fn a_color_pressed_in_the_popup_recolors_that_label_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, _) = open_labels(cx, None);
    assert!(!testing::has_id(&mut visual, "settings-label-colors-0"));
    click(&mut visual, "settings-label-dot-0");
    for (k, color) in PALETTE.iter().enumerate() {
        let id = format!("settings-label-color-0-{k}");
        let (role, label) = visual.update(|window, cx| {
            window.render_frame(cx);
            let e = window.find(id.clone());
            (e.role(), e.label().map(str::to_string))
        });
        assert_eq!(
            (role, label),
            (Some(Role::Button), Some(labels::color_name(*color).to_string())),
            "{id}"
        );
    }
    click(&mut visual, "settings-label-color-0-9");
    let now = labels_now(&mut visual);
    assert_eq!(now[0].color, PALETTE[9]);
    assert_eq!(now[1..], default_labels()[1..], "no other label changed");
    assert!(
        !testing::has_id(&mut visual, "settings-label-colors-0"),
        "the popup closes"
    );
}

#[gpui_kit::test]
fn move_down_remove_and_undo_change_the_list_and_put_it_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, _) = open_labels(cx, None);
    assert_eq!(disabled(&mut visual, "settings-button-label-up-0"), Some(true));
    assert_eq!(disabled(&mut visual, "settings-button-label-down-6"), Some(true));
    assert_eq!(disabled(&mut visual, "settings-button-label-down-0"), Some(false));
    click(&mut visual, "settings-button-label-down-0");
    assert_eq!(names_now(&mut visual)[..2], ["Orange", "Red"]);
    assert!(has(&mut visual, "Undo"));
    // Undo in the notice puts the list back, and the notice goes.
    press_notice(&mut visual, "settings-undo-labels");
    testing::settle_notifications(&mut visual);
    assert_eq!(labels_now(&mut visual), default_labels());
    click(&mut visual, "settings-button-label-remove-2");
    assert_eq!(
        names_now(&mut visual),
        ["Red", "Orange", "Green", "Blue", "Purple", "Gray"]
    );
    assert!(has(&mut visual, "Undo"));
}

#[gpui_kit::test]
fn add_a_label_adds_one_is_off_at_32_and_back_to_the_seven_colors_resets(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, _) = open_labels(cx, None);
    click(&mut visual, "settings-button-label-add");
    let now = labels_now(&mut visual);
    assert_eq!((now.len(), now[7].name.as_str()), (8, "New label"));
    assert!(default_labels().iter().all(|l| l.color != now[7].color));
    visual.update(|_, cx| {
        state::update(cx, |s| {
            s.labels = (0..MAX_LABELS)
                .map(|i| Label {
                    name: format!("L{i}"),
                    color: PALETTE[i % 12],
                    was: Vec::new(),
                })
                .collect();
        });
    });
    frame(&mut visual);
    assert_eq!(disabled(&mut visual, "settings-button-label-add"), Some(true));
    assert!(testing::has_id(&mut visual, "settings-label-full"));
    // The notice of the label added floats over the page, and may lie over the button.
    visual.update(WindowExt::clear_notifications);
    testing::settle_notifications(&mut visual);
    click(&mut visual, "settings-button-label-defaults");
    assert_eq!(labels_now(&mut visual), default_labels());
    assert!(!testing::has_id(&mut visual, "settings-label-full"));
}

#[gpui_kit::test]
fn the_switch_turns_following_xyplorer_on_and_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, _) = open_labels(cx, None);
    let switch = testing::by_id(&mut visual, "settings-switch-follow-xyplorer");
    assert_eq!(
        (switch.role(), switch.label()),
        (Some(Role::Switch), Some("Keep following XYplorer"))
    );
    assert!(!settings(&mut visual).app.follow_xyplorer);
    click(&mut visual, "settings-switch-follow-xyplorer");
    assert!(settings(&mut visual).app.follow_xyplorer);
    click(&mut visual, "settings-switch-follow-xyplorer");
    assert!(!settings(&mut visual).app.follow_xyplorer);
}

#[gpui_kit::test]
fn the_last_import_row_says_its_numbers_and_take_back_asks_the_source_once_with_its_journal(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, source) = open_labels(cx, Some(an_import()));
    settle(&mut visual, |cx| {
        cx.update(|_, cx| labels::open_panels(cx).is_some_and(|(_, m)| m.read(cx).said().is_some()))
    });
    let said = visual
        .update(|_, cx| labels::open_panels(cx).and_then(|(_, m)| m.read(cx).said()))
        .unwrap();
    assert!(said.starts_with("3 from tag.dat, "), "{said}");
    assert_eq!(disabled(&mut visual, "settings-button-take-back-import"), Some(false));
    let told: Arc<Mutex<Vec<Vec<String>>>> = Arc::default();
    let log = told.clone();
    visual.update(|_, cx| {
        let hub = tags::hub(cx);
        cx.subscribe(&hub, move |_, event: &TagsChanged, _| {
            lock(&log).push(event.paths.clone());
        })
        .detach();
    });
    click(&mut visual, "settings-button-take-back-import");
    settle(&mut visual, |_| !lock(&told).is_empty());
    assert_eq!(*lock(&source.taken), [PathBuf::from("j1")]);
    assert_eq!(*lock(&told), std::slice::from_ref(&source.paths));
    // Asked again afterwards: nothing is left to take back.
    settle(&mut visual, |cx| {
        disabled(cx, "settings-button-take-back-import") == Some(true)
    });
    assert_eq!(*lock(&source.asked), 2);
}

/// A take back of these outcomes.
fn taken(outcomes: Vec<Outcome>) -> TakenBack {
    TakenBack {
        outcomes,
        ..TakenBack::default()
    }
}

#[test]
fn what_a_take_back_could_not_put_back_is_named_or_counted_with_the_first_reason() {
    let _guard = testing::lock();
    assert_eq!(labels::not_put_back(&taken(vec![outcome("C:\\a.txt", Ok(()))])), None);
    assert_eq!(
        labels::not_put_back(&taken(vec![
            outcome("C:\\a.txt", Ok(())),
            outcome("C:\\b.txt", Err(denied()))
        ])),
        Some((
            "Couldn't put back the marks of “b.txt”".into(),
            "Access is denied.".into()
        ))
    );
    let both = taken(vec![
        outcome("C:\\a.txt", Err(denied())),
        outcome("C:\\b.txt", Err(NotMarked::Drive)),
    ]);
    assert_eq!(
        labels::not_put_back(&both),
        Some((
            "Couldn't put back the marks of 2 items".into(),
            "Access is denied.".into()
        ))
    );
    // An item whose marks couldn't be read is one it couldn't put back.
    let unread = TakenBack {
        unknown: vec![("C:\\c.txt".into(), NotMarked::Drive)],
        ..taken(vec![outcome("C:\\a.txt", Ok(()))])
    };
    assert_eq!(
        labels::not_put_back(&unread),
        Some((
            "Couldn't put back the marks of “c.txt”".into(),
            "A drive itself can't be marked".into()
        ))
    );
}

#[test]
fn what_a_take_back_left_as_it_was_is_named_or_counted() {
    let _guard = testing::lock();
    assert_eq!(labels::left_as_they_are(&taken(Vec::new())), None);
    let one = TakenBack {
        left: vec!["C:\\a.txt".into()],
        ..TakenBack::default()
    };
    assert_eq!(
        labels::left_as_they_are(&one).as_deref(),
        Some("Left “a.txt” as it is, as its marks may have changed since the import")
    );
    let two = TakenBack {
        left: vec!["C:\\a.txt".into(), "C:\\b.txt".into()],
        ..TakenBack::default()
    };
    assert_eq!(
        labels::left_as_they_are(&two).as_deref(),
        Some("Left 2 items as they are, as their marks may have changed since the import")
    );
}

/// A take back that couldn't put every item's marks back says so beside what it put back, and every item it tried is
/// read again, as a write that failed may have changed some of an item's marks. Only the items put back were.
#[gpui_kit::test]
fn a_take_back_that_could_not_put_every_mark_back_says_so_beside_what_it_put_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, source) = open_labels(cx, Some(an_import()));
    lock(&source.refused).push("C:\\c.txt".into());
    let told: Arc<Mutex<Vec<Vec<String>>>> = Arc::default();
    let log = told.clone();
    visual.update(|_, cx| {
        let hub = tags::hub(cx);
        cx.subscribe(&hub, move |_, event: &TagsChanged, _| {
            lock(&log).push(event.paths.clone());
        })
        .detach();
    });
    let notices = |cx: &mut VisualTestContext| cx.update(|window, cx| window.notifications(cx).len());
    assert_eq!(notices(&mut visual), 0);
    settle(&mut visual, |cx| {
        disabled(cx, "settings-button-take-back-import") == Some(false)
    });
    click(&mut visual, "settings-button-take-back-import");
    // "Took back the import of 2", and the item whose marks are still the import's.
    settle(&mut visual, |cx| notices(cx) == 2);
    let mut tried = source.paths.clone();
    tried.push("C:\\c.txt".into());
    assert_eq!(*lock(&told), [tried]);
}

#[gpui_kit::test]
fn a_take_back_whose_settings_close_before_it_ends_still_puts_the_labels_back_and_says_what_changed(
    cx: &mut TestAppContext,
) {
    let _guard = testing::lock();
    let (last, before, made) = an_import_that_renamed_the_first_label("مهم");
    let (mut visual, _, source) = open_labels(cx, Some(last));
    visual.update(|_, cx| state::update(cx, |s| s.labels = made.clone()));
    let (open, gate) = async_channel::bounded(1);
    *lock(&source.gate) = Some(gate);
    let told: Arc<Mutex<Vec<Vec<String>>>> = Arc::default();
    let log = told.clone();
    visual.update(|_, cx| {
        let hub = tags::hub(cx);
        cx.subscribe(&hub, move |_, event: &TagsChanged, _| {
            lock(&log).push(event.paths.clone());
        })
        .detach();
    });
    settle(&mut visual, |cx| {
        disabled(cx, "settings-button-take-back-import") == Some(false)
    });
    click(&mut visual, "settings-button-take-back-import");
    settle(&mut visual, |_| !lock(&source.taken).is_empty());
    // Settings closes while the marks go back.
    visual.update(|window, _| window.remove_window());
    open.try_send(()).expect("the take back is waiting");
    testing::until(
        cx,
        "the views are told",
        |cx| cx.run_until_parked(),
        |_| !lock(&told).is_empty(),
    );
    assert_eq!(*lock(&told), std::slice::from_ref(&source.paths));
    assert_eq!(
        cx.update(|cx| state::settings(cx).labels.clone()),
        before,
        "the import's labels went back"
    );
}

#[gpui_kit::test]
fn with_no_import_the_row_says_so_and_the_button_is_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, source) = open_labels(cx, None);
    settle(&mut visual, |cx| {
        cx.update(|_, cx| labels::open_panels(cx).is_some_and(|(_, m)| m.read(cx).said().is_some()))
    });
    let said = visual.update(|_, cx| labels::open_panels(cx).and_then(|(_, m)| m.read(cx).said()));
    assert_eq!(said.as_deref(), Some("Nothing was imported in the last 30 days"));
    assert_eq!(disabled(&mut visual, "settings-button-take-back-import"), Some(true));
    click(&mut visual, "settings-button-take-back-import");
    assert!(lock(&source.taken).is_empty());
}

/// Issue #170: both are off until they are chosen, each by itself.
#[gpui_kit::test]
fn tag_icons_and_the_dragging_of_tags_can_be_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, _) = open_labels(cx, None);
    let chosen = |visual: &mut VisualTestContext| {
        let marks = settings(visual).marks;
        (marks.ribbons, marks.drag)
    };
    assert_eq!(chosen(&mut visual), (false, false));
    reveal(&mut visual, &view, "settings-switch-mark-ribbons");
    click(&mut visual, "settings-switch-mark-ribbons");
    assert_eq!(chosen(&mut visual), (true, false));
    reveal(&mut visual, &view, "settings-switch-mark-drag");
    click(&mut visual, "settings-switch-mark-drag");
    assert_eq!(chosen(&mut visual), (true, true));
    click(&mut visual, "settings-switch-mark-ribbons");
    assert_eq!(chosen(&mut visual), (false, true));
}

#[gpui_kit::test]
fn the_sections_are_found_by_search_and_the_keyboard_reaches_the_controls(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, _) = open_labels(cx, None);
    for (words, label) in [
        ("labels", "Labels"),
        ("add a", "Add a label"),
        ("ribbon", "Tag icons instead of dots"),
        ("drag label", "Drag labels and tags"),
        ("xyplorer", "Keep following XYplorer"),
        ("take back", "Take back the last import"),
    ] {
        assert!(
            pages::find(words)
                .iter()
                .any(|e| e.label == label && e.page == Page::Labels),
            "{words}"
        );
    }
    // Tab leaves the first name box for the next control (Move up is off on the first row): Move down, which Space
    // presses.
    reveal(&mut visual, &view, "settings-labelrow-0");
    let first = name_box(&mut visual, 0);
    visual.update(|window, cx| first.update(cx, |input, cx| input.focus(window, cx)));
    press(&mut visual, "tab");
    press(&mut visual, "space");
    assert_eq!(
        names_now(&mut visual)[..2],
        ["Orange", "Red"],
        "Tab then Space moved the label down"
    );
}

#[gpui_kit::test]
fn a_label_with_an_arabic_name_mirrors_and_nothing_overlaps(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, _) = open_labels(cx, None);
    visual.update(|_, cx| state::update(cx, |s| s.labels[0].name = "مهم جدا".into()));
    testing::set_rtl(true);
    visual.update(|_, cx| cx.refresh_windows());
    visual.run_until_parked();
    reveal(&mut visual, &view, "settings-labelrow-0");
    let (row, dot, remove, down) = visual.update(|window, cx| {
        window.render_frame(cx);
        (
            window.find("settings-labelrow-0").bounds(),
            window.find("settings-label-dot-0").bounds(),
            window.find("settings-button-label-remove-0").bounds(),
            window.find("settings-button-label-down-0").bounds(),
        )
    });
    assert!(
        dot.left() > remove.left(),
        "the dot starts on the right when mirrored: {dot:?} {remove:?}"
    );
    assert!(
        dot.left() >= remove.right() && down.left() >= remove.right(),
        "buttons don't overlap: {dot:?} {down:?} {remove:?}"
    );
    assert!(
        remove.left() >= row.left() && dot.right() <= row.right(),
        "inside the row"
    );
    testing::set_rtl(false);
}

/// An import that renamed the first label to `name`, as the journal would keep it.
fn an_import_that_renamed_the_first_label(name: &str) -> (LastImport, Vec<Label>, Vec<Label>) {
    let before = default_labels();
    let mut made = before.clone();
    made[0].name = name.into();
    (
        LastImport {
            labels: Some(before.clone()),
            made: Some(made.clone()),
            ..an_import()
        },
        before,
        made,
    )
}

#[gpui_kit::test]
fn take_back_puts_the_labels_back_after_the_marks_only_while_they_are_what_the_import_made(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    // The labels are still what it made (an Arabic name, mirrored by nothing here: only kept whole): back they go.
    let (last, before, made) = an_import_that_renamed_the_first_label("مهم");
    let (mut visual, _, source) = open_labels(cx, Some(last));
    visual.update(|_, cx| state::update(cx, |s| s.labels = made.clone()));
    settle(&mut visual, |cx| {
        disabled(cx, "settings-button-take-back-import") == Some(false)
    });
    click(&mut visual, "settings-button-take-back-import");
    settle(&mut visual, |_| !lock(&source.taken).is_empty());
    settle(&mut visual, |cx| {
        disabled(cx, "settings-button-take-back-import") == Some(true)
    });
    assert_eq!(
        *lock(&source.taken),
        [PathBuf::from("j1")],
        "the marks went back through the source"
    );
    assert_eq!(labels_now(&mut visual), before);
}

#[gpui_kit::test]
fn take_back_leaves_labels_changed_since_and_a_journal_without_labels_puts_back_the_marks_alone(
    cx: &mut TestAppContext,
) {
    let _guard = testing::lock();
    let (last, _, made) = an_import_that_renamed_the_first_label("مهم");
    let (mut visual, _, source) = open_labels(cx, Some(last));
    let mut theirs = made;
    theirs[2].name = "Mine".into();
    visual.update(|_, cx| state::update(cx, |s| s.labels = theirs.clone()));
    settle(&mut visual, |cx| {
        disabled(cx, "settings-button-take-back-import") == Some(false)
    });
    click(&mut visual, "settings-button-take-back-import");
    settle(&mut visual, |cx| {
        disabled(cx, "settings-button-take-back-import") == Some(true)
    });
    assert_eq!(lock(&source.taken).len(), 1, "the marks went back");
    assert_eq!(labels_now(&mut visual), theirs, "their labels stay");

    // A journal written before the labels were kept: the marks alone.
    let (mut visual, _, source) = open_labels(cx, Some(an_import()));
    let mut now = default_labels();
    now[0].name = "Renamed".into();
    visual.update(|_, cx| state::update(cx, |s| s.labels = now.clone()));
    settle(&mut visual, |cx| {
        disabled(cx, "settings-button-take-back-import") == Some(false)
    });
    click(&mut visual, "settings-button-take-back-import");
    settle(&mut visual, |cx| {
        disabled(cx, "settings-button-take-back-import") == Some(true)
    });
    assert_eq!(lock(&source.taken).len(), 1);
    assert_eq!(labels_now(&mut visual), now);
}

/// Settings on the Files page as [`open_files`] opens it, beside an explorer whose Ctrl+Z steps it sees, with a fake
/// undo runner.
fn open_labels_beside_an_explorer(
    cx: &mut TestAppContext,
    last: Option<LastImport>,
) -> (
    VisualTestContext,
    Arc<FakeSource>,
    Entity<Explorer>,
    Arc<FakeUndoRunner>,
) {
    let explorer = cx.update(|cx| {
        testing::init(cx);
        explorer::init_with(cx, FakeDisk::new().source());
        explorer::explorer(cx)
    });
    let runner = cx.update(FakeUndoRunner::install);
    let (visual, _, source) = open_labels(cx, last);
    (visual, source, explorer, runner)
}

/// Ctrl+Z's step for the import `an_import` makes.
fn its_step() -> UndoAction {
    UndoAction::Import(PathBuf::from("j1"))
}

/// Settings' take back drops the Ctrl+Z step that takes back the same import, labels and all, and leaves the others.
/// The step stayed, so Ctrl+Z put the marks from before back again, over what the person set since.
#[gpui_kit::test]
fn take_back_drops_the_ctrl_z_step_of_the_same_import(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, source, explorer, runner) = open_labels_beside_an_explorer(cx, Some(an_import()));
    let (other, import) = visual.update(|_, cx| {
        explorer.update(cx, |e, cx| {
            let copy = UndoAction::Recycle(vec!["C:\\a\\copy.txt".into()]);
            (
                e.remember_undo(UndoWhat::Copy(1), copy, cx),
                e.remember_undo(UndoWhat::Import(3), its_step(), cx),
            )
        })
    });
    settle(&mut visual, |cx| {
        disabled(cx, "settings-button-take-back-import") == Some(false)
    });
    click(&mut visual, "settings-button-take-back-import");
    settle(&mut visual, |cx| {
        disabled(cx, "settings-button-take-back-import") == Some(true)
    });
    assert_eq!(*lock(&source.taken), [PathBuf::from("j1")]);
    let (gone, kept) = visual.update(|_, cx| {
        let e = explorer.read(cx);
        (!e.has_undo(import), e.has_undo(other))
    });
    assert!(gone, "the import's step is gone");
    assert!(kept, "the other step stays");
    assert!(runner.imports_taken_back().is_empty(), "Ctrl+Z took nothing back");
}

/// A take back that fails puts nothing back, so the Ctrl+Z step that would take the import back stays.
#[gpui_kit::test]
fn a_take_back_that_fails_keeps_the_ctrl_z_step_of_the_import(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, source, explorer, _runner) = open_labels_beside_an_explorer(cx, Some(an_import()));
    let import =
        visual.update(|_, cx| explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Import(3), its_step(), cx)));
    *lock(&source.fails) = true;
    settle(&mut visual, |cx| {
        disabled(cx, "settings-button-take-back-import") == Some(false)
    });
    click(&mut visual, "settings-button-take-back-import");
    assert_eq!(*lock(&source.taken), [PathBuf::from("j1")], "it was tried");
    assert!(
        visual.update(|_, cx| explorer.read(cx).has_undo(import)),
        "the import's Ctrl+Z step stays"
    );
}

/// Once Ctrl+Z took the import back, the row asks again and has nothing left to offer. It went on offering the import
/// whose journal Ctrl+Z had used.
#[gpui_kit::test]
fn the_row_asks_again_once_ctrl_z_took_the_import_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, source, explorer, runner) = open_labels_beside_an_explorer(cx, Some(an_import()));
    let step = visual.update(|_, cx| explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Import(3), its_step(), cx)));
    settle(&mut visual, |cx| {
        disabled(cx, "settings-button-take-back-import") == Some(false)
    });
    // Taking it back removes the journal, so no import is left to offer.
    *lock(&source.last) = None;
    visual.update(|_, cx| explorer.update(cx, |e, cx| e.undo(Some(step), cx).detach()));
    settle(&mut visual, |cx| {
        disabled(cx, "settings-button-take-back-import") == Some(true)
    });
    assert_eq!(runner.imports_taken_back(), [PathBuf::from("j1")]);
    assert!(lock(&source.taken).is_empty(), "Settings took nothing back");
}

/// A take back that left items as they were, as their marks may have changed since the import, says so beside what
/// it put back (the words: `what_a_take_back_left_as_it_was_is_named_or_counted`).
#[gpui_kit::test]
fn a_take_back_that_left_items_as_they_were_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, source) = open_labels(cx, Some(an_import()));
    lock(&source.left).push("C:\\c.txt".into());
    let notices = |cx: &mut VisualTestContext| cx.update(|window, cx| window.notifications(cx).len());
    assert_eq!(notices(&mut visual), 0);
    settle(&mut visual, |cx| {
        disabled(cx, "settings-button-take-back-import") == Some(false)
    });
    click(&mut visual, "settings-button-take-back-import");
    // "Took back the import of 2", and the item it left as it was.
    settle(&mut visual, |cx| notices(cx) == 2);
}
