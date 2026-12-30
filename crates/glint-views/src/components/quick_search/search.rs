//! What Quick Search does with names, apart from drawing them: the words typed, the order results come in,
//! the part of a name that matched, the status line, and the folders shown before anything is typed.
//!
//! All pure: the view and the tests call these directly.
//!
//! Strings are walked as `char`s, never by UTF-16 indices; the one range returned for the view ([`mark_range`]) is in
//! UTF-8 bytes on character boundaries, what GPUI's text runs take.

use crate::i18n::{self, Separator};
use crate::t;
use glint_model::entries::{FileEntry, is_hidden};
use glint_model::format::{format_count, format_duration};
use glint_model::location::Location;
use glint_model::paths::into_text;
use glint_model::rank::{Visit, frecency, typo_distance};
use glint_model::text::{fold, fold_lower, is_space, places};
use gpui_kit::SharedString;
use std::collections::HashMap;
use std::ops::Range;
use std::os::windows::ffi::OsStrExt as _;
use std::path::Path;

/// The search lane core knows Quick Search's search by, so a newer query ends the older one and Stop can end it.
pub const LANE: &str = "quick";
/// Shown; more are asked for, so the best can be picked from them.
pub const LIMIT: usize = 100;
/// How many names the index is asked for.
pub const ASKED: usize = 1000;
/// How many used folders are offered before anything is typed.
pub const USED_FOLDERS: usize = 8;

/// Windows' own folders and caches: what a search for your files rarely means (`SYSTEM`). Each folder is matched
/// between backslashes, in any case.
const SYSTEM_FOLDERS: &[&str] = &[
    "\\windows\\winsxs\\",
    "\\windows\\servicing\\",
    "\\windows\\assembly\\",
    "\\windows\\installer\\",
    "\\windows\\system32\\",
    "\\windows\\syswow64\\",
    "\\windows\\softwaredistribution\\",
    "\\windows\\systemapps\\",
    "\\windows\\immersivecontrolpanel\\",
    "\\programdata\\",
    "\\$recycle.bin\\",
    "\\appdata\\local\\temp\\",
    "\\appdata\\local\\packages\\",
    "\\appdata\\local\\microsoft\\",
    "\\node_modules\\",
    "\\.git\\",
];

/// Whether `path` is inside one of Windows' own folders or a cache.
#[must_use]
pub fn is_system(path: &Path) -> bool {
    // The folders' names are Unicode, so the path's text is enough to find them in it.
    let lower = into_text(path).to_lowercase();
    SYSTEM_FOLDERS.iter().any(|folder| lower.contains(folder))
}

/// The words typed, without filters (`ext:pdf`…) and wildcards; for paths, the last segment named.
/// As the search compares them ([`fold`]).
pub fn words_of(query: &str) -> Vec<String> {
    fold(query)
        .split(is_space)
        .filter(|w| !w.is_empty() && (!w.contains(':') || is_drive_path(w) || w.starts_with("path:")))
        .filter_map(|w| {
            let word = w.strip_prefix("path:").unwrap_or(w);
            let clean: String = word.chars().filter(|c| !matches!(c, '*' | '?' | '"')).collect();
            clean
                .rsplit(['\\', '/'])
                .find(|part| !part.is_empty())
                .map(str::to_string)
        })
        .collect()
}

/// `/^[a-z]:[\\/]/`: starts like a path on a drive ("c:\", "d:/").
fn is_drive_path(word: &str) -> bool {
    let mut chars = word.chars();
    matches!(
        (chars.next(), chars.next(), chars.next()),
        (Some('a'..='z'), Some(':'), Some('\\' | '/'))
    )
}

/// Whether `lower` has `first` at the start of a word (`(^|[\s._-])first`).
fn word_starts_with(lower: &str, first: &str) -> bool {
    lower.match_indices(first).any(|(at, _)| {
        lower
            .get(..at)
            .and_then(|before| before.chars().next_back())
            .is_none_or(|c| is_space(c) || matches!(c, '.' | '_' | '-'))
    })
}

