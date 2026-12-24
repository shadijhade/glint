//! The copy queue: jobs, progress, pause, cancel, questions.
//!
//! [`CopyQueue`] holds the jobs and whether the panel is open. It hears core's "copy-queue" event through
//! [`core_bridge::subscribe`], and the panel's buttons go through [`Service`]. It sets the taskbar's progress when
//! the running jobs change.
//!
//! The view is an overlay over the bottom end corner above the status bar, so the workspace adds it as the last
//! child of its relative root. It draws nothing while there are no jobs, and only the pill while hidden and jobs run.
//! The panel goes by itself once every job has gone well (`mind_leaving`).
//! Core tells the jobs at most every 150 ms; each event replaces the list.

mod job;
#[cfg(test)]
mod tests;

use crate::components::panel_header::{Header, header_row, tool_button};
use crate::i18n::{PART, put_part};
use crate::kit::prelude::*;
use crate::platform::window_state::{ask_for_attention, taskbar_progress};
use crate::{core_bridge, t, theme};
use glint_core::queue::{Failure, FailureKind, JobKind, JobState, JobView};
use glint_model::format::format_count;
use glint_model::num::{nearest_f32, saturating_u64};
use glint_model::paths::base_name;
use gpui_kit::{Animation, AnimationExt as _, FocusHandle, HighlightStyle, KeyDownEvent, ScrollStrategy, StyledText};
use job::{failures_label, went_well};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::ops::Range;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

pub use job::{finished, job_from, job_title, some_of, status_line, taskbar};

/// What the panel asks of the queue: core's `queue_*` functions, one for each button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Pause(u64),
    Resume(u64),
    Cancel(u64),
    /// "replace", "skip" or "both", for every name taken from now on too when `all`.
    Answer {
        id: u64,
        answer: &'static str,
        all: bool,
    },
    /// Takes the finished jobs off the list.
    Clear,
}

type Answer<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Why a button's command didn't reach the queue.
#[derive(Debug, thiserror::Error)]
pub enum SendError {
    /// Core refused it, for instance because the job has gone.
    #[error(transparent)]
    Core(#[from] glint_core::queue::Error),
    /// There is no queue to tell.
    #[error("The copy queue isn't available")]
    Unavailable,
}

/// Where the queue is read and told what to do: glint-core in the app ([`CoreService`]), a fake in tests.
pub trait Service: Send + Sync + 'static {
    /// The jobs as they are now (`queue_jobs`).
    fn jobs(&self) -> Answer<Vec<JobView>>;
    /// Does `command`. The jobs' new state arrives as a "copy-queue" event, not as the answer.
    fn send(&self, command: Command) -> Answer<Result<(), SendError>>;
}

/// glint-core's queue.
pub struct CoreService;

impl Service for CoreService {
    fn jobs(&self) -> Answer<Vec<JobView>> {
        Box::pin(async { glint_core::queue::queue_jobs() })
    }

    fn send(&self, command: Command) -> Answer<Result<(), SendError>> {
        use glint_core::queue as q;
        Box::pin(async move {
            let sent = match command {
                Command::Pause(id) => q::queue_pause(id),
                Command::Resume(id) => q::queue_resume(id),
                Command::Cancel(id) => q::queue_cancel(id),
                Command::Answer { id, answer, all } => q::queue_answer(id, answer, all),
                Command::Clear => {
                    q::queue_clear();
                    Ok(())
                }
            };
            Ok(sent?)
        })
    }
}

/// What the queue tells the rest of the app.
#[derive(Clone, Debug)]
pub enum CopyQueueEvent {
    /// Escape hid the panel: the keyboard goes back to the files.
    Hidden,
}

impl EventEmitter<CopyQueueEvent> for CopyQueue {}

/// The open list of what didn't go with one job.
struct ErrorList {
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    /// The line that the keyboard is on.
    at: usize,
}

impl ErrorList {
    fn new(cx: &mut App) -> Self {
        ErrorList {
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle().tab_stop(true),
            at: 0,
        }
    }
}

