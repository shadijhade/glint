//! Windows' own dialogs, read and answered from another thread ([`testing`]).

use super::testing::{Browse, Folder, From, Staged, answered, shown_by, used, wait};
use super::tree::is_named_whole;
use super::*;
use crate::dialogs::{FileType, Pick};
use crate::shell::ShellItem;
use std::path::{Path, PathBuf};
use windows::Win32::UI::Shell::{FileSaveDialog, IFileDialog, IFileDialogCustomize};
use windows::core::{Interface as _, h};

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

/// What the address bar ends with once the dialog shows `folder`.
fn shows(dialog: &FileDialog, folder: &Path) -> bool {
    dialog
        .address()
        .is_some_and(|address| address.to_str().unwrap().ends_with(folder.to_str().unwrap()))
}

#[test]
fn a_window_that_is_no_dialog_box_is_told_at_once() {
    assert_eq!(look(Hwnd::from_raw(0)), Look::Other);
    assert_eq!(FileDialog::at(Hwnd::from_raw(0)), None);
}

#[test]
fn a_save_dialog_is_read_and_answered() {
    let folder = Folder::new("save");
    let pick = Pick::Save {
        file_name: OsStr::new("report.txt"),
        types: TYPES,
        default_extension: Some("txt"),
    };
    let saved = answered(pick, &folder.0, |dialog| {
        assert_eq!(dialog.asks(), Asks::Save);
        assert_eq!(dialog.title(), "A test of Glint");
        assert!(!dialog.button().is_empty());
        let shown = shown_by(&dialog);
        assert_eq!(dialog.name().unwrap(), *shown("report.txt"));
        let kinds = dialog.kinds().unwrap();
        assert_eq!(kinds.len(), 2);
        assert!(kinds[0].to_str().unwrap().starts_with("Text"), "{kinds:?}");
        assert_eq!(dialog.kind().unwrap(), Some(0));
        assert_eq!(dialog.controls().unwrap(), []);
        wait("the folder", || shows(&dialog, &folder.0).then_some(()));
        // Another kind gives the name its extension.
        dialog.choose_kind(1).unwrap();
        assert_eq!(dialog.kind().unwrap(), Some(1));
        wait("the new extension", || {
            (dialog.name().unwrap() == *shown("report.png")).then_some(())
        });
        dialog.choose_kind(0).unwrap();
        // Over a file that is there: Windows asks, and No leaves the dialog as it was.
        dialog.set_name(folder.0.join("one.txt").as_os_str()).unwrap();
        for yes in [false, true] {
            assert_eq!(dialog.question(), None);
            dialog.accept().unwrap();
            let question = wait("the question", || dialog.question());
            wait("its buttons", || question.is_yes_or_no().then_some(()));
            wait("it", || question.is_shown().then_some(()));
            question.answer(yes).unwrap();
            wait("its end", || (!question.window().is_window()).then_some(()));
        }
    });
    assert_eq!(saved, [folder.0.join("one.txt")]);
}

#[test]
fn an_open_dialog_takes_one_file_or_several() {
    let folder = Folder::new("open");
    let files = |multiple| Pick::Files { multiple, types: TYPES };
    let one = answered(files(false), &folder.0, |dialog| {
        assert_eq!(dialog.asks(), Asks::Open);
        assert_eq!(dialog.kinds().unwrap().len(), 2);
        assert!(!wait("its answer", || dialog.takes_several().ok()));
        // A file that isn't there: the dialog says so in a box with one button, and stays.
        dialog.set_name(OsStr::new("gone.txt")).unwrap();
        dialog.accept().unwrap();
        let said = wait("what it says", || dialog.question().filter(|said| said.is_shown()));
        assert!(!said.is_yes_or_no());
        press_button(said.window(), IDOK.0).unwrap();
        wait("its end", || (!said.window().is_window()).then_some(()));
        dialog.set_name(folder.0.join("one.txt").as_os_str()).unwrap();
        dialog.accept().unwrap();
    });
    assert_eq!(one, [folder.0.join("one.txt")]);
    let both = [folder.0.join("one.txt"), folder.0.join("two, too.txt")];
    let several = answered(files(true), &folder.0, |dialog| {
        assert!(wait("its answer", || dialog.takes_several().ok()));
        let names = format!("\"{}\" \"{}\"", both[0].display(), both[1].display());
        dialog.set_name(OsStr::new(&names)).unwrap();
        dialog.accept().unwrap();
    });
    assert_eq!(several, both);
    assert_eq!(
        answered(files(false), &folder.0, |dialog| dialog.cancel().unwrap()),
        [] as [PathBuf; 0]
    );
}

