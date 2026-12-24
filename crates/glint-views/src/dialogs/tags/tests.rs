use super::dialog::*;
use super::suggest::Suggesting;
use super::*;
use crate::explorer::tags::{Fut, init_with};
use crate::testing::{self, Host, has, press, role_of};
use glint_model::location::Location;
use glint_model::marks::Home;
use glint_model::store::AppState;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

/// A refusal that says `why` in words.
fn refused(why: &str) -> NotMarked {
    NotMarked::Streams {
        kind: std::io::ErrorKind::Other,
        message: why.to_string(),
    }
}

/// What the fake was asked to set.
type SetCall = (Vec<String>, Vec<String>, Vec<String>);

/// A backend with tags per path, recording what was set.
struct Fake {
    tags: Vec<(String, Vec<String>)>,
    read_fails: bool,
    /// Where set, the tags are read only once its sender is gone.
    held: Option<async_channel::Receiver<()>>,
    /// What the failed read said, as text.
    read_failure: Mutex<Option<String>>,
    failed: Vec<(String, NotMarked)>,
    /// The tags in use and how many items have each, or why they can't be told.
    in_use: Mutex<Result<InUse, &'static str>>,
    set_calls: Mutex<Vec<SetCall>>,
}

/// Every tag in use and how many items have it.
type InUse = Vec<(String, u64)>;

impl Fake {
    fn new(tags: &[(&str, &[&str])]) -> Arc<Self> {
        Arc::new(Self {
            tags: tags
                .iter()
                .map(|(p, t)| ((*p).to_string(), t.iter().map(|s| (*s).to_string()).collect()))
                .collect(),
            read_fails: false,
            held: None,
            read_failure: Mutex::new(None),
            failed: Vec::new(),
            in_use: Mutex::new(Ok(Vec::new())),
            set_calls: Mutex::new(Vec::new()),
        })
    }
}

impl Backend for Fake {
    fn read(&self, paths: Vec<String>) -> Fut<Vec<Vec<String>>> {
        let failure = self.read_fails.then(|| core_bridge::panicked("access denied"));
        if let (Some(error), Ok(mut said)) = (&failure, self.read_failure.lock()) {
            *said = Some(error.to_string());
        }
        let (known, held) = (self.tags.clone(), self.held.clone());
        Box::pin(async move {
            if let Some(held) = held {
                // It only ends: nothing is ever sent.
                let _ = held.recv().await;
            }
            if let Some(error) = failure {
                return Err(error);
            }
            Ok(paths
                .iter()
                .map(|p| {
                    known
                        .iter()
                        .find(|(k, _)| k == p)
                        .map(|(_, t)| t.clone())
                        .unwrap_or_default()
                })
                .collect())
        })
    }

    fn set(&self, paths: Vec<String>, add: Vec<String>, remove: Vec<String>) -> Fut<Vec<(String, NotMarked)>> {
        if let Ok(mut calls) = self.set_calls.lock() {
            calls.push((paths, add, remove));
        }
        let failed = self.failed.clone();
        Box::pin(async move { Ok(failed) })
    }

    fn tags_in_use(&self) -> Fut<InUse> {
        let answer = self.in_use.lock().expect("no test panics holding it").clone();
        Box::pin(async move { answer.map_err(core_bridge::panicked) })
    }
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_string()).collect()
}

fn settle(cx: &mut VisualTestContext, done: impl FnMut(&mut VisualTestContext) -> bool) {
    testing::settle(cx, "the tags dialog in the state the test waits for", done);
}

/// A window with the dialog layer, the hub on `fake`.
fn window(cx: &mut TestAppContext, fake: &Arc<Fake>) -> VisualTestContext {
    cx.update(testing::init);
    let backend: Arc<dyn Backend> = fake.clone();
    cx.update(|cx| init_with(cx, backend));
    testing::open_window(cx, |_, cx| cx.new(|_| Host)).0
}

fn box_text(cx: &mut VisualTestContext) -> String {
    cx.update(|window, cx| {
        window.render_frame(cx);
    });
    let view = dialog_input(cx);
    view.read_with(cx, |input, _| input.value().to_string())
}

/// The dialog's text box, found through the open dialog's view.
fn dialog_input(cx: &mut VisualTestContext) -> Entity<InputState> {
    cx.update(|_, cx| {
        let found = DIALOG.with(|d| d.borrow().clone());
        found
            .expect("the dialog was opened by open_dialog_for_test")
            .read(cx)
            .input()
            .clone()
    })
}

thread_local! {
    static DIALOG: RefCell<Option<Entity<TagsDialog>>> = const { RefCell::new(None) };
}

/// [`open`], keeping the view so the test can reach its box.
fn open_dialog_for_test(cx: &mut VisualTestContext, paths: Vec<String>) {
    cx.update(|window, cx| {
        let tags = hub(cx);
        let backend = tags.read(cx).backend();
        let shown = title(&paths);
        let model = cx.new(|cx| TagsEdit::new(paths, &*backend, Suggesting::default(), cx));
        let view = cx.new(|cx| TagsDialog::new(model, tags, window, cx));
        DIALOG.with(|d| *d.borrow_mut() = Some(view.clone()));
        crate::dialogs::show(window, cx, shown, px(448.), view);
    });
    cx.run_until_parked();
}

fn type_into(cx: &mut VisualTestContext, text: &str) {
    let input = dialog_input(cx);
    cx.update(|window, cx| {
        input.update(cx, |input, cx| input.focus(window, cx));
        window.press("ctrl-a", cx);
        window.input(text, cx);
    });
    cx.run_until_parked();
}

#[test]
fn each_tag_gets_its_color() {
    let _guard = testing::lock();
    // A color tag has its own color, in any case; the rest are picked from the name's hash.
    assert_eq!(tag_color("red"), tag_color("RED"));
    assert_eq!(tag_color("Red"), rgb(0x00ef_4444).into());
    // The hash of "work" = ((119*31+111)*31+114)*31+107 = 3_636_433 -> 3636433 % 8 = 1 -> teal.
    assert_eq!(tag_color("Work"), rgb(0x0014_b8a6).into());
    // Arabic and emoji names get a color without trouble.
    let _ = tag_color("ضريبة 2026");
    let _ = tag_color("\u{1F642}");
    assert_eq!(tag_color("ضريبة"), tag_color("ضريبة"));
}