/// The copy queue: the list of jobs core runs, and the panel that shows them.
pub struct CopyQueue {
    jobs: Vec<JobView>,
    open: bool,
    service: Arc<dyn Service>,
    /// The window whose taskbar button shows the progress; none in tests.
    taskbar: Option<AnyWindowHandle>,
    /// The last taskbar bar set, so an event that changes nothing visible sets nothing.
    taskbar_shown: String,
    /// Jobs whose "For the rest too" box is ticked.
    all: HashSet<u64>,
    /// Jobs whose list of what didn't go is open.
    errors_open: HashMap<u64, ErrorList>,
    /// How far each running job's bar was and is going to, so it slides to the new number between two of core's
    /// news (150 ms apart) instead of jumping: `(from, to, version)`, the version names the slide.
    slides: HashMap<u64, (f32, f32, u32)>,
    /// The panel's keyboard focus (a press inside it takes it), so Escape can hide it.
    focus: FocusHandle,
    /// Whether the pointer is on the panel.
    pointed: bool,
    /// The wait before the panel goes by itself, while there is one.
    leaving: Option<Task<()>>,
    _events: Option<Subscription>,
}

impl CopyQueue {
    /// The queue of the running app, in `window`: hears core's "copy-queue" events, reads the jobs once
    /// now, and shows the progress on `window`'s taskbar button.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let service: Arc<dyn Service> = if cx.has_global::<core_bridge::Core>() {
            Arc::new(CoreService)
        } else {
            Arc::new(NoService)
        };
        Self::with_service(service, Some(window.window_handle()), cx)
    }

    /// [`CopyQueue::new`] for a given [`Service`] (tests pass a fake), and `taskbar` the window to show the
    /// progress on, if any.
    pub fn with_service(service: Arc<dyn Service>, taskbar: Option<AnyWindowHandle>, cx: &mut Context<Self>) -> Self {
        let events = core_bridge::subscribe(cx, |this, event, cx| {
            // The whole list, as it is now.
            if let core_bridge::CoreEvent::CopyQueue(jobs) = event {
                this.apply(jobs.clone(), cx);
            }
        });
        let read = service.jobs();
        cx.spawn(async move |this, cx| {
            if let Ok(jobs) = glint_core::host::async_runtime::spawn(read).await {
                // An event that came while this was reading is newer: only an empty list takes the answer.
                this.update(cx, |this, cx| {
                    if this.jobs.is_empty() {
                        this.apply(jobs, cx);
                    }
                })
                .ok();
            }
        })
        .detach();
        Self {
            jobs: Vec::new(),
            open: false,
            service,
            taskbar,
            taskbar_shown: String::new(),
            all: HashSet::new(),
            errors_open: HashMap::new(),
            slides: HashMap::new(),
            focus: cx.focus_handle(),
            pointed: false,
            leaving: None,
            _events: events,
        }
    }

    /// The jobs as core last told them.
    #[cfg(test)]
    #[must_use]
    pub fn jobs(&self) -> &[JobView] {
        &self.jobs
    }

    /// Whether a queued copy or move hasn't finished yet.
    #[must_use]
    pub fn running(&self) -> bool {
        self.jobs.iter().any(|job| !finished(job))
    }

    /// Whether the panel is open (the pill shows while it is not and jobs run). Then it lists what didn't go with a job
    /// as soon as that has ended, and no notice has to.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens the panel. One that was about to go by itself has its whole time again: a job is on its way to it.
    pub fn show(&mut self, cx: &mut Context<Self>) {
        self.leaving = None;
        self.open = true;
        cx.notify();
    }

    /// Hides the panel; the jobs carry on. Once they have all ended no pill stands for them, so they leave the list
    /// as well: the next job would bring them back.
    pub fn hide(&mut self, cx: &mut Context<Self>) {
        if !self.running() {
            self.send(Command::Clear);
        }
        self.open = false;
        cx.notify();
    }

    /// Has the panel go by itself once it has nothing more to say for [`STAYS_FOR`]: every job went well, and neither
    /// the pointer nor the keyboard is on it. When something didn't go it stays until someone closes it. `shown` is
    /// whether the panel is drawn. Called in every frame, as whatever changes the answer draws one.
    fn mind_leaving(&mut self, shown: bool, window: &Window, cx: &mut Context<Self>) {
        // A panel that is no longer drawn isn't told that the pointer has left it.
        self.pointed &= shown;
        // A press inside gives it the keyboard too, and that alone doesn't hold it: only keys pressed there do.
        let keyboard = window.last_input_was_keyboard() && self.focus.contains_focused(window, cx);
        if !shown || self.pointed || keyboard || !self.jobs.iter().all(went_well) {
            self.leaving = None;
        } else if self.leaving.is_none() {
            self.leaving = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(STAYS_FOR).await;
                this.update(cx, Self::hide).ok();
            }));
        }
    }

    /// Takes core's list of jobs: moves the taskbar bar, redraws.
    fn apply(&mut self, jobs: Vec<JobView>, cx: &mut Context<Self>) {
        // Choices about a job that is gone are forgotten with it.
        self.all.retain(|id| jobs.iter().any(|j| j.id == *id));
        self.errors_open.retain(|id, _| jobs.iter().any(|j| j.id == *id));
        self.slides.retain(|id, _| jobs.iter().any(|j| j.id == *id));
        for job in &jobs {
            let to = nearest_f32(share_of(job) / 100.0);
            let slide = self.slides.entry(job.id).or_insert((to, to, 0));
            if (slide.1 - to).abs() > f32::EPSILON {
                *slide = (slide.1, to, slide.2.wrapping_add(1));
            }
        }
        let asks = asks_anew(&self.jobs, &jobs);
        if self.open {
            for job in jobs.iter().filter(|job| finished(job) && !job.errors.is_empty()) {
                if self.jobs.iter().any(|was| was.id == job.id && !finished(was)) {
                    self.errors_open.entry(job.id).or_insert_with(|| ErrorList::new(cx));
                }
            }
        }
        self.jobs = jobs;
        // What has just been told is there to be read for the whole of its time.
        self.leaving = None;
        self.sync_taskbar(cx);
        if asks {
            // The copy stands until somebody answers, who may be at work in another program.
            self.on_taskbar_window(ask_for_attention, cx);
        }
        cx.notify();
    }

    /// Something else had the taskbar button's bar meanwhile: the queue's is set again while a job runs.
    pub fn show_on_taskbar_again(&mut self, cx: &mut Context<Self>) {
        if self.running() {
            self.taskbar_shown.clear();
            self.sync_taskbar(cx);
        }
    }

    /// Sets the taskbar button's bar when the running jobs' progress changed enough to see.
    fn sync_taskbar(&mut self, cx: &mut Context<Self>) {
        let (state, done, total) = taskbar(&self.jobs);
        let key = job::taskbar_key(state, done, total);
        if key == self.taskbar_shown {
            return;
        }
        self.taskbar_shown = key;
        self.on_taskbar_window(
            move |window| taskbar_progress(window, state, Some(done), Some(total)),
            cx,
        );
    }

    /// Does `act` with the window whose taskbar button shows the queue. In a task, so it runs between updates, with the
    /// window free (this may be inside one).
    fn on_taskbar_window(&self, act: impl FnOnce(&Window) + 'static, cx: &mut Context<Self>) {
        let Some(handle) = self.taskbar else { return };
        cx.spawn(async move |_, cx| {
            cx.update_window(handle, |_, window, _| act(window)).ok();
        })
        .detach();
    }

    /// Sends a button's command. Core answers with an event, so the call runs on unwatched: a job that has gone from
    /// the queue meanwhile is not worth a word.
    fn send(&self, command: Command) {
        drop(glint_core::host::async_runtime::spawn(self.service.send(command)));
    }
}

