//! Tests of Batch rename.

use super::dialog::{BatchRenameDialog, edit_runs, open, open_with, ready_line, whole_number};
use super::engine::{
    CaseMode, Conflict, Item, MarkText, Media, Moment, Rules, Simulation, TOKENS, iso_date, mark_text, pad_start,
    simulate, split_stem_ext, transform_case, validate_target_name, wants_details, wants_marks,
};
use super::model::{
    Applied, BatchRename, DiffCache, LastBatch, RenameMode, Source, SourceError, gather, remember, renamed,
};
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::kit::prelude::*;
use crate::testing::{has_id, role_of, settle, window};
use crate::{explorer, testing};
use glint_core::batch_rename::{self, BatchRenameResult, RenamePair};
use glint_model::chardiff::Edit;
use glint_model::cut::Cut;
use glint_model::location::Location;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

fn item(dir: &str, name: &str) -> Item {
    Item {
        path: format!("{dir}\\{name}"),
        name: name.to_string(),
        dir: false,
        modified: 0,
    }
}

fn folder_item(dir: &str, name: &str) -> Item {
    Item {
        dir: true,
        ..item(dir, name)
    }
}

fn rules(pattern: &str) -> Rules {
    Rules {
        pattern: pattern.to_string(),
        ..Rules::default()
    }
}

fn names(sim: &Simulation) -> Vec<&str> {
    sim.rows.iter().map(|r| r.new_name.as_str()).collect()
}

fn run(items: &[Item], rules: &Rules) -> Simulation {
    simulate(items, &HashSet::new(), rules, None, None, 0)
}

#[test]
fn where_stems_and_extensions_split() {
    assert_eq!(split_stem_ext("report.final.pdf", false), ("report.final", "pdf"));
    assert_eq!(split_stem_ext("backup.tar.gz", false), ("backup", "tar.gz"));
    assert_eq!(split_stem_ext("Makefile", false), ("Makefile", ""));
    // A leading dot starts the name; a folder has no extension.
    assert_eq!(split_stem_ext(".gitignore", false), (".gitignore", ""));
    assert_eq!(split_stem_ext("v1.2", true), ("v1.2", ""));
    assert_eq!(split_stem_ext("تقرير.pdf", false), ("تقرير", "pdf"));
    assert_eq!(split_stem_ext("trailing.", false), ("trailing", ""));
}

#[test]
fn each_case_mode_changes_a_name() {
    assert_eq!(transform_case("My File", CaseMode::Lower), "my file");
    assert_eq!(transform_case("My File", CaseMode::Upper), "MY FILE");
    assert_eq!(transform_case("My File", CaseMode::None), "My File");
    assert_eq!(transform_case("my_file-name.v2", CaseMode::Title), "My File Name V2");
    assert_eq!(transform_case("myFileName", CaseMode::Snake), "my_file_name");
    assert_eq!(transform_case("My File  Name", CaseMode::Kebab), "my-file-name");
    // Digits followed by a capital split too; capitals in a row don't.
    assert_eq!(transform_case("IMG2Final", CaseMode::Snake), "img2_final");
    assert_eq!(transform_case("HTTPServer", CaseMode::Snake), "httpserver");
    // Nothing but separators: left as it was.
    assert_eq!(transform_case("___", CaseMode::Snake), "___");
    assert_eq!(transform_case("", CaseMode::Title), "");
    assert_eq!(transform_case("تقرير", CaseMode::Title), "تقرير");
}

#[test]
fn target_names_are_checked_as_windows_does() {
    assert_eq!(validate_target_name(""), Some(Conflict::Empty));
    assert_eq!(validate_target_name(".."), Some(Conflict::Empty));
    assert_eq!(validate_target_name("a "), Some(Conflict::EndsWithSpaceOrPeriod));
    assert_eq!(validate_target_name("a."), Some(Conflict::EndsWithSpaceOrPeriod));
    assert_eq!(validate_target_name("a:b.txt"), Some(Conflict::InvalidCharacters));
    assert_eq!(validate_target_name("a\u{1}b"), Some(Conflict::InvalidCharacters));
    assert_eq!(validate_target_name("con.txt"), Some(Conflict::ReservedName));
    assert_eq!(validate_target_name("LPT3"), Some(Conflict::ReservedName));
    // Windows counts UTF-16 units, of which 😀 has two.
    assert_eq!(validate_target_name(&"a".repeat(255)), None);
    assert_eq!(validate_target_name(&"a".repeat(256)), Some(Conflict::TooLong));
    assert_eq!(validate_target_name(&"😀".repeat(128)), Some(Conflict::TooLong));
    assert_eq!(validate_target_name("console.txt"), None);
    assert_eq!(validate_target_name("تقرير 1.pdf"), None);
    assert_eq!(Conflict::Empty.message(), "Name cannot be empty");
    assert_eq!(Conflict::Exists.message(), "Already exists in folder");
}

#[test]
fn dates_are_iso_in_local_time_and_zero_is_the_epoch() {
    assert_eq!(iso_date(Moment::local(0)), "1970-01-01");
    // Local time is within a day of UTC's.
    let noon = 19_797 * 86_400_000 + 43_200_000;
    let shown = iso_date(Moment::local(noon));
    assert!(
        ["2024-03-14", "2024-03-15", "2024-03-16"].contains(&shown.as_str()),
        "{shown}"
    );
    assert_eq!(shown.len(), 10);
}

#[test]
fn numbers_count_from_start_by_step_and_pad() {
    let items = [item("C:\\a", "x.txt"), item("C:\\a", "y.txt"), item("C:\\a", "z.txt")];
    let r = Rules {
        start: 8,
        step: 2,
        ..rules("{nnn}-{nn}-{n}")
    };
    assert_eq!(
        names(&run(&items, &r)),
        ["008-08-8.txt", "010-10-10.txt", "012-12-12.txt"]
    );
    // The padding keeps a sign where it is: "-5" padded to 3 is "0-5".
    assert_eq!(pad_start(-5, 3), "0-5");
    assert_eq!(pad_start(1234, 3), "1234");
    let r = Rules {
        start: 0,
        step: -1,
        ..rules("{n}")
    };
    assert_eq!(names(&run(&items, &r)), ["0.txt", "-1.txt", "-2.txt"]);
}

#[test]
fn a_pattern_without_ext_keeps_the_extension_and_with_ext_decides_it() {
    let items = [
        item("C:\\a", "one.TXT"),
        folder_item("C:\\a", "dir.d"),
        item("C:\\a", "bare"),
    ];
    let sim = run(&items, &rules("{name}_new"));
    assert_eq!(names(&sim), ["one_new.TXT", "dir.d_new", "bare_new"]);
    let sim = run(&items, &rules("{name}.{ext}"));
    assert_eq!(names(&sim), ["one.TXT", "dir.d.", "bare."]);
    // "bare." and "dir.d." end in a period: flagged, as Windows would drop it.
    assert_eq!(sim.rows[0].conflict, None);
    assert_eq!(sim.rows[1].conflict, Some(Conflict::EndsWithSpaceOrPeriod));
    assert!(!sim.rows[0].changed);
}

#[test]
fn a_word_case_style_keeps_the_extension_a_pattern_puts_in() {
    let items = [
        item("C:\\a", "My Photo.JPG"),
        item("C:\\a", "Old Backup.tar.gz"),
        item("C:\\a", "README"),
        folder_item("C:\\a", "My.Dir"),
    ];
    let cased = |case_mode| {
        let sim = run(
            &items,
            &Rules {
                case_mode,
                ..rules("{name}.{ext}")
            },
        );
        names(&sim).iter().map(ToString::to_string).collect::<Vec<_>>()
    };
    assert_eq!(
        cased(CaseMode::Snake),
        ["my_photo.JPG", "old_backup.tar.gz", "readme.", "my_dir"]
    );
    assert_eq!(
        cased(CaseMode::Kebab),
        ["my-photo.JPG", "old-backup.tar.gz", "readme.", "my-dir"]
    );
    assert_eq!(
        cased(CaseMode::Title),
        ["My Photo.JPG", "Old Backup.tar.gz", "Readme.", "My Dir"]
    );
    // Lowercase and UPPERCASE change every letter the pattern makes, the extension's too.
    assert_eq!(
        cased(CaseMode::Lower),
        ["my photo.jpg", "old backup.tar.gz", "readme.", "my.dir."]
    );
    // Without {ext} the extension is put back after the case, and the dots of the name are separators.
    let sim = run(
        &[item("C:\\a", "report.v2.PDF")],
        &Rules {
            case_mode: CaseMode::Snake,
            ..rules("{name}")
        },
    );
    assert_eq!(names(&sim), ["report_v2.PDF"]);
}

#[test]
fn the_other_tokens_read_the_folder_and_the_date() {
    let mut one = item("C:\\Photos\\Trip", "a.jpg");
    one.modified = 0;
    let sim = run(&[one], &rules("{parent}-{date}"));
    assert_eq!(names(&sim), ["Trip-1970-01-01.jpg"]);
    // A drive's root is "C:", which Windows refuses in a name.
    let sim = run(&[item("C:", "a.jpg")], &rules("{parent}"));
    assert_eq!(sim.rows[0].new_name, "C:.jpg");
    assert_eq!(sim.rows[0].conflict, Some(Conflict::InvalidCharacters));
}

#[test]
fn tokens_are_replaced_in_order_so_a_stem_with_one_is_numbered() {
    let sim = run(&[item("C:\\a", "x{n}y.txt")], &rules("{name}"));
    assert_eq!(names(&sim), ["x1y.txt"]);
}

