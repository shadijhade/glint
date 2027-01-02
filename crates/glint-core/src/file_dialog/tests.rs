//! Windows' own dialogs, shown on a desktop that nobody sees, and what Glint does with them.

use super::*;
use glint_model::file_dialog::{Answer, Asks, FileKind, Label, Refused, SaveAs, Typed, Wants};
use glint_win::dialogs::{FileType, Pick};
use glint_win::file_dialog::testing::{Browse, Folder, From, Old, answered, shown_as, shown_by, wait};
use glint_win::file_dialog::{ControlKind, Group};
use glint_win::window::Show;
use std::ffi::OsStr;
use std::os::windows::process::CommandExt as _;
use std::sync::Arc;

const TYPES: &[FileType<'static>] = &[
    FileType {
        name: "Text",
        pattern: "*.txt",
    },
    FileType {
        name: "Pictures",
        pattern: "*.png;*.gif",
    },
];

/// A dialog that saves a file it calls `name`.
fn save(name: &str) -> Pick<'_> {
    Pick::Save {
        file_name: OsStr::new(name),
        types: TYPES,
        default_extension: Some("txt"),
    }
}

#[test]
fn what_a_program_asks_for_is_read_from_its_dialog() {
    let at = Folder::new("asked");
    answered(save("report.txt"), &at.0, |dialog| {
        let name = shown_by(&dialog)("report.txt");
        let asked = Asked::read(dialog.window()).expect("the dialog is laid out");
        assert_eq!(asked.window, dialog.window());
        let stands = asked.dialog.stands().expect("it is there");
        assert_eq!((&stands.name, &stands.folder), (&name, &asked.folder));
        assert_eq!((asked.wants, asked.title.as_str()), (Wants::Save, "A test of Glint"));
        assert_eq!((&asked.name, asked.kind), (&name, Some(0)));
        assert_ne!(asked.button, Label::default());
        assert!(!asked.button.text.contains('&'), "{:?}", asked.button);
        assert_eq!(asked.folder.as_deref(), Some(at.0.as_path()));
        assert_eq!(asked.program, std::env::current_exe().ok());
        assert_eq!(asked.controls, []);
        let [text, pictures] = &asked.kinds[..] else {
            panic!("{:?}", asked.kinds);
        };
        assert_eq!((text.name.as_str(), pictures.name.as_str()), ("Text", "Pictures"));
        dialog.cancel().unwrap();
    });
    let several = Pick::Files {
        multiple: true,
        types: &[],
    };
    answered(several, &at.0, |dialog| {
        let asked = Asked::read(dialog.window()).expect("the dialog is laid out");
        assert_eq!(asked.wants, Wants::Open { several: true });
        assert_eq!((asked.kinds, asked.kind), (Vec::<FileKind>::new(), None));
        dialog.cancel().unwrap();
    });
    assert!(Asked::read(Hwnd::from_raw(0)).is_none());
}

/// Where to save: at `path`, where `taken` is there already.
fn save_at(path: PathBuf, taken: Option<PathBuf>) -> Answer {
    Answer::Save(SaveAs {
        path,
        exactly: false,
        taken,
    })
}

#[test]
fn a_file_is_replaced_once_the_person_says_so() {
    let at = Folder::new("replace");
    let there = at.0.join("one.txt");
    let saved = answered(save("report.txt"), &at.0, |dialog| {
        for yes in [false, true] {
            // Typed without the extension that the dialog gives it.
            let asked = dialog.give(&save_at(at.0.join("one"), Some(there.clone())));
            assert_eq!(asked.unwrap(), Outcome::Replaces);
            let after = if yes { Outcome::Closed } else { Outcome::Stays };
            assert_eq!(dialog.replace(yes).unwrap(), after);
        }
    });
    assert_eq!(saved, [there]);
}

