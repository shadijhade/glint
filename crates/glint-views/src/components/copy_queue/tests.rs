//! Tests of the copy queue: the words of a job (plain functions), and the panel in a headless window with a
//! fake queue service, so nothing touches this PC's real queue.

use super::job::{left, state_text, took};
use super::*;
use crate::platform::window_state::ProgressState;
use crate::testing::allocations::allocations_of;
use crate::testing::{self, has, role_of};
use glint_core::queue::{Failure, FailureKind};
use glint_model::format::plural;
use gpui_kit::test::{TestQueryExt, TestWindowExt};
use gpui_kit::{Modifiers, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Mutex, PoisonError};

fn job(id: u64, state: JobState) -> JobView {
    JobView {
        id,
        kind: JobKind::Copy,
        sources: ["C:\\Photos\\trip.jpg".to_owned(), "C:\\Photos\\more".to_owned()].into(),
        dest: "D:\\Backup".into(),
        state,
        files: 10,
        files_done: 4,
        bytes: 1000,
        bytes_done: 400,
        speed: 100.0,
        current: Some("C:\\Photos\\more\\a.jpg".into()),
        started: Some(1_000),
        ..Default::default()
    }
}

#[test]
fn time_left_and_time_taken_round() {
    let _guard = testing::lock();
    let mut j = job(1, JobState::Copying);
    // 600 bytes at 100 B/s: 6 s. Under a second still says 1 s.
    assert_eq!(left(&j), "6 s left");
    j.bytes_done = 999;
    assert_eq!(left(&j), "1 s left");
    // Nothing says 60 of a unit: 59.5 s is a minute, and 3590 s and 7170 s are whole hours.
    j.bytes = 100_000;
    j.bytes_done = 100_000 - 5_950;
    assert_eq!(left(&j), "1 min left");
    j.bytes_done = 0;
    assert_eq!(left(&j), "17 min left");
    j.bytes = 100 * (3600 + 90 * 60);
    assert_eq!(left(&j), "2 h 30 min left");
    j.bytes = 100 * 3590;
    assert_eq!(left(&j), "1 h 0 min left");
    j.bytes = 100 * 7170;
    assert_eq!(left(&j), "2 h 0 min left");
    // No speed, or nothing left: nothing to say.
    j.speed = 0.0;
    assert_eq!(left(&j), "");
    let done = JobView {
        bytes_done: 1000,
        ..job(1, JobState::Copying)
    };
    assert_eq!(left(&done), "");

    let mut j = job(1, JobState::Done);
    j.finished = Some(1_000 + 400);
    assert_eq!(took(&j), "1 s");
    j.finished = Some(1_000 + 12_000);
    assert_eq!(took(&j), "12 s");
    j.finished = Some(1_000 + 3 * 60_000);
    assert_eq!(took(&j), "3 min");
    j.finished = Some(1_000 + 59_600);
    assert_eq!(took(&j), "1 min");
    j.finished = Some(1_000 + 187 * 60_000);
    assert_eq!(took(&j), "3 h 7 min");
    j.started = None;
    assert_eq!(took(&j), "");
}

#[test]
fn the_question_of_a_taken_name_is_one_sentence_with_the_name_in_bold() {
    let _guard = testing::lock();
    let (said, bold) = question_words("notes.txt");
    assert_eq!(said, "“notes.txt” is there already.");
    assert_eq!(said.get(bold), Some("notes.txt"));
    // The name goes where a language puts it, in its own quotes.
    let (said, bold) = glint_model::i18n::speaking(glint_model::i18n::Language::De, || question_words("a.txt"));
    assert_eq!(said, "„a.txt“ ist bereits vorhanden.");
    assert_eq!(said.get(bold), Some("a.txt"));
}

/// A title about one item quotes its name as it quotes where it goes, in the language's own quotes. The name went in
/// English quotes into the sentence worded for a count, which German and Arabic quote their own way.
#[test]
fn a_title_quotes_its_one_item_as_it_quotes_where_it_goes() {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    // The characters on either side of `part` in `title`.
    let around = |title: &str, part: &str| {
        let (before, after) = title
            .split_once(part)
            .unwrap_or_else(|| panic!("{part} isn't in {title}"));
        (before.chars().next_back(), after.chars().next())
    };
    for state in [JobState::Copying, JobState::Done, JobState::Cancelled, JobState::Failed] {
        for kind in [JobKind::Copy, JobKind::Move] {
            let mut j = job(1, state);
            (j.kind, j.sources) = (kind, ["C:\\Photos\\trip.jpg".to_owned()].into());
            for language in [
                Language::En,
                Language::De,
                Language::Ar,
                Language::ZhHans,
                Language::Ru,
                Language::Es,
                Language::Pl,
                Language::PtBr,
                Language::He,
                Language::Vi,
                Language::Uk,
            ] {
                let title = speaking(language, || job_title(&j));
                assert_eq!(around(&title, "trip.jpg"), around(&title, "Backup"), "{title}");
            }
        }
    }
}

