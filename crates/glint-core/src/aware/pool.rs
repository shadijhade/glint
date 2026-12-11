//! The two lanes of threads the probes run on.
//!
//! *Quiet* is for looking ahead, which nobody waits for: half the cores, each thread in Windows' efficiency mode
//! (EcoQoS: the efficiency cores of a hybrid CPU) and at background I/O priority, so it costs no heat and never
//! slows a listing. *Now* is for what something on screen waits for: every core, at normal priority.
//!
//! Each lane is a rayon pool made the first time it is used. Where one can't be made (a machine out of threads)
//! the lane is rayon's own global pool for good, and nothing else changes.

use super::Lane;
use std::cell::Cell;
use std::num::NonZero;
use std::sync::OnceLock;

// One pool for each lane in the whole app, so that probes from every tab share the lane's threads.
static QUIET: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();
// The same for the Now lane.
static NOW: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();

/// The machine's cores, 4 when it can't say.
fn cores() -> usize {
    std::thread::available_parallelism().map_or(4, NonZero::get)
}

/// How many threads each lane gets.
fn wanted(lane: Lane) -> usize {
    match lane {
        Lane::Quiet => (cores() / 2).clamp(2, 8),
        Lane::Now => cores().clamp(2, 12),
    }
}

thread_local! {
    /// Set on a lane's own threads once they are in COM's multithreaded apartment.
    static IN_MTA: Cell<bool> = const { Cell::new(false) };
}

/// Whether the calling thread is one of the lanes' own, already in COM's multithreaded apartment: where
/// Windows' asynchronous calls may be waited on directly, without a thread of their own for the wait.
pub fn in_mta() -> bool {
    IN_MTA.with(Cell::get)
}

/// What a lane's thread does first: COM (shortcuts and the PDF reader need it), and for the quiet lane the
/// efficiency mode and background priority. Older Windows may refuse either: the answers are ignored.
fn begin_thread(lane: Lane) {
    glint_win::com::mta();
    IN_MTA.with(|flag| flag.set(true));
    if lane == Lane::Quiet {
        let _ = glint_win::thread::background_mode();
        let _ = glint_win::thread::efficiency_mode();
    }
}

fn build(lane: Lane) -> Option<rayon::ThreadPool> {
    let name = match lane {
        Lane::Quiet => "quiet",
        Lane::Now => "now",
    };
    rayon::ThreadPoolBuilder::new()
        .num_threads(wanted(lane))
        .thread_name(move |i| format!("glint-aware-{name}-{i}"))
        .start_handler(move |_| begin_thread(lane))
        .build()
        .ok()
}

/// The lane's pool; None when it couldn't be made (rayon's global pool stands in).
fn pool(lane: Lane) -> Option<&'static rayon::ThreadPool> {
    let cell = match lane {
        Lane::Quiet => &QUIET,
        Lane::Now => &NOW,
    };
    cell.get_or_init(|| build(lane)).as_ref()
}

/// Runs `job` on the lane's threads, without waiting for it. A panic in it is noted in the crash log and costs
/// only that answer: rayon's own threads abort the process on one.
pub fn spawn(lane: Lane, job: impl FnOnce() + Send + 'static) {
    let guarded = move || {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).is_err() {
            crate::crash::note(format_args!("an awareness probe panicked"));
        }
    };
    match pool(lane) {
        Some(pool) => pool.spawn(guarded),
        None => rayon::spawn(guarded),
    }
}

/// Runs `work` inside the lane's pool and returns what it returns: rayon's `scope` and `par_iter` inside it use
/// the lane's threads.
pub fn install<R: Send>(lane: Lane, work: impl FnOnce() -> R + Send) -> R {
    match pool(lane) {
        Some(pool) => pool.install(work),
        None => work(),
    }
}

/// How many threads the lane has.
#[cfg(test)]
#[must_use]
pub(crate) fn threads(lane: Lane) -> usize {
    match pool(lane) {
        Some(pool) => pool.current_num_threads(),
        None => rayon::current_num_threads(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    fn wait_for(flag: &AtomicBool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if flag.load(Ordering::SeqCst) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    #[test]
    fn the_now_lane_has_at_least_as_many_threads_as_the_quiet_one() {
        assert!(threads(Lane::Quiet) >= 2);
        assert!(threads(Lane::Now) >= threads(Lane::Quiet));
    }

    #[test]
    fn a_job_spawned_on_each_lane_runs() {
        for lane in [Lane::Quiet, Lane::Now] {
            let done = Arc::new(AtomicBool::new(false));
            let flag = done.clone();
            spawn(lane, move || flag.store(true, Ordering::SeqCst));
            assert!(wait_for(&done), "{lane:?} never ran its job");
        }
    }

    #[test]
    fn the_lanes_threads_are_in_the_multithreaded_apartment_and_others_are_not() {
        assert!(!in_mta());
        for lane in [Lane::Quiet, Lane::Now] {
            assert!(install(lane, in_mta), "{lane:?}'s thread isn't in the MTA");
        }
        assert!(!std::thread::spawn(in_mta).join().unwrap());
    }

    /// Set in the child this test starts, so that the abort it causes ends the child and not the test runner.
    const PANIC_CHILD: &str = "GLINT_AWARE_PANIC_CHILD";

    #[test]
    fn a_panicking_probe_costs_its_answer_and_not_the_process() {
        if std::env::var_os(PANIC_CHILD).is_some() {
            spawn(Lane::Now, || panic!("probe"));
            let ran = Arc::new(AtomicBool::new(false));
            let flag = ran.clone();
            spawn(Lane::Now, move || flag.store(true, Ordering::SeqCst));
            std::process::exit(i32::from(!wait_for(&ran)));
        }
        let exe = std::env::current_exe().expect("the test binary");
        let status = std::process::Command::new(exe)
            .args([
                "--exact",
                "aware::pool::tests::a_panicking_probe_costs_its_answer_and_not_the_process",
                "--nocapture",
            ])
            .env(PANIC_CHILD, "1")
            .status()
            .expect("run the child test binary");
        assert!(status.success(), "a panicking probe ended the process: {status}");
    }

    #[test]
    fn install_returns_what_its_work_returns_and_runs_on_the_lane() {
        let answer = install(Lane::Now, || 6 * 7);
        assert_eq!(answer, 42);
        let name = install(Lane::Quiet, || std::thread::current().name().map(str::to_string));
        assert!(name.is_some_and(|n| n.starts_with("glint-aware-quiet-")));
    }
}
