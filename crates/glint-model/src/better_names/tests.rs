use super::*;

const TODAY: &str = "2026-12-23";

/// The ideas for `name` in a folder that has `others` too, each with what it was made from.
fn offered(name: &str, told: &Told, others: &[&str]) -> Vec<(String, Origin)> {
    let is_taken = |other: &str| others.iter().any(|taken| taken.eq_ignore_ascii_case(other));
    ideas(name, false, told, TODAY, is_taken)
        .into_iter()
        .map(|idea| (idea.name, idea.origin))
        .collect()
}

/// The ideas for `name` alone, of a file that says nothing of itself.
fn from_name(name: &str) -> Vec<String> {
    offered(name, &Told::default(), &[])
        .into_iter()
        .map(|(name, _)| name)
        .collect()
}

fn told(names: &[(&str, Origin)]) -> Told {
    Told {
        names: names
            .iter()
            .map(|(text, origin)| ((*text).to_owned(), *origin))
            .collect(),
        taken: None,
    }
}

fn taken(day: &str, time: &str) -> Told {
    Told {
        names: Vec::new(),
        taken: Some((day.to_owned(), time.to_owned())),
    }
}

#[test]
fn a_document_is_called_what_its_title_says() {
    let title = told(&[("Quarterly report: the third", Origin::Text)]);
    assert_eq!(
        offered("scan0042.pdf", &title, &[]),
        [("Quarterly report - the third.pdf".to_owned(), Origin::Text)]
    );
    // It has that name already, in whatever case.
    assert_eq!(offered("quarterly report - The third.pdf", &title, &[]), []);
    // Another file has it.
    assert_eq!(
        offered("scan0042.pdf", &title, &["quarterly report - the third.pdf"]),
        []
    );
    // The title is the name of a file itself.
    let named = told(&[("Annual report.PDF", Origin::Text)]);
    for (name, idea) in [
        ("scan0042.pdf", "Annual report.pdf"),
        ("a.docx", "Annual report.PDF.docx"),
    ] {
        assert_eq!(offered(name, &named, &[]), [(idea.to_owned(), Origin::Text)]);
    }
}

#[test]
fn a_photo_is_called_by_when_it_was_taken() {
    let summer = taken("2026-08-03", "14.03.12");
    for camera in [
        "IMG_1234.JPG",
        "_DSC0042.JPG",
        "P1010001.JPG",
        "PXL_1234.JPG",
        "IMG_E1234.JPG",
        "1234567.JPG",
    ] {
        assert_eq!(
            offered(camera, &summer, &[]),
            [("2026-08-03 14.03.12.JPG".to_owned(), Origin::Taken)],
            "{camera}"
        );
    }
    // A name that somebody gave it stays, with the day before it.
    assert_eq!(
        offered("beach.jpg", &summer, &[]),
        [("2026-08-03 beach.jpg".to_owned(), Origin::Taken)]
    );
    assert_eq!(
        offered("NY 2024.jpg", &summer, &[]),
        [("2026-08-03 NY 2024.jpg".to_owned(), Origin::Taken)]
    );
    for said in [
        "2026-08-03 beach.jpg",
        "beach 20260803.jpg",
        "03.08.2026 beach.jpg",
        "beach 08-03-2026.jpg",
        "beach 3.8.26.jpg",
        "260803 beach.jpg",
    ] {
        assert_eq!(offered(said, &summer, &[]), [], "{said}");
    }
    // With the day it would be longer than a name can be.
    assert_eq!(offered(&format!("{}.jpg", "x".repeat(245)), &summer, &[]), []);
}

#[test]
fn a_cameras_name_has_the_day_in_it() {
    assert_eq!(from_name("IMG_20261223_140312.jpg"), ["2026-12-23 14.03.12.jpg"]);
    assert_eq!(from_name("PXL_20261223_140312345.jpg"), ["2026-12-23 14.03.12.jpg"]);
    assert_eq!(
        from_name("Screenshot 2026-12-23 140312.png"),
        ["2026-12-23 14.03.12.png"]
    );
    assert_eq!(
        from_name("WhatsApp Image 2026-12-23 at 14.03.12.jpeg"),
        ["2026-12-23 14.03.12.jpeg"]
    );
    assert_eq!(from_name("IMG-20261223-WA0003.jpg"), ["2026-12-23 0003.jpg"]);
    // A number is no day, and November has none after its 30th.
    for nothing in ["IMG_1234.jpg", "IMG_20261399_140312.jpg", "IMG_20261131_140312.jpg"] {
        assert_eq!(from_name(nothing), [""; 0], "{nothing}");
    }
}

#[test]
fn a_song_is_called_by_its_tags_the_best_first() {
    let tags = told(&[
        ("AC/DC - Back in Black", Origin::Tags),
        ("06 Back in Black", Origin::Tags),
    ]);
    assert_eq!(
        offered("track06.mp3", &tags, &[]),
        [
            ("AC-DC - Back in Black.mp3".to_owned(), Origin::Tags),
            ("06 Back in Black.mp3".to_owned(), Origin::Tags),
        ]
    );
}