/// Stands in when there is no core (nothing in the app: the bridge is always up).
struct NoService;

impl Service for NoService {
    fn jobs(&self) -> Answer<Vec<JobView>> {
        Box::pin(async { Vec::new() })
    }

    fn send(&self, _: Command) -> Answer<Result<(), SendError>> {
        Box::pin(async { Err(SendError::Unavailable) })
    }
}

/// How much of a job is done, in percent: by bytes, all of a finished job, none before the size is known.
fn share_of(job: &JobView) -> f64 {
    if job.bytes > 0 {
        ((glint_model::num::nearest_f64(job.bytes_done) / glint_model::num::nearest_f64(job.bytes)) * 100.0).min(100.0)
    } else if finished(job) {
        100.0
    } else {
        0.0
    }
}

/// Whether a job of `jobs` asks what to do about a name that is taken, and did not in `before`.
fn asks_anew(before: &[JobView], jobs: &[JobView]) -> bool {
    let asks = |job: &&JobView| job.state == JobState::Asking;
    jobs.iter()
        .filter(asks)
        .any(|job| !before.iter().filter(asks).any(|asked| asked.id == job.id))
}

/// How long a bar takes to reach the number core just told: as long as core waits between news, so it is always
/// on its way and never waits.
const SLIDE: Duration = Duration::from_millis(150);