#[test]
fn media_tokens_use_the_details_and_fall_back_to_the_date() {
    let items = [item("C:\\m", "a.mp3"), item("C:\\m", "b.mp3"), item("C:\\m", "c.mp3")];
    let mut media = HashMap::new();
    media.insert(
        items[0].path.clone(),
        Some(Media {
            artist: Some("Fairuz: Live".into()),
            title: Some("  Habaytak  ".into()),
            album: Some("A/B".into()),
            track: Some(3),
            camera: Some("Canon".into()),
            taken: Some(Moment::utc(1_710_504_000_000)),
        }),
    );
    media.insert(items[1].path.clone(), None);
    let r = rules("{track} {artist} - {title} [{album}] {camera}");
    let sim = simulate(&items, &HashSet::new(), &r, Some(&media), None, 0);
    assert_eq!(
        names(&sim),
        [
            "03 Fairuz_ Live - Habaytak [A_B] Canon.mp3",
            "  -  [] .mp3",
            "  -  [] .mp3"
        ]
    );
    // Unknown details are empty text; `{taken}` is the item's own date.
    let sim = simulate(&items, &HashSet::new(), &rules("{taken}"), Some(&media), None, 0);
    assert_eq!(sim.rows[1].new_name, "1970-01-01.mp3");
    assert_eq!(sim.rows[0].new_name, "2024-03-15.mp3");
    // Without any details yet the same fallbacks hold.
    assert_eq!(run(&items, &rules("{artist}")).rows[0].new_name, ".mp3");
    assert!(wants_details("a{camera}") && !wants_details("{name}{n}"));
}

fn marked(entries: &[(&Item, &str, &[&str])]) -> MarkText {
    let labels = glint_model::marks::default_labels();
    entries
        .iter()
        .map(|(item, label, tags)| {
            let marks = glint_model::marks::Marks {
                label: (!label.is_empty()).then(|| label.to_string()),
                tags: tags.iter().map(ToString::to_string).collect(),
                comment: None,
            };
            (item.path.clone(), mark_text(&labels, &marks))
        })
        .collect()
}

#[test]
fn label_and_tags_fill_a_pattern_and_are_empty_where_the_item_has_none() {
    let items = [item("C:\\w", "report.pdf"), item("C:\\w", "plain.pdf")];
    let map = marked(&[(&items[0], "Green", &["work", "q3"])]);
    let sim = simulate(&items, &HashSet::new(), &rules("{label} {name}"), None, Some(&map), 0);
    // With none, the space beside the token goes with it: "plain.pdf", never " plain.pdf" or "plain .pdf".
    assert_eq!(names(&sim), ["Green report.pdf", "plain.pdf"]);
    let sim = simulate(&items, &HashSet::new(), &rules("{name} {tags}"), None, Some(&map), 0);
    assert_eq!(names(&sim), ["report work q3.pdf", "plain.pdf"]);
    let sim = simulate(
        &items,
        &HashSet::new(),
        &rules("{label} {tags} {name}"),
        None,
        Some(&map),
        0,
    );
    assert_eq!(names(&sim), ["Green work q3 report.pdf", "plain.pdf"]);
    // Without a map (not read yet) both are empty.
    assert_eq!(run(&items, &rules("[{label}{tags}]")).rows[0].new_name, "[].pdf");
    assert!(wants_marks("a{tags}") && wants_marks("{label}") && !wants_marks("{name}{taken}"));
}

#[test]
fn a_color_tag_reads_as_the_label_and_a_renamed_label_by_its_new_name() {
    let items = [item("C:\\w", "a.pdf")];
    let map = marked(&[(&items[0], "", &["Red", "work"])]);
    let sim = simulate(&items, &HashSet::new(), &rules("{label}|{tags}"), None, Some(&map), 0);
    assert_eq!(names(&sim), ["Red|work.pdf"]);
    let mut labels = glint_model::marks::default_labels();
    labels[0].name = "Important".into();
    labels[0].was = vec!["Red".into()];
    let marks = glint_model::marks::Marks {
        label: Some("Red".into()),
        tags: vec!["work".into()],
        comment: None,
    };
    assert_eq!(
        mark_text(&labels, &marks),
        ("Important".to_string(), "work".to_string())
    );
}

#[test]
fn a_tag_with_a_slash_or_colon_is_refused_and_stays_in_the_items_folder() {
    let items = [item("C:\\w", "a.pdf"), item("C:\\w", "b.pdf")];
    let map = marked(&[(&items[0], "", &["a/b"]), (&items[1], "", &["c:d"])]);
    let sim = simulate(&items, &HashSet::new(), &rules("{name} {tags}"), None, Some(&map), 0);
    for row in &sim.rows {
        assert_eq!(row.conflict, Some(Conflict::InvalidCharacters));
        assert!(row.to.starts_with("C:\\w\\"), "{}", row.to);
    }
    assert_eq!(sim.conflict_count, 2);
}

#[test]
fn arabic_label_and_tags_fill_the_pattern() {
    let items = [item("C:\\w", "تقرير.pdf")];
    let map = marked(&[(&items[0], "مهم", &["عمل", "تقرير"])]);
    let sim = simulate(
        &items,
        &HashSet::new(),
        &rules("{label} {name} {tags}"),
        None,
        Some(&map),
        0,
    );
    assert_eq!(names(&sim), ["مهم تقرير عمل تقرير.pdf"]);
}

/// Measured: a thousand items with `{label}` and a map of their marks. Run with `--ignored --nocapture`.
#[test]
#[ignore = "a measurement for a person to read, run by hand with --nocapture"]
fn measure_simulating_a_thousand_items_with_label() {
    let items: Vec<Item> = (0..1000).map(|i| item("C:\\w", &format!("file {i}.pdf"))).collect();
    let map: MarkText = items
        .iter()
        .map(|i| (i.path.clone(), ("Important".to_string(), "work q3".to_string())))
        .collect();
    let r = rules("{label} {name}");
    let start = std::time::Instant::now();
    let sim = simulate(&items, &HashSet::new(), &r, None, Some(&map), 0);
    println!("simulate, 1000 items with {{label}}: {:?}", start.elapsed());
    assert_eq!(sim.rows.len(), 1000);
}

#[test]
fn find_and_replace_is_plain_text_unless_regex_and_ignores_case_unless_asked() {
    let items = [item("C:\\a", "Price$&tax IMG_001.txt"), item("C:\\a", "img_002.txt")];
    // Plain: the text is taken as typed, and so is the replacement: $ stays $.
    let r = Rules {
        find: "img_".into(),
        replace: "$&Photo$1_".into(),
        ..rules("{name}")
    };
    assert_eq!(
        names(&run(&items, &r)),
        ["Price$&tax $&Photo$1_001.txt", "$&Photo$1_002.txt"]
    );
    // Match case leaves the capitals alone.
    let r = Rules {
        case_sensitive: true,
        ..r
    };
    assert_eq!(names(&run(&items, &r)), ["Price$&tax IMG_001.txt", "$&Photo$1_002.txt"]);
    // Dots and brackets in plain text are plain.
    let dotted = [item("C:\\a", "a.b (1).txt"), item("C:\\a", "axb (1).txt")];
    let r = Rules {
        find: ".b (1)".into(),
        replace: "_".into(),
        ..rules("{name}")
    };
    assert_eq!(names(&run(&dotted, &r)), ["a_.txt", "axb (1).txt"]);
}

#[test]
fn regex_replacements_read_capture_groups_the_js_way() {
    let items = [item("C:\\a", "IMG_0042.jpg"), item("C:\\a", "other.jpg")];
    let r = Rules {
        find: r"^IMG_(\d+)".into(),
        replace: "Photo_$1".into(),
        use_regex: true,
        ..rules("{name}")
    };
    let sim = run(&items, &r);
    assert_eq!(names(&sim), ["Photo_0042.jpg", "other.jpg"]);
    assert!(sim.regex_error.is_none());
    assert_eq!((sim.changed_count, sim.conflict_count), (1, 0));
    // Anchors work on each stem, not on the whole list.
    let r = Rules {
        find: "^(.)".into(),
        replace: "<$1>".into(),
        use_regex: true,
        ..rules("{name}")
    };
    assert_eq!(names(&run(&items, &r)), ["<I>MG_0042.jpg", "<o>ther.jpg"]);
    // Case is ignored by default for a regex too, even when it has a capital.
    let r = Rules {
        find: "OTHER".into(),
        replace: "x".into(),
        use_regex: true,
        ..rules("{name}")
    };
    assert_eq!(names(&run(&items, &r)), ["IMG_0042.jpg", "x.jpg"]);
}

#[test]
fn a_broken_pattern_is_reported_and_renames_nothing() {
    let items = [item("C:\\a", "a.txt")];
    let r = Rules {
        find: "(".into(),
        replace: "x".into(),
        use_regex: true,
        ..rules("{name}")
    };
    let sim = run(&items, &r);
    let error = sim.regex_error.clone().expect("an error").to_string();
    assert!(!error.contains('\n') && !error.is_empty(), "{error}");
    assert_eq!(names(&sim), ["a.txt"]);
    assert_eq!(sim.changed_count, 0);
    // The same text, as plain text, is fine.
    let plain = Rules { use_regex: false, ..r };
    assert!(run(&items, &plain).regex_error.is_none());
}

