#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
use super::add::protected;
use super::copy::copy_file;
use super::names::key;
use super::plan::{clones_blocks, item_root, plan};
use super::run::{FORCE_WORKERS, ONCE_COPIED, SMALL_FILE, TO_ANOTHER_DRIVE, Work};
use super::verify::same;
use super::*;
use crate::testing::icacls;
use glint_model::num::{nearest_f64, usize_from_u64};
use glint_model::paths::into_text;
use glint_win::text::exact_path;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;

fn quiet() -> Job {
    Job::new(JobView::default(), Vec::new(), PathBuf::new())
}

/// A job on `sources` into `dest`, as `queue_add` makes one: the paths themselves, and the text the queue shows.
fn job_on(kind: JobKind, sources: &[&Path], dest: &Path) -> Job {
    let view = JobView {
        kind,
        sources: sources.iter().map(into_text).collect(),
        dest: into_text(dest),
        ..JobView::default()
    };
    Job::new(
        view,
        sources.iter().map(|source| source.to_path_buf()).collect(),
        dest.to_path_buf(),
    )
}

/// Runs `wait` with `job` on a thread of its own: what it returns, once it does.
fn waiting<T: Send + 'static>(job: &Arc<Job>, wait: fn(&Job) -> T) -> std::sync::mpsc::Receiver<T> {
    let (said, heard) = std::sync::mpsc::channel();
    let job = Arc::clone(job);
    std::thread::spawn(move || said.send(wait(&job)));
    heard
}

/// Long enough for a thread just started to be waiting, and far shorter than the wait a job used to time out of.
const SETTLE: Duration = Duration::from_millis(5);

/// Longer than a thread that is woken takes to go on, however busy the machine is. One whose wake-up is missed never does.
const SOON: Duration = Duration::from_secs(10);

#[test]
fn a_resume_or_a_cancel_reaches_a_held_job_at_once() {
    let job = Arc::new(quiet());
    let mut waited = Duration::ZERO;
    for _ in 0..20 {
        job.steer(|control| control.paused = true);
        let held = waiting(&job, Job::hold);
        std::thread::sleep(SETTLE);
        let resumed = Instant::now();
        job.steer(|control| control.paused = false);
        assert_eq!(held.recv_timeout(SOON), Ok(true));
        waited += resumed.elapsed();
    }
    // One of them may take long on a busy machine. A job that only looked every 250 ms took that long each time.
    assert!(waited < Duration::from_millis(20 * 125), "{waited:?}");
    job.steer(|control| control.paused = true);
    let held = waiting(&job, Job::hold);
    std::thread::sleep(SETTLE);
    job.steer(|control| control.cancelled = true);
    assert_eq!(held.recv_timeout(SOON), Ok(false));
}

/// Bug: a pause during the counting or a check changed nothing on screen, and then left a job that said "Copying" and stood
/// still. The time it waited is no slow copying either.
#[test]
fn a_paused_job_says_so_whatever_it_was_at_and_goes_on_with_that() {
    for state in [JobState::Planning, JobState::Copying, JobState::Checking] {
        let job = Arc::new(quiet());
        job.set(|v| v.state = state);
        job.pace().0 = ago(30);
        job.steer(|control| control.paused = true);
        let held = waiting(&job, Job::hold);
        let says_so = (0..2000).any(|_| {
            std::thread::sleep(SETTLE);
            job.view().state == JobState::Paused
        });
        assert!(says_so, "{state:?}");
        job.steer(|control| control.paused = false);
        assert_eq!(held.recv_timeout(Duration::from_secs(10)), Ok(true));
        assert_eq!(job.view().state, state);
        assert!(job.pace().0.elapsed() < Duration::from_secs(20));
    }
}

/// So many seconds ago.
fn ago(seconds: u64) -> Instant {
    Instant::now()
        .checked_sub(Duration::from_secs(seconds))
        .expect("the PC has been on for longer")
}

/// Bug: the speed was worked out once a file was copied. One big file said neither how fast it went nor how long it would
/// still take.
#[test]
fn a_big_file_says_how_fast_it_goes_while_it_is_copied() {
    let (dir, from, to) = from_and_to("speed");
    let (from, to) = (from.join("a.bin"), to.join("a.bin"));
    std::fs::write(&from, vec![7; 300_000]).unwrap();
    let job = quiet();
    // As if there had been 4 MB before it, in the last two seconds.
    job.pace().0 = ago(2);
    copy_file(&from, &to, false, &job, &AtomicU64::new(0), 4 << 20).unwrap();
    let speed = job.view().speed;
    let _ = std::fs::remove_dir_all(&dir);
    assert!(speed > 0.0 && speed <= nearest_f64(5_u32 << 20) / 2.0, "{speed}");
}

/// The check of a big file says how far it is: it reads the file, and then the copy.
#[test]
fn the_check_of_a_big_file_says_how_much_it_has_read() {
    let (dir, from, to) = from_and_to("check-says");
    let file = from.join("a.bin");
    std::fs::write(&file, vec![7; usize_from_u64(SMALL_FILE)]).unwrap();
    let job = job_on(JobKind::Copy, &[&file], &to);
    job.set(|v| v.verify = true);
    run(&job);
    let view = job.view().clone();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((view.state, view.verified), (JobState::Done, 1), "{:?}", view.errors);
    assert_eq!(view.checking, (2 * SMALL_FILE, 2 * SMALL_FILE));
}

/// Bug: a job that was cancelled while it counted what's to copy counted on to the end.
#[test]
fn a_cancelled_job_counts_no_further() {
    let (dir, from, to) = from_and_to("counts-no-further");
    std::fs::write(from.join("a.txt"), "a").unwrap();
    let job = quiet();
    job.steer(|control| control.cancelled = true);
    let mut failures = Vec::new();
    let (steps, folders) = plan(&job, std::slice::from_ref(&from), &to, &mut failures);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((steps.len(), folders.len(), failures.len()), (0, 0, 0));
}

#[test]
fn a_resume_cant_fall_between_a_held_jobs_look_and_its_wait() {
    let job = Arc::new(quiet());
    job.steer(|control| control.paused = true);
    // A held job looks at `control` and starts to wait without letting go of the lock in between.
    let looked = job.control();
    let resume = {
        let job = Arc::clone(&job);
        std::thread::spawn(move || job.steer(|control| control.paused = false))
    };
    std::thread::sleep(Duration::from_millis(50));
    assert!(!resume.is_finished(), "a resume waits for the job to wait");
    let (control, waited) = job
        .wake
        .wait_timeout_while(looked, Duration::from_secs(1), |control| control.paused)
        .unwrap();
    assert!(!waited.timed_out() && !control.paused);
    drop(control);
    resume.join().unwrap();
}

#[test]
fn an_answer_or_a_cancel_reaches_a_job_that_asks_at_once() {
    let job = Arc::new(quiet());
    let asking = waiting(&job, Job::answer);
    std::thread::sleep(SETTLE);
    job.steer(|control| control.answer = Some(Answer::Skip));
    assert_eq!(asking.recv_timeout(SOON), Ok(Some(Answer::Skip)));
    job.steer(|control| control.answer = None);
    let asking = waiting(&job, Job::answer);
    std::thread::sleep(SETTLE);
    job.steer(|control| control.cancelled = true);
    assert_eq!(asking.recv_timeout(SOON), Ok(None));
}

#[test]
fn the_pc_is_kept_awake_while_a_job_works_and_not_while_it_waits_for_the_user() {
    let awake = |job: &Job| job.awake.lock().unwrap().is_some();
    let waits: [fn(&Job) -> bool; 2] = [Job::hold, |job| job.answer().is_some()];
    let job = quiet();
    run_one(&job, |job| {
        assert!(awake(job));
        for wait in waits {
            job.steer(|control| {
                *control = Control {
                    paused: true,
                    ..Control::default()
                };
            });
            std::thread::scope(|scope| {
                let waiting = scope.spawn(|| wait(job));
                while awake(job) {
                    std::thread::yield_now();
                }
                job.steer(|control| {
                    *control = Control {
                        answer: Some(Answer::Skip),
                        ..Control::default()
                    };
                });
                assert!(waiting.join().unwrap());
            });
            assert!(awake(job));
        }
    });
    assert!(!awake(&job));
    run_one(&job, |_| panic!("on purpose"));
    assert!(!awake(&job), "a job that fails lets go of it too");
}

#[test]
fn a_job_that_panics_is_finished_as_failed_and_the_worker_goes_on() {
    let job = quiet();
    job.set(|view| view.state = JobState::Copying);
    // Returning at all is the worker going on to its next job.
    run_one(&job, |_| panic!("on purpose"));
    let view = job.view();
    assert_eq!(view.state, JobState::Failed);
    assert!(view.finished.is_some() && view.current.is_none());
}

#[test]
fn what_a_job_made_is_told_once_when_it_has_finished() {
    let job = quiet();
    job.set(|view| {
        view.state = JobState::Copying;
        view.made = vec![Made {
            from: "C:\\a".into(),
            to: "D:\\a".into(),
        }];
    });
    assert!(told(&job).made.is_empty(), "not while it copies");
    job.set(|view| view.state = JobState::Done);
    assert_eq!(told(&job).made.len(), 1, "the first word that it's done");
    assert!(told(&job).made.is_empty(), "and never again");
    assert_eq!(told(&job).state, JobState::Done);
}

/// A folder that went is followed before the job goes on with the next item, or waits for an answer.
#[test]
fn what_went_is_told_at_once_and_once() {
    let job = quiet();
    let went = |name: &str| Made {
        from: format!("C:\\{name}"),
        to: format!("D:\\{name}"),
    };
    let goes = |name: &str| job.set(|view| view.went.push(went(name)));
    job.set(|view| view.state = JobState::Asking);
    goes("a");
    assert_eq!(told(&job).went, [went("a")]);
    assert!(told(&job).went.is_empty(), "it was told");
    goes("b");
    goes("c");
    job.set(|view| view.state = JobState::Done);
    assert_eq!(told(&job).went, [went("b"), went("c")]);
    assert!(told(&job).went.is_empty(), "and never again");
}

/// Two reports of the queue are said in the order they were taken: the window never applies an older list
/// after a newer one, which would put a finished job back to running or lose its Undo.
#[test]
fn two_reports_of_the_queue_are_said_in_the_order_they_were_taken() {
    use std::sync::mpsc::{Sender, channel};
    // Puts the queue back as it was, and lets a held report go, even when an assert fails.
    struct Clear(Sender<()>);
    impl Drop for Clear {
        fn drop(&mut self) {
            let _ = self.0.send(());
            let mut q = queue();
            q.app = None;
            q.jobs.clear();
        }
    }
    // One job of this test alone in the queue, and a sink that keeps every list it is told, in order.
    let job = Arc::new(quiet());
    {
        let mut view = job.view();
        view.id = 9_999;
        view.state = JobState::Copying;
        view.files_done = 1;
    }
    let said: Arc<Mutex<Vec<Vec<JobView>>>> = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&said);
    let app = AppHandle::new(
        move |event| {
            if let Event::CopyQueue(jobs) = event {
                recorded.lock().unwrap_or_else(PoisonError::into_inner).push(jobs);
            }
        },
        |task| task(),
        |_| {},
    );
    {
        let mut q = queue();
        q.app = Some(app);
        q.jobs = vec![Arc::clone(&job)];
    }
    let (release, release_out) = channel();
    let _clear = Clear(release.clone());

    // The first report stops between its snapshot and its emit.
    let (reached_in, reached) = channel();
    let first = std::thread::spawn(move || {
        *HELD_REPORT.lock().unwrap_or_else(PoisonError::into_inner) = Some(HeldReport {
            thread: std::thread::current().id(),
            reached: reached_in,
            release: release_out,
        });
        tell(true);
    });
    reached.recv_timeout(SOON).expect("the first report reaches the seam");

    // A second report, of the list as it is after the first took it.
    job.view().files_done = 2;
    let (done_in, done) = channel();
    let second = std::thread::spawn(move || {
        tell(true);
        let _ = done_in.send(());
    });
    // Today the second report is said here; once tells are serialized it waits for the first to be released.
    let _ = done.recv_timeout(Duration::from_millis(200));
    release.send(()).unwrap();
    first.join().unwrap();
    second.join().unwrap();

    // What the app heard never goes backwards.
    let steps: Vec<u64> = said
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .flat_map(|jobs| jobs.iter().filter(|job| job.id == 9_999).map(|job| job.files_done))
        .collect();
    assert!(steps.len() >= 2, "{steps:?}");
    assert!(steps.windows(2).all(|pair| pair[0] <= pair[1]), "{steps:?}");
    assert_eq!(steps.last(), Some(&2), "{steps:?}");
}