/// How long the panel stays once every job has gone well: as long as a notice that asks for nothing.
const STAYS_FOR: Duration = Duration::from_secs(5);

/// How high a line of what didn't go is, and the most of them that are in sight at once (rem/4).
const ERROR_ROW: f32 = 5.5;
const MOST_ERRORS: f32 = 32.;

/// How many whole lines that is, which Page Up and Page Down go by.
const ERRORS_IN_SIGHT: usize = 5;

/// The ids of buttons that carry a job's number.
fn job_key(id: u64) -> usize {
    usize::try_from(id).unwrap_or(usize::MAX)
}

/// The question of a name that is taken as one sentence, with the name where the language puts it, and the name's
/// range (drawn in bold).
fn question_words(name: &str) -> (String, Range<usize>) {
    put_part(&t!("“{name}” is there already.", name = PART), name)
}

/// What an item that didn't go failed with, as one sentence with the item's name where the language puts it, and
/// the name's range (drawn brighter than the reason).
fn failure_words(name: &str, reason: &str) -> (String, Range<usize>) {
    // For translators: an item a copy or move left out, then why, in Windows' words or Glint's: "a.jpg: Access is
    // denied".
    put_part(&t!("{name}: {reason}", name = PART, reason = reason), name)
}

impl CopyQueue {
    /// Where the job `id` takes its items from and to, in words; nothing for a job that has gone.
    fn route_of(&self, id: u64) -> SharedString {
        self.jobs
            .iter()
            .find(|job| job.id == id)
            .map(|job| t!("From {from} to {to}", from = job_from(job), to = job.dest))
            .unwrap_or_default()
    }

    /// The job's title and its status line, with the whole route in a tooltip. It is put in words when the tooltip
    /// shows: a job can have thousands of items, each out of another folder, and its card is drawn at every step of its
    /// bar.
    fn job_words(
        id: u64,
        title: &SharedString,
        status: &SharedString,
        t: &theme::Tokens,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let queue = cx.entity();
        col()
            .id(("copy-queue-words", job_key(id)))
            .flex_1()
            .min_w_0()
            .align_start()
            .tooltip(move |window, cx| {
                let route = queue.read(cx).route_of(id);
                tooltip(route, window, cx)
            })
            .child(
                div()
                    .max_w_full()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(isolate(title.clone())),
            )
            .child(
                div()
                    .max_w_full()
                    .truncate()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(isolate(status.clone())),
            )
    }

    /// Pause or resume, and cancel: for a job that has not ended.
    fn job_buttons(job: &JobView, key: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = job.id;
        let paused = job.state == JobState::Paused;
        let asking = job.state == JobState::Asking;
        let toggle = if paused {
            Button::new(("copy-queue-resume", key))
                .ghost()
                .small()
                .icon(IconName::Play)
                .accessibility_label(t!("Resume"))
                .tooltip(t!("Resume"))
                .on_click(cx.listener(move |this, _, _, _| this.send(Command::Resume(id))))
        } else {
            Button::new(("copy-queue-pause", key))
                .ghost()
                .small()
                .icon(IconName::Pause)
                .accessibility_label(t!("Pause"))
                .tooltip(t!("Pause: a file half-copied waits where it is"))
                .disabled(asking)
                .on_click(cx.listener(move |this, _, _, _| this.send(Command::Pause(id))))
        };
        let cancel = Button::new(("copy-queue-cancel", key))
            .ghost()
            .small()
            .icon(IconName::X)
            .accessibility_label(t!("Cancel"))
            .tooltip(t!("Cancel: what's copied stays, a file half-copied goes"))
            .on_click(cx.listener(move |this, _, _, _| this.send(Command::Cancel(id))));
        row_start().flex_none().gap(space(0.5)).child(toggle).child(cancel)
    }