#[test]
fn collisions_in_the_batch_and_on_disk_are_flagged() {
    let items = [item("C:\\a", "a.txt"), item("C:\\a", "b.txt"), item("C:\\a", "c.txt")];
    // Two items to one name: both flagged, whatever the letters' case.
    let sim = run(&items, &rules("same"));
    assert_eq!(names(&sim), ["same.txt"; 3]);
    assert!(sim.rows.iter().all(|r| r.conflict == Some(Conflict::Duplicate)));
    assert_eq!(sim.conflict_count, 3);
    let r = Rules {
        case_mode: CaseMode::Upper,
        ..rules("x")
    };
    assert_eq!(run(&items, &r).conflict_count, 3);
    // On disk: only when the name changes (an item that keeps its name isn't "already there").
    let existing: HashSet<String> = ["new.txt".to_string(), "a.txt".to_string()].into();
    let sim = simulate(&items[..1], &existing, &rules("new"), None, None, 0);
    assert_eq!(sim.rows[0].conflict, Some(Conflict::Exists));
    let sim = simulate(&items[..1], &existing, &rules("{name}"), None, None, 0);
    assert_eq!(sim.rows[0].conflict, None);
    assert_eq!(sim.changed_count, 0);
    // Two items to one name in the batch, one of them keeping its own, are both flagged.
    let pair = [item("C:\\a", "1.txt"), item("C:\\a", "2.txt")];
    let r = Rules {
        find: "1".into(),
        replace: "2".into(),
        ..rules("{name}")
    };
    let sim = run(&pair, &r);
    assert_eq!(names(&sim), ["2.txt", "2.txt"]);
    assert_eq!(sim.conflict_count, 2);
    // A swap inside the batch is no collision, as core renames in two steps. A name the batch leaves is free.
    let swap = Rules {
        start: 2,
        step: -1,
        ..rules("{n}")
    };
    let sim = run(&pair, &swap);
    assert_eq!(names(&sim), ["2.txt", "1.txt"]);
    assert_eq!(sim.conflict_count, 0);
    let three = [item("C:\\a", "1.txt"), item("C:\\a", "2.txt"), item("C:\\a", "3.txt")];
    let shifted = Rules {
        start: 2,
        ..rules("{n}")
    };
    let sim = run(&three, &shifted);
    assert_eq!(names(&sim), ["2.txt", "3.txt", "4.txt"]);
    assert_eq!(sim.conflict_count, 0, "each takes a name another leaves, or a new one");
}

#[test]
fn pairs_are_the_changed_items_in_their_own_folders() {
    let items = [item("C:\\a", "a.txt"), item("C:\\b", "b.txt")];
    let sim = run(&items, &rules("{name}2"));
    let pairs = sim.pairs();
    assert_eq!(pairs.len(), 2);
    assert_eq!(
        (pairs[0].from.as_str(), pairs[0].to.as_str()),
        ("C:\\a\\a.txt", "C:\\a\\a2.txt")
    );
    assert_eq!(pairs[1].to, "C:\\b\\b2.txt");
    assert!(run(&items, &rules("{name}")).pairs().is_empty());
}

#[test]
fn the_success_message_counts_the_items_and_says_the_time() {
    let _guard = testing::lock();
    let applied = |renamed, elapsed_ms| Applied {
        renamed,
        elapsed_ms,
        undo_ops: Vec::new(),
        folders: Vec::new(),
        step: None,
    };
    assert_eq!(applied(2, 1.5).message(), "Renamed 2 items in 1.5 ms");
    assert_eq!(applied(1, 0.04).message(), "Renamed 1 item in 0.0 ms");
    assert_eq!(applied(1234, 12.34).message(), "Renamed 1,234 items in 12 ms");
    // Bug: it said "in 15234.7 ms".
    assert_eq!(applied(4000, 15_234.7).message(), "Renamed 4,000 items in 15.23 s");
    assert_eq!(applied(3, 1.0).undo_what(), explorer::UndoWhat::BatchRename(3));
}

#[test]
fn how_numbers_typed_into_the_boxes_are_read() {
    assert_eq!(whole_number("12", 0), 12);
    assert_eq!(whole_number(" -3 ", 0), -3);
    assert_eq!(whole_number("", 1), 1);
    assert_eq!(whole_number("-", 1), 1);
    assert_eq!(whole_number("2.9", 0), 2);
    assert_eq!(whole_number("abc", 7), 7);
    assert_eq!(whole_number("1e3", 0), 1000);
}

#[test]
fn every_icon_the_dialog_draws_is_in_the_embedded_assets() {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    for name in [
        IconName::Regex,
        IconName::RotateCcw,
        IconName::Sparkles,
        IconName::CircleCheck,
        IconName::TriangleAlert,
        IconName::ArrowLeft,
        IconName::ArrowRight,
    ] {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}

/// A fake [`Source`]: remembers each batch it is asked to rename, answers like core would (the inverse
/// pairs), or fails with `fail`. `details` answers per path, after `gate` opens when there is one.
#[derive(Clone, Default)]
struct Fake {
    renames: Arc<Mutex<Vec<Vec<RenamePair>>>>,
    fail: Arc<Mutex<Option<String>>>,
    details: Arc<Mutex<HashMap<String, Media>>>,
    details_asked: Arc<Mutex<usize>>,
    gate: Arc<Mutex<Option<async_channel::Receiver<()>>>>,
}

impl Fake {
    fn source(&self) -> Source {
        let (renames, fail) = (self.renames.clone(), self.fail.clone());
        let (details, asked, gate) = (self.details.clone(), self.details_asked.clone(), self.gate.clone());
        Source {
            rename: Arc::new(move |pairs| {
                let failing = fail.lock().unwrap().clone();
                let answer = match failing {
                    Some(name) => Err(SourceError::Rename(batch_rename::Error::InUse {
                        path: name,
                        apps: vec!["another program".into()],
                        left: batch_rename::Left::default(),
                    })),
                    None => Ok(BatchRenameResult {
                        renamed: pairs.len(),
                        undo_ops: pairs
                            .iter()
                            .map(|p| RenamePair {
                                from: p.to.clone(),
                                to: p.from.clone(),
                            })
                            .collect(),
                        elapsed_ms: 1.5,
                    }),
                };
                renames.lock().unwrap().push(pairs);
                Box::pin(async move { answer })
            }),
            details: Arc::new(move |paths| {
                *asked.lock().unwrap() += 1;
                let known = details.lock().unwrap().clone();
                let wait = gate.lock().unwrap().clone();
                Box::pin(async move {
                    if let Some(wait) = wait {
                        let _ = wait.recv().await;
                    }
                    Ok(paths.iter().map(|p| known.get(p).cloned()).collect())
                })
            }),
        }
    }

    fn batches(&self) -> Vec<Vec<RenamePair>> {
        self.renames.lock().unwrap().clone()
    }
}

/// The explorer Ctrl+Z reaches, on a fake disk, with a fake for the steps core would do.
fn with_explorer(cx: &mut VisualTestContext) -> (Entity<explorer::Explorer>, Arc<explorer::FakeUndoRunner>) {
    let disk = FakeDisk::new();
    disk.folder("C:\\", Vec::new());
    disk.folder("C:\\Photos", vec![file("C:\\Photos", "Trip 0001.jpg", 1, 1)]);
    let source = disk.source();
    cx.update(|_, cx| {
        explorer::init_with(cx, source);
        let runner = explorer::FakeUndoRunner::install(cx);
        (explorer::explorer(cx), runner)
    })
}

/// What Ctrl+Z would take back now.
fn next_undo(cx: &mut VisualTestContext, explorer: &Entity<explorer::Explorer>) -> Option<explorer::UndoWhat> {
    explorer.read_with(cx, |e, _| e.next_undo().map(|(_, what)| what.clone()))
}

fn has(cx: &mut VisualTestContext, label: &str) -> bool {
    role_of(cx, label).is_some()
}

fn is_open(cx: &mut VisualTestContext) -> bool {
    cx.update(WindowExt::has_active_dialog)
}

fn disabled(cx: &mut VisualTestContext, id: &'static str) -> bool {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.find(id).disabled().unwrap_or(false)
    })
}

fn open_items(
    cx: &mut VisualTestContext,
    fake: &Fake,
    items: Vec<Item>,
    existing: &[&str],
) -> Entity<BatchRenameDialog> {
    let source = fake.source();
    let existing: HashSet<String> = existing.iter().map(ToString::to_string).collect();
    let view = cx
        .update(|window, cx| open_with(window, cx, items, existing, source))
        .expect("the dialog opens");
    cx.run_until_parked();
    view
}

fn model_of(cx: &mut VisualTestContext, view: &Entity<BatchRenameDialog>) -> Entity<BatchRename> {
    view.read_with(cx, |v, _| v.model.clone())
}

fn new_names(cx: &mut VisualTestContext, model: &Entity<BatchRename>) -> Vec<String> {
    model.read_with(cx, |m, _| {
        m.simulation().rows.iter().map(|r| r.new_name.clone()).collect()
    })
}

fn value_of(cx: &mut VisualTestContext, input: &Entity<InputState>) -> String {
    input.read_with(cx, |i, _| i.value().to_string())
}

/// Types into a rules box, as keys would: focus it, then type.
fn type_into(cx: &mut VisualTestContext, input: &Entity<InputState>, text: &str) {
    cx.update(|window, cx| {
        input.update(cx, |input, cx| input.focus(window, cx));
        window.render_frame(cx);
        // A box with something in it starts with the caret before it.
        window.press("end", cx);
        window.input(text, cx);
    });
    cx.run_until_parked();
}

fn photos() -> Vec<Item> {
    vec![
        item("C:\\Photos", "IMG_0001.jpg"),
        item("C:\\Photos", "IMG_0002.jpg"),
        item("C:\\Photos", "تقرير.pdf"),
    ]
}