#[test]
fn how_typed_text_shared_tags_toggles_and_offers_read() {
    assert_eq!(parse_typed(" Work ,, Taxes 2026 ,Red,"), ["Work", "Taxes 2026", "Red"]);
    assert_eq!(parse_typed("  , "), Vec::<String>::new());
    // The comma of the keyboard in use: Chinese (and its listing comma), Arabic.
    assert_eq!(parse_typed("工作，报告、重要"), ["工作", "报告", "重要"]);
    assert_eq!(parse_typed("عمل، تقارير, x"), ["عمل", "تقارير", "x"]);
    assert_eq!(split_typing("工作，报"), (strings(&["工作"]), "报"));
    assert_eq!(with_chosen("工作，报", "报告"), "工作, 报告, ");
    let lists = vec![
        strings(&["Work", "Red", "A"]),
        strings(&["red", "work"]),
        strings(&["WORK", "Red"]),
    ];
    assert_eq!(shared_tags(&lists), ["Work", "Red"]);
    assert_eq!(shared_tags(&[]), Vec::<String>::new());
    assert_eq!(toggled(&strings(&["Red"]), "red"), Vec::<String>::new());
    assert_eq!(toggled(&strings(&["Red"]), "Blue"), ["Red", "Blue"]);
    // Recent tags that aren't a label's name (or one it was), at most 16; the colors are labels, not offered.
    let labels = glint_model::marks::default_labels();
    let recent: Vec<String> = (0..30).map(|i| format!("t{i}")).chain(strings(&["green"])).collect();
    let offer = offered(&recent, &labels);
    assert_eq!(offer.len(), 16);
    assert_eq!(&offer[..2], ["t0", "t1"]);
    assert!(!offered(&strings(&["green"]), &labels).contains(&"green".to_string()));
    assert_eq!(
        offered(&strings(&["work", "Red", "netplan"]), &labels),
        ["work", "netplan"]
    );
    assert_eq!(offered(&[], &labels), Vec::<String>::new());
    let renamed = vec![Label {
        name: "Urgent".into(),
        color: 0x00ef_4444,
        was: strings(&["Red"]),
    }];
    assert_eq!(offered(&strings(&["Red", "Urgent", "x"]), &renamed), ["x"]);
}

#[test]
fn a_label_has_its_own_color_and_one_this_pc_lacks_the_color_of_its_name() {
    let mut labels = glint_model::marks::default_labels();
    labels.push(Label {
        name: "Urgent".into(),
        color: 0x0012_3456,
        was: strings(&["Soon"]),
    });
    let color = |label: Option<&str>, tags: &[&str]| label_color(&labels, &testing::marks(label, tags, Some("x")));
    let (red, urgent) = (theme::label_tone(0x00ef_4444), theme::label_tone(0x0012_3456));
    assert_eq!(color(Some("red"), &["Blue"]), Some(red));
    assert_eq!(color(Some("Soon"), &[]), Some(urgent), "by a name it had");
    assert_eq!(color(Some("Mauve"), &[]), Some(tag_color("Mauve")));
    assert_eq!(color(None, &["Work", "Red"]), Some(red), "a 0.16 color tag is a label");
    assert_eq!(color(None, &["Work"]), None, "tags and a comment have no say in it");
}

#[test]
fn remembering_keeps_each_tag_once_newest_first() {
    let mut tags = Tags::new(Fake::new(&[]));
    tags.remember(&strings(&["a", "b"]));
    tags.remember(&strings(&["B", "c"]));
    assert_eq!(tags.recent(), ["B", "c", "a"]);
    let many: Vec<String> = (0..30).map(|i| format!("x{i}")).collect();
    tags.remember(&many);
    assert_eq!(tags.recent().len(), 20);
}

#[gpui_kit::test]
fn the_box_starts_with_what_the_items_share_and_save_adds_and_removes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut fake = Fake::new(&[
        ("C:\\a\\one.txt", &["Work", "Old"]),
        ("C:\\a\\two.txt", &["old", "work", "Only two"]),
    ]);
    let (reading, held) = async_channel::bounded(1);
    Arc::get_mut(&mut fake).expect("it isn't shared yet").held = Some(held);
    let mut visual = window(cx, &fake);
    // The chips are the tags used lately (the colors are labels, not offered): Old, then Later.
    visual.update(|_, cx| {
        let tags = hub(cx);
        tags.update(cx, |t, _| t.remember(&strings(&["Later", "Old"])));
    });
    open_dialog_for_test(&mut visual, strings(&["C:\\a\\one.txt", "C:\\a\\two.txt"]));
    // Loading: saving waits until the files have said what they have.
    visual.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert_eq!(window.find("tags-save").disabled(), Some(true));
    });
    drop(reading);
    settle(&mut visual, |cx| box_text(cx) == "Work, Old, ");
    assert_eq!(role_of(&mut visual, "Tags"), Some(Role::Group));
    assert_eq!(
        role_of(&mut visual, "Tags, with commas between them"),
        Some(Role::TextInput)
    );
    // Old is on (pressed), Later is not; clicking Later adds it, clicking Old takes it off.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click(("tags-chip", 0usize), cx);
        window.click(("tags-chip", 1usize), cx);
    });
    visual.run_until_parked();
    assert_eq!(box_text(&mut visual), "Work, Later, ");
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("tags-save", cx);
    });
    settle(&mut visual, |_| !fake.set_calls.lock().map_or(true, |c| c.is_empty()));
    let calls = fake.set_calls.lock().map(|c| c.clone()).unwrap_or_default();
    assert_eq!(
        calls,
        vec![(
            strings(&["C:\\a\\one.txt", "C:\\a\\two.txt"]),
            strings(&["Work", "Later"]),
            strings(&["Old"])
        )]
    );
    visual.update(|window, cx| assert!(!window.has_active_dialog(cx), "Save closes the dialog"));
    // What was added is recent now.
    settle(&mut visual, |cx| {
        let tags = cx.update(|_, cx| hub(cx));
        tags.read_with(cx, |t, _| t.recent().starts_with(&strings(&["Work", "Later"])))
    });
}

