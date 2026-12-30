use super::values::full_date_title;
use super::*;
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::explorer::{self, Hit};
use crate::testing;
use glint_model::entries::OnDisk;
use glint_model::i18n::{Language, speaking};
use gpui_kit::TestAppContext;
use std::sync::Arc;

#[test]
fn a_place_in_a_document_is_said_in_the_interfaces_language() {
    let said = |label: &str| {
        let hit = Hit {
            line: Some(1),
            label: Some(label.into()),
            first: None,
            parts: Vec::new(),
        };
        place_of(&hit).replace(['\u{2068}', '\u{2069}'], "")
    };
    let labels = ["p. 3", "slide 2", "¶ 12", "chapter 4", "line 5", "Kosten, row 43"];
    let german = ["Seite 3", "Folie 2", "¶ 12", "Kapitel 4", "Zeile 5", "Kosten, Zeile 43"];
    speaking(Language::De, || assert_eq!(labels.map(said), german));
}

#[test]
fn the_flash_holds_then_fades_to_nothing() {
    assert_eq!(flash_strength(0.), 1.);
    assert_eq!(flash_strength(0.2), 1.);
    let (a, b, c) = (flash_strength(0.3), flash_strength(0.5), flash_strength(0.9));
    assert!(1. > a && a > b && b > c && c > 0., "{a} {b} {c}");
    assert_eq!(flash_strength(1.), 0.);
    assert_eq!(flash_strength(2.), 0.);
}

#[test]
fn a_folder_has_a_size_only_where_the_index_gave_one() {
    let dir = folder("C:\\x", "docs");
    assert_eq!(
        size_of(&dir, false, None),
        None,
        "a folder in a plain listing has none until it is measured"
    );
    assert_eq!(size_of(&dir, true, None), None, "fd's results come without a size (0)");
    let mut sized = folder("C:\\x", "docs");
    sized.size = 4096;
    assert_eq!(size_of(&sized, true, None), Some(4096));
    assert_eq!(size_of(&file("C:\\x", "a.txt", 10, 0), false, None), Some(10));
    // A folder measured here has the size measured, and a search result keeps the index's.
    let measured = HashMap::from([("docs".to_string(), 7_000u64)]);
    assert_eq!(size_of(&dir, false, Some(&measured)), Some(7_000));
    assert_eq!(size_of(&dir, true, Some(&measured)), None);
    assert_eq!(size_of(&sized, true, Some(&measured)), Some(4096));
    assert_eq!(size_of(&folder("C:\\x", "other"), false, Some(&measured)), None);
}

#[test]
fn a_folder_being_measured_says_so_until_it_has_a_size() {
    let dir = folder("C:\\x", "docs");
    assert_eq!(size_words(&dir, None, true), "…");
    assert_eq!(size_words(&dir, None, false), "");
    assert_eq!(
        size_words(&dir, Some(2048), true),
        "2.0 KB",
        "a measured folder keeps its size"
    );
    let a_file = file("C:\\x", "a.txt", 10, 0);
    assert_eq!(size_words(&a_file, Some(10), true), "10 B");
}

#[test]
fn a_file_brings_what_it_takes_up_on_the_disk_and_a_folder_has_it_once_measured() {
    let mut a_file = file("C:\\x", "a.txt", 10, 0);
    assert_eq!(on_disk_of(&a_file, None), None);
    a_file.on_disk = OnDisk::of(4096);
    let docs = folder("C:\\x", "docs");
    let mut sizes = Sizes {
        by_name: Arc::new(HashMap::from([("docs".to_string(), 7_000)])),
        measuring: false,
        on_disk: None,
        reads_the_disk: true,
    };
    assert_eq!(on_disk_of(&a_file, Some(&sizes)), Some(4096));
    assert_eq!(on_disk_of(&docs, Some(&sizes)), None, "it is still being read");
    sizes.on_disk = Some(Arc::new(HashMap::from([("docs".to_string(), 0)])));
    assert_eq!(on_disk_of(&docs, Some(&sizes)), Some(0));
    assert_eq!(on_disk_of(&folder("C:\\x", "other"), Some(&sizes)), None);
}

#[gpui_kit::test]
fn only_a_folder_that_can_take_files_is_a_drop_target(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    cx.update(|cx| explorer::init_with(cx, FakeDisk::new().source()));
    let with = |dir: &str, name: &str, attrs: u32| {
        let mut folder = folder(dir, name);
        folder.attrs |= attrs;
        folder
    };
    let (zip, rar) = ("C:\\x\\photos.zip", "C:\\x\\photos.rar");
    let yes = [
        with("C:\\x", "docs", 0),
        with(zip, "2024", attr::IN_ARCHIVE),
        with(&format!("{zip}\\2024"), "summer", attr::IN_ARCHIVE),
    ];
    let no = [
        with("C:\\x", "locked", attr::CLOSED),
        with("C:\\x", "gone", attr::RECYCLED),
        with(rar, "2024", attr::IN_ARCHIVE),
        with(&format!("{zip}\\inner.zip"), "2024", attr::IN_ARCHIVE),
        file("C:\\x", "a.txt", 1, 0),
    ];
    cx.update(|cx| {
        let explorer = explorer::explorer(cx).read(cx);
        for entry in &yes {
            assert_eq!(drop_path(entry, explorer), Some(entry.path.as_path()));
        }
        for entry in &no {
            assert_eq!(drop_path(entry, explorer), None, "{}", entry.path.display());
        }
    });
}