/// How well each entry fits the words, lower is better: a name that is what was typed, then one that starts
/// with it, then one with a word that does, then the index's close matches (fewest typos first); then what's
/// outside Windows' own folders and not hidden.
pub(super) fn score(entry: &FileEntry, words: &[String]) -> usize {
    let first = words.first().map_or("", String::as_str);
    let name = &*fold_lower(&entry.lower);
    let stem = match name.rfind('.') {
        Some(dot) => name.get(..dot).unwrap_or(""),
        None => name,
    };
    let matched = if first.is_empty() || stem == first || name == first {
        0
    } else if name.starts_with(first) {
        1
    } else if word_starts_with(name, first) {
        2
    } else {
        3
    };
    let typos = if !first.is_empty() && !name.contains(first) {
        1 + typo_distance(&words.join(" "), &entry.name).unwrap_or(3)
    } else {
        0
    };
    (matched + typos) * 4 + if is_system(&entry.path) { 2 } else { 0 } + usize::from(is_hidden(entry))
}

/// The entries' indices, best first (`rank`): by score, then the shorter path (counted in UTF-16 units). Ties keep
/// their order.
#[must_use]
pub fn rank_order(entries: &[FileEntry], words: &[String]) -> Vec<usize> {
    let mut scored: Vec<(usize, usize, usize)> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| (score(e, words), e.path.as_os_str().encode_wide().count(), i))
        .collect();
    scored.sort_by_key(|&(score, length, _)| (score, length));
    scored.into_iter().map(|(_, _, i)| i).collect()
}

/// What a search has found so far, ranked as it grows: each batch from core is added and the best
/// [`LIMIT`] are handed back.
pub struct Collector {
    words: Vec<String>,
    entries: Vec<FileEntry>,
}

impl Collector {
    /// A collector for `query`'s words.
    #[must_use]
    pub fn new(query: &str) -> Self {
        Self {
            words: words_of(query),
            entries: Vec::new(),
        }
    }

    /// Adds a batch and returns the best [`LIMIT`] of everything so far, best first.
    pub fn add(&mut self, batch: impl IntoIterator<Item = FileEntry>) -> Vec<FileEntry> {
        self.entries.extend(batch);
        rank_order(&self.entries, &self.words)
            .into_iter()
            .take(LIMIT)
            .filter_map(|i| self.entries.get(i).cloned())
            .collect()
    }
}

/// Where in `name` the first typed word that it holds sits, as a byte range on character boundaries
/// (`Name`'s `<mark>`): the match is case-insensitive. None when no word is in it.
#[must_use]
pub fn mark_range(name: &str, words: &[String]) -> Option<Range<usize>> {
    places(name, words).into_iter().next()
}

/// The line under the results after a search: who answered, how many it found and how fast, each part set apart as
/// the language sets apart facts on one line.
#[must_use]
pub fn status_line(engine: &str, fuzzy: bool, count: usize, limited: bool, elapsed: f64) -> SharedString {
    let found = if limited {
        // For translators: a count that stopped at the limit, so there are more than it says: "500+".
        t!("{n}+", n = format_count(count))
    } else {
        format_count(count).into()
    };
    let time = format_duration(elapsed);
    let (close, tally) = match (fuzzy, count) {
        (false, _) => (None, t!("{found} found in {time}", found = found, time = time)),
        (true, 0) => (
            Some(t!("nothing as typed, nor close")),
            t!("{found} found in {time}", found = found, time = time),
        ),
        (true, _) => (
            Some(t!("nothing as typed")),
            t!("close matches: {found} found in {time}", found = found, time = time),
        ),
    };
    let parts = [
        Some(SharedString::from(engine.to_owned())),
        close,
        Some(tally),
        (count > LIMIT).then(|| t!("the best {n} shown", n = format_count(LIMIT))),
    ];
    i18n::join(&parts.into_iter().flatten().collect::<Vec<_>>(), Separator::Dot).into()
}

