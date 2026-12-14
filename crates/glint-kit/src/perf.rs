//! Timings for measuring: how long a folder took from the click to the screen, what each step of it cost, and what
//! every frame did (docs/architecture/ui.md, "Speed is measured in the real app").
//!
//! `GLINT_FRAME_LOG` prints them to stderr as they come, among the frame log's lines (docs/gpui/VENDOR.md).
//! `GLINT_FRAME_STATS=<file>` keeps them in memory, so that nothing is written while Glint is measured, and writes what
//! they come to ([`Report`]) when it ends. Nothing is formatted, printed or kept unless one of them is set; asking costs
//! an atomic load each.

use glint_core::bench::{Measure, MemoryUse, Report};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

/// Whether the log is on (read once).
pub(crate) fn on() -> bool {
    // Read once: the environment is set when the process starts.
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("GLINT_FRAME_LOG").is_some())
}

/// Prints the line `line` makes, when the log is on.
pub fn say(line: impl FnOnce() -> String) {
    if on() {
        eprintln!("{}", line());
    }
}

/// Milliseconds since `from`.
#[must_use]
pub fn ms(from: Instant) -> f64 {
    from.elapsed().as_secs_f64() * 1000.0
}

/// Times a step from here to the end of the scope it is kept in: [`note`]d, and printed if it took a quarter of a
/// millisecond or more (`span name=… ms=…`). Nothing, not even a clock read, when neither is asked for.
#[must_use]
pub fn span(name: &'static str) -> Span {
    Span((on() || kept()).then(|| (name, Instant::now())))
}

/// See [`span`].
pub struct Span(Option<(&'static str, Instant)>);

impl Drop for Span {
    fn drop(&mut self) {
        if let Some((name, from)) = self.0 {
            let took = ms(from);
            note(name, took);
            if on() && took >= 0.25 {
                eprintln!("span name={name} ms={took:.2}");
            }
        }
    }
}

/// The file the numbers of this run are kept for (read once).
fn kept_for() -> Option<&'static Path> {
    static FILE: OnceLock<Option<PathBuf>> = OnceLock::new();
    FILE.get_or_init(|| std::env::var_os("GLINT_FRAME_STATS").map(PathBuf::from))
        .as_deref()
}

/// Whether this run's numbers are kept.
#[must_use]
pub fn kept() -> bool {
    kept_for().is_some()
}

/// Keeps what every frame costs from now on, when this run's numbers are kept. Before the first window opens.
pub fn keep_frames() {
    if !kept() {
        return;
    }
    gpui_kit::on_frame_timed(|cost| {
        let mut run = run();
        for (name, ms) in [
            ("draw", cost.draw),
            ("layout", cost.layout),
            ("prepaint", cost.prepaint),
            ("paint", cost.paint),
            ("a11y", cost.a11y),
            ("present", cost.present),
        ] {
            run.note(name, f64::from(ms));
        }
        if let Some(ms) = cost.input {
            run.note("input to frame", f64::from(ms));
        }
    });
}

/// Keeps `ms` with the other times of `name`.
pub fn note(name: &'static str, ms: f64) {
    if kept() {
        run().note(name, ms);
    }
}

/// What is kept from here on is the step `step`'s, until the next one begins. One that began before goes on.
pub fn step(step: &'static str) {
    if kept() {
        run().step(step);
    }
}

/// Keeps how much memory Glint uses now, after `step`.
pub fn note_memory(step: &'static str) {
    if kept() {
        let used = MemoryUse::now(step);
        run().memory.extend(used);
    }
}

/// Writes what was kept, as Glint ends.
pub fn write_kept() {
    let Some(file) = kept_for() else { return };
    let report = std::mem::take(&mut *run()).report();
    if let Err(error) = report.write(file) {
        glint_core::crash::note(format_args!(
            "couldn't write what was measured to {}: {error}",
            file.display()
        ));
    }
}

/// The run's numbers. Process-wide, as each part of Glint notes its own wherever it runs.
static RUN: Mutex<Run> = Mutex::new(Run {
    steps: Vec::new(),
    at: 0,
    memory: Vec::new(),
});

fn run() -> MutexGuard<'static, Run> {
    RUN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What is kept of a run.
#[derive(Default)]
struct Run {
    /// Each step's times by what was timed, in ms, in the order the steps began.
    steps: Vec<(&'static str, BTreeMap<&'static str, Vec<f64>>)>,
    /// Which of them is under way.
    at: usize,
    memory: Vec<MemoryUse>,
}

impl Run {
    fn step(&mut self, step: &'static str) {
        self.at = self
            .steps
            .iter()
            .position(|(begun, _)| *begun == step)
            .unwrap_or_else(|| {
                self.steps.push((step, BTreeMap::new()));
                self.steps.len() - 1
            });
    }

    fn note(&mut self, name: &'static str, ms: f64) {
        if self.steps.is_empty() {
            self.step("session");
        }
        self.steps[self.at].1.entry(name).or_default().push(ms);
    }

    /// Each step's measures, as `<step>: <what was timed>`.
    fn report(self) -> Report {
        let measures = self
            .steps
            .into_iter()
            .flat_map(|(step, timed)| timed.into_iter().map(move |(name, times)| (step, name, times)))
            .filter_map(|(step, name, times)| {
                let count = times.len() as u64;
                Measure::of(format!("{step}: {name}"), times, count)
            })
            .collect();
        Report::new(1, measures, self.memory)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names of what was kept, in order.
    fn names(run: Run) -> Vec<(&'static str, &'static str, usize)> {
        run.steps
            .into_iter()
            .flat_map(|(step, timed)| timed.into_iter().map(move |(name, times)| (step, name, times.len())))
            .collect()
    }

    #[test]
    fn times_are_kept_by_the_step_they_were_taken_in() {
        let mut run = Run::default();
        run.note("draw", 4.0);
        run.step("scroll");
        run.note("draw", 5.0);
        run.note("a11y", 0.5);
        run.step("open");
        run.note("draw", 6.0);
        // Scrolled again: the same step goes on.
        run.step("scroll");
        run.note("draw", 7.0);
        assert_eq!(
            names(run),
            [
                ("session", "draw", 1),
                ("scroll", "a11y", 1),
                ("scroll", "draw", 2),
                ("open", "draw", 1),
            ]
        );
    }

    #[test]
    fn a_step_with_nothing_timed_is_in_no_report() {
        let mut run = Run::default();
        run.step("idle");
        assert_eq!(names(run), []);
    }
}
