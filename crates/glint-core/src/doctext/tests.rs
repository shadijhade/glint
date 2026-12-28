#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
use super::formats::unescape_url;
use super::search::{counted_by_place, text_match};
use super::walk::{glob, is_document, walk};
use super::*;
use crate::TextSearch;
use crate::text_search::{SEARCH_TEST, next_ticket};
use glint_model::cut::Cut;
use glint_model::paths::into_text;
use glint_model::store::MatchOptions;
use std::io::Write;
use std::sync::mpsc;

/// Why a document couldn't be read, where someone reads it (the PDF preview's notice), is said in the interface's
/// language. Windows' words and a reader's go in as they were given.
#[test]
fn why_a_document_was_not_read_is_said_in_the_interfaces_language() {
    use glint_model::i18n::{Language, speaking};
    let said = speaking(Language::Pseudo, || {
        [Error::TooBig.to_string(), WorkerError::Ended.to_string()]
    });
    for text in said {
        assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
    }
    let windows = io::Error::other("Access is denied.");
    assert_eq!(
        speaking(Language::Pseudo, || Error::Io(windows).to_string()),
        "Access is denied."
    );
}

pub(crate) fn zip(path: &Path, files: &[(&str, &str)]) {
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, body) in files {
        z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(body.as_bytes()).unwrap();
    }
    z.finish().unwrap();
}

fn pairs(lines: &[(&str, &str)]) -> Lines {
    lines.iter().map(|(l, t)| (l.to_string(), t.to_string())).collect()
}

