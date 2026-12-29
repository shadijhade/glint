//! Headless tests of the strip: the name box and the list in step, what each answer is, the question whether to replace a
//! file, the kinds of file, the program's own controls, and the same in the Arabic interface. The dialog and the disk are
//! made up, but for what is typed by its whole path, which the real disk is asked about.

use super::*;
use crate::explorer::NavOptions;
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::platform::file_dialog::testing::{Call, FakeDialog, asked_with};
use crate::{state, testing};
use glint_core::file_dialog::{Outcome, Stands, Use};
use glint_model::file_dialog::{FileKind, Label, SaveAs};
use glint_model::location::Location;
use glint_model::store::StartFolder;
use glint_win::file_dialog::{Choice, Control, ControlKind, Group};
use glint_win::window::Hwnd;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;

const AT: &str = "C:\\a";
const SEVERAL: Wants = Wants::Open { several: true };
const ONE: Wants = Wants::Open { several: false };

struct Rig {
    visual: VisualTestContext,
    bar: Entity<AnswerBar>,
    explorer: Entity<Explorer>,
    dialog: Arc<FakeDialog>,
    disk: FakeDisk,
    events: Rc<RefCell<Vec<AnswerBarEvent>>>,
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl Drop for Rig {
    /// The language is process-wide: whatever a test did, the next one starts in English.
    fn drop(&mut self) {
        testing::set_rtl(false);
    }
}

/// The strip of a dialog that `wants` something of `C:\a`, which has a folder, two texts and a picture.
fn rig(cx: &mut TestAppContext, wants: Wants) -> Rig {
    rig_with(cx, wants, false, |_| {})
}

/// [`rig`] for what `change` makes of the question, in the Arabic interface if `rtl`.
fn rig_with(cx: &mut TestAppContext, wants: Wants, rtl: bool, change: impl FnOnce(&mut Asked)) -> Rig {
    let lock = testing::lock();
    cx.update(testing::init);
    cx.update(|cx| state::update(cx, |settings| settings.start_folder = StartFolder::ThisPc));
    testing::set_rtl(rtl);
    let disk = FakeDisk::new();
    disk.folder(
        AT,
        vec![
            folder(AT, "Old"),
            file(AT, "notes.txt", 1024, 1),
            file(AT, "photo.png", 1, 1),
            file(AT, "report.txt", 2048, 1),
        ],
    );
    disk.folder("C:\\a\\Old", vec![file("C:\\a\\Old", "older.txt", 1, 1)]);
    cx.update(|cx| crate::explorer::init_with(cx, disk.source()));
    let explorer = cx.update(|cx| explorer(cx));
    let dialog = Arc::new(FakeDialog::default());
    let mut asked = asked_with(&dialog, wants);
    change(&mut asked);
    let (mut visual, bar) = testing::open_window(cx, |window, cx| cx.new(|cx| AnswerBar::new(asked, window, cx)));
    let events = Rc::new(RefCell::new(Vec::new()));
    visual.update(|window, cx| {
        window.activate_window();
        let heard = events.clone();
        cx.subscribe(&bar, move |_, event: &AnswerBarEvent, _| {
            heard.borrow_mut().push(event.clone());
        })
        .detach();
        explorer.update(cx, |e, cx| e.init_explorer(Vec::new(), cx).detach());
    });
    let mut rig = Rig {
        visual,
        bar,
        explorer,
        dialog,
        disk,
        events,
        _lock: lock,
    };
    rig.settle();
    rig.go(AT);
    rig
}

fn at(name: &str) -> PathBuf {
    Path::new(AT).join(name)
}

impl Rig {
    fn settle(&mut self) {
        for _ in 0..20 {
            self.visual.run_until_parked();
        }
    }

    fn act<R>(&mut self, f: impl FnOnce(&mut Explorer, &mut Context<Explorer>) -> R) -> R {
        let result = self.explorer.update(&mut self.visual, f);
        self.settle();
        result
    }

    /// Goes to a folder that is there on the real disk too, where a name that is typed is looked up.
    fn go_to_real(&mut self, at: &testing::Scratch) -> PathBuf {
        let path = at.to_str().expect("a path that is text").to_owned();
        self.disk.folder(&path, vec![]);
        self.go(&path);
        path.into()
    }

    fn go(&mut self, path: &str) {
        let location = Location::parse(path);
        self.act(move |e, cx| e.navigate(location, NavOptions::default(), cx));
    }

    /// Selects these items of the folder shown.
    fn select(&mut self, names: &[&str]) {
        let place = self.place();
        let paths: Vec<PathBuf> = names.iter().map(|name| Path::new(&place).join(name)).collect();
        self.act(move |e, cx| e.set_selection(paths, None, None, cx));
    }

    /// The names of what is selected.
    fn selected(&self) -> Vec<String> {
        self.explorer.read_with(&self.visual, |e, _| {
            let tab = e.active_tab().expect("a tab");
            let chosen = tab.rows.chosen(&tab.selection);
            chosen.iter().map(|entry| entry.name.clone()).collect()
        })
    }

    /// The names in the list.
    fn listed(&self) -> Vec<String> {
        self.explorer.read_with(&self.visual, |e, _| {
            let tab = e.active_tab().expect("a tab");
            tab.rows.iter().map(|entry| entry.name.clone()).collect()
        })
    }

