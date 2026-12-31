//! Tests of the head as data, and of a marks file's own row.

use super::head::{Extras, folder_head, folder_head_with, head_of};
use super::spec::{Badge, HeadPicture};
use super::tests::{ctx, english, find, labels, text};
use super::tests_keys::keys;
use super::*;
use crate::dialogs::cleanup;
use crate::explorer::fake::{file, folder};
use glint_model::aware::{Algo, Inside, Media, Origin, Probed, Signer, Text, Verdict};
use glint_model::entries::attr;
use glint_model::paths::into_text;

fn plain_item(label: &str, run: Run) -> Node {
    Node::Item(Entry::new(label.to_string().into(), IconName::File, run))
}

fn extract() -> Run {
    Run::Ask(MenuEvent::ExtractHere {
        path: "C:\\x\\a.zip".into(),
    })
}

#[test]
fn a_dressed_menu_has_its_head_then_its_strip_and_keeps_its_own_rows_in_order() {
    let _guard = english();
    let menu = item_menu(&[text("alpha.txt")], &ctx());
    let head = head_of(&[text("alpha.txt")], None, &Extras::default());
    let shown = labels(&with_head(menu.clone(), head, Vec::new()));
    assert_eq!(shown[0], "<alpha.txt>");
    assert_eq!(shown[1..], labels(&menu)[..]);
}

#[test]
fn an_extra_row_comes_after_the_rows_the_menu_leads_with() {
    let _guard = english();
    let menu = vec![
        plain_item("Open", Run::Command(Command::Open)),
        Node::Separator,
        plain_item("Extract here", extract()),
    ];
    let head = head_of(&[text("tag.dat")], None, &Extras::default());
    let row = item::import_marks_row("C:\\x\\tag.dat", "tag.dat").expect("a marks file");
    assert_eq!(
        labels(&with_head(menu, head, vec![row])),
        ["<tag.dat>", "Open", "Import marks…", "-", "Extract here"]
    );
}

fn line(head: &Head) -> String {
    head.line().to_string()
}

#[test]
fn a_program_that_looks_like_a_document_is_called_one() {
    let _guard = english();
    let badges = |entry: FileEntry| {
        let badges = head_of(&[entry], None, &Extras::default()).badges;
        badges
            .into_iter()
            .map(|badge| (badge.label, badge.tip, badge.tone))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        badges(file("C:\\x", "invoice.pdf.exe", 1, 1)),
        [(
            "A program, not PDF".into(),
            Some("Its name ends in .exe: opening it runs it".into()),
            Tone::Warn
        )]
    );
    assert_eq!(badges(file("C:\\x", "setup.exe", 1, 1)), []);
    assert_eq!(badges(folder("C:\\x", "invoice.pdf.exe")), []);
}

#[test]
fn a_file_with_no_answers_says_its_type_and_size_and_when_it_changed() {
    let _guard = english();
    let entry = file("C:\\x", "notes.txt", 2048, 1_700_000_000_000);
    let head = head_of(
        std::slice::from_ref(&entry),
        None,
        &Extras {
            now: 1_700_100_000_000,
            ..Extras::default()
        },
    );
    assert_eq!(head.title, "notes.txt");
    assert_eq!(
        line(&head),
        format!("{} · 2.0 KB", glint_model::file_types::type_label(&entry))
    );
    assert_eq!(head.badges, Vec::<Badge>::new());
    assert!(head.changed.as_deref().is_some_and(|c| c.starts_with("Changed ")));
    assert_eq!(head.picture, HeadPicture::File);
    let undated = head_of(&[text("a.txt")], None, &Extras::default());
    assert_eq!(undated.changed, None);
    // The Gallery has the day it was taken, which is not when it changed.
    let extras = Extras {
        now: 1_700_100_000_000,
        in_gallery: true,
        ..Extras::default()
    };
    assert_eq!(head_of(&[entry], None, &extras).changed, None);
}