#[test]
fn how_titles_and_status_lines_read() {
    let _guard = testing::lock();
    let mut j = job(1, JobState::Copying);
    assert_eq!(job_title(&j), "Copying 2 items to “Backup”");
    assert_eq!(job_from(&j), "C:\\Photos");
    let added = ["D:\\Inbox\\a.txt".to_owned(), "C:\\Work\\b.txt".to_owned()];
    j.sources = j.sources.iter().cloned().chain(added).collect();
    assert_eq!(job_from(&j), "C:\\Photos, D:\\Inbox and C:\\Work");
    j.sources = ["C:\\Photos\\trip.jpg".to_owned()].into();
    j.kind = JobKind::Move;
    assert_eq!(job_title(&j), "Moving “trip.jpg” to “Backup”");
    j.dest = "E:\\".into();
    assert_eq!(job_title(&j), "Moving “trip.jpg” to “E:”");

    // Ended: what happened, not what was under way.
    let ended = |state, kind| {
        let mut j = job(1, state);
        j.kind = kind;
        job_title(&j)
    };
    assert_eq!(ended(JobState::Done, JobKind::Copy), "Copied 2 items to “Backup”");
    assert_eq!(ended(JobState::Done, JobKind::Move), "Moved 2 items to “Backup”");
    assert_eq!(
        ended(JobState::Cancelled, JobKind::Copy),
        "Stopped copying 2 items to “Backup”"
    );
    assert_eq!(
        ended(JobState::Cancelled, JobKind::Move),
        "Stopped moving 2 items to “Backup”"
    );
    assert_eq!(
        ended(JobState::Failed, JobKind::Copy),
        "Couldn't copy 2 items to “Backup”"
    );
    assert_eq!(
        ended(JobState::Failed, JobKind::Move),
        "Couldn't move 2 items to “Backup”"
    );
    assert_eq!(ended(JobState::Paused, JobKind::Move), "Moving 2 items to “Backup”");

    // Bug: 31 items were said to be copied of which 14 had not gone.
    let mut j = job(1, JobState::Done);
    j.left_out = 1;
    assert_eq!(job_title(&j), "Copied 1 of 2 items to “Backup”");
    j.kind = JobKind::Move;
    assert_eq!(job_title(&j), "Moved 1 of 2 items to “Backup”");
    // The other one was copied, and couldn't leave where it was.
    j.stayed = 1;
    assert_eq!(job_title(&j), "Copied 1 of 2 items to “Backup”");
    (j.left_out, j.stayed) = (0, 2);
    assert_eq!(job_title(&j), "Copied 2 items to “Backup”");

    let j = job(1, JobState::Copying);
    assert_eq!(
        status_line(&j),
        "Copying · 4 of 10 files · 400 B of 1000 B · 100 B/s · 6 s left"
    );
    // The bar is full while a big file is checked, so the line says how far that is.
    assert_eq!(
        status_line(&JobView {
            checking: (376, 1000),
            ..job(1, JobState::Checking)
        }),
        "Checking the copy · 37% · 4 of 10 files · 400 B of 1000 B"
    );
    // Paused or waiting: no speed part.
    assert_eq!(
        status_line(&job(1, JobState::Paused)),
        "Paused · 4 of 10 files · 400 B of 1000 B"
    );
    assert_eq!(
        status_line(&JobView {
            files: 0,
            bytes: 0,
            ..job(1, JobState::Waiting)
        }),
        "Waiting its turn"
    );

    let mut over = job(1, JobState::Done);
    over.files_done = 10;
    over.bytes_done = 1000;
    over.finished = Some(1_000 + 12_000);
    assert_eq!(status_line(&over), "Done: 10 files (1000 B) in 12 s");
    over.verify = true;
    over.verified = 10;
    assert_eq!(status_line(&over), "Done: 10 files (1000 B) in 12 s · each one checked");
    // Two failed and eight checked is also "each one checked"; anything else counts.
    over.errors = vec![failure("x", FailureKind::NotDone); 2];
    over.verified = 8;
    assert!(status_line(&over).ends_with("each one checked"));
    // A file that went without its marks was copied and checked like the rest.
    over.errors.push(failure("z", FailureKind::MarksLeft));
    assert!(status_line(&over).ends_with("each one checked"));
    over.verified = 5;
    assert!(status_line(&over).ends_with("5 checked"));
    // One file done, two errors: signed arithmetic, so 0 verified isn't "all of them".
    over.files_done = 1;
    over.verified = 0;
    assert!(status_line(&over).ends_with("0 checked"));
}

/// Bug: a file that couldn't be copied and one that was skipped were counted as copied. A copy of one file that another app
/// had locked was named "Copied “report.docx” to “Backup”", with "Done: 1 file (12 MB)".
#[test]
fn an_ended_job_counts_only_what_it_copied() {
    let _guard = testing::lock();
    let ended = |copied: u64, skipped: u64, failed: u64| JobView {
        files_done: copied + skipped + failed,
        bytes_done: 100 * (copied + skipped + failed),
        skipped,
        failed,
        uncopied_bytes: 100 * (skipped + failed),
        left_out: usize::try_from(skipped + failed).unwrap(),
        errors: vec![failure("x", FailureKind::NotDone); usize::try_from(failed).unwrap()],
        verify: true,
        verified: copied,
        finished: Some(1_000 + 12_000),
        ..job(1, JobState::Done)
    };
    assert_eq!(
        status_line(&ended(3, 0, 1)),
        "Done: 3 files (300 B) in 12 s · each one checked"
    );
    assert_eq!(
        status_line(&ended(1, 1200, 1)),
        "Done: 1 file (100 B) in 12 s · 1,200 skipped · each one checked"
    );
    let skipped = ended(0, 2, 0);
    assert_eq!(status_line(&skipped), "Done in 12 s · 2 skipped");
    assert_eq!(job_title(&skipped), "Nothing was copied to “Backup”");
    let moved = JobView {
        kind: JobKind::Move,
        ..skipped
    };
    assert_eq!(job_title(&moved), "Nothing was moved to “Backup”");
    let failed = JobView {
        state: JobState::Failed,
        ..ended(0, 0, 2)
    };
    assert_eq!(status_line(&failed), "Failed in 12 s");
    assert_eq!(job_title(&failed), "Couldn't copy 2 items to “Backup”");
    // An empty folder has no files to copy.
    let empty = JobView {
        files: 0,
        ..ended(0, 0, 0)
    };
    assert_eq!(status_line(&empty), "Done: 0 files (0 B) in 12 s");
    // What a move renamed into place is said, and what it skipped.
    let renamed = JobView {
        renamed: 2,
        left_out: 0,
        ..ended(0, 1, 0)
    };
    assert_eq!(status_line(&renamed), "Done: 2 items in 12 s · 1 skipped");
    assert_eq!(job_title(&renamed), "Copied 2 items to “Backup”");
}