/// An item whose marks didn't come along is among the failures of its job, in words that say the item itself went, and
/// once though a move names it as its copy is made and again as its original goes.
#[test]
fn an_item_whose_marks_didnt_come_along_is_a_failure_of_its_job_once() {
    use crate::marks::carry::{NotCarried, Uncarried};
    let left = |source: &str| Uncarried {
        source: source.into(),
        destination: format!("D:\\to\\{source}"),
        why: NotCarried::Unread {
            kind: io::ErrorKind::PermissionDenied,
            message: "Access is denied.".into(),
        },
    };
    let moved = quiet();
    tell_left(&moved, JobKind::Move, &[left("a.txt"), left("b.txt"), left("a.txt")]);
    tell_left(&moved, JobKind::Move, &[]);
    let why = "The marks file beside the original couldn't be read: Access is denied.";
    let failure = |path: &str, done: &str| Failure {
        path: path.into(),
        kind: FailureKind::MarksLeft,
        error: format!("{done}, but its marks didn't come along: {why}"),
    };
    assert_eq!(
        moved.view().errors,
        [failure("a.txt", "Moved"), failure("b.txt", "Moved")]
    );
    let copied = quiet();
    tell_left(&copied, JobKind::Copy, &[left("a.txt")]);
    assert_eq!(copied.view().errors, [failure("a.txt", "Copied")]);
    // Each sentence is translated whole, so the pseudo-language brackets the reason within the failure.
    let pseudo = glint_model::i18n::speaking(glint_model::i18n::Language::Pseudo, || {
        Failure::marks_left(JobKind::Move, &left("a.txt")).error
    });
    assert!(
        pseudo.starts_with('[') && pseudo.contains(": [") && pseudo.ends_with(']'),
        "{pseudo}"
    );
}