#[gpui_kit::test]
fn opens_with_every_current_name_and_the_cards_named(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let _view = open_items(&mut visual, &Fake::default(), photos(), &[]);
    assert!(is_open(&mut visual));
    visual.update(|window, cx| {
        window.render_frame(cx);
        assert!(!window.find_all_by_role(Role::Dialog).is_empty());
    });
    assert_eq!(role_of(&mut visual, "Rename items"), Some(Role::Group));
    assert_eq!(role_of(&mut visual, "Find and replace"), Some(Role::Group));
    assert_eq!(role_of(&mut visual, "Pattern and case"), Some(Role::Group));
    assert_eq!(role_of(&mut visual, "New names"), Some(Role::List));
    assert_eq!(role_of(&mut visual, "Find text"), Some(Role::TextInput));
    assert_eq!(role_of(&mut visual, "Replace with"), Some(Role::TextInput));
    assert_eq!(role_of(&mut visual, "Name pattern"), Some(Role::TextInput));
    assert_eq!(role_of(&mut visual, "Letter case"), Some(Role::RadioGroup));
    // Nothing changes yet: every row is there, the hint says what to do, and Rename is off.
    for name in ["IMG_0001.jpg", "IMG_0002.jpg", "تقرير.pdf"] {
        assert_eq!(
            role_of(&mut visual, &format!("{name} → {name}")),
            Some(Role::ListItem),
            "{name}"
        );
    }
    assert_eq!(
        role_of(
            &mut visual,
            "Modify Find/Replace, Pattern, or Case above to preview changes"
        ),
        Some(Role::Status)
    );
    assert_eq!(role_of(&mut visual, "Rename 0 items"), Some(Role::Button));
    assert!(disabled(&mut visual, "batch-rename-apply"));
    assert_eq!(role_of(&mut visual, "Reset"), Some(Role::Button));
}

/// The ready line words its count as one sentence, so a language puts it in its own order.
#[test]
fn the_ready_line_words_its_count_as_one_sentence() {
    use glint_model::format::plural;
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    let (said, item) = speaking(Language::Pseudo, || (ready_line(1, 2), plural(2, "item")));
    assert!(!said.contains(&item), "{said}");
}

#[gpui_kit::test]
fn typing_in_the_boxes_changes_the_preview_live(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let view = open_items(&mut visual, &Fake::default(), photos(), &[]);
    let model = model_of(&mut visual, &view);
    let (find, replace, pattern) =
        view.read_with(&visual, |v, _| (v.find.clone(), v.replace.clone(), v.pattern.clone()));

    type_into(&mut visual, &find, "IMG");
    type_into(&mut visual, &replace, "Trip");
    // Plain text, ignoring case: two rows change.
    assert_eq!(
        role_of(&mut visual, "IMG_0001.jpg → Trip_0001.jpg"),
        Some(Role::ListItem)
    );
    assert_eq!(
        role_of(&mut visual, "IMG_0002.jpg → Trip_0002.jpg"),
        Some(Role::ListItem)
    );
    assert_eq!(
        role_of(
            &mut visual,
            "Ready to rename 2 of 3 items: all of them, or none if one can't be"
        ),
        Some(Role::Status)
    );
    assert_eq!(role_of(&mut visual, "Rename 2 items"), Some(Role::Button));
    assert!(!disabled(&mut visual, "batch-rename-apply"));

    // The pattern box, typed into after its start value: numbering and the Arabic name.
    type_into(&mut visual, &pattern, "_{nn}");
    assert_eq!(
        model.read_with(&visual, |m, _| m.rules().pattern.clone()),
        "{name}_{nn}"
    );
    assert_eq!(
        new_names(&mut visual, &model),
        ["Trip_0001_01.jpg", "Trip_0002_02.jpg", "تقرير_03.pdf"]
    );
    assert_eq!(role_of(&mut visual, "تقرير.pdf → تقرير_03.pdf"), Some(Role::ListItem));
}

#[gpui_kit::test]
fn chips_case_buttons_switches_and_reset_work_the_rules(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let view = open_items(&mut visual, &Fake::default(), photos(), &[]);
    let model = model_of(&mut visual, &view);
    let (pattern, start) = view.read_with(&visual, |v, _| (v.pattern.clone(), v.start.clone()));

    // A token chip adds itself to the end of the pattern and shows in the box.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click(("batch-rename-token", 4usize), cx); // {nnn}
    });
    visual.run_until_parked();
    assert_eq!(
        model.read_with(&visual, |m, _| m.rules().pattern.clone()),
        "{name}{nnn}"
    );
    assert_eq!(value_of(&mut visual, &pattern), "{name}{nnn}");
    assert_eq!(
        new_names(&mut visual, &model),
        ["IMG_0001001.jpg", "IMG_0002002.jpg", "تقرير003.pdf"]
    );
    assert_eq!(role_of(&mut visual, "{nnn}: 001, 002…"), Some(Role::Button));

    // The case buttons: snake_case.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click(format!("batch-rename-case-mode-{}", CaseMode::Snake as usize), cx);
    });
    visual.run_until_parked();
    assert_eq!(model.read_with(&visual, |m, _| m.rules().case_mode), CaseMode::Snake);
    assert_eq!(new_names(&mut visual, &model)[0], "img_0001001.jpg");

    // Start # is a whole number typed in its box (after the 1 that is there).
    type_into(&mut visual, &start, "9");
    assert_eq!(model.read_with(&visual, |m, _| m.rules().start), 19);

    // The switches: regex words the boxes differently, and match case is a toggle.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("batch-rename-regex", cx);
        window.click("batch-rename-case", cx);
    });
    visual.run_until_parked();
    let rules = model.read_with(&visual, |m, _| m.rules().clone());
    assert!(rules.use_regex && rules.case_sensitive);
    assert_eq!(
        visual.update(|window, cx| {
            window.render_frame(cx);
            window
                .find_by_label("Find text")
                .placeholder()
                .map(str::to_string)
                .unwrap_or_default()
        }),
        "Regex (e.g. ^IMG_(\\d+))"
    );

    // Reset puts the rules and the boxes back, and keeps the switches.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("batch-rename-reset", cx);
    });
    visual.run_until_parked();
    let rules = model.read_with(&visual, |m, _| m.rules().clone());
    assert!(rules.use_regex && rules.case_sensitive);
    assert_eq!(
        Rules {
            use_regex: false,
            case_sensitive: false,
            ..rules
        },
        Rules::default()
    );
    assert_eq!(value_of(&mut visual, &pattern), "{name}");
    assert_eq!(value_of(&mut visual, &start), "1");
}

#[gpui_kit::test]
fn conflicts_are_flagged_on_their_rows_and_stop_the_rename(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::default();
    let items = vec![item("C:\\a", "a.txt"), item("C:\\a", "b.txt")];
    let view = open_items(&mut visual, &fake, items, &["taken.txt"]);
    let pattern = view.read_with(&visual, |v, _| v.pattern.clone());
    let model = model_of(&mut visual, &view);
    visual.update(|window, cx| pattern.update(cx, |p, cx| p.set_value("", window, cx)));
    type_into(&mut visual, &pattern, "taken");
    assert_eq!(new_names(&mut visual, &model), ["taken.txt", "taken.txt"]);
    assert_eq!(
        role_of(&mut visual, "a.txt → taken.txt: Duplicate target name in batch"),
        Some(Role::ListItem)
    );
    // The arrow and the words before the conflict are the catalog's, which the pseudo-language brackets.
    glint_model::i18n::speaking(glint_model::i18n::Language::Pseudo, || {
        visual.update(|window, _| window.refresh());
        let conflict = crate::t!("Duplicate target name in batch");
        assert_eq!(
            role_of(&mut visual, &format!("[[a.txt → taken.txt ·]: {conflict} ·]")),
            Some(Role::ListItem)
        );
    });
    assert_eq!(
        role_of(&mut visual, "2 conflicts detected — resolve before renaming"),
        Some(Role::Status)
    );
    assert!(disabled(&mut visual, "batch-rename-apply"));
    // Enter in the box renames nothing and leaves the dialog for the person to fix it.
    visual.update(|window, cx| window.press("enter", cx));
    visual.run_until_parked();
    assert!(fake.batches().is_empty());
    assert!(is_open(&mut visual));
}

/// Bug: one item of an odd name that stays as it is, such as "aux.c", kept all the others from being renamed. And a name that
/// got too long was said to be so by Windows only, once half of the others had been renamed and put back.
#[gpui_kit::test]
fn a_name_that_stays_is_no_conflict_and_one_that_gets_too_long_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::default();
    let mut items = ["aux.c", "Vol. 1.", "old.txt"].map(|name| item("C:\\a", name));
    // Of a file the dot at the end would go: a folder's name is taken whole.
    items[1].dir = true;
    let view = open_items(&mut visual, &fake, items.to_vec(), &[]);
    let (find, replace) = view.read_with(&visual, |v, _| (v.find.clone(), v.replace.clone()));
    let model = model_of(&mut visual, &view);
    type_into(&mut visual, &find, "old");
    type_into(&mut visual, &replace, &"new".repeat(90));
    let row = format!("old.txt → {}.txt: Longer than 255 characters", "new".repeat(90));
    assert_eq!(role_of(&mut visual, &row), Some(Role::ListItem));
    assert!(disabled(&mut visual, "batch-rename-apply"));

    visual.update(|window, cx| replace.update(cx, |box_, cx| box_.set_value("", window, cx)));
    type_into(&mut visual, &replace, "new");
    assert_eq!(new_names(&mut visual, &model), ["aux.c", "Vol. 1.", "new.txt"]);
    assert_eq!(model.read_with(&visual, |m, _| m.simulation().conflict_count), 0);
    assert!(!disabled(&mut visual, "batch-rename-apply"));
}

#[gpui_kit::test]
fn a_press_goes_from_one_conflict_to_the_next(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let items = (0..60).map(|n| item("C:\\a", &format!("x{n:02}.txt"))).collect();
    let view = open_items(&mut visual, &Fake::default(), items, &["y40.txt", "y50.txt"]);
    let (find, replace) = view.read_with(&visual, |v, _| (v.find.clone(), v.replace.clone()));
    assert!(!has_id(&mut visual, "batch-rename-next-conflict"));
    type_into(&mut visual, &find, "x");
    type_into(&mut visual, &replace, "y");
    for conflict in [40usize, 50, 40] {
        testing::click(&mut visual, "batch-rename-next-conflict");
        let row = testing::by_id(&mut visual, ("batch-rename-row", conflict));
        assert!(row.visible(), "row {conflict}");
        // The status line says which row it is, also when the list had nothing to scroll.
        let status = testing::by_id(&mut visual, "batch-rename-status");
        let shown = format!("x{conflict}.txt → y{conflict}.txt");
        assert!(status.label().is_some_and(|label| label.contains(&shown)), "{shown}");
    }
    // Mended, it isn't said any more.
    type_into(&mut visual, &replace, "z");
    let status = testing::by_id(&mut visual, "batch-rename-status");
    assert!(status.label().is_some_and(|label| !label.contains("x40.txt")));
}