/// What is typed as the dialog opens is a new tag, not the end of the last one.
#[gpui_kit::test]
fn a_tag_is_typed_beside_those_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new(&[(r"C:\a\one.txt", &["Taxes"])]);
    let mut visual = window(cx, &fake);
    visual.update(|window, cx| open(window, cx, strings(&[r"C:\a\one.txt"])));
    settle(&mut visual, |cx| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.find("tags-save").disabled() != Some(true)
        })
    });
    visual.update(|window, cx| window.input("invoice", cx));
    visual.run_until_parked();
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.press("enter", cx);
    });
    settle(&mut visual, |_| !fake.set_calls.lock().unwrap().is_empty());
    let calls = fake.set_calls.lock().unwrap().clone();
    assert_eq!(calls[0].1, ["Taxes", "invoice"]);
    assert!(calls[0].2.is_empty(), "Taxes stays");
}

#[gpui_kit::test]
fn recent_tags_are_saved_with_the_state_and_come_back_after_a_restart(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new(&[(r"C:\a\one.txt", &[])]);
    cx.update(testing::init);
    cx.update(|cx| crate::persistence::init_with(cx, AppState::default()));
    let mut visual = window(cx, &fake);
    visual.update(|window, cx| {
        set_tags(
            window,
            cx,
            strings(&[r"C:\a\one.txt"]),
            strings(&["Work", "Blue"]),
            Vec::new(),
        );
    });
    settle(&mut visual, |cx| {
        let tags = cx.update(|_, cx| hub(cx));
        tags.read_with(cx, |t, _| t.recent() == ["Work", "Blue"])
    });
    let saved = cx
        .update(|cx| crate::persistence::app(cx).cloned())
        .expect("a saved state");
    assert_eq!(saved.recent_tags, ["Work", "Blue"]);
    // A restart: the app starts from the state that was saved, and the shared model from the tags in it.
    cx.update(|cx| crate::persistence::init_with(cx, saved));
    let backend: Arc<dyn Backend> = fake.clone();
    cx.update(|cx| init_with(cx, backend));
    let tags = cx.update(hub);
    assert_eq!(tags.read_with(cx, |t, _| t.recent().to_vec()), ["Work", "Blue"]);
}

#[gpui_kit::test]
fn enter_saves_escape_closes_and_a_failure_is_said(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut fake_value = Fake::new(&[("C:\\a\\one.txt", &[])]);
    // A fake that can't tag: built before sharing.
    if let Some(inner) = Arc::get_mut(&mut fake_value) {
        inner.failed = vec![(
            "C:\\a\\one.txt".into(),
            refused("This drive keeps no tags (FAT or exFAT)"),
        )];
    }
    let fake = fake_value;
    let mut visual = window(cx, &fake);
    // Opened the way the app does, and Escape closes it.
    visual.update(|window, cx| open(window, cx, strings(&["C:\\a\\one.txt"])));
    visual.run_until_parked();
    visual.update(|window, cx| {
        assert!(window.has_active_dialog(cx));
        window.render_frame(cx);
        window.press("escape", cx);
    });
    visual.run_until_parked();
    visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
    // Typing then Enter saves.
    let changed: Rc<RefCell<Vec<TagsChanged>>> = Rc::default();
    let heard = changed.clone();
    let _subscription = visual.update(|_, cx| {
        let tags = hub(cx);
        cx.subscribe(&tags, move |_, event: &TagsChanged, _| {
            heard.borrow_mut().push(event.clone());
        })
    });
    open_dialog_for_test(&mut visual, strings(&["C:\\a\\one.txt"]));
    settle(&mut visual, |cx| has(cx, "Tags, with commas between them"));
    settle(&mut visual, |cx| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.find("tags-save").disabled() != Some(true)
        })
    });
    type_into(&mut visual, "Taxes 2026");
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.press("enter", cx);
    });
    settle(&mut visual, |_| !fake.set_calls.lock().map_or(true, |c| c.is_empty()));
    // Whoever shows tags is told to read these paths again, failed or not.
    settle(&mut visual, |_| !changed.borrow().is_empty());
    assert_eq!(changed.borrow()[0].paths, strings(&[r"C:\a\one.txt"]));
}

#[gpui_kit::test]
fn a_read_that_fails_is_shown_and_saving_still_adds(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut fake_value = Fake::new(&[]);
    if let Some(inner) = Arc::get_mut(&mut fake_value) {
        inner.read_fails = true;
    }
    let fake = fake_value;
    let mut visual = window(cx, &fake);
    open_dialog_for_test(&mut visual, strings(&["C:\\a\\one.txt"]));
    let reason = fake
        .read_failure
        .lock()
        .ok()
        .and_then(|said| said.clone())
        .expect("the read failed");
    let shown = format!("Couldn't read the tags: {reason}");
    settle(&mut visual, |cx| has(cx, &shown));
    assert_eq!(role_of(&mut visual, &shown), Some(Role::Alert));
    type_into(&mut visual, "Blue");
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("tags-save", cx);
    });
    settle(&mut visual, |_| !fake.set_calls.lock().map_or(true, |c| c.is_empty()));
    let calls = fake.set_calls.lock().map(|c| c.clone()).unwrap_or_default();
    assert_eq!(calls[0].1, ["Blue"]);
    assert!(calls[0].2.is_empty(), "nothing is known to take off");
}

/// The title over several items is one sentence per count, which the catalog translates as a whole; the other
/// languages' count forms come with the catalog pass.
#[test]
fn the_title_counts_several_items_as_one_sentence() {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    let paths = strings(&["C:\\a.txt", "C:\\b.txt"]);
    assert_eq!(title(&paths), "Tags of 2 items");
    let said = speaking(Language::Pseudo, || title(&paths));
    assert!(said.starts_with('[') && said.contains('2'), "{said}");
}

