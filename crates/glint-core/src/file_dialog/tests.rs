//! Windows' own dialogs, shown on a desktop that nobody sees, and what Glint does with them.

use super::*;
use glint_model::file_dialog::{Answer, Asks, FileKind, Label, Refused, SaveAs, Typed, Wants};
use glint_win::dialogs::{FileType, Pick};
use glint_win::file_dialog::ControlKind;
use glint_win::file_dialog::testing::{Browse, Folder, From, answered, shown_by, wait};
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
        stand_in(window, "app.exe", Duration::from_secs(20), start(says.into()));
        assert_eq!(window.mark(MARK), Some(LEFT));
        let closes = Said::Closes {
            width: 980,
            height: 640,
            preview: true,
        };
        assert_eq!(*heard.lock().unwrap(), [("app.exe".to_owned(), closes)]);
        // One that was left to Windows, and one that another Glint has: no window comes in its place.
        let nothing = |_| -> io::Result<Child> { panic!("nothing is started") };
        stand_in(window, "app.exe", SHOWN_WITHIN, nothing);
        window.set_mark(MARK, None).unwrap();
        let other = NamedMutex::create(&taken_name(window)).unwrap();
        stand_in(window, "app.exe", SHOWN_WITHIN, nothing);
        assert_eq!(window.mark(MARK), None);
        drop(other);
        // One that says nothing in time is stopped.
        let since = Instant::now();
        let mut started = 0;
        let slow = start(format!("{A_SECOND}& {A_SECOND}& {A_SECOND}"));
        stand_in(window, "app.exe", Duration::from_millis(50), |of| {
            started += 1;
            slow(of)
        });
        assert!(since.elapsed() < Duration::from_secs(2), "{:?}", since.elapsed());
        assert_eq!(window.mark(MARK), Some(LEFT));
        // One that can't be started.
        window.set_mark(MARK, None).unwrap();
        stand_in(window, "app.exe", SHOWN_WITHIN, |_| {
            started += 1;
            Err(io::ErrorKind::NotFound.into())
        });
        assert_eq!((window.mark(MARK), started), (Some(LEFT), 2));
        assert_eq!(watching().stand_ins, [] as [u32; 0]);
        dialog.cancel().unwrap();
    });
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