/// The day a file changed is a word of one sentence of the language ("Geändert heute 9:52"), not a list's day put
/// into "Changed {when}" ("Geändert Heute 9:52").
#[test]
fn the_day_a_file_changed_is_a_word_of_one_sentence() {
    let _guard = english();
    let entry = file("C:\\x", "notes.txt", 2048, 1_700_000_000_000);
    let changed = |now| {
        let extras = Extras {
            now,
            ..Extras::default()
        };
        head_of(std::slice::from_ref(&entry), None, &extras)
            .changed
            .expect("a date")
    };
    let today = changed(entry.modified);
    assert!(today.starts_with("Changed today "), "{today}");
    let yesterday = changed(entry.modified + 86_400_000);
    assert!(yesterday.starts_with("Changed yesterday "), "{yesterday}");
    let pseudo = glint_model::i18n::speaking(glint_model::i18n::Language::Pseudo, || changed(entry.modified));
    assert_eq!(pseudo.matches('[').count(), 1, "{pseudo}");
}

#[test]
fn answers_add_dimensions_length_lines_and_pages_in_that_order_and_a_binary_file_has_no_lines() {
    let _guard = english();
    let entry = text("clip.dat");
    let all = Probed {
        media: Some(Media {
            width: 1920,
            height: 1080,
            seconds: 151.0,
            frame_rate: 0,
        }),
        text: Some(Text {
            lines: 1230,
            binary: false,
        }),
        pages: Some(1),
        ..Probed::default()
    };
    let head = head_of(std::slice::from_ref(&entry), Some(&all), &Extras::default());
    let parts: Vec<String> = line(&head).split(" · ").map(String::from).collect();
    assert_eq!(parts.len(), 6, "{parts:?}");
    assert_eq!(parts[2], "1920 × 1080");
    assert_eq!(parts[3], "2 min 31 s");
    assert_eq!(parts[4], "1,230 lines");
    assert_eq!(parts[5], "1 page");
    let binary = Probed {
        text: Some(Text { lines: 9, binary: true }),
        pages: Some(48),
        ..Probed::default()
    };
    let line_of_binary = line(&head_of(
        std::slice::from_ref(&entry),
        Some(&binary),
        &Extras::default(),
    ));
    assert!(
        !line_of_binary.contains("lines") && line_of_binary.ends_with("48 pages"),
        "{line_of_binary}"
    );
    let one_line = Probed {
        text: Some(Text {
            lines: 1,
            binary: false,
        }),
        ..Probed::default()
    };
    assert!(line(&head_of(&[entry], Some(&one_line), &Extras::default())).ends_with("1 line"));
}

fn locked(names: &[&str]) -> Probed {
    Probed {
        locked_by: Some(names.iter().map(ToString::to_string).collect()),
        ..Probed::default()
    }
}