/// A move within a drive copies no file, so its line counts the items it renamed and says nothing of a check. It read
/// "Done: 0 files (0 B) in 1 s · each one checked" for every such move that went well (issue 86).
#[test]
fn what_a_move_renamed_is_counted_in_items_and_not_said_to_be_checked() {
    let _guard = testing::lock();
    let mut moved = JobView {
        kind: JobKind::Move,
        verify: true,
        renamed: 2,
        files: 0,
        files_done: 0,
        bytes: 0,
        bytes_done: 0,
        finished: Some(1_400),
        ..job(1, JobState::Done)
    };
    assert_eq!(status_line(&moved), "Done: 2 items in 1 s");
    moved.state = JobState::Cancelled;
    assert_eq!(status_line(&moved), "Cancelled: 2 items in 1 s");
    // Beside them a file had to be copied, as its name was taken: that one was checked.
    moved.state = JobState::Done;
    (moved.files_done, moved.bytes_done, moved.verified) = (1, 400, 1);
    assert_eq!(
        status_line(&moved),
        "Done: 2 items and 1 file (400 B) in 1 s · 1 checked"
    );
    // An empty folder on its way to another drive: no file, and none to check.
    (moved.renamed, moved.files_done, moved.bytes_done, moved.verified) = (0, 0, 0, 0);
    assert_eq!(status_line(&moved), "Done: 0 files (0 B) in 1 s");
}

/// The facts of a status line are set apart by the catalog's own separator, which the pseudo-language brackets after
/// the last of them. They were set apart by a " · " written in code.
#[test]
fn a_status_lines_facts_are_set_apart_by_the_catalogs_separator() {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    let running = speaking(Language::Pseudo, || status_line(&job(1, JobState::Copying)));
    assert!(running.ends_with("] ·]"), "{running}");
    let mut over = job(1, JobState::Done);
    (over.verify, over.verified) = (true, over.files_done);
    let checked = speaking(Language::Pseudo, || status_line(&over));
    assert!(checked.ends_with("] ·]"), "{checked}");
}

fn failure(path: &str, kind: FailureKind) -> Failure {
    Failure {
        path: path.into(),
        kind,
        error: "y".into(),
    }
}

/// An item that went but whose marks stayed behind is counted apart from the items that didn't go.
#[test]
fn the_list_of_failures_counts_what_didnt_go_apart_from_what_left_its_marks() {
    let _guard = testing::lock();
    let with = |kinds: &[FailureKind]| JobView {
        errors: kinds.iter().map(|&kind| failure("a", kind)).collect(),
        ..job(1, JobState::Done)
    };
    let (not_done, marks_left) = (FailureKind::NotDone, FailureKind::MarksLeft);
    assert_eq!(failures_label(&with(&[not_done])), "1 item didn't go");
    assert_eq!(failures_label(&with(&[not_done, not_done])), "2 items didn't go");
    assert_eq!(failures_label(&with(&[marks_left])), "1 item went without marks");
    assert_eq!(
        failures_label(&with(&[marks_left, marks_left, marks_left])),
        "3 items went without marks"
    );
    assert_eq!(
        failures_label(&with(&[marks_left, not_done, marks_left])),
        "1 item didn't go, 2 items went without marks"
    );
}

/// The failures are counted in the forms the interface's language has for a count, such as the one Arabic has for
/// two. They were split by hand into one and the rest.
#[test]
fn the_list_of_failures_counts_in_the_languages_own_forms() {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    let with = |kind: FailureKind| JobView {
        errors: vec![failure("a", kind), failure("b", kind)],
        ..job(1, JobState::Done)
    };
    for kind in [FailureKind::NotDone, FailureKind::MarksLeft] {
        let (said, two) = speaking(Language::Ar, || (failures_label(&with(kind)), plural(2, "item")));
        assert!(said.contains(&two), "{said}");
    }
}

#[test]
fn each_state_has_its_words() {
    let _guard = testing::lock();
    for (state, text) in [
        (JobState::Waiting, "Waiting its turn"),
        (JobState::Planning, "Looking at what's to copy…"),
        (JobState::Copying, "Copying"),
        (JobState::Checking, "Checking the copy"),
        (JobState::Paused, "Paused"),
        (JobState::Asking, "Asks you"),
        (JobState::Done, "Done"),
        (JobState::Cancelled, "Cancelled"),
        (JobState::Failed, "Failed"),
    ] {
        assert_eq!(state_text(state), text);
    }
}

#[test]
fn the_taskbar_follows_the_running_jobs() {
    let paused = job(2, JobState::Paused);
    assert_eq!(taskbar(&[]).0, ProgressState::None);
    assert_eq!(taskbar(&[job(1, JobState::Done)]).0, ProgressState::None);
    assert_eq!(
        taskbar(&[job(1, JobState::Copying), paused.clone()]),
        (ProgressState::Normal, 800, 2000)
    );
    // Finished jobs' bytes don't count; all-paused is yellow.
    assert_eq!(
        taskbar(&[job(1, JobState::Done), paused]),
        (ProgressState::Paused, 400, 1000)
    );
    // Nothing known of the size yet: a marquee.
    let planning = JobView {
        bytes: 0,
        bytes_done: 0,
        ..job(3, JobState::Planning)
    };
    assert_eq!(taskbar(&[planning]).0, ProgressState::Indeterminate);
    // One that asks stands still, whatever else runs.
    let copying = [job(1, JobState::Copying), job(2, JobState::Copying)];
    let asking = [job(1, JobState::Copying), job(2, JobState::Asking)];
    assert_eq!(taskbar(&asking).0, ProgressState::Paused);
    // It is told of once for each question.
    assert!(asks_anew(&copying, &asking) && !asks_anew(&asking, &asking));
    assert!(asks_anew(&[], &asking) && !asks_anew(&[], &copying));
    // Half a percent is the smallest visible step.
    let key = |done| job::taskbar_key(ProgressState::Normal, done, 1000);
    assert_eq!(key(400), key(401));
    assert_ne!(key(400), key(403));
}