#[gpui_kit::test]
fn arabic_names_and_the_mirrored_layout_render_and_title_the_dialog(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new(&[("C:\\ملفات\\تقرير.txt", &["مهم", "Red"])]);
    let mut visual = window(cx, &fake);
    testing::set_rtl(true);
    assert_eq!(
        title(&strings(&["C:\\ملفات\\تقرير.txt"])),
        "Tags of “\u{202B}تقرير.txt\u{202C}”"
    );
    open_dialog_for_test(&mut visual, strings(&["C:\\ملفات\\تقرير.txt"]));
    settle(&mut visual, |cx| box_text(cx) == "مهم, Red, ");
    // The Arabic tag is a chip once it is recent, and the chips keep their names unisolated for readers.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("tags-cancel", cx);
    });
    visual.run_until_parked();
    // Dots for a row: named by their tags, one dot a tag.
    visual.update(|_, cx| {
        assert!(tag_dots("dots", &[], cx).is_none());
    });
    testing::set_rtl(false);
}

fn known(list: &[(&str, u64)]) -> InUse {
    list.iter().map(|(tag, n)| ((*tag).to_string(), *n)).collect()
}

/// [`open`] with `answer` for the tags in use, and `here` the tags this folder uses.
fn open_suggesting(
    cx: &mut VisualTestContext,
    fake: &Fake,
    paths: Vec<String>,
    answer: Result<InUse, &'static str>,
    here: &[&str],
) {
    *fake.in_use.lock().expect("no test panics holding it") = answer;
    cx.update(|window, cx| {
        let tags = hub(cx);
        let backend = tags.read(cx).backend();
        let shown = title(&paths);
        let model = cx.new(|cx| TagsEdit::new(paths, &*backend, Suggesting::of(here), cx));
        let view = cx.new(|cx| TagsDialog::new(model, tags, window, cx));
        DIALOG.with(|d| *d.borrow_mut() = Some(view.clone()));
        crate::dialogs::show(window, cx, shown, px(448.), view);
    });
    cx.run_until_parked();
}

/// What the dialog suggests for what is in its box now.
fn suggested(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        let view = DIALOG
            .with(|d| d.borrow().clone())
            .expect("the dialog was opened by a test helper");
        view.read(cx).suggestions(cx)
    })
}

/// Waits for the dialog to have read its items and the tags in use.
fn wait_for(cx: &mut VisualTestContext, text: &str, wanted: &[&str]) {
    type_into(cx, text);
    settle(cx, |cx| suggested(cx) == wanted);
}

const NET: &[(&str, u64)] = &[("netplan", 9), ("network", 3), ("internet", 20), ("work", 50)];

#[gpui_kit::test]
fn typing_ne_suggests_the_tags_that_start_with_it_then_those_that_contain_it_the_most_used_first(
    cx: &mut TestAppContext,
) {
    let _guard = testing::lock();
    let fake = Fake::new(&[("C:\\a\\one.txt", &[])]);
    let mut visual = window(cx, &fake);
    open_suggesting(&mut visual, &fake, strings(&["C:\\a\\one.txt"]), Ok(known(NET)), &[]);
    wait_for(&mut visual, "ne", &["netplan", "network", "internet"]);
    assert!(has(&mut visual, "Suggested tags"));
    // What is in use is there to press before anything is typed, too.
    let chip = visual.update(|window, _| window.find(("tags-chip", 0usize)).label().map(ToString::to_string));
    assert_eq!(chip.as_deref(), Some("work"), "the most used");
}

#[gpui_kit::test]
fn a_tag_used_in_this_folder_comes_ahead_of_the_more_used_ones(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new(&[("C:\\a\\one.txt", &[])]);
    let mut visual = window(cx, &fake);
    open_suggesting(
        &mut visual,
        &fake,
        strings(&["C:\\a\\one.txt"]),
        Ok(known(NET)),
        &["Network"],
    );
    wait_for(&mut visual, "ne", &["network", "netplan", "internet"]);
}

#[gpui_kit::test]
fn tags_the_items_have_and_tags_in_the_box_are_not_suggested_and_at_most_eight_show(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new(&[("C:\\a\\one.txt", &["netmask"])]);
    let mut visual = window(cx, &fake);
    let mut all = known(&[("netmask", 100), ("netbox", 100)]);
    all.extend((1..=10).map(|n| (format!("net{n}"), n)));
    open_suggesting(&mut visual, &fake, strings(&["C:\\a\\one.txt"]), Ok(all), &[]);
    settle(&mut visual, |cx| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.find("tags-save").disabled() != Some(true)
        })
    });
    type_into(&mut visual, "netbox, ne");
    settle(&mut visual, |cx| suggested(cx).len() == 8);
    let list = suggested(&mut visual);
    assert!(!list.iter().any(|tag| tag == "netmask" || tag == "netbox"), "{list:?}");
    assert_eq!(list[0], "net10", "the most used of the rest first");
}

#[gpui_kit::test]
fn choosing_a_suggestion_puts_it_in_the_box_with_a_comma_keeps_the_other_tags_and_typing_goes_on(
    cx: &mut TestAppContext,
) {
    let _guard = testing::lock();
    let fake = Fake::new(&[("C:\\a\\one.txt", &[])]);
    let mut visual = window(cx, &fake);
    open_suggesting(&mut visual, &fake, strings(&["C:\\a\\one.txt"]), Ok(known(NET)), &[]);
    wait_for(&mut visual, "Work, ne", &["netplan", "network", "internet"]);
    visual.update(|window, cx| window.click(("tags-suggestion", 0usize), cx));
    visual.run_until_parked();
    assert_eq!(box_text(&mut visual), "Work, netplan, ");
    // The box keeps the focus: typing goes on at its end.
    visual.update(|window, cx| window.input("x", cx));
    visual.run_until_parked();
    assert_eq!(box_text(&mut visual), "Work, netplan, x");
}

