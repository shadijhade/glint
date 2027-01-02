//! Tests of the dock's words and its end: what the selection weighs and holds,
//! what the end notices about the folder, and the bar drawing both. A fake disk stands behind the explorer, a
//! fake probe behind Aware, and a fake index behind the bar.

use super::chips::{Insight, insight, since_words};
use super::index::{Index, IndexError, IndexState, Source};
use super::sentence::{
    Deep, Fact, MOST, Worth, counts_deep, dates, deep, deep_with, facts, length, on_two_lines, pieces_in, words,
};
use super::summary::{Summary, count_parts, counts};
use super::{Ends, StatusBar, StatusBarEvent};
use crate::aware::{self, Sources};
use crate::components::shortened::FactLine;
use crate::core_bridge::{self, CoreEvent};
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::explorer::{self, Drive, DriveKind, Explorer, Memory, NavOptions};
use crate::i18n;
use crate::kit::prelude::*;
use crate::testing;
use glint_core::aware::Answer;
use glint_model::aware::{Inside, Media, Part, Probed, Text};
use glint_model::entries::FileEntry;
use glint_model::format::{Dated, dated, format_size, now_ms};
use glint_model::i18n::{Language, speaking};
use glint_model::location::Location;
use glint_model::since::ChangedSince;
use glint_model::store::{AppState, StatusDates};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

fn a_file(name: &str) -> FileEntry {
    file("C:\\x", name, 1000, 0)
}

fn a_folder(name: &str) -> FileEntry {
    folder("C:\\x", name)
}

fn media(width: u32, height: u32, seconds: f64) -> Probed {
    Probed {
        media: Some(Media {
            width,
            height,
            seconds,
            frame_rate: 0,
        }),
        ..Probed::default()
    }
}

fn lines(lines: u64, binary: bool) -> Probed {
    Probed {
        text: Some(Text { lines, binary }),
        ..Probed::default()
    }
}

fn pages(pages: u32) -> Probed {
    Probed {
        pages: Some(pages),
        ..Probed::default()
    }
}

fn ins(files: u64, bytes: u64, done: bool) -> Inside {
    Inside {
        files,
        folders: 0,
        bytes,
        junk: 0,
        done,
        from_index: false,
    }
}

fn inside(files: u64, bytes: u64, done: bool) -> Probed {
    Probed {
        inside: Some(ins(files, bytes, done)),
        ..Probed::default()
    }
}

fn fact(said: &str, worth: Worth) -> Fact {
    Fact {
        said: said.to_owned().into(),
        worth,
    }
}

impl Deep {
    /// What is known besides the folders' weight and files, on one line.
    fn known(&self) -> Option<SharedString> {
        let said: Vec<&str> = self.facts.iter().map(|fact| fact.said.as_ref()).collect();
        (!said.is_empty()).then(|| i18n::join(&said, i18n::Separator::Dot).into())
    }
}

/// What the bar says of two files with these names, sizes and dates (in ms).
fn differ(one: (&str, u64, i64), other: (&str, u64, i64)) -> Option<SharedString> {
    let entry = |(name, size, modified)| file("C:\\x", name, size, modified);
    deep_of(&[entry(one), entry(other)], &[None, None]).known()
}

/// What `deep` makes of `selected`, with `answers` given to them in order (None: not answered).
fn deep_of(selected: &[FileEntry], answers: &[Option<Probed>]) -> Deep {
    deep(selected, &|entry| {
        let at = selected.iter().position(|e| e.path == entry.path)?;
        answers.get(at).cloned().flatten()
    })
}

fn selected_of(n: usize, items: usize, bytes: u64, files: usize) -> Summary {
    Summary {
        shown: items,
        selected: n,
        selected_files: files,
        selected_bytes: bytes,
        ..Summary::default()
    }
}

fn drive(path: &str, kind: DriveKind, total: u64, free: u64) -> Drive {
    Drive {
        path: path.into(),
        label: String::new(),
        kind,
        fs: "NTFS".into(),
        total,
        free,
    }
}

const GB: u64 = 1 << 30;

#[test]
fn the_newer_of_two_files_is_said_to_be_so_much_newer_and_bigger_or_smaller() {
    let _guard = testing::lock();
    let day = 86_400_000;
    let (then, size) = (20_000 * day, format_size(14_336));
    let old = ("report.docx", 40_960, then);
    let new = ("report (2).docx", 55_296, then + 3 * day);
    let words = format!("“report (2).docx” is 3 days newer and {size} bigger");
    assert_eq!(differ(old, new).as_deref(), Some(&*words));
    assert_eq!(differ(new, old).as_deref(), Some(&*words), "in either order");
    let smaller = ("report (2).docx", 26_624, then + 5_400_000);
    let words = format!("“report (2).docx” is 1 h 30 min newer and {size} smaller");
    assert_eq!(differ(old, smaller).as_deref(), Some(&*words));
    let edited = ("report (2).docx", 40_960, then + day);
    let words = "“report (2).docx” is 1 day newer and the same size";
    assert_eq!(differ(old, edited).as_deref(), Some(words));
}

#[test]
fn of_two_files_whose_dates_dont_tell_only_the_sizes_are_said() {
    let _guard = testing::lock();
    let words = format!("“b.bin” is {} bigger", format_size(1_024));
    // The same date, one that a FAT drive rounded, and one that isn't known.
    for (one, other) in [(5_000_000, 5_000_000), (5_000_000, 5_002_000), (0, 5_000_000)] {
        let said = differ(("a.bin", 1_024, one), ("b.bin", 2_048, other));
        assert_eq!(said.as_deref(), Some(&*words), "{one} and {other}");
        assert_eq!(differ(("a.bin", 1_024, one), ("b.bin", 1_024, other)), None, "as big");
    }
}

#[test]
fn of_two_deleted_files_no_difference_is_said() {
    let _guard = testing::lock();
    let deleted = |name, size, modified| {
        let mut entry = file("C:\\x", name, size, modified);
        entry.attrs |= glint_model::entries::attr::RECYCLED;
        entry
    };
    let both = [deleted("a.txt", 10, 5_000_000), deleted("b.txt", 20, 9_000_000)];
    assert_eq!(deep_of(&both, &[None, None]), Deep::default());
}

#[test]
fn how_two_files_differ_comes_after_what_they_hold_together() {
    let _guard = testing::lock();
    let two = [a_file("a.txt"), file("C:\\x", "b.txt", 2_024, 0)];
    let found = deep_of(&two, &[Some(lines(10, false)), Some(lines(20, false))]);
    let words = format!("30 lines · “b.txt” is {} bigger", format_size(1_024));
    assert_eq!(found.known().as_deref(), Some(&*words));
}

#[test]
fn one_file_is_said_to_match_a_copied_checksum_after_what_else_is_known_of_it_and_never_to_differ() {
    use glint_model::aware::{Sums, copied_hash};
    let _guard = testing::lock();
    let sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let copied = copied_hash(sha).expect("a checksum");
    let made = |sha256: &str, blake3: &str, more: Probed| Probed {
        sums: Some(Sums {
            sha256: Some(sha256.into()),
            blake3: Some(blake3.into()),
            ..Sums::default()
        }),
        ..more
    };
    let one = [a_file("setup.exe")];
    // Borrowed answers, as the bar takes them from Aware.
    let said = |answer: Option<Probed>, copied: Option<&glint_model::aware::CopiedHash>| {
        deep_with(&one, &|_| answer.as_ref(), copied)
            .known()
            .map(|d| d.to_string())
    };
    let zero = "0".repeat(64);
    assert_eq!(
        said(Some(made(sha, &zero, Probed::default())), Some(&copied)).as_deref(),
        Some("Matches copied SHA-256")
    );
    assert_eq!(
        said(Some(made(&zero, &zero, Probed::default())), Some(&copied)),
        None,
        "a mismatch is not said in the dock"
    );
    // After the lines it holds, and nothing before it is known.
    let with_lines = made(sha, &zero, lines(1230, false));
    assert_eq!(
        said(Some(with_lines), Some(&copied)).as_deref(),
        Some("1,230 lines · Matches copied SHA-256")
    );
    assert_eq!(said(Some(Probed::default()), Some(&copied)), None, "not compared yet");
    assert_eq!(said(None, Some(&copied)), None);
    assert_eq!(
        said(Some(made(sha, &zero, Probed::default())), None).as_deref(),
        None,
        "nothing copied"
    );
    // Two files, or a folder, are not compared with it.
    let two = [a_file("a.exe"), a_file("b.exe")];
    let both = |_: &FileEntry| Some(made(sha, &zero, Probed::default()));
    assert_eq!(deep_with(&two, &both, Some(&copied)).known(), None);
    assert_eq!(deep_with(&[a_folder("d")], &both, Some(&copied)).known(), None);
}