#[test]
fn each_badge_alone_has_its_label_tone_and_run() {
    let _guard = english();
    let entry = file("C:\\x", "setup.exe", 10, 0);
    let path = into_text(entry.path.clone());
    let badge_of = |entry: &FileEntry, probed: Probed| -> Vec<Badge> {
        let extras = Extras::default();
        head_of(std::slice::from_ref(entry), Some(&probed), &extras).badges
    };

    let b = badge_of(&entry, locked(&["Word", "Excel"]));
    assert_eq!(b.len(), 1);
    assert_eq!(
        (b[0].label.as_ref(), b[0].icon, b[0].tone),
        ("In use by Word", IconName::Lock, Tone::Warn)
    );
    assert_eq!(b[0].tip.as_deref(), Some("Word and Excel"));
    assert_eq!(b[0].run, Run::Nothing);
    assert!(
        badge_of(&entry, locked(&[])).is_empty(),
        "nobody has it open: nothing to say"
    );

    let from = |host: &str, blocked: bool| Probed {
        origin: Some(Origin {
            host: host.into(),
            blocked,
        }),
        ..Probed::default()
    };
    let b = badge_of(&entry, from("github.com", true));
    assert_eq!(
        (b[0].label.as_ref(), b[0].icon, b[0].tone),
        ("From github.com", IconName::Download, Tone::Warn)
    );
    assert_eq!(b[0].tip.as_deref(), Some("Windows marked it as downloaded"));
    assert_eq!(b[0].run, Run::Ask(MenuEvent::XRay { path: path.clone() }));
    assert_eq!(badge_of(&entry, from("", true))[0].label, "From the internet");
    assert_eq!(badge_of(&entry, from("x.com", false)), Vec::<Badge>::new());

    let signed = |signer: Signer| Probed {
        signer: Some(signer),
        ..Probed::default()
    };
    let b = badge_of(&entry, signed(Signer::Unsigned));
    assert_eq!(
        (b[0].label.as_ref(), b[0].icon, b[0].tone),
        ("Not signed", IconName::ShieldAlert, Tone::Warn)
    );
    assert_eq!(b[0].run, Run::Ask(MenuEvent::XRay { path: path.clone() }));
    for (signer, label) in [
        (Signer::Broken, "Signature is broken"),
        (Signer::Revoked, "Signature was revoked"),
    ] {
        let b = badge_of(&entry, signed(signer));
        assert_eq!(
            (b[0].label.as_ref(), b[0].icon, b[0].tone),
            (label, IconName::ShieldAlert, Tone::Warn)
        );
        assert_eq!(b[0].run, Run::Ask(MenuEvent::XRay { path: path.clone() }));
    }
    let b = badge_of(&entry, signed(Signer::Signed("Acme Ltd".into())));
    assert_eq!(
        (b[0].label.as_ref(), b[0].icon, b[0].tone),
        ("Signed by Acme Ltd", IconName::ShieldCheck, Tone::Good)
    );

    let twins = |n: usize| Probed {
        twins: Some((0..n).map(|i| format!("C:\\copy{i}\\setup.exe")).collect()),
        ..Probed::default()
    };
    let b = badge_of(&entry, twins(7));
    assert_eq!(
        (b[0].label.as_ref(), b[0].icon, b[0].tone),
        ("7 identical files", IconName::Files, Tone::Plain)
    );
    assert_eq!(b[0].tip.as_deref().map(|t| t.lines().count()), Some(5));
    assert_eq!(
        b[0].run,
        Run::Ask(MenuEvent::OpenFileLocation {
            path: "C:\\copy0\\setup.exe".into()
        })
    );
    assert_eq!(badge_of(&entry, twins(1))[0].label, "1 identical file");
    assert_eq!(badge_of(&entry, twins(0)), Vec::<Badge>::new());

    let link = Probed {
        target: Some("C:\\Program Files\\App\\app.exe".into()),
        ..Probed::default()
    };
    let b = badge_of(&entry, link);
    assert_eq!(
        (b[0].label.as_ref(), b[0].icon),
        ("Points to app.exe", IconName::ExternalLink)
    );
    // A junction says it as well: it looks like the folder it leads to.
    let real = Probed {
        target: Some("D:\\real".into()),
        ..Probed::default()
    };
    assert_eq!(badge_of(&folder("C:\\x", "way"), real)[0].label, "Points to real");
    assert_eq!(b[0].tip.as_deref(), Some("C:\\Program Files\\App\\app.exe"));
    assert_eq!(
        b[0].run,
        Run::Ask(MenuEvent::OpenFileLocation {
            path: "C:\\Program Files\\App\\app.exe".into()
        })
    );
}