    /// The progress bar of a job that has not ended, sliding from where it was to where it is.
    fn job_bar(
        job: &JobView,
        key: usize,
        title: &SharedString,
        share: f64,
        (slide_from, slide_to, version): (f32, f32, u32),
        reduce: bool,
        t: &theme::Tokens,
    ) -> impl IntoElement + use<> {
        let fill = if job.state == JobState::Paused {
            t.warning
        } else {
            t.primary
        };
        row_start()
            .id(("copy-queue-progress", key))
            .role(Role::ProgressIndicator)
            .aria_label(t!(
                "{title}: {n}%",
                title = title.clone(),
                n = saturating_u64(share.round())
            ))
            .test_support()
            .h(space(1.5))
            .w_full()
            .overflow_hidden()
            .rounded_full()
            .bg(t.muted)
            .child(
                div()
                    .id(("copy-queue-fill", key))
                    .h_full()
                    .w(relative(slide_to))
                    .rounded_full()
                    .bg(fill)
                    // Slides from where the bar was to where it is, once for each news of core's.
                    .with_animation(
                        ("copy-queue-slide", key * 65_536 + version as usize),
                        Animation::new(SLIDE),
                        move |fill, delta| {
                            let delta = if reduce { 1.0 } else { delta };
                            fill.w(relative(slide_from + (slide_to - slide_from) * delta))
                        },
                    ),
            )
    }

    /// The pill that stands for the closed panel: the share done, or that the queue asks.
    fn pill(running: &[&JobView], asking: bool, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let bytes: u64 = running.iter().map(|j| j.bytes).sum();
        let done: u64 = running.iter().map(|j| j.bytes_done).sum();
        let label = if asking {
            t!("The copy queue asks you")
        } else {
            let percent = if bytes > 0 {
                saturating_u64(
                    (glint_model::num::nearest_f64(done) / glint_model::num::nearest_f64(bytes) * 100.0).round(),
                )
            } else {
                0
            };
            t!("Copy queue · {n}%", n = percent)
        };
        frame()
            .child(
                Button::new("copy-queue-pill")
                    .outline()
                    .small()
                    .rounded_full()
                    .icon(IconName::Copy)
                    .label(label.clone())
                    .accessibility_label(label)
                    // "7%" to "100%" must not move the pill's start edge.
                    .min_w(space(38.))
                    .when(asking, |b| b.border_color(t.warning))
                    .on_click(cx.listener(|this, _, _, cx| this.show(cx))),
            )
            .into_any_element()
    }

    /// The panel's title, how many jobs run and the button that clears the finished ones.
    fn header(
        &self,
        running: &[&JobView],
        asking: bool,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let any_finished = self.jobs.iter().any(finished);

        let subtitle = if running.is_empty() {
            t!("All done")
        } else if asking {
            t!("Waiting for your answer")
        } else {
            t!("{n} running", n = format_count(running.len()))
        };
        let mut tools: Vec<AnyElement> = Vec::new();
        if any_finished {
            tools.push(
                tool_button(
                    "copy-queue-clear",
                    IconName::BrushCleaning,
                    t!("Clear finished"),
                    t!("Clear finished: take the ended jobs off the list"),
                    cx.listener(|this, _, _, _| this.send(Command::Clear)),
                )
                .into_any_element(),
            );
        }
        header_row(
            Header {
                close_id: "copy-queue-hide".into(),
                glyph: IconName::ShieldCheck,
                title: t!("Copy queue"),
                subtitle: Some(subtitle),
                tools,
                close_name: Some(t!("Hide the copy queue")),
            },
            cx.listener(|this, _, _, cx| this.hide(cx)),
            t,
        )
        .px(space(3.))
        .py(space(2.))
        .border_b_1()
        .border_color(t.border)
    }