#[test]
fn nothing_selected_and_too_many_selected_are_known_about_not_at_all() {
    let asked = Cell::new(0);
    let one = [a_file("a.txt")];
    assert_eq!(deep(&[], &|_| None), Deep::default());
    // Nothing is looked up for an empty selection, nor for more than `MOST`.
    let many: Vec<FileEntry> = (0..=MOST).map(|n| a_file(&format!("f{n}.txt"))).collect();
    assert_eq!(many.len(), 65);
    let found = deep(&many, &|_| {
        asked.set(asked.get() + 1);
        Some(lines(10, false))
    });
    assert_eq!(found, Deep::default());
    assert_eq!(asked.get(), 0, "65 files ask nothing");
    // Sixty-four are looked into.
    let sixty_four = &many[..MOST];
    let found = deep(sixty_four, &|_| Some(lines(10, false)));
    assert_eq!(found.known().as_deref(), Some("640 lines"));
    assert_eq!(deep_of(&one, &[None]), Deep::default());
}

#[test]
fn a_folder_with_a_finished_inside_adds_its_bytes_and_files_to_the_files_beside_it() {
    let selected = [a_folder("src"), a_file("a.zip")];
    let found = deep_of(&selected, &[Some(inside(1204, 3 * GB, true)), None]);
    assert_eq!(found.bytes, Some(3 * GB + 1000));
    assert_eq!(found.inside, Some(1204));
    assert!(found.done);
    assert_eq!(found.known(), None);
}

/// Bug: "0 B" stood under a selected junction, beside the "3 files · 24 B" of the folder that it leads to.
#[test]
fn what_a_link_leads_to_is_no_part_of_what_is_selected() {
    let mut link = a_folder("way");
    link.attrs |= glint_model::entries::attr::LINK;
    let nothing = inside(0, 0, true);
    assert_eq!(deep_of(&[link.clone()], &[Some(nothing.clone())]), Deep::default());
    let found = deep_of(&[link, a_folder("src")], &[None, Some(inside(40, 5000, true))]);
    assert_eq!((found.bytes, found.inside, found.done), (Some(5000), Some(40), true));
}

#[test]
fn a_folder_whose_inside_is_still_growing_is_not_done() {
    let selected = [a_folder("src")];
    let found = deep_of(&selected, &[Some(inside(40, 5000, false))]);
    assert_eq!((found.bytes, found.inside, found.done), (Some(5000), Some(40), false));
}

#[test]
fn with_two_folders_and_one_unanswered_nothing_about_them_is_said() {
    let selected = [a_folder("one"), a_folder("two")];
    let found = deep_of(&selected, &[Some(inside(10, 100, true)), None]);
    assert_eq!((found.bytes, found.inside), (None, None));
    assert!(!found.done);
    assert_eq!(found, Deep::default());
}

#[test]
fn a_picture_says_its_size_and_a_video_its_size_and_length() {
    let one = [a_file("a.png")];
    assert_eq!(
        deep_of(&one, &[Some(media(1920, 1080, 0.))]).known().as_deref(),
        Some("1920 × 1080")
    );
    assert_eq!(
        deep_of(&one, &[Some(media(1920, 1080, 151.))]).known().as_deref(),
        Some("1920 × 1080 · 2 min 31 s")
    );
}

/// Issue #187: a video's frame rate stands after its size, and goes before both of the others where there is no room.
#[test]
fn a_video_says_its_frame_rate_after_its_size_where_the_file_has_one() {
    let _guard = testing::lock();
    let video = |frame_rate| Probed {
        media: Some(Media {
            width: 1920,
            height: 1080,
            seconds: 151.,
            frame_rate,
        }),
        ..Probed::default()
    };
    let one = [a_file("a.mp4")];
    let said = |rate| deep_of(&one, &[Some(video(rate))]).known();
    assert_eq!(said(29_970).as_deref(), Some("1920 × 1080 · 29.97 fps · 2 min 31 s"));
    assert_eq!(said(0).as_deref(), Some("1920 × 1080 · 2 min 31 s"));
    // Two videos say how long they last together, and no rate.
    let two = [a_file("a.mp4"), a_file("b.mp4")];
    let both = deep_of(&two, &[Some(video(29_970)), Some(video(29_970))]);
    assert_eq!(both.known().as_deref(), Some("5 min 2 s"));
}

/// Issue #187: where the bar has no room for all, the dates go first, then the size of the whole folder, then the frame
/// rate, and the others from the end.
#[test]
fn what_matters_least_leaves_a_narrow_bar_first() {
    let _guard = testing::lock();
    let s = Summary {
        weight: Some(3 * GB),
        ..selected_of(1, 25, 48 * 1024, 1)
    };
    let deep = Deep {
        facts: vec![
            fact("1920 × 1080", Worth::Full),
            fact("60 fps", Worth::FrameRate),
            fact("45 s", Worth::Full),
            fact("Created then", Worth::Date),
            fact("Modified now", Worth::Date),
        ],
        ..Deep::default()
    };
    let line = FactLine::of_unequal(facts(&s, &deep));
    let (items, selected) = ("25 items", "1 selected item · 48 KB");
    let whole = format!("{items} · 3.0 GB in all · {selected} · 1920 × 1080 · 60 fps · 45 s");
    assert_eq!(line.words.as_ref(), format!("{whole} · Created then · Modified now"));
    let left = [
        format!("{whole} · Created then"),
        whole,
        format!("{items} · {selected} · 1920 × 1080 · 60 fps · 45 s"),
        format!("{items} · {selected} · 1920 × 1080 · 45 s"),
        format!("{items} · {selected} · 1920 × 1080"),
        format!("{items} · {selected}"),
    ];
    for (shorter, left) in line.shorter.iter().zip(left) {
        assert_eq!(shorter.as_ref(), format!("{left}…"));
    }
    assert_eq!(line.shorter.last().map(AsRef::as_ref), Some("25 items…"));
}

/// Issue #187: beside the toolbar the size of the folder and the dates have a line of their own.
#[test]
fn on_two_lines_the_folders_size_and_the_dates_have_room() {
    let _guard = testing::lock();
    let lines = |s: &Summary, facts: Vec<Fact>| {
        let deep = Deep {
            facts,
            ..Deep::default()
        };
        on_two_lines(s, &deep).map(|line| {
            let said: Vec<String> = line.into_iter().map(|(said, _)| said).collect();
            said.join(" · ")
        })
    };
    let none = Summary {
        weight: Some(3 * GB),
        ..selected_of(0, 25, 0, 0)
    };
    assert_eq!(lines(&none, Vec::new()), ["25 items", "3.0 GB in all"]);
    let one = selected_of(1, 25, 48 * 1024, 1);
    let known = || vec![fact("1920 × 1080", Worth::Full)];
    assert_eq!(lines(&one, known()), ["1 selected item", "48 KB · 1920 × 1080"]);
    let dates = [fact("Created then", Worth::Date), fact("Modified now", Worth::Date)];
    let all = known().into_iter().chain(dates).collect();
    assert_eq!(lines(&one, all), ["Created then · Modified now", "48 KB · 1920 × 1080"]);
}

/// Issue #187: when the one selected item was made and changed, as far as it is known.
#[test]
fn the_dates_of_one_selected_item_are_said_and_of_several_or_a_deleted_one_none_are() {
    use glint_model::format::format_date;
    let _guard = testing::lock();
    let (made, changed) = (1_600_000_000_000, 1_700_000_000_000);
    let one = file("C:\\x", "a.txt", 10, changed);
    let probed = Probed {
        created: Some(made),
        ..Probed::default()
    };
    let say_of = |selected: &[FileEntry], probed: Option<&Probed>, created, modified| {
        let said = dates(selected, probed, StatusDates { created, modified });
        assert!(said.iter().all(|fact| fact.worth == Worth::Date));
        said.into_iter().map(|fact| fact.said.to_string()).collect::<Vec<_>>()
    };
    let say = |selected: &[FileEntry], probed: Option<&Probed>| say_of(selected, probed, true, true);
    let date = |ms| format_date(ms, None, i18n::language());
    let modified = format!("Modified {}", date(changed));
    let created = format!("Created {}", date(made));
    // Each of them for itself.
    let only = std::slice::from_ref(&one);
    assert_eq!(say_of(only, Some(&probed), true, false), [created.as_str()]);
    assert_eq!(say_of(only, Some(&probed), false, true), [modified.as_str()]);
    assert_eq!(say_of(only, Some(&probed), false, false), [""; 0]);
    assert_eq!(
        say(std::slice::from_ref(&one), Some(&probed)),
        [created, modified.clone()]
    );
    assert_eq!(
        say(std::slice::from_ref(&one), None),
        [modified],
        "it hasn't been looked at"
    );
    assert_eq!(say(&[one.clone(), a_file("b.txt")], Some(&probed)), [""; 0]);
    let mut deleted = one;
    deleted.attrs |= glint_model::entries::attr::RECYCLED;
    assert_eq!(say(&[deleted], Some(&probed)), [""; 0]);
    let undated = file("C:\\x", "a.txt", 10, 0);
    assert_eq!(say(&[undated], None), [""; 0]);
}