#[test]
fn badges_for_what_the_entry_itself_says_are_cloud_read_only_and_hidden() {
    let _guard = english();
    let none = Extras::default();
    let word = |entry: FileEntry| -> Vec<String> {
        head_of(&[entry], None, &none)
            .badges
            .iter()
            .map(|b| b.label.to_string())
            .collect()
    };
    let online = {
        let mut e = text("a.txt");
        e.attrs |= attr::OFFLINE;
        e
    };
    assert_eq!(word(online), ["Online only"]);
    let kept = {
        let mut e = text("a.txt");
        e.attrs |= attr::PINNED;
        e
    };
    assert_eq!(word(kept), ["Always on this PC"]);
    let ro = {
        let mut e = text("a.txt");
        e.attrs |= attr::READONLY;
        e
    };
    let b = head_of(&[ro], None, &none).badges;
    assert_eq!(
        (b[0].label.as_ref(), b[0].icon, b[0].tone),
        ("Read-only", IconName::PencilOff, Tone::Plain)
    );
    let hidden = {
        let mut e = text("a.txt");
        e.attrs |= attr::HIDDEN;
        e
    };
    assert_eq!(word(hidden), ["Hidden"]);
    // A folder gets only cloud and hidden: never read-only.
    let mut dir = folder("C:\\x", "docs");
    dir.attrs |= attr::READONLY | attr::HIDDEN;
    assert_eq!(word(dir), ["Hidden"]);
}

#[test]
fn all_the_badges_come_in_the_tables_order() {
    let _guard = english();
    let mut entry = text("link.lnk");
    entry.attrs |= attr::READONLY | attr::HIDDEN | attr::PINNED;
    let probed = Probed {
        locked_by: Some(vec!["Word".into()]),
        origin: Some(Origin {
            host: "a.com".into(),
            blocked: true,
        }),
        signer: Some(Signer::Unsigned),
        twins: Some(vec!["C:\\o\\link.lnk".into()]),
        target: Some("C:\\t\\real.txt".into()),
        ..Probed::default()
    };
    let extras = Extras::default();
    let head = head_of(&[entry], Some(&probed), &extras);
    let got: Vec<&str> = head.badges.iter().map(|b| b.label.as_ref()).collect();
    assert_eq!(
        got,
        [
            "In use by Word",
            "From a.com",
            "Not signed",
            "1 identical file",
            "Always on this PC",
            "Read-only",
            "Hidden",
            "Points to real.txt"
        ]
    );
}

#[test]
fn a_folder_says_folder_and_what_is_inside_only_once_it_is_counted() {
    let _guard = english();
    let dir = folder("C:\\x", "docs");
    let none = Extras::default();
    let head = head_of(std::slice::from_ref(&dir), None, &none);
    assert_eq!(
        (line(&head), head.picture.clone()),
        ("Folder".to_string(), HeadPicture::FOLDER)
    );
    let inside = |done: bool| Probed {
        inside: Some(Inside {
            files: 1204,
            folders: 3,
            bytes: 3_435_973_837,
            junk: 0,
            done,
            from_index: true,
        }),
        ..Probed::default()
    };
    assert_eq!(
        line(&head_of(std::slice::from_ref(&dir), Some(&inside(true)), &none)),
        "Folder · 1,204 files · 3.2 GB"
    );
    assert_eq!(line(&head_of(&[dir], Some(&inside(false)), &none)), "Folder");
}

#[test]
fn several_items_are_counted_and_weighed_by_their_files() {
    let _guard = english();
    let none = Extras::default();
    let targets = [
        file("C:\\x", "a.txt", 1024, 0),
        file("C:\\x", "b.txt", 1024, 0),
        file("C:\\x", "c.txt", 2048, 0),
        folder("C:\\x", "docs"),
    ];
    let head = head_of(&targets, None, &none);
    assert_eq!(head.title, "4 items");
    assert_eq!(line(&head), "3 files and 1 folder · 4.0 KB");
    assert_eq!(head.picture, HeadPicture::Several);
    assert!(head.badges.is_empty() && head.changed.is_none());
    let two = head_of(&[folder("C:\\x", "a"), folder("C:\\x", "b")], None, &none);
    assert_eq!(
        (two.title.to_string(), line(&two)),
        ("2 items".to_string(), "2 folders".to_string())
    );
}