#[gpui_kit::test]
fn a_name_on_disk_and_a_broken_pattern_each_say_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::default();
    // One item to a name that's already in the folder: that conflict, with its own words.
    let items = vec![item("C:\\a", "c.txt")];
    let view = open_items(&mut visual, &fake, items, &["taken.txt"]);
    let (find, pattern, model) = view.read_with(&visual, |v, _| (v.find.clone(), v.pattern.clone(), v.model.clone()));
    visual.update(|window, cx| pattern.update(cx, |p, cx| p.set_value("", window, cx)));
    type_into(&mut visual, &pattern, "taken");
    assert_eq!(
        role_of(&mut visual, "c.txt → taken.txt: Already exists in folder"),
        Some(Role::ListItem)
    );
    assert_eq!(
        role_of(&mut visual, "1 conflict detected — resolve before renaming"),
        Some(Role::Status)
    );
    // A broken regex says so and stops the rename too.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("batch-rename-regex", cx);
    });
    type_into(&mut visual, &find, "(");
    let error = model.read_with(&visual, |m, _| m.simulation().regex_error.clone());
    let error = error.expect("the pattern is broken").to_string();
    assert_eq!(role_of(&mut visual, &error), Some(Role::Alert));
    assert!(disabled(&mut visual, "batch-rename-apply"));
}

#[gpui_kit::test]
fn the_status_says_ready_only_while_rename_can_run(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::default();
    let (open_gate, gate) = async_channel::bounded::<()>(1);
    *fake.gate.lock().unwrap() = Some(gate);
    let view = open_items(&mut visual, &fake, vec![item("C:\\a", "c.mp3")], &[]);
    let (find, pattern, model) = view.read_with(&visual, |v, _| (v.find.clone(), v.pattern.clone(), v.model.clone()));
    // The preview has a new name while the details are read, but Rename waits for them.
    type_into(&mut visual, &pattern, " {artist}");
    assert_eq!(new_names(&mut visual, &model), ["c .mp3"]);
    assert!(disabled(&mut visual, "batch-rename-apply"));
    let ready = ready_line(1, 1);
    assert!(!has(&mut visual, &ready));
    open_gate.try_send(()).unwrap();
    settle(&mut visual, "the details", |cx| {
        !model.read_with(cx, |m, _| m.reading())
    });
    assert_eq!(role_of(&mut visual, &ready), Some(Role::Status));
    assert!(!disabled(&mut visual, "batch-rename-apply"));
    // A broken regex leaves the pattern's change in the preview, but Rename can't run, so the line says why.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("batch-rename-regex", cx);
    });
    type_into(&mut visual, &find, "(");
    assert!(disabled(&mut visual, "batch-rename-apply"));
    assert!(!has(&mut visual, &ready));
    assert_eq!(
        role_of(&mut visual, "The find pattern isn't valid — fix it before renaming"),
        Some(Role::Status)
    );
}

#[gpui_kit::test]
fn renaming_asks_core_for_the_changed_pairs_closes_and_offers_undo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    visual.update(|_, cx| cx.set_global(LastBatch(None)));
    let (explorer, runner) = with_explorer(&mut visual);
    let fake = Fake::default();
    let view = open_items(&mut visual, &fake, photos(), &[]);
    let (find, replace) = view.read_with(&visual, |v, _| (v.find.clone(), v.replace.clone()));
    type_into(&mut visual, &find, "IMG_");
    type_into(&mut visual, &replace, "Trip ");

    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("batch-rename-apply", cx);
    });
    settle(&mut visual, "the rename", |_| !fake.batches().is_empty());
    let batches = fake.batches();
    assert_eq!(batches.len(), 1);
    let pairs: Vec<(&str, &str)> = batches[0].iter().map(|p| (p.from.as_str(), p.to.as_str())).collect();
    assert_eq!(
        pairs,
        [
            ("C:\\Photos\\IMG_0001.jpg", "C:\\Photos\\Trip 0001.jpg"),
            ("C:\\Photos\\IMG_0002.jpg", "C:\\Photos\\Trip 0002.jpg"),
        ]
    );
    settle(&mut visual, "the dialog closing", |cx| !is_open(cx));
    // The batch is kept for "Undo last batch", and for Ctrl+Z.
    let kept = visual.update(|_, cx| cx.global::<LastBatch>().0.as_ref().map(|a| (a.renamed, a.step)));
    let step = kept.and_then(|(_, step)| step).expect("the batch has a step");
    assert_eq!(kept.map(|(renamed, _)| renamed), Some(2));
    assert_eq!(
        explorer.read_with(&visual, |e, _| e.next_undo().map(|(id, what)| (id, what.clone()))),
        Some((step, explorer::UndoWhat::BatchRename(2)))
    );
    // The person is told, with an Undo button.
    settle(&mut visual, "the notification", |cx| has(cx, "Undo"));
    assert_eq!(role_of(&mut visual, "Undo"), Some(Role::Button));
    assert!(visual.update(|window, _| !window.find_all_by_role(Role::Alert).is_empty()));

    // Undo asks core for the way back, once, and uses the batch up.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("batch-rename-undo", cx);
    });
    settle(&mut visual, "the undo", |_| runner.renamed().len() == 1);
    let back = &runner.renamed()[0];
    assert_eq!(back[0].from, "C:\\Photos\\Trip 0001.jpg");
    assert_eq!(back[0].to, "C:\\Photos\\IMG_0001.jpg");
    assert_eq!(back.len(), 2);
    // The names went back through the explorer's step, not through the dialog's own source.
    assert_eq!(fake.batches().len(), 1);
    assert_eq!(next_undo(&mut visual, &explorer), None);
    assert!(visual.update(|_, cx| cx.global::<LastBatch>().0.is_none()));
}

#[gpui_kit::test]
fn a_question_that_comes_up_while_it_renames_stays_when_the_dialog_closes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    visual.update(|_, cx| cx.set_global(LastBatch(None)));
    with_explorer(&mut visual);
    let fake = Fake::default();
    let view = open_items(&mut visual, &fake, photos(), &[]);
    let find = view.read_with(&visual, |v, _| v.find.clone());
    type_into(&mut visual, &find, "IMG_");
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("batch-rename-apply", cx);
        crate::dialogs::interrupt(window, cx);
    });
    settle(&mut visual, "the notification", |cx| has(cx, "Undo"));
    assert!(has(&mut visual, "Sure?"));
    assert!(!has_id(&mut visual, "batch-rename-apply"));
}

#[gpui_kit::test]
fn ctrl_z_takes_the_batch_back_and_withdraws_the_dialogs_undo_last_batch(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    visual.update(|_, cx| cx.set_global(LastBatch(None)));
    let (explorer, runner) = with_explorer(&mut visual);
    // The window says what the explorer tells, as the workspace does.
    let _said = visual.update(|window, cx| {
        window.subscribe(&explorer, cx, |_, event: &explorer::ExplorerEvent, window, cx| {
            if let explorer::ExplorerEvent::Operation(notice) = event {
                crate::notices::show(notice, window, cx);
            }
        })
    });
    // Something else was done first: the batch is the newer step.
    explorer.update(&mut visual, |e, cx| {
        e.remember_undo(
            explorer::UndoWhat::Copy(1),
            explorer::UndoAction::Recycle(vec!["C:\\Photos\\x".into()]),
            cx,
        );
    });
    let fake = Fake::default();
    let view = open_items(&mut visual, &fake, photos(), &[]);
    let (find, replace) = view.read_with(&visual, |v, _| (v.find.clone(), v.replace.clone()));
    type_into(&mut visual, &find, "IMG_");
    type_into(&mut visual, &replace, "Trip ");
    visual.update(|window, cx| window.click("batch-rename-apply", cx));
    settle(&mut visual, "the dialog closing", |cx| {
        !is_open(cx) && !fake.batches().is_empty()
    });
    assert_eq!(
        next_undo(&mut visual, &explorer),
        Some(explorer::UndoWhat::BatchRename(2))
    );
    settle(&mut visual, "the notification", |cx| has(cx, "Undo"));

    // Ctrl+Z: the batch goes back first, the copy is still there to undo after it.
    let task = explorer.update(&mut visual, |e, cx| e.undo(None, cx));
    visual.foreground_executor().block_test(task);
    visual.run_until_parked();
    assert_eq!(runner.renamed().len(), 1);
    assert_eq!(runner.renamed()[0][0].to, "C:\\Photos\\IMG_0001.jpg");
    assert_eq!(next_undo(&mut visual, &explorer), Some(explorer::UndoWhat::Copy(1)));
    testing::settle_notifications(&mut visual);
    assert!(!has(&mut visual, "Undo"), "its notice went with it");

    // The dialog no longer offers to undo what Ctrl+Z already took back.
    let _again = open_items(&mut visual, &fake, photos(), &[]);
    assert!(!has(&mut visual, "Undo last batch: 2 items"));
}

#[gpui_kit::test]
fn a_batch_that_changed_nothing_has_no_undo_to_offer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    visual.update(|_, cx| cx.set_global(LastBatch(None)));
    let (explorer, _runner) = with_explorer(&mut visual);
    let applied = Applied {
        renamed: 0,
        elapsed_ms: 0.0,
        undo_ops: Vec::new(),
        folders: Vec::new(),
        step: None,
    };
    visual.update(|window, cx| renamed(applied, window, cx));
    assert_eq!(next_undo(&mut visual, &explorer), None);
    assert!(visual.update(|_, cx| cx.global::<LastBatch>().0.is_none()));
    assert!(!has(&mut visual, "Undo"));
}

