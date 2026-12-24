//! "Check files in this folder": every file a checksum file (`.sha256`, `.sha512`, `.b3sum`) lists is checked in
//! the background, and what came of it is said in a toast, with the names of what doesn't match or isn't there.
//!
//! Not a dialog with a window of its own: the answer is a few lines, and the person was in the middle of
//! something else. The words are made by [`words`] from the engine's report, so they are tested without a window.

use crate::core_bridge;
use crate::kit::prelude::*;
use crate::notices::corner;
use crate::t;
use glint_core::checksums::Report;
use glint_model::format::{plural, plural_sentence};
use glint_model::paths::base_name;
use std::fmt::Display;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};

/// How many names of a kind are listed before "and 3 more".
const NAMES: usize = 4;

/// The toast that says the check is running, replaced by the one that says how it ended.
struct CheckingToast;

/// The number of the next check: each run's toast has its own id, so a run that ends removes only its own.
/// Process-wide because a run keeps no state between calls, and the window keeps the toasts by id.
static RUN: AtomicU64 = AtomicU64::new(0);

/// What the toast says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    /// Everything listed is there and matches.
    pub good: bool,
    pub title: SharedString,
    pub message: SharedString,
}

/// Checks the files the checksum file at `path` lists, off the UI thread, and shows how it went in the window.
pub fn open(window: &mut Window, cx: &mut App, path: String) {
    let name = base_name(&path).to_string();
    let checking = core_bridge::call(glint_core::checksums::check_sums(path.into()));
    follow(window, cx, name, checking);
}

/// Shows the toast that a check of `name` is running, then the one for its answer.
fn follow<E: Display + 'static>(
    window: &mut Window,
    cx: &mut App,
    name: String,
    checking: impl Future<Output = Result<Report, E>> + Send + 'static,
) {
    let run = RUN.fetch_add(1, Ordering::Relaxed);
    let checking_now =
        Notification::info(t!("Checking the files {name} lists…", name = name)).id1::<CheckingToast>(run);
    corner::show_under_way(checking_now, window, cx);
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let result = checking.await;
        handle
            .update(cx, |_, window, cx| {
                window.remove_notification1::<CheckingToast>(run, cx);
                let note = match result {
                    Ok(report) => {
                        let said = words(&report, &name);
                        let note = if said.good {
                            Notification::success(said.message)
                        } else {
                            Notification::warning(said.message).autohide(false)
                        };
                        note.title(said.title)
                    }
                    Err(reason) => Notification::error(reason.to_string()).title(t!("Couldn't check the files")),
                };
                window.push_notification(note, cx);
            })
            .ok();
    })
    .detach();
}

/// The first few names, then how many more.
fn names(all: &[String]) -> String {
    crate::i18n::list_with_more(&all[..all.len().min(NAMES)], all.len())
}