#[test]
fn a_name_in_quotes_is_saved_as_it_is() {
    let at = Folder::new("exactly");
    let path = at.0.join("no extension");
    let saved = answered(save("report.txt"), &at.0, |dialog| {
        let answer = Answer::Save(SaveAs {
            path: path.clone(),
            exactly: true,
            taken: None,
        });
        assert_eq!(dialog.give(&answer).unwrap(), Outcome::Closed);
    });
    assert_eq!(saved, [path]);
}

#[test]
fn the_name_beside_a_file_is_the_first_that_is_free() {
    let at = Folder::new("beside");
    let name = |path: Option<PathBuf>| path.and_then(|path| Some(path.file_name()?.to_owned()));
    assert_eq!(name(beside(&at.0.join("one.txt"))), Some("one (2).txt".into()));
    std::fs::write(at.0.join("one (2).txt"), "").unwrap();
    assert_eq!(name(beside(&at.0.join("one.txt"))), Some("one (3).txt".into()));
    assert_eq!(beside(std::path::Path::new("")), None);
}

#[test]
fn a_typed_name_is_looked_up_on_the_disk() {
    let at = Folder::new("read");
    let shown = at.0.to_str().expect("the folder's name is text");
    let kind = FileKind::read("Text (*.txt)");
    let read = |wants, text: &str| {
        read(
            &Asks {
                wants,
                folder: Some(shown),
                kind: &kind,
            },
            text,
        )
    };
    let one = Wants::Open { several: false };
    let files = Typed::Answer(Answer::Files(vec![at.0.join("one.txt")]));
    assert_eq!(read(one, "one"), files);
    assert_eq!(read(one, "in it"), Typed::GoTo(at.0.join("in it")));
    assert_eq!(read(one, "two.txt"), Typed::Refused(Refused::NoFile("two.txt".into())));
    let taken = Some(at.0.join("one.txt"));
    assert_eq!(
        read(Wants::Save, "one"),
        Typed::Answer(save_at(at.0.join("one"), taken))
    );
}

#[test]
fn a_kind_gives_the_name_to_save_under_its_extension() {
    let at = Folder::new("kind");
    let saved = answered(save("report.txt"), &at.0, |dialog| {
        let shown = shown_by(&dialog);
        let name = |index, name: &str| Dialog::choose_kind(&dialog, index, name).unwrap();
        assert_eq!(name(1, "my own.txt"), shown("my own.png"));
        assert_eq!(name(0, "my own.png"), shown("my own.txt"));
        // What the dialog leaves as it is comes back as it is.
        assert_eq!(name(0, "my own.txt"), shown("my own.txt"));
        let new = save_at(at.0.join("my own.txt"), None);
        assert_eq!(dialog.give(&new).unwrap(), Outcome::Closed);
    });
    assert_eq!(saved, [at.0.join("my own.txt")]);
}

#[test]
fn many_files_are_given_by_their_names_from_the_folder_they_are_in() {
    let at = Folder::new("many");
    let files: Vec<PathBuf> = (0..40).map(|n| at.0.join(format!("picture {n:02}.txt"))).collect();
    for file in &files {
        std::fs::write(file, "").unwrap();
    }
    let pick = || Pick::Files {
        multiple: true,
        types: TYPES,
    };
    let elsewhere = at.0.join("in it");
    let opened = answered(pick(), &elsewhere, |dialog| {
        assert_eq!(dialog.give(&Answer::Files(files.clone())).unwrap(), Outcome::Closed);
    });
    assert_eq!(opened, files);
    let few = &files[..3];
    let opened = answered(pick(), &elsewhere, |dialog| {
        assert_eq!(dialog.give(&Answer::Files(few.to_vec())).unwrap(), Outcome::Closed);
    });
    assert_eq!(opened, few);
}

