//! Every translation in locales/ keeps exactly the placeholders its English key has, repeats included.
//!
//! build.rs leaves a mismatched entry out of its catalog and only warns (src/po.rs `usable`); this fails the test
//! run instead. It reads the .po files themselves, so it also sees a catalog build.rs's KNOWN list skips, and it
//! counts repeats, which `placeholders_differ` compares as a set.
#![expect(
    clippy::missing_panics_doc,
    reason = "a test panics when it fails, which the doctest of a library item would have to say"
)]

use glint_model::po;
use std::collections::BTreeMap;
use std::path::Path;

#[test]
fn every_translation_in_locales_keeps_its_english_placeholders() {
    let locales = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../locales");
    let mut files: Vec<_> = std::fs::read_dir(&locales)
        .unwrap_or_else(|e| panic!("{}: {e}", locales.display()))
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "po"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no catalogs in {}", locales.display());

    let mut checked = 0usize;
    let mut wrong = Vec::new();
    for path in files {
        let name = glint_model::paths::into_text(path.file_name().unwrap_or_default().to_os_string());
        let text = std::fs::read_to_string(&path).unwrap();
        let catalog = po::parse(&text).unwrap_or_else(|e| panic!("locales/{name}, {e}"));
        for entry in catalog.entries {
            // Untranslated and fuzzy entries show the English: nothing to check.
            if entry.translation.is_empty() || entry.fuzzy {
                continue;
            }
            // As `usable` reads a count: a text for one, and the forms zero and two, may leave {n} out.
            let number_known = (entry.context.is_none() && entry.count_of_one)
                || matches!(entry.context.as_deref(), Some("zero" | "two"));
            let (english, translation) = if number_known && !entry.translation.contains("{n}") {
                (entry.english.replace("{n}", ""), entry.translation.clone())
            } else {
                (entry.english.clone(), entry.translation.clone())
            };
            let (want, have) = (counted(&english), counted(&translation));
            if want != have {
                wrong.push(format!(
                    "locales/{name}:{}: {:?} {want:?} -> {:?} {have:?}",
                    entry.line, entry.english, entry.translation
                ));
            }
            checked += 1;
        }
    }
    assert!(checked > 0, "no translation was checked");
    assert!(
        wrong.is_empty(),
        "{} translations with other placeholders:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// The placeholders of `text` with how many times each is written: `%1`, `%`, and each `{name}`.
fn counted(text: &str) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    let mut rest = text.to_owned();
    while let Some(first) = po::placeholders(&rest).into_iter().next() {
        *counts.entry(first.clone()).or_default() += 1;
        rest = rest.replacen(&first, "", 1);
    }
    counts
}