/// A folder moved within its drive whose marks didn't come along is named once the job has ended, and the job that
/// moved it is done. A folder's own marks are read and written whatever the drives keep, so the `.glint-marks` beside
/// it that can't be read leaves them behind.
#[test]
fn a_folder_moved_within_its_drive_whose_marks_didnt_come_along_is_named_by_a_done_job() {
    let dir = std::env::temp_dir().join(format!("glint-queue-marks-left-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(from.join("held")).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    // Everyone (S-1-1-0) may delete it but not read it, as on a share where another account wrote it.
    let sidecar = from.join(".glint-marks");
    std::fs::write(&sidecar, "{}\n").unwrap();
    icacls(&sidecar, &["/deny", "*S-1-1-0:(RD)"]);
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let job = job_on(JobKind::Move, &[&from.join("held")], &to);
    run(&job);
    icacls(&sidecar, &["/remove:d", "*S-1-1-0"]);

    let view = job.view().clone();
    assert!(
        to.join("held").is_dir() && !from.join("held").exists(),
        "the folder moved"
    );
    assert_eq!(view.state, JobState::Done, "{:?}", view.errors);
    assert!(
        matches!(&view.errors[..], [failure] if failure.path == text(&from.join("held"))
            && failure.kind == FailureKind::MarksLeft
            && failure.error.starts_with("Moved, but its marks didn't come along: ")),
        "{:?}",
        view.errors
    );
    assert_eq!(
        (
            view.failures(FailureKind::NotDone),
            view.failures(FailureKind::MarksLeft)
        ),
        (0, 1)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_this_account_may_not_change_isnt_the_queues() {
    let dir = std::env::temp_dir().join(format!("glint-queue-protected-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (open, shut, kept) = (dir.join("open"), dir.join("shut"), dir.join("kept"));
    for folder in [&open, &shut, &kept] {
        std::fs::create_dir_all(folder).unwrap();
    }
    std::fs::write(open.join("a.txt"), "a").unwrap();
    std::fs::write(kept.join("b.txt"), "b").unwrap();
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let (free, held, gone) = (open.join("a.txt"), kept.join("b.txt"), open.join("gone.txt"));
    // Everyone (S-1-1-0) is refused making files and folders in one folder, and taking the file out of another
    // (deleting it, and deleting from its folder: either would allow it).
    let everyone = "*S-1-1-0";
    icacls(&shut, &["/deny", &format!("{everyone}:(WD,AD)")]);
    icacls(&kept, &["/deny", &format!("{everyone}:(DC)")]);
    icacls(&kept.join("b.txt"), &["/deny", &format!("{everyone}:(DE)")]);
    let found = [
        protected(JobKind::Copy, std::slice::from_ref(&free), &kept),
        protected(JobKind::Copy, std::slice::from_ref(&free), &shut),
        protected(JobKind::Move, std::slice::from_ref(&free), &kept),
        // A copy takes nothing away.
        protected(JobKind::Copy, std::slice::from_ref(&held), &open),
        protected(JobKind::Move, std::slice::from_ref(&held), &open),
        protected(JobKind::Move, &[free.clone(), held.clone()], &dir),
        // One that's gone isn't refused: the job says so itself.
        protected(JobKind::Move, std::slice::from_ref(&gone), &kept),
    ];
    // Allowed again before anything is checked, so a failure leaves nothing that can't be deleted.
    icacls(&kept.join("b.txt"), &["/remove:d", everyone]);
    icacls(&kept, &["/remove:d", everyone]);
    icacls(&shut, &["/remove:d", everyone]);
    std::fs::remove_dir_all(&dir).unwrap();
    let held = text(&held);
    assert_eq!(
        found,
        [
            None,
            Some(text(&shut)),
            None,
            None,
            Some(held.clone()),
            Some(held),
            None
        ]
    );
}

#[test]
fn plans_copies_and_checks_them() {
    let dir = std::env::temp_dir().join(format!("glint-queue-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("from").join("sub")).unwrap();
    std::fs::create_dir_all(dir.join("to")).unwrap();
    std::fs::write(dir.join("from").join("a.txt"), "alpha").unwrap();
    std::fs::write(dir.join("from").join("sub").join("b.bin"), vec![7u8; 300_000]).unwrap();
    std::fs::write(dir.join("one.txt"), "one").unwrap();
    let mut failures = Vec::new();
    let sources = [dir.join("from"), dir.join("one.txt")];
    let (steps, folders) = plan(&quiet(), &sources, &dir.join("to"), &mut failures);
    assert_eq!(failures, Vec::<Failure>::new());
    assert_eq!(steps.len(), 3);
    assert_eq!(steps.iter().map(|s| s.size).sum::<u64>(), 5 + 300_000 + 3);
    assert!(folders.contains(&(dir.join("from").join("sub"), dir.join("to").join("from").join("sub"))));
    let job = quiet();
    let done = AtomicU64::new(0);
    for (_, folder) in &folders {
        std::fs::create_dir_all(folder).unwrap();
    }
    for step in &steps {
        copy_file(&step.from, &step.to, false, &job, &done, 0).unwrap();
        assert!(
            same(&step.from, &step.to, &job, &|_| ()).unwrap(),
            "{} reads the same",
            step.to.display()
        );
    }
    std::fs::write(dir.join("to").join("one.txt"), "changed").unwrap();
    assert!(!same(&dir.join("one.txt"), &dir.join("to").join("one.txt"), &job, &|_| ()).unwrap());
    let taken = dir.join("to").join("one.txt");
    assert_eq!(
        free_name(&taken, &HashSet::new()),
        Some(dir.join("to").join("one (2).txt"))
    );
    // A name the job already handed out isn't handed out again.
    let planned = HashSet::from([key(&dir.join("to").join("one (2).txt"))]);
    assert_eq!(free_name(&taken, &planned), Some(dir.join("to").join("one (3).txt")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn keep_both_numbers_a_name_with_every_unit_kept() {
    let dir = std::env::temp_dir().join(format!("glint-queue-surrogates-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (file, _) = crate::testing::surrogate_names(&dir);
    let numbered = crate::testing::name_with("a", 0xD800, "b (2).txt");
    assert_eq!(free_name(&dir.join(&file), &HashSet::new()), Some(dir.join(numbered)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A copy of a file whose name holds an unpaired surrogate copies that file, never the one whose name reads the
/// same as text (U+FFFD in place of the surrogate).
#[test]
fn a_copy_of_a_surrogate_name_acts_on_that_file() {
    let dir = std::env::temp_dir().join(format!("glint-queue-surrogate-copy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    let real = from.join(crate::testing::name_with("a", 0xD800, "b.txt"));
    let lookalike = from.join(crate::testing::name_with("a", 0xFFFD, "b.txt"));
    std::fs::write(&real, "kept").unwrap();
    std::fs::write(&lookalike, "other").unwrap();
    let job = job_on(JobKind::Copy, &[&real], &to);
    run(&job);
    let copied = std::fs::read_to_string(to.join(crate::testing::name_with("a", 0xD800, "b.txt")));
    let wrong = std::fs::read_to_string(to.join(crate::testing::name_with("a", 0xFFFD, "b.txt")));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        copied.ok().as_deref(),
        Some("kept"),
        "the copy is the file that was chosen"
    );
    assert_eq!(
        wrong.ok(),
        None,
        "the file whose name only reads the same is not copied"
    );
}

/// A copy into a folder whose name holds an unpaired surrogate goes into that folder, never into the one whose
/// name reads the same as text.
#[test]
fn a_copy_into_a_surrogate_folder_goes_there() {
    let dir = std::env::temp_dir().join(format!("glint-queue-surrogate-dest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    let real_dest = to.join(crate::testing::name_with("d", 0xDC00, "x"));
    let lookalike_dest = to.join(crate::testing::name_with("d", 0xFFFD, "x"));
    std::fs::create_dir(&real_dest).unwrap();
    std::fs::create_dir(&lookalike_dest).unwrap();
    let file = from.join("a.txt");
    std::fs::write(&file, "kept").unwrap();
    let job = job_on(JobKind::Copy, &[&file], &real_dest);
    run(&job);
    let here = std::fs::read_to_string(real_dest.join("a.txt"));
    let there = std::fs::read_to_string(lookalike_dest.join("a.txt"));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        here.ok().as_deref(),
        Some("kept"),
        "the copy is in the folder that was chosen"
    );
    assert_eq!(
        there.ok(),
        None,
        "the folder whose name only reads the same got nothing"
    );
}

/// A move of a file whose name holds an unpaired surrogate moves that file, and leaves the one whose name reads
/// the same as text where it was.
#[test]
fn a_move_of_a_surrogate_name_acts_on_that_file() {
    let dir = std::env::temp_dir().join(format!("glint-queue-surrogate-move-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    let real = from.join(crate::testing::name_with("a", 0xD800, "b.txt"));
    let lookalike = from.join(crate::testing::name_with("a", 0xFFFD, "b.txt"));
    std::fs::write(&real, "kept").unwrap();
    std::fs::write(&lookalike, "other").unwrap();
    let job = job_on(JobKind::Move, &[&real], &to);
    run(&job);
    let moved = std::fs::read_to_string(to.join(crate::testing::name_with("a", 0xD800, "b.txt")));
    let lookalike_kept = std::fs::read_to_string(&lookalike);
    let real_gone = !real.exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        moved.ok().as_deref(),
        Some("kept"),
        "the move is of the file that was chosen"
    );
    assert_eq!(
        lookalike_kept.ok().as_deref(),
        Some("other"),
        "the file whose name only reads the same stays"
    );
    assert!(real_gone, "the file that was chosen is gone from where it was");
}

#[test]
fn a_cancelled_job_stops_a_copy_and_its_check() {
    let dir = std::env::temp_dir().join(format!("glint-queue-cancelled-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (from, to) = (dir.join("from.bin"), dir.join("to.bin"));
    std::fs::write(&from, vec![7; 300_000]).unwrap();
    let job = quiet();
    job.steer(|control| control.cancelled = true);
    let copied = copy_file(&from, &to, false, &job, &AtomicU64::new(0), 0);
    assert!(matches!(copied, Err(FileError::Cancelled)), "{copied:?}");
    assert!(!to.exists());
    let checked = same(&from, &from, &job, &|_| ());
    assert!(matches!(checked, Err(FileError::Cancelled)), "{checked:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_in_use_is_reported_and_the_others_are_copied() {
    use std::io::Write;
    use std::os::windows::fs::OpenOptionsExt;
    let dir = std::env::temp_dir().join(format!("glint-queue-in-use-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    // The queue copies small files and big files in different ways.
    let [small, big, free] = ["small.bin", "big.bin", "free.bin"].map(|name| from.join(name));
    std::fs::write(&free, "free").unwrap();
    let open_alone = |path: &Path, size: u64| {
        let mut options = std::fs::File::options();
        let mut file = options.write(true).create_new(true).share_mode(0).open(path).unwrap();
        file.write_all(&vec![7; usize_from_u64(size)]).unwrap();
        file
    };
    let in_use = [open_alone(&small, 5), open_alone(&big, SMALL_FILE)];

    let text = |path: &Path| path.to_string_lossy().into_owned();
    let job = job_on(JobKind::Copy, &[&small, &big, &free], &to);
    run(&job);
    drop(in_use);
    assert_eq!(told(&job).left_out, 2);

    let view = job.view().clone();
    assert_eq!((view.files, view.bytes), (3, 5 + SMALL_FILE + 4));
    let failure = |path: &Path| Failure {
        path: text(path),
        kind: FailureKind::NotDone,
        error: "Another app is using this file, so it can't be read right now.".into(),
    };
    // By name, whichever was met first.
    assert_eq!(view.errors, [failure(&big), failure(&small)]);
    // All three are done with, one of them is copied.
    assert_eq!((view.files_done, view.bytes_done), (3, 5 + SMALL_FILE + 4));
    assert_eq!((view.copied(), view.failed), (1, 2));
    assert_eq!((view.state, view.uncopied_bytes), (JobState::Done, 5 + SMALL_FILE));
    assert_eq!(walk_count(&to), 1);
    assert_eq!(std::fs::read_to_string(to.join("free.bin")).unwrap(), "free");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Copies `count` small files through the queue's own `run` with `workers` workers: the seconds it took,
/// and the job it left.
fn timed_copy(count: usize, workers: usize, verify: bool) -> (f64, JobView) {
    let dir = std::env::temp_dir().join(format!("glint-queue-bench-{}-{count}-{workers}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&to).unwrap();
    for d in 0..(count / 500).max(1) {
        std::fs::create_dir_all(from.join(format!("d{d}"))).unwrap();
    }
    let data = vec![5u8; 4096];
    for i in 0..count {
        std::fs::write(
            from.join(format!("d{}", i % (count / 500).max(1)))
                .join(format!("f{i}.bin")),
            &data,
        )
        .unwrap();
    }
    let job = job_on(JobKind::Copy, &[&from], &to);
    job.set(|v| v.verify = verify);
    FORCE_WORKERS.set(workers);
    let start = Instant::now();
    run(&job);
    let seconds = start.elapsed().as_secs_f64();
    FORCE_WORKERS.set(0);
    let view = job.view().clone();
    let copied = walk_count(&to.join("from"));
    assert_eq!(copied, count, "every file is there");
    let _ = std::fs::remove_dir_all(&dir);
    (seconds, view)
}

fn walk_count(dir: &Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |entries| {
        entries
            .flatten()
            .map(|e| {
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    walk_count(&e.path())
                } else {
                    1
                }
            })
            .sum()
    })
}

/// Prints the cost of a copy of many small files (run with `-- --nocapture`; `GLINT_BENCH_COPY=50000`
/// for the big one) and checks what the job says at the end.
#[test]
fn small_files_cost_little_through_the_queue() {
    let count = std::env::var("GLINT_BENCH_COPY")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(2000);
    for workers in [1, 16] {
        let (seconds, view) = timed_copy(count, workers, false);
        println!(
            "queue copy of {count} small files, {workers} worker(s): {:.0} ms ({:.0} files/s)",
            seconds * 1000.0,
            nearest_f64(count) / seconds
        );
        assert_eq!(view.state, JobState::Done);
        assert_eq!(view.files, count as u64);
        assert_eq!(view.files_done, count as u64);
        assert_eq!(view.bytes_done, count as u64 * 4096);
        assert!(view.errors.is_empty(), "{:?}", view.errors);
        assert_eq!(view.made.len(), 1, "a new folder is one entry for Undo");
    }
}

#[test]
fn a_verified_queue_copy_counts_every_file_checked() {
    let (_, view) = timed_copy(300, 4, true);
    assert_eq!(view.state, JobState::Done);
    assert_eq!(view.verified, 300);
    assert_eq!(view.files_done, 300);
}

#[test]
fn only_a_volume_that_clones_blocks_skips_the_room_check() {
    let dir = std::env::temp_dir().join(format!("glint-queue-clone-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), "a").unwrap();
    let source = dir.join("a.txt");
    assert!(!clones_blocks(&[], &dir), "nothing to copy");
    assert!(
        !clones_blocks(&[PathBuf::from(r"Z:\no\such\file")], &dir),
        "a source that isn't there"
    );
    // The temp folder is NTFS on this PC: no block cloning, so a copy that doesn't fit is still refused.
    if reflink_copy::check_reflink_support(&source, &dir).is_ok_and(|s| s == reflink_copy::ReflinkSupport::Supported) {
        assert!(clones_blocks(std::slice::from_ref(&source), &dir));
    } else {
        assert!(!clones_blocks(std::slice::from_ref(&source), &dir));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_folder_that_cant_be_made_is_reported() {
    let dir = std::env::temp_dir().join(format!("glint-queue-no-folder-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(from.join("empty")).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    // A file where the copy of the folder belongs.
    std::fs::write(to.join("from"), "in the way").unwrap();

    let job = job_on(JobKind::Copy, &[&from], &to);
    run(&job);

    let view = job.view().clone();
    assert!(
        view.errors.iter().any(|f| f.path == to.join("from").to_string_lossy()),
        "{:?}",
        view.errors
    );
    assert_eq!((view.state, view.left_out), (JobState::Failed, 1));

    // Bug: a move took the folder away all the same.
    let job = job_on(JobKind::Move, &[&from], &to);
    *job.always.lock().unwrap() = Some(Answer::Skip);
    run(&job);
    let stays = from.join("empty").exists();
    let _ = std::fs::remove_dir_all(&dir);
    let view = told(&job);
    assert_eq!((view.state, view.outcome()), (JobState::Failed, (JobKind::Move, 0)));
    assert!(stays);
}

#[test]
fn a_read_only_file_past_max_path_is_made_writable() {
    let dir = std::env::temp_dir().join(format!("glint-queue-read-only-{}", std::process::id()));
    let file = dir.join("a".repeat(120)).join("b".repeat(120)).join("c.txt");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"kept").unwrap();
    let set_read_only = |read_only: bool| {
        let mut permissions = std::fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(read_only);
        std::fs::set_permissions(&file, permissions).unwrap();
    };
    set_read_only(true);
    assert!(file.as_os_str().len() > 260);
    clear_read_only(&file);
    let writable = !std::fs::metadata(&file).unwrap().permissions().readonly();
    set_read_only(false);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(writable);
}

/// The queue's words for what it couldn't do are in the interface's language, Windows' as it gives them.
#[test]
fn what_the_queue_couldnt_do_is_said_in_the_interfaces_language() {
    use glint_model::i18n::{Language, speaking};
    let gone = std::env::temp_dir().join(format!("glint-queue-said-{}", std::process::id()));
    let mut failures = Vec::new();
    let said = speaking(Language::Pseudo, || {
        plan(&quiet(), &[gone.join("a.txt")], &gone, &mut failures);
        let errors = [
            Error::NotAFolder(r"C:\a.txt".into()),
            Error::IntoItself(r"C:\a".into()),
            Error::InPlace("a".into()),
            Error::Protected(r"C:\Windows".into()),
            Error::OnlyOnServer("nas".into()),
            Error::NoJob,
        ]
        .map(|error| error.to_string());
        let files = [
            FileError::OutOfMemory,
            FileError::Copy(io::Error::from_raw_os_error(32)),
        ]
        .map(|error| error.to_string());
        errors.into_iter().chain(files).collect::<Vec<_>>()
    });
    assert_eq!(failures.len(), 1, "{failures:?}");
    for text in said.iter().chain([&failures[0].error]) {
        assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
    }
    let windows = FileError::Check(io::Error::other("The disk is full."));
    assert_eq!(speaking(Language::Pseudo, || windows.to_string()), "The disk is full.");
}

/// Bug: a link to a folder that was moved to another drive took the files out of the folder it points to.
#[test]
fn a_moved_link_stays_and_so_does_all_that_is_where_it_points() {
    let dir = std::env::temp_dir().join(format!("glint-queue-junction-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (outside, to) = (dir.join("outside"), dir.join("to"));
    std::fs::create_dir_all(outside.join("deep")).unwrap();
    std::fs::write(outside.join("file"), "kept").unwrap();
    // The name is taken there, so the link can't just be renamed, as on another drive.
    std::fs::create_dir_all(to.join("link")).unwrap();
    let link = dir.join("link");
    // A junction needs no rights of its own, where a symbolic link does.
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&link)
        .arg(&outside)
        .output()
        .is_ok_and(|out| out.status.success());
    assert!(made, "the junction couldn't be made");
    let job = job_on(JobKind::Move, &[&link], &to);
    run(&job);
    let kept = names_in(&outside);
    // Fails when the link is gone.
    let is_link_kept = std::fs::remove_dir(&link).is_ok();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((kept, is_link_kept), (vec!["deep".into(), "file".into()], true));
    let view = told(&job);
    assert_eq!((view.state, view.left_out, view.errors.len()), (JobState::Failed, 1, 1));
}

/// A small-copy worker that panics is reported as a failure of the job, not dropped.
#[test]
fn a_panicking_small_copy_worker_is_reported() {
    let dir = std::env::temp_dir().join(format!("glint-queue-panic-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    // A name no other test copies: its worker panics (run.rs).
    std::fs::write(from.join("glint-test-panic-on-purpose.bin"), vec![3u8; 1024]).unwrap();
    for i in 0..31 {
        std::fs::write(from.join(format!("f{i}.bin")), vec![3u8; 1024]).unwrap();
    }
    let job = job_on(JobKind::Copy, &[&from], &to);
    FORCE_WORKERS.set(2);
    run(&job);
    FORCE_WORKERS.set(0);
    let view = job.view().clone();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        view.errors
            .iter()
            .any(|f| f.kind == FailureKind::NotDone && f.error.contains("failed unexpectedly")),
        "{:?}",
        view.errors
    );
}

/// A link to another folder inside an item is left out, and the words that say so are in the interface's language.
/// They were English whatever the language.
#[test]
fn a_link_to_another_folder_is_left_out_in_the_interfaces_language() {
    use glint_model::i18n::{Language, speaking};
    let dir = std::env::temp_dir().join(format!("glint-queue-link-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (item, real) = (dir.join("item"), dir.join("real"));
    std::fs::create_dir_all(&item).unwrap();
    std::fs::create_dir_all(&real).unwrap();
    let link = item.join("link");
    // A junction needs no rights of its own, where a symbolic link does.
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&link)
        .arg(&real)
        .output()
        .is_ok_and(|out| out.status.success());
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let mut failures = Vec::new();
    if made {
        speaking(Language::Pseudo, || {
            plan(&quiet(), std::slice::from_ref(&item), &dir.join("to"), &mut failures)
        });
        let _ = std::fs::remove_dir(&link);
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(made, "the junction couldn't be made");
    assert!(
        matches!(&failures[..], [failure] if failure.path == text(&link)
            && failure.kind == FailureKind::NotDone
            && failure.error.starts_with('[')
            && failure.error.ends_with(']')),
        "{failures:?}"
    );
}

/// A cancelled move renames nothing more: the items it didn't rename are left to copy.
#[test]
fn a_cancelled_move_leaves_the_rest() {
    let dir = std::env::temp_dir().join(format!("glint-queue-cancel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    std::fs::write(from.join("a.txt"), "a").unwrap();
    let job = quiet();
    job.steer(|control| control.cancelled = true);
    let (left, _) = plan::move_within_drive(&job, vec![from.join("a.txt")], &to);
    let renamed = to.join("a.txt").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(left.len(), 1, "the item is left to copy");
    assert!(!renamed, "a cancelled move renamed the item anyway");
}

/// A source that is a drive root has no name to go under, so the plan reports it instead of skipping it.
#[test]
fn a_drive_root_source_is_reported() {
    let mut failures = Vec::new();
    let (steps, folders) = plan(
        &quiet(),
        &[PathBuf::from(r"C:\")],
        Path::new(r"D:\not-there"),
        &mut failures,
    );
    assert!(steps.is_empty() && folders.is_empty());
    assert!(
        matches!(&failures[..], [failure] if failure.path == r"C:\" && failure.kind == FailureKind::NotDone),
        "{failures:?}"
    );
}

/// A whole share has no file name either, but it has a name to go under: the share's.
#[test]
fn a_share_is_copied_under_its_own_name() {
    let to = Path::new(r"D:\to");
    for share in [r"\\nas\photos", r"\\nas\photos\", r"\\?\UNC\nas\photos"] {
        assert_eq!(item_root(to, Path::new(share)), to.join("photos"), "{share}");
    }
    assert_eq!(item_root(to, Path::new(r"\\nas\photos\2026")), to.join("2026"));
    assert_eq!(item_root(to, Path::new(r"C:\")), to);
}

/// A job whose only source is a drive root says it failed, not Done having copied nothing.
#[test]
fn a_job_of_a_drive_root_fails_instead_of_saying_done() {
    let dir = std::env::temp_dir().join(format!("glint-queue-drive-root-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let job = job_on(JobKind::Copy, &[Path::new(r"C:\")], &dir);
    run(&job);
    let view = job.view().clone();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(view.state, JobState::Failed);
    assert_eq!(view.failures(FailureKind::NotDone), 1, "{:?}", view.errors);
}

/// "Keep both" remembers the names it numbers for this job: a later file planned for one of them is
/// numbered again instead of overwriting it.
#[test]
fn keeping_both_never_numbers_two_copies_onto_one_name() {
    let dir = std::env::temp_dir().join(format!("glint-queue-both-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(to.join("from")).unwrap();
    std::fs::write(from.join("a.txt"), "one").unwrap();
    std::fs::write(from.join("a (2).txt"), "two").unwrap();
    std::fs::write(to.join("from").join("a.txt"), "old").unwrap();
    let job = job_on(JobKind::Copy, &[&from], &to);
    *job.always.lock().unwrap() = Some(Answer::Both);
    run(&job);
    let view = job.view().clone();
    let made: Vec<String> = view.made.iter().map(|made| made.to.clone()).collect();
    let mut unique = made.clone();
    unique.sort();
    unique.dedup();
    let mut kept =
        ["a (2).txt", "a (3).txt"].map(|name| std::fs::read_to_string(to.join("from").join(name)).unwrap_or_default());
    kept.sort();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(view.state, JobState::Done, "{:?}", view.errors);
    assert!(view.errors.is_empty(), "{:?}", view.errors);
    assert_eq!(made.len(), 2, "{made:?}");
    assert_eq!(unique.len(), made.len(), "two copies went to one name: {made:?}");
    assert_eq!(kept, ["one", "two"], "one copy overwrote the other");
}

/// Two sources of one name, both kept, go to two names: neither copy overwrites the other, and the
/// file that was there stays.
#[test]
fn two_sources_of_one_name_kept_both_go_to_two_names() {
    let dir = std::env::temp_dir().join(format!("glint-queue-same-name-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (first, second, to) = (dir.join("first"), dir.join("second"), dir.join("to"));
    std::fs::create_dir_all(&first).unwrap();
    std::fs::create_dir_all(&second).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    std::fs::write(first.join("a.txt"), "one").unwrap();
    std::fs::write(second.join("a.txt"), "two").unwrap();
    std::fs::write(to.join("a.txt"), "old").unwrap();
    let job = job_on(JobKind::Copy, &[&first.join("a.txt"), &second.join("a.txt")], &to);
    *job.always.lock().unwrap() = Some(Answer::Both);
    run(&job);
    let view = job.view().clone();
    let made: Vec<String> = view.made.iter().map(|made| made.to.clone()).collect();
    let mut unique = made.clone();
    unique.sort();
    unique.dedup();
    let mut kept = ["a (2).txt", "a (3).txt"].map(|name| std::fs::read_to_string(to.join(name)).unwrap_or_default());
    kept.sort();
    let old = std::fs::read_to_string(to.join("a.txt")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(view.state, JobState::Done, "{:?}", view.errors);
    assert_eq!(unique.len(), made.len(), "two copies went to one name: {made:?}");
    assert_eq!(kept, ["one", "two"], "one copy overwrote the other");
    assert_eq!(old, "old");
}

/// Bug: of two files of one name both were copied, the second over the first. A move to another drive then took the first
/// one's original away too, with no copy of it left, and Undo gave both the text of the second.
#[test]
fn a_file_that_one_of_its_name_replaces_stays_where_it_is() {
    let moves_between_drives: fn(&Job) = copy_and_remove;
    // How it goes, and which of the two are still where they were.
    let cases = [
        (JobKind::Copy, run as fn(&Job), [true, true]),
        (JobKind::Move, moves_between_drives, [true, false]),
        (JobKind::Move, run, [true, false]),
    ];
    for (kind, go, stay) in cases {
        let (dir, from, to) = from_and_to("one-replaces");
        let files = ["a\\x", "b\\x"].map(|name| from.join(name));
        for file in &files {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, into_text(file)).unwrap();
        }
        let job = job_on(kind, &[&files[0], &files[1]], &to);
        *job.always.lock().unwrap() = Some(Answer::Replace);
        go(&job);
        let there = std::fs::read_to_string(to.join("x")).unwrap();
        let stayed = [files[0].is_file(), files[1].is_file()];
        let _ = std::fs::remove_dir_all(&dir);
        let view = told(&job);
        let last = Made {
            from: into_text(&files[1]),
            to: into_text(to.join("x")),
        };
        assert_eq!(view.outcome(), (kind, 1));
        assert_eq!((there, stayed), (last.from.clone(), stay), "{kind:?}");
        assert_eq!((view.made, view.state), (vec![last], JobState::Done), "{kind:?}");
    }
}

/// Bug: of two files of one name on one drive the first was renamed there and the second copied over it. After a cancel
/// Undo then put the text of the second where the first had been.
#[test]
fn a_stopped_move_of_files_of_one_name_takes_none_away() {
    let (dir, from, to) = from_and_to("one-name-stopped");
    let files = ["a\\x", "b\\x", "glint-test-cancel-on-purpose.bin"].map(|name| from.join(name));
    for file in &files {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, into_text(file)).unwrap();
    }
    // Its name is taken there, so it isn't renamed.
    std::fs::write(to.join("glint-test-cancel-on-purpose.bin"), "old").unwrap();
    let job = job_on(JobKind::Move, &[&files[0], &files[1], &files[2]], &to);
    *job.always.lock().unwrap() = Some(Answer::Replace);
    run(&job);
    let own = files.map(|file| std::fs::read_to_string(&file).unwrap() == into_text(&file));
    let _ = std::fs::remove_dir_all(&dir);
    let view = told(&job);
    assert_eq!((view.state, own, view.made.len()), (JobState::Cancelled, [true; 3], 0));
}

/// Skip leaves the name that is taken as it is, counts the source as done, and lists nothing for Undo.
#[test]
fn skipping_a_taken_name_keeps_the_file_there_and_counts_it_done() {
    let dir = std::env::temp_dir().join(format!("glint-queue-skip-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    std::fs::write(from.join("a.txt"), "source").unwrap();
    std::fs::write(to.join("a.txt"), "kept").unwrap();
    let job = job_on(JobKind::Copy, &[&from.join("a.txt")], &to);
    *job.always.lock().unwrap() = Some(Answer::Skip);
    run(&job);

    let view = job.view().clone();
    let kept = std::fs::read_to_string(to.join("a.txt")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(view.state, JobState::Done, "{:?}", view.errors);
    assert!(view.errors.is_empty(), "{:?}", view.errors);
    assert_eq!(kept, "kept", "the file that was there was overwritten");
    assert!(view.made.is_empty(), "{:?}", view.made);
    assert_eq!(
        (view.files_done, view.bytes_done),
        (1, 6),
        "the skipped source counts as done"
    );
    assert_eq!((view.copied(), view.skipped, view.uncopied_bytes), (0, 1, 6));
    assert_eq!(view.left_out, 1);
}

/// Bug: a folder copied again onto a stick that held nearly all of it was refused for want of room, before anyone was asked
/// whether to skip what is there.
#[test]
fn what_is_skipped_or_replaced_needs_no_room() {
    let (dir, from, to) = from_and_to("room");
    std::fs::write(from.join("a.txt"), vec![7; 100]).unwrap();
    std::fs::write(to.join("a.txt"), vec![7; 40]).unwrap();
    let needed = |answer| {
        let job = job_on(JobKind::Copy, &[&from.join("a.txt")], &to);
        *job.always.lock().unwrap() = Some(answer);
        let (steps, folders) = plan(&job, &job.sources, &to, &mut Vec::new());
        let work = Work::new(&job, job.sources.clone(), steps, folders);
        work.ask_names().map(|settled| settled.room())
    };
    let needed = [Answer::Skip, Answer::Replace, Answer::Both].map(needed);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(needed, [Some(0), Some(60), Some(100)]);
}

/// Bug: a copy that was cancelled left what it had made without a way to take it back. A move lists nothing: its originals are
/// all still there.
#[test]
fn a_cancelled_copy_lists_what_it_made_for_undo() {
    // Whether the folder was there before, and what is listed.
    let cases = [
        (JobKind::Copy, false, &["album"][..]),
        (JobKind::Copy, true, &["album\\a.txt", "album\\b.txt"][..]),
        (JobKind::Move, true, &[][..]),
    ];
    for (kind, was_there, listed) in cases {
        let (dir, from, to) = from_and_to("cancelled-made");
        let album = from.join("album");
        std::fs::create_dir_all(&album).unwrap();
        // The third cancels the job as it is reached (run.rs).
        let names = ["a.txt", "b.txt", "glint-test-cancel-on-purpose.bin", "h.txt"];
        for name in names {
            std::fs::write(album.join(name), name).unwrap();
        }
        if was_there {
            std::fs::create_dir_all(to.join("album")).unwrap();
        }
        let job = job_on(kind, &[&album], &to);
        copy_and_remove(&job);
        let view = job.view().clone();
        let there = [walk_count(&album), walk_count(&to)];
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            (view.state, view.copied()),
            (JobState::Cancelled, 2),
            "{:?}",
            view.errors
        );
        let made: Vec<PathBuf> = view.made.iter().map(|made| PathBuf::from(&made.to)).collect();
        assert_eq!(made, listed.iter().map(|name| to.join(name)).collect::<Vec<_>>());
        assert_eq!(there, [4, 2], "what was copied stays, and so do the originals");
    }
}

/// Bug: while a job asked about one name, somebody else could make the folder of another of its items there. Files in it were
/// replaced without a question, and Undo sent all of it to the Recycle Bin.
#[test]
fn what_somebody_else_makes_there_during_a_question_is_theirs() {
    let (dir, from, to) = from_and_to("made-meanwhile");
    let (trip, note) = (from.join("Trip"), from.join("note.txt"));
    std::fs::create_dir(&trip).unwrap();
    for name in ["day 1.txt", "day 2.txt"] {
        std::fs::write(trip.join(name), "mine").unwrap();
    }
    std::fs::write(&note, "mine").unwrap();
    std::fs::write(to.join("note.txt"), "there").unwrap();
    let job = Arc::new(job_on(JobKind::Copy, &[&trip, &note], &to));
    let running = waiting(&job, run);
    while job.view().state != JobState::Asking {
        std::thread::sleep(SETTLE);
    }
    std::fs::create_dir(to.join("Trip")).unwrap();
    std::fs::write(to.join("Trip").join("day 1.txt"), "theirs").unwrap();
    job.steer(|control| control.answer = Some(Answer::Skip));
    running.recv().unwrap();

    let view = job.view().clone();
    let theirs = std::fs::read_to_string(to.join("Trip").join("day 1.txt")).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(theirs, "theirs", "it isn't replaced unasked");
    let failed: Vec<&str> = view.errors.iter().map(|failure| failure.path.as_str()).collect();
    assert_eq!(failed, [into_text(to.join("Trip").join("day 1.txt"))]);
    let made: Vec<&str> = view.made.iter().map(|made| made.to.as_str()).collect();
    assert_eq!(
        made,
        [into_text(to.join("Trip").join("day 2.txt"))],
        "only this is Undo's"
    );
}

/// Bug: a job that was cancelled had taken the read-only and hidden marks off every file that it was to replace, also off those
/// it never got to.
#[test]
fn a_cancelled_job_leaves_the_files_alone_that_it_never_replaced() {
    let (dir, from, to) = from_and_to("cancelled-replacing");
    // The first cancels the job as it is reached (run.rs).
    let names = ["glint-test-cancel-on-purpose.bin", "read only.txt"];
    let sources = names.map(|name| {
        std::fs::write(from.join(name), "mine").unwrap();
        std::fs::write(to.join(name), "there").unwrap();
        from.join(name)
    });
    let kept = to.join(names[1]);
    let mut permissions = std::fs::metadata(&kept).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&kept, permissions).unwrap();
    let job = job_on(JobKind::Copy, &sources.each_ref().map(PathBuf::as_path), &to);
    *job.always.lock().unwrap() = Some(Answer::Replace);
    run(&job);
    let read_only = std::fs::metadata(&kept).unwrap().permissions().readonly();
    clear_read_only(&kept);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(job.view().state, JobState::Cancelled);
    assert!(read_only, "it wasn't replaced, so it is as it was");
}

/// Bug: a copy that Windows refused where it goes was told as a failure of its original, "report.docx: Another app is using this
/// file, so it can't be read right now", though nobody used that one. And with nothing copied the job said "Done: 2 files".
#[test]
fn a_copy_that_cant_be_written_is_told_as_the_copys_failure() {
    use std::os::windows::fs::OpenOptionsExt;
    let (dir, from, to) = from_and_to("in-use-there");
    let names = ["big.bin", "small.bin"];
    for (name, size) in names.into_iter().zip([SMALL_FILE, 5]) {
        std::fs::write(from.join(name), vec![7; usize_from_u64(size)]).unwrap();
        std::fs::write(to.join(name), "there").unwrap();
    }
    let open_alone = |name: &str| {
        let mut options = std::fs::File::options();
        options.read(true).share_mode(0).open(to.join(name)).unwrap()
    };
    let in_use = names.map(open_alone);
    let sources = names.map(|name| from.join(name));
    let job = job_on(JobKind::Copy, &sources.each_ref().map(PathBuf::as_path), &to);
    *job.always.lock().unwrap() = Some(Answer::Replace);
    run(&job);
    drop(in_use);

    let view = job.view().clone();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(view.errors.len(), 2, "{:?}", view.errors);
    for (failure, name) in view.errors.iter().zip(names) {
        assert_eq!(Path::new(&failure.path), to.join(name));
        assert!(
            failure.error.starts_with("It couldn't be written there: "),
            "{failure:?}"
        );
    }
    assert_eq!((view.state, view.copied()), (JobState::Failed, 0));
}

/// Bug: an original that opens but can't be read to its end was told as a copy that couldn't be written.
#[test]
fn an_original_that_cant_be_read_is_told_as_its_own_failure() {
    let (dir, from, to) = from_and_to("locked-here");
    let mail = from.join("mail.pst");
    std::fs::write(&mail, "letters").unwrap();
    let in_use = std::fs::File::options().read(true).write(true).open(&mail).unwrap();
    in_use.lock().unwrap();
    let job = job_on(JobKind::Copy, &[&mail], &to);
    run(&job);
    drop(in_use);

    let view = job.view().clone();
    let _ = std::fs::remove_dir_all(&dir);
    let failed: Vec<&str> = view.errors.iter().map(|failure| failure.path.as_str()).collect();
    assert_eq!(failed, [into_text(&mail)], "{:?}", view.errors);
}

/// Bug: a job that was cancelled within a big file said "Cancelled: 1 file (9 GB)" of the one with 1 GB that it had copied.
#[test]
fn a_file_that_was_stopped_is_not_among_the_bytes_that_are_done() {
    let (dir, from, to) = from_and_to("stopped-bytes");
    // The second cancels the job once some of it is copied.
    let sources = [
        ("a.bin", SMALL_FILE),
        ("glint-test-cancel-on-purpose.bin", 8 * SMALL_FILE),
    ]
    .map(|(name, size)| {
        std::fs::write(from.join(name), vec![7; usize_from_u64(size)]).unwrap();
        from.join(name)
    });
    let job = job_on(JobKind::Copy, &sources.each_ref().map(PathBuf::as_path), &to);
    run(&job);
    let view = job.view().clone();
    let there = walk_count(&to);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((view.state, view.copied(), there), (JobState::Cancelled, 1, 1));
    assert_eq!(view.bytes_done, SMALL_FILE);
}

/// Bug: Windows drops a dot or a space at the end of a name in a plain path. A move of "report." deleted the "report" beside
/// it.
#[test]
fn a_move_of_a_name_that_ends_in_a_dot_leaves_the_file_beside_it() {
    for verify in [false, true] {
        let (dir, from, to) = from_and_to("loose-move");
        std::fs::write(from.join("report"), "another").unwrap();
        std::fs::write(exact_path(&from.join("report.")), "this one").unwrap();
        let job = job_on(JobKind::Move, &[&from.join("report.")], &to);
        job.set(|v| v.verify = verify);
        // Copied and then deleted, as between two drives.
        copy_and_remove(&job);

        let view = job.view().clone();
        let (left, went) = (names_in(&from), names_in(&to));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(view.errors.is_empty(), "{:?}", view.errors);
        assert_eq!(
            (left, went),
            (vec!["report".into()], vec!["report.".into()]),
            "{verify}"
        );
    }
}

/// Bug: the queue took such a name for free, and copied over the file that had it.
#[test]
fn a_taken_name_that_ends_in_a_dot_is_asked_about() {
    let (dir, from, to) = from_and_to("loose-taken");
    let (mine, there) = (from.join("report."), to.join("report."));
    std::fs::write(exact_path(&mine), "mine").unwrap();
    std::fs::write(exact_path(&there), "there").unwrap();
    let job = job_on(JobKind::Copy, &[&mine], &to);
    *job.always.lock().unwrap() = Some(Answer::Skip);
    run(&job);
    let skipped = job.view().skipped;
    let kept = std::fs::read_to_string(exact_path(&there)).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((skipped, kept.as_str()), (1, "there"));
}

/// Bug: a folder "Vol. 1." became an empty "Vol. 1", and none of its files was copied. A move also took the empty folders out
/// of the "Vol. 1" beside it.
#[test]
fn a_folder_whose_name_ends_in_a_dot_goes_whole() {
    for kind in [JobKind::Copy, JobKind::Move] {
        let (dir, from, to) = from_and_to("loose-folder");
        let volume = from.join("Vol. 1.");
        std::fs::create_dir_all(from.join("Vol. 1").join("empty")).unwrap();
        std::fs::create_dir_all(exact_path(&volume.join("notes "))).unwrap();
        std::fs::write(exact_path(&volume.join("notes ").join("a.txt")), "text").unwrap();
        let job = job_on(kind, &[&volume], &to);
        copy_and_remove(&job);

        let view = job.view().clone();
        let there = std::fs::read_to_string(exact_path(&to.join("Vol. 1.").join("notes ").join("a.txt")));
        let beside = from.join("Vol. 1").join("empty").is_dir();
        let (left, went) = (names_in(&from), names_in(&to));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(view.errors.is_empty(), "{kind:?}: {:?}", view.errors);
        assert_eq!(there.ok().as_deref(), Some("text"));
        assert!(beside, "{kind:?}: the folder beside it is as it was");
        assert_eq!(went, ["Vol. 1."]);
        assert_eq!(
            left.len(),
            if kind == JobKind::Move { 1 } else { 2 },
            "{kind:?}: {left:?}"
        );
    }
}

/// Runs `job` as one between two drives, where a move can't rename: each file is copied, and then its original goes.
fn copy_and_remove(job: &Job) {
    TO_ANOTHER_DRIVE.set(true);
    run(job);
    TO_ANOTHER_DRIVE.set(false);
}

/// The names in `dir`, sorted.
fn names_in(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).unwrap().flatten();
    let mut names: Vec<String> = entries.map(|entry| into_text(entry.file_name())).collect();
    names.sort_unstable();
    names
}

/// Replace copies over the name that is taken, after making a read-only file writable.
#[test]
fn replacing_a_read_only_file_copies_over_it_and_makes_it_writable() {
    let dir = std::env::temp_dir().join(format!("glint-queue-replace-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    std::fs::write(from.join("a.txt"), "source").unwrap();
    let target = to.join("a.txt");
    std::fs::write(&target, "kept").unwrap();
    let mut permissions = std::fs::metadata(&target).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&target, permissions).unwrap();
    let job = job_on(JobKind::Copy, &[&from.join("a.txt")], &to);
    *job.always.lock().unwrap() = Some(Answer::Replace);
    run(&job);

    let view = job.view().clone();
    let replaced = std::fs::read_to_string(&target).unwrap_or_default();
    let writable = !std::fs::metadata(&target).unwrap().permissions().readonly();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(view.state, JobState::Done, "{:?}", view.errors);
    assert!(view.errors.is_empty(), "{:?}", view.errors);
    assert_eq!(replaced, "source", "the file was not replaced");
    assert!(writable, "the replaced file is still read-only");
}

/// Once every numbered name is taken, `free_name` hands out nothing rather than a taken name.
#[test]
fn free_name_hands_out_no_taken_name_once_every_number_is_taken() {
    let dir = std::env::temp_dir().join(format!("glint-queue-free-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.txt");
    std::fs::write(&path, "").unwrap();
    let planned: HashSet<String> = (2..10_000).map(|n| key(&dir.join(format!("a ({n}).txt")))).collect();
    let free = free_name(&path, &planned);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(free, None);
}

/// A folder for a test of the queue, empty, with a `from` and a `to` in it.
fn from_and_to(test: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("glint-queue-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    (dir, from, to)
}

/// Gives the items of these names in `folder` a `label` that is kept beside them, as on a stick.
fn label_beside(folder: &Path, names: &[&str], label: &str) {
    let marks = crate::marks::Marks {
        label: Some(label.into()),
        ..Default::default()
    };
    let changes: Vec<_> = names.iter().map(|&name| (name.to_owned(), marks.clone())).collect();
    crate::marks::beside::change(folder, &changes, 1).unwrap();
}

/// Makes files of these names in `folder`, each with a `label` beside it.
fn labeled_files(folder: &Path, names: &[&str], label: &str) {
    std::fs::create_dir_all(folder).unwrap();
    for file in names.iter().map(|name| folder.join(name)) {
        std::fs::write(&file, "text").unwrap();
        // A read-only file can't have its marks in itself.
        glint_win::files::set_attributes(&file, glint_model::entries::attr::READONLY).unwrap();
    }
    label_beside(folder, names, label);
}

/// The labels that are kept beside the items of `folder`, each behind the item's name.
fn labels_beside(folder: &Path) -> Vec<String> {
    let lines = crate::marks::beside::read(folder).map(|beside| beside.lines);
    let labels = lines.unwrap_or_default().into_iter();
    let mut labels: Vec<String> = labels
        .map(|line| format!("{} {}", line.name, line.marks.label.unwrap()))
        .collect();
    labels.sort_unstable();
    labels
}

/// Bug: the file that has the marks of those beside it, as on a stick, was copied like any other. Where one was there, it was
/// asked about, and "Replace" took the labels of what was there. What stayed behind lost its own.
#[test]
fn the_marks_beside_the_files_go_along_each_with_its_file() {
    // Where "b" and "d" are in the folder there, "b" is skipped.
    let moved = |way: fn(&Job), names: [&str; 2]| {
        let (dir, from, to) = from_and_to("marks-beside");
        let (album, there) = (from.join("album"), to.join("album"));
        labeled_files(&album, &names, "Red");
        labeled_files(&there, &["b", "d"], "Blue");
        let job = job_on(JobKind::Move, &[&album], &to);
        *job.always.lock().unwrap() = Some(Answer::Skip);
        way(&job);
        let found = (labels_beside(&album), labels_beside(&there), album.exists());
        let _ = std::fs::remove_dir_all(&dir);
        let view = told(&job);
        assert_eq!(
            (view.files + view.renamed, view.errors.len()),
            (2, 0),
            "{:?}",
            view.errors
        );
        found
    };
    for way in [run as fn(&Job), copy_and_remove] {
        let [a, b, c, d] = ["a Red", "b Blue", "c Red", "d Blue"].map(String::from);
        let arrived = vec![a.clone(), b.clone(), d.clone()];
        assert_eq!(moved(way, ["a", "b"]), (vec!["b Red".into()], arrived, true));
        assert_eq!(moved(way, ["a", "c"]), (Vec::new(), vec![a, b, c, d], false));
    }
}

/// Bug: where marks are kept beside the files, one without any that replaced another had the label, the tags and the comment of
/// that one.
#[test]
fn a_file_that_replaces_another_doesnt_have_the_marks_of_that_one() {
    let (dir, from, to) = from_and_to("marks-replaced");
    std::fs::write(from.join("a"), "new").unwrap();
    labeled_files(&to, &["a", "b"], "Blue");
    let job = job_on(JobKind::Copy, &[&from.join("a")], &to);
    *job.always.lock().unwrap() = Some(Answer::Replace);
    run(&job);
    let found = (std::fs::read_to_string(to.join("a")).unwrap(), labels_beside(&to));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(found, ("new".into(), vec!["b Blue".into()]));
}

/// Bug: a change of marks in a folder drops the lines of what has gone from it. Those of files that a move had just taken away
/// were still to go along.
#[test]
fn a_label_that_is_set_while_files_leave_a_folder_doesnt_cost_theirs() {
    let (dir, from, to) = from_and_to("marks-meanwhile");
    labeled_files(&from, &["a", "b"], "Red");
    let there = from.clone();
    ONCE_COPIED.set(Some(Box::new(move || {
        std::fs::remove_file(there.join("a")).unwrap();
        label_beside(&there, &["b"], "Blue");
        assert_eq!(labels_beside(&there), ["a Red", "b Blue"]);
    })));
    copy_and_remove(&job_on(JobKind::Move, &[&from.join("a"), &from.join("b")], &to));
    let arrived = labels_beside(&to);
    // Once the job has ended, they are dropped as ever.
    labeled_files(&from, &["c"], "Green");
    let left = labels_beside(&from);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        (arrived, left),
        (vec!["a Red".into(), "b Blue".into()], vec!["c Green".into()])
    );
}

/// Bug: with marks that are kept beside the items, as on a stick, a folder that went into one of its name gave that one its own
/// label, tags and comment, and left them behind for the next folder of its name.
#[test]
fn items_that_meet_ones_of_their_names_take_their_own_marks_along_and_no_more() {
    for way in [run as fn(&Job), copy_and_remove] {
        let (dir, from, to) = from_and_to("marks-of-their-own");
        for (folder, label) in [(&from, "Red"), (&to, "Blue")] {
            std::fs::create_dir(folder.join("album")).unwrap();
            labeled_files(folder, &["a", "b"], label);
            label_beside(folder, &["album"], label);
        }
        let [a, album, b] = ["a", "album", "b"].map(|name| from.join(name));
        let job = job_on(JobKind::Move, &[&a, &album, &b], &to);
        *job.always.lock().unwrap() = Some(Answer::Both);
        way(&job);
        let album = crate::marks::read(&into_text(to.join("album"))).label;
        let found = (labels_beside(&from), labels_beside(&to), names_in(&from));
        let _ = std::fs::remove_dir_all(&dir);
        let there = ["a (2) Red", "a Blue", "album Blue", "b (2) Red", "b Blue"].map(String::from);
        assert_eq!(found, (Vec::new(), there.to_vec(), Vec::new()));
        assert_eq!((album.as_deref(), told(&job).errors.len()), (Some("Blue"), 0));
    }
}

/// Bug: a folder that had gone but for the marks of what had been in it stayed without a word when those of another item of
/// the job couldn't be read.
#[test]
fn marks_that_stay_keep_only_the_folder_they_are_in() {
    let (dir, from, to) = from_and_to("marks-that-stay");
    let (closed, trip) = (from.join("closed"), from.join("trip"));
    labeled_files(&closed, &["a"], "Red");
    labeled_files(&trip.join("day"), &["b"], "Red");
    label_beside(&trip, &["day"], "Red");
    let marks = closed.join(".glint-marks");
    icacls(&marks, &["/deny", "*S-1-1-0:(RD)"]);
    let job = job_on(JobKind::Move, &[&closed, &trip], &to);
    copy_and_remove(&job);
    icacls(&marks, &["/remove:d", "*S-1-1-0"]);
    let day = crate::marks::read(&into_text(to.join("trip").join("day"))).label;
    let found = (labels_beside(&closed), trip.exists(), day.as_deref() == Some("Red"));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(found, (vec!["a Red".into()], false, true));
    let view = told(&job);
    let failed: Vec<_> = view
        .errors
        .iter()
        .map(|failure| (failure.kind, failure.path.as_str()))
        .collect();
    let (file, folder) = (into_text(closed.join("a")), into_text(&closed));
    assert_eq!(
        failed,
        [(FailureKind::NotDone, &*folder), (FailureKind::MarksLeft, &*file)]
    );
}

/// A move within a drive copies no file, so the items it renamed are a count of their own. With one of them a job is
/// done, though another item had gone: it was said to have failed, as no file had been copied.
#[test]
fn a_move_within_its_drive_counts_the_items_it_renames() {
    let (dir, from, to) = from_and_to("renamed");
    let (note, album, gone) = (from.join("note.txt"), from.join("album"), from.join("gone.txt"));
    std::fs::write(&note, "kept").unwrap();
    std::fs::create_dir(&album).unwrap();
    std::fs::write(album.join("song"), "kept").unwrap();
    let job = job_on(JobKind::Move, &[&note, &album, &gone], &to);
    run(&job);
    let _ = std::fs::remove_dir_all(&dir);
    let view = told(&job);
    assert_eq!((view.renamed, view.files, view.files_done), (2, 0, 0));
    assert_eq!((view.state, view.left_out), (JobState::Done, 1));
    assert!(
        matches!(&view.errors[..], [failure] if failure.path == into_text(&gone)),
        "{:?}",
        view.errors
    );
}

/// Bug: with a folder in it on screen, a folder was copied and then deleted instead of renamed.
#[test]
fn a_folder_with_one_in_it_on_screen_is_moved_by_its_name() {
    use crate::watch::testing::{alone, watch_only, window};
    let _alone = alone();
    let (dir, from, to) = from_and_to("on-screen");
    let shown = from.join("album").join("sides").join("b");
    std::fs::create_dir_all(&shown).unwrap();
    std::fs::write(shown.join("song"), "kept").unwrap();
    let (window, _told) = window();
    assert!(watch_only(&window, &shown, false));
    let job = job_on(JobKind::Move, &[&from.join("album")], &to);
    run(&job);
    let moved = to.join("album").join("sides").join("b").join("song").exists();
    let _ = std::fs::remove_dir_all(&dir);
    let view = told(&job);
    assert_eq!((view.renamed, view.files, view.state), (1, 0, JobState::Done));
    assert!(moved);
}

/// A file that can be read and not deleted is there twice after a move: it isn't one of those that were moved.
#[test]
fn a_move_leaves_out_what_is_still_where_it_was() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let (dir, from, to) = from_and_to("stays");
    let [held, free] = ["held.txt", "free.txt"].map(|name| from.join(name));
    std::fs::write(&held, "kept").unwrap();
    std::fs::write(&free, "kept").unwrap();
    // FILE_SHARE_READ.
    let mut options = std::fs::OpenOptions::new();
    let open = options.read(true).share_mode(1).open(&held).unwrap();
    let job = job_on(JobKind::Move, &[&held, &free], &to);
    run(&job);
    drop(open);
    let _ = std::fs::remove_dir_all(&dir);
    let view = told(&job);
    assert_eq!((view.state, view.renamed, view.copied()), (JobState::Done, 1, 1));
    assert_eq!(
        (view.left_out, view.stayed, view.failures(FailureKind::NotDone)),
        (0, 1, 1)
    );
    assert_eq!(view.outcome(), (JobKind::Move, 1));
    // With both of them, Undo asked whether the copy should replace its own original.
    let made: Vec<&str> = view.made.iter().map(|made| made.to.as_str()).collect();
    assert_eq!(made, [into_text(to.join("free.txt"))]);
}

/// Bug: a move deleted each original of a copy, also one that was written to after it had been copied, or whose copy somebody
/// had taken away again.
#[test]
fn a_move_keeps_an_original_that_is_newer_than_its_copy_or_has_none() {
    // With so many copies their folders are listed.
    for others in [0, 200] {
        let (dir, from, to) = from_and_to("newer");
        let (album, note) = (from.join("album"), from.join("note.txt"));
        std::fs::create_dir_all(album.join("more")).unwrap();
        let names = ["changed", "cut", "lost", "whole"].map(|name| album.join(name));
        let others = (0..others).map(|n| album.join("more").join(n.to_string()));
        for file in names.into_iter().chain(others).chain([note.clone()]) {
            std::fs::write(file, "as it was").unwrap();
        }
        let (changed, there) = (album.join("changed"), to.clone());
        ONCE_COPIED.set(Some(Box::new(move || {
            std::fs::write(changed, "and written to").unwrap();
            std::fs::write(there.join("album\\cut"), "as").unwrap();
            std::fs::remove_file(there.join("album\\lost")).unwrap();
            std::fs::remove_file(there.join("note.txt")).unwrap();
        })));
        let job = job_on(JobKind::Move, &[&album, &note], &to);
        copy_and_remove(&job);
        let (left, changed) = (names_in(&album), std::fs::read_to_string(album.join("changed")));
        let is_noted = note.is_file();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(left, ["changed", "cut", "lost"]);
        assert_eq!((changed.unwrap().as_str(), is_noted), ("and written to", true));
        let view = told(&job);
        let failed: Vec<(&str, &str)> = (view.errors.iter())
            .map(|failure| (base_name(&failure.path), failure.error.as_str()))
            .collect();
        let no_copy = "Its copy isn't there any more or was changed, so it stays";
        assert_eq!(
            failed,
            [
                ("changed", "It was changed after it was copied, so it stays"),
                ("cut", no_copy),
                ("lost", no_copy),
                ("note.txt", no_copy),
            ]
        );
        assert_eq!(
            (view.outcome(), view.left_out),
            ((JobKind::Move, 1), 1),
            "most of the album went"
        );
    }
}

/// Bug: the one folder that two folders of one name were copied into was listed for each of them, so Undo took it back and
/// then said that it wasn't there.
#[test]
fn a_folder_that_two_items_were_copied_into_is_listed_once() {
    let (dir, from, to) = from_and_to("two-into-one");
    for name in ["a\\photos\\1.jpg", "b\\Photos\\2.jpg"] {
        let file = from.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, name).unwrap();
    }
    let job = job_on(JobKind::Copy, &[&from.join("a\\photos"), &from.join("b\\Photos")], &to);
    run(&job);
    let names = names_in(&to.join("photos"));
    let _ = std::fs::remove_dir_all(&dir);
    let view = told(&job);
    let made: Vec<&str> = view.made.iter().map(|made| made.to.as_str()).collect();
    assert_eq!(
        (names, made),
        (
            vec!["1.jpg".into(), "2.jpg".into()],
            vec![into_text(to.join("photos")).as_str()]
        )
    );
    assert_eq!(view.outcome(), (JobKind::Copy, 2));
}

/// Bug: with an empty folder among its items and one of that name there, a job that was refused for want of room had
/// "Copied 1 of 2 items".
#[test]
fn a_job_that_was_refused_has_made_nothing_of_an_empty_folder() {
    let (dir, from, to) = from_and_to("refused");
    for folder in [from.join("inbox"), to.join("inbox")] {
        std::fs::create_dir(folder).unwrap();
    }
    let said = [false, true].map(|begun| {
        let job = job_on(JobKind::Copy, &[&from.join("inbox")], &to);
        let (steps, folders) = plan(&job, &job.sources, &to, &mut Vec::new());
        let mut work = Work::new(&job, job.sources.clone(), steps, folders);
        work.begun = begun;
        work.count_items();
        job.view().left_out
    });
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(said, [1, 0]);
}

/// Bug: an album whose files could all be copied and none deleted was said to be moved, as only the files were among the
/// failures. What stays where it was has been copied.
#[test]
fn a_move_that_took_nothing_away_has_copied() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let (dir, from, to) = from_and_to("all-stay");
    let (album, note) = (from.join("album"), from.join("note.txt"));
    std::fs::create_dir_all(&album).unwrap();
    std::fs::create_dir(to.join("album")).unwrap();
    for file in [&album.join("song"), &note, &to.join("note.txt")] {
        std::fs::write(file, "kept").unwrap();
    }
    // FILE_SHARE_READ.
    let mut options = std::fs::OpenOptions::new();
    let open = options.read(true).share_mode(1).open(album.join("song")).unwrap();
    let job = job_on(JobKind::Move, &[&album, &note], &to);
    *job.always.lock().unwrap() = Some(Answer::Skip);
    run(&job);
    drop(open);
    let _ = std::fs::remove_dir_all(&dir);
    let view = told(&job);
    assert_eq!((view.state, view.left_out, view.stayed), (JobState::Done, 1, 1));
    assert_eq!(view.outcome(), (JobKind::Copy, 1), "the note was skipped");
    let made: Vec<&str> = view.made.iter().map(|made| made.to.as_str()).collect();
    assert_eq!(made, [into_text(to.join("album\\song"))], "Undo takes back the copy");
}

/// Whoever follows a move goes where the item went, and stays with what couldn't go.
#[test]
fn a_move_names_a_folder_as_gone_only_when_nothing_stayed_in_it() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let (dir, from, to) = from_and_to("went");
    for name in ["album\\a", "album\\open", "notes\\n"] {
        let file = from.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "kept").unwrap();
    }
    // Both names are taken there, so their files are copied one by one.
    std::fs::create_dir(to.join("album")).unwrap();
    std::fs::create_dir(to.join("notes")).unwrap();
    // FILE_SHARE_READ: it can be copied, and not deleted.
    let mut options = std::fs::OpenOptions::new();
    let open = options.read(true).share_mode(1).open(from.join("album\\open")).unwrap();
    let job = job_on(JobKind::Move, &[&from.join("album"), &from.join("notes")], &to);
    run(&job);
    drop(open);
    let _ = std::fs::remove_dir_all(&dir);
    let view = told(&job);
    let pair = |name: &str| Made {
        from: into_text(from.join(name)),
        to: into_text(to.join(name)),
    };
    assert_eq!(view.went, [pair("album\\a"), pair("notes")]);
    // Both folders were there, so Undo leaves them.
    assert_eq!(view.made, [pair("album\\a"), pair("notes\\n")]);
    assert_eq!(view.failures(FailureKind::NotDone), 1);
    assert_eq!(view.outcome(), (JobKind::Move, 2), "most of the album went");
}

/// What a move lists for Undo gives back what was there before, when each is put where it came from. A copy whose original
/// never left isn't on the list: Undo asked whether it should replace that.
#[test]
fn a_move_lists_for_undo_what_left_and_a_folder_whole_when_nothing_stayed_in_it() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let (dir, from, to) = from_and_to("left");
    for name in [
        "album\\2025\\a",
        "album\\2025\\sides\\b",
        "album\\c",
        "album\\open",
        "notes\\n",
    ] {
        let file = from.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "kept").unwrap();
    }
    // FILE_SHARE_READ: it can be copied, and not deleted.
    let mut options = std::fs::OpenOptions::new();
    let open = options.read(true).share_mode(1).open(from.join("album\\open")).unwrap();
    let job = job_on(JobKind::Move, &[&from.join("album"), &from.join("notes")], &to);
    copy_and_remove(&job);
    drop(open);
    let view = told(&job);
    for made in &view.made {
        std::fs::rename(&made.to, &made.from).unwrap();
    }
    let (back, there) = (walk_count(&from), names_in(&to.join("album")));
    let _ = std::fs::remove_dir_all(&dir);
    let left = ["album\\2025", "notes", "album\\c"].map(|name| Made {
        from: into_text(from.join(name)),
        to: into_text(to.join(name)),
    });
    assert_eq!(view.made, left);
    assert_eq!((back, there), (5, vec!["open".to_owned()]));
}

/// Two folders of one name have one folder there. Bug: Undo of their move took that for each of them, so the first got what
/// was in both, and what was the only copy of a file could go into the Recycle Bin.
#[test]
fn what_left_two_folders_of_one_name_is_listed_file_by_file() {
    let cases = [
        (Answer::Skip, &["a\\photos\\1.jpg", "a\\photos\\2.jpg"][..]),
        (
            Answer::Both,
            &["a\\photos\\1.jpg", "a\\photos\\2.jpg", "b\\photos\\1.jpg"][..],
        ),
    ];
    for (answer, left) in cases {
        let (dir, from, to) = from_and_to("one-name");
        for name in ["a\\photos\\1.jpg", "a\\photos\\2.jpg", "b\\photos\\1.jpg"] {
            let file = from.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, name).unwrap();
        }
        let job = job_on(JobKind::Move, &[&from.join("a\\photos"), &from.join("b\\photos")], &to);
        *job.always.lock().unwrap() = Some(answer);
        copy_and_remove(&job);
        let _ = std::fs::remove_dir_all(&dir);
        let mut listed: Vec<String> = told(&job).made.into_iter().map(|made| made.from).collect();
        listed.sort_unstable();
        assert_eq!(
            listed,
            left.iter().map(|name| into_text(from.join(name))).collect::<Vec<_>>()
        );
    }
}

/// Bug: a folder that went into one of its name on its drive was copied file by file, which took its time and its room, and so
/// were two folders of one name.
#[test]
fn a_move_into_a_folder_of_its_name_on_its_drive_only_renames() {
    let id = |path: PathBuf| {
        glint_win::files::identity(&std::fs::File::open(path).unwrap())
            .unwrap()
            .file_index
    };
    let (dir, from, to) = from_and_to("into-its-name");
    let names = [
        "a\\album\\song",
        "a\\album\\sides\\b",
        "c\\album\\sides\\d",
        "c\\album\\cover",
    ];
    for file in names
        .map(|name| from.join(name))
        .into_iter()
        .chain([to.join("album\\cover")])
    {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "text").unwrap();
    }
    let were = names.map(|name| id(from.join(name)));
    let albums = [from.join("a\\album"), from.join("c\\album")];
    let job = job_on(JobKind::Move, &[&albums[0], &albums[1]], &to);
    *job.always.lock().unwrap() = Some(Answer::Replace);
    {
        let (steps, folders) = plan(&job, &job.sources, &to, &mut Vec::new());
        let mut work = Work::new(&job, job.sources.clone(), steps, folders);
        let settled = work.ask_names().unwrap();
        assert_eq!(settled.room(), 0);
        // What Windows doesn't rename is copied after all, and only the cover goes over another.
        TO_ANOTHER_DRIVE.set(true);
        assert_eq!(work.rename_files(settled).room(), 12);
        TO_ANOTHER_DRIVE.set(false);
    }
    run(&job);
    let are = ["song", "sides\\b", "sides\\d", "cover"].map(|name| id(to.join("album").join(name)));
    let left = (names_in(&from.join("a")), names_in(&from.join("c")));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        are.map(|id| were.contains(&id)),
        [true, true, true, false],
        "only the cover was copied over another"
    );
    assert_eq!(left, (Vec::new(), Vec::new()));
    let view = told(&job);
    assert_eq!((view.errors.len(), view.outcome()), (0, (JobKind::Move, 2)));
    assert_eq!((view.renamed, view.files, view.files_done, view.bytes), (3, 1, 1, 4));
    // The folder there was there before, so Undo leaves it. "sides" was made there, and is of both.
    assert_eq!(view.made.len(), 4, "{:?}", view.made);
}

/// What a move has renamed when it is stopped has gone, and Undo can bring it back. What it has copied is all still there.
#[test]
fn a_stopped_move_tells_which_files_it_has_renamed() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let (dir, from, to) = from_and_to("stopped-renames");
    let (album, held) = (from.join("album"), from.join("glint-test-cancel-on-purpose.bin"));
    for file in [
        &album.join("song"),
        &album.join("sides\\b"),
        &held,
        &to.join("album\\old"),
    ] {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "text").unwrap();
    }
    // FILE_SHARE_READ: it can be copied, and not renamed.
    let open = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&held)
        .unwrap();
    let job = job_on(JobKind::Move, &[&held, &album], &to);
    run(&job);
    drop(open);
    let left = names_in(&from);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(left, ["glint-test-cancel-on-purpose.bin"]);
    let view = told(&job);
    assert_eq!(
        (view.state, view.left_out, view.outcome()),
        (JobState::Cancelled, 1, (JobKind::Move, 1))
    );
    let pair = |name: &str| Made {
        from: into_text(from.join(name)),
        to: into_text(to.join(name)),
    };
    assert_eq!(view.made, [pair("album\\sides"), pair("album\\song")]);
    assert_eq!(view.went, [pair("album")]);
}

/// Bug: Undo of a move of a folder and of one in it carried off what had been in the folder of that name before. And an empty
/// folder that went into one that was there stayed there without a word.
#[test]
fn a_move_lists_for_undo_only_folders_that_it_made() {
    let (dir, from, to) = from_and_to("was-there");
    for file in [from.join("all\\sub\\new"), to.join("all\\sub\\old")] {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "kept").unwrap();
    }
    std::fs::create_dir(from.join("all\\empty")).unwrap();
    let job = job_on(JobKind::Move, &[&from.join("all"), &from.join("all\\sub")], &to);
    copy_and_remove(&job);
    let _ = std::fs::remove_dir_all(&dir);
    let pair = |name: &str, there: &str| Made {
        from: into_text(from.join(name)),
        to: into_text(to.join(there)),
    };
    assert_eq!(
        told(&job).made,
        [pair("all\\empty", "all\\empty"), pair("all\\sub", "sub")]
    );
}

/// Bug: of a folder whose files all stayed the empty folders went, and Undo recycled the only copy of them with the others.
#[test]
fn a_folder_whose_files_all_stay_keeps_its_empty_folders() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let (dir, from, to) = from_and_to("keeps-empty");
    let (item, open) = (from.join("item"), from.join("item\\open"));
    std::fs::create_dir_all(item.join("empty")).unwrap();
    std::fs::write(&open, "kept").unwrap();
    // FILE_SHARE_READ: it can be copied, and not deleted.
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&open)
        .unwrap();
    let job = job_on(JobKind::Move, &[&item], &to);
    copy_and_remove(&job);
    drop(held);
    let names = (names_in(&item), names_in(&to.join("item")));
    let _ = std::fs::remove_dir_all(&dir);
    let view = told(&job);
    assert_eq!(
        names,
        (vec!["empty".into(), "open".into()], vec!["empty".into(), "open".into()])
    );
    assert_eq!((view.outcome(), view.made.len()), ((JobKind::Copy, 1), 1));
}

/// Bug: with nothing left in it, a moved folder that a program had open stayed where it was without a word.
#[test]
fn a_folder_that_a_program_holds_is_said_to_have_stayed() {
    use std::os::windows::fs::OpenOptionsExt as _;
    // FILE_FLAG_BACKUP_SEMANTICS, which a folder needs to be opened, and FILE_SHARE_READ: it can't be removed.
    let hold = |folder: &Path| {
        let mut options = std::fs::OpenOptions::new();
        let options = options.read(true).share_mode(1).custom_flags(0x0200_0000);
        options.open(folder).unwrap()
    };
    let (dir, from, to) = from_and_to("held-folder");
    let [album, inbox, marked] = ["album", "inbox", "marked"].map(|name| from.join(name));
    for folder in [&album.join("sides"), &inbox, &marked] {
        std::fs::create_dir_all(folder).unwrap();
    }
    std::fs::write(album.join("sides\\b"), "text").unwrap();
    // Marks that Glint can't read don't go along.
    std::fs::write(marked.join(".glint-marks"), "another program's\n").unwrap();
    let open = [hold(&album.join("sides")), hold(&inbox)];
    let job = job_on(JobKind::Move, &[&album, &inbox, &marked], &to);
    copy_and_remove(&job);
    drop(open);
    let _ = std::fs::remove_dir_all(&dir);
    let view = told(&job);
    let failed: Vec<&str> = view.errors.iter().map(|failure| failure.path.as_str()).collect();
    assert_eq!(failed, [album.join("sides"), inbox, marked].map(into_text));
    assert!(
        view.errors[0]
            .error
            .starts_with("Copied, but the original couldn't go: "),
        "{:?}",
        view.errors
    );
    // The empty ones are there twice now. Of the album all that was in it went.
    assert_eq!((view.left_out, view.stayed, view.outcome()), (0, 2, (JobKind::Move, 1)));
}

/// Bug: a folder without files that stayed for the link in it lost its empty folders, and was called copied: Undo recycled
/// the only copy of them. And one that couldn't be made there went all the same.
#[test]
fn an_empty_folder_goes_only_with_its_copy_and_is_listed() {
    let (dir, from, to) = from_and_to("empty-folders");
    let item = from.join("item");
    for name in ["item\\drafts", "item\\taken", "outside"] {
        std::fs::create_dir_all(from.join(name)).unwrap();
    }
    glint_win::files::make_junction(&item.join("link"), &from.join("outside")).unwrap();
    std::fs::create_dir(to.join("item")).unwrap();
    std::fs::write(to.join("item\\taken"), "a file").unwrap();
    let job = job_on(JobKind::Move, &[&item], &to);
    run(&job);
    let stayed = names_in(&item);
    let _ = std::fs::remove_dir_all(&dir);
    let view = told(&job);
    let drafts = Made {
        from: into_text(item.join("drafts")),
        to: into_text(to.join("item\\drafts")),
    };
    assert_eq!(stayed, ["link", "taken"]);
    assert_eq!(
        (view.outcome(), &view.made),
        ((JobKind::Move, 1), &vec![drafts.clone()])
    );
    assert_eq!(view.went, [drafts]);
}

/// Bug: Undo of a move of two folders of one name took the first one back with what had come into it from the second.
#[test]
fn what_a_move_lists_is_taken_back_from_its_end() {
    let (dir, from, to) = from_and_to("from-its-end");
    let files = ["a\\photos\\1", "b\\photos\\2", "b\\photos\\more\\3"].map(|name| from.join(name));
    for file in &files {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "kept").unwrap();
    }
    let job = job_on(JobKind::Move, &[&from.join("a\\photos"), &from.join("b\\photos")], &to);
    run(&job);
    let view = told(&job);
    let left = names_in(&from.join("b"));
    for made in view.made.iter().rev() {
        std::fs::create_dir_all(Path::new(&made.from).parent().unwrap()).unwrap();
        std::fs::rename(&made.to, &made.from).unwrap();
    }
    let back = files.map(|file| file.is_file());
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((left, back), (Vec::new(), [true; 3]), "{:?}", view.made);
}

#[test]
fn an_item_moved_within_its_drive_has_the_rights_of_its_new_folder() {
    use glint_win::security::inheritance::FolderRights;
    let (dir, from, to) = from_and_to("rights");
    // Guests may read what is in the one, and Users what is in the other.
    icacls(&from, &["/grant", "*S-1-5-32-546:(OI)(CI)R"]);
    icacls(&to, &["/grant", "*S-1-5-32-545:(OI)(CI)R"]);
    let item = from.join("item");
    std::fs::create_dir(&item).unwrap();
    std::fs::write(item.join("file"), "kept").unwrap();
    let job = job_on(JobKind::Move, &[&item], &to);
    run(&job);
    let moved = to.join("item");
    let same =
        |folder: &Path, path: &Path, is_dir| FolderRights::of(folder).unwrap().leave_as_is(path, is_dir).unwrap();
    assert_eq!(job.view().errors, []);
    assert!(!item.exists() && same(&to, &moved, true) && same(&moved, &moved.join("file"), false));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_copied_folder_is_hidden_and_read_only_as_its_original_is() {
    use glint_model::entries::attr::{HIDDEN, READONLY};
    use glint_win::files::{attributes, set_attributes};
    let (dir, from, to) = from_and_to("look");
    let album = from.join("album");
    std::fs::create_dir(&album).unwrap();
    std::fs::write(album.join("song"), "kept").unwrap();
    set_attributes(&album, HIDDEN | READONLY).unwrap();
    run(&job_on(JobKind::Copy, &[&album], &to));
    let copy = to.join("album");
    assert_eq!(std::fs::read(copy.join("song")).unwrap(), b"kept");
    assert_eq!(attributes(&copy).unwrap() & (HIDDEN | READONLY), HIDDEN | READONLY);
    // A move takes the read-only folder away once it is empty, here by a copy, as the name is taken.
    set_attributes(&copy, 0).unwrap();
    std::fs::remove_file(copy.join("song")).unwrap();
    run(&job_on(JobKind::Move, &[&album], &to));
    assert!(!album.exists() && copy.join("song").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn replacing_a_hidden_file_copies_over_it() {
    use glint_model::entries::attr::{HIDDEN, SYSTEM};
    let (dir, from, to) = from_and_to("hidden");
    let (source, taken) = (from.join("a"), to.join("a"));
    std::fs::write(&source, "new").unwrap();
    std::fs::write(&taken, "old").unwrap();
    glint_win::files::set_attributes(&taken, HIDDEN | SYSTEM).unwrap();
    let job = job_on(JobKind::Copy, &[&source], &to);
    *job.always.lock().unwrap() = Some(Answer::Replace);
    run(&job);
    assert_eq!(job.view().errors, []);
    assert_eq!(std::fs::read(&taken).unwrap(), b"new");
    let _ = std::fs::remove_dir_all(&dir);
}