#[test]
fn a_folder_is_the_answer_from_wherever_the_dialog_is() {
    let at = Folder::new("folder");
    for wanted in [at.0.join("in it"), at.0.clone()] {
        let chosen = answered(Pick::Folders { multiple: false }, &at.0, |dialog| {
            assert_eq!(dialog.give(&Answer::Folder(wanted.clone())).unwrap(), Outcome::Closed);
        });
        assert_eq!(chosen, [wanted]);
    }
}

#[test]
fn what_the_dialog_says_itself_stays_on_the_screen() {
    let at = Folder::new("says");
    let pick = Pick::Files {
        multiple: false,
        types: &[],
    };
    answered(pick, &at.0, |dialog| {
        let gone = Answer::Files(vec![at.0.join("gone.txt")]);
        assert_eq!(dialog.give(&gone).unwrap(), Outcome::Says);
        let question = dialog.question().expect("a box in front of the dialog");
        assert!(question.is_shown());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            glint_win::message::post_enter(question.window())
        });
        assert_eq!(dialog.heard_out(), Outcome::Stays);
        assert!(!question.window().is_window(), "heard out once it has gone");
        Dialog::cancel(&dialog);
    });
}

/// Starts a program that runs `script`, in place of the Glint whose window stands in for a dialog.
///
/// # Errors
///
/// When it can't be started.
fn runs(script: &str) -> io::Result<Child> {
    let mut command = Command::new("cmd");
    crate::proc::no_window(&mut command);
    command
        .raw_arg(format!("/d /c {script}"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
}

/// A wait of a little over a second.
const A_SECOND: &str = "ping -n 2 127.0.0.1 >nul";

#[test]
fn a_dialog_is_hidden_while_a_window_stands_in_for_it_and_seen_again_after() {
    let heard = Arc::new(Mutex::new(Vec::new()));
    let hear = heard.clone();
    let app = AppHandle::new(
        move |event| {
            if let Event::FileDialog { program, said } = event {
                hear.lock().unwrap().push((program, said));
            }
        },
        |_| {},
        |_| {},
    );
    watching().started = Some((app, |_| Vec::new()));
    let at = Folder::new("hidden");
    answered(Pick::Folders { multiple: false }, &at.0, |dialog| {
        let window = dialog.window();
        wait("the dialog", || window.is_visible().then_some(()));
        let start = |script: String| {
            move |of| {
                assert_eq!(of, window);
                assert_eq!(window.mark(MARK), Some(std::process::id() as usize), "hidden first");
                runs(&script)
            }
        };
        // It says that its window is up, then what is to be remembered, and ends without an answer.
        let says = concat!(
            r#"echo {"said":"shown"}& echo nothing known& "#,
            r#"echo {"said":"closes","width":980,"height":640,"preview":true}"#
        );
        let told = Look::FileDialog;
        stand_in(window, "app.exe", told, Duration::from_secs(20), start(says.into()));
        assert_eq!(window.mark(MARK), Some(LEFT));
        let closes = Said::Closes {
            width: 980,
            height: 640,
            preview: true,
        };
        assert_eq!(*heard.lock().unwrap(), [("app.exe".to_owned(), closes)]);
        // One that was left to Windows, and one that another Glint has: no window comes in its place.
        let nothing = |_| -> io::Result<Child> { panic!("nothing is started") };
        stand_in(window, "app.exe", told, SHOWN_WITHIN, nothing);
        window.set_mark(MARK, None).unwrap();
        let other = NamedMutex::create(&taken_name(window)).unwrap();
        stand_in(window, "app.exe", told, SHOWN_WITHIN, nothing);
        assert_eq!(window.mark(MARK), None);
        drop(other);
        // One that says nothing in time is stopped.
        let since = Instant::now();
        let mut started = 0;
        let slow = start(format!("{A_SECOND}& {A_SECOND}& {A_SECOND}"));
        stand_in(window, "app.exe", told, Duration::from_millis(50), |of| {
            started += 1;
            slow(of)
        });
        assert!(since.elapsed() < Duration::from_secs(2), "{:?}", since.elapsed());
        assert_eq!(window.mark(MARK), Some(LEFT));
        // One that can't be started.
        window.set_mark(MARK, None).unwrap();
        stand_in(window, "app.exe", told, SHOWN_WITHIN, |_| {
            started += 1;
            Err(io::ErrorKind::NotFound.into())
        });
        assert_eq!((window.mark(MARK), started), (Some(LEFT), 2));
        assert_eq!(watching().stand_ins, [] as [u32; 0]);
        dialog.cancel().unwrap();
    });
}

#[test]
fn a_dialog_that_has_its_answer_is_not_brought_back() {
    let at = Folder::new("has-answer");
    answered(Pick::Folders { multiple: false }, &at.0, |dialog| {
        let window = dialog.window();
        // Windows tells of a dialog a moment before it shows it.
        wait("the dialog", || window.is_visible().then_some(()));
        // It goes from the screen with its answer, and its window is there for a moment still.
        let goes = || {
            window.show(Show::Hidden);
            (!window.is_visible()).then_some(())
        };
        let mut hidden = Hidden::take(window).expect("no other Glint has it");
        assert!(hidden.fade());
        hidden.is_over = true;
        wait("its end on the screen", goes);
        drop(hidden);
        assert!(window.is_faded());
        assert_ne!(window.mark(MARK), Some(LEFT));
        // One that isn't on the screen yet is seen there once it is, when no window of Glint's answers it.
        window.set_mark(MARK, None).unwrap();
        drop(Hidden::take(window).expect("no other Glint has it"));
        assert!(!window.is_faded());
        assert_eq!(window.mark(MARK), Some(LEFT));
        dialog.cancel().unwrap();
    });
}

#[test]
fn the_glint_that_was_started_for_a_dialog_waits_until_it_is_its_own() {
    let at = Folder::new("handed");
    answered(Pick::Folders { multiple: false }, &at.0, |dialog| {
        let window = dialog.window();
        let ours = std::process::id() as usize;
        // Windows' own first process stands for the main Glint here.
        let main = 4;
        // No Glint has marked it: it was named by hand.
        assert!(is_handed_over(window, main));
        // The main Glint has it, and hands it over once it knows that Glint can answer it.
        window.set_mark(MARK, Some(main as usize)).unwrap();
        let since = Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(60));
                window.set_mark(MARK, Some(ours)).unwrap();
            });
            assert!(is_handed_over(window, main));
        });
        assert!(since.elapsed() >= Duration::from_millis(50), "{:?}", since.elapsed());
        // It leaves it to Windows, or another Glint has it.
        window.set_mark(MARK, Some(LEFT)).unwrap();
        assert!(!is_handed_over(window, main));
        window.set_mark(MARK, Some(8)).unwrap();
        assert!(!is_handed_over(window, main));
        window.set_mark(MARK, None).unwrap();
        dialog.cancel().unwrap();
    });
    assert!(!is_handed_over(Hwnd::from_raw(0), 4));
}