#[test]
fn an_archives_menu_has_open_extracted_folder_before_extract_here_only_once_it_was_extracted() {
    let _guard = english();
    let zip = file("C:\\x", "pack.zip", 5000, 0);
    let mut c = ctx();
    let plain = labels(&item_menu(std::slice::from_ref(&zip), &c));
    assert!(!plain.iter().any(|l| l == "Open extracted folder"), "{plain:?}");
    c.probed = Some(Probed {
        extracted: Some(Some("C:\\x\\pack".into())),
        ..Probed::default()
    });
    let with = labels(&item_menu(std::slice::from_ref(&zip), &c));
    let place = |label: &str| {
        with.iter()
            .position(|l| l == label)
            .unwrap_or_else(|| panic!("no {label:?} in {with:?}"))
    };
    assert!(place("Open extracted folder") < place("Extract here"));
    c.probed = Some(Probed {
        extracted: Some(None),
        ..Probed::default()
    });
    assert!(
        !labels(&item_menu(std::slice::from_ref(&zip), &c))
            .iter()
            .any(|l| l == "Open extracted folder")
    );
}

#[test]
fn a_file_that_matches_the_copied_checksum_says_so_and_one_that_does_not_warns() {
    let _guard = english();
    let entry = file("C:\\x", "setup.exe", 5000, 0);
    let badges = |verdict: Option<Verdict>| {
        let extras = Extras {
            checksum: verdict,
            ..Extras::default()
        };
        head_of(std::slice::from_ref(&entry), Some(&Probed::default()), &extras).badges
    };
    let matches = badges(Some(Verdict::Match(Algo::Sha256)));
    assert_eq!(matches.len(), 1);
    assert_eq!(
        (matches[0].label.as_ref(), matches[0].tone),
        ("Matches copied SHA-256", Tone::Good)
    );
    assert_eq!(
        badges(Some(Verdict::Match(Algo::Blake3)))[0].label,
        "Matches copied BLAKE3"
    );
    let wrong = badges(Some(Verdict::Mismatch(Algo::Sha256)));
    assert_eq!(
        (wrong[0].label.as_ref(), wrong[0].tone),
        ("Doesn't match the copied SHA-256", Tone::Warn)
    );
    assert_eq!(
        badges(Some(Verdict::Mismatch(Algo::Md5)))[0].label,
        "Doesn't match the copied MD5"
    );
    assert!(badges(None).is_empty(), "unknown is nothing at all");
}

#[test]
fn a_checksum_files_menu_has_check_files_in_this_folder_only_for_the_kinds_that_can_be_checked() {
    let _guard = english();
    let has = |name: &str| {
        keys(&item_menu(&[text(name)], &ctx()))
            .iter()
            .any(|k| k == "do:check-sums")
    };
    assert!(has("pack.sha256") && has("PACK.SHA512") && has("sums.b3sum"));
    assert!(has("pack.md5") && has("pack.sha1") && has("pack.md5sum") && has("pack.sha1sum"));
    assert!(has("SHA256SUMS") && has("tool_1.2_checksums.txt"));
    assert!(!has("notes.txt") && !has("sums"));
}

#[test]
fn an_archive_that_was_extracted_says_so_in_its_head_and_the_badge_opens_the_folder() {
    let _guard = english();
    let zip = file("C:\\x", "pack.zip", 5000, 0);
    let extras = Extras::default();
    let known = |extracted| Probed {
        extracted: Some(extracted),
        ..Probed::default()
    };
    let folder = "C:\\x\\pack".to_string();
    let head = head_of(std::slice::from_ref(&zip), Some(&known(Some(folder.clone()))), &extras);
    let badge = head
        .badges
        .iter()
        .find(|b| b.label == "Already extracted")
        .expect("a badge");
    assert_eq!(
        badge.run,
        Run::Do(Task::OpenExtracted(Location::from_path(folder.clone())))
    );
    assert_eq!(badge.tip.as_deref(), Some(folder.as_str()));
    assert_eq!(
        head_of(std::slice::from_ref(&zip), Some(&known(None)), &extras).badges,
        Vec::<Badge>::new()
    );
    assert_eq!(
        head_of(std::slice::from_ref(&zip), None, &extras).badges,
        Vec::<Badge>::new()
    );
}