#[gpui_kit::test]
fn enter_in_a_box_renames_like_the_button(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::default();
    let view = open_items(&mut visual, &fake, photos(), &[]);
    let (find, replace) = view.read_with(&visual, |v, _| (v.find.clone(), v.replace.clone()));
    type_into(&mut visual, &find, "IMG");
    type_into(&mut visual, &replace, "Pic");
    visual.update(|window, cx| window.press("enter", cx));
    settle(&mut visual, "the rename", |_| fake.batches().len() == 1);
    assert_eq!(fake.batches()[0].len(), 2);
}

#[gpui_kit::test]
fn a_failure_is_told_and_the_dialog_stays_for_another_try(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    visual.update(|_, cx| cx.set_global(LastBatch(None)));
    let fake = Fake::default();
    *fake.fail.lock().unwrap() = Some("C:\\a\\a.txt".into());
    let items = vec![item("C:\\a", "a.txt")];
    let view = open_items(&mut visual, &fake, items, &[]);
    let (find, replace, model) = view.read_with(&visual, |v, _| (v.find.clone(), v.replace.clone(), v.model.clone()));
    type_into(&mut visual, &find, "a");
    type_into(&mut visual, &replace, "b");
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("batch-rename-apply", cx);
    });
    settle(&mut visual, "the failure", |cx| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            !window.find_all_by_role(Role::Alert).is_empty()
        })
    });
    // The failure has no Undo to offer.
    assert!(!has(&mut visual, "Undo"));
    assert!(is_open(&mut visual));
    assert!(!model.read_with(&visual, |m, _| m.running()));
    assert!(!disabled(&mut visual, "batch-rename-apply"));
    assert!(visual.update(|_, cx| cx.global::<LastBatch>().0.is_none()));
    // Once it works, the next try goes through.
    *fake.fail.lock().unwrap() = None;
    // The failure's notice covers the button until it goes by itself, as it does in the app.
    visual.executor().advance_clock(std::time::Duration::from_secs(6));
    testing::settle_notifications(&mut visual);
    visual.update(|window, cx| window.click("batch-rename-apply", cx));
    settle(&mut visual, "the second try", |_| fake.batches().len() == 2);
    settle(&mut visual, "the dialog closing", |cx| !is_open(cx));
}

#[gpui_kit::test]
fn the_last_batch_can_be_undone_from_the_dialogs_header(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let (explorer, runner) = with_explorer(&mut visual);
    let fake = Fake::default();
    let mut applied = Applied {
        renamed: 3,
        elapsed_ms: 2.0,
        undo_ops: vec![RenamePair {
            from: "C:\\a\\new.txt".into(),
            to: "C:\\a\\old.txt".into(),
        }],
        folders: vec!["C:\\a".into()],
        step: None,
    };
    applied.step = visual.update(|_, cx| remember(&applied, cx));
    visual.update(|_, cx| cx.set_global(LastBatch(Some(applied))));
    let _view = open_items(&mut visual, &fake, photos(), &[]);
    assert_eq!(role_of(&mut visual, "Undo last batch: 3 items"), Some(Role::Button));
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("batch-rename-undo-last", cx);
    });
    settle(&mut visual, "the undo", |_| runner.renamed().len() == 1);
    assert_eq!(runner.renamed()[0][0].to.as_str(), "C:\\a\\old.txt");
    assert!(fake.batches().is_empty());
    settle(&mut visual, "the dialog closing", |cx| !is_open(cx));
    assert!(visual.update(|_, cx| cx.global::<LastBatch>().0.is_none()));
    assert_eq!(next_undo(&mut visual, &explorer), None);
}

#[gpui_kit::test]
fn details_are_read_once_when_the_pattern_asks_and_renaming_waits_for_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::default();
    let songs = vec![item("C:\\Music", "01.mp3"), item("C:\\Music", "02.mp3")];
    fake.details.lock().unwrap().insert(
        songs[0].path.clone(),
        Media {
            artist: Some("فيروز".into()),
            title: Some("Habaytak".into()),
            track: Some(1),
            ..Media::default()
        },
    );
    let (open_gate, gate) = async_channel::bounded::<()>(1);
    *fake.gate.lock().unwrap() = Some(gate);
    let view = open_items(&mut visual, &fake, songs, &[]);
    let (pattern, model) = view.read_with(&visual, |v, _| (v.pattern.clone(), v.model.clone()));
    // Nothing asks for details yet: nothing is read.
    assert_eq!(*fake.details_asked.lock().unwrap(), 0);
    visual.update(|window, cx| pattern.update(cx, |p, cx| p.set_value("", window, cx)));
    type_into(&mut visual, &pattern, "{track} {artist} - {title}");
    // Held up: the status says so, and Rename waits.
    assert_eq!(*fake.details_asked.lock().unwrap(), 1);
    assert_eq!(role_of(&mut visual, "Reading the files' details…"), Some(Role::Status));
    assert!(model.read_with(&visual, |m, _| m.reading()));
    assert!(disabled(&mut visual, "batch-rename-apply"));
    // Released: the names have the details, and typing more doesn't read again.
    open_gate.try_send(()).unwrap();
    settle(&mut visual, "the details", |cx| {
        !model.read_with(cx, |m, _| m.reading())
    });
    assert_eq!(new_names(&mut visual, &model), ["01 فيروز - Habaytak.mp3", "  - .mp3"]);
    type_into(&mut visual, &pattern, " x");
    assert_eq!(*fake.details_asked.lock().unwrap(), 1);
    assert!(!has(&mut visual, "Reading the files' details…"));
}

/// A fake for the tags hub's backend: answers `read_marks` from a map, counts and remembers its calls, and
/// waits at `gate` when there is one. With `fails`, the read's task panics instead.
#[derive(Clone, Default)]
struct FakeMarks {
    known: Arc<Mutex<HashMap<String, glint_model::marks::Marks>>>,
    asked: Arc<Mutex<Vec<Vec<String>>>>,
    gate: Arc<Mutex<Option<async_channel::Receiver<()>>>>,
    fails: bool,
}

impl explorer::tags::Backend for FakeMarks {
    fn read(&self, paths: Vec<String>) -> explorer::tags::Fut<Vec<Vec<String>>> {
        Box::pin(async move { Ok(paths.iter().map(|_| Vec::new()).collect()) })
    }

    fn set(
        &self,
        _: Vec<String>,
        _: Vec<String>,
        _: Vec<String>,
    ) -> explorer::tags::Fut<Vec<(String, glint_model::marks::NotMarked)>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn read_marks(&self, paths: Vec<String>) -> explorer::tags::Fut<Vec<glint_model::marks::Marks>> {
        self.asked.lock().unwrap().push(paths.clone());
        let known = self.known.lock().unwrap().clone();
        let wait = self.gate.lock().unwrap().clone();
        let fails = self.fails;
        Box::pin(async move {
            if let Some(wait) = wait {
                let _ = wait.recv().await;
            }
            if fails {
                return glint_core::host::async_runtime::spawn(async { panic!("the marks store is gone") }).await;
            }
            Ok(paths
                .iter()
                .map(|p| known.get(p).cloned().unwrap_or_default())
                .collect())
        })
    }
}

fn marks_of(label: Option<&str>, tags: &[&str]) -> glint_model::marks::Marks {
    glint_model::marks::Marks {
        label: label.map(String::from),
        tags: tags.iter().map(ToString::to_string).collect(),
        comment: None,
    }
}

#[gpui_kit::test]
fn marks_are_read_once_when_label_or_tags_first_appears_and_renaming_waits_for_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let backend = FakeMarks::default();
    let docs = vec![item("C:\\Docs", "a.pdf"), item("C:\\Docs", "b.pdf")];
    backend
        .known
        .lock()
        .unwrap()
        .insert(docs[0].path.clone(), marks_of(None, &["Red", "work"]));
    backend
        .known
        .lock()
        .unwrap()
        .insert(docs[1].path.clone(), marks_of(Some("Important"), &["q3"]));
    let (open_gate, gate) = async_channel::bounded::<()>(1);
    *backend.gate.lock().unwrap() = Some(gate);
    let shared = backend.clone();
    visual.update(|_, cx| explorer::tags::init_with(cx, Arc::new(shared)));
    let view = open_items(&mut visual, &Fake::default(), docs.clone(), &[]);
    let (pattern, model) = view.read_with(&visual, |v, _| (v.pattern.clone(), v.model.clone()));
    // A pattern without the tokens never reads marks.
    type_into(&mut visual, &pattern, " x");
    assert!(backend.asked.lock().unwrap().is_empty());
    visual.update(|window, cx| pattern.update(cx, |p, cx| p.set_value("", window, cx)));
    type_into(&mut visual, &pattern, "{label}-{tags}");
    // Asked once, with every path; Rename waits.
    assert_eq!(
        *backend.asked.lock().unwrap(),
        [vec![docs[0].path.clone(), docs[1].path.clone()]]
    );
    assert!(model.read_with(&visual, |m, _| m.reading()));
    assert!(disabled(&mut visual, "batch-rename-apply"));
    open_gate.try_send(()).unwrap();
    settle(&mut visual, "the marks", |cx| !model.read_with(cx, |m, _| m.reading()));
    assert_eq!(new_names(&mut visual, &model), ["Red-work.pdf", "Important-q3.pdf"]);
    assert!(!disabled(&mut visual, "batch-rename-apply"));
    // More typing, and the other token, don't read again.
    type_into(&mut visual, &pattern, " {tags}");
    assert_eq!(backend.asked.lock().unwrap().len(), 1);
}