    /// One card for each job.
    fn job_list(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let last = self.jobs.len().saturating_sub(1);
        let cards: Vec<AnyElement> = self
            .jobs
            .iter()
            .enumerate()
            .map(|(i, job)| self.job_card(job, i == last, window, cx).into_any_element())
            .collect();

        col()
            .id("copy-queue-jobs")
            .role(Role::List)
            .aria_label(t!("Jobs"))
            .test_support()
            .flex_1()
            .min_h_0()
            .children(cards)
            .overflow_y_scrollbar()
    }

    /// One job: title, status, its buttons, the bar, the file it's on, the question, the errors.
    fn job_card(&self, job: &JobView, last: bool, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let reduce = cx.reduce_motion();
        let id = job.id;
        let key = job_key(id);
        let over = finished(job);
        let share = share_of(job);
        let (slide_from, slide_to, version) = self
            .slides
            .get(&id)
            .copied()
            .unwrap_or_else(|| (0., nearest_f32(share / 100.0), 0));
        let title = SharedString::from(job_title(job));
        let status = SharedString::from(status_line(job));

        let head_icon = icon(if job.kind == JobKind::Move {
            IconName::FolderInput
        } else {
            IconName::Copy
        })
        .size_4()
        .mt(space(0.5))
        .flex_none()
        .text_color(t.primary);

        let words = Self::job_words(id, &title, &status, &t, cx);

        let buttons = (!over).then(|| Self::job_buttons(job, key, cx));

        let done_mark = (over && job.state == JobState::Done && job.errors.is_empty()).then(|| {
            icon(IconName::CircleCheck)
                .size_4()
                .mt(space(0.5))
                .flex_none()
                .text_color(t.success)
        });

        let head = align_row(2.)
            .items_start()
            .child(head_icon)
            .child(words)
            .children(buttons)
            .children(done_mark);

        let bar = (!over).then(|| Self::job_bar(job, key, &title, share, (slide_from, slide_to, version), reduce, &t));

        let current = job.current.clone().filter(|c| !over && !c.is_empty()).map(|current| {
            div()
                .id(("copy-queue-current", key))
                .max_w_full()
                .truncate()
                .text_size(theme::size::XXS)
                .text_color(t.muted_foreground)
                .tooltip({
                    let current = SharedString::from(current.clone());
                    move |window, cx| tooltip(current.clone(), window, cx)
                })
                .child(isolate(current))
        });

        let question = (job.state == JobState::Asking)
            .then(|| job.conflict.clone())
            .flatten()
            .map(|conflict| self.question(id, &conflict, &t, cx));

        let errors = (!job.errors.is_empty()).then(|| self.errors(job, &t, window, cx));

        col()
            .id(("copy-queue-job", key))
            .role(Role::ListItem)
            .aria_label(SharedString::from(format!("{title}. {status}")))
            .test_support()
            .gap(space(1.5))
            .px(space(3.))
            .py(space(2.5))
            .when(!last, |this| this.border_b_1().border_color(t.border))
            .child(head)
            .children(bar)
            .children(current)
            .children(question)
            .children(errors)
    }