    fn place(&self) -> String {
        self.explorer
            .read_with(&self.visual, |e, _| e.current_location().text().into_owned())
    }

    fn input(&self) -> Entity<InputState> {
        self.bar.read_with(&self.visual, |bar, _| bar.naming.input.clone())
    }

    /// What the name box says.
    fn name(&self) -> String {
        self.input()
            .read_with(&self.visual, |input, _| input.value().to_string())
    }

    /// Types `text` over what the name box says, and lets it be looked up.
    fn name_it(&mut self, text: &str) {
        let input = self.input();
        testing::type_into(&mut self.visual, &input, text);
        self.settle();
    }

    fn press(&mut self, key: &str) {
        testing::press(&mut self.visual, key);
        self.settle();
    }

    /// Whether the main button takes `keys`, which type `char` on this keyboard.
    fn takes(&mut self, keys: &'static str, char: Option<&str>) -> bool {
        let mut pressed = Keystroke::parse(keys).expect("a key");
        pressed.key_char = char.map(str::to_owned);
        let takes = self
            .bar
            .update_in(&mut self.visual, |bar, window, cx| bar.takes_key(&pressed, window, cx));
        self.settle();
        takes
    }

    /// The program's own dialog has `name` in its box as the window comes up.
    fn typed_before(&mut self, name: &str) {
        self.bar
            .update_in(&mut self.visual, |bar, window, cx| bar.typed_before(name, window, cx));
        self.settle();
    }

    fn click(&mut self, id: &'static str) {
        testing::click(&mut self.visual, id);
        self.settle();
    }

    /// What the line between the strip's two ends says, and whether that something is wrong.
    fn note(&mut self) -> Option<(String, bool)> {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            let note = window.try_find("answer-note")?;
            Some((note.label()?.to_owned(), note.role() == Some(Role::Alert)))
        })
    }

    /// Whether the main button can be pressed.
    fn can_press(&mut self) -> bool {
        testing::by_id(&mut self.visual, "answer").disabled() != Some(true)
    }

    /// The answers the dialog was given since this was last asked, and what else was asked of it.
    fn calls(&self) -> Vec<Call> {
        self.dialog.calls()
    }

    /// What the strip asked of its window since this was last asked.
    fn said(&self) -> Vec<AnswerBarEvent> {
        self.events.take()
    }

    /// The files that the program has from its answer, which Recent notes.
    fn given(&self) -> Vec<PathBuf> {
        self.bar.read_with(&self.visual, |bar, _| bar.given_files())
    }
}

/// The note with `words` that only says something, as [`Rig::note`] gives it.
fn quiet(words: &str) -> (String, bool) {
    (words.to_owned(), false)
}

/// The note with `words` that says why something is no answer.
fn wrong(words: &str) -> (String, bool) {
    (words.to_owned(), true)
}

/// The program has its answer, which is in `C:\a`.
fn answered() -> Vec<AnswerBarEvent> {
    vec![AnswerBarEvent::Done(Done::Answered {
        folder: Some(AT.into()),
    })]
}

fn files(names: &[&str]) -> Vec<Call> {
    vec![Call::Give(Answer::Files(names.iter().map(|name| at(name)).collect()))]
}

#[gpui_kit::test]
fn what_is_selected_is_named_and_opened(cx: &mut TestAppContext) {
    let mut rig = rig(cx, SEVERAL);
    assert!(!rig.can_press());
    rig.press("enter");
    rig.select(&["report.txt"]);
    assert_eq!((rig.name().as_str(), rig.note()), ("report.txt", None));
    // Nothing more: the name goes.
    rig.select(&[]);
    assert_eq!(rig.name(), "");
    rig.select(&["notes.txt", "report.txt"]);
    assert_eq!(rig.name(), "\"notes.txt\" \"report.txt\"");
    assert_eq!(rig.note(), Some(quiet("2 files · 3.0 KB")));
    assert_eq!((rig.calls(), rig.said()), (vec![], vec![]));
    assert_eq!(rig.given(), [] as [PathBuf; 0]);
    rig.click("answer");
    assert_eq!(rig.given(), [at("notes.txt"), at("report.txt")]);
    assert_eq!(
        (rig.calls(), rig.said()),
        (files(&["notes.txt", "report.txt"]), answered())
    );
}

#[gpui_kit::test]
fn a_program_that_takes_one_file_gets_one(cx: &mut TestAppContext) {
    let mut rig = rig(cx, ONE);
    rig.select(&["notes.txt", "report.txt"]);
    assert_eq!(rig.name(), "");
    assert_eq!(rig.note(), Some(quiet("Only one file can be opened here")));
    assert!(!rig.can_press());
    rig.input()
        .update_in(&mut rig.visual, |input, window, cx| input.focus(window, cx));
    rig.press("enter");
    assert_eq!(rig.calls(), []);
    rig.select(&["report.txt"]);
    rig.press("enter");
    assert_eq!((rig.calls(), rig.said()), (files(&["report.txt"]), answered()));
}