#[test]
fn a_folders_own_head_adds_its_whole_size_once_it_is_counted() {
    let _guard = english();
    let inside = |bytes, done| Probed {
        inside: Some(Inside {
            files: 9,
            folders: 2,
            bytes,
            junk: 0,
            done,
            from_index: false,
        }),
        ..Probed::default()
    };
    let head = |probed: Option<&Probed>| folder_head_with("P".into(), Some(25), probed);
    assert_eq!(line(&head(None)), "25 items");
    assert_eq!(
        line(&head(Some(&inside(3 * 1024 * 1024, false)))),
        "25 items",
        "not while it is still counting"
    );
    assert_eq!(line(&head(Some(&inside(3 * 1024 * 1024, true)))), "25 items · 3.0 MB");
    assert_eq!(line(&head(Some(&inside(0, true)))), "25 items");
    assert_eq!(
        line(&folder_head_with("P".into(), None, Some(&inside(1024, true)))),
        "1.0 KB"
    );
}

const MB: u64 = 1024 * 1024;
const GB: u64 = 1024 * MB;

/// A folder of 1,204 files and 3.2 GB, `junk` of it developer junk, counted to the end or still counting.
fn counted(junk: u64, done: bool) -> Probed {
    Probed {
        inside: Some(Inside {
            files: 1204,
            folders: 3,
            bytes: 3_435_973_837,
            junk,
            done,
            from_index: true,
        }),
        ..Probed::default()
    }
}

/// The head lines of a folder with `probed`, in the menu of the folder as an item and in the folder's own menu.
fn folder_lines(probed: &Probed) -> (String, String) {
    let dir = folder("C:\\x", "app");
    (
        line(&head_of(&[dir], Some(probed), &Extras::default())),
        line(&folder_head_with("app".into(), Some(25), Some(probed))),
    )
}

#[test]
fn a_folders_head_shows_enough_developer_junk_after_its_size_in_clean_ups_words() {
    let _guard = english();
    assert_eq!(
        folder_lines(&counted(2 * GB, true)),
        (
            "Folder · 1,204 files · 3.2 GB · 2.0 GB of developer junk".to_string(),
            "25 items · 3.2 GB · 2.0 GB of developer junk".to_string()
        )
    );
    let (item, own) = folder_lines(&counted(100 * MB, true));
    assert!(
        item.ends_with(" · 100 MB of developer junk") && own.ends_with(" · 100 MB of developer junk"),
        "exactly the least shown: {item:?}, {own:?}"
    );
    let scan = cleanup::Scan {
        total: 2 * GB,
        ..cleanup::Scan::default()
    };
    let in_cleanup = cleanup::Kind::Junk.badge(&scan);
    let (item, own) = folder_lines(&counted(2 * GB, true));
    assert!(
        item.ends_with(in_cleanup.as_ref()) && own.ends_with(in_cleanup.as_ref()),
        "the words of Clean up's header for the same bytes: {in_cleanup:?}"
    );
}

/// A head sets its facts apart with the separator its language words, not with one written in the code.
#[test]
fn a_heads_facts_are_set_apart_by_the_languages_separator() {
    use glint_model::file_types::type_label;
    use glint_model::format::{format_size, plural};
    use glint_model::i18n::{Language, speaking};
    let _guard = english();
    // The pseudo-language words the catalog's "{line} · {part}" as "[{line} · {part} ·]".
    let dotted = |parts: Vec<String>| {
        parts
            .into_iter()
            .reduce(|line, part| format!("[{line} · {part} ·]"))
            .unwrap_or_default()
    };
    let one = text("a.txt");
    speaking(Language::Pseudo, || {
        let size = format_size(3_435_973_837);
        let junk = crate::t!("{size} of developer junk", size = format_size(2 * GB)).to_string();
        let folder = crate::t!("Folder").to_string();
        let (item, own) = folder_lines(&counted(2 * GB, true));
        assert_eq!(
            item,
            dotted(vec![folder, plural(1204, "file"), size.clone(), junk.clone()])
        );
        assert_eq!(own, dotted(vec![plural(25, "item"), size, junk]));
        let alone = line(&head_of(std::slice::from_ref(&one), None, &Extras::default()));
        assert_eq!(alone, dotted(vec![type_label(&one), format_size(one.size)]));
        let both = line(&head_of(&[one.clone(), text("b.txt")], None, &Extras::default()));
        assert_eq!(both, dotted(vec![plural(2, "file"), format_size(2 * one.size)]));
    });
}