/// A queue service that records what it is told.
#[derive(Default)]
struct Fake {
    sent: Arc<Mutex<Vec<Command>>>,
    jobs: Vec<JobView>,
}

impl Service for Fake {
    fn jobs(&self) -> Answer<Vec<JobView>> {
        let jobs = self.jobs.clone();
        Box::pin(async move { jobs })
    }

    fn send(&self, command: Command) -> Answer<Result<(), SendError>> {
        self.sent.lock().unwrap_or_else(PoisonError::into_inner).push(command);
        Box::pin(async { Ok(()) })
    }
}

fn sent(log: &Arc<Mutex<Vec<Command>>>) -> Vec<Command> {
    log.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

fn open(cx: &mut TestAppContext, fake: Fake) -> (VisualTestContext, Entity<CopyQueue>, Arc<Mutex<Vec<Command>>>) {
    cx.update(testing::init);
    let log = fake.sent.clone();
    let service: Arc<dyn Service> = Arc::new(fake);
    let (visual, queue) =
        testing::open_window(cx, move |_, cx| cx.new(|cx| CopyQueue::with_service(service, None, cx)));
    (visual, queue, log)
}

fn tell(cx: &mut VisualTestContext, jobs: &[JobView]) {
    cx.update(|_, cx| core_bridge::emit(cx, core_bridge::CoreEvent::CopyQueue(jobs.to_vec())));
}

/// Lets core's event (and work on core's runtime) come back to the foreground until `done`.
fn settle(cx: &mut VisualTestContext, done: impl FnMut(&mut VisualTestContext) -> bool) {
    testing::settle(cx, "the copy queue's state", done);
}

fn click(cx: &mut VisualTestContext, id: impl Into<ElementId>) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    });
}

const TITLE: &str = "Copying 2 items to “Backup”";

#[gpui_kit::test]
fn nothing_is_drawn_without_jobs_and_a_hidden_queue_is_a_pill(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, queue, _) = open(cx, Fake::default());
    visual.run_until_parked();
    assert!(!has(&mut visual, "Copy queue"));

    tell(&mut visual, &[job(1, JobState::Copying)]);
    settle(&mut visual, |cx| has(cx, "Copy queue · 40%"));
    assert_eq!(role_of(&mut visual, "Copy queue · 40%"), Some(Role::Button));
    assert!(!queue.read_with(&visual, |q, _| q.is_open()));

    // A job asking changes the pill's words; when only finished jobs remain there is no pill.
    tell(
        &mut visual,
        &[JobView {
            conflict: Some("D:\\a.txt".into()),
            ..job(1, JobState::Asking)
        }],
    );
    settle(&mut visual, |cx| has(cx, "The copy queue asks you"));
    tell(&mut visual, &[job(1, JobState::Done)]);
    settle(&mut visual, |cx| !has(cx, "The copy queue asks you"));
    assert!(!has(&mut visual, "Copy queue"));
}

#[gpui_kit::test]
fn the_pill_opens_the_panel_and_hide_closes_it_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, queue, log) = open(cx, Fake::default());
    tell(&mut visual, &[job(1, JobState::Copying)]);
    settle(&mut visual, |cx| has(cx, "Copy queue · 40%"));
    click(&mut visual, "copy-queue-pill");
    visual.run_until_parked();
    assert!(queue.read_with(&visual, |q, _| q.is_open()));
    assert!(has(&mut visual, "Copy queue"));
    assert!(has(&mut visual, "Hide the copy queue"));
    click(&mut visual, "copy-queue-hide");
    visual.run_until_parked();
    assert!(!queue.read_with(&visual, |q, _| q.is_open()));
    assert!(has(&mut visual, "Copy queue · 40%"));
    assert_eq!(sent(&log), [], "the list is left as it is while a job runs");
}

/// Lets `time` go by, and draws a frame after it.
fn wait(cx: &mut VisualTestContext, time: Duration) {
    cx.executor().advance_clock(time);
    cx.run_until_parked();
    cx.update(TestWindowExt::render_frame);
}

/// Tells of `jobs`, and draws them.
fn tell_and_draw(cx: &mut VisualTestContext, queue: &Entity<CopyQueue>, jobs: &[JobView]) {
    queue.update(cx, |queue, cx| queue.apply(jobs.to_vec(), cx));
    wait(cx, Duration::ZERO);
}

const A_SECOND: Duration = Duration::from_secs(1);
/// A second short of the time that the panel stays.
const NEARLY: Duration = STAYS_FOR.saturating_sub(A_SECOND);

/// The panel stayed after everything had gone well until someone closed it, and the next job brought all of the ended
/// ones back (issue 86).
#[gpui_kit::test]
fn the_panel_goes_by_itself_once_all_went_well_and_takes_the_ended_jobs_along(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, queue, log) = open(cx, Fake::default());
    visual.update(|_, cx| queue.update(cx, CopyQueue::show));
    let is_open = |visual: &VisualTestContext| queue.read_with(visual, |q, _| q.is_open());
    // While one still runs it stays, though another has ended.
    tell_and_draw(
        &mut visual,
        &queue,
        &[job(1, JobState::Done), job(2, JobState::Copying)],
    );
    wait(&mut visual, STAYS_FOR * 3);
    assert!(is_open(&visual));
    // One that the person cancelled holds nothing up.
    let ended = [job(1, JobState::Done), job(2, JobState::Cancelled)];
    tell_and_draw(&mut visual, &queue, &ended);
    wait(&mut visual, NEARLY);
    assert!(is_open(&visual));
    assert_eq!(sent(&log), []);
    wait(&mut visual, A_SECOND);
    assert!(!is_open(&visual));
    assert_eq!(sent(&log), [Command::Clear]);
}

