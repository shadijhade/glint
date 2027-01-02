//! Goes through the pages as the script was gone through: both have to say the same, and to plan the same.
//!
//! In `gold/walks.z` are folders with files of every kind, with what somebody did with them and what came of that. The script
//! had a few faults less by then than the version that went out: [`what_the_script_did_wrong`] has these.

use crate::patterns::{Pattern, between_slashes, with_stars};
use crate::{plugin, words};
use glint_plugin::test::walks::{self, Walk, bytes_of};
use glint_plugin::test::{File, Window};
use glint_plugin::unpack::{MOST, Wrapped, unpack};
use serde_json::{Value as Json, json};
use std::time::{Duration, Instant};

/// The walks, packed with zlib. It was always the same moment for the script, by the clock of Greenwich.
const WALKS: &[u8] = include_bytes!("gold/walks.z");

/// Patterns that were made by chance, each with its flags, some texts, and where JavaScript finds it in them.
const PATTERNS: &[u8] = include_bytes!("gold/patterns.z");

/// That moment.
const NOW: u64 = 1_700_000_000_000;

const DAY: u64 = 86_400_000;

/// What the plugin may do, as its `plugin.json` says it.
fn may() -> Json {
    json!([
        { "read": "chosen" }, { "read": "beside" }, { "read": "picked" }, { "read": "shown" }, { "plan": true },
        { "agents": true }
    ])
}

#[test]
fn each_walk_goes_as_it_went_with_the_script() {
    let wrong = walks::wrong(WALKS, |walk| {
        let walk = Walk::begin(plugin(), &may(), walk, bytes_of);
        // An agent looks at a picture.
        walk.window.around.files.borrow_mut().encodes = Some(|_, _| b"\xff\xd8\xff".to_vec());
        walk
    });
    assert!(wrong.is_empty(), "{} are wrong:\n{}", wrong.len(), wrong.join("\n\n"));
}

#[test]
fn a_pattern_finds_what_it_finds_in_javascript() {
    let unpacked = unpack(PATTERNS, Wrapped::Zlib, MOST);
    let all: Vec<(String, String, Vec<String>, String)> = serde_json::from_slice(&unpacked.bytes).expect("patterns");
    assert!(all.len() > 1_000, "{} patterns", all.len());
    let mut wrong = Vec::new();
    for (source, flags, texts, gold) in &all {
        let own = Pattern::of(source, flags).map_or_else(
            || "wrong".to_owned(),
            |pattern| {
                let each = texts.iter().map(|text| {
                    let Some(found) = pattern.find(text) else {
                        return "-".to_owned();
                    };
                    let ends = found.ends().iter().map(|ends| {
                        ends.as_ref()
                            .map_or_else(|| "x".to_owned(), |ends| format!("{}:{}", ends.start, ends.end))
                    });
                    ends.collect::<Vec<String>>().join(",")
                });
                each.collect::<Vec<String>>().join(" ")
            },
        );
        if own != *gold {
            wrong.push(format!("/{source}/{flags}: {own}, and JavaScript {gold}"));
        }
    }
    assert!(wrong.is_empty(), "{} are wrong:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn a_pattern_that_has_no_end_gives_up() {
    let name = format!("{}.txt", "a".repeat(200));
    let began = Instant::now();
    for source in [
        "(a+)+$",
        "(a|a)*b",
        "(?:a?){60}b",
        "^(.*?,){40}x",
        "(?=(a+)+b)",
        "(.*)*\\1b",
    ] {
        let pattern = Pattern::of(source, "").expect("a pattern");
        assert!(!pattern.is_in(&name), "{source}");
    }
    assert!(began.elapsed() < Duration::from_secs(10), "{:?}", began.elapsed());
    // Too deep is wrong, and not the end of the program.
    assert!(Pattern::of(&"(".repeat(100_000), "").is_none());
    assert!(Pattern::of(&format!("{}a{}", "(".repeat(5_000), ")".repeat(5_000)), "").is_none());
}

#[test]
fn a_rule_is_for_names_with_stars_or_between_slashes() {
    assert_eq!(between_slashes("/^IMG_/i"), Some(("^IMG_", "i")));
    assert_eq!(between_slashes("/a/b/"), Some(("a/b", "")));
    assert_eq!(between_slashes("//i"), None);
    assert_eq!(between_slashes("/a/B"), None);
    let stars = with_stars("*.(p?f)").expect("a pattern");
    assert!(stars.is_in("Report.(PDF)") && !stars.is_in("Report.(PDF) 2"));
}

/// The window in which a command is called for a folder with these files.
fn window_with(files: impl IntoIterator<Item = (String, File)>) -> Window {
    let window = Window::open(plugin(), &may(), json!({}));
    glint_plugin::run::stand_still(1_700_000_000_000.0);
    for (path, file) in files {
        window.around.files.borrow_mut().add(&path, file);
    }
    window
}

fn old(text: &str) -> File {
    let mut file = File::from(text);
    file.modified = Some(NOW - 3 * DAY);
    file
}

/// What the script did wrong: it only saw the first sign that Windows doesn't take, cut clean names after 64 letters, and lifted
/// files out of their folders on a drive to nowhere.
#[test]
fn what_the_script_did_wrong() {
    let long = "word ".repeat(20);
    let long = long.trim_end();
    let window = window_with([
        (r"D:\Box\a%3Ab%2Fc%3F.txt".into(), old("x")),
        (format!(r"D:\Box\{}.txt", long.replace(' ', "_")), old("x")),
        (r"D:\guide-pack\guide.pdf".into(), old("x")),
    ]);
    let page = window.run("tidy", &[r"D:\Box"]);
    page.fill("recipe", "polish");
    page.press("Apply 2 changes…");
    let files = window.around.files.borrow();
    assert!(files.has(r"D:\Box\a b c.txt"), "{:?}", files.paths());
    assert!(files.has(&format!(r"D:\Box\{long}.txt")), "{:?}", files.paths());
    drop(files);
    let page = window.run("tidy", &[r"D:\"]);
    page.fill("recipe", "unbox");
    page.press("Apply 1 change…");
    let files = window.around.files.borrow();
    assert!(
        files.has(r"D:\guide.pdf") && !files.has(r"D:\guide-pack"),
        "{:?}",
        files.paths()
    );
}

#[test]
fn files_that_there_is_no_room_for_stay_as_they_are() {
    let window = window_with((0..5_100).map(|number| (format!(r"C:\Box\{number:05}.txt"), old("x"))));
    let page = window.run("tidy", &[r"C:\Box"]);
    assert!(page.has("Apply 5,100 changes…"), "{:?}", page.buttons());
    page.list("plan-table").untick(7);
    page.press("Save to Desk");
    assert!(page.has("Apply 5,099 changes…"), "{:?}", page.buttons());
}

#[test]
fn every_language_has_every_sentence() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    assert_eq!(glint_plugin::test::words::wrong(&source, words::LANGUAGES), [""; 0]);
}