#[test]
fn a_folders_head_shows_no_developer_junk_with_none_too_little_or_before_it_is_counted() {
    let _guard = english();
    let plain = (
        "Folder · 1,204 files · 3.2 GB".to_string(),
        "25 items · 3.2 GB".to_string(),
    );
    assert_eq!(folder_lines(&counted(0, true)), plain);
    assert_eq!(folder_lines(&counted(100 * MB - 1, true)), plain);
    assert_eq!(
        folder_lines(&counted(2 * GB, false)),
        ("Folder".to_string(), "25 items".to_string()),
        "not while it is still counting"
    );
}

#[test]
fn a_folders_own_head_has_its_name_and_its_item_count() {
    let _guard = english();
    let head = folder_head("Projects".into(), Some(25));
    assert_eq!((head.title.as_ref(), line(&head).as_str()), ("Projects", "25 items"));
    assert_eq!(head.picture, HeadPicture::FOLDER);
    assert_eq!(head.badges, Vec::<Badge>::new());
    assert_eq!(line(&folder_head("P".into(), Some(1))), "1 item");
    assert_eq!(line(&folder_head("P".into(), None)), "");
    let _ = find(&[], "x");
}

/// A head counts items, files and folders in the forms its language has for a count, such as Arabic's for two.
#[test]
fn a_heads_counts_take_the_forms_of_the_interfaces_language() {
    use glint_model::format::plural;
    use glint_model::i18n::{Language, speaking};
    let _guard = english();
    let two_files = [text("a.txt"), text("b.txt")];
    let two_folders = [folder("C:\\x", "a"), folder("C:\\x", "b")];
    let counted = Probed {
        inside: Some(Inside {
            files: 2,
            folders: 0,
            bytes: 2048,
            junk: 0,
            done: true,
            from_index: false,
        }),
        ..Probed::default()
    };
    let none = Extras::default();
    speaking(Language::Ar, || {
        let (items, files, folders) = (plural(2, "item"), plural(2, "file"), plural(2, "folder"));
        assert_eq!(line(&folder_head("P".into(), Some(2))), items);
        assert_eq!(head_of(&two_files, None, &none).title, items);
        assert!(line(&head_of(&two_files, None, &none)).contains(&files));
        assert!(line(&head_of(&two_folders, None, &none)).contains(&folders));
        let app = folder("C:\\x", "app");
        assert!(line(&head_of(&[app], Some(&counted), &none)).contains(&files));
    });
}

#[test]
fn a_marks_file_is_known_by_its_name_alone() {
    for yes in ["tag.dat", "TAG.DAT", "XYplorerTag.dat", "Ops.glint-marks.jsonl"] {
        assert!(kinds::is_marks_file(yes), "{yes}");
    }
    for no in ["tag.data", "notes.jsonl", ".glint-marks", "تقرير.dat"] {
        assert!(!kinds::is_marks_file(no), "{no}");
    }
}

#[test]
fn import_marks_is_a_marks_files_own_row() {
    let _guard = english();
    let row = item::import_marks_row("C:\\x\\tag.dat", "tag.dat").expect("a marks file");
    assert!(item::import_marks_row("C:\\x\\notes.txt", "notes.txt").is_none());
    let Node::Item(entry) = &row else { panic!("an item") };
    assert_eq!(entry.label, "Import marks…");
    assert!(matches!(&entry.run, Run::Ask(MenuEvent::ImportMarks { source: Some(p) }) if p == "C:\\x\\tag.dat"));
}