#[test]
fn a_dialog_hidden_for_a_glint_that_has_ended_is_found_and_seen_again() {
    let at = Folder::new("forgotten");
    answered(Pick::Folders { multiple: false }, &at.0, |dialog| {
        let window = dialog.window();
        window.set_faded(true).unwrap();
        // One of a Glint that runs: this test's own program.
        window.set_mark(MARK, Some(std::process::id() as usize)).unwrap();
        heal();
        assert_eq!(window.mark(MARK), Some(std::process::id() as usize));
        // Windows' own first process is no Glint.
        window.set_mark(MARK, Some(4)).unwrap();
        heal();
        assert_eq!(window.mark(MARK), Some(LEFT));
        dialog.cancel().unwrap();
    });
}

#[test]
fn the_end_of_a_dialog_is_heard() {
    let at = Folder::new("gone");
    answered(Pick::Folders { multiple: false }, &at.0, |dialog| {
        let (tell, heard) = channel();
        follow(dialog.window(), move |what| tell.send(what).unwrap());
        std::thread::sleep(Duration::from_millis(100));
        dialog.cancel().unwrap();
        wait("its end", || heard.try_iter().find(|what| *what == Heard::Gone));
        assert!(heard.recv().is_err(), "nothing after it");
    });
}

#[test]
fn a_box_is_in_one_threads_hands_at_a_time() {
    let window = Hwnd::from_raw(38);
    let first = InHand::take(window).expect("nobody has it");
    assert!(InHand::take(window).is_none());
    drop(first);
    assert!(InHand::take(window).is_some());
}