#[gpui_kit::test]
fn marks_that_cant_be_read_are_said_under_the_preview_and_the_names_leave_them_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let backend = FakeMarks {
        fails: true,
        ..FakeMarks::default()
    };
    let docs = vec![item("C:\\Docs", "a.pdf")];
    let shared = backend.clone();
    visual.update(|_, cx| explorer::tags::init_with(cx, Arc::new(shared)));
    let view = open_items(&mut visual, &Fake::default(), docs, &[]);
    let (pattern, model) = view.read_with(&visual, |v, _| (v.pattern.clone(), v.model.clone()));
    visual.update(|window, cx| pattern.update(cx, |p, cx| p.set_value("", window, cx)));
    type_into(&mut visual, &pattern, "{tags}-{name}");
    settle(&mut visual, "the marks", |cx| !model.read_with(cx, |m, _| m.reading()));

    let reason = model
        .read_with(&visual, |m, _| m.marks_failure().map(ToString::to_string))
        .expect("the failure is kept");
    let line = visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find("batch-rename-marks-failed")
    });
    let line = line.expect("the failure is said under the preview");
    assert_eq!(line.role(), Some(Role::Alert));
    assert_eq!(
        line.label(),
        Some(format!("Couldn't read the items' labels and tags, so the names leave them out: {reason}").as_str())
    );
    assert_eq!(new_names(&mut visual, &model), ["-a.pdf"]);
    // Without the tokens, nothing is missing and nothing is said.
    visual.update(|window, cx| pattern.update(cx, |p, cx| p.set_value("", window, cx)));
    type_into(&mut visual, &pattern, "{name}-x");
    assert!(model.read_with(&visual, |m, _| m.marks_failure().is_none()));
    assert!(!has_id(&mut visual, "batch-rename-marks-failed"));
}

#[gpui_kit::test]
fn a_tag_with_a_slash_stops_the_batch_in_the_dialog(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let backend = FakeMarks::default();
    let docs = vec![item("C:\\Docs", "a.pdf")];
    backend
        .known
        .lock()
        .unwrap()
        .insert(docs[0].path.clone(), marks_of(None, &["a/b"]));
    visual.update(|_, cx| explorer::tags::init_with(cx, Arc::new(backend)));
    let view = open_items(&mut visual, &Fake::default(), docs, &[]);
    let (pattern, model) = view.read_with(&visual, |v, _| (v.pattern.clone(), v.model.clone()));
    type_into(&mut visual, &pattern, "{tags}");
    settle(&mut visual, "the marks", |cx| !model.read_with(cx, |m, _| m.reading()));
    model.read_with(&visual, |m, _| {
        assert_eq!(m.simulation().rows[0].conflict, Some(Conflict::InvalidCharacters));
        assert!(!m.can_apply());
    });
}

#[gpui_kit::test]
fn arabic_label_and_tags_fill_the_pattern_in_the_mirrored_dialog(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    testing::set_rtl(true);
    let backend = FakeMarks::default();
    let docs = vec![item("C:\\مستندات", "تقرير.pdf")];
    backend
        .known
        .lock()
        .unwrap()
        .insert(docs[0].path.clone(), marks_of(Some("مهم"), &["عمل"]));
    visual.update(|_, cx| explorer::tags::init_with(cx, Arc::new(backend)));
    let view = open_items(&mut visual, &Fake::default(), docs, &[]);
    let (pattern, model) = view.read_with(&visual, |v, _| (v.pattern.clone(), v.model.clone()));
    visual.update(|window, cx| pattern.update(cx, |p, cx| p.set_value("", window, cx)));
    type_into(&mut visual, &pattern, "{label} {name} {tags}");
    settle(&mut visual, "the marks", |cx| !model.read_with(cx, |m, _| m.reading()));
    assert_eq!(new_names(&mut visual, &model), ["مهم تقرير عمل.pdf"]);
    assert_eq!(
        role_of(&mut visual, "تقرير.pdf → مهم تقرير عمل.pdf"),
        Some(Role::ListItem)
    );
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_token_chips_list_label_and_tags_each_a_button_with_its_help(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let _view = open_items(&mut visual, &Fake::default(), photos(), &[]);
    assert_eq!(TOKENS.len(), 16);
    assert_eq!(role_of(&mut visual, "{label}: The item's label"), Some(Role::Button));
    assert_eq!(
        role_of(&mut visual, "{tags}: The item's tags, with a space between"),
        Some(Role::Button)
    );
}

#[gpui_kit::test]
fn escape_closes_the_dialog_without_renaming(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::default();
    let _view = open_items(&mut visual, &fake, photos(), &[]);
    assert!(is_open(&mut visual));
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.press("escape", cx);
    });
    visual.run_until_parked();
    assert!(!is_open(&mut visual));
    assert!(fake.batches().is_empty());
    // Cancel closes it too.
    let _view = open_items(&mut visual, &fake, photos(), &[]);
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("batch-rename-cancel", cx);
    });
    visual.run_until_parked();
    assert!(!is_open(&mut visual));
}

#[gpui_kit::test]
fn nothing_opens_for_no_items(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    visual.update(|window, cx| open(window, cx, &[]));
    visual.run_until_parked();
    assert!(!is_open(&mut visual));
}

#[gpui_kit::test]
fn open_reads_the_items_and_the_other_names_from_the_folder_on_screen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\a",
        vec![
            folder("C:\\a", "sub"),
            file("C:\\a", "one.txt", 100, 0),
            file("C:\\a", "two.txt", 200, 0),
            file("C:\\a", "تقرير.pdf", 300, 0),
        ],
    );
    visual.update(|_, cx| explorer::init_with(cx, disk.source()));
    let task = visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.navigate_task(Location::from_path("C:\\a"), explorer::NavOptions::default(), cx)
        })
    });
    assert!(visual.foreground_executor().block_test(task));
    visual.run_until_parked();

    // `two.txt` is outside the selection, so its name is taken; the folder is a folder (no extension).
    let paths = vec![
        "C:\\a\\one.txt".to_string(),
        "C:\\a\\sub".to_string(),
        "C:\\a\\تقرير.pdf".to_string(),
    ];
    let (items, existing) = visual.update(|_, cx| gather(&paths, cx));
    assert_eq!(items.len(), 3);
    assert!(items[1].dir && !items[0].dir);
    assert_eq!(items[0].name, "one.txt");
    assert_eq!(existing, HashSet::from(["two.txt".to_string()]));

    // Another folder's items (a side column's, the disk usage map's) are known by their paths alone, and this
    // folder's names say nothing of theirs.
    let elsewhere = vec!["C:\\b\\one.txt".to_string(), "C:\\b\\sub".to_string()];
    let (others, taken) = visual.update(|_, cx| gather(&elsewhere, cx));
    assert_eq!(
        others,
        [Item::from_path("C:\\b\\one.txt"), Item::from_path("C:\\b\\sub")]
    );
    assert!(taken.is_empty(), "{taken:?}");

    visual.update(|window, cx| open(window, cx, &paths));
    visual.run_until_parked();
    assert!(is_open(&mut visual));
    assert_eq!(role_of(&mut visual, "sub → sub"), Some(Role::ListItem));
    assert_eq!(role_of(&mut visual, "one.txt → one.txt"), Some(Role::ListItem));
}

#[gpui_kit::test]
fn arabic_names_and_the_mirrored_layout_render_and_keep_clean_labels(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    testing::set_rtl(true);
    let fake = Fake::default();
    let items = vec![item("C:\\مستندات", "تقرير الربع.pdf"), item("C:\\مستندات", "صورة.png")];
    let view = open_items(&mut visual, &fake, items, &[]);
    let (find, replace, model) = view.read_with(&visual, |v, _| (v.find.clone(), v.replace.clone(), v.model.clone()));
    type_into(&mut visual, &find, "تقرير");
    type_into(&mut visual, &replace, "ملخص");
    // Names are exposed as they are, without the layout-only isolates.
    assert_eq!(
        role_of(&mut visual, "تقرير الربع.pdf → ملخص الربع.pdf"),
        Some(Role::ListItem)
    );
    assert_eq!(new_names(&mut visual, &model), ["ملخص الربع.pdf", "صورة.png"]);
    assert_eq!(model.read_with(&visual, |m, _| m.simulation().changed_count), 1);
    assert_eq!(role_of(&mut visual, "Rename 1 item"), Some(Role::Button));
    testing::set_rtl(false);
}

/// The new names of many items are worked out in the background, so that typing doesn't wait for them.
#[gpui_kit::test]
fn the_names_of_many_items_follow_what_is_typed_and_enter_waits_for_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::default();
    let items = (0..1_001)
        .map(|i| item("C:\\Photos", &format!("IMG_{i:04}.jpg")))
        .collect();
    let view = open_items(&mut visual, &fake, items, &[]);
    let model = model_of(&mut visual, &view);
    let input = |visual: &mut VisualTestContext, text: &str| visual.update(|window, cx| window.input(text, cx));
    let first = |visual: &mut VisualTestContext| new_names(visual, &model)[0].clone();

    // The letters come faster than the names: those of the last one are what is shown.
    input(&mut visual, "IM");
    input(&mut visual, "G");
    assert_eq!(first(&mut visual), "IMG_0000.jpg", "not there yet");
    visual.run_until_parked();
    assert_eq!(first(&mut visual), "_0000.jpg");
    assert!(!disabled(&mut visual, "batch-rename-apply"));

    // One more letter after Enter: nothing is renamed to names that nobody saw.
    let enter = |visual: &mut VisualTestContext| visual.update(|window, cx| window.press("enter", cx));
    input(&mut visual, "_");
    enter(&mut visual);
    input(&mut visual, "0");
    visual.run_until_parked();
    assert_eq!(first(&mut visual), "000.jpg");
    assert_eq!(fake.batches().len(), 0);

    // Enter alone goes on with the names of what was typed, once they are there.
    input(&mut visual, "0");
    enter(&mut visual);
    assert_eq!(fake.batches().len(), 0);
    settle(&mut visual, "the batch", |_| fake.batches().len() == 1);
    assert_eq!(fake.batches()[0][0].to, "C:\\Photos\\00.jpg");
}