#[test]
fn a_name_is_put_right() {
    assert_eq!(from_name("Annual%20report%202026.pdf"), ["Annual report 2026.pdf"]);
    assert_eq!(from_name("annual_report_2026.pdf"), ["annual report 2026.pdf"]);
    assert_eq!(from_name("annual+report+2026.pdf"), ["annual report 2026.pdf"]);
    assert_eq!(from_name("two  blanks .txt"), ["two blanks.txt"]);
    assert_eq!(from_name("Q3_2024.xlsx"), ["Q3 2024.xlsx"]);
    assert_eq!(from_name("_my_notes_.txt"), ["my notes.txt"]);
    for copy in [
        "plan (1).docx",
        "plan(2).docx",
        "plan - Copy.docx",
        "plan - Copy (3).docx",
        "plan - Kopie.docx",
        "plan — копия.docx",
        "plan - 副本.docx",
        "plan - עותק.docx",
        "plan - نسخة.docx",
    ] {
        assert_eq!(from_name(copy), ["plan.docx"], "{copy}");
    }
    // Nothing is wrong with these.
    for right in [
        "plan.docx",
        "Movie (2010).mkv",
        "C++.pdf",
        "Notepad++.txt",
        "100% wool.txt",
        "hard copy.txt",
        "Final copy 2.docx",
        "report-final.pdf",
        "HR 2024-03-15.docx",
        "...and justice for all.mp3",
        &format!("{}.txt", "a long name of somebody's own ".repeat(5).trim_end()),
    ] {
        assert_eq!(from_name(right), [""; 0], "{right}");
    }
}

#[test]
fn what_programs_look_for_by_its_name_keeps_it() {
    for file in [
        "__init__.py",
        "my_module.py",
        "_config.yml",
        ".gitignore",
        ".env",
        "vcruntime140_1.dll",
        "user_data.db",
        "server_key.pem",
        "glint_0.27.0_x64.zip",
    ] {
        assert_eq!(from_name(file), [""; 0], "{file}");
    }
    for folder in ["node_modules", "__pycache__", ".github", "IMG_20261223_140312"] {
        assert_eq!(ideas(folder, true, &Told::default(), TODAY, |_| false), [], "{folder}");
    }
    // What was added to it goes.
    assert_eq!(from_name("my_module - Copy.py"), ["my_module.py"]);
    assert_eq!(from_name("setup_x64 (1).exe"), ["setup_x64.exe"]);
}

#[test]
fn a_copy_beside_its_original_is_its_next_version_or_its_state_today() {
    assert_eq!(
        offered("plan - Copy.docx", &Told::default(), &["plan.docx"]),
        [
            ("plan v2.docx".to_owned(), Origin::Version),
            ("plan 2026-12-23.docx".to_owned(), Origin::Dated),
        ]
    );
    // macOS writes no dash.
    assert_eq!(
        offered("plan copy 2.docx", &Told::default(), &["plan.docx"])[0].0,
        "plan v2.docx"
    );
    // It goes on from the version there is, past those that are there, in as many digits.
    assert_eq!(
        offered(
            "plan_v03 - Copy.docx",
            &Told::default(),
            &["plan_v03.docx", "plan_v04.docx"]
        ),
        [
            ("plan_v05.docx".to_owned(), Origin::Version),
            ("plan_v03_2026-12-23.docx".to_owned(), Origin::Dated),
        ]
    );
    // A second new folder is no copy of the first, nor is what was downloaded again.
    let new = ideas("New folder (2)", true, &Told::default(), TODAY, |name| {
        name == "New folder"
    });
    assert_eq!(new, []);
    assert_eq!(offered("plan (1).docx", &Told::default(), &["plan.docx"]), []);
}

#[test]
fn a_version_is_told_from_a_word_and_from_a_builds_number() {
    let next = |name: &str, original: &str| offered(name, &Told::default(), &[original])[0].0.clone();
    assert_eq!(next("plan v9 - Copy.docx", "plan v9.docx"), "plan v10.docx");
    assert_eq!(next("Plan-V03 - Copy.docx", "Plan-V03.docx"), "Plan-V04.docx");
    assert_eq!(next("Kiev1 - Copy.docx", "Kiev1.docx"), "Kiev1 v2.docx");
    assert_eq!(
        next("tool v20261223 - Copy.zip", "tool v20261223.zip"),
        "tool v20261223 v2.zip"
    );
    // Nothing is wrong with a version that is no copy.
    assert_eq!(from_name("plan v3.docx"), [""; 0]);
}