#[test]
fn a_bar_shows_only_from_forty_percent_of_the_biggest() {
    assert_eq!(size_percent(Some(100), 100), 100);
    assert_eq!(size_percent(Some(40), 100), 40);
    assert_eq!(size_percent(Some(39), 100), 0);
    assert_eq!(size_percent(Some(0), 100), 0);
    assert_eq!(size_percent(None, 100), 0);
    assert_eq!(size_percent(Some(5), 0), 0);
    // Halves round up.
    assert_eq!(size_percent(Some(405), 1000), 41);
}

#[test]
fn hidden_and_cut_items_are_dimmed() {
    let plain = file("C:\\x", "a.txt", 1, 0);
    assert!(!is_dim(&plain, false));
    assert!(is_dim(&plain, true), "cut");
    let mut hidden = file("C:\\x", ".secret", 1, 0);
    hidden.attrs |= attr::HIDDEN;
    assert!(is_dim(&hidden, false));
}

#[test]
fn what_a_file_says_of_itself_is_added_to_its_rows_description() {
    let plain = MediaCells::default();
    let txt = file("C:\\x", "a.txt", 1, 0);
    assert_eq!(describe_row(&txt, "1 B", "", &plain), "TXT file, 1 B");
    let said = MediaCells {
        taken: "Mar 3".into(),
        dimensions: "10 × 20".into(),
        duration: "3:05".into(),
        frame_rate: "25 fps".into(),
        artist: "Nour".into(),
        ..MediaCells::default()
    };
    let mp3 = file("C:\\x", "a.mp3", 3_000_000, 0);
    assert_eq!(
        describe_row(&mp3, "3 MB", "", &said),
        "MP3 audio, 3 MB, Mar 3, 10 × 20, 3:05, 25 fps, Nour"
    );
}

#[test]
fn the_entries_on_some_lines_are_the_rows_there() {
    use crate::explorer::Rows;
    let rows = Rows::identity(vec![file("C:\\x", "a", 1, 0), file("C:\\x", "b", 1, 0)].into());
    let names =
        |lines: std::ops::Range<usize>| -> Vec<String> { entries_on(&rows, lines).map(|e| e.name.clone()).collect() };
    assert_eq!(names(0..2), ["a", "b"]);
    assert_eq!(names(1..9), ["b"], "past the end is left out");
}

#[test]
fn a_row_is_described_by_what_it_has() {
    let none = MediaCells::default();
    assert_eq!(
        describe_row(&file("C:\\x", "a.pdf", 12_000, 0), "12 KB", "Today 9:31 PM", &none),
        "PDF document, 12 KB, Today 9:31 PM"
    );
    assert_eq!(
        describe_row(&folder("C:\\x", "docs"), "", "Today 9:31 PM", &none),
        "File folder, Today 9:31 PM"
    );
    assert_eq!(describe_row(&folder("C:\\x", "docs"), "", "", &none), "File folder");
    // The facts are set apart by the catalog's comma, which the pseudo-language brackets with them.
    let pseudo = speaking(Language::Pseudo, || {
        describe_row(&folder("C:\\x", "docs"), "", "Today", &none)
    });
    assert!(pseudo.ends_with(", Today ·]"), "{pseudo}");
}

/// Each count takes its language's form for its number, as Arabic has more than one and other: the pseudo-language
/// brackets the sentence and each count in it.
#[test]
fn the_inside_files_counts_take_their_languages_forms() {
    use glint_model::i18n::{Language, speaking};
    for (lines, files) in [(1, 1), (3, 1), (4, 2)] {
        let pseudo = speaking(Language::Pseudo, || lines_in_files(lines, files));
        assert_eq!(pseudo.matches('[').count(), 3, "{pseudo}");
    }
    let english = |lines, files| speaking(Language::En, || lines_in_files(lines, files)).to_string();
    assert_eq!(english(1, 1), "1 line in 1 file");
    assert_eq!(english(3, 1), "3 lines in 1 file");
    assert_eq!(english(12, 2), "12 lines in 2 files");
}

/// A header's count and a file's more line take the forms the interface's language has for a count, such as
/// Arabic's for two, and a header sets its count and size apart with the language's separator.
#[test]
fn a_headers_count_and_the_more_line_take_their_languages_forms() {
    use super::values::{header_count, more_lines};
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    let english = |count, size| speaking(Language::En, || header_count(count, size));
    assert_eq!(english(1, None), "1 item");
    assert_eq!(
        english(1204, Some(2048)),
        format!("1,204 items · {}", format_size(2048))
    );
    assert_eq!(speaking(Language::En, || more_lines(1)), "1 more matching line");
    let (header, more, items, lines) = speaking(Language::Ar, || {
        (
            header_count(2, None),
            more_lines(2),
            plural(2, "item"),
            plural(2, "more matching line"),
        )
    });
    assert_eq!(header, items);
    assert_eq!(more, lines.as_str());
    // The pseudo-language words the catalog's "{line} · {part}" as "[{line} · {part} ·]".
    let pseudo = speaking(Language::Pseudo, || {
        (header_count(3, Some(2048)), plural(3, "item"), format_size(2048))
    });
    assert_eq!(pseudo.0, format!("[{} · {} ·]", pseudo.1, pseudo.2));
}

#[test]
fn the_date_titles_are_made_for_the_tooltip_only() {
    assert_eq!(full_date_title(0, false), "");
    let ms = 1_700_000_000_000;
    assert_eq!(full_date_title(ms, false).as_ref(), format_full_date(ms));
    assert!(
        full_date_title(ms, true).starts_with("Deleted "),
        "the Recycle Bin's title says so"
    );
}