#[gpui_kit::test]
fn the_arrows_and_enter_choose_a_suggestion_without_saving_and_tab_takes_the_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new(&[("C:\\a\\one.txt", &[])]);
    let mut visual = window(cx, &fake);
    open_suggesting(&mut visual, &fake, strings(&["C:\\a\\one.txt"]), Ok(known(NET)), &[]);
    wait_for(&mut visual, "ne", &["netplan", "network", "internet"]);
    press(&mut visual, "down");
    press(&mut visual, "down");
    press(&mut visual, "enter");
    assert_eq!(box_text(&mut visual), "network, ");
    assert!(
        fake.set_calls.lock().is_ok_and(|c| c.is_empty()),
        "Enter chose, it didn't save"
    );
    type_into(&mut visual, "ne");
    press(&mut visual, "tab");
    assert_eq!(box_text(&mut visual), "netplan, ");
    // With nothing suggested, Enter saves as it did.
    type_into(&mut visual, "zzz");
    press(&mut visual, "enter");
    settle(&mut visual, |_| !fake.set_calls.lock().map_or(true, |c| c.is_empty()));
}

#[gpui_kit::test]
fn a_source_that_fails_leaves_the_recent_tags_to_suggest_and_nothing_typed_offers_what_it_did(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new(&[("C:\\a\\one.txt", &[])]);
    let mut visual = window(cx, &fake);
    let tags = visual.update(|_, cx| hub(cx));
    tags.update(&mut visual, |tags, _| tags.remember(&strings(&["netflix", "work"])));
    open_suggesting(
        &mut visual,
        &fake,
        strings(&["C:\\a\\one.txt"]),
        Err("instant search is off"),
        &[],
    );
    wait_for(&mut visual, "net", &["netflix"]);
    // Nothing typed: no suggestions, and the chips are what they were (the color tags, then the recent ones).
    press(&mut visual, "ctrl-a");
    press(&mut visual, "backspace");
    assert_eq!(suggested(&mut visual), Vec::<String>::new());
    assert!(!has(&mut visual, "Suggested tags"));
    assert!(has(&mut visual, "Tags to add or take off"));
    assert!(has(&mut visual, "netflix"));
}

#[gpui_kit::test]
fn suggestions_have_a_role_and_names_and_an_arabic_tag_is_suggested_and_mirrors(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new(&[("C:\\ملفات\\تقرير.txt", &[])]);
    let mut visual = window(cx, &fake);
    testing::set_rtl(true);
    open_suggesting(
        &mut visual,
        &fake,
        strings(&["C:\\ملفات\\تقرير.txt"]),
        Ok(known(&[("شبكة", 5), ("شبكة عمل", 2)])),
        &[],
    );
    wait_for(&mut visual, "شب", &["شبكة", "شبكة عمل"]);
    assert_eq!(role_of(&mut visual, "Suggested tags"), Some(Role::Group));
    let roles = visual.update(|window, _| [0usize, 1].map(|at| window.find(("tags-suggestion", at)).role()));
    assert_eq!(roles, [Some(Role::Button); 2]);
    // Mirrored: the first suggestion sits at the group's end edge, on the right.
    let (group, first) = visual.update(|window, _| {
        (
            window.find("tags-suggestions").bounds(),
            window.find(("tags-suggestion", 0usize)).bounds(),
        )
    });
    assert!(first.center().x > group.center().x, "{first:?} in {group:?}");
    testing::set_rtl(false);
}

struct Dots;

impl Render for Dots {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tags = strings(&["Red", "مهم", "c", "d", "e", "f"]);
        div().size_full().children(tag_dots("row-dots", &tags, cx))
    }
}

#[gpui_kit::test]
fn a_rows_dots_are_a_named_group_of_at_most_five(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Dots));
    assert_eq!(role_of(&mut visual, "Tags: Red, مهم, c, d, e and f"), Some(Role::Group));
}

#[test]
fn the_labels_glint_starts_with_are_the_color_tags() {
    // glint-model can't read this crate's COLOR_TAGS, so it keeps a copy: the two must stay one list.
    let labels: Vec<(String, u32)> = glint_model::marks::default_labels()
        .into_iter()
        .map(|l| (l.name, l.color))
        .collect();
    let tags: Vec<(String, u32)> = COLOR_TAGS.iter().map(|(name, hex)| (name.to_string(), *hex)).collect();
    assert_eq!(labels, tags);
}

use crate::explorer::fake::{FakeDisk, folder};
use crate::explorer::{Explorer, FakeUndoRunner, NavOptions};
use gpui_kit::AppContext as _;
use std::collections::HashMap;

const A: &str = "C:\\a\\a.txt";
const B: &str = "C:\\a\\b.txt";
const C: &str = "C:\\a\\c.txt";

fn marked(label: Option<&str>, tags: &[&str], comment: Option<&str>) -> Marks {
    Marks {
        label: label.map(String::from),
        tags: strings(tags),
        comment: comment.map(String::from),
    }
}

/// A backend that knows marks: it holds them by path, applies each change and answers real befores and
/// afters, can be told to fail a path (with words) or the whole call, and writes down what it was asked.
#[derive(Default)]
struct MarksFake {
    marks: Mutex<HashMap<String, Marks>>,
    failing: Mutex<Vec<(String, NotMarked)>>,
    call_fails: Mutex<Option<String>>,
    sets: Mutex<Vec<(Vec<String>, Change)>>,
    /// How many times the tags-only `set` was asked: never, for a backend that knows marks.
    tag_sets: Mutex<usize>,
}

impl MarksFake {
    fn with(items: &[(&str, Marks)]) -> Arc<Self> {
        let fake = MarksFake::default();
        if let Ok(mut map) = fake.marks.lock() {
            for (path, marks) in items {
                map.insert((*path).to_string(), marks.clone());
            }
        }
        Arc::new(fake)
    }

    fn fail_path(&self, path: &str, why: &str) {
        if let Ok(mut failing) = self.failing.lock() {
            failing.push((path.to_string(), refused(why)));
        }
    }