#[test]
fn songs_add_up_their_lengths_and_text_files_their_lines() {
    let songs = [a_file("a.mp3"), a_file("b.mp3")];
    let total = deep_of(&songs, &[Some(media(0, 0, 180.)), Some(media(0, 0, 91.))]);
    assert_eq!(total.known().as_deref(), Some("4 min 31 s"));
    let hour = deep_of(&songs, &[Some(media(0, 0, 3000.)), Some(media(0, 0, 700.))]);
    assert_eq!(hour.known().as_deref(), Some("1 h 1 min"));
    let one_missing = deep_of(&songs, &[Some(media(0, 0, 180.)), None]);
    assert_eq!(one_missing.known(), None);

    let texts = [a_file("a.txt"), a_file("b.txt")];
    let sum = deep_of(&texts, &[Some(lines(1000, false)), Some(lines(230, false))]);
    assert_eq!(sum.known().as_deref(), Some("1,230 lines"));
    let binary = deep_of(&texts, &[Some(lines(1000, false)), Some(lines(230, true))]);
    assert_eq!(binary.known(), None, "a binary file has no lines");
    let unanswered = deep_of(&texts, &[Some(lines(1000, false)), None]);
    assert_eq!(unanswered.known(), None);
    let single = deep_of(&texts[..1], &[Some(lines(1, false))]);
    assert_eq!(single.known().as_deref(), Some("1 line"));
}

#[test]
fn pdfs_add_up_their_pages_and_one_page_is_singular() {
    let pdfs = [a_file("a.pdf"), a_file("b.pdf"), a_file("c.pdf")];
    let found = deep_of(&pdfs, &[Some(pages(10)), Some(pages(20)), Some(pages(18))]);
    assert_eq!(found.known().as_deref(), Some("48 pages"));
    assert_eq!(
        deep_of(&pdfs[..1], &[Some(pages(1))]).known().as_deref(),
        Some("1 page")
    );
    let one_missing = deep_of(&pdfs, &[Some(pages(10)), None, Some(pages(18))]);
    assert_eq!(one_missing.known(), None);
}

/// Lines, pages and the files inside a folder are counted in the forms the interface's language has for a count,
/// such as Arabic's for two.
#[test]
fn the_dock_counts_in_the_forms_of_the_interfaces_language() {
    use super::sentence::inside_words;
    use glint_model::format::plural;
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    let texts = [a_file("a.txt"), a_file("b.txt")];
    let pdfs = [a_file("a.pdf"), a_file("b.pdf")];
    let (said, two) = speaking(Language::Ar, || {
        let said = [
            deep_of(&texts, &[Some(lines(1, false)), Some(lines(1, false))]).known(),
            deep_of(&pdfs, &[Some(pages(1)), Some(pages(1))]).known(),
            Some(inside_words(2)),
        ];
        (said, [plural(2, "line"), plural(2, "page"), plural(2, "file")])
    });
    for (said, two) in said.iter().zip(&two) {
        let said = said.as_deref().unwrap_or_default();
        assert!(said.contains(two.as_str()), "{said} says {two}");
    }
}

#[test]
fn counts_deep_with_nothing_known_is_exactly_the_counts() {
    let none = Deep::default();
    let items_only = Summary {
        shown: 25,
        ..Summary::default()
    };
    let hidden = Summary {
        shown: 25,
        hidden: 3,
        ..Summary::default()
    };
    let with_bytes = selected_of(2, 25, 48 * 1024, 2);
    for s in [&items_only, &hidden, &with_bytes, &Summary::default()] {
        assert_eq!(counts_deep(s, &none), counts(s));
    }
    assert_eq!(counts_deep(&with_bytes, &none), "25 items · 2 selected items · 48 KB");
}

#[test]
fn counts_deep_says_the_folders_weight_and_the_files_inside_or_the_files_detail() {
    let folder_known = Deep {
        bytes: Some(3_435_973_837),
        inside: Some(1204),
        facts: Vec::new(),
        done: true,
    };
    assert_eq!(
        counts_deep(&selected_of(1, 25, 0, 0), &folder_known),
        "25 items · 1 selected item · 3.2 GB · 1,204 files inside"
    );
    let lines_known = Deep {
        facts: vec![fact("1,230 lines", Worth::Full)],
        ..Deep::default()
    };
    assert_eq!(
        counts_deep(&selected_of(2, 25, 48 * 1024, 2), &lines_known),
        "25 items · 2 selected items · 48 KB · 1,230 lines"
    );
    let one_file = Deep {
        inside: Some(1),
        bytes: Some(10),
        ..Deep::default()
    };
    assert_eq!(
        counts_deep(&selected_of(1, 5, 0, 0), &one_file),
        "5 items · 1 selected item · 10 B · 1 file inside"
    );
}

/// The counts and what is known of the selection are set apart as the language sets apart facts on one line: the
/// pseudo-language marks each joint, which a hard-coded " · " left out.
#[test]
fn the_counts_and_what_is_known_are_set_apart_as_the_language_sets_apart_facts() {
    use glint_model::aware::{Sums, copied_hash};
    use glint_model::i18n::{Language, speaking};
    let brackets = |text: &str| text.matches('[').count();
    let s = Summary {
        hidden: 3,
        ..selected_of(2, 25, 48 * 1024, 2)
    };
    let lines_known = Deep {
        facts: vec![fact("1,230 lines", Worth::Full)],
        ..Deep::default()
    };
    let (line, deep_line, parts) = speaking(Language::Pseudo, || {
        let mut parts = count_parts(&s);
        parts.push(format_size(48 * 1024));
        (counts(&s), counts_deep(&s, &lines_known), parts)
    });
    let own: usize = parts.iter().map(|part| brackets(part)).sum();
    // Items, hidden, selected and the size: a joint between each two.
    assert_eq!(brackets(&line), own + 3, "{line}");
    // The counts, the size and the lines: two joints in the counts and two after them.
    assert_eq!(brackets(&deep_line), own + 4, "{deep_line}");

    // A video's size and length.
    let video = [a_file("a.mp4")];
    let (detail, played) = speaking(Language::Pseudo, || {
        let detail = deep_of(&video, &[Some(media(1920, 1080, 151.))]).known();
        (detail.unwrap_or_default(), length(151.))
    });
    assert_eq!(brackets(&detail), brackets(&played) + 1, "{detail}");

    // A file's lines and the copied checksum it matches.
    let sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let copied = copied_hash(sha).expect("a checksum");
    let summed = |more: Probed| Probed {
        sums: Some(Sums {
            sha256: Some(sha.into()),
            ..Sums::default()
        }),
        ..more
    };
    let one = [a_file("notes.txt")];
    let said = |answer: Probed, copied: Option<&glint_model::aware::CopiedHash>| {
        deep_with(&one, &|_| Some(answer.clone()), copied)
            .known()
            .unwrap_or_default()
    };
    let (both, lines_alone, matches) = speaking(Language::Pseudo, || {
        (
            said(summed(lines(1230, false)), Some(&copied)),
            said(lines(1230, false), None),
            said(summed(Probed::default()), Some(&copied)),
        )
    });
    assert_eq!(
        brackets(&both),
        brackets(&lines_alone) + brackets(&matches) + 1,
        "{both}"
    );
}

/// The selection's size keeps its reading order in an Arabic line, as the bar's other sizes do. Without an embedding, a
/// size at the end of a right-to-left line shows as "KB 48".
#[test]
fn the_docks_sizes_keep_their_reading_order_in_arabic() {
    use glint_model::i18n::{Language, speaking};
    let folder = selected_of(1, 25, 0, 0);
    let deep = Deep {
        bytes: Some(48 * 1024),
        inside: Some(40),
        ..Deep::default()
    };
    let files = selected_of(2, 25, 48 * 1024, 2);
    speaking(Language::Ar, || {
        let size = crate::kit::ltr_unit(format_size(48 * 1024)).to_string();
        for brief in [false, true] {
            let line = words(&pieces_in(&folder, &deep, brief));
            assert!(line.contains(&size), "brief {brief}: {line}");
        }
        let line = words(&pieces_in(&files, &Deep::default(), false));
        assert!(line.ends_with(&size), "{line}");
    });
}