#[gpui_kit::test]
fn more_files_than_fit_in_the_box_are_counted(cx: &mut TestAppContext) {
    let mut rig = rig(cx, SEVERAL);
    let names: Vec<String> = (0..25).map(|n| format!("{n:02}.txt")).collect();
    let many = "C:\\many";
    rig.disk
        .folder(many, names.iter().map(|name| file(many, name, 1024, 1)).collect());
    rig.go(many);
    rig.select(&names.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(rig.name(), "");
    let hint = testing::by_id(&mut rig.visual, "answer-bar");
    assert_eq!(hint.label(), Some("Open"));
    assert!(testing::element(&mut rig.visual, "File name").is_some());
    let hint = rig.bar.read_with(&rig.visual, |bar, _| bar.naming.hint().clone());
    assert_eq!(hint, "25 files");
    assert_eq!(rig.note(), Some(quiet("25 files · 25 KB")));
    rig.click("answer");
    let calls = rig.calls();
    let [Call::Give(Answer::Files(given))] = &calls[..] else {
        panic!("{calls:?}");
    };
    assert_eq!(given.len(), 25);
}

#[gpui_kit::test]
fn a_folder_is_gone_into_while_files_are_opened(cx: &mut TestAppContext) {
    let mut rig = rig(cx, SEVERAL);
    rig.select(&["Old"]);
    // It isn't what the program asks for, so it isn't named.
    assert_eq!(rig.name(), "");
    assert!(rig.can_press());
    rig.click("answer");
    assert_eq!((rig.place().as_str(), rig.calls()), ("C:\\a\\Old", vec![]));
}

#[gpui_kit::test]
fn a_name_is_completed_from_the_list_as_it_is_typed(cx: &mut TestAppContext) {
    let mut rig = rig(cx, SEVERAL);
    let range = |rig: &Rig| rig.input().read_with(&rig.visual, |input, _| input.selected_range());
    rig.name_it("Rep");
    // As it is typed, with the rest after it to be typed over.
    assert_eq!((rig.name().as_str(), range(&rig)), ("Report.txt", 3..10));
    assert_eq!(rig.selected(), ["report.txt"]);
    // Taking a letter off doesn't put it back.
    rig.press("backspace");
    assert_eq!((rig.name().as_str(), rig.selected()), ("Rep", vec![]));
    rig.press("backspace");
    assert_eq!(rig.name(), "Re");
    // The rest is taken with End, and then counts as typed.
    rig.name_it("not");
    rig.press("end");
    rig.press("backspace");
    assert_eq!((rig.name().as_str(), rig.selected()), ("notes.tx", vec![]));
    // A whole name selects its row, however it came about.
    rig.name_it("notes.txt");
    assert_eq!(rig.selected(), ["notes.txt"]);
    // The answer is the row that is selected.
    rig.name_it("rep");
    rig.press("enter");
    assert_eq!((rig.calls(), rig.said()), (files(&["report.txt"]), answered()));
}

#[gpui_kit::test]
fn a_name_that_is_no_file_is_refused_until_it_is_changed(cx: &mut TestAppContext) {
    let mut rig = rig(cx, ONE);
    rig.select(&["report.txt"]);
    rig.name_it("nothing like it.txt");
    // The list doesn't say that something else would be opened.
    assert_eq!(rig.selected(), [] as [String; 0]);
    rig.press("enter");
    let why = wrong("There is no file called nothing like it.txt");
    assert_eq!((rig.note(), rig.calls()), (Some(why), vec![]));
    // It is selected, so the next letter starts over.
    rig.press("x");
    assert_eq!((rig.name().as_str(), rig.note()), ("x", None));
    assert_eq!(rig.said(), []);
}

#[gpui_kit::test]
fn a_folder_that_is_typed_is_gone_to(cx: &mut TestAppContext) {
    let at = testing::Scratch::new("answer-bar-goto");
    std::fs::create_dir(at.join("in it")).expect("a folder");
    for wants in [ONE, Wants::Save, Wants::Folder] {
        let mut rig = rig(cx, wants);
        let inner = at.join("in it");
        let text = inner.to_str().expect("a path that is text").to_owned();
        rig.disk.folder(&text, vec![]);
        let before = rig.name();
        rig.name_it(&text);
        rig.press("enter");
        rig.settle();
        if wants == Wants::Folder {
            // A folder is what it asks for.
            assert_eq!(rig.calls(), [Call::Give(Answer::Folder(inner))]);
            continue;
        }
        assert_eq!((rig.place(), rig.calls()), (text, vec![]), "{wants:?}");
        // What was typed is done with, and the file to save has its name again.
        assert_eq!(rig.name(), before, "{wants:?}");
    }
}

#[gpui_kit::test]
fn a_file_is_saved_under_the_name_in_the_box(cx: &mut TestAppContext) {
    let mut rig = rig_with(cx, Wants::Save, false, |asked| asked.name = "Untitled.txt".into());
    rig.bar
        .update_in(&mut rig.visual, |bar, window, cx| bar.focus_name(window, cx));
    // Its extension stays when something is typed.
    let range = rig.input().read_with(&rig.visual, |input, _| input.selected_range());
    assert_eq!(range, 0..8);
    // A file that is selected lends its name, until something else is done.
    rig.select(&["notes.txt"]);
    assert_eq!(rig.name(), "notes.txt");
    rig.select(&[]);
    assert_eq!(rig.name(), "Untitled.txt");
    rig.select(&["notes.txt"]);
    rig.go("C:\\a\\Old");
    assert_eq!(rig.name(), "Untitled.txt");
    // A folder isn't a name for it.
    rig.go(AT);
    rig.select(&["Old"]);
    assert_eq!(rig.name(), "Untitled.txt");
    // A name that is typed stays, wherever it is saved.
    rig.name_it("mine");
    assert_eq!(rig.selected(), [] as [String; 0]);
    let real = testing::Scratch::new("answer-bar-save");
    let folder = rig.go_to_real(&real);
    rig.click("answer");
    let save = SaveAs {
        path: folder.join("mine"),
        exactly: false,
        taken: None,
    };
    assert_eq!(rig.calls(), [Call::Give(Answer::Save(save))]);
    // Recent has it under the name it gets: the dialog can give it the extension of the kind chosen.
    assert_eq!(rig.given(), [folder.join("mine"), folder.join("mine.txt")]);
    let folder = Some(folder);
    assert_eq!(rig.said(), [AnswerBarEvent::Done(Done::Answered { folder })]);
}

#[gpui_kit::test]
fn a_name_that_cant_be_is_refused(cx: &mut TestAppContext) {
    let mut rig = rig(cx, Wants::Save);
    assert!(rig.can_press());
    rig.name_it("what?.txt");
    rig.press("enter");
    let why = wrong("A file can't be called what?.txt");
    assert_eq!((rig.note(), rig.calls()), (Some(why), vec![]));
    rig.name_it(" ");
    assert!(!rig.can_press());
    // There is no folder to save in.
    rig.name_it("mine.txt");
    rig.act(|e, cx| e.navigate(Location::parse(""), NavOptions::default(), cx));
    rig.click("answer");
    let why = wrong("A file can't be saved here: choose a folder first");
    assert_eq!((rig.note(), rig.calls()), (Some(why), vec![]));
}

/// Saves over `report.txt`, which is there.
fn over(taken: bool) -> Call {
    Call::Give(Answer::Save(SaveAs {
        path: at("report.txt"),
        exactly: true,
        taken: taken.then(|| at("report.txt")),
    }))
}

#[gpui_kit::test]
fn a_file_is_only_replaced_when_the_person_says_so(cx: &mut TestAppContext) {
    let mut rig = rig_with(cx, Wants::Save, false, |asked| asked.name = "report".into());
    assert_eq!(rig.note(), Some(quiet("A file with this name is here already")));
    rig.select(&["report.txt"]);
    let height = |rig: &mut Rig| testing::bounds_of(&mut rig.visual, "answer-bar").size.height;
    let high = height(&mut rig);
    let ask = |rig: &mut Rig| {
        rig.dialog.then([Outcome::Replaces]);
        rig.act(|e, cx| e.open_selection(0, cx));
        assert_eq!(rig.calls(), [over(true)]);
        let question = testing::by_id(&mut rig.visual, "answer-question");
        assert_eq!(question.label(), Some("Replace report.txt?"));
        let facts = question.description().unwrap_or_default().to_owned();
        assert!(facts.starts_with("a · 2.0 KB · "), "{facts}");
    };
    ask(&mut rig);
    // The list over it stays where it is, with the file selected.
    assert_eq!(
        (height(&mut rig), rig.selected()),
        (high, vec!["report.txt".to_owned()])
    );
    // The keyboard starts where nothing is lost.
    rig.press("enter");
    assert_eq!(rig.calls(), [Call::Replace(false)]);
    assert!(!testing::has_id(&mut rig.visual, "answer-question"));
    let focused = |rig: &mut Rig| {
        let input = rig.input();
        rig.visual
            .update(|window, cx| input.read(cx).focus_handle(cx).is_focused(window))
    };
    assert!(focused(&mut rig));
    ask(&mut rig);
    rig.press("escape");
    assert_eq!((rig.calls(), rig.said()), (vec![Call::Replace(false)], vec![]));
    // Anything else that is done in the list is a No as well.
    ask(&mut rig);
    rig.select(&["notes.txt"]);
    assert_eq!(
        (rig.calls(), rig.name().as_str()),
        (vec![Call::Replace(false)], "notes.txt")
    );
    rig.select(&["report.txt"]);
    ask(&mut rig);
    rig.click("answer-replace");
    assert_eq!((rig.calls(), rig.said()), (vec![Call::Replace(true)], answered()));
}

#[gpui_kit::test]
fn both_files_are_kept_under_the_next_free_name(cx: &mut TestAppContext) {
    let mut rig = rig(cx, Wants::Save);
    rig.select(&["report.txt"]);
    rig.dialog.then([Outcome::Replaces]);
    rig.click("answer");
    rig.click("answer-both");
    let beside = Call::Give(Answer::Save(SaveAs {
        path: at("report (2).txt"),
        exactly: true,
        taken: None,
    }));
    assert_eq!(rig.calls(), [over(true), Call::Replace(false), beside]);
    assert_eq!(rig.said(), answered());
}

/// Chooses the line `name` of the kinds.
fn choose_kind(rig: &mut Rig, pick: kinds::Pick) {
    let list = rig.bar.read_with(&rig.visual, |bar, _| bar.kinds.list.clone());
    list.update_in(&mut rig.visual, |list, window, cx| {
        list.set_selected_value(&pick, window, cx);
        cx.emit(SelectEvent::Confirm(Some(pick)));
    });
    rig.settle();
}

#[gpui_kit::test]
fn the_list_shows_the_kind_that_is_chosen(cx: &mut TestAppContext) {
    let mut rig = rig(cx, ONE);
    assert_eq!(rig.listed(), ["Old", "notes.txt", "report.txt"]);
    rig.select(&["notes.txt"]);
    choose_kind(&mut rig, kinds::Pick::Kind(1));
    // What isn't listed any more isn't chosen either.
    assert_eq!(
        (rig.listed(), rig.name().as_str()),
        (vec!["Old".into(), "photo.png".into()], "")
    );
    assert!(!rig.can_press());
    assert_eq!(rig.calls(), [Call::ChooseKind(1, String::new())]);
    // "All files" is Glint's own, so the dialog isn't told.
    choose_kind(&mut rig, kinds::Pick::Every);
    assert_eq!(rig.listed(), ["Old", "notes.txt", "photo.png", "report.txt"]);
    assert_eq!(rig.calls(), []);
    // A pattern is one more kind.
    rig.name_it("*.p*");
    rig.press("enter");
    assert_eq!(
        (rig.listed(), rig.name().as_str()),
        (vec!["Old".into(), "photo.png".into()], "")
    );
    let kind = testing::element(&mut rig.visual, "Kind of file").expect("the kinds");
    assert_eq!(kind.value(), Some("*.p*"));
    assert_eq!(rig.said(), []);
}

#[gpui_kit::test]
fn the_kind_of_a_file_to_save_gives_it_its_extension(cx: &mut TestAppContext) {
    let mut rig = rig(cx, Wants::Save);
    rig.select(&["notes.txt"]);
    choose_kind(&mut rig, kinds::Pick::Kind(1));
    // The name that is the file's own, not the one that was selected.
    assert_eq!(rig.calls(), [Call::ChooseKind(1, "report.txt".into())]);
    assert_eq!(
        (rig.name().as_str(), rig.listed()),
        ("report.kind1", vec!["Old".into(), "photo.png".into()])
    );
    // Two in a row are both told, and the button waits for them.
    let real = testing::Scratch::new("answer-bar-kinds");
    let folder = rig.go_to_real(&real);
    let list = rig.bar.read_with(&rig.visual, |bar, _| bar.kinds.list.clone());
    for pick in [kinds::Pick::Kind(0), kinds::Pick::Kind(1)] {
        list.update(&mut rig.visual, |_, cx| cx.emit(SelectEvent::Confirm(Some(pick))));
    }
    rig.bar.update_in(&mut rig.visual, AnswerBar::press);
    rig.settle();
    let save = Call::Give(Answer::Save(SaveAs {
        path: folder.join("report.kind1"),
        exactly: false,
        taken: None,
    }));
    let told = [
        Call::ChooseKind(0, "report.kind1".into()),
        Call::ChooseKind(1, "report.kind0".into()),
        save,
    ];
    assert_eq!(rig.calls(), told);
}

#[gpui_kit::test]
fn a_folder_left_empty_by_the_kind_can_show_every_file(cx: &mut TestAppContext) {
    let every = |rig: &mut Rig| {
        rig.act(Explorer::ask_for_every_kind);
        assert_eq!(rig.listed(), ["Old", "notes.txt", "photo.png", "report.txt"]);
    };
    // The dialog has such a kind of its own.
    let mut open = rig_with(cx, ONE, false, |asked| {
        asked.kinds.push(FileKind::read("Everything (*.*)"));
    });
    every(&mut open);
    assert_eq!(open.calls(), [Call::ChooseKind(2, String::new())]);
    drop(open);
    // The kind of a file that is saved stays what it is.
    let mut save = rig_with(cx, Wants::Save, false, |asked| {
        asked.kinds.push(FileKind::read("Everything (*.*)"));
    });
    every(&mut save);
    assert_eq!((save.calls(), save.name().as_str()), (vec![], "report.txt"));
}

#[gpui_kit::test]
fn a_folder_is_chosen_by_selecting_it_or_being_in_it(cx: &mut TestAppContext) {
    let mut rig = rig(cx, Wants::Folder);
    // No file is in the way, and the box says what the button takes.
    assert_eq!(rig.listed(), ["Old"]);
    let hint = rig.bar.read_with(&rig.visual, |bar, _| bar.naming.hint().clone());
    assert_eq!((rig.name().as_str(), hint.as_ref()), ("", "a"));
    rig.click("answer");
    assert_eq!(rig.calls(), [Call::Give(Answer::Folder(AT.into()))]);
    // Recent lists files.
    assert_eq!(rig.given(), [] as [PathBuf; 0]);
    assert_eq!(rig.said(), answered());
}

#[gpui_kit::test]
fn a_folder_that_is_selected_is_the_one_chosen(cx: &mut TestAppContext) {
    let mut rig = rig(cx, Wants::Folder);
    rig.select(&["Old"]);
    assert_eq!(rig.name(), "Old");
    rig.click("answer");
    assert_eq!(rig.calls(), [Call::Give(Answer::Folder(at("Old")))]);
    let folder = Some(at("Old"));
    assert_eq!(rig.said(), [AnswerBarEvent::Done(Done::Answered { folder })]);
}

#[gpui_kit::test]
fn a_place_that_is_no_folder_isnt_chosen(cx: &mut TestAppContext) {
    let mut rig = rig(cx, Wants::Folder);
    rig.act(|e, cx| e.navigate(Location::parse(""), NavOptions::default(), cx));
    assert!(!rig.can_press());
    rig.name_it("Old");
    rig.press("enter");
    let why = wrong("This place isn't a folder that Paint can use");
    assert_eq!((rig.note(), rig.calls()), (Some(why), vec![]));
}

fn control(window: isize, kind: ControlKind) -> Control {
    Control {
        window: Hwnd::from_raw(window),
        kind,
        enabled: true,
    }
}

/// The controls of a program, as a dialog can have them, with the field holding `text`.
fn controls(text: &str) -> Vec<Group> {
    let choice = |window, label: &str, on| Choice {
        window: Hwnd::from_raw(window),
        label: label.into(),
        on,
    };
    vec![
        Group {
            name: "&Encoding:".into(),
            controls: vec![control(
                1,
                ControlKind::List {
                    lines: vec!["ANSI".into(), "UTF-8".into()],
                    chosen: Some(1),
                },
            )],
        },
        Group {
            name: "".into(),
            controls: vec![
                control(
                    2,
                    ControlKind::Check {
                        label: "&Read only".into(),
                        on: false,
                    },
                ),
                control(3, ControlKind::Button { label: "T&ools".into() }),
                control(
                    4,
                    ControlKind::Options(vec![choice(5, "Page", true), choice(6, "Selection", false)]),
                ),
                control(7, ControlKind::Field { text: text.into() }),
                control(8, ControlKind::Words("Saved as it is".into())),
            ],
        },
    ]
}

#[gpui_kit::test]
fn the_programs_own_controls_are_used_in_its_dialog(cx: &mut TestAppContext) {
    let mut rig = rig_with(cx, Wants::Save, false, |asked| asked.controls = controls("Me"));
    rig.dialog.set_controls(controls("Me"));
    for name in ["Encoding:", "Read only", "Tools", "Options", "Text"] {
        assert!(testing::has(&mut rig.visual, name), "{name}");
    }
    rig.click("answer-control-2");
    rig.click("answer-control-3");
    testing::click_label(&mut rig.visual, "Selection");
    rig.settle();
    let pressed = |window| Call::Use(Use::Press(Hwnd::from_raw(window)));
    assert_eq!(rig.calls(), [pressed(2), pressed(3), pressed(6)]);
    // The program gives the file another extension when its list says another format.
    rig.dialog.set_renames("report.utf8");
    let list = rig.bar.read_with(&rig.visual, |bar, _| bar.controls.list(0));
    list.update(&mut rig.visual, |_, cx| cx.emit(SelectEvent::Confirm(Some(0))));
    rig.settle();
    assert_eq!(rig.calls(), [Call::Use(Use::Choose(Hwnd::from_raw(1), 0))]);
    assert_eq!(rig.name(), "report.utf8");
    // What is typed into its field gets there before the answer does.
    let real = testing::Scratch::new("answer-bar-controls");
    rig.go_to_real(&real);
    let field = rig.bar.read_with(&rig.visual, |bar, _| bar.controls.field(0));
    testing::type_into(&mut rig.visual, &field, "You");
    assert_eq!(rig.calls(), []);
    rig.press("enter");
    let calls = rig.calls();
    let wrote = Call::Use(Use::Write(Hwnd::from_raw(7), "You".into()));
    assert_eq!(calls.first(), Some(&wrote));
    assert!(matches!(calls.last(), Some(Call::Give(_))), "{calls:?}");
}

#[gpui_kit::test]
fn a_control_that_only_windows_can_show_leads_there(cx: &mut TestAppContext) {
    let menu = || {
        vec![Group {
            name: "".into(),
            controls: vec![control(9, ControlKind::Other)],
        }]
    };
    let mut rig = rig_with(cx, ONE, false, |asked| asked.controls = menu());
    rig.click("answer-in-windows");
    assert_eq!(rig.said(), [AnswerBarEvent::Done(Done::Left { always: false })]);
    drop(rig);
    let mut plain = rig_with(cx, ONE, false, |asked| asked.controls = controls(""));
    assert!(testing::has(&mut plain.visual, "Read only"));
    assert!(!testing::has(&mut plain.visual, "More in Windows' dialog"));
}

#[gpui_kit::test]
fn what_is_typed_into_a_field_is_written_when_it_is_left(cx: &mut TestAppContext) {
    let mut rig = rig_with(cx, ONE, false, |asked| asked.controls = controls(""));
    rig.dialog.set_controls(controls("You"));
    let field = rig.bar.read_with(&rig.visual, |bar, _| bar.controls.field(0));
    testing::type_into(&mut rig.visual, &field, "You");
    rig.bar
        .update_in(&mut rig.visual, |bar, window, cx| bar.focus_name(window, cx));
    testing::frames(&mut rig.visual);
    rig.settle();
    let wrote = Call::Use(Use::Write(Hwnd::from_raw(7), "You".into()));
    assert_eq!(rig.calls(), [wrote]);
    // The controls that came back are the same ones.
    let same = rig.bar.read_with(&rig.visual, |bar, _| bar.controls.field(0));
    assert_eq!(same, field);
}

#[gpui_kit::test]
fn what_the_program_says_first_is_waited_for(cx: &mut TestAppContext) {
    let mut rig = rig(cx, ONE);
    rig.select(&["report.txt"]);
    rig.dialog.then([Outcome::Says]);
    rig.click("answer");
    let mut heard = files(&["report.txt"]);
    heard.push(Call::HeardOut);
    assert_eq!((rig.calls(), rig.said()), (heard, answered()));
}

#[gpui_kit::test]
fn a_dialog_that_stays_says_so_or_is_followed(cx: &mut TestAppContext) {
    let mut rig = rig(cx, ONE);
    rig.select(&["report.txt"]);
    // Its program didn't want the file.
    rig.dialog.then([Outcome::Stays]);
    rig.click("answer");
    let why = wrong("Paint didn't take it");
    assert_eq!((rig.note(), rig.said()), (Some(why), vec![]));
    assert!(rig.can_press());
    // It went somewhere.
    rig.dialog.set_stands(Some(Stands {
        name: String::new(),
        folder: Some(at("Old")),
    }));
    rig.dialog.then([Outcome::Stays]);
    rig.click("answer");
    assert_eq!((rig.place().as_str(), rig.note()), ("C:\\a\\Old", None));
    // It has gone in the meantime, with what it was given.
    rig.dialog.set_stands(None);
    rig.dialog.then([Outcome::Stays]);
    rig.go(AT);
    rig.select(&["report.txt"]);
    rig.click("answer");
    assert_eq!(rig.said(), answered());
}

#[gpui_kit::test]
fn a_dialog_can_be_left_to_windows(cx: &mut TestAppContext) {
    let mut rig = rig(cx, ONE);
    let left = |always| AnswerBarEvent::Done(Done::Left { always });
    for (row, event) in [
        ("Use Windows' dialog this time", left(false)),
        ("Always use Windows' dialog in Paint", left(true)),
        ("Settings for file dialogs", AnswerBarEvent::Settings),
    ] {
        rig.click("answer-more");
        // Over its button, at the foot of the window.
        let button = testing::bounds_of(&mut rig.visual, "answer-more");
        let at = rig.bar.read_with(&rig.visual, |bar, _| {
            bar.more.menu().map(crate::components::menus::OpenMenu::at)
        });
        assert!(at.is_some_and(|at| at.y < button.top()), "{at:?} {button:?}");
        testing::choose(&mut rig.visual, row);
        rig.settle();
        assert_eq!(rig.said(), [event], "{row}");
    }
    assert_eq!(rig.calls(), []);
}

#[gpui_kit::test]
fn the_keys_of_a_dialog_work_in_the_strip(cx: &mut TestAppContext) {
    let mut rig = rig_with(cx, ONE, false, |asked| asked.button = Label::read("&Open"));
    rig.select(&["report.txt"]);
    for other in ["o", "alt-shift-o", "alt-s"] {
        assert!(!rig.takes(other, None), "{other}");
    }
    assert!(rig.takes("alt-o", None));
    assert_eq!((rig.calls(), rig.said()), (files(&["report.txt"]), answered()));
    rig.bar
        .update_in(&mut rig.visual, |bar, window, cx| bar.focus_name(window, cx));
    rig.press("down");
    assert_eq!(rig.said(), [AnswerBarEvent::FocusFiles]);
}

#[gpui_kit::test]
fn the_main_buttons_letter_is_the_one_that_the_keyboard_types(cx: &mut TestAppContext) {
    let mut rig = rig_with(cx, ONE, false, |asked| asked.button = Label::read("&فتح"));
    rig.select(&["report.txt"]);
    // The letter is on the key that a Latin layout has T on.
    assert!(!rig.takes("alt-t", Some("غ")));
    assert!(rig.takes("alt-t", Some("ف")));
    assert_eq!(rig.calls(), files(&["report.txt"]));
}

#[gpui_kit::test]
fn what_was_typed_before_the_window_came_goes_first(cx: &mut TestAppContext) {
    let caret = |rig: &Rig| rig.input().read_with(&rig.visual, |input, _| input.selected_range());
    let mut rig = rig_with(cx, Wants::Save, false, |asked| asked.button = Label::read("&Save"));
    // The name that the dialog came with is no news, and stays selected.
    rig.bar
        .update_in(&mut rig.visual, |bar, window, cx| bar.focus_name(window, cx));
    rig.typed_before("report.txt");
    assert_eq!((rig.name().as_str(), caret(&rig)), ("report.txt", 0..6));
    rig.typed_before("tri.txt");
    assert_eq!((rig.name().as_str(), caret(&rig)), ("tri.txt", 3..3));
    rig.press("p");
    assert_eq!(rig.name(), "trip.txt");
}

#[gpui_kit::test]
fn what_is_typed_while_the_window_comes_is_one_name_and_finds_its_row(cx: &mut TestAppContext) {
    let mut rig = rig(cx, ONE);
    rig.name_it("p");
    rig.typed_before("re");
    assert_eq!(
        (rig.name().as_str(), rig.selected()),
        ("report.txt", vec!["report.txt".to_owned()])
    );
    // A row that was chosen is the answer, whatever was typed before.
    rig.select(&["notes.txt"]);
    rig.typed_before("pho");
    assert_eq!(rig.name(), "notes.txt");
}

#[gpui_kit::test]
fn the_window_waits_for_a_copy_once_the_dialog_is_done_with(cx: &mut TestAppContext) {
    let mut rig = rig(cx, ONE);
    rig.select(&["report.txt"]);
    let lines = testing::bounds_of(&mut rig.visual, "answer-bar").size.height;
    rig.bar.update(&mut rig.visual, AnswerBar::wait_to_close);
    let words = testing::by_id(&mut rig.visual, "answer-closing");
    assert_eq!(words.label(), Some("Closing once the file operation finishes…"));
    assert_eq!(testing::bounds_of(&mut rig.visual, "answer-bar").size.height, lines);
    // There is nothing left to answer.
    rig.bar.update_in(&mut rig.visual, AnswerBar::press);
    rig.act(|e, cx| e.open_selection(0, cx));
    assert_eq!((rig.calls(), rig.said()), (vec![], vec![]));
    // Whoever doesn't want to wait is asked by the window.
    rig.bar.update_in(&mut rig.visual, AnswerBar::give_up);
    assert_eq!(rig.said(), [AnswerBarEvent::Done(Done::Cancelled)]);
}

#[gpui_kit::test]
fn what_the_dialog_says_after_it_is_done_with_changes_nothing(cx: &mut TestAppContext) {
    let mut rig = rig(cx, ONE);
    rig.dialog.then([Outcome::Stays]);
    // The file is on its way to the dialog when the window is told that the dialog is done with.
    let report = at("report.txt");
    rig.bar.update_in(&mut rig.visual, |bar, window, cx| {
        bar.choose(vec![report], window, cx);
        bar.wait_to_close(cx);
    });
    rig.settle();
    assert_eq!(rig.calls(), files(&["report.txt"]));
    assert!(testing::has_id(&mut rig.visual, "answer-closing"));
}

#[gpui_kit::test]
fn closing_the_window_cancels_the_dialog_from_any_step(cx: &mut TestAppContext) {
    let mut rig = rig(cx, ONE);
    rig.bar.update(&mut rig.visual, AnswerBar::wait_to_close);
    rig.bar.update(&mut rig.visual, AnswerBar::cancel);
    // The window cancels the dialog itself, as it closes.
    assert_eq!(
        (rig.calls(), rig.said()),
        (vec![], vec![AnswerBarEvent::Done(Done::Cancelled)])
    );
}

#[gpui_kit::test]
fn the_bar_names_the_program_and_what_it_calls_its_dialog(cx: &mut TestAppContext) {
    let _lock = testing::lock();
    cx.update(testing::init);
    let dialog = Arc::new(FakeDialog::default());
    let mut asked = asked_with(&dialog, Wants::Save);
    asked.title = "Save As".to_owned();
    let (mut visual, _) = testing::open_window(cx, |window, cx| cx.new(|cx| Asking::new(&asked, window, cx)));
    visual.run_until_parked();
    assert!(testing::has(&mut visual, "Save As"));
    // A dialog that its program gave no title is called what it is.
    asked.title.clear();
    let titles: Vec<String> = [Wants::Save, ONE, Wants::Folder]
        .into_iter()
        .map(|wants| title_of(&Asked { wants, ..asked.clone() }).to_string())
        .collect();
    assert_eq!(titles, ["Save", "Open", "Select a folder"]);
}

#[gpui_kit::test]
fn escape_cancels_the_dialog(cx: &mut TestAppContext) {
    let mut rig = rig(cx, Wants::Save);
    rig.bar
        .update_in(&mut rig.visual, |bar, window, cx| bar.focus_name(window, cx));
    assert!(!glint_kit::testing::passes_on(&mut rig.visual, "escape"));
    let cancelled = AnswerBarEvent::Done(Done::Cancelled);
    assert_eq!((rig.said(), rig.calls()), (vec![cancelled.clone()], vec![]));
    rig.click("answer-cancel");
    assert_eq!(rig.said(), [cancelled]);
}

#[gpui_kit::test]
fn the_strip_reads_from_the_right_in_arabic(cx: &mut TestAppContext) {
    for rtl in [false, true] {
        let mut rig = rig_with(cx, Wants::Save, rtl, |asked| asked.controls = controls("Me"));
        let mut left = |id| testing::bounds_of(&mut rig.visual, id).left();
        let (new, cancel, main) = (left("answer-new-folder"), left("answer-cancel"), left("answer"));
        let kind = left("answer-kind");
        if rtl {
            assert!(main < cancel && cancel < new, "{main:?} {cancel:?} {new:?}");
            assert!(kind < px(300.), "{kind:?}");
        } else {
            assert!(new < cancel && cancel < main, "{new:?} {cancel:?} {main:?}");
            assert!(kind > px(700.), "{kind:?}");
        }
    }
}
