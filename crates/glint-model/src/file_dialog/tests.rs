use super::*;

fn names(kind: &FileKind) -> (&str, Vec<&str>) {
    (&kind.name, kind.patterns.iter().map(String::as_str).collect())
}

#[test]
fn a_line_of_the_box_is_a_name_and_the_patterns_in_its_last_brackets() {
    let read = |text: &str| FileKind::read(text);
    assert_eq!(
        names(&read("JPEG image (*.jpg;*.JPEG)")),
        ("JPEG image", vec!["*.jpg", "*.jpeg"])
    );
    assert_eq!(
        names(&read("Pictures (2026) (*.png, *.gif)")),
        ("Pictures (2026)", vec!["*.png", "*.gif"])
    );
    // Windows hides extensions, so it leaves the patterns out.
    assert_eq!(names(&read("JPEG image")), ("JPEG image", vec![]));
    assert_eq!(names(&read("Word 97 (old)")), ("Word 97 (old)", vec![]));
    assert_eq!(names(&read("*.log;*.txt")), ("*.log;*.txt", vec!["*.log", "*.txt"]));
    assert_eq!(names(&read("(*.ini)")), ("(*.ini)", vec!["*.ini"]));
    // However "every file" is written, it leaves nothing out.
    for all in ["All files (*.*)", "All files (*)", "Notes and more (*.txt;*.*)"] {
        assert!(read(all).takes_all(), "{all}");
    }
    assert_eq!(read("All files (*.*)").name, "All files");
}

#[test]
fn a_kind_takes_the_names_its_patterns_match() {
    let kind = FileKind::read("Pictures (*.png;*.tar.gz;report-??.txt;ملف*)");
    for taken in ["A.PNG", "b.png.png", "x.tar.gz", "Report-12.TXT", "ملف جديد.docx"] {
        assert!(kind.takes(taken), "{taken}");
    }
    for left in ["a.pngx", "png", "x.gz", "report-1.txt", "report-123.txt", ""] {
        assert!(!kind.takes(left), "{left}");
    }
    assert!(FileKind::default().takes("anything at all"));
    assert_eq!(kind.extensions().collect::<Vec<_>>(), ["png", "tar.gz"]);
}

#[test]
fn stars_back_up_as_far_as_they_must() {
    let matched = |pattern: &str, name: &str| FileKind::typed(pattern).unwrap().takes(name);
    assert!(matched("*a*b", "aXbXaXb"));
    assert!(!matched("*a*b", "aXbXaX"));
    assert!(matched("**", "x"));
    assert!(matched("?*", "x"));
    assert!(!matched("?*", ""));
    // A name made to be slow isn't.
    assert!(!matched(&"*a".repeat(40), &"a".repeat(39)));
    assert!(FileKind::typed("notes.txt").is_none());
}

/// The file system of these tests: `C:\Work` with a few files and a folder in it.
fn there(path: &Path) -> There {
    match path.to_str().unwrap() {
        "C:\\" | "C:\\Work" | "C:\\Work\\Old" | "C:\\Users\\me" | "\\\\nas\\share" => There::Folder,
        "C:\\Work\\a.txt" | "C:\\Work\\b c.txt" | "C:\\Work\\Old\\d.txt" | "C:\\Work\\e" => There::File,
        _ => There::Nothing,
    }
}

/// As the engine makes a typed path whole, as far as these tests need it.
fn whole(path: &str) -> Option<String> {
    let path = path.replace("%HOME%", "C:\\Users\\me").replace('~', "C:\\Users\\me");
    let mut steps: Vec<&str> = Vec::new();
    let (start, rest) = match path.strip_prefix("\\\\") {
        Some(rest) => ("\\\\", rest),
        None => ("", path.as_str()),
    };
    for step in rest.split('\\') {
        match step {
            ".." if steps.len() > 1 => drop(steps.pop()),
            "" | "." | ".." => {}
            step => steps.push(step),
        }
    }
    let end = if steps.len() == 1 && start.is_empty() { "\\" } else { "" };
    // As the engine refuses a path without a name in it.
    (!steps.is_empty()).then(|| format!("{start}{}{end}", steps.join("\\")))
}

fn read_in(folder: Option<&str>, wants: Wants, text: &str) -> Typed {
    let kind = FileKind::read("Text (*.log;*.txt)");
    let asks = Asks {
        wants,
        folder,
        kind: &kind,
    };
    asks.read(text, &whole, &there)
}