    fn asked(&self) -> Vec<(Vec<String>, Change)> {
        self.sets.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

impl Backend for MarksFake {
    fn read(&self, paths: Vec<String>) -> Fut<Vec<Vec<String>>> {
        let known = self.marks.lock().map(|m| m.clone()).unwrap_or_default();
        Box::pin(async move {
            Ok(paths
                .iter()
                .map(|p| known.get(p).map(|m| m.tags.clone()).unwrap_or_default())
                .collect())
        })
    }

    fn set(&self, _: Vec<String>, _: Vec<String>, _: Vec<String>) -> Fut<Vec<(String, NotMarked)>> {
        if let Ok(mut n) = self.tag_sets.lock() {
            *n += 1;
        }
        Box::pin(async { Ok(Vec::new()) })
    }

    fn read_marks(&self, paths: Vec<String>) -> Fut<Vec<Marks>> {
        let known = self.marks.lock().map(|m| m.clone()).unwrap_or_default();
        Box::pin(async move {
            Ok(paths
                .iter()
                .map(|p| known.get(p).cloned().unwrap_or_default())
                .collect())
        })
    }

    fn set_marks(&self, paths: Vec<String>, change: Change) -> Fut<Vec<Outcome>> {
        if let Ok(mut sets) = self.sets.lock() {
            sets.push((paths.clone(), change.clone()));
        }
        if let Some(why) = self.call_fails.lock().ok().and_then(|f| f.clone()) {
            let error = core_bridge::panicked(&why);
            return Box::pin(async move { Err(error) });
        }
        let failing = self.failing.lock().map(|f| f.clone()).unwrap_or_default();
        let mut held = self.marks.lock();
        let outcomes = paths
            .into_iter()
            .map(|path| {
                let before = held
                    .as_ref()
                    .ok()
                    .and_then(|m| m.get(&path).cloned())
                    .unwrap_or_default();
                let after = if let Some((_, why)) = failing.iter().find(|(bad, _)| *bad == path) {
                    Err(why.clone())
                } else {
                    let now = change.apply(&before);
                    if let Ok(held) = held.as_mut() {
                        held.insert(path.clone(), now.clone());
                    }
                    Ok((now, Home::Stream))
                };
                Outcome { path, before, after }
            })
            .collect();
        Box::pin(async move { Ok(outcomes) })
    }
}

struct Rig {
    visual: VisualTestContext,
    explorer: Option<Entity<Explorer>>,
    runner: Arc<FakeUndoRunner>,
    changed: Rc<RefCell<Vec<TagsChanged>>>,
    _heard: Subscription,
    _disk: FakeDisk,
}

/// A window on `backend`, with an explorer on a fake disk showing C:\\a (or none at all), a fake undo runner,
/// and a listener for [`TagsChanged`].
fn rig(cx: &mut TestAppContext, backend: Arc<dyn Backend>, with_explorer: bool) -> Rig {
    cx.update(testing::init);
    cx.update(|cx| init_with(cx, backend));
    let disk = FakeDisk::new();
    disk.folder("C:\\", vec![folder("C:\\", "a")]);
    disk.folder("C:\\a", vec![]);
    let runner = cx.update(FakeUndoRunner::install);
    let explorer = with_explorer.then(|| {
        cx.update(|cx| explorer::init_with(cx, disk.source()));
        let explorer = cx.update(|cx| explorer::explorer(cx));
        let task = explorer.update(cx, |e, cx| {
            e.navigate_task(Location::from_path("C:\\a"), NavOptions::default(), cx)
        });
        cx.foreground_executor().block_test(task);
        cx.run_until_parked();
        explorer
    });
    let mut visual = testing::open_window(cx, |_, cx| cx.new(|_| Host)).0;
    let changed: Rc<RefCell<Vec<TagsChanged>>> = Rc::default();
    let heard = changed.clone();
    let subscription = visual.update(|_, cx| {
        let tags = hub(cx);
        cx.subscribe(&tags, move |_, event: &TagsChanged, _| {
            heard.borrow_mut().push(event.clone());
        })
    });
    Rig {
        visual,
        explorer,
        runner,
        changed,
        _heard: subscription,
        _disk: disk,
    }
}

impl Rig {
    /// Asks `set_marks` and waits until `TagsChanged` was said `times` times in all.
    fn set(&mut self, paths: &[&str], change: Change, times: usize) {
        let paths = strings(paths);
        self.visual.update(|window, cx| set_marks(window, cx, paths, change));
        let changed = self.changed.clone();
        settle(&mut self.visual, |_| changed.borrow().len() >= times);
    }

    fn next(&mut self) -> Option<(UndoId, UndoWhat)> {
        let explorer = self.explorer.clone()?;
        explorer.read_with(&self.visual, |e, _| e.next_undo().map(|(id, what)| (id, what.clone())))
    }

    fn notices(&mut self) -> usize {
        self.visual.update(|window, cx| window.notifications(cx).len())
    }

    /// Takes the newest step back (Ctrl+Z) and waits for the runner to be asked.
    fn undo(&mut self) -> Vec<Vec<(String, Marks)>> {
        let Some(explorer) = self.explorer.clone() else {
            return Vec::new();
        };
        explorer.update(&mut self.visual, |e, cx| e.undo(None, cx).detach());
        let runner = self.runner.clone();
        settle(&mut self.visual, |_| !runner.marks_put().is_empty());
        self.runner.marks_put()
    }
}

#[gpui_kit::test]
fn the_notice_of_a_label_goes_once_the_step_is_taken_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, MarksFake::with(&[]), true);
    rig.set(&[A], Change::Label(Some("Red".into())), 1);
    assert!(testing::has_id(&mut rig.visual, "marks-undo-toast"));
    rig.visual
        .update(|window, cx| notices::show(&explorer::OpNotice::DismissUndo, window, cx));
    testing::settle_notifications(&mut rig.visual);
    assert_eq!(rig.notices(), 0);
}