/// A move within a drive has often ended before its panel opens, and its end is all that is told of the next one: each
/// is there to be read for as long as any other.
#[gpui_kit::test]
fn a_job_that_ends_at_once_is_shown_as_long_as_any_other(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, queue, _) = open(cx, Fake::default());
    let is_open = |visual: &VisualTestContext| queue.read_with(visual, |q, _| q.is_open());
    tell_and_draw(&mut visual, &queue, &[job(1, JobState::Done)]);
    wait(&mut visual, STAYS_FOR * 3);
    visual.update(|_, cx| queue.update(cx, CopyQueue::show));
    wait(&mut visual, NEARLY);
    assert!(is_open(&visual));
    tell_and_draw(&mut visual, &queue, &[job(1, JobState::Done), job(2, JobState::Done)]);
    wait(&mut visual, NEARLY);
    assert!(is_open(&visual));
    // It is asked to open for a job that it isn't told of yet: it doesn't go just before that one comes.
    visual.update(|_, cx| queue.update(cx, CopyQueue::show));
    wait(&mut visual, NEARLY);
    assert!(is_open(&visual));
    wait(&mut visual, A_SECOND);
    assert!(!is_open(&visual));
}

#[gpui_kit::test]
fn the_panel_stays_while_something_didnt_go_until_it_is_closed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, queue, log) = open(cx, Fake::default());
    visual.update(|_, cx| queue.update(cx, CopyQueue::show));
    let with = |kind| JobView {
        errors: vec![failure("C:\\Photos\\a.jpg", kind)],
        ..job(1, JobState::Done)
    };
    // A job whose worker panicked has failed with no item to name.
    for trouble in [
        with(FailureKind::NotDone),
        with(FailureKind::MarksLeft),
        job(1, JobState::Failed),
    ] {
        tell_and_draw(&mut visual, &queue, &[trouble, job(2, JobState::Done)]);
        wait(&mut visual, STAYS_FOR * 3);
        assert!(queue.read_with(&visual, |q, _| q.is_open()));
    }
    assert_eq!(sent(&log), []);
    // Closed by hand, they are seen to: the next job doesn't bring them back.
    click(&mut visual, "copy-queue-hide");
    assert!(!queue.read_with(&visual, |q, _| q.is_open()));
    assert_eq!(sent(&log), [Command::Clear]);
}

#[gpui_kit::test]
fn the_panel_waits_for_the_pointer_and_the_keyboard_to_leave_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, queue, _) = open(cx, Fake::default());
    let is_open = |visual: &VisualTestContext| queue.read_with(visual, |q, _| q.is_open());
    let pointer_leaves = |visual: &mut VisualTestContext| {
        visual.simulate_mouse_move(point(px(5.), px(5.)), None, Modifiers::default());
        wait(visual, Duration::ZERO);
    };
    let show = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| queue.update(cx, CopyQueue::show));
        tell_and_draw(visual, &queue, &[job(1, JobState::Done)]);
    };
    let card = ("copy-queue-job", job_key(1));
    // The pointer rests on it, then goes.
    show(&mut visual);
    visual.update(|window, cx| window.hover(card, cx));
    wait(&mut visual, STAYS_FOR * 3);
    assert!(is_open(&visual));
    pointer_leaves(&mut visual);
    wait(&mut visual, NEARLY);
    assert!(is_open(&visual));
    wait(&mut visual, A_SECOND);
    assert!(!is_open(&visual));

    // Closed with the pointer on it, the panel that comes next doesn't take the pointer to be there still.
    show(&mut visual);
    click(&mut visual, "copy-queue-hide");
    pointer_leaves(&mut visual);
    show(&mut visual);
    wait(&mut visual, STAYS_FOR);
    assert!(!is_open(&visual));

    // A press inside it gives it the keyboard, which holds it only once a key is pressed there.
    show(&mut visual);
    click(&mut visual, card);
    let has_keyboard = |visual: &mut VisualTestContext| {
        let focus = queue.read_with(visual, |q, _| q.focus.clone());
        visual.update(|window, cx| focus.contains_focused(window, cx))
    };
    assert!(has_keyboard(&mut visual));
    pointer_leaves(&mut visual);
    wait(&mut visual, STAYS_FOR);
    assert!(!is_open(&visual));
    show(&mut visual);
    click(&mut visual, card);
    visual.update(|window, cx| window.press("tab", cx));
    assert!(has_keyboard(&mut visual));
    wait(&mut visual, STAYS_FOR * 3);
    assert!(is_open(&visual));
    // The keyboard goes back to the files.
    visual.update(|window, cx| {
        let files = cx.focus_handle();
        window.focus(&files, cx);
    });
    wait(&mut visual, Duration::ZERO);
    wait(&mut visual, STAYS_FOR);
    assert!(!is_open(&visual));
}