#[test]
fn a_tree_of_folders_is_read_and_given_a_folder() {
    let at = Folder::new("tree");
    let wanted = at.0.join("in it");
    // One whose tree begins at This PC takes a folder as one does that has all there is.
    for (newer, from) in [(false, From::Desktop), (true, From::Desktop), (true, From::ThisPc)] {
        // One of the newer make has a box to type into that nobody sees.
        let browse = Browse {
            newer,
            with_box: !newer,
            from,
        };
        let chosen = browse.answered(|dialog| {
            let window = dialog.window();
            assert!(tree::takes_paths(window));
            let asked = Asked::read(window).expect("the dialog is laid out");
            assert_eq!((asked.window, asked.wants), (window, Wants::Folder));
            assert_eq!(
                (asked.name.as_str(), asked.folder.as_deref(), asked.kind),
                ("", None, None)
            );
            assert_ne!(asked.button, Label::default());
            assert!(!asked.title.is_empty() && asked.kinds.is_empty());
            assert_eq!(asked.program, std::env::current_exe().ok());
            let said: Vec<_> = asked.controls.iter().flat_map(|group| &group.controls).collect();
            let [said] = &said[..] else {
                panic!("{:?}", asked.controls);
            };
            assert_eq!(said.kind, ControlKind::Words("A test of Glint".into()));
            assert_eq!(asked.dialog.stands(), Some(Stands::default()));
            // Neither is typed into it: a folder that it couldn't find, and what is no folder.
            let gone = Answer::Folder(at.0.join("gone"));
            assert_eq!(asked.dialog.give(&gone).unwrap(), Outcome::Stays);
            let file = Answer::Files(vec![at.0.join("one.txt")]);
            assert_eq!(asked.dialog.give(&file).unwrap(), Outcome::Stays);
            let folder = Answer::Folder(wanted.clone());
            assert_eq!(asked.dialog.give(&folder).unwrap(), Outcome::Closed);
        });
        assert_eq!(chosen.as_deref(), Some(wanted.as_path()), "newer: {newer}");
    }
}

#[test]
fn a_tree_that_begins_at_a_folder_is_left_to_windows() {
    let at = Folder::new("tree-below");
    let browse = Browse {
        newer: true,
        with_box: false,
        from: From::Folder(&at.0),
    };
    let chosen = browse.answered(|dialog| {
        assert!(!tree::takes_paths(dialog.window()));
        Dialog::cancel(&dialog);
        assert!(!dialog.window().is_visible());
    });
    assert_eq!(chosen, None);
    assert!(!tree::takes_paths(Hwnd::from_raw(0)));
}