/// The folders used most, best first. A folder visited under several spellings (in upper and lower case) is listed
/// once, under the last one.
///
/// The command palette ranks the folders it offers the same way, with its own copy.
pub fn used_folders<'a>(
    visits: impl IntoIterator<Item = (&'a Location, Visit)>,
    limit: usize,
    now: i64,
) -> Vec<Location> {
    // Lower-case spelling → place in `folders`.
    let mut place: HashMap<String, usize> = HashMap::new();
    let mut folders: Vec<(&Location, f64)> = Vec::new();
    for (location, visit) in visits {
        let folder = (location, frecency(&visit, now));
        let at = *place.entry(location.lower_key()).or_insert(folders.len());
        match folders.get_mut(at) {
            Some(slot) => *slot = folder,
            None => folders.push(folder),
        }
    }
    // A stable sort, best first.
    folders.sort_by(|a, b| b.1.total_cmp(&a.1));
    folders
        .into_iter()
        .take(limit)
        .map(|(location, _)| location.clone())
        .collect()
}

/// A used folder as a result row: a folder at its exact path, named by its last part (the whole path for a drive).
#[must_use]
pub fn folder_entry(folder: &Location) -> FileEntry {
    FileEntry {
        name: folder.base_name().into_owned(),
        path: folder.to_path_buf(),
        dir: true,
        size: 0,
        modified: 0,
        attrs: 0,
        on_disk: glint_model::entries::OnDisk::UNKNOWN,
        lower: folder.text().to_lowercase(),
        ext_at: glint_model::entries::NO_EXT,
        origin: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::cut::Cut;
    use glint_model::entries::{RawEntry, attr, with_details};

    fn entry(path: &str) -> FileEntry {
        let name = path.rsplit('\\').next().unwrap_or(path).to_string();
        with_details(
            RawEntry {
                name: name.into(),
                path: Some(path.into()),
                ..Default::default()
            },
            "",
        )
    }

    fn hidden(path: &str) -> FileEntry {
        FileEntry {
            attrs: attr::HIDDEN,
            ..entry(path)
        }
    }

    fn paths(entries: &[FileEntry]) -> Vec<&str> {
        entries.iter().map(|e| e.path.to_str().unwrap()).collect()
    }

    #[test]
    fn words_leave_out_filters_and_wildcards_and_name_the_last_part_of_a_path() {
        assert_eq!(words_of("Report  ext:pdf size:>10mb"), ["report"]);
        assert_eq!(words_of("  budget 2026 "), ["budget", "2026"]);
        assert_eq!(words_of("*.pdf"), [".pdf"]);
        assert_eq!(words_of("\"my file\""), ["my", "file"]);
        assert_eq!(words_of(r"C:\Users\me\Notes"), ["notes"]);
        assert_eq!(words_of("path:src/lib/util"), ["util"]);
        assert_eq!(words_of("d:/photos/"), ["photos"]);
        assert_eq!(words_of("dm:7d ext:txt"), Vec::<String>::new());
        assert_eq!(words_of("   "), Vec::<String>::new());
        // A path with a colon after the drive letter only counts when it starts like a path.
        assert_eq!(words_of("note:today"), Vec::<String>::new());
        assert_eq!(words_of("تقرير الربع"), ["تقرير", "الربع"]);
    }

    #[test]
    fn system_folders_are_recognised_in_any_case() {
        assert!(is_system(Path::new(r"C:\Windows\WinSxS\x86\a.dll")));
        assert!(is_system(Path::new(r"C:\ProgramData\Foo\a.txt")));
        assert!(is_system(Path::new(r"C:\Users\me\AppData\Local\Temp\a.txt")));
        assert!(is_system(Path::new(r"D:\code\app\node_modules\left-pad\a.js")));
        assert!(is_system(Path::new(r"D:\code\app\.git\config")));
        assert!(!is_system(Path::new(r"C:\Windows\notepad.exe")));
        assert!(!is_system(Path::new(r"C:\Users\me\Documents\a.txt")));
        // The folder's own name isn't "inside" itself.
        assert!(!is_system(Path::new(r"D:\code\node_modules")));
    }

    #[test]
    fn exact_names_come_first_then_starts_then_word_starts_then_the_rest() {
        let found = [
            entry(r"C:\a\my-report-2024.txt"),
            entry(r"C:\a\report.pdf"),
            entry(r"C:\a\reports archive.zip"),
            entry(r"C:\a\an_report.docx"),
            entry(r"C:\a\unreported.txt"),
        ];
        let order = rank_order(&found, &words_of("report"));
        let ranked: Vec<&str> = order.iter().map(|&i| found[i].name.as_str()).collect();
        // report.pdf is the stem; reports… starts with it; an_report… and my-report… hold it at a word start
        // (the shorter path first); unreported holds it inside a word, in none of those.
        assert_eq!(
            ranked,
            [
                "report.pdf",
                "reports archive.zip",
                "an_report.docx",
                "my-report-2024.txt",
                "unreported.txt"
            ]
        );
    }

    #[test]
    fn system_folders_and_hidden_items_come_after_the_same_kind_of_match() {
        let found = [
            entry(r"C:\Windows\System32\notes.txt"),
            hidden(r"C:\Users\me\notes.txt"),
            entry(r"C:\Users\me\Documents\notes.txt"),
        ];
        let order = rank_order(&found, &words_of("notes"));
        assert_eq!(order, [2, 1, 0]);
    }

    #[test]
    fn close_matches_rank_by_typos_and_shorter_paths_break_ties() {
        let found = [
            entry(r"C:\data\recieve.txt"),
            entry(r"C:\x\receive.txt"),
            entry(r"C:\data\receive.txt"),
        ];
        // "recieve" is in the first by exact name; the other two are one edit away, the shorter path first.
        let order = rank_order(&found, &words_of("recieve"));
        assert_eq!(order, [0, 1, 2]);
        // No words (only filters): everything ties, so the order is the shorter path first, then as found.
        let order = rank_order(&found, &[]);
        assert_eq!(order, [1, 0, 2]);
    }

    #[test]
    fn the_collector_keeps_the_best_hundred_of_all_batches() {
        let mut collector = Collector::new("note");
        let first: Vec<FileEntry> = (0..150)
            .map(|n| entry(&format!(r"C:\many\a-note-{n:03}.txt")))
            .collect();
        let best = collector.add(first);
        assert_eq!(best.len(), LIMIT);
        // A later batch with a better name displaces the rest.
        let best = collector.add([entry(r"C:\z\note.txt")]);
        assert_eq!(best.len(), LIMIT);
        assert_eq!(paths(&best)[0], r"C:\z\note.txt");
    }

    #[test]
    fn the_matched_part_of_a_name_is_marked_whatever_its_case_or_script() {
        let words = words_of("REPORT");
        assert_eq!(mark_range("Annual Report.pdf", &words), Some(7..13));
        assert_eq!(mark_range("Annual.pdf", &words), None);
        // Arabic: byte offsets on character boundaries (two bytes a letter), the typed word found inside the name.
        let name = "تقرير الربع 1.pdf";
        let range = mark_range(name, &["الربع".to_string()]).expect("marked");
        assert_eq!(name.cut(range), "الربع");
        // The first word the name holds is the one marked.
        assert_eq!(
            mark_range("budget 2026.xlsx", &["zzz".into(), "2026".into()]),
            Some(7..11)
        );
        // A capital that takes another number of bytes in lower case doesn't shift the mark.
        assert_eq!(mark_range("Ⱥ İstanbul", &["stanbul".to_string()]), Some(5..12));
    }

    #[test]
    fn a_name_is_ranked_and_marked_by_an_i_with_or_without_its_dot() {
        for (name, stem) in [
            ("İstanbul.txt", "İstanbul"),
            ("I\u{307}stanbul.txt", "I\u{307}stanbul"),
            ("ıstanbul.txt", "ıstanbul"),
            ("ISTANBUL.txt", "ISTANBUL"),
        ] {
            let found = [entry(r"C:\a\old istanbul.txt"), entry(&format!(r"C:\a\{name}"))];
            for typed in ["istanbul", "İSTANBUL", "ıstanbul"] {
                let words = words_of(typed);
                assert_eq!(rank_order(&found, &words), [1, 0], "{name} by {typed}");
                let marked = mark_range(name, &words).map(|range| name.cut(range));
                assert_eq!(marked, Some(stem), "{name} by {typed}");
            }
        }
    }

    #[test]
    fn the_status_line_says_who_answered_how_many_and_how_fast() {
        let _guard = crate::testing::lock();
        crate::testing::set_rtl(false);
        assert_eq!(
            status_line("index", false, 12, false, 3.2),
            "index · 12 found in 3.2 ms"
        );
        assert_eq!(
            status_line("index", false, 500, true, 1234.0),
            "index · 500+ found in 1.23 s · the best 100 shown"
        );
        assert_eq!(
            status_line("index", true, 3, false, 40.0),
            "index · nothing as typed · close matches: 3 found in 40 ms"
        );
        assert_eq!(
            status_line("fd", true, 0, false, 40.0),
            "fd · nothing as typed, nor close · 0 found in 40 ms"
        );
    }

    /// The status line's parts are set apart by the separator the language words, not by one written into its
    /// fragments. The pseudo-language marks each joint, which the old fragments' " · " left out.
    #[test]
    fn the_status_lines_parts_are_set_apart_by_the_languages_separator() {
        use glint_model::i18n::{Language, speaking};
        let _guard = crate::testing::lock();
        let (said, parts) = speaking(Language::Pseudo, || {
            let parts = [
                "fd".to_string(),
                t!("nothing as typed").to_string(),
                t!(
                    "close matches: {found} found in {time}",
                    found = format_count(3),
                    time = format_duration(40.0)
                )
                .to_string(),
            ];
            (status_line("fd", true, 3, false, 40.0), parts)
        });
        let dotted = parts
            .into_iter()
            .reduce(|line, part| format!("[{line} · {part} ·]"))
            .unwrap_or_default();
        assert_eq!(said, dotted);
    }

    #[test]
    fn the_status_line_is_read_from_the_right_in_arabic_after_who_answered() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Ar, || status_line("index", false, 12, false, 3.2));
        assert!(said.starts_with("\u{200F}index\u{200F} · "), "{said:?}");
    }

    #[test]
    fn used_folders_are_listed_once_and_the_most_used_first() {
        let now = 10 * 24 * 3_600_000;
        let day = |n: i64| now - n * 24 * 3_600_000;
        let visit = |count, last| Visit { count, last };
        let visits = [
            (r"C:\Work", visit(10, day(30))),  // 2.5
            (r"C:\Photos", visit(1, day(30))), // 0.25, and replaced by the next spelling
            (r"C:\Old", visit(1, day(30))),    // 0.25
            (r"c:\photos", visit(1, day(0))),  // 4 (opened within the hour)
        ];
        let visits = visits.map(|(path, visit)| (Location::from_path(path), visit));
        let ranked = |limit: usize| -> Vec<String> {
            let folders = used_folders(visits.iter().map(|(folder, visit)| (folder, *visit)), limit, now);
            folders.iter().map(|folder| folder.text().into_owned()).collect()
        };
        assert_eq!(ranked(8), [r"c:\photos", r"C:\Work", r"C:\Old"]);
        assert_eq!(ranked(1), [r"c:\photos"]);
        // Ties keep the order the folders came in.
        let (a, b) = (Location::from_path(r"C:\A"), Location::from_path(r"C:\B"));
        let tie = used_folders([(&a, Visit::default()), (&b, Visit::default())], 8, now);
        assert_eq!(tie, [a, b]);
    }

    #[test]
    fn a_used_folder_row_is_a_folder_named_by_its_last_part() {
        let row = folder_entry(&Location::from_path(r"C:\Users\me\Projects\"));
        assert!(row.dir);
        assert_eq!(row.name, "Projects");
        assert_eq!(row.path, Path::new(r"C:\Users\me\Projects\"));
        // A drive is named as the path helper names it.
        assert_eq!(folder_entry(&Location::from_path(r"C:\")).name, "C:");
        assert_eq!(folder_entry(&Location::default()).name, "");
    }
}