    /// The question of a name that is taken: Replace it, Skip it, Keep both, and "for the rest too".
    fn question(&self, id: u64, conflict: &str, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let key = job_key(id);
        let all = self.all.contains(&id);
        let name = base_name(conflict);
        let (said, bold) = question_words(&isolate(name.to_string()));
        col()
            .id(("copy-queue-question", key))
            .role(Role::Group)
            .aria_label(question_words(name).0)
            .test_support()
            .gap(space(1.5))
            .p(space(2.))
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(t.warning.opacity(0.4))
            .bg(t.warning.opacity(0.1))
            .text_size(theme::size::XS)
            .child(StyledText::new(said).with_highlights(vec![(
                bold,
                HighlightStyle {
                    font_weight: Some(FontWeight::MEDIUM),
                    ..Default::default()
                },
            )]))
            .child(
                row_start()
                    .flex_wrap()
                    .gap(space(1.5))
                    .children(
                        [
                            ("copy-queue-replace", "replace", t!("Replace it")),
                            ("copy-queue-skip", "skip", t!("Skip it")),
                            ("copy-queue-both", "both", t!("Keep both")),
                        ]
                        .map(|(button, answer, label)| {
                            let button = Button::new((button, key)).small().label(label).on_click(cx.listener(
                                move |this, _, _, _| {
                                    let all = this.all.contains(&id);
                                    this.send(Command::Answer { id, answer, all });
                                },
                            ));
                            // Replace is the one the question leans to: the filled button.
                            if answer == "replace" {
                                button.primary()
                            } else {
                                button.outline()
                            }
                        }),
                    )
                    .child(
                        Checkbox::new(("copy-queue-all", key))
                            .label(t!("For the rest too"))
                            .checked(all)
                            .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                if *checked {
                                    this.all.insert(id);
                                } else {
                                    this.all.remove(&id);
                                }
                                cx.notify();
                            })),
                    ),
            )
    }

    /// A key in the open list of what didn't go with the job `id`: the arrows, Page Up and Page Down, Home and End.
    fn error_key(&mut self, id: u64, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let job = self.jobs.iter().find(|job| job.id == id);
        let (Some(job), Some(list), false) = (job, self.errors_open.get_mut(&id), event.keystroke.modifiers.modified())
        else {
            return;
        };
        let end = job.errors.len().saturating_sub(1);
        let to = match event.keystroke.key.as_str() {
            "up" => list.at.saturating_sub(1),
            "down" => list.at + 1,
            "pageup" => list.at.saturating_sub(ERRORS_IN_SIGHT),
            "pagedown" => list.at + ERRORS_IN_SIGHT,
            "home" => 0,
            "end" => end,
            _ => return,
        };
        list.at = to.min(end);
        list.scroll.scroll_to_item(list.at, ScrollStrategy::Nearest);
        cx.stop_propagation();
        cx.notify();
    }

    /// "3 items didn't go" (or "1 item went without marks") and, opened, what each one's trouble was.
    fn errors(&self, job: &JobView, t: &theme::Tokens, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let id = job.id;
        let key = job_key(id);
        let list = self.errors_open.get(&id);
        let open = list.is_some();
        let label = SharedString::from(failures_label(job));
        // Only marks left behind: everything went, so a warning.
        let tone = if job.failures(FailureKind::NotDone) == 0 {
            t.warning
        } else {
            t.destructive
        };
        let toggle = align_row(1.)
            .child(
                Button::new(("copy-queue-errors", key))
                    .ghost()
                    .xsmall()
                    .icon(IconName::TriangleAlert)
                    .label(label.clone())
                    .text_color(tone)
                    .selected(open)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.errors_open.remove(&id).is_none() {
                            this.errors_open.insert(id, ErrorList::new(cx));
                        }
                        cx.notify();
                    })),
            )
            .child(
                icon(if open {
                    IconName::ChevronUp
                } else {
                    IconName::ChevronDown
                })
                .size_3p5()
                .text_color(tone),
            );
        let count = job.errors.len();
        let list = list.map(|ErrorList { scroll, focus, .. }| {
            // Thousands of links are left out of one project: only the rows in sight are made.
            let rows = uniform_list(
                ("copy-queue-error-rows", key),
                count,
                cx.processor(move |this, range: Range<usize>, window, cx| {
                    let t = theme::tokens(cx);
                    let list = this.errors_open.get(&id);
                    let on = list.filter(|list| list.focus.is_focused(window)).map(|list| list.at);
                    let job = this.jobs.iter().find(|job| job.id == id);
                    job.map_or_else(Vec::new, |job| {
                        range
                            .filter_map(|i| Some(Self::error_row(job, i, job.errors.get(i)?, on == Some(i), t)))
                            .collect()
                    })
                }),
            )
            .track_scroll(scroll)
            .size_full();
            // The panel around it scrolls as well when there are many jobs.
            div()
                .relative()
                .h(space((nearest_f32(count) * ERROR_ROW).min(MOST_ERRORS)))
                .child(keeps_wheel(scroll))
                .child(
                    div()
                        .id(("copy-queue-error-list", key))
                        .role(Role::List)
                        .aria_label(label)
                        .aria_size_of_set(count)
                        .test_support()
                        .track_focus(focus)
                        .on_key_down(cx.listener(move |this, event, _, cx| this.error_key(id, event, cx)))
                        .size_full()
                        .text_size(theme::size::XS)
                        .child(rows),
                )
                .children(focus_ring(focus, window, cx))
                .vertical_scrollbar(scroll)
        });
        col()
            .gap(space(1.))
            .text_size(theme::size::XS)
            .child(toggle)
            .children(list)
    }

    /// What the trouble of one item was, the `i`th of `job`: one line, whole in the tooltip. `on`: the keyboard is on it.
    fn error_row(job: &JobView, i: usize, e: &Failure, on: bool, t: &theme::Tokens) -> impl IntoElement + use<> {
        let words = |name: Option<&str>| match name {
            Some(name) => failure_words(name, &e.error),
            None => (e.error.clone(), 0..0),
        };
        let name = job.failed_item(e);
        let (said, name_at) = words(name.map(|name| isolate(name.to_string())).as_deref());
        let detail = SharedString::from(format!("{}\n{}", e.path, e.error));
        row_start()
            .id(("copy-queue-error", i))
            .role(Role::ListItem)
            .aria_label(words(name).0)
            .aria_position_in_set(i)
            .when(on, |row| row.aria_active_descendant().bg(t.accent))
            .test_support()
            .rounded(theme::size::RADIUS_SM)
            .h(space(ERROR_ROW))
            .tooltip(move |window, cx| tooltip(detail.clone(), window, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(t.muted_foreground)
                    .child(StyledText::new(said).with_highlights(vec![(
                        name_at,
                        HighlightStyle {
                            color: Some(t.foreground),
                            ..Default::default()
                        },
                    )])),
            )
    }
}