#[test]
fn an_old_dialog_is_read_and_given_a_file() {
    let at = Folder::new("old");
    let elsewhere = Folder::new("old-elsewhere");
    let wanted = elsewhere.0.join("two, too.txt");
    let got = Old::default().answered(&at.0, |dialog| {
        let window = dialog.window();
        assert!(old::is_told(window));
        let asked = Asked::read(window).expect("the dialog is laid out");
        assert_eq!((asked.window, asked.wants), (window, Wants::Open { several: false }));
        assert_eq!(
            (asked.title.as_str(), asked.name.as_str(), asked.folder.as_deref()),
            ("A test of Glint", "", Some(at.0.as_path()))
        );
        assert_ne!(asked.button, Label::default());
        assert!(!asked.button.text.contains('&'), "{:?}", asked.button);
        let kinds: Vec<&str> = asked.kinds.iter().map(|kind| kind.name.as_str()).collect();
        assert_eq!((kinds, asked.kind), (vec!["Text", "Pictures", "All"], Some(0)));
        assert_eq!(asked.program, std::env::current_exe().ok());
        assert_eq!(asked.controls, []);
        let stands = Stands {
            name: String::new(),
            folder: Some(at.0.clone()),
        };
        assert_eq!(asked.dialog.stands(), Some(stands));
        // It asks for no folder.
        assert_eq!(
            asked.dialog.give(&Answer::Folder(at.0.clone())).unwrap(),
            Outcome::Stays
        );
        // A file of another folder than the one it shows.
        let file = Answer::Files(vec![wanted.clone()]);
        assert_eq!(asked.dialog.give(&file).unwrap(), Outcome::Closed);
    });
    assert_eq!(got.files, [wanted]);
    assert!(!old::is_told(Hwnd::from_raw(0)));
}