/// The selection's size is said once, whatever the language. The dock found it at the end of the counts by its
/// English joint, which an Arabic line doesn't end with (it holds the size in a left-to-right embedding), so the size
/// stayed in the counts and was said again after them.
#[test]
fn the_selections_size_is_said_once_in_every_language() {
    use glint_model::i18n::{Language, speaking};
    let s = selected_of(2, 25, 48 * 1024, 2);
    for language in [
        Language::En,
        Language::De,
        Language::Ar,
        Language::Ru,
        Language::Es,
        Language::Pl,
        Language::PtBr,
        Language::He,
        Language::Vi,
        Language::Uk,
        Language::Pseudo,
    ] {
        for brief in [false, true] {
            let (line, size) = speaking(language, || {
                (words(&pieces_in(&s, &Deep::default(), brief)), format_size(48 * 1024))
            });
            assert_eq!(
                line.matches(size.as_str()).count(),
                1,
                "{language:?}, brief {brief}: {line}"
            );
        }
    }
}

#[test]
fn the_end_notices_a_changing_folder_before_a_nearly_full_drive_and_otherwise_nothing() {
    let full = drive("C:\\", DriveKind::Fixed, 200 * GB, 10 * GB);
    let pulse = [1u8; 30];
    let changed = ChangedSince {
        last: 7,
        files: vec!["C:\\a\\one.txt".into(), "C:\\a\\two.txt".into()],
    };
    assert_eq!(
        insight("C:\\a", Some(pulse), Some(&changed), std::slice::from_ref(&full)),
        Some(Insight::Changing(pulse))
    );
    assert_eq!(
        insight("C:\\a", None, Some(&changed), std::slice::from_ref(&full)),
        Some(Insight::Since { files: 2, last: 7 })
    );
    assert_eq!(
        insight("c:\\A\\b", None, None, std::slice::from_ref(&full)),
        Some(Insight::NearlyFull("C:".into()))
    );
    assert_eq!(
        insight("", Some(pulse), Some(&changed), std::slice::from_ref(&full)),
        None
    );
}

#[test]
fn the_chip_says_how_many_files_changed_and_since_when() {
    const DAY: i64 = 24 * 60 * 60 * 1000;
    let now = 1_700_000_000_000;
    let time = |ms| match dated(ms, now).expect("it is a date") {
        Dated::Today(time) | Dated::Yesterday(time) | Dated::Other(time) => time,
    };
    let (today, yesterday, before) = (now - 60_000, now - DAY, now - 3 * DAY);
    let said = |files, last| speaking(Language::En, || since_words(files, last, now));
    assert_eq!(said(1, today), format!("1 file changed since {}", time(today)));
    assert_eq!(said(3, today), format!("3 files changed since {}", time(today)));
    let words = format!("3 files changed since yesterday {}", time(yesterday));
    assert_eq!(said(3, yesterday), words);
    assert_eq!(said(3, before), format!("3 files changed since {}", time(before)));
}

#[gpui_kit::test]
fn the_chip_tells_of_the_files_that_changed_since_the_folder_was_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut win = window(cx);
    let hour = 60 * 60 * 1000;
    let last = now_ms() - hour;
    let files = [("older.txt", last - hour), ("new.txt", last + hour / 2)];
    let files = files.map(|(name, written)| file("C:\\back", name, 1, written));
    win.disk.folder("C:\\back", files.to_vec());
    with_explorer(&mut win, |explorer, cx| {
        let mut app = AppState::default();
        app.record_visit(&Location::parse("C:\\back"), last);
        explorer.set_memory(Memory::from_app_state(app), cx);
    });
    go(&mut win, "C:\\a");
    assert!(!testing::has_id(&mut win.visual, "status-insight"), "it was never open");
    go(&mut win, "C:\\back");
    let explorer = win.explorer.clone();
    let changed = explorer.read_with(&win.visual, |explorer, _| {
        let tab = explorer.active_tab().expect("a tab is open");
        tab.changed_since().map(|changed| changed.files.len())
    });
    assert_eq!(changed, Some(1));
    let words = since_words(1, last, now_ms());
    assert!(has(&mut win, &words), "{words}");
    testing::click(&mut win.visual, "status-insight");
    let events = win.events.borrow().clone();
    assert!(
        matches!(events.as_slice(), [StatusBarEvent::Insight(Insight::Since { .. })]),
        "{events:?}"
    );
    with_explorer(&mut win, Explorer::select_changed);
    assert!(!has(&mut win, &words), "they were pointed at");
}

/// The window opens the map of the drive at one press of it, and closes it at the next.
#[gpui_kit::test]
fn a_key_on_the_nearly_full_chip_presses_it_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut win = window(cx);
    win.disk
        .set_drives(vec![drive("C:\\", DriveKind::Fixed, 200 * GB, 10 * GB)]);
    with_explorer(&mut win, |e, cx| e.refresh_drives(cx).detach());
    go(&mut win, "C:\\a");
    assert!(has(&mut win, "C: is nearly full"));
    let chip = win.bar.read_with(&win.visual, |bar, _| bar.insight_focus.clone());
    win.visual.update(|window, cx| window.focus(&chip, cx));
    for (at, key) in ["enter", "space"].into_iter().enumerate() {
        testing::press(&mut win.visual, key);
        let pressed = vec![StatusBarEvent::Insight(Insight::NearlyFull("C:".into())); at + 1];
        assert_eq!(*win.events.borrow(), pressed, "{key}");
    }
}

#[test]
fn a_drive_is_nearly_full_only_when_both_the_share_and_the_room_are_small() {
    let big_room = drive("C:\\", DriveKind::Fixed, 2000 * GB, 100 * GB);
    assert_eq!(insight("C:\\a", None, None, &[big_room]), None, "5% but 100 GB free");
    let roomy = drive("C:\\", DriveKind::Fixed, 100 * GB, 20 * GB);
    assert_eq!(insight("C:\\a", None, None, &[roomy]), None, "20% free");
    let network = drive("Z:\\", DriveKind::Network, 100 * GB, GB);
    assert_eq!(insight("Z:\\a", None, None, &[network]), None, "never a network drive");
    let other = drive("D:\\", DriveKind::Fixed, 100 * GB, GB);
    assert_eq!(
        insight("C:\\a", None, None, &[other]),
        None,
        "another drive's space says nothing"
    );
    let unknown_size = drive("C:\\", DriveKind::Fixed, 0, 0);
    assert_eq!(insight("C:\\a", None, None, &[unknown_size]), None);
}

/// Every probe Aware starts, and how to answer it.
type Senders = Rc<RefCell<Vec<async_channel::Sender<Answer>>>>;

struct Win {
    visual: VisualTestContext,
    bar: Entity<StatusBar>,
    explorer: Entity<Explorer>,
    senders: Senders,
    events: Rc<RefCell<Vec<StatusBarEvent>>>,
    disk: FakeDisk,
}

struct Frame {
    bar: Entity<StatusBar>,
}

impl Render for Frame {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        col().size_full().justify_end().child(self.bar.clone())
    }
}

pub(super) fn a_quiet_index() -> Source {
    let answer = Index {
        state: IndexState::Off,
        version: None,
        volumes: vec![],
        error: None,
    };
    Source {
        status: Arc::new(move || {
            let now = answer.clone();
            Box::pin(async move { Ok(now) })
        }),
        enable: Arc::new(|| Box::pin(async { Err(IndexError::Failed("not in a test".to_string())) })),
    }
}