#[gpui_kit::test]
fn escape_hides_the_panel_and_gives_the_keyboard_back_to_the_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, queue, _) = open(cx, Fake::default());
    let seen = Rc::new(RefCell::new(Vec::new()));
    let heard = seen.clone();
    let _subscription = visual.update(|_, cx| {
        cx.subscribe(&queue, move |_, event: &CopyQueueEvent, _| {
            if matches!(event, CopyQueueEvent::Hidden) {
                heard.borrow_mut().push(());
            }
        })
    });
    tell(&mut visual, &[job(1, JobState::Copying)]);
    settle(&mut visual, |cx| has(cx, "Copy queue · 40%"));
    click(&mut visual, "copy-queue-pill");
    visual.run_until_parked();
    assert!(queue.read_with(&visual, |q, _| q.is_open()));
    // A press inside the panel gives it the keyboard; Escape then hides it and says so.
    click(&mut visual, ("copy-queue-pause", 1usize));
    visual.update(|window, cx| window.press("escape", cx));
    visual.run_until_parked();
    assert!(!queue.read_with(&visual, |q, _| q.is_open()));
    assert_eq!(seen.borrow().len(), 1, "the window is told to hand the keyboard back");
}

#[gpui_kit::test]
fn the_panels_header_names_its_buttons_and_the_bar_slides_to_each_new_number(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, queue, _) = open(cx, Fake::default());
    tell(&mut visual, &[job(1, JobState::Copying)]);
    settle(&mut visual, |cx| has(cx, "Copy queue · 40%"));
    click(&mut visual, "copy-queue-pill");
    visual.run_until_parked();
    // The header's line says how many run; the close button is named for what it does.
    assert!(has(&mut visual, "Hide the copy queue"));
    assert_eq!(role_of(&mut visual, "Hide the copy queue"), Some(Role::Button));
    // Two numbers from core: the second starts a slide from the first to it.
    let slide = |visual: &mut VisualTestContext| queue.read_with(visual, |q, _| q.slides.get(&1).copied());
    assert_eq!(slide(&mut visual), Some(Slide::at(0.4)));
    let mut more = job(1, JobState::Copying);
    more.bytes_done = 700;
    tell(&mut visual, &[more.clone()]);
    settle(&mut visual, |cx| slide(cx).is_some_and(|s| s.version == 1));
    let to_the_next = Slide {
        from: 0.4,
        to: 0.7,
        version: 1,
    };
    assert_eq!(slide(&mut visual), Some(to_the_next));
    // The same number again changes nothing (no slide to restart).
    tell(&mut visual, &[more]);
    visual.run_until_parked();
    assert_eq!(slide(&mut visual), Some(to_the_next));
}

/// Thousands of files found by a search and copied from there come out of as many folders. A card names them in its
/// tooltip alone: drawn, it costs what one for a single folder does. Every folder was looked up among all the others
/// each time the card was drawn, which is at every step of its bar.
#[gpui_kit::test]
fn a_card_costs_the_same_to_draw_however_many_folders_its_items_are_from(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, queue, _) = open(cx, Fake::default());
    let mut cost = |folders: usize| {
        let mut j = job(1, JobState::Copying);
        j.sources = (0..5_000).map(|i| format!("C:\\f{}\\{i}.txt", i % folders)).collect();
        visual.update(|window, cx| {
            queue.update(cx, |queue, cx| {
                queue.apply(vec![j], cx);
                allocations_of(|| drop(queue.job_list(window, cx))).0
            })
        })
    };
    // The first card drawn fills caches.
    cost(1);
    assert_eq!(cost(5_000), cost(1));
    // Asked for, the tooltip names each folder once, in order.
    queue.update(&mut visual, |queue, cx| {
        queue.apply(vec![job(1, JobState::Copying)], cx);
    });
    let route = |id| queue.read_with(&visual, |queue, _| queue.route_of(id));
    assert_eq!(route(1), "From C:\\Photos to D:\\Backup");
    assert_eq!(route(2), "", "a job that has gone");
}

#[gpui_kit::test]
fn a_running_job_shows_its_progress_and_pause_resume_cancel_reach_core(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, queue, log) = open(cx, Fake::default());
    visual.update(|_, cx| queue.update(cx, CopyQueue::show));
    tell(&mut visual, &[job(1, JobState::Copying)]);
    let status = "Copying · 4 of 10 files · 400 B of 1000 B · 100 B/s · 6 s left";
    settle(&mut visual, |cx| has(cx, &format!("{TITLE}. {status}")));
    assert_eq!(
        role_of(&mut visual, &format!("{TITLE}. {status}")),
        Some(Role::ListItem)
    );
    assert_eq!(
        role_of(&mut visual, &format!("{TITLE}: 40%")),
        Some(Role::ProgressIndicator)
    );
    assert!(has(&mut visual, "Pause") && has(&mut visual, "Cancel"));
    assert!(!has(&mut visual, "Clear finished"));

    click(&mut visual, ("copy-queue-pause", 1usize));
    click(&mut visual, ("copy-queue-cancel", 1usize));
    settle(&mut visual, |_| sent(&log).len() == 2);
    assert_eq!(sent(&log), vec![Command::Pause(1), Command::Cancel(1)]);

    // Paused: Resume takes Pause's place.
    tell(&mut visual, &[job(1, JobState::Paused)]);
    settle(&mut visual, |cx| has(cx, "Resume"));
    assert!(!has(&mut visual, "Pause"));
    click(&mut visual, ("copy-queue-resume", 1usize));
    settle(&mut visual, |_| sent(&log).len() == 3);
    assert_eq!(sent(&log)[2], Command::Resume(1));
}

#[gpui_kit::test]
fn a_taken_name_asks_and_the_answer_goes_to_core_with_for_the_rest(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, queue, log) = open(cx, Fake::default());
    visual.update(|_, cx| queue.update(cx, CopyQueue::show));
    let asking = JobView {
        conflict: Some("D:\\Backup\\notes.txt".into()),
        ..job(4, JobState::Asking)
    };
    tell(&mut visual, &[asking]);
    settle(&mut visual, |cx| has(cx, "“notes.txt” is there already."));
    assert_eq!(role_of(&mut visual, "“notes.txt” is there already."), Some(Role::Group));
    for button in ["Replace it", "Skip it", "Keep both"] {
        assert_eq!(role_of(&mut visual, button), Some(Role::Button), "{button}");
    }

    click(&mut visual, ("copy-queue-skip", 4usize));
    click(&mut visual, ("copy-queue-all", 4usize));
    visual.run_until_parked();
    click(&mut visual, ("copy-queue-replace", 4usize));
    settle(&mut visual, |_| sent(&log).len() == 2);
    assert_eq!(
        sent(&log),
        vec![
            Command::Answer {
                id: 4,
                answer: "skip",
                all: false
            },
            Command::Answer {
                id: 4,
                answer: "replace",
                all: true
            },
        ]
    );
    // Pausing a job that asks isn't offered.
    assert!(!has(&mut visual, "Resume"));
}