#[test]
fn a_dialog_is_hidden_before_it_is_asked_whether_glint_can_answer_it() {
    let at = Folder::new("old-asked");
    Old::default().answered(&at.0, |dialog| {
        let window = dialog.window();
        let ours = std::process::id() as usize;
        // One that Glint can answer: the other Glint is started for it.
        let mut started = false;
        stand_in(window, "app.exe", Look::OldDialog, Duration::from_secs(20), |of| {
            started = true;
            assert_eq!((of, window.mark(MARK)), (window, Some(ours)));
            runs(r#"echo {"said":"shown"}"#)
        });
        assert!(started);
        assert_eq!(window.mark(MARK), Some(LEFT));
        window.set_mark(MARK, None).unwrap();
        // One whose program wrote its own words on the button. It says so at once, as nobody sees it meanwhile: one
        // that isn't seen yet has 600 ms.
        let button = window.dialog_item(1).expect("its first button");
        button.set_text(OsStr::new("&Import"));
        let since = Instant::now();
        assert!(!old::is_told(window));
        assert!(since.elapsed() < Duration::from_millis(500), "{:?}", since.elapsed());
        // It is seen again and left to Windows, and the Glint that was started for it meanwhile is stopped.
        let since = Instant::now();
        started = false;
        stand_in(window, "app.exe", Look::OldDialog, SHOWN_WITHIN, |_| {
            started = true;
            runs(&format!("{A_SECOND}& {A_SECOND}& {A_SECOND}"))
        });
        assert!(started, "it is started before the dialog says what it is");
        assert!(since.elapsed() < Duration::from_secs(2), "{:?}", since.elapsed());
        assert_eq!(window.mark(MARK), Some(LEFT));
        assert!(window.is_visible());
        assert_eq!(watching().stand_ins, [] as [u32; 0]);
        dialog.cancel().unwrap();
    });
}

#[test]
fn many_files_go_to_an_old_dialog_by_their_names() {
    let at = Folder::new("old-many");
    let mut many: Vec<PathBuf> = (10..35).map(|n| at.0.join(format!("file {n}.txt"))).collect();
    for file in &many {
        std::fs::write(file, "").expect("a file of the test's");
    }
    let several = Old {
        several: true,
        ..Old::default()
    };
    // From a folder inside theirs.
    let inside = at.0.join("in it");
    let mut got = several.answered(&inside, |dialog| {
        let asked = Asked::read(dialog.window()).expect("the dialog is laid out");
        assert_eq!(asked.wants, Wants::Open { several: true });
        assert_eq!(
            asked.dialog.give(&Answer::Files(many.clone())).unwrap(),
            Outcome::Closed
        );
    });
    got.files.sort();
    many.sort();
    assert_eq!(got.files, many);
    several.answered(&inside, |dialog| {
        assert!(old::goes_to(&dialog, &at.0).unwrap());
        assert_eq!(Some(dialog.place().as_os_str()), at.0.file_name());
        // What is no folder leaves it where it was, and it takes whole paths all the same.
        assert!(!old::goes_to(&dialog, &at.0.join("gone")).unwrap());
        assert_eq!(Some(dialog.place().as_os_str()), at.0.file_name());
        Dialog::cancel(&dialog);
        assert!(!dialog.window().is_visible());
    });
}

#[test]
fn an_old_dialog_asks_through_glint_before_a_file_is_replaced() {
    let at = Folder::new("old-save");
    let taken = at.0.join("one.txt");
    let save = Old {
        save: true,
        name: "new.txt",
        extension: Some("txt"),
        ..Old::default()
    };
    let got = save.answered(&at.0, |dialog| {
        let asked = Asked::read(dialog.window()).expect("the dialog is laid out");
        let shown = shown_as(OsStr::new(&asked.name));
        assert_eq!((asked.wants, &asked.name), (Wants::Save, &shown("new.txt")));
        // Another kind gives the name its extension, where the program has the dialog add one.
        assert_eq!(asked.dialog.choose_kind(1, "new.txt").unwrap(), shown("new.png"));
        assert_eq!(asked.dialog.choose_kind(0, "new.png").unwrap(), shown("new.txt"));
        // Over a file that is there, named without its extension: Windows asks, nobody sees its box, and No leaves the
        // dialog as it was.
        let over = save_at(at.0.join("one"), Some(taken.clone()));
        assert_eq!(asked.dialog.give(&over).unwrap(), Outcome::Replaces);
        assert_eq!(asked.dialog.replace(false).unwrap(), Outcome::Stays);
        assert_eq!(
            asked.dialog.stands().map(|stands| stands.folder),
            Some(Some(at.0.clone()))
        );
        assert_eq!(asked.dialog.give(&over).unwrap(), Outcome::Replaces);
        assert_eq!(asked.dialog.replace(true).unwrap(), Outcome::Closed);
    });
    assert_eq!(got.files, [taken]);
}

#[test]
fn a_name_that_is_left_as_its_program_gave_it_is_not_typed_over() {
    glint_win::com::mta();
    let at = Folder::new("kept");
    let kept = |name: &str| SaveAs {
        path: at.0.join(name),
        exactly: false,
        taken: None,
    };
    // A program that has no extension added. The name it gives is saved with the one it has, which the dialog doesn't
    // show where Windows hides extensions, as long as nothing is typed over it.
    let pick = Pick::Save {
        file_name: OsStr::new("report.txt"),
        types: TYPES,
        default_extension: None,
    };
    let saved = answered(pick, &at.0, |dialog| {
        let asked = Asked::read(dialog.window()).expect("the dialog is laid out");
        assert_eq!(asked.folder.as_deref(), Some(at.0.as_path()));
        assert_eq!(
            answer::save_as(&dialog, &kept(&asked.name), true).unwrap(),
            Outcome::Closed
        );
    });
    assert_eq!(saved, [at.0.join("report.txt")]);
    // The same in a dialog of the older look, after one of its program's controls was used.
    let old = Old {
        save: true,
        name: "new.txt",
        with_controls: true,
        ..Old::default()
    };
    let got = old.answered(&at.0, |dialog| {
        let asked = Asked::read(dialog.window()).expect("the dialog is laid out");
        let tick = Use::Press(asked.controls[0].controls[0].window);
        assert_eq!(asked.dialog.uses(&tick, Some(&asked.name)).unwrap(), asked.name);
        assert_eq!(
            answer::save_as(&dialog, &kept(&asked.name), true).unwrap(),
            Outcome::Closed
        );
    });
    assert_eq!(got.files, [at.0.join("new.txt")]);
    // For another folder the dialog is taken there first, and has the name back once it shows it. An extension that
    // is none of the kinds it offers is kept so too.
    let inner = at.0.join("in it");
    let elsewhere = |name: &str, taken: Option<PathBuf>| SaveAs {
        path: inner.join(name),
        exactly: false,
        taken,
    };
    let pick = Pick::Save {
        file_name: OsStr::new("data.tar.gz"),
        types: TYPES,
        default_extension: None,
    };
    let saved = answered(pick, &at.0, |dialog| {
        let asked = Asked::read(dialog.window()).expect("the dialog is laid out");
        let save = elsewhere(&asked.name, None);
        assert_eq!(answer::save_as(&dialog, &save, true).unwrap(), Outcome::Closed);
    });
    assert_eq!(saved, [inner.join("data.tar.gz")]);
    let old = Old {
        save: true,
        name: "new.txt",
        ..Old::default()
    };
    let got = old.answered(&at.0, |dialog| {
        let asked = Asked::read(dialog.window()).expect("the dialog is laid out");
        let save = elsewhere(&asked.name, None);
        assert_eq!(answer::save_as(&dialog, &save, true).unwrap(), Outcome::Closed);
    });
    assert_eq!(got.files, [inner.join("new.txt")]);
    // The dialog asks before it replaces a file of that name there, as it does for one that is typed.
    let there = inner.join("one.txt");
    std::fs::write(&there, "there").expect("a file of the test's");
    let saved = answered(save("one.txt"), &at.0, |dialog| {
        let asked = Asked::read(dialog.window()).expect("the dialog is laid out");
        let save = elsewhere(&asked.name, Some(there.clone()));
        assert_eq!(answer::save_as(&dialog, &save, true).unwrap(), Outcome::Replaces);
        assert_eq!(dialog.replace(true).unwrap(), Outcome::Closed);
    });
    assert_eq!(saved, [there]);
}

#[test]
fn what_a_program_put_in_an_old_dialog_is_used_from_glint() {
    let at = Folder::new("old-controls");
    let asked_for = Old {
        with_controls: true,
        read_only_box: true,
        ..Old::default()
    };
    let got = asked_for.answered(&at.0, |dialog| {
        let asked = Asked::read(dialog.window()).expect("the dialog is laid out");
        let kinds = |groups: &[Group]| -> Vec<ControlKind> {
            groups
                .iter()
                .flat_map(|group| &group.controls)
                .map(|control| control.kind.clone())
                .collect()
        };
        let at_first = kinds(&asked.controls);
        assert_eq!(at_first.len(), 7, "{at_first:?}");
        assert_eq!(at_first[2], ControlKind::Field { text: "typed".into() });
        let window = |index: usize| asked.controls[index].controls[0].window;
        assert_eq!(asked.dialog.uses(&Use::Press(window(0)), None).unwrap(), "");
        asked.dialog.uses(&Use::Choose(window(1), 1), None).unwrap();
        asked
            .dialog
            .uses(&Use::Write(window(2), "my own".into()), None)
            .unwrap();
        asked.dialog.uses(&Use::Press(window(6)), None).unwrap();
        let ticked = |kind: &ControlKind| matches!(kind, ControlKind::Check { on: true, .. });
        let now = wait("the boxes", || {
            let now = kinds(&asked.dialog.controls());
            (ticked(&now[0]) && ticked(&now[6])).then_some(now)
        });
        assert!(matches!(now[1], ControlKind::List { chosen: Some(1), .. }), "{now:?}");
        assert_eq!(now[2], ControlKind::Field { text: "my own".into() });
        let file = Answer::Files(vec![at.0.join("one.txt")]);
        assert_eq!(asked.dialog.give(&file).unwrap(), Outcome::Closed);
    });
    assert_eq!((got.files, got.read_only), (vec![at.0.join("one.txt")], true));
}