/// `C:\a` (a folder, three files), `C:\big` (a hundred files); a bar over them with Aware behind it, whose probe
/// answers only what the test sends.
fn window(cx: &mut TestAppContext) -> Win {
    cx.update(testing::init);
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\",
        vec![folder("C:\\", "a"), folder("C:\\", "big"), folder("C:\\", "busy")],
    );
    disk.folder(
        "C:\\a",
        vec![
            folder("C:\\a", "sub"),
            file("C:\\a", "one.txt", 100, 10),
            file("C:\\a", "two.txt", 300, 30),
        ],
    );
    disk.folder("C:\\a\\sub", vec![file("C:\\a\\sub", "deep.txt", 1, 1)]);
    // A folder with files written just now (`old.txt` a minute ago) and one written a moment ago.
    let now = now_ms();
    disk.folder(
        "C:\\busy",
        vec![
            folder("C:\\busy", "sub"),
            file("C:\\busy", "old.txt", 70, now - 60_000),
            file("C:\\busy", "build.bin", 2_000, now - 5_000),
            file("C:\\busy", "log.txt", 500, now - 100),
            file("C:\\busy", "تقرير.pdf", 9_000, now - 3_000),
        ],
    );
    disk.folder(
        "C:\\big",
        (0..100)
            .map(|n| file("C:\\big", &format!("f{n:03}.txt"), 10, 5))
            .collect(),
    );
    disk.set_drives(vec![drive("C:\\", DriveKind::Fixed, 500 * GB, 200 * GB)]);
    let senders: Senders = Rc::default();
    let recorded = senders.clone();
    let sources = Sources {
        probe: Rc::new(move |_, _, _| {
            let (sender, receiver) = async_channel::unbounded();
            recorded.borrow_mut().push(sender);
            receiver
        }),
        ..Sources::still()
    };
    cx.update(|cx| {
        explorer::init_with(cx, disk.source());
        super::init_with(cx, a_quiet_index());
    });
    let explorer = cx.update(|cx| explorer::explorer(cx));
    // The drives are read before Aware starts: it asks only about files on fixed drives.
    let task = explorer.update(cx, Explorer::refresh_drives);
    cx.foreground_executor().block_test(task);
    cx.update(|cx| aware::init_with(cx, sources));
    let (mut visual, frame) = testing::open_window(cx, |window, cx| {
        let bar = cx.new(|cx| StatusBar::new(window, cx));
        cx.new(|_| Frame { bar })
    });
    let bar = visual.update(|_, cx| frame.read(cx).bar.clone());
    let events: Rc<RefCell<Vec<StatusBarEvent>>> = Rc::default();
    let heard = events.clone();
    visual.update(|_, cx| {
        cx.subscribe(&bar, move |_, event: &StatusBarEvent, _| {
            heard.borrow_mut().push(event.clone());
        })
        .detach();
    });
    Win {
        visual,
        bar,
        explorer,
        senders,
        events,
        disk,
    }
}

fn go(win: &mut Win, path: &str) {
    let explorer = win.explorer.clone();
    let location = Location::parse(path);
    win.visual.update(|_, cx| {
        explorer.update(cx, |e, cx| e.navigate(location.clone(), NavOptions::default(), cx));
    });
    win.visual.run_until_parked();
}

fn with_explorer(win: &mut Win, f: impl FnOnce(&mut Explorer, &mut Context<Explorer>)) {
    let explorer = win.explorer.clone();
    win.visual.update(|_, cx| explorer.update(cx, f));
    win.visual.run_until_parked();
}

/// Lets time pass: the selection settles, and what Aware was told is applied.
fn wait(win: &mut Win, ms: u64) {
    win.visual.executor().advance_clock(Duration::from_millis(ms));
    win.visual.run_until_parked();
}

fn has(win: &mut Win, label: &str) -> bool {
    win.visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find_by_label(label).is_some()
    })
}

fn answer(win: &mut Win, call: usize, path: &str, part: Part) {
    let sender = win.senders.borrow()[call].clone();
    assert!(
        sender
            .try_send(Answer {
                path: path.into(),
                part,
            })
            .is_ok()
    );
    wait(win, 50);
}

#[gpui_kit::test]
fn a_selected_folders_inside_is_said_in_the_dock_once_it_is_known_and_again_when_it_is_done(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut win = window(cx);
    go(&mut win, "C:\\a");
    with_explorer(&mut win, |e, cx| e.select_only(Some(Path::new("C:\\a\\sub")), cx));
    assert!(
        has(&mut win, "3 items · 1 selected item"),
        "nothing is said that isn't known"
    );
    // The selection settles, and Aware asks about the folder.
    wait(&mut win, 200);
    assert_eq!(win.senders.borrow().len(), 1, "one look at the one selected folder");
    answer(&mut win, 0, "C:\\a\\sub", Part::Inside(ins(40, 5000, false)));
    let growing = format!("3 items · 1 selected item · {} · 40 files inside", format_size(5000));
    assert!(has(&mut win, &growing), "{growing}");
    answer(&mut win, 0, "C:\\a\\sub", Part::Inside(ins(1204, 3 * GB, true)));
    let done = format!(
        "3 items · 1 selected item · {} · 1,204 files inside",
        format_size(3 * GB)
    );
    assert!(has(&mut win, &done), "{done}");
}

/// Both dates, or none of them.
fn both(on: bool) -> StatusDates {
    StatusDates {
        created: on,
        modified: on,
    }
}

/// Issue #187: the dates are in the bar once Settings say so.
#[gpui_kit::test]
fn the_dates_of_what_is_selected_are_in_the_bar_only_once_they_are_chosen(cx: &mut TestAppContext) {
    use glint_model::format::format_date;
    let _guard = testing::lock();
    let mut win = window(cx);
    let changed = 1_700_000_000_000;
    win.disk.folder(
        "C:\\dated",
        vec![folder("C:\\dated", "sub"), file("C:\\dated", "a.txt", 100, changed)],
    );
    go(&mut win, "C:\\dated");
    with_explorer(&mut win, |e, cx| e.select_only(Some(Path::new("C:\\dated\\a.txt")), cx));
    wait(&mut win, 200);
    let made = 1_600_000_000_000;
    answer(&mut win, 0, "C:\\dated\\a.txt", Part::Created(made));
    let counts = "2 items · 1 selected item · 100 B";
    assert!(has(&mut win, counts));
    let choose = |win: &mut Win, on| {
        win.visual
            .update(|_, cx| crate::state::update(cx, |s| s.status.dates = both(on)));
        win.visual.run_until_parked();
    };
    choose(&mut win, true);
    let date = |ms| format_date(ms, None, i18n::language());
    let dated = format!("{counts} · Created {} · Modified {}", date(made), date(changed));
    assert!(has(&mut win, &dated), "{dated}");
    choose(&mut win, false);
    assert!(has(&mut win, counts));
}

#[gpui_kit::test]
fn a_selection_of_a_hundred_files_is_not_looked_into_by_the_bar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut win = window(cx);
    go(&mut win, "C:\\big");
    let rows = win
        .explorer
        .read_with(&win.visual, |e, _| e.active_tab().map(|tab| tab.rows.clone()))
        .unwrap_or_default();
    with_explorer(&mut win, |e, cx| e.select_all(&rows, cx));
    assert!(has(&mut win, "100 items · 1000 B in all · 100 selected items · 1000 B"));
    assert!(
        win.bar.read_with(&win.visual, |bar, _| bar.selected.is_empty()),
        "the bar keeps none to look at"
    );
    with_explorer(&mut win, |e, cx| {
        e.select_only(Some(Path::new("C:\\big\\f001.txt")), cx);
    });
    assert_eq!(win.bar.read_with(&win.visual, |bar, _| bar.selected.len()), 1);
}

#[gpui_kit::test]
fn the_chip_says_changing_now_when_the_folder_is_written_to_and_pressing_it_tells_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut win = window(cx);
    go(&mut win, "C:\\a");
    assert!(!has(&mut win, "Changing now"), "nothing is changing");
    for _ in 0..3 {
        win.visual
            .update(|_, cx| core_bridge::emit(cx, CoreEvent::DirChanged("C:\\a".into())));
    }
    win.visual.run_until_parked();
    assert!(has(&mut win, "Changing now"));
    assert_eq!(
        win.visual.update(|window, cx| {
            window.render_frame(cx);
            window
                .try_find_by_label("Changing now")
                .and_then(|element| element.role())
        }),
        Some(Role::Button)
    );
    let chip = bounds(&mut win, "status-insight").expect("the chip").center();
    let expanded = |win: &mut Win| testing::by_id(&mut win.visual, "status-insight").expanded();
    assert!(testing::has_a_tip(&mut win.visual, chip));
    assert_eq!(expanded(&mut win), Some(false));
    press_chip(&mut win);
    assert!(has(&mut win, "Files being written") || has(&mut win, "Nothing is being written right now"));
    assert!(!testing::has_a_tip(&mut win.visual, chip), "it would lie over the list");
    assert_eq!(expanded(&mut win), Some(true));
    assert!(
        win.events.borrow().is_empty(),
        "pressing the chip opens the list, it doesn't leave the folder"
    );
    // The popover's own button is the way to the window's Recent changes.
    win.visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("activity-recent", cx);
    });
    win.visual.run_until_parked();
    let events = win.events.borrow().clone();
    assert!(
        matches!(events.as_slice(), [StatusBarEvent::Insight(Insight::Changing(_))]),
        "{events:?}"
    );
    assert!(
        !has(&mut win, "Nothing is being written right now"),
        "the popover closed"
    );
}