#[gpui_kit::test]
fn a_finished_job_shows_how_it_went_and_clear_finished_asks_core(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, queue, log) = open(cx, Fake::default());
    visual.update(|_, cx| queue.update(cx, CopyQueue::show));
    let mut over = job(2, JobState::Done);
    over.files_done = 10;
    over.bytes_done = 1000;
    over.finished = Some(13_000);
    over.errors = vec![
        Failure {
            path: "C:\\Photos\\a.jpg".into(),
            kind: FailureKind::NotDone,
            error: "Access is denied".into(),
        },
        Failure {
            path: "C:\\Photos\\b.jpg".into(),
            kind: FailureKind::NotDone,
            error: "In use".into(),
        },
    ];
    tell(&mut visual, &[over]);
    settle(&mut visual, |cx| has(cx, "Clear finished"));
    assert!(has(
        &mut visual,
        "Copied 2 items to “Backup”. Done: 10 files (1000 B) in 12 s"
    ));
    // No bar once it has ended; the errors are folded away until asked for.
    assert!(!has(&mut visual, "Copied 2 items to “Backup”: 100%"));
    assert!(has(&mut visual, "2 items didn't go"));
    assert!(!has(&mut visual, "a.jpg: Access is denied"));
    click(&mut visual, ("copy-queue-errors", 2usize));
    visual.run_until_parked();
    assert_eq!(role_of(&mut visual, "a.jpg: Access is denied"), Some(Role::ListItem));
    assert!(has(&mut visual, "b.jpg: In use"));
    click(&mut visual, ("copy-queue-errors", 2usize));
    visual.run_until_parked();
    assert!(!has(&mut visual, "a.jpg: Access is denied"));

    click(&mut visual, "copy-queue-clear");
    settle(&mut visual, |_| !sent(&log).is_empty());
    assert_eq!(sent(&log), vec![Command::Clear]);
}

/// The open panel is what says that something didn't go, so it lists that as soon as the job has ended.
#[gpui_kit::test]
fn what_didnt_go_is_listed_as_the_job_ends_while_the_panel_is_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, queue, _) = open(cx, Fake::default());
    let list = |visual: &mut VisualTestContext| testing::has_id(visual, ("copy-queue-error-list", 1_usize));
    let ended = JobView {
        errors: vec![failure("C:\\Photos\\a.jpg", FailureKind::NotDone)],
        ..job(1, JobState::Done)
    };
    let ended = &[ended];
    // Nobody saw it end: the closed panel leaves it folded away.
    tell_and_draw(&mut visual, &queue, &[job(1, JobState::Copying)]);
    tell_and_draw(&mut visual, &queue, ended);
    queue.update(&mut visual, CopyQueue::show);
    assert!(!list(&mut visual));
    tell_and_draw(&mut visual, &queue, &[job(1, JobState::Copying)]);
    assert!(!list(&mut visual));
    tell_and_draw(&mut visual, &queue, ended);
    assert!(list(&mut visual));
    // Folded away by hand it stays so.
    click(&mut visual, ("copy-queue-errors", 1_usize));
    tell_and_draw(&mut visual, &queue, ended);
    assert!(!list(&mut visual));
}

/// Bug: a notice lay over the panel, whose corner is the notices' as well.
#[gpui_kit::test]
fn notices_stand_above_the_open_panel(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, queue, _) = open(cx, Fake::default());
    visual.update(|window, cx| {
        let note = Notification::info("Copied").autohide(false);
        let note = note.action(|_, _, _| Button::new("undo").label("Undo"));
        window.push_notification(note, cx);
    });
    let undo = |visual: &mut VisualTestContext| {
        testing::frames(visual);
        testing::by_id(visual, "undo").bounds()
    };
    let at_the_foot = undo(&mut visual);
    queue.update(&mut visual, CopyQueue::show);
    tell_and_draw(&mut visual, &queue, &[job(1, JobState::Copying)]);
    let above = undo(&mut visual);
    let panel = testing::bounds_of(&mut visual, "copy-queue");
    assert!(panel.top() < at_the_foot.bottom(), "they have one corner");
    assert!(above.bottom() < panel.top(), "{above:?} is above {panel:?}");
    queue.update(&mut visual, CopyQueue::hide);
    assert_eq!(undo(&mut visual), at_the_foot);
}