const ONE: Wants = Wants::Open { several: false };
const SEVERAL: Wants = Wants::Open { several: true };

fn read(wants: Wants, text: &str) -> Typed {
    read_in(Some("C:\\Work"), wants, text)
}

fn answer(paths: &[&str]) -> Typed {
    Typed::Answer(Answer::Files(paths.iter().map(PathBuf::from).collect()))
}

fn folder(path: &str) -> Typed {
    Typed::Answer(Answer::Folder(path.into()))
}

/// A save at `path`, where `taken` is there already.
fn save(path: &str, taken: Option<&str>) -> Typed {
    Typed::Answer(Answer::Save(SaveAs {
        path: path.into(),
        exactly: false,
        taken: taken.map(PathBuf::from),
    }))
}

fn no_file(name: &str) -> Typed {
    Typed::Refused(Refused::NoFile(name.into()))
}

fn bad_name(name: &str) -> Typed {
    Typed::Refused(Refused::BadName(name.into()))
}

#[test]
fn a_name_is_the_file_in_the_folder_shown() {
    assert_eq!(read(ONE, "  "), Typed::Nothing);
    assert_eq!(read(ONE, " a.txt "), answer(&["C:\\Work\\a.txt"]));
    assert_eq!(read(ONE, "\"b c.txt\""), answer(&["C:\\Work\\b c.txt"]));
    assert_eq!(read(ONE, "Old/d.txt"), answer(&["C:\\Work\\Old\\d.txt"]));
    assert_eq!(read(ONE, "C:\\Work\\Old\\d.txt"), answer(&["C:\\Work\\Old\\d.txt"]));
    assert_eq!(read(ONE, "\\Work\\a.txt"), answer(&["C:\\Work\\a.txt"]));
    // Typed without the extension of the kind chosen, as Windows lets it be.
    assert_eq!(read(ONE, "a"), answer(&["C:\\Work\\a.txt"]));
    assert_eq!(read(ONE, "e"), answer(&["C:\\Work\\e"]));
    assert_eq!(read(ONE, "z.txt"), no_file("z.txt"));
}

#[test]
fn a_folder_typed_is_gone_to_and_a_folder_dialog_takes_it() {
    for (text, folder) in [
        ("Old", "C:\\Work\\Old"),
        ("C:\\Work\\Old\\", "C:\\Work\\Old"),
        ("..", "C:\\"),
        ("C:", "C:\\"),
        ("~", "C:\\Users\\me"),
        ("%HOME%", "C:\\Users\\me"),
        ("\\\\nas\\share", "\\\\nas\\share"),
    ] {
        for wants in [ONE, SEVERAL, Wants::Save] {
            assert_eq!(read(wants, text), Typed::GoTo(folder.into()), "{text} {wants:?}");
        }
    }
    assert_eq!(read(Wants::Folder, "Old"), folder("C:\\Work\\Old"));
    assert_eq!(read(Wants::Folder, "\"C:\\Work\""), folder("C:\\Work"));
    assert_eq!(read(Wants::Folder, "..\\."), Typed::GoTo("C:\\".into()));
    for text in ["a.txt", "Gone"] {
        assert_eq!(
            read(Wants::Folder, text),
            Typed::Refused(Refused::NoFolder(text.into()))
        );
    }
}

#[test]
fn several_files_are_each_in_quotes_and_all_there() {
    let two = "\"a.txt\" \"C:\\Work\\Old\\d\"";
    assert_eq!(read(SEVERAL, two), answer(&["C:\\Work\\a.txt", "C:\\Work\\Old\\d.txt"]));
    assert_eq!(read(ONE, two), Typed::Refused(Refused::OneOnly));
    assert_eq!(read(SEVERAL, "\"a.txt\" \"z.txt\""), no_file("z.txt"));
    assert_eq!(read(SEVERAL, "\"a.txt\" \"Old\""), no_file("Old"));
    // A mark left out: no list, and no name either.
    assert_eq!(read(SEVERAL, "\"a.txt\" b"), no_file("\"a.txt\" b"));
    assert_eq!(read(Wants::Save, "\"a\" \"b\""), bad_name("\"a\" \"b\""));
}