#[gpui_kit::test]
fn the_chip_and_the_words_still_draw_mirrored(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut win = window(cx);
    go(&mut win, "C:\\a");
    testing::set_rtl(true);
    for _ in 0..3 {
        win.visual
            .update(|_, cx| core_bridge::emit(cx, CoreEvent::DirChanged("C:\\a".into())));
    }
    win.visual.run_until_parked();
    with_explorer(&mut win, |e, cx| e.select_only(Some(Path::new("C:\\a\\one.txt")), cx));
    let drawn = has(&mut win, "Changing now") && has(&mut win, "3 items · 1 selected item · 100 B");
    testing::set_rtl(false);
    assert!(drawn);
}

#[gpui_kit::test]
fn without_aware_the_bar_says_what_it_says_today_and_has_no_chip(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let disk = FakeDisk::new();
    disk.folder("C:\\", vec![file("C:\\", "a.txt", 7, 1)]);
    cx.update(|cx| {
        explorer::init_with(cx, disk.source());
        super::init_with(cx, a_quiet_index());
    });
    let (mut visual, frame) = testing::open_window(cx, |window, cx| {
        let bar = cx.new(|cx| StatusBar::new(window, cx));
        cx.new(|_| Frame { bar })
    });
    let _ = &frame;
    let explorer = cx.update(|cx| explorer::explorer(cx));
    visual.update(|_, cx| {
        explorer.update(cx, |e, cx| {
            e.navigate(Location::from_path("C:\\"), NavOptions::default(), cx);
        });
    });
    visual.run_until_parked();
    visual.update(|_, cx| explorer.update(cx, |e, cx| e.select_only(Some(Path::new("C:\\a.txt")), cx)));
    visual.run_until_parked();
    let found = visual.update(|window, cx| {
        window.render_frame(cx);
        (
            window
                .try_find_by_label("1 item · 7 B in all · 1 selected item · 7 B")
                .is_some(),
            window.try_find_by_label("Changing now").is_some(),
        )
    });
    assert_eq!(found, (true, false));
}

/// Puts the bar in the dock with `side` pixels at each end beside the island, as the window tells it.
fn beside(win: &mut Win, side: f32) {
    dock(win, side, false);
}

/// The same, where the two ends may `meet`: no island is between them.
fn dock(win: &mut Win, each: f32, meet: bool) {
    let bar = win.bar.clone();
    win.visual.update(|_, cx| {
        bar.read(cx).ends().set(Ends { each, meet });
        bar.update(cx, |_, cx| cx.notify());
    });
    win.visual.run_until_parked();
}

fn bounds(win: &mut Win, id: &'static str) -> Option<Bounds<Pixels>> {
    win.visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(id).map(|element| element.bounds())
    })
}

/// The island is over the bar's middle: an end at the wrong edge is under it.
#[gpui_kit::test]
fn the_counts_are_at_the_bars_start_and_the_folders_news_at_its_end(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut win = window(cx);
    go(&mut win, "C:\\a");
    change(&mut win, "C:\\a");
    for side in [0., 400., 100., 60.] {
        beside(&mut win, side);
        for rtl in [false, true] {
            testing::set_rtl(rtl);
            win.visual.update(|window, _| window.refresh());
            let mut at = |id| bounds(&mut win, id).expect(id);
            let (bar, counts, news) = (at("status-bar"), at("status-counts"), at("status-insight"));
            // From the bar's start edge to the counts, and from its end edge to the news.
            let (start, end) = if rtl {
                (bar.right() - counts.right(), news.left() - bar.left())
            } else {
                (counts.left() - bar.left(), bar.right() - news.right())
            };
            testing::set_rtl(false);
            assert!(start <= px(24.), "rtl {rtl}, side {side}: {counts:?} in {bar:?}");
            assert!(end <= px(24.), "rtl {rtl}, side {side}: {news:?} in {bar:?}");
        }
    }
}

/// [#208](https://github.com/shadijhade/glint/issues/208): the words ended at the middle of the bar, also where no
/// toolbar was there.
#[gpui_kit::test]
fn the_words_go_on_until_they_meet_the_end_where_no_island_is_between_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut win = window(cx);
    win.visual.simulate_resize(size(px(1100.), px(600.)));
    go(&mut win, "C:\\a");
    win.visual
        .update(|_, cx| crate::state::update(cx, |settings| settings.status.dates = both(true)));
    with_explorer(&mut win, |e, cx| e.select_only(Some(Path::new("C:\\a\\one.txt")), cx));
    win.visual.run_until_parked();
    let whole = bounds(&mut win, "status-bar").expect("the bar").size.width;
    // As the window has it: half of what is between the margins.
    let each = f32::from(whole) / 2. - 24.;
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        dock(&mut win, each, false);
        let cut = bounds(&mut win, "status-counts").expect("the words");
        dock(&mut win, each, true);
        let words = bounds(&mut win, "status-counts").expect("the words");
        let button = bounds(&mut win, "status-bar-xray").expect("X-Ray");
        let end = bounds(&mut win, "status-bar-details").expect("the end");
        testing::set_rtl(false);
        assert!(cut.size.width <= px(each), "rtl {rtl}: {cut:?}");
        assert!(
            words.size.width > cut.size.width,
            "rtl {rtl}: {words:?}, {cut:?} before"
        );
        let apart = if rtl {
            button.left() - end.right()
        } else {
            end.left() - button.right()
        };
        assert!(apart >= px(15.5), "rtl {rtl}: {button:?} and {end:?}");
    }
}

/// How much fits goes by the room that the end leaves, and not by what it says just now.
#[gpui_kit::test]
fn the_sentence_is_on_one_line_where_the_end_leaves_room_for_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut win = window(cx);
    go(&mut win, "C:\\a");
    with_explorer(&mut win, |e, cx| e.select_only(Some(Path::new("C:\\a\\one.txt")), cx));
    let (whole, brief) = ("3 items · 1 selected item · 100 B", "1 selected item · 100 B");
    dock(&mut win, 320., false);
    assert!(has(&mut win, brief));
    dock(&mut win, 320., true);
    assert!(has(&mut win, whole));
    change(&mut win, "C:\\a");
    assert!(has(&mut win, "Changing now") && has(&mut win, whole), "nothing moves");
    dock(&mut win, 250., true);
    assert!(has(&mut win, brief));
    // The times at its end take most of that.
    win.visual
        .update(|_, cx| crate::state::update(cx, |settings| settings.status.hide_times = true));
    assert!(has(&mut win, whole));
    // The dates would be the first to go: there are two lines until they have room too.
    win.visual
        .update(|_, cx| crate::state::update(cx, |settings| settings.status.dates = both(true)));
    win.visual.run_until_parked();
    let height = |win: &mut Win| bounds(win, "status-counts").expect("the words").size.height;
    let two_lines = height(&mut win);
    dock(&mut win, 390., true);
    assert!(height(&mut win) < two_lines, "{two_lines:?}");
    // Nobody is told a date of several.
    dock(&mut win, 250., true);
    assert_eq!(height(&mut win), two_lines);
    with_explorer(&mut win, |e, cx| e.toggle_selected(Path::new("C:\\a\\two.txt"), cx));
    assert!(height(&mut win) < two_lines);
}

/// What a screen reader hears of the bar holds no direction controls. The drawn words keep a size's reading order in
/// an Arabic line with an embedding, which the label carried too, and which a braille display shows as cells.
#[gpui_kit::test]
fn the_bars_labels_carry_no_direction_controls_in_arabic(cx: &mut TestAppContext) {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    let mut win = window(cx);
    go(&mut win, "C:\\a");
    with_explorer(&mut win, |e, cx| e.select_only(Some(Path::new("C:\\a\\one.txt")), cx));
    win.visual.run_until_parked();
    let (label, size) = speaking(Language::Ar, || {
        let label = win.visual.update(|window, cx| {
            window.refresh();
            window.render_frame(cx);
            window
                .try_find("status-counts")
                .and_then(|e| e.label().map(str::to_string))
        });
        (label, crate::kit::spoken(format_size(100)))
    });
    let label = label.expect("the bar's words");
    assert!(label.contains(size.as_str()), "{label:?}");
    assert!(!label.contains(['\u{202A}', '\u{202C}']), "{label:?}");
}