#[test]
fn an_open_dialog_takes_more_names_than_its_box_lets_a_person_type() {
    let folder = Folder::new("many");
    let names: Vec<String> = (0..60).map(|n| format!("picture {n:02}.txt")).collect();
    for name in &names {
        std::fs::write(folder.0.join(name), name).unwrap();
    }
    let all: Vec<PathBuf> = names.iter().map(|name| folder.0.join(name)).collect();
    let pick = Pick::Files {
        multiple: true,
        types: TYPES,
    };
    let opened = answered(pick, &folder.0, |dialog| {
        wait("the folder", || shows(&dialog, &folder.0).then_some(()));
        let quoted: Vec<String> = names.iter().map(|name| format!("\"{name}\"")).collect();
        dialog.set_name(OsStr::new(&quoted.join(" "))).unwrap();
        dialog.accept().unwrap();
    });
    assert_eq!(opened, all);
}

#[test]
fn a_folder_dialog_goes_to_the_folder_named_and_then_takes_it() {
    let folder = Folder::new("folder");
    let inner = folder.0.join("in it");
    let chosen = answered(Pick::Folders { multiple: false }, &folder.0, |dialog| {
        assert_eq!(dialog.asks(), Asks::Folder);
        assert_eq!(dialog.kinds().unwrap(), [] as [OsString; 0]);
        dialog.set_name(inner.as_os_str()).unwrap();
        dialog.accept().unwrap();
        wait("the folder", || shows(&dialog, &inner).then_some(()));
        // With no name, the folder it shows is the answer.
        dialog.set_name(OsStr::new("")).unwrap();
        dialog.accept().unwrap();
    });
    assert_eq!(chosen, [inner]);
}

#[test]
fn a_hidden_dialog_is_shown_again_as_it_was() {
    let folder = Folder::new("hidden");
    let none = answered(Pick::Folders { multiple: false }, &folder.0, |dialog| {
        let window = dialog.window();
        window.set_faded(true).unwrap();
        window.set_mark("GlintTest", Some(7)).unwrap();
        assert_eq!(window.mark("GlintTest"), Some(7));
        assert!(window.is_visible(), "it works on");
        window.set_faded(false).unwrap();
        window.set_mark("GlintTest", None).unwrap();
        assert_eq!(window.mark("GlintTest"), None);
        dialog.cancel().unwrap();
    });
    assert_eq!(none, [] as [PathBuf; 0]);
}

/// A program's dialog with a control of each kind, and what the list, the box and the options were when the dialog had
/// gone.
fn with_controls() -> (u32, bool, u32) {
    crate::com::sta();
    let dialog: IFileDialog = create_instance(&FileSaveDialog).unwrap();
    let theirs: IFileDialogCustomize = dialog.cast().unwrap();
    // SAFETY: methods of the dialog made above, with literals for texts.
    unsafe {
        theirs.StartVisualGroup(1, h!("Encoding:")).unwrap();
        theirs.AddComboBox(2).unwrap();
        theirs.AddControlItem(2, 1, h!("ANSI")).unwrap();
        theirs.AddControlItem(2, 2, h!("UTF-8")).unwrap();
        theirs.SetSelectedControlItem(2, 2).unwrap();
        theirs.EndVisualGroup().unwrap();
        theirs.AddCheckButton(3, h!("Embed the fonts"), true).unwrap();
        theirs.AddPushButton(4, h!("Options...")).unwrap();
        theirs.AddEditBox(5, h!("a note")).unwrap();
        theirs.AddText(6, h!("Some words")).unwrap();
        theirs.AddRadioButtonList(7).unwrap();
        theirs.AddControlItem(7, 1, h!("Whole page")).unwrap();
        theirs.AddControlItem(7, 2, h!("Selection")).unwrap();
        theirs.SetSelectedControlItem(7, 1).unwrap();
        theirs.AddMenu(8, h!("Tools")).unwrap();
        // Cancelled, which keeps what the controls were.
        assert!(dialog.Show(None).is_err());
        (
            theirs.GetSelectedControlItem(2).unwrap(),
            theirs.GetCheckButtonState(3).unwrap().as_bool(),
            theirs.GetSelectedControlItem(7).unwrap(),
        )
    }
}