#[test]
fn no_more_ideas_than_the_panel_has_room_for_and_none_twice() {
    let title = told(&[
        ("Plan", Origin::Text),
        ("plan", Origin::Text),
        ("Another plan", Origin::Text),
    ]);
    let offered = offered("plan_x - Copy.docx", &title, &["plan_x.docx"]);
    assert_eq!(offered.len(), MOST);
    assert_eq!(offered[0], ("Plan.docx".to_owned(), Origin::Text));
    assert_eq!(offered[1], ("Another plan.docx".to_owned(), Origin::Text));
}

#[test]
fn what_windows_refuses_in_a_name_is_written_another_way() {
    assert_eq!(
        as_name("Meeting 14:30 / Berlin").as_deref(),
        Some("Meeting 14.30 - Berlin")
    );
    assert_eq!(as_name("Le plan : la suite").as_deref(), Some("Le plan - la suite"));
    assert_eq!(as_name("What is \"this\"?").as_deref(), Some("What is 'this'"));
    assert_eq!(as_name("a < b?\tYes, *always*...").as_deref(), Some("a b Yes, always"));
    assert_eq!(as_name("\u{202e}gpj.exe\u{202c}").as_deref(), Some("gpj.exe"));
    assert_eq!(
        as_name("\u{feff}Hel\u{200b}lo\u{ad} the\u{fffd}re\u{e000}").as_deref(),
        Some("Hello there")
    );
    // What joins two signs into one stays.
    assert_eq!(as_name("می\u{200c}خواهم").as_deref(), Some("می\u{200c}خواهم"));
    for nothing in ["", "  ", "...", "7", "1234", "—", "Untitled", "???", "DRAFT", "Aux"] {
        assert_eq!(as_name(nothing), None, "{nothing:?}");
    }
}

#[test]
fn a_long_title_ends_after_a_word() {
    let long = "Proceedings of the conference on very long titles and on what becomes of them once they are the names of files in a folder";
    let name = as_name(long).expect("a name");
    assert!(name.chars().count() <= LONGEST && long.starts_with(&name));
    assert!(long.cut(name.len()..).starts_with(' '), "{name}");
    // Without blanks it ends where it has to.
    let name = as_name(&"公".repeat(300)).expect("a name");
    assert_eq!(name.chars().count(), LONGEST);
}

#[test]
fn a_folder_of_several_items_is_called_what_their_names_share() {
    let shared = |names: &[&str]| in_common(names.iter().map(|name| (*name, false)));
    for (names, folder) in [
        (&["Rome 001.jpg", "Rome 002.jpg", "rome 010.jpg"][..], "Rome"),
        (&["Rome (1).jpg", "Rome (2).jpg"], "Rome"),
        (&["Holiday (Rome).jpg", "Holiday (Paris).jpg"], "Holiday"),
        (&["Album [disc 1].flac", "Album [disc 2].flac"], "Album"),
        (&["Trip (2024) a.jpg", "Trip (2024) b.jpg"], "Trip (2024)"),
        (&["Invoice March.pdf", "Invoice May.pdf"], "Invoice"),
        (&["Report 2024 Q1.pdf", "Report 2024 Q2.pdf"], "Report 2024"),
        (&["Show S01E01.mkv", "Show S01E02.mkv"], "Show"),
        (&["clip.mov", "clip.xmp"], "clip"),
        (&["song1.mp3", "song2.mp3"], "song"),
        (&["2026-08-03 a.jpg", "2026-08-05 b.jpg"], "2026-08"),
        (&["Track 1.mp3", "Track 12.mp3"], "Track"),
        (&["旅行东京.jpg", "旅行大阪.jpg"], "旅行"),
        // As macOS writes an accent, by itself.
        (&["cafe\u{301} 1.jpg", "cafe\u{301} 2.jpg"], "cafe\u{301}"),
        // Bug: a phone's pictures of one day gave nothing.
        (&["IMG_20240612_090312.jpg", "IMG_20240612_181507.jpg"], "2024-06-12"),
        (&["IMG-20240612-WA0001.jpg", "IMG-20240612-WA0002.jpg"], "2024-06-12"),
        (
            &["IMG_20240612_090312.jpg", "IMG_20240612_090312.dng"],
            "2024-06-12 09.03.12",
        ),
        (&["20240612_a.pdf", "20240612_b.pdf"], "20240612"),
    ] {
        assert_eq!(shared(names).as_deref(), Some(folder), "{names:?}");
    }
    for nothing in [
        &["IMG_0001.jpg", "IMG_0002.jpg"][..],
        &["IMG_20240612_090312.jpg", "IMG_20240613_181507.jpg"],
        &["alpha.txt", "beta.txt"],
        &["report.txt", "reef.txt"],
        &["con 1.txt", "con 2.txt"],
        &["a1.txt", "a2.txt"],
        &["alone.txt"],
        &[],
    ] {
        assert_eq!(shared(nothing), None, "{nothing:?}");
    }
    assert_eq!(
        in_common([("v1.2 beta", true), ("v1.2 final", true)]).as_deref(),
        Some("v1.2")
    );
}