/// Keeps the notices, which come up in the same corner, above the panel that this is laid over.
fn notices_above() -> impl IntoElement {
    canvas(
        |panel, window, cx| {
            let height = window.viewport_size().height - panel.top();
            cx.defer(move |cx| theme::set_notices_above(cx, height));
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}

/// The row over the bottom end corner of the window, above the status bar (`fixed end-4 bottom-10`).
fn frame() -> Div {
    row_start()
        .absolute()
        .left_0()
        .right_0()
        .bottom(space(10.))
        .px(space(4.))
        .pack_end()
        .items_end()
}

impl Render for CopyQueue {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = crate::perf::span("copy queue");
        let shown = self.open && !self.jobs.is_empty();
        self.mind_leaving(shown, window, cx);
        if !shown {
            cx.defer(|cx| theme::set_notices_above(cx, px(0.)));
        }
        if self.jobs.is_empty() {
            return div().into_any_element();
        }
        let t = theme::tokens(cx).clone();
        let running: Vec<&JobView> = self.jobs.iter().filter(|j| !finished(j)).collect();
        let asking = running.iter().any(|j| j.state == JobState::Asking);

        if !self.open {
            if running.is_empty() {
                return div().into_any_element();
            }
            return Self::pill(&running, asking, &t, cx);
        }

        let viewport = window.viewport_size();
        let margin = window.rem_size() * 2.;
        let header = self.header(&running, asking, &t, cx);

        let jobs = self.job_list(window, cx);

        frame()
            .child(
                col()
                    .id("copy-queue")
                    .role(Role::Group)
                    .aria_label(t!("Copy queue"))
                    .test_support()
                    .track_focus(&self.focus)
                    // A press inside takes the keyboard (the panel never takes it by itself: a copy that starts
                    // must not steal what the person is typing), so Escape can hide the panel.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| window.focus(&this.focus, cx)),
                    )
                    .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                        if ev.keystroke.key == "escape" && !ev.keystroke.modifiers.modified() {
                            cx.stop_propagation();
                            this.hide(cx);
                            cx.emit(CopyQueueEvent::Hidden);
                        }
                    }))
                    .on_hover(cx.listener(|this, over: &bool, _, cx| {
                        this.pointed = *over;
                        cx.notify();
                    }))
                    // The panel is over the window's content: clicks on it go no further.
                    .occlude()
                    .w(rems(27.))
                    .max_w(viewport.width - margin)
                    .max_h(viewport.height * 0.6)
                    .overflow_hidden()
                    .rounded(theme::size::RADIUS_XL)
                    .text_size(theme::size::SM)
                    .text_start()
                    .floats(cx)
                    .child(notices_above())
                    .child(header)
                    .child(jobs),
            )
            .into_any_element()
    }
}