#[test]
fn the_controls_of_a_program_are_read_and_used() {
    let at_the_end = used(with_controls, |dialog| {
        // They come a moment after the dialog.
        let groups = wait("the program's controls", || {
            let groups = dialog.controls().unwrap();
            Some(groups).filter(|groups| groups.len() == 7)
        });
        assert_eq!(groups[0].name, "Encoding:");
        assert!(groups[1..].iter().all(|group| group.name.is_empty()), "{groups:?}");
        let controls: Vec<&Control> = groups.iter().flat_map(|group| &group.controls).collect();
        assert!(controls.iter().all(|control| control.enabled));
        let [list, check, button, field, words, options, menu] = controls[..] else {
            panic!("{controls:?}");
        };
        assert_eq!(
            list.kind,
            ControlKind::List {
                lines: vec!["ANSI".into(), "UTF-8".into()],
                chosen: Some(1),
            }
        );
        let check_is = |on| ControlKind::Check {
            label: "Embed the fonts".into(),
            on,
        };
        assert_eq!(check.kind, check_is(true));
        assert_eq!(
            button.kind,
            ControlKind::Button {
                label: "Options...".into()
            }
        );
        assert_eq!(field.kind, ControlKind::Field { text: "a note".into() });
        assert_eq!(words.kind, ControlKind::Words("Some words".into()));
        assert_eq!(menu.kind, ControlKind::Other);
        let ControlKind::Options(options) = &options.kind else {
            panic!("{options:?}");
        };
        let said: Vec<_> = options.iter().map(|option| (option.label.clone(), option.on)).collect();
        assert_eq!(said, [("Whole page".into(), true), ("Selection".into(), false)]);

        choose(list.window, 0).unwrap();
        press(check.window).unwrap();
        press(options[1].window).unwrap();
        write(field.window, OsStr::new("my own")).unwrap();
        wait("the box", || {
            (control(check.window)?.kind == check_is(false)).then_some(())
        });
        wait("the option", || is_on(options[1].window).then_some(()));
        assert_eq!(
            control(field.window).unwrap().kind,
            ControlKind::Field { text: "my own".into() }
        );
        dialog.cancel().unwrap();
    });
    assert_eq!(at_the_end, (1, false, 2));
}

/// A dialog box that is seen, whatever it is.
#[derive(Clone, Copy)]
struct Seen(Hwnd);

impl Staged for Seen {
    fn at(window: Hwnd) -> Option<Self> {
        (is_dialog_box(window) && window.is_visible()).then_some(Self(window))
    }

    fn settle(&self) {}

    fn window(&self) -> Hwnd {
        self.0
    }

    fn question(&self) -> Option<Question> {
        None
    }
}

#[test]
fn a_tree_dialog_is_told_and_read() {
    for newer in [false, true] {
        let browse = Browse {
            newer,
            with_box: true,
            ..Browse::default()
        };
        let chosen = browse.answered(|dialog| {
            assert_eq!(look(dialog.window()), Look::TreeDialog);
            assert_eq!(FileDialog::at(dialog.window()), None);
            assert!(!dialog.title().is_empty());
            assert!(!dialog.button().is_empty());
            let words = dialog.words().expect("what the program wrote");
            assert_eq!(words.kind, ControlKind::Words("A test of Glint".into()));
            // The newer make fills its tree a moment after it is seen.
            assert_eq!(wait("its tree", || dialog.root().ok().flatten()), Root::Desktop);
            assert_eq!(dialog.question(), None);
            dialog.cancel().unwrap();
        });
        assert_eq!(chosen, None, "newer: {newer}");
    }
}