/// Bug: the names came while the dialog faded, and all the files were renamed after Cancel.
#[gpui_kit::test]
fn cancel_takes_back_an_enter_that_still_waits(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::default();
    let items = (0..1_001)
        .map(|i| item("C:\\Photos", &format!("IMG_{i:04}.jpg")))
        .collect();
    visual.update(|_, cx| cx.set_reduce_motion(false));
    open_items(&mut visual, &fake, items, &[]);
    // It has come in: a dialog that closes before that has nothing to fade.
    testing::frame_after(&mut visual, std::time::Duration::from_secs(1));
    visual.update(|window, cx| {
        window.input("IMG", cx);
        window.press("enter", cx);
        window.render_frame(cx);
        window.press("escape", cx);
        window.render_frame(cx);
        assert!(window.try_find("batch-rename-apply").is_some(), "it fades");
    });
    visual.run_until_parked();
    assert_eq!(fake.batches().len(), 0);
}

/// The names of many items are those of the mode before for a moment: nothing is said of them in the new one.
#[gpui_kit::test]
fn the_conflicts_of_one_mode_arent_told_in_the_next(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let items = (0..1_001).map(|i| item("C:\\Photos", &format!("{i}.jpg"))).collect();
    let view = open_items(&mut visual, &Fake::default(), items, &[]);
    let model = model_of(&mut visual, &view);
    model.update(&mut visual, |m, cx| {
        m.update_rules(|rules| rules.pattern = "same".into(), cx);
    });
    visual.run_until_parked();
    assert!(has_id(&mut visual, "batch-rename-status") && has_id(&mut visual, "batch-rename-next-conflict"));
    model.update(&mut visual, |m, cx| m.set_mode(RenameMode::ByExample, cx));
    assert!(!has_id(&mut visual, "batch-rename-status") && !has_id(&mut visual, "batch-rename-next-conflict"));
    visual.run_until_parked();
    assert!(has_id(&mut visual, "batch-rename-status") && !has_id(&mut visual, "batch-rename-next-conflict"));
}

#[gpui_kit::test]
fn flashfill_by_example_mode_infers_and_applies_renames(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::default();
    let items = vec![
        item("C:\\Trips", "IMG_20260412_Tokyo.jpg"),
        item("C:\\Trips", "IMG_20260501_Kyoto.jpg"),
        item("C:\\Trips", "IMG_20260515_New_York.jpg"),
    ];
    let view = open_items(&mut visual, &fake, items, &[]);
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("batch-rename-mode-1", cx);
    });
    visual.run_until_parked();
    let (example_0, model) = view.read_with(&visual, |v, _| (v.example_0.clone(), v.model.clone()));
    visual.update(|window, cx| {
        example_0.update(cx, |input, cx| input.set_value("", window, cx));
    });
    type_into(&mut visual, &example_0, "2026-04-12 - Tokyo.jpg");
    assert_eq!(
        new_names(&mut visual, &model),
        [
            "2026-04-12 - Tokyo.jpg",
            "2026-05-01 - Kyoto.jpg",
            "2026-05-15 - New York.jpg",
        ]
    );
    assert!(model.read_with(&visual, |m, _| m.can_apply()));
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("batch-rename-apply", cx);
    });
    settle(&mut visual, "flashfill apply", |_| fake.batches().len() == 1);
    assert_eq!(fake.batches()[0].len(), 3);
}

#[test]
fn a_rows_diff_is_worked_out_once_for_as_long_as_its_names_stay() {
    let mut cache = DiffCache::default();
    let first = cache.get("IMG_0001.jpg", "Tokyo_0001.jpg");
    let again = cache.get("IMG_0001.jpg", "Tokyo_0001.jpg");
    assert!(Arc::ptr_eq(&first, &again));
    assert_eq!(cache.computed, 1);
    // Another new name for the same file is another diff; the old pair is still there.
    let other = cache.get("IMG_0001.jpg", "Kyoto_0001.jpg");
    assert_eq!(cache.computed, 2);
    assert_ne!(first, other);
    assert!(Arc::ptr_eq(&first, &cache.get("IMG_0001.jpg", "Tokyo_0001.jpg")));
    assert_eq!(cache.computed, 2);
    // A cache that has filled starts over instead of growing.
    for i in 0..DiffCache::CAP + 10 {
        cache.get(&format!("a{i}.txt"), &format!("b{i}.txt"));
    }
    assert!(cache.diffs.len() <= DiffCache::CAP);
}

#[gpui_kit::test]
fn by_example_marks_what_goes_and_what_comes_and_names_the_rows_left_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::default();
    // Row 2 has three words where the examples have two: the second word counted from the start or the last
    // counted from the end name it differently.
    let items = vec![
        item("C:\\Trips", "a_b.txt"),
        item("C:\\Trips", "c_d.txt"),
        item("C:\\Trips", "x_y_z.txt"),
    ];
    let view = open_items(&mut visual, &fake, items, &[]);
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("batch-rename-mode-1", cx);
    });
    visual.run_until_parked();
    let (example_0, model) = view.read_with(&visual, |v, _| (v.example_0.clone(), v.model.clone()));
    visual.update(|window, cx| example_0.update(cx, |input, cx| input.set_value("", window, cx)));
    type_into(&mut visual, &example_0, "b.txt");
    assert_eq!(new_names(&mut visual, &model), ["b.txt", "d.txt", "y z.txt"]);
    assert_eq!(
        model.read_with(&visual, |m, _| m.doubt().to_vec()),
        [false, false, true]
    );

    // Only the open row says so, and it can be pressed.
    visual.update(TestWindowExt::render_frame);
    assert_eq!(
        role_of(&mut visual, "Edit this row to disambiguate"),
        Some(Role::Button)
    );
    // Pressing it makes that row the second example: its box shows the name, ready to be edited.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click(("batch-rename-doubt", 2usize), cx);
    });
    visual.run_until_parked();
    let (example_1, second_row) = view.read_with(&visual, |v, _| (v.example_1.clone(), v.second_row));
    assert_eq!(second_row, 2);
    assert_eq!(value_of(&mut visual, &example_1), "x_y_z.txt");
    visual.update(|window, cx| example_1.update(cx, |input, cx| input.set_value("", window, cx)));
    type_into(&mut visual, &example_1, "z.txt");
    // The rule is now one that reads the last word, and every row is settled.
    assert_eq!(new_names(&mut visual, &model), ["b.txt", "d.txt", "z.txt"]);
    assert_eq!(
        model.read_with(&visual, |m, _| m.doubt().to_vec()),
        [false, false, false]
    );
    visual.update(TestWindowExt::render_frame);
    assert_eq!(role_of(&mut visual, "Edit this row to disambiguate"), None);
}

#[gpui_kit::test]
fn by_example_diffs_arabic_and_hebrew_names_through_text_runs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::default();
    let items = vec![item("C:\\Trips", "صورة_1.jpg"), item("C:\\Trips", "שלום_2.jpg")];
    let view = open_items(&mut visual, &fake, items, &[]);
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("batch-rename-mode-1", cx);
    });
    visual.run_until_parked();
    let (example_0, model) = view.read_with(&visual, |v, _| (v.example_0.clone(), v.model.clone()));
    visual.update(|window, cx| example_0.update(cx, |input, cx| input.set_value("", window, cx)));
    type_into(&mut visual, &example_0, "صورة_جديدة_1.jpg");
    // Every row is on screen with its names whole: the diff only styles runs of the text, never moves it.
    visual.update(TestWindowExt::render_frame);
    let names = new_names(&mut visual, &model);
    assert_eq!(names[0], "صورة_جديدة_1.jpg");
    assert_eq!(
        role_of(&mut visual, "صورة_1.jpg → صورة_جديدة_1.jpg"),
        Some(Role::ListItem)
    );
    let diff = glint_model::chardiff::diff("صورة_1.jpg", "صورة_جديدة_1.jpg");
    assert_eq!(diff.new_text(), "صورة_جديدة_1.jpg");
    assert!(
        diff.new
            .iter()
            .any(|p| p.edit == Edit::Inserted && p.text.contains("جديدة"))
    );
    // The runs line up with the text that is drawn, isolate mark and all: each one is exactly an inserted piece.
    let (shown, runs) = edit_runs(&diff.new, |edit| (edit == Edit::Inserted).then(HighlightStyle::default));
    assert!(shown.starts_with('\u{2067}'), "an Arabic name is isolated");
    assert_ne!(runs, Vec::new());
    for (range, _) in &runs {
        assert!(shown.is_char_boundary(range.start) && shown.is_char_boundary(range.end));
    }
    let marked: String = runs.iter().map(|(range, _)| shown.cut(range.clone())).collect();
    let inserted: String = diff
        .new
        .iter()
        .filter(|p| p.edit == Edit::Inserted)
        .map(|p| p.text.as_str())
        .collect();
    assert_eq!(marked, inserted);
    // A Hebrew name too, and an English one is not isolated at all.
    let hebrew = glint_model::chardiff::diff("שלום_2.jpg", "שלום_חדש_2.jpg");
    let (shown, runs) = edit_runs(&hebrew.new, |edit| {
        (edit == Edit::Inserted).then(HighlightStyle::default)
    });
    assert!(shown.starts_with('\u{2067}'));
    assert_eq!(shown.cut(runs[0].0.clone()), "חדש_");
    let latin = glint_model::chardiff::diff("a_2.jpg", "a_new_2.jpg");
    let (shown, runs) = edit_runs(&latin.new, |edit| {
        (edit == Edit::Inserted).then(HighlightStyle::default)
    });
    assert_eq!(shown.cut(runs[0].0.clone()), "new_");
}

mod as_text;
mod quick;