#[test]
fn what_is_written_into_the_name_box_is_read_back() {
    let paths = [PathBuf::from("C:\\Work\\b c.txt"), "C:\\Work\\Old\\d.txt".into()];
    assert_eq!(
        written(&paths),
        OsString::from("\"C:\\Work\\b c.txt\" \"C:\\Work\\Old\\d.txt\"")
    );
    assert_eq!(
        read(SEVERAL, written(&paths).to_str().unwrap()),
        Typed::Answer(Answer::Files(paths.to_vec()))
    );
    assert_eq!(written(&paths[..1]), OsString::from("C:\\Work\\b c.txt"));
}

#[test]
fn a_save_is_a_name_a_file_can_have_in_a_folder_that_is_there() {
    assert_eq!(read(Wants::Save, "new"), save("C:\\Work\\new", None));
    assert_eq!(read(Wants::Save, "Old\\new.txt"), save("C:\\Work\\Old\\new.txt", None));
    assert_eq!(read(Wants::Save, "COMB.txt"), save("C:\\Work\\COMB.txt", None));
    // One that is there is for the dialog to ask about, under the name it gives the file too.
    let there = Some("C:\\Work\\a.txt");
    assert_eq!(read(Wants::Save, "a.txt"), save("C:\\Work\\a.txt", there));
    assert_eq!(read(Wants::Save, "a"), save("C:\\Work\\a", there));
    // In quotes it gets no extension.
    assert_eq!(
        read(Wants::Save, "\"a\""),
        Typed::Answer(Answer::Save(SaveAs {
            path: "C:\\Work\\a".into(),
            exactly: true,
            taken: None,
        }))
    );
    for bad in [
        "a:b",
        "what?",
        "a|b.txt",
        "con",
        "Com3.txt",
        "...",
        "a\tb",
        "https://example.com",
    ] {
        assert_eq!(read(Wants::Save, bad), bad_name(bad), "{bad}");
    }
    assert_eq!(
        read(Wants::Save, "Gone\\new.txt"),
        Typed::Refused(Refused::NoFolder("C:\\Work\\Gone".into()))
    );
    assert_eq!(
        read(Wants::Save, "Gone\\"),
        Typed::Refused(Refused::NoFolder("Gone\\".into()))
    );
}

/// Recent notes what a program was given. Which name a saved file gets is the dialog's and its program's to say.
#[test]
fn the_files_of_an_answer_are_the_ones_opened_and_what_the_saved_one_can_be_named() {
    let kind = FileKind::read("Pictures (*.jpg;*.jpeg)");
    let paths = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
    let opened = paths(&["C:\\Work\\a.txt", "C:\\Work\\b"]);
    assert_eq!(Answer::Files(opened.clone()).files(&kind), opened);
    assert_eq!(Answer::Folder("C:\\Work".into()).files(&kind), paths(&[]));
    assert_eq!(
        Answer::Address("https://example.com/a.txt".into()).files(&kind),
        paths(&[])
    );

    let saved = |path: &str, exactly: bool, taken: Option<&str>, kind: &FileKind| {
        let save = SaveAs {
            path: path.into(),
            exactly,
            taken: taken.map(PathBuf::from),
        };
        Answer::Save(save).files(kind)
    };
    // A name without an extension can get one of the kind's.
    assert_eq!(
        saved("C:\\Work\\new", false, None, &kind),
        paths(&["C:\\Work\\new", "C:\\Work\\new.jpg", "C:\\Work\\new.jpeg"])
    );
    // One that has an extension of the kind isn't given it twice, in any case.
    assert_eq!(
        saved("C:\\Work\\new.JPG", false, None, &kind),
        paths(&["C:\\Work\\new.JPG", "C:\\Work\\new.JPG.jpeg"])
    );
    // In quotes it is the whole name, and a file that is replaced is the one written.
    assert_eq!(saved("C:\\Work\\new", true, None, &kind), paths(&["C:\\Work\\new"]));
    let there = Some("C:\\Work\\new.jpeg");
    assert_eq!(
        saved("C:\\Work\\new", false, there, &kind),
        paths(&["C:\\Work\\new.jpeg"])
    );
    // A kind that takes every file adds nothing, and one of many extensions only its first few.
    assert_eq!(
        saved("C:\\Work\\new", false, None, &FileKind::read("All files (*.*)")),
        paths(&["C:\\Work\\new"])
    );
    let many = FileKind::read("Videos (*.a;*.b;*.c;*.d;*.e;*.f)");
    assert_eq!(saved("C:\\Work\\new", false, None, &many).len(), 5);
}