#[gpui_kit::test]
fn a_label_on_three_items_is_one_call_one_event_and_one_undo_step_that_puts_each_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = MarksFake::with(&[(A, marked(None, &["x"], None)), (B, marked(Some("Blue"), &[], None))]);
    let mut rig = rig(cx, fake.clone(), true);
    assert_eq!(rig.next(), None);
    rig.set(&[A, B, C], Change::Label(Some("Red".into())), 1);
    assert_eq!(fake.asked(), [(strings(&[A, B, C]), Change::Label(Some("Red".into())))]);
    assert_eq!(
        rig.changed.borrow().as_slice(),
        [TagsChanged {
            paths: strings(&[A, B, C])
        }]
    );
    assert_eq!(rig.next().map(|(_, what)| what), Some(UndoWhat::Label(3)));
    // The step, taken back, puts the three as they were.
    let put = rig.undo();
    assert_eq!(
        put,
        [vec![
            (A.to_string(), marked(None, &["x"], None)),
            (B.to_string(), marked(Some("Blue"), &[], None)),
            (C.to_string(), Marks::default()),
        ]]
    );
    assert_eq!(rig.next(), None, "one step, now used up");
}

#[gpui_kit::test]
fn only_what_changed_is_put_back_and_a_change_that_changed_nothing_leaves_no_step_and_no_notice(
    cx: &mut TestAppContext,
) {
    let _guard = testing::lock();
    let fake = MarksFake::with(&[(A, marked(Some("Red"), &[], None))]);
    let mut rig = rig(cx, fake, true);
    rig.set(&[A, B, C], Change::Label(Some("Red".into())), 1);
    let (step, what) = rig.next().expect("a step");
    assert_eq!(what, UndoWhat::Label(2));
    assert_eq!(rig.notices(), 1);
    // Again: all three are Red now. No new step, no new notice, and the event is still said.
    rig.set(&[A, B, C], Change::Label(Some("Red".into())), 2);
    assert_eq!(rig.next(), Some((step, what)));
    assert_eq!(rig.notices(), 1);
    assert_eq!(rig.changed.borrow().len(), 2);
    let put = rig.undo();
    assert_eq!(
        put,
        [vec![
            (B.to_string(), Marks::default()),
            (C.to_string(), Marks::default())
        ]]
    );
}

#[gpui_kit::test]
fn a_change_that_is_told_in_place_leaves_its_step_and_no_notice(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, MarksFake::with(&[]), true);
    let (taken, words) = (Rc::new(Cell::new(None)), Rc::new(RefCell::new(Vec::new())));
    let (answer, said) = (taken.clone(), words.clone());
    let in_place = Told::InPlace(Rc::new(move |words, _| said.borrow_mut().push(words)));
    rig.visual.update(|window, cx| {
        let tags = Change::Tags {
            add: strings(&["trip"]),
            remove: Vec::new(),
        };
        change_marks(window, cx, strings(&[A]), tags, in_place, move |all, _, _| {
            answer.set(Some(all));
        });
    });
    settle(&mut rig.visual, |_| taken.get().is_some());
    assert_eq!(taken.get(), Some(true));
    assert_eq!(*words.borrow(), ["Changed the tags of 1 item"]);
    assert_eq!(rig.next().map(|(_, what)| what), Some(UndoWhat::Tags(1)));
    assert_eq!(rig.notices(), 0);
}

#[gpui_kit::test]
fn each_kind_of_change_names_its_step_in_its_own_words(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = MarksFake::with(&[]);
    let mut rig = rig(cx, fake, true);
    let changes = [
        (Change::Label(Some("Red".into())), UndoWhat::Label(1)),
        (
            Change::Tags {
                add: strings(&["x"]),
                remove: Vec::new(),
            },
            UndoWhat::Tags(1),
        ),
        (Change::Comment(Some("hi".into())), UndoWhat::Comment(1)),
        (Change::Put(marked(Some("Blue"), &[], None)), UndoWhat::Marks(1)),
        (Change::Clear, UndoWhat::Marks(1)),
    ];
    for (n, (change, what)) in changes.into_iter().enumerate() {
        rig.set(&[A], change, n + 1);
        assert_eq!(rig.next().map(|(_, step)| step), Some(what));
    }
}

fn outcome(path: &str, after: Result<(), &str>) -> Outcome {
    Outcome {
        path: path.to_string(),
        before: Marks::default(),
        after: after.map(|()| (Marks::default(), Home::Stream)).map_err(refused),
    }
}

fn said(tags: bool, outcomes: Vec<Outcome>) -> Option<(String, String)> {
    failure_words(tags, &Ok(outcomes)).map(|(title, why)| (title.to_string(), why))
}

#[test]
fn a_failure_has_a_title_for_one_item_for_several_and_for_the_call_and_the_first_reason() {
    let _guard = testing::lock();
    let one = vec![outcome(A, Ok(())), outcome(B, Err("This drive keeps no marks"))];
    let two = vec![
        outcome(A, Err("Access is denied")),
        outcome(B, Err("Other")),
        outcome(C, Ok(())),
    ];
    let pair = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
    assert_eq!(
        said(false, one.clone()),
        pair("Couldn't mark “b.txt”", "This drive keeps no marks")
    );
    assert_eq!(
        said(false, two.clone()),
        pair("Couldn't mark 2 items", "Access is denied")
    );
    assert_eq!(
        said(true, one),
        pair("Couldn't tag “b.txt”", "This drive keeps no marks")
    );
    assert_eq!(said(true, two), pair("Couldn't tag 2 items", "Access is denied"));
    assert_eq!(said(false, vec![outcome(A, Ok(()))]), None);
    let gone = Err(core_bridge::panicked("The service is gone"));
    let reason = gone.as_ref().err().map(ToString::to_string).unwrap_or_default();
    assert_eq!(reason, "The operation failed unexpectedly");
    let words = |tags| failure_words(tags, &gone).map(|(t, why)| (t.to_string(), why));
    assert_eq!(words(false), pair("Couldn't change the marks", &reason));
    assert_eq!(words(true), pair("Couldn't change the tags", &reason));
}