#[test]
fn reads_word_powerpoint_opendocument_and_epub() {
    let dir = std::env::temp_dir().join(format!("glint-doctext-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let read = |name: &str| read(&dir.join(name));

    zip(
        &dir.join("a.docx"),
        &[(
            "word/document.xml",
            r#"<w:document xmlns:w="w"><w:body><w:p><w:r><w:t>Hello</w:t></w:r><w:r><w:tab/><w:t xml:space="preserve"> brave &amp; </w:t></w:r><w:r><w:t>new world</w:t></w:r></w:p><w:p/><w:tbl><w:tr><w:tc><w:p><w:r><w:t>In a table</w:t></w:r></w:p></w:tc></w:tr></w:tbl></w:body></w:document>"#,
        )],
    );
    assert_eq!(
        read("a.docx").unwrap(),
        pairs(&[("¶ 1", "Hello brave & new world"), ("¶ 2", "In a table")])
    );

    zip(
        &dir.join("b.pptx"),
        &[
            (
                "ppt/slides/slide10.xml",
                r#"<p:sld xmlns:a="a" xmlns:p="p"><a:p><a:r><a:t>Tenth</a:t></a:r></a:p></p:sld>"#,
            ),
            (
                "ppt/slides/slide2.xml",
                r#"<p:sld xmlns:a="a" xmlns:p="p"><a:p><a:r><a:t>Second </a:t></a:r><a:r><a:t>slide</a:t></a:r></a:p></p:sld>"#,
            ),
        ],
    );
    assert_eq!(
        read("b.pptx").unwrap(),
        pairs(&[("slide 2", "Second slide"), ("slide 10", "Tenth")]),
        "in the slides' order, not the zip's"
    );

    zip(
        &dir.join("c.odt"),
        &[(
            "content.xml",
            r#"<office:document-content xmlns:text="t" xmlns:office="o"><office:body><text:h>Title</text:h><text:p>Some <text:span>styled</text:span><text:s/>text</text:p></office:body></office:document-content>"#,
        )],
    );
    assert_eq!(
        read("c.odt").unwrap(),
        pairs(&[("¶ 1", "Title"), ("¶ 2", "Some styled text")])
    );

    zip(
        &dir.join("d.odp"),
        &[(
            "content.xml",
            r#"<office:document-content xmlns:draw="d" xmlns:text="t"><draw:page><text:p>One</text:p></draw:page><draw:page><text:p>Two</text:p></draw:page></office:document-content>"#,
        )],
    );
    assert_eq!(read("d.odp").unwrap(), pairs(&[("slide 1", "One"), ("slide 2", "Two")]));

    zip(
        &dir.join("e.epub"),
        &[
            (
                "META-INF/container.xml",
                r#"<container><rootfiles><rootfile full-path="OEBPS/book.opf"/></rootfiles></container>"#,
            ),
            (
                "OEBPS/book.opf",
                r#"<package><manifest><item id="c1" href="one.xhtml"/><item id="c2" href="Chapter%20two.xhtml#top"/></manifest><spine><itemref idref="c2"/><itemref idref="c1"/></spine></package>"#,
            ),
            (
                "OEBPS/one.xhtml",
                "<html><body><p>Chapter one&#8217;s text</p></body></html>",
            ),
            (
                "OEBPS/Chapter two.xhtml",
                "<html><body><h1>Prologue</h1><p>It&nbsp;begins.<br/>Again.</p></body></html>",
            ),
        ],
    );
    assert_eq!(
        read("e.epub").unwrap(),
        pairs(&[
            ("chapter 1", "Prologue"),
            ("chapter 1", "It begins. Again."),
            ("chapter 2", "Chapter one’s text")
        ])
    );

    assert!(matches!(read("missing.pdf"), Err(Error::Io(_))));
    std::fs::write(dir.join("broken.docx"), b"not a zip").unwrap();
    assert!(matches!(read("broken.docx"), Err(Error::Zip(_))));
    std::fs::write(dir.join("blank.docx"), b"").unwrap();
    assert_eq!(
        read("blank.docx").unwrap(),
        pairs(&[]),
        "Office's New menu makes empty files: no text, not unreadable"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Office writes a text box twice, the second time for older versions of it.
#[test]
fn the_words_in_a_text_box_are_found_once() {
    let dir = std::env::temp_dir().join(format!("glint-text-box-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let text_box = "<w:txbxContent><w:p><w:r><w:t>In a box</w:t></w:r></w:p></w:txbxContent>";
    let body = format!(
        "<w:p><w:r><mc:AlternateContent><mc:Choice>{text_box}</mc:Choice><mc:Fallback><w:pict>{text_box}</w:pict></mc:Fallback>
            </mc:AlternateContent></w:r></w:p><w:p><w:r><w:t>After it</w:t></w:r></w:p>"
    );
    let path = dir.join("a.docx");
    zip(
        &path,
        &[(
            "word/document.xml",
            &format!("<w:document><w:body>{body}</w:body></w:document>"),
        )],
    );
    assert_eq!(read(&path).unwrap(), pairs(&[("¶ 1", "In a box"), ("¶ 2", "After it")]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn matches_as_ripgrep_would() {
    let search = |query: &str, case_sensitive, whole_word, regex| TextSearch {
        query: query.into(),
        matching: MatchOptions {
            case_sensitive,
            whole_word,
            regex,
        },
        ..TextSearch::default()
    };
    assert!(
        pattern(&search("glint", false, false, false))
            .unwrap()
            .is_match("GLINT rocks"),
        "smart case: lowercase ignores case"
    );
    assert!(
        !pattern(&search("Glint", false, false, false))
            .unwrap()
            .is_match("glint"),
        "an uppercase letter matches exactly"
    );
    assert!(!pattern(&search("glint", true, false, false)).unwrap().is_match("Glint"));
    let dot = pattern(&search("a.b", false, false, false)).unwrap();
    assert!(
        dot.is_match("a.b") && !dot.is_match("axb"),
        "a literal unless a regular expression"
    );
    assert!(!pattern(&search("cat", false, true, false)).unwrap().is_match("concat"));
    assert!(
        pattern(&search("c.t|dog", false, true, true))
            .unwrap()
            .is_match("the dog")
    );
    assert!(pattern(&search("[", false, false, true)).is_err());

    let found = text_match(Path::new(r"C:\d\a.pdf"), 7, "p. 2", "find é here", &[(5, 7)]);
    assert_eq!(
        found,
        crate::TextMatch {
            path: r"C:\d\a.pdf".into(),
            text: Some("find é here\n".into()),
            line_number: Some(7),
            hits: vec![(5, 7)],
            first: Some(5..7),
            label: Some("p. 2".into())
        }
    );
    assert_eq!(found.text.as_deref().unwrap().cut(5..7), "é");
    let lines = pairs(&[("p. 1", "a"), ("p. 1", "b"), ("p. 2", "c"), ("p. 2", "")]);
    let counted = [(1, "p. 1", "a"), (2, "p. 1", "b"), (1, "p. 2", "c"), (2, "p. 2", "")];
    assert_eq!(counted_by_place(&lines).collect::<Vec<_>>(), counted);
    // A text file's line has no label: the window shows its number.
    let plain = text_match(Path::new(r"C:\d\a.txt"), 3, "", "the needle", &[(4, 10)]);
    assert_eq!((plain.label, plain.line_number), (None, Some(3)));
    assert_eq!(plain.first, Some(4..10));
}

#[test]
fn a_label_says_where_in_its_document_a_line_stands() {
    let row = |sheet| Place::Row { sheet, row: 40 };
    for (label, place) in [
        ("p. 12", Place::Page(12)),
        ("slide 2", Place::Slide(2)),
        ("¶ 7", Place::Paragraph(7)),
        ("chapter 3", Place::Chapter(3)),
        ("line 5", Place::Line(5)),
        ("Sales, row 40", row("Sales")),
        // Sheets with such names.
        ("Q1, row 2, row 40", row("Q1, row 2")),
        ("p. 3, row 40", row("p. 3")),
    ] {
        assert_eq!(Place::of(label), Some(place));
        assert_eq!(place.to_string(), label);
    }
    assert_eq!(["", "3", "p. x", "page 3", "Sales, row x"].map(Place::of), [None; 5]);
}

/// A sheet's row is searched as one line, without its empty cells.
#[test]
fn a_place_in_the_line_of_a_sheets_row_is_in_one_of_its_cells() {
    let cells = ["pen", "", "é 10", "red"];
    let found = |place: std::ops::Range<usize>| cell_in(cells, &place);
    assert_eq!(found(0..3), Some((0, 0..3)));
    assert_eq!(found(5..7), Some((2, 0..2)));
    assert_eq!(found(8..10), Some((2, 3..5)));
    assert_eq!(found(12..15), Some((3, 0..3)));
    assert_eq!(found(3..5), None, "what is between two cells is in none");
    assert_eq!(found(15..16), None);
    // One that goes on into the next cell ends past its own.
    assert_eq!(found(1..7), Some((0, 1..7)));
}

#[test]
fn long_lines_are_cut_and_exclusions_match_names() {
    let parts = cut("p. 1".into(), "word ".repeat(1000).trim().to_string());
    assert!(
        parts.len() >= 3
            && parts
                .iter()
                .all(|(l, t)| l == "p. 1" && t.len() <= MAX_LINE && !t.ends_with(' '))
    );
    let wide = cut("¶ 1".into(), "é".repeat(1500));
    assert!(
        wide.len() == 2 && wide.iter().all(|(_, t)| t.len() <= MAX_LINE),
        "cut between characters"
    );

    let (plain, pictures) = (kinds(false), kinds(true));
    assert!(
        is_document("Report.PDF", &plain)
            && is_document("a.b.xlsx", &plain)
            && !is_document("~$Report.docx", &plain)
            && !is_document("pdf", &plain)
            && !is_document("notes.txt", &plain)
    );
    assert!(
        !is_document("scan.png", &plain) && is_document("scan.PNG", &pictures) && !is_document("notes.txt", &pictures),
        "pictures with OCR only"
    );
    assert!(glob("node_modules", "Node_Modules"));
    assert!(glob("*.pdf", "Report.PDF") && !glob("*.pdf", "report.pdf.bak"));
    assert!(glob("img_????.jpg", "IMG_0042.jpg") && !glob("img_????.jpg", "IMG_42.jpg"));
    assert!(glob("*a*b*c*", "xxAyyBzzC") && !glob("*a*b*c*", "xxCyyBzzA"));
    assert!(glob("*", "") && !glob("a", ""));
    assert_eq!(unescape_url("Chapter%201%2Fend.xhtml"), "Chapter 1/end.xhtml");
    assert_eq!(unescape_url("100%.xhtml"), "100%.xhtml");
}

#[test]
fn walks_to_documents_only() {
    let _alone = SEARCH_TEST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = std::env::temp_dir().join(format!("glint-docwalk-{}", std::process::id()));
    for folder in ["sub", "node_modules", ".hidden"] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
    }
    for file in [
        "a.pdf",
        "sub/b.DOCX",
        "sub/notes.txt",
        "sub/~$b.docx",
        "node_modules/c.pdf",
        ".hidden/d.pdf",
        "skip.xlsx",
    ] {
        std::fs::write(dir.join(file), b"x").unwrap();
    }
    let request = |hidden, everything| TextSearch {
        exclusions: vec!["node_modules".into(), "*.pdf".into(), "skip.xlsx".into()],
        hidden,
        everything,
        documents: kinds(false),
        ..TextSearch::default()
    };
    let found = |hidden, everything| {
        let (tx, rx) = mpsc::sync_channel(64);
        walk(&[into_text(&dir)], &request(hidden, everything), next_ticket(), &tx);
        drop(tx);
        let mut names: Vec<String> = rx
            .iter()
            .map(|p| p.strip_prefix(&dir).unwrap().to_string_lossy().replace('\\', "/"))
            .collect();
        names.sort();
        names
    };
    assert_eq!(
        found(false, false),
        ["a.pdf", "sub/b.DOCX"],
        "*.pdf doesn't hide documents; the folder, the exact name and Office's owner file do"
    );
    assert_eq!(
        found(true, false),
        [".hidden/d.pdf", "a.pdf", "sub/b.DOCX"],
        "hidden items are shown, and the exclusions still hold"
    );
    assert_eq!(
        found(false, true),
        [
            ".hidden/d.pdf",
            "a.pdf",
            "node_modules/c.pdf",
            "skip.xlsx",
            "sub/b.DOCX"
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn documents_whose_names_differ_only_in_an_unpaired_surrogate_are_kept_apart() {
    let dir = std::env::temp_dir().join(format!("glint-doctext-keys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (first, second) = crate::testing::surrogate_twins(&dir, ".docx");
    assert_ne!(cache::key_of(&first), cache::key_of(&second));
    let _ = std::fs::remove_dir_all(&dir);
}