#[test]
fn a_pattern_shows_only_what_it_matches() {
    let only = |text: &str| match read(ONE, text) {
        Typed::Only(kind) => kind,
        other => panic!("{text}: {other:?}"),
    };
    assert_eq!(names(&only("*.txt;*.md")), ("*.txt;*.md", vec!["*.txt", "*.md"]));
    assert!(only("*.*").takes_all());
    assert!(only("b?c*").takes("b c.txt"));
    assert!(matches!(read(Wants::Save, "*.txt"), Typed::Only(_)));
    assert_eq!(read(ONE, "Old\\*.txt"), bad_name("Old\\*.txt"));
}

#[test]
fn a_web_address_goes_to_the_dialog_as_it_is() {
    let address = "HTTPS://example.com/a?b=*";
    assert_eq!(read(ONE, address), Typed::Answer(Answer::Address(address.into())));
    assert_eq!(read(ONE, "https://"), no_file("https://"));
}

#[test]
fn a_name_alone_needs_a_folder_to_be_in() {
    for wants in [ONE, Wants::Folder, Wants::Save] {
        assert_eq!(read_in(None, wants, "a.txt"), Typed::Refused(Refused::NotHere));
    }
    assert_eq!(read_in(None, ONE, "C:\\Work\\a.txt"), answer(&["C:\\Work\\a.txt"]));
    assert_eq!(read_in(None, Wants::Save, "C:\\Work\\n"), save("C:\\Work\\n", None));
}

#[test]
fn an_answer_is_in_a_folder() {
    let of = |typed: &Typed| match typed {
        Typed::Answer(answer) => answer.folder().map(Path::to_path_buf),
        other => panic!("{other:?}"),
    };
    for typed in [
        answer(&["C:\\Work\\a.txt"]),
        folder("C:\\Work"),
        save("C:\\Work\\n", None),
    ] {
        assert_eq!(of(&typed), Some("C:\\Work".into()));
    }
    assert_eq!(of(&read(ONE, "https://example.com")), None);
}

#[test]
fn a_label_is_read_without_the_mark_of_its_key() {
    let read = |text: &str| {
        let label = Label::read(text);
        (label.text, label.key)
    };
    assert_eq!(read("&Save"), ("Save".into(), Some('s')));
    assert_eq!(read("Select Folder"), ("Select Folder".into(), None));
    assert_eq!(read("Save &as type"), ("Save as type".into(), Some('a')));
    assert_eq!(read("保存(&S)"), ("保存".into(), Some('s')));
    assert_eq!(read("保存(&S)..."), ("保存...".into(), Some('s')));
    assert_eq!(read("Fish && chips"), ("Fish & chips".into(), None));
    assert_eq!(read("Odd &"), ("Odd".into(), None));
    assert_eq!(read(""), (String::new(), None));
}

#[test]
fn the_address_box_says_where_the_dialog_is() {
    let named = [
        Named {
            name: "Documents".into(),
            path: "C:\\Users\\me\\Documents".into(),
        },
        Named {
            name: "My Documents".into(),
            path: "D:\\Old".into(),
        },
        Named {
            name: "文档".into(),
            path: "C:\\Users\\me\\Documents".into(),
        },
    ];
    let at = |text: &str| address(text, &named);
    assert_eq!(at("Address: D:\\Studio").as_deref(), Some("D:\\Studio"));
    assert_eq!(at("Address: D:\\").as_deref(), Some("D:\\"));
    assert_eq!(
        at("Adresse : C:\\Users\\me\\a b").as_deref(),
        Some("C:\\Users\\me\\a b")
    );
    assert_eq!(at("地址：\\\\nas\\share\\x").as_deref(), Some("\\\\nas\\share\\x"));
    assert_eq!(at("Address: Documents").as_deref(), Some("C:\\Users\\me\\Documents"));
    assert_eq!(at("地址: 文档").as_deref(), Some("C:\\Users\\me\\Documents"));
    assert_eq!(at("Address: My Documents").as_deref(), Some("D:\\Old"));
    for unknown in ["Address: Home", "Address: OldDocuments", "", "Address:"] {
        assert_eq!(at(unknown), None, "{unknown}");
    }
}