#[test]
fn a_tree_dialog_takes_a_folder_typed_into_its_box() {
    let folder = Folder::new("tree");
    // The longest path it reads.
    let longest = folder.0.join("a".repeat(258 - folder.0.as_os_str().len()));
    std::fs::create_dir(&longest).unwrap();
    assert_eq!(longest.as_os_str().len(), 259);
    let asked = [(false, true), (true, true), (true, false)];
    for (newer, with_box) in asked {
        for (from, wanted) in [
            (From::Desktop, folder.0.join("in it")),
            (From::Desktop, longest.clone()),
            (From::ThisPc, folder.0.join("in it")),
        ] {
            let browse = Browse { newer, with_box, from };
            let chosen = browse.answered(|dialog| {
                wait("its tree", || dialog.root().ok().flatten());
                assert!(dialog.set_folder(&wanted).unwrap());
                dialog.accept().unwrap();
            });
            assert_eq!(
                chosen.as_deref(),
                Some(wanted.as_path()),
                "newer: {newer}, box: {with_box}, from: {from:?}"
            );
        }
    }
}

#[test]
fn a_tree_dialog_is_not_given_what_it_could_not_find() {
    let folder = Folder::new("tree-takes");
    assert!(TreeDialog::takes(Root::Desktop, &folder.0) && TreeDialog::takes(Root::ThisPc, &folder.0));
    let refused = [
        folder.0.join("not there"),
        folder.0.join("one.txt"),
        PathBuf::from("in it"),
        PathBuf::from(format!("{}in it", std::path::MAIN_SEPARATOR)),
        PathBuf::from(format!(r"\\?\{}", folder.0.display())),
    ];
    for path in &refused {
        assert!(!TreeDialog::takes(Root::Desktop, path), "{}", path.display());
    }
    // Other computers are in a tree that begins at the desktop, and in none that begins at This PC.
    let shared = Path::new(r"\\computer\share\folder");
    assert!(is_named_whole(Root::Desktop, shared) && !is_named_whole(Root::ThisPc, shared));
    // One unit more than it reads. Windows makes a folder that deep only when asked by its long name.
    let long = folder.0.join("a".repeat(259 - folder.0.as_os_str().len()));
    std::fs::create_dir(format!(r"\\?\{}", long.display())).unwrap();
    assert!(!TreeDialog::takes(Root::Desktop, &long));
    let browse = Browse {
        newer: true,
        ..Browse::default()
    };
    let chosen = browse.answered(|dialog| {
        wait("its tree", || dialog.root().ok().flatten());
        assert!(!dialog.set_folder(&refused[0]).unwrap());
        dialog.cancel().unwrap();
    });
    assert_eq!(chosen, None);
}

#[test]
fn a_tree_dialog_of_the_older_make_has_no_box_unless_its_program_asked() {
    let chosen = Browse::default().shown(|Seen(window)| {
        assert_eq!(look(window), Look::Untold);
        assert_eq!(TreeDialog::at(window), None);
        press_button(window, IDCANCEL.0).unwrap();
    });
    assert_eq!(chosen, None);
}

#[test]
fn a_tree_dialog_says_where_its_tree_begins() {
    let folder = Folder::new("tree-root");
    crate::com::mta();
    // A folder that is called what This PC is called.
    let this_pc = ShellItem::from_path(Path::new("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"))
        .unwrap()
        .name()
        .expect("what This PC is called");
    let namesake = folder.0.join(this_pc);
    std::fs::create_dir_all(namesake.join("in it")).unwrap();
    for newer in [false, true] {
        let begins = |from: From<'_>| {
            let mut root = None;
            let browse = Browse {
                newer,
                with_box: true,
                from,
            };
            let chosen = browse.answered(|dialog| {
                // Long enough for its tree to fill: one that begins at the desktop says so in a third of that.
                std::thread::sleep(Duration::from_millis(300));
                root = dialog.root().unwrap();
                // Nothing is typed into one that begins anywhere else.
                assert_eq!(dialog.set_folder(&folder.0.join("in it")).unwrap(), root.is_some());
                dialog.cancel().unwrap();
            });
            assert_eq!(chosen, None);
            root
        };
        assert_eq!(begins(From::Desktop), Some(Root::Desktop), "newer: {newer}");
        assert_eq!(begins(From::ThisPc), Some(Root::ThisPc), "newer: {newer}");
        assert_eq!(begins(From::Folder(&folder.0)), None, "newer: {newer}");
        assert_eq!(begins(From::Folder(&namesake)), None, "newer: {newer}");
    }
}