#[gpui_kit::test]
fn beside_the_island_the_words_fold_to_two_lines_then_to_none_and_the_chip_to_its_picture(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut win = window(cx);
    go(&mut win, "C:\\a");
    with_explorer(&mut win, |e, cx| e.select_only(Some(Path::new("C:\\a\\one.txt")), cx));
    for _ in 0..3 {
        win.visual
            .update(|_, cx| core_bridge::emit(cx, CoreEvent::DirChanged("C:\\a".into())));
    }
    win.visual.run_until_parked();

    // Wide ends: the whole sentence on one line, and the chip's words.
    beside(&mut win, 400.);
    assert!(has(&mut win, "3 items · 1 selected item · 100 B"));
    let one_line = bounds(&mut win, "status-counts").expect("the words").size.height;
    let whole = bounds(&mut win, "status-insight").expect("the chip").size.width;

    // Bug: with less room than the sentence takes in German, it was cut at the size of what is selected.
    beside(&mut win, 300.);
    assert!(has(&mut win, "1 selected item · 100 B"));

    // Tight ends: the words start at the selection, on two lines no wider than the end; the chip says less.
    beside(&mut win, 100.);
    assert!(
        has(&mut win, "1 selected item · 100 B"),
        "the words start at the selection"
    );
    let counts = bounds(&mut win, "status-counts").expect("the words");
    assert!(counts.size.height > one_line, "two lines: {counts:?} over {one_line:?}");
    assert!(counts.size.width <= px(100.), "{counts:?}");
    let short = bounds(&mut win, "status-insight").expect("the chip").size.width;
    assert!(short < whole, "fewer words: {short:?} < {whole:?}");
    assert!(has(&mut win, "Changing now"), "a screen reader is told the same");

    // Less still: the chip is its picture alone.
    beside(&mut win, 60.);
    let picture = bounds(&mut win, "status-insight").expect("the chip").size.width;
    assert!(picture < short, "{picture:?} < {short:?}");
    assert!(has(&mut win, "Changing now"));

    // No room for a word: none is drawn, and the end is gone.
    beside(&mut win, 40.);
    let counts = bounds(&mut win, "status-counts");
    assert!(counts.is_none_or(|counts| counts.size.width == px(0.)), "{counts:?}");
    assert!(bounds(&mut win, "status-insight").is_none(), "no chip without room");
}

/// Issue #187: words as long as the room, as the dates are, went on past it with X-Ray after them, which cut them where
/// they start in a window that reads from right to left.
#[gpui_kit::test]
fn beside_the_island_the_words_and_the_button_after_them_have_the_room_together(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut win = window(cx);
    go(&mut win, "C:\\a");
    win.visual
        .update(|_, cx| crate::state::update(cx, |settings| settings.status.dates = both(true)));
    with_explorer(&mut win, |e, cx| e.select_only(Some(Path::new("C:\\a\\one.txt")), cx));
    win.visual.run_until_parked();
    let (mut most, mut seen) = (px(0.), false);
    for side in [240., 270., 300., 330., 360.] {
        beside(&mut win, side);
        let words = bounds(&mut win, "status-counts").expect("the words");
        most = most.max(words.size.width);
        if let Some(button) = bounds(&mut win, "status-bar-xray") {
            seen = true;
            assert!(
                button.right() - words.left() <= px(side + 0.5),
                "{side}: {words:?} and {button:?}"
            );
        }
    }
    assert!(seen, "X-Ray is there");
    assert!(most > px(200.), "the words are long: {most:?}");
}

/// Bug: "3.0 GB · 1,204 files inside" ended in "1,2…" where there was no room for all of it, which is another number.
#[gpui_kit::test]
fn beside_the_island_no_number_of_the_words_is_cut(cx: &mut TestAppContext) {
    use crate::components::shortened::drawn_instead;
    let _guard = testing::lock();
    let mut win = window(cx);
    go(&mut win, "C:\\a");
    with_explorer(&mut win, |e, cx| e.select_only(Some(Path::new("C:\\a\\sub")), cx));
    wait(&mut win, 200);
    // Of a folder that takes a while the numbers come more than once, and roll from one to the next.
    answer(&mut win, 0, "C:\\a\\sub", Part::Inside(ins(400, GB, false)));
    answer(&mut win, 0, "C:\\a\\sub", Part::Inside(ins(1204, 3 * GB, true)));
    let size = format_size(3 * GB);
    let few = format!("{size}…");
    let mut drawn = |side, id: &'static str| {
        beside(&mut win, side);
        drawn_instead(&mut win.visual, id)
    };
    // Two lines: what is known of what is selected is the second.
    assert_eq!(drawn(300., "status-known"), None, "all of it is there");
    assert_eq!(drawn(140., "status-known").as_ref(), Some(&few));
    // One line.
    assert_eq!(drawn(600., "status-facts"), None);
    let some = format!("3 items · 1 selected item · {few}");
    assert_eq!(drawn(384., "status-facts"), Some(some));
}

/// What the end says of how the folder was read is whole in any room: where a part of it has none, it isn't there.
#[gpui_kit::test]
fn beside_the_island_no_part_of_how_the_folder_was_read_is_cut(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut win = window(cx);
    go(&mut win, "C:\\a");
    let mut widest = px(0.);
    for side in (4_u8..30).map(|step| f32::from(step) * 16.) {
        beside(&mut win, side);
        let Some(button) = bounds(&mut win, "status-bar-details") else {
            continue;
        };
        let bar = bounds(&mut win, "status-bar").expect("the bar");
        assert!(
            button.left() >= bar.right() - px(16. + side + 1.),
            "side {side}: {button:?} in {bar:?}"
        );
        assert!(button.size.width >= widest, "with more room it says no less");
        widest = button.size.width;
    }
    assert!(widest > px(100.), "it says something at last: {widest:?}");
}

/// Beside the island what is selected has a line of its own, and a folder's size comes under it a moment after
/// the folder is selected. The line's room is kept for that moment, so what is selected does not move when the
/// size comes. Kept for nothing, the room is given up: what is selected glides to the bar's middle, stays there
/// on the next folder, and glides up again when a line does come. With motion reduced it is simply there.
#[gpui_kit::test]
fn the_line_under_what_is_selected_has_its_room_before_it_comes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for reduced in [false, true] {
        let mut win = window(cx);
        go(&mut win, "C:\\a");
        beside(&mut win, 100.);
        win.visual.update(|_, cx| cx.set_reduce_motion(reduced));
        // A file's size is known with the file: two lines.
        with_explorer(&mut win, |e, cx| e.select_only(Some(Path::new("C:\\a\\one.txt")), cx));
        let two = bounds(&mut win, "status-counts").expect("the words");
        // A folder: nothing is known of it yet, and its line has its room.
        with_explorer(&mut win, |e, cx| e.select_only(Some(Path::new("C:\\a\\sub")), cx));
        assert!(has(&mut win, "1 selected item"), "nothing is said that isn't known");
        assert_eq!(bounds(&mut win, "status-counts"), Some(two), "reduced {reduced}");
        // The selection settles, Aware asks, and the answer comes within the moment: nothing has moved.
        wait(&mut win, 200);
        answer(&mut win, 0, "C:\\a\\sub", Part::Inside(ins(40, 5000, true)));
        assert_eq!(bounds(&mut win, "status-counts"), Some(two), "reduced {reduced}");

        // A folder Aware gets no answer about: the room is kept while it looks, and then given up.
        go(&mut win, "C:\\");
        with_explorer(&mut win, |e, cx| e.select_only(Some(Path::new("C:\\big")), cx));
        assert_eq!(bounds(&mut win, "status-counts"), Some(two), "reduced {reduced}");
        wait(&mut win, 200);
        wait(&mut win, 800);
        assert_eq!(bounds(&mut win, "status-counts"), Some(two), "it is still looking");
        wait(&mut win, 1010);
        let alone = bounds(&mut win, "status-counts").expect("the words");
        let step = (two.size.height - alone.size.height) / 2.;
        assert!(step > px(2.), "one line: {alone:?} after {two:?}");
        let sunk = alone.top() - two.top();
        if reduced {
            assert!((sunk - step).abs() < px(0.5), "there at once: {sunk:?} of {step:?}");
        } else {
            assert!(sunk < step - px(2.), "on its way there: {sunk:?} of {step:?}");
            wait(&mut win, 400);
        }
        let alone = bounds(&mut win, "status-counts").expect("the words");
        assert!(
            (alone.top() - two.top() - step).abs() < px(0.5),
            "{alone:?} after {two:?}"
        );
        // The next folder nothing is known of: what is selected stays where it is.
        with_explorer(&mut win, |e, cx| e.select_only(Some(Path::new("C:\\busy")), cx));
        assert_eq!(bounds(&mut win, "status-counts"), Some(alone), "reduced {reduced}");
        wait(&mut win, 100);
        assert_eq!(bounds(&mut win, "status-counts"), Some(alone), "reduced {reduced}");
        // An answer comes after all: what is selected goes up to make room, at a glide.
        wait(&mut win, 100);
        let asked = win.senders.borrow().len();
        let told = Answer {
            path: "C:\\busy".into(),
            part: Part::Inside(ins(100, 1000, true)),
        };
        assert!(win.senders.borrow()[asked - 1].try_send(told).is_ok());
        wait(&mut win, 20);
        let came = bounds(&mut win, "status-counts").expect("the words");
        assert_eq!(came.size.height, two.size.height, "reduced {reduced}");
        if reduced {
            assert_eq!(came, two);
        } else {
            assert!(came.top() - two.top() > px(2.), "on its way up: {came:?} to {two:?}");
            wait(&mut win, 400);
            assert_eq!(bounds(&mut win, "status-counts"), Some(two));
        }
        win.visual.update(|_, cx| cx.set_reduce_motion(true));
    }
}