/// A project's thousands of folder links are all left out. The panel made a row for each in every frame.
#[gpui_kit::test]
fn of_thousands_that_didnt_go_only_those_in_sight_are_drawn(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, queue, _) = open(cx, Fake::default());
    visual.update(|_, cx| queue.update(cx, CopyQueue::show));
    let mut over = job(2, JobState::Done);
    let failure = |i: usize| Failure {
        path: format!("C:\\Photos\\{i}.jpg"),
        kind: FailureKind::NotDone,
        error: "In use".into(),
    };
    over.errors = (0..5_000).map(failure).collect();
    // So many other jobs that the panel scrolls too.
    let others = (3..15).map(|id| job(id, JobState::Done));
    let jobs: Vec<JobView> = std::iter::once(over).chain(others).collect();
    tell(&mut visual, &jobs);
    settle(&mut visual, |cx| has(cx, "Clear finished"));
    click(&mut visual, ("copy-queue-errors", 2usize));
    visual.run_until_parked();
    let at = visual.update(|window, cx| {
        window.render_frame(cx);
        assert!((5..15).contains(&(window.find_all_by_role(Role::ListItem).len() - jobs.len())));
        window.find(("copy-queue-error", 1usize)).bounds().center()
    });
    assert!(has(&mut visual, "0.jpg: In use") && !has(&mut visual, "100.jpg: In use"));
    // The wheel brings the others, and the panel stays.
    let row = visual.update(|window, _| space(ERROR_ROW).to_pixels(window.rem_size()));
    visual.simulate_event(ScrollEvent {
        position: at,
        delta: ScrollDelta::Pixels(point(px(0.), row * -99.)),
        ..Default::default()
    });
    visual.run_until_parked();
    assert!(has(&mut visual, "100.jpg: In use") && !has(&mut visual, "0.jpg: In use"));

    // Bug: the others were out of the reach of the keyboard and of a screen reader.
    let list = queue.read_with(&visual, |queue, _| queue.errors_open[&2].focus.clone());
    testing::tab_reaches(&mut visual, &list);
    for (key, heard) in [
        ("end", "4999.jpg: In use, ListItem, 5000 of 5000"),
        ("pageup", "4994.jpg: In use, ListItem, 4995 of 5000"),
        ("home", "0.jpg: In use, ListItem, 1 of 5000"),
        ("up", "0.jpg: In use, ListItem, 1 of 5000"),
        ("down", "1.jpg: In use, ListItem, 2 of 5000"),
    ] {
        testing::press(&mut visual, key);
        visual.run_until_parked();
        assert_eq!(testing::heard(&mut visual), heard, "{key}");
    }
    testing::press(&mut visual, "escape");
    assert!(!queue.read_with(&visual, |queue, _| queue.open));
}

/// Each item that didn't go is said as one sentence of the interface's language, so the language puts its own
/// punctuation between the name and why. The two were joined with an English ": ".
#[gpui_kit::test]
fn what_an_item_failed_with_is_one_sentence_of_the_language(cx: &mut TestAppContext) {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    let (mut visual, queue, _) = open(cx, Fake::default());
    visual.update(|_, cx| queue.update(cx, CopyQueue::show));
    let mut over = job(3, JobState::Done);
    over.errors = vec![Failure {
        path: "C:\\Photos\\a.jpg".into(),
        kind: FailureKind::NotDone,
        error: "Access is denied".into(),
    }];
    tell(&mut visual, &[over]);
    settle(&mut visual, |cx| has(cx, "Clear finished"));
    click(&mut visual, ("copy-queue-errors", 3usize));
    visual.run_until_parked();
    let said = speaking(Language::Pseudo, || role_of(&mut visual, "[a.jpg: Access is denied ·]"));
    assert_eq!(said, Some(Role::ListItem));
}

/// A move that took every item but left one item's marks behind doesn't say that item didn't go.
#[gpui_kit::test]
fn a_finished_job_that_left_marks_behind_says_so_and_not_that_they_didnt_go(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, queue, _) = open(cx, Fake::default());
    visual.update(|_, cx| queue.update(cx, CopyQueue::show));
    let mut over = job(6, JobState::Done);
    over.kind = JobKind::Move;
    over.errors = vec![Failure {
        path: "C:\\Photos\\a.jpg".into(),
        kind: FailureKind::MarksLeft,
        error: "Moved, but its marks didn't come along: Access is denied.".into(),
    }];
    tell(&mut visual, &[over]);
    settle(&mut visual, |cx| has(cx, "Clear finished"));
    assert!(has(&mut visual, "1 item went without marks"));
    assert!(!has(&mut visual, "1 item didn't go"));
    click(&mut visual, ("copy-queue-errors", 6usize));
    visual.run_until_parked();
    assert!(has(
        &mut visual,
        "a.jpg: Moved, but its marks didn't come along: Access is denied."
    ));
}

#[gpui_kit::test]
fn jobs_already_running_when_the_window_opens_are_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, queue, _) = open(
        cx,
        Fake {
            jobs: vec![job(3, JobState::Copying)],
            ..Default::default()
        },
    );
    settle(&mut visual, |cx| queue.read_with(cx, |q, _| q.jobs().len() == 1));
    assert!(has(&mut visual, "Copy queue · 40%"));
}

#[gpui_kit::test]
fn the_arabic_ui_mirrors_and_an_arabic_file_name_is_drawn_and_named(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, queue, _) = open(cx, Fake::default());
    testing::set_rtl(true);
    visual.update(|_, cx| queue.update(cx, CopyQueue::show));
    let asking = JobView {
        sources: ["C:\\صور\\تقرير الربع.pdf".to_owned()].into(),
        dest: "D:\\نسخة احتياطية".into(),
        conflict: Some("D:\\نسخة احتياطية\\تقرير الربع.pdf".into()),
        errors: vec![Failure {
            path: "C:\\صور\\ملف.txt".into(),
            kind: FailureKind::NotDone,
            error: "مرفوض".into(),
        }],
        ..job(5, JobState::Asking)
    };
    tell(&mut visual, &[asking]);
    // Names are exposed as they are, without the layout-only isolates.
    settle(&mut visual, |cx| has(cx, "“تقرير الربع.pdf” is there already."));
    assert_eq!(
        role_of(&mut visual, "“تقرير الربع.pdf” is there already."),
        Some(Role::Group)
    );
    assert!(has(&mut visual, "Copy queue"));
    click(&mut visual, ("copy-queue-errors", 5usize));
    visual.run_until_parked();
    assert!(has(&mut visual, "ملف.txt: مرفوض"));
    testing::set_rtl(false);
}