#[gpui_kit::test]
fn a_failure_is_said_in_words_and_what_worked_is_still_undoable(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = MarksFake::with(&[]);
    fake.fail_path(B, "This drive keeps no marks");
    let mut rig = rig(cx, fake.clone(), true);
    rig.set(&[A, B, C], Change::Label(Some("Red".into())), 1);
    assert_eq!(rig.notices(), 2, "the Undo offer and the failure");
    assert_eq!(
        rig.next().map(|(_, what)| what),
        Some(UndoWhat::Label(2)),
        "the two that worked"
    );
    // Two failing.
    fake.fail_path(C, "Access is denied");
    rig.set(&[A, B, C], Change::Label(Some("Blue".into())), 2);
    assert_eq!(
        rig.notices(),
        3,
        "the newer Undo offer takes the older one's place, the failures stay"
    );
    // The call itself failing.
    if let Ok(mut fails) = fake.call_fails.lock() {
        *fails = Some("The service is gone".into());
    }
    rig.set(&[A], Change::Comment(Some("x".into())), 3);
    assert_eq!(
        rig.notices(),
        4,
        "the call failing says so, and there is nothing to undo"
    );
    // Tags keep their own words.
    let tags = Change::Tags {
        add: strings(&["t"]),
        remove: Vec::new(),
    };
    rig.set(&[A], tags, 4);
    assert_eq!(rig.notices(), 5);
}

#[gpui_kit::test]
fn set_tags_goes_through_marks_with_undo_and_remembers_what_it_added(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = MarksFake::with(&[]);
    let mut rig = rig(cx, fake.clone(), true);
    rig.visual
        .update(|window, cx| set_tags(window, cx, strings(&[A]), strings(&["Work", "Blue"]), strings(&["Red"])));
    let changed = rig.changed.clone();
    settle(&mut rig.visual, |_| !changed.borrow().is_empty());
    assert_eq!(
        fake.asked(),
        [(
            strings(&[A]),
            Change::Tags {
                add: strings(&["Work", "Blue"]),
                remove: strings(&["Red"])
            }
        )]
    );
    assert_eq!(*fake.tag_sets.lock().unwrap(), 0, "never the tags-only call");
    let tags = rig.visual.update(|_, cx| hub(cx));
    assert_eq!(
        tags.read_with(&rig.visual, |t, _| t.recent().to_vec()),
        ["Work", "Blue"]
    );
    assert_eq!(rig.next().map(|(_, what)| what), Some(UndoWhat::Tags(1)));
}

#[gpui_kit::test]
fn set_tags_on_a_backend_that_only_knows_tags_asks_set_and_remembers_no_step(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new(&[(A, &[])]);
    let mut rig = rig(cx, fake.clone(), true);
    rig.visual
        .update(|window, cx| set_tags(window, cx, strings(&[A]), strings(&["Work"]), Vec::new()));
    let changed = rig.changed.clone();
    settle(&mut rig.visual, |_| !changed.borrow().is_empty());
    let calls = fake.set_calls.lock().map(|c| c.clone()).unwrap_or_default();
    assert_eq!(calls, vec![(strings(&[A]), strings(&["Work"]), Vec::new())]);
    assert_eq!(rig.next(), None);
    assert_eq!(rig.notices(), 0, "nothing to offer Undo for");
}

#[gpui_kit::test]
fn a_backend_that_only_knows_tags_answers_marks_from_its_tags_and_nothing_else(cx: &mut TestAppContext) {
    /// Runs `fut` to its end: the fake always answers.
    fn wait<T>(cx: &TestAppContext, fut: Fut<T>) -> T {
        cx.foreground_executor().block_test(fut).expect("the fake answers")
    }
    let _guard = testing::lock();
    let fake = Fake::new(&[(A, &["Work"])]);
    let backend: &dyn Backend = fake.as_ref();
    let read = wait(cx, backend.read_marks(strings(&[A, B])));
    assert_eq!(read, vec![marked(None, &["Work"], None), Marks::default()]);
    assert_eq!(
        wait(cx, backend.set_marks(strings(&[A]), Change::Label(Some("Red".into())))),
        Vec::<Outcome>::new()
    );
    // A tags change is done through `set`, and the answer has nothing before and nothing after.
    let tags = Change::Tags {
        add: strings(&["t"]),
        remove: Vec::new(),
    };
    let outcomes = wait(cx, backend.set_marks(strings(&[A]), tags));
    assert_eq!(
        outcomes,
        [Outcome {
            path: A.to_string(),
            before: Marks::default(),
            after: Ok((Marks::default(), Home::Stream))
        }]
    );
    assert_eq!(fake.set_calls.lock().map_or(0, |c| c.len()), 1);
}

#[gpui_kit::test]
fn the_notice_offers_undo_and_taking_the_step_back_puts_the_three_befores_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = MarksFake::with(&[(A, marked(Some("Blue"), &[], None))]);
    let mut rig = rig(cx, fake, true);
    rig.set(&[A, B, C], Change::Label(Some("Red".into())), 1);
    assert_eq!(rig.notices(), 1);
    let (step, _) = rig.next().expect("a step");
    let explorer = rig.explorer.clone().expect("an explorer");
    explorer.update(&mut rig.visual, |e, cx| e.undo(Some(step), cx).detach());
    let runner = rig.runner.clone();
    settle(&mut rig.visual, |_| !runner.marks_put().is_empty());
    assert_eq!(
        runner.marks_put(),
        [vec![
            (A.to_string(), marked(Some("Blue"), &[], None)),
            (B.to_string(), Marks::default()),
            (C.to_string(), Marks::default()),
        ]]
    );
}

#[gpui_kit::test]
fn with_no_explorer_a_change_still_reaches_the_backend_and_says_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = MarksFake::with(&[]);
    let mut rig = rig(cx, fake.clone(), false);
    rig.set(&[A, B], Change::Clear, 1);
    rig.set(&[A, B], Change::Label(Some("Red".into())), 2);
    assert_eq!(fake.asked().len(), 2);
    assert_eq!(rig.changed.borrow().len(), 2);
    assert_eq!(rig.notices(), 0);
}
