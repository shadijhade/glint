//! What panicked, kept in `panics.log` with Glint's data: when, in which thread, the message and where
//! in the code, so a crash can be told about (Settings → About → Copy diagnostics adds the last one).
//! Nothing is sent anywhere. Glint carries on after some (a damaged archive's decoder, caught), and
//! those are kept too. So are the failures it carries on from (`note`): a release build has no console to print them
//! on. Known limit: no backtrace, as release builds carry no symbols. `debug = "line-tables-only"` in the release
//! profile and `std::backtrace::Backtrace::force_capture()` here would give one, if reports need more.

use glint_model::cut::Cut;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Past this, the log moves to panics.old.log and starts again.
const MAX_LOG: u64 = 256 << 10;

/// Set once by [`install`], since the panic hook and [`note`] run on any thread and are given no folder.
static LOG: OnceLock<PathBuf> = OnceLock::new();

/// From now on, each panic is also written to `panics.log` in `data` (Glint's data folder), after
/// what Rust itself prints.
pub fn install(data: &Path) {
    if LOG.set(data.join("panics.log")).is_err() {
        return;
    }
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default(info);
        let _ = append("---", info);
    }));
}

/// A failure Glint carries on from: printed, and kept in the crash log, since a release build has no console to print
/// on. It goes under `+++`, a panic under `---`, so `last` still gives the last panic.
pub fn note(what: std::fmt::Arguments<'_>) {
    eprintln!("glint: {what}");
    let _ = append("+++", &what);
}

/// Appends an entry to the crash log, as [`append_to`] does.
///
/// # Errors
///
/// When no log was set up, or as [`append_to`].
fn append(mark: &str, what: &dyn std::fmt::Display) -> std::io::Result<()> {
    append_to(LOG.get().ok_or(std::io::ErrorKind::NotFound)?, mark, what)
}

/// Appends an entry to the log at `path`: `mark`, when, the version and the thread, then `what`.
///
/// # Errors
///
/// When the log can't be opened or written.
fn append_to(path: &Path, mark: &str, what: &dyn std::fmt::Display) -> std::io::Result<()> {
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_LOG) {
        // A log that can't be moved aside only keeps growing; the entry is still written.
        crate::fsx::unreported(
            std::fs::rename(path, path.with_file_name("panics.old.log")),
            crate::fsx::Unreported::NowhereToReport,
        );
    }
    let when = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    let thread = std::thread::current();
    // One write for the whole entry: the log is opened to append, so Windows puts each write at its end in one piece.
    // `writeln!` writes each piece of its format by itself, and entries of other threads got in between them.
    let entry = format!(
        "{mark} {when} · Glint {} · thread {}\n{what}\n",
        env!("CARGO_PKG_VERSION"),
        thread.name().unwrap_or("unnamed")
    );
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(entry.as_bytes())
}

/// The last panic written, for diagnostics; None when there's none.
pub fn last() -> Option<String> {
    let text = std::fs::read_to_string(LOG.get()?).ok()?;
    let at = text.rfind("--- ")?;
    let panic = text.cut(at..);
    Some(
        // Without the failures noted after it.
        panic
            .split_once("\n+++ ")
            .map_or(panic, |(panic, _)| panic)
            .chars()
            .take(4000)
            .collect::<String>()
            .trim_end()
            .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::sync::Barrier;

    /// A folder for a test's log, deleted when it goes out of scope, pass or fail.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("glint-panics-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn keeps_what_panicked() {
        let scratch = Scratch::new("kept");
        let dir = &scratch.0;
        install(dir);
        let _ = std::thread::Builder::new()
            .name("crasher".into())
            .spawn(|| panic!("on purpose"))
            .unwrap()
            .join();
        // Other tests' panics may land in it too: the whole log is looked at.
        let log = std::fs::read_to_string(dir.join("panics.log")).unwrap();
        assert!(
            log.contains("thread crasher") && log.contains("on purpose") && log.contains("crash.rs"),
            "{log}"
        );
        assert!(last().is_some());
        // A failure noted after it is kept too, and isn't taken for the last panic.
        note(format_args!("couldn't {}", "do it"));
        let log = std::fs::read_to_string(dir.join("panics.log")).unwrap();
        assert!(log.contains("\n+++ ") && log.contains("couldn't do it"), "{log}");
        assert!(last().is_some_and(|panic| !panic.contains("couldn't do it")));
    }

    /// Written in parts, entries of threads that panicked at the same moment cut into each other.
    #[test]
    fn entries_written_at_the_same_moment_are_each_whole() {
        const THREADS: usize = 16;
        const ROUNDS: usize = 8;
        let scratch = Scratch::new("at-once");
        let log = scratch.0.join("panics.log");
        for round in 0..ROUNDS {
            let start = Barrier::new(THREADS);
            std::thread::scope(|scope| {
                for i in 0..THREADS {
                    let (log, start) = (&log, &start);
                    std::thread::Builder::new()
                        .name(format!("writer-{round}-{i}"))
                        .spawn_scoped(scope, move || {
                            start.wait();
                            append_to(log, "---", &format_args!("from {round}-{i}")).unwrap();
                        })
                        .unwrap();
                }
            });
        }
        // An entry is two lines: the mark, when, the version and the thread, then what was written.
        let text = std::fs::read_to_string(&log).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let mut writers = BTreeSet::new();
        for entry in lines.chunks(2) {
            let writer = entry
                .last()
                .and_then(|said| said.strip_prefix("from "))
                .unwrap_or("none");
            let by = format!(" · Glint {} · thread writer-{writer}", env!("CARGO_PKG_VERSION"));
            let when = entry[0].strip_prefix("--- ").and_then(|line| line.strip_suffix(&by));
            assert!(
                when.is_some_and(|when| when.len() == "2026-12-15 10:00:00".len()),
                "cut into: {entry:#?}\n\nThe log:\n{text}"
            );
            writers.insert(writer);
        }
        let entries = THREADS * ROUNDS;
        assert_eq!((writers.len(), lines.len()), (entries, 2 * entries), "{text}");
    }
}