/// The folder is written to: three notices, so the chip says "Changing now".
fn change(win: &mut Win, folder: &str) {
    for _ in 0..3 {
        let folder = folder.to_string();
        win.visual
            .update(|_, cx| core_bridge::emit(cx, CoreEvent::DirChanged(folder)));
    }
    win.visual.run_until_parked();
}

fn press_chip(win: &mut Win) {
    win.visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("status-insight", cx);
    });
    win.visual.run_until_parked();
}

fn listed(win: &mut Win) -> Vec<(String, u64)> {
    win.bar.read_with(&win.visual, |bar, _| {
        bar.feed.items.iter().map(|w| (w.name.clone(), w.size)).collect()
    })
}

#[gpui_kit::test]
fn the_popover_lists_the_files_written_now_newest_first_with_their_size_and_how_long_ago(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut win = window(cx);
    go(&mut win, "C:\\busy");
    change(&mut win, "C:\\busy");
    assert!(has(&mut win, "Changing now"));
    assert!(
        win.bar.read_with(&win.visual, |bar, _| !bar.feed.open),
        "closed until it is pressed"
    );
    press_chip(&mut win);
    assert!(win.bar.read_with(&win.visual, |bar, _| bar.feed.open));
    assert_eq!(
        listed(&mut win),
        vec![
            ("log.txt".to_string(), 500),
            ("تقرير.pdf".to_string(), 9_000),
            ("build.bin".to_string(), 2_000),
        ],
        "newest first; a folder and a file written a minute ago are not being written"
    );
    assert!(has(&mut win, "3 files being written"));
    assert!(
        has(&mut win, &format!("build.bin, {}, 5 s ago", format_size(2_000)))
            || has(&mut win, &format!("build.bin, {}, 6 s ago", format_size(2_000)))
    );
    // Pressing the chip again, or Escape, closes it.
    press(&mut win, "escape");
    assert!(
        win.bar.read_with(&win.visual, |bar, _| !bar.feed.open),
        "Escape closes it"
    );
    assert!(!has(&mut win, "Files being written"));
}

fn press(win: &mut Win, key: &str) {
    testing::press(&mut win.visual, key);
}

#[gpui_kit::test]
fn the_popover_looks_again_while_it_is_open_and_shows_what_windows_says_of_a_growing_file(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut win = window(cx);
    go(&mut win, "C:\\busy");
    change(&mut win, "C:\\busy");
    // Windows says the log has grown since the folder was read.
    let now = now_ms();
    win.bar.update(&mut win.visual, |bar, _| {
        bar.stat_with(Arc::new(move |path| path.ends_with("log.txt").then_some((8_000, now))));
    });
    press_chip(&mut win);
    assert_eq!(listed(&mut win)[0], ("log.txt".to_string(), 500));
    wait(&mut win, 500);
    assert_eq!(
        listed(&mut win)[0],
        ("log.txt".to_string(), 8_000),
        "the size as it grows"
    );
    assert!(win.bar.read_with(&win.visual, |bar, _| bar.feed.items[0].growing));
    assert!(has(&mut win, &format!("log.txt, {}, just now", format_size(8_000))));
    // Closed, nothing looks any more.
    press(&mut win, "escape");
    assert!(win.bar.read_with(&win.visual, |bar, _| bar.feed.poll.is_none()));
}

#[gpui_kit::test]
fn pressing_a_file_in_the_popover_selects_it_and_closes_the_popover(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut win = window(cx);
    go(&mut win, "C:\\busy");
    change(&mut win, "C:\\busy");
    press_chip(&mut win);
    win.visual.update(|window, cx| {
        window.render_frame(cx);
        window.click(("activity-file", 1usize), cx);
    });
    win.visual.run_until_parked();
    let selected = win.explorer.read_with(&win.visual, |e, _| {
        e.active_tab().map(|tab| tab.selection.to_vec()).unwrap_or_default()
    });
    assert_eq!(selected, vec!["C:\\busy\\تقرير.pdf".to_string()]);
    assert!(win.bar.read_with(&win.visual, |bar, _| !bar.feed.open));
}

#[gpui_kit::test]
fn the_switch_in_the_popover_freezes_the_folders_order_and_a_chip_says_so_until_it_is_pressed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut win = window(cx);
    go(&mut win, "C:\\busy");
    change(&mut win, "C:\\busy");
    assert!(!has(&mut win, "Order frozen"), "not frozen unless asked");
    press_chip(&mut win);
    win.visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("activity-freeze", cx);
    });
    win.visual.run_until_parked();
    let frozen = |win: &mut Win| {
        win.explorer
            .read_with(&win.visual, |e, _| e.is_frozen(e.active_tab_id()))
    };
    assert!(frozen(&mut win));
    assert!(has(&mut win, "Order frozen"), "the chip says so");

    // A file arrives: the chip counts it, and the rows keep their order, the new file last.
    let mut entries = vec![
        folder("C:\\busy", "sub"),
        file("C:\\busy", "old.txt", 70, 1),
        file("C:\\busy", "build.bin", 2_000, 1),
        file("C:\\busy", "log.txt", 500, 1),
        file("C:\\busy", "تقرير.pdf", 9_000, 1),
    ];
    entries.push(file("C:\\busy", "aaa-new.txt", 1, 1));
    win.disk.folder("C:\\busy", entries);
    with_explorer(&mut win, |e, cx| e.reload(None, cx).detach());
    let names: Vec<String> = win.explorer.read_with(&win.visual, |e, _| {
        e.active_tab()
            .map(|tab| tab.rows.iter().map(|row| row.name.clone()).collect())
            .unwrap_or_default()
    });
    assert_eq!(names.last().map(String::as_str), Some("aaa-new.txt"), "{names:?}");
    assert!(has(&mut win, "Order frozen · 1 new"));

    // Pressing the chip sorts once and the chip goes.
    win.visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("status-frozen", cx);
    });
    win.visual.run_until_parked();
    assert!(!frozen(&mut win));
    assert!(!has(&mut win, "Order frozen · 1 new"));
    let names: Vec<String> = win.explorer.read_with(&win.visual, |e, _| {
        e.active_tab()
            .map(|tab| tab.rows.iter().map(|row| row.name.clone()).collect())
            .unwrap_or_default()
    });
    assert_eq!(names.first().map(String::as_str), Some("sub"), "folders first");
    assert_eq!(
        names.get(1).map(String::as_str),
        Some("aaa-new.txt"),
        "sorted by name again: {names:?}"
    );
}

#[gpui_kit::test]
fn the_frozen_chip_and_the_popover_draw_mirrored_with_arabic_names(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut win = window(cx);
    go(&mut win, "C:\\busy");
    change(&mut win, "C:\\busy");
    with_explorer(&mut win, |e, cx| e.set_frozen(None, true, cx));
    testing::set_rtl(true);
    press_chip(&mut win);
    let drawn = has(&mut win, "Order frozen")
        && win.bar.read_with(&win.visual, |bar, _| {
            bar.feed.items.iter().any(|w| w.name == "تقرير.pdf")
        });
    testing::set_rtl(false);
    assert!(drawn);
}

#[gpui_kit::test]
fn the_chip_for_a_frozen_list_folds_like_the_dock_does(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut win = window(cx);
    go(&mut win, "C:\\busy");
    with_explorer(&mut win, |e, cx| e.set_frozen(None, true, cx));
    beside(&mut win, 400.);
    assert!(has(&mut win, "Order frozen"));
    let whole = bounds(&mut win, "status-frozen").expect("the chip").size.width;
    beside(&mut win, 100.);
    let short = bounds(&mut win, "status-frozen").expect("the chip").size.width;
    assert!(short < whole, "fewer words: {short:?} < {whole:?}");
    beside(&mut win, 60.);
    let picture = bounds(&mut win, "status-frozen").expect("the chip").size.width;
    assert!(picture < short, "{picture:?} < {short:?}");
    assert!(has(&mut win, "Order frozen"), "a screen reader is told the same");
}