/// What to tell the person about `report`, for the checksum file called `sums`.
#[must_use]
pub fn words(report: &Report, sums: &str) -> Words {
    if report.listed == 0 {
        return Words {
            good: false,
            title: t!("Nothing to check"),
            message: t!("{name} lists no files Glint could check", name = sums),
        };
    }
    if report.all_good() {
        // On its own the sentence ends without a period, as every one-line message does; followed by another, with.
        let matched = match (report.listed, report.skipped) {
            (1, 0) => t!("The file matches {name}", name = sums),
            (n, 0) => t!("All {files} match {name}", files = plural(n, "file"), name = sums),
            (1, _) => t!("The file matches {name}.", name = sums),
            (n, _) => t!("All {files} match {name}.", files = plural(n, "file"), name = sums),
        };
        let unchecked = match report.skipped {
            0 => SharedString::default(),
            n => plural_sentence(n, "{n} line wasn't checked", "{n} lines weren't checked", &[]).into(),
        };
        return Words {
            good: true,
            title: t!("Checksums match"),
            message: crate::i18n::join(&[matched, unchecked], crate::i18n::Separator::Sentence).into(),
        };
    }
    let mut lines: Vec<String> = Vec::new();
    let bad = &report.mismatched;
    if !bad.is_empty() {
        lines.push(plural_sentence(
            bad.len(),
            "{n} file doesn't match: {names}",
            "{n} files don't match: {names}",
            &[("names", &names(bad))],
        ));
    }
    let gone = &report.missing;
    if !gone.is_empty() {
        lines.push(plural_sentence(
            gone.len(),
            "{n} file is missing: {names}",
            "{n} files are missing: {names}",
            &[("names", &names(gone))],
        ));
    }
    let stuck = &report.unreadable;
    if !stuck.is_empty() {
        lines.push(
            t!(
                "{files} couldn't be read: {names}",
                files = plural(stuck.len(), "file"),
                names = names(stuck)
            )
            .to_string(),
        );
    }
    lines.push(match report.ok {
        0 => t!("No file matches").to_string(),
        n => plural_sentence(n, "{n} file matches", "{n} files match", &[]),
    });
    Words {
        good: false,
        title: t!("Checksums don't all match"),
        message: lines.join("\n").into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::aware::Algo;

    fn english() -> std::sync::MutexGuard<'static, ()> {
        let guard = crate::testing::lock();
        crate::testing::set_rtl(false);
        guard
    }

    fn report(listed: usize, ok: usize) -> Report {
        Report {
            algo: Some(Algo::Sha256),
            listed,
            ok,
            ..Report::default()
        }
    }

    fn some(names: &[&str]) -> Vec<String> {
        names.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn everything_matching_is_said_once_and_with_the_lines_that_were_not_checked() {
        let _guard = english();
        let said = words(&report(3, 3), "SHA256SUMS.sha256");
        assert!(said.good);
        assert_eq!(
            (said.title.as_ref(), said.message.as_ref()),
            ("Checksums match", "All 3 files match SHA256SUMS.sha256")
        );
        let one = words(&report(1, 1), "a.sha256");
        assert_eq!(one.message.as_ref(), "The file matches a.sha256");
        let skipped = Report {
            skipped: 2,
            ..report(3, 3)
        };
        assert_eq!(
            words(&skipped, "a.sha256").message.as_ref(),
            "All 3 files match a.sha256. 2 lines weren't checked"
        );
        let one_line = Report {
            skipped: 1,
            ..report(1, 1)
        };
        assert_eq!(
            words(&one_line, "a.sha256").message.as_ref(),
            "The file matches a.sha256. 1 line wasn't checked"
        );
        // Two whole sentences, set apart by the catalog's words: nothing is glued on outside them.
        let pseudo = glint_model::i18n::speaking(glint_model::i18n::Language::Pseudo, || {
            words(&skipped, "a.sha256").message.to_string()
        });
        assert!(!pseudo.contains("]. ["), "{pseudo}");
        assert!(pseudo.ends_with("·]"), "{pseudo}");
    }

    #[test]
    fn what_doesnt_match_is_missing_or_unreadable_is_named_and_what_matched_is_counted() {
        let _guard = english();
        let r = Report {
            mismatched: some(&["b.iso", "c.zip"]),
            missing: some(&["gone.txt"]),
            unreadable: some(&["locked.bin"]),
            ..report(6, 2)
        };
        let said = words(&r, "x.sha256");
        assert!(!said.good);
        assert_eq!(said.title.as_ref(), "Checksums don't all match");
        assert_eq!(
            said.message.as_ref(),
            "2 files don't match: b.iso and c.zip\n1 file is missing: gone.txt\n1 file couldn't be read: locked.bin\n2 files match"
        );
    }

    /// Each count other than one is a whole sentence, its own text: the other languages' forms for them come with
    /// the catalog pass.
    #[test]
    fn counts_are_whole_sentences() {
        let _guard = english();
        let two = some(&["a", "b"]);
        let bad = Report {
            mismatched: two.clone(),
            missing: two.clone(),
            unreadable: two,
            ..report(8, 2)
        };
        let said = words(&bad, "x.sha256").message;
        assert!(said.contains("2 files don't match: "), "{said}");
        assert!(said.contains("2 files are missing: "), "{said}");
        assert!(said.contains("2 files couldn't be read: "), "{said}");
        assert!(said.ends_with("2 files match"), "{said}");
        assert_eq!(
            words(&report(1204, 1204), "x.sha256").message.as_ref(),
            "All 1,204 files match x.sha256"
        );
    }

    #[test]
    fn a_long_list_of_names_stops_at_four() {
        let _guard = english();
        let many: Vec<String> = (1..=7).map(|n| format!("f{n}")).collect();
        let r = Report {
            mismatched: many,
            ..report(7, 0)
        };
        let said = words(&r, "x.sha256");
        assert!(
            said.message
                .starts_with("7 files don't match: f1, f2, f3, f4 and 3 more\n"),
            "{}",
            said.message
        );
    }

    #[test]
    fn a_checksum_file_that_lists_nothing_has_nothing_to_check() {
        let _guard = english();
        let said = words(&Report::default(), "empty.sha256");
        assert!(!said.good);
        assert_eq!(said.title.as_ref(), "Nothing to check");
    }

    /// Bug: every check shared one toast id, so the first to finish took down the second's progress toast.
    #[gpui_kit::test]
    fn two_checks_at_once_keep_their_own_progress_toasts(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;
        let _guard = english();
        let mut visual = crate::testing::window(cx);
        visual.update(|window, cx| {
            follow(
                window,
                cx,
                "a.sha256".into(),
                std::future::pending::<Result<Report, std::io::Error>>(),
            );
            follow(
                window,
                cx,
                "b.sha256".into(),
                std::future::pending::<Result<Report, std::io::Error>>(),
            );
            window.render_frame(cx);
            assert_eq!(window.notifications(cx).len(), 2, "each run keeps its own toast");
        });
    }
}
