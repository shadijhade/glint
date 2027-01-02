//! Facts about the items under the pointer and in the selection, gathered before a view asks for them.
//!
//! One [`Aware`] entity for the app: it keeps what the engine found out about files ([`Aware::probed`]), asks for
//! what isn't known yet on the quiet lane ([`Aware::look_ahead`]) or at once ([`Aware::look_now`]), watches the
//! clipboard ([`Aware::clip`]) and the folder's changes ([`Aware::pulse`]). Views observe the entity and redraw when
//! it changes; it draws nothing.
//!
//! Nothing here waits: every wait is a task, and what arrives from the engine is
//! applied at most once a frame.

mod clip;
mod model;
mod pulse;
#[cfg(test)]
mod tests;

use crate::core_bridge::{self, CoreEvent};
use crate::explorer::{self, ExplorerEvent};
use crate::kit::prelude::*;
use crate::state::{UiState, try_settings};
pub use clip::clip_now;
use glint_core::aware::{Answer, Ask, Lane};
use glint_model::aware::{Clip, CopiedHash, HASH_CAP, Kind, Probed, SumsWant, Want};
use glint_model::entries::FileEntry;
use glint_model::location::Location;
use glint_model::paths::into_text;
use model::{Cache, Roots};
use pulse::Pulses;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The most entries one look asks about: a bigger selection costs the dock nothing.
pub const MOST_TO_LOOK_AT: usize = 200;
/// How long the selection stays the same before it is looked at.
const SELECTION_SETTLES: Duration = Duration::from_millis(150);
/// How long the pointer rests on a row or a tile before what isn't known about its item is asked for: long
/// enough that a pointer crossing the list asks nothing, short enough to be done before the click.
pub const RESTS_FOR: Duration = Duration::from_millis(60);
/// The views are told of answers at most once in this long: a frame. The answers themselves are kept the moment
/// they arrive.
const FRAME: Duration = Duration::from_millis(16);
/// "Changing now" goes away this long after the last change (ten seconds, and a little more).
const CHANGING_ENDS: Duration = Duration::from_millis(10_500);

/// Starts probing these asks on a lane, to be stopped by the flag; the answers arrive on the receiver.
pub type Probe = Rc<dyn Fn(Vec<Ask>, Lane, Arc<AtomicBool>) -> async_channel::Receiver<Answer>>;
/// Reads what is on the clipboard now.
pub type ReadClip = Rc<dyn Fn(&mut App) -> Task<Clip>>;

/// What the entity reads and starts that isn't the app's own state: the engine and Windows in the app, fakes in
/// tests.
#[derive(Clone)]
pub struct Sources {
    /// Starts probing; the answers arrive on the receiver.
    pub probe: Probe,
    /// Windows' count of clipboard changes.
    pub clip_seq: Rc<dyn Fn() -> u32>,
    /// What is on the clipboard now.
    pub clip: ReadClip,
}

impl Sources {
    /// The engine and Windows.
    pub fn core() -> Sources {
        Sources {
            probe: Rc::new(|asks, lane, stop| {
                let (channel, receiver) = core_bridge::stream::<Answer>();
                glint_core::aware::probe(asks, lane, &stop, &channel);
                receiver
            }),
            clip_seq: Rc::new(glint_win::clipboard::clipboard_sequence),
            clip: Rc::new(clip::read),
        }
    }

    /// Nothing ever answers, and the clipboard is empty and never changes (tests).
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn still() -> Sources {
        Sources {
            probe: Rc::new(|_, _, _| async_channel::unbounded().1),
            clip_seq: Rc::new(|| 0),
            clip: Rc::new(|_| Task::ready(Clip::Empty)),
        }
    }
}

/// Said by [`Aware`] the moment answers were kept, or a run ended, with nothing waited for. A menu that waits for
/// what is being found out listens for it; views redraw on the entity's own notice, which comes at most once a
/// frame.
pub struct Answered;

/// A set of asks on its way: the flag that ends it, whether it has finished by itself, and what it asked.
struct Run {
    stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    asked: Vec<(String, Want)>,
}

/// What is known about files, the clipboard and the folder's changes, kept for the menus and the dock.
pub struct Aware {
    sources: Sources,
    cache: Cache,
    quiet: Option<Run>,
    now: Option<Run>,
    clip: Clip,
    /// The last clipboard count read, so the same one is not read twice.
    clip_seen: Option<u32>,
    /// The clipboard being read; replaced by the next change of it.
    clip_reading: Option<Task<()>>,
    pulses: Pulses,
    /// Whether the status bar says when the selected item was made: that is asked only then.
    says_created: bool,
    /// The wait before the selection is looked at; replaced by the next change of selection.
    settle: Option<Task<()>>,
    /// The wait that tells the views "changing now" is over; replaced by the next change.
    changing_ends: Option<Task<()>>,
    /// When the views were last told of answers, by the executor's clock.
    noticed_at: Option<Instant>,
    /// The notice of answers that came in within a frame of the last one, due at the end of that frame.
    notice_owed: Option<Task<()>>,
    _clip_watch: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Answered> for Aware {}

struct Shared(Entity<Aware>);

impl Global for Shared {}

/// Start-up: the entity, reading the engine and Windows. Call after the explorer and the saved state exist.
pub fn init(cx: &mut App) {
    init_with(cx, Sources::core());
}

/// [`init`] with sources of your own (tests).
pub fn init_with(cx: &mut App, sources: Sources) {
    let entity = cx.new(|cx| Aware::new(sources, cx));
    cx.set_global(Shared(entity));
}

/// The app's entity. Panics before [`init`]: views made at start-up may rely on it.
#[cfg(any(test, feature = "test-support"))]
pub fn shared(cx: &App) -> Entity<Aware> {
    cx.global::<Shared>().0.clone()
}

/// The app's entity, if there is one (tests of a single view often have none).
pub fn try_shared(cx: &App) -> Option<Entity<Aware>> {
    cx.try_global::<Shared>().map(|shared| shared.0.clone())
}

/// Forgets the apps Windows named, once what opens a kind of file may have changed. Each file's app is asked again when
/// the file is next shown.
pub fn apps_changed(cx: &mut App) {
    glint_core::aware::file::forget_apps();
    if let Some(aware) = try_shared(cx) {
        aware.update(cx, |aware, _| aware.cache.forget_apps());
    }
}

/// `want` with nothing left in it but `only`, when there is an `only`.
fn keep(want: Want, only: Option<Kind>) -> Want {
    only.map_or(want, |kind| Want::default().set(kind, want.has(kind)))
}

/// The entries of `selection` a stop let go of something about (`dropped`, by path), but for those in `asked`.
fn left_unasked(selection: &[FileEntry], dropped: &[String], asked: &[FileEntry]) -> Vec<FileEntry> {
    selection
        .iter()
        .filter(|chosen| {
            dropped
                .iter()
                .any(|path| chosen.path.as_os_str().eq_ignore_ascii_case(path))
                && !asked
                    .iter()
                    .any(|entry| entry.path.as_os_str().eq_ignore_ascii_case(&chosen.path))
        })
        .cloned()
        .collect()
}

/// What a look asks ([`Aware::plan`]).
#[derive(Default)]
struct Plan<'a> {
    /// Each entry with what to ask about it.
    asks: Vec<(&'a FileEntry, Want)>,
    /// What a look for now takes over from the quiet run, path by path.
    taken: Vec<(&'a str, Want)>,
    /// Whether the quiet run is reading checksums of any of the entries: it goes on reading them.
    hashing: bool,
}

impl Aware {
    /// The entity: it listens to the explorer's selection and the folder watcher, and watches the clipboard.
    /// Nothing here needs an explorer to exist.
    fn new(sources: Sources, cx: &mut Context<Self>) -> Self {
        let mut subscriptions = Vec::new();
        if let Some(explorer) = explorer::try_explorer(cx) {
            subscriptions.push(cx.subscribe(&explorer, |this, _, event: &ExplorerEvent, cx| {
                this.on_explorer(event, cx);
            }));
        }
        subscriptions.extend(core_bridge::subscribe(cx, Aware::on_core));
        subscriptions.push(cx.observe_global::<UiState>(Self::on_settings));
        Aware {
            sources,
            cache: Cache::default(),
            quiet: None,
            now: None,
            clip: Clip::Empty,
            clip_seen: None,
            clip_reading: None,
            pulses: Pulses::default(),
            says_created: Self::wants_created(cx),
            settle: None,
            changing_ends: None,
            noticed_at: None,
            notice_owed: None,
            _clip_watch: Some(clip::watch(cx)),
            _subscriptions: subscriptions,
        }
    }

    fn wants_created(cx: &App) -> bool {
        try_settings(cx).is_some_and(|settings| settings.status.dates.created)
    }

    /// The selection is looked at once more when more is to be said of it.
    fn on_settings(&mut self, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.says_created, Self::wants_created(cx));
        if self.says_created && !before {
            let selection = Self::selection(cx);
            self.look_ahead(&selection, cx);
        }
    }

    /// The pointer rests on these, or they were just selected: finds out what isn't known about them, quietly.
    pub fn look_ahead(&mut self, entries: &[FileEntry], cx: &mut Context<Self>) {
        self.look(entries, Lane::Quiet, None, cx);
    }

    /// Something on screen shows these now: finds out what isn't known about them at once. What a quiet look
    /// (the pointer resting on the item) asked about them and hasn't had answered yet is asked again on the lane
    /// for now, where it goes first. Says whether anything is being asked for them now, so that a menu can wait.
    pub fn look_now(&mut self, entries: &[FileEntry], cx: &mut Context<Self>) -> bool {
        self.look(entries, Lane::Now, None, cx)
    }

    /// [`look_now`](Self::look_now) for `kind` alone: a menu for several items says only that about them, and
    /// two hundred of them chosen must not have their folders walked or their signatures read at once. The quiet
    /// lane goes on with whatever else it was finding out about them.
    pub fn look_now_for(&mut self, entries: &[FileEntry], kind: Kind, cx: &mut Context<Self>) -> bool {
        self.look(entries, Lane::Now, Some(kind), cx)
    }

    /// Whether something asked about `entry` is still being found out (a look at it hasn't finished).
    #[must_use]
    pub fn settling(&self, entry: &FileEntry) -> bool {
        [&self.quiet, &self.now].into_iter().flatten().any(|run| {
            !run.done.load(Ordering::SeqCst)
                && !run.stop.load(Ordering::SeqCst)
                && run
                    .asked
                    .iter()
                    .any(|(path, _)| entry.path.as_os_str().eq_ignore_ascii_case(path))
        })
    }

    /// What was being found out at once is no longer wanted (a menu closed): stops asking it. The quiet lane goes
    /// on, and asks again what the stop let go of about the selection.
    pub fn rest(&mut self, cx: &mut Context<Self>) {
        let dropped = self.stop(Lane::Now);
        if dropped.is_empty() {
            return;
        }
        let selection = Self::selection(cx);
        if !left_unasked(&selection, &dropped, &[]).is_empty() {
            self.look_ahead(&selection, cx);
        }
    }

    /// What has been found out about `entry`, if anything has and the file hasn't changed since.
    #[must_use]
    pub fn probed(&self, entry: &FileEntry) -> Option<&Probed> {
        self.cache.probed(entry)
    }

    /// Drops what is stored about `path` (it was unblocked, renamed, written to).
    pub fn forget(&mut self, path: &str) {
        self.cache.forget(path);
    }

    /// Whether everything asked about `entry` that can be answered has been: every part a run that is still going
    /// was asked has come in (a folder's inside, when it has finished counting), or the runs are over (what
    /// didn't come then can't be known). A menu waiting for the item opens as soon as this is true.
    #[must_use]
    pub fn answered(&self, entry: &FileEntry) -> bool {
        self.answered_in(entry, None)
    }

    /// [`answered`](Self::answered) for `kind` alone: what a menu for several items waits for.
    #[must_use]
    pub fn answered_about(&self, entry: &FileEntry, kind: Kind) -> bool {
        self.answered_in(entry, Some(kind))
    }

    /// Whether what is asked about `entry` has come in, or can't, counting only `only` when there is one.
    fn answered_in(&self, entry: &FileEntry, only: Option<Kind>) -> bool {
        if !self.settling(entry) {
            return true;
        }
        // A file's checksums are a long read, made quietly: nothing waits for them. Nor does a menu for when it was made,
        // which only the status bar says.
        let mut asked = self
            .pending(Lane::Quiet, &entry.path)
            .and(self.pending(Lane::Now, &entry.path))
            .set(Kind::Created, false);
        asked.sums = SumsWant::default();
        let asked = keep(asked, only);
        let counting = asked.has(Kind::Inside)
            && !self
                .probed(entry)
                .and_then(|probed| probed.inside)
                .is_some_and(|inside| inside.done);
        !counting && self.cache.unanswered(entry, asked).is_empty()
    }

    /// The checksum on the clipboard, when the text there is one: a selected or hovered file is compared with it.
    #[must_use]
    pub fn copied(&self) -> Option<&CopiedHash> {
        match &self.clip {
            Clip::Text(checksum) => checksum.as_ref(),
            _ => None,
        }
    }

    /// The path copied as text, when it leads somewhere else than `shown`, the place on screen.
    #[must_use]
    pub fn copied_path(&self, shown: &Location) -> Option<&str> {
        match &self.clip {
            Clip::Path(path) if !Location::parse(path).same(shown) => Some(path),
            _ => None,
        }
    }

    /// What is on the clipboard.
    #[must_use]
    pub fn clip(&self) -> &Clip {
        &self.clip
    }

    /// The folder's changes over the last minute: thirty counts, two seconds each, the newest last. None when
    /// nothing changed in it.
    #[must_use]
    pub fn pulse(&self, folder: &str) -> Option<[u8; 30]> {
        self.pulses.pulse(folder, Instant::now())
    }

    /// Whether the folder is changing now: three or more changes in the last ten seconds.
    #[must_use]
    pub fn changing(&self, folder: &str) -> bool {
        self.pulses.changing(folder, Instant::now())
    }

    /// Ends the run on `lane`, and returns the paths it let go of something about. What it hadn't answered may be
    /// asked again ([`model::Cache::unasked`]), unless it had finished by itself: then what it didn't answer can't
    /// be known, and isn't asked again, but for a folder's inside and a file's app, which come round once their
    /// last ask is old.
    fn stop(&mut self, lane: Lane) -> Vec<String> {
        let run = match lane {
            Lane::Quiet => self.quiet.take(),
            Lane::Now => self.now.take(),
        };
        let Some(run) = run else {
            return Vec::new();
        };
        run.stop.store(true, Ordering::SeqCst);
        if run.done.load(Ordering::SeqCst) {
            return Vec::new();
        }
        let mut dropped = Vec::new();
        for (path, want) in run.asked {
            if !self.cache.unasked(&path, want).is_empty() {
                dropped.push(path);
            }
        }
        dropped
    }

    /// What the run on `lane`, if it is still going, was asked about `path`.
    fn pending(&self, lane: Lane, path: &Path) -> Want {
        let run = match lane {
            Lane::Quiet => &self.quiet,
            Lane::Now => &self.now,
        };
        run.as_ref()
            .filter(|run| !run.done.load(Ordering::SeqCst) && !run.stop.load(Ordering::SeqCst))
            .map_or_else(Want::default, |run| {
                run.asked
                    .iter()
                    .filter(|(asked, _)| path.as_os_str().eq_ignore_ascii_case(asked))
                    .fold(Want::default(), |all, (_, want)| all.and(*want))
            })
    }

    /// Whether the quiet run is still going and was asked about nothing but `entries`: ending it loses nobody
    /// else's answers.
    fn quiet_is_only_about(&self, entries: &[FileEntry]) -> bool {
        self.quiet.as_ref().is_some_and(|run| {
            !run.done.load(Ordering::SeqCst)
                && !run.stop.load(Ordering::SeqCst)
                && run.asked.iter().all(|(path, _)| {
                    entries
                        .iter()
                        .any(|entry| entry.path.as_os_str().eq_ignore_ascii_case(path))
                })
        })
    }

    /// What the quiet run goes on with no longer counts what a run for now took over (`taken`, path by path) as
    /// being found out there, so what waits for it (a menu) waits for that run alone.
    fn hand_over(&mut self, taken: &[(&str, Want)]) {
        let Some(quiet) = self.quiet.as_mut() else {
            return;
        };
        for (path, overdue) in taken {
            for (asked, want) in &mut quiet.asked {
                if asked.eq_ignore_ascii_case(path) {
                    *want = want.without(*overdue);
                }
            }
        }
        quiet.asked.retain(|(_, want)| !want.is_empty());
    }

    /// The drives a look may ask about.
    fn roots(cx: &App) -> Option<Roots> {
        let explorer = explorer::try_explorer(cx)?;
        let drives = explorer.read(cx).drives();
        Some(Roots(
            drives
                .iter()
                .map(|drive| (drive.path.to_lowercase(), drive.kind.is_hard_disk()))
                .collect(),
        ))
    }

    /// What a look on `lane` asks about `entries`: what isn't known about each and isn't being asked already, only
    /// `only` when there is one; `one` says the look is about one item. A look for now also takes over what the
    /// quiet run was asked about them and hasn't answered yet.
    fn plan<'a>(
        &mut self,
        entries: &'a [FileEntry],
        lane: Lane,
        only: Option<Kind>,
        one: bool,
        roots: &Roots,
        now: Instant,
    ) -> Plan<'a> {
        // A file is compared with a checksum on the clipboard on the quiet lane, and only for one item of a
        // size worth reading for it ([`HASH_CAP`]).
        let sums = match (self.copied(), one, lane) {
            (Some(copied), true, Lane::Quiet) => copied.sums_wanted(),
            _ => SumsWant::default(),
        };
        let mut plan = Plan::default();
        for entry in entries.iter().take(MOST_TO_LOOK_AT) {
            // The engine is asked by the path as text, so an item whose path isn't Unicode isn't asked about.
            let Some(path) = entry.path.to_str() else {
                continue;
            };
            if !roots.fixed(path) {
                continue;
            }
            let readable = !entry.dir && entry.size <= HASH_CAP;
            let mut want = self
                .cache
                .plan(entry, now, if readable { sums } else { SumsWant::default() });
            // Identical copies cost a question to the index service and a read of every candidate, so they are
            // looked for only when there is one item to say them about (a selected or hovered file), never for
            // each of a selection of two hundred.
            want = want.set(Kind::Twins, want.has(Kind::Twins) && one);
            want = want.set(Kind::Created, want.has(Kind::Created) && one && self.says_created);
            if lane == Lane::Now {
                // What the quiet lane was asked and hasn't answered yet is wanted now: asked again here, it
                // goes first. A run for now that is going on about the item has it all already.
                let quiet = self.pending(Lane::Quiet, &entry.path);
                // Checksums stay with the quiet lane, which goes on reading while the menu opens.
                plan.hashing |= !quiet.sums.is_empty();
                let overdue = self.cache.unanswered(entry, quiet.without_sums());
                let overdue = if self.pending(Lane::Now, &entry.path).is_empty() {
                    overdue
                } else {
                    Want::default()
                };
                let overdue = keep(overdue, only);
                if !overdue.is_empty() {
                    want = want.and(overdue);
                    plan.taken.push((path, overdue));
                }
            }
            let want = keep(want, only);
            if !want.is_empty() {
                plan.asks.push((entry, want));
            }
        }
        plan
    }

    /// Asks about what isn't known of `entries` on `lane`, only `only` when there is one; whether there was
    /// anything to ask.
    fn look(&mut self, entries: &[FileEntry], lane: Lane, only: Option<Kind>, cx: &mut Context<Self>) -> bool {
        let now = Instant::now();
        let Some(roots) = Self::roots(cx) else {
            return false;
        };
        let one = entries.len() == 1;
        // What to ask is worked out before the lane's run is stopped, so a second look at what that run is still
        // finding out asks nothing. A look with nothing to ask leaves the run alone, whatever it is about: there is
        // no new work for it to make way for, and a stopped walk starts again from the top.
        let mut plan = self.plan(entries, lane, only, one, &roots, now);
        if plan.asks.is_empty() {
            return false;
        }
        let dropped = self.stop(lane);
        // What the stop let go of is asked again: about these entries with the rest of this look, and about the
        // selection after it, as the selection is looked at only when it changes (the status bar waits for the
        // selected folders' sizes). A look for now asks about its own entries alone, and leaves the selection to a
        // quiet look once its run has started.
        if !dropped.is_empty() {
            plan = self.plan(entries, lane, only, one, &roots, now);
        }
        let selection = if dropped.is_empty() {
            Vec::new()
        } else {
            Self::selection(cx)
        };
        let owed = left_unasked(&selection, &dropped, entries);
        let carried = match lane {
            Lane::Quiet => self.plan(&owed, lane, None, selection.len() == 1, &roots, now).asks,
            Lane::Now => Vec::new(),
        };
        // The quiet run's unanswered parts are being asked on the other lane now; if it was about nothing else,
        // it is ended, so a folder isn't walked twice. A look for one kind takes over only that kind, and the
        // quiet run goes on with the rest.
        if !plan.taken.is_empty() && !plan.hashing && only.is_none() && self.quiet_is_only_about(entries) {
            self.stop(Lane::Quiet);
        }
        self.hand_over(&plan.taken);
        let mut asks = Vec::new();
        for (entry, want) in plan.asks.into_iter().chain(carried) {
            self.cache.asking(entry, want, now);
            asks.push(Ask {
                // Only paths that are Unicode are planned, so the text is the whole path.
                path: into_text(entry.path.clone()),
                dir: entry.dir,
                size: entry.size,
                want,
            });
        }
        let run = Run {
            stop: Arc::new(AtomicBool::new(false)),
            done: Arc::new(AtomicBool::new(false)),
            asked: asks.iter().map(|ask| (ask.path.clone(), ask.want)).collect(),
        };
        let receiver = (self.sources.probe)(asks, lane, run.stop.clone());
        let (stop, done) = (run.stop.clone(), run.done.clone());
        match lane {
            Lane::Quiet => self.quiet = Some(run),
            Lane::Now => self.now = Some(run),
        }
        // One task per run: answers that arrive together are applied together, and the views hear of them once.
        // Nothing waits between batches: an answer is kept the moment it arrives, and only the views' notice is
        // held to a frame ([`Aware::noticed`]).
        cx.spawn(async move |this, cx| {
            while let Ok(first) = receiver.recv().await {
                let mut batch = vec![first];
                while let Ok(more) = receiver.try_recv() {
                    batch.push(more);
                }
                if stop.load(Ordering::SeqCst) {
                    return;
                }
                let applied = this.update(cx, |this, cx| this.apply(batch, cx));
                if applied.is_err() {
                    return;
                }
            }
            done.store(true, Ordering::SeqCst);
            // What never answered never will: whoever waits for it can stop.
            this.update(cx, |_, cx| cx.emit(Answered)).ok();
        })
        .detach();
        if lane == Lane::Now && !owed.is_empty() {
            self.look_ahead(&selection, cx);
        }
        true
    }

    /// Keeps a batch of answers, and tells the views when any of them was kept ([`model::Cache::take`]).
    fn apply(&mut self, batch: Vec<Answer>, cx: &mut Context<Self>) {
        let mut any = false;
        let mut matched_sum = false;
        for answer in batch {
            if let (Some(copied), glint_model::aware::Part::Sums(sums)) = (self.copied(), &answer.part)
                && matches!(
                    glint_model::aware::verdict(sums, copied),
                    Some(glint_model::aware::Verdict::Match(_))
                )
            {
                matched_sum = true;
            }
            any |= self.cache.take(&answer.path, answer.part);
        }
        if matched_sum {
            let enabled = try_settings(cx).is_none_or(|s| s.app.haptics);
            crate::platform::haptics::trigger(crate::platform::haptics::HapticCue::ChecksumMatch, enabled);
        }
        if any {
            self.noticed(cx);
            cx.emit(Answered);
        }
    }

    /// Tells the views answers were kept: at once when the last notice is a frame old or more, otherwise at the
    /// end of that frame, once for everything that came in meanwhile. The frame is timed by the executor's clock,
    /// which a test moves itself.
    fn noticed(&mut self, cx: &mut Context<Self>) {
        if self.notice_owed.is_some() {
            return;
        }
        let now = cx.background_executor().now();
        let since = self.noticed_at.map(|at| now.saturating_duration_since(at));
        match since {
            Some(since) if since < FRAME => {
                let wait = FRAME.saturating_sub(since);
                self.notice_owed = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(wait).await;
                    this.update(cx, |this, cx| {
                        this.notice_owed = None;
                        this.noticed_at = Some(cx.background_executor().now());
                        cx.notify();
                    })
                    .ok();
                }));
            }
            _ => {
                self.noticed_at = Some(now);
                cx.notify();
            }
        }
    }

    /// The selection of the active tab changed: look at it once it has stayed the same for a moment.
    fn on_explorer(&mut self, event: &ExplorerEvent, cx: &mut Context<Self>) {
        let ExplorerEvent::SelectionChanged(tab) = event else {
            return;
        };
        let Some(explorer) = explorer::try_explorer(cx) else {
            return;
        };
        if explorer.read(cx).active_tab_id() != *tab {
            return;
        }
        self.settle = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SELECTION_SETTLES).await;
            this.update(cx, Aware::look_at_selection).ok();
        }));
    }

    /// Looks ahead at what the active tab has selected: from one item to [`MOST_TO_LOOK_AT`] of them.
    fn look_at_selection(&mut self, cx: &mut Context<Self>) {
        let entries = Self::selection(cx);
        if !entries.is_empty() {
            self.look_ahead(&entries, cx);
        }
    }

    /// What the active tab has selected, when that is from one item to [`MOST_TO_LOOK_AT`] of them; nothing
    /// otherwise.
    fn selection(cx: &App) -> Vec<FileEntry> {
        let Some(explorer) = explorer::try_explorer(cx) else {
            return Vec::new();
        };
        let explorer = explorer.read(cx);
        let Some(tab) = explorer.active_tab() else {
            return Vec::new();
        };
        let chosen = tab.selection.len();
        if chosen == 0 || chosen > MOST_TO_LOOK_AT {
            return Vec::new();
        }
        tab.rows.chosen(&tab.selection).into_iter().cloned().collect()
    }

    /// The folder watcher reported a change.
    fn on_core(&mut self, event: &CoreEvent, cx: &mut Context<Self>) {
        let CoreEvent::DirChanged(folder) = event else {
            return;
        };
        self.pulses.beat(folder, Instant::now());
        // The watcher names folders by their text.
        let shown = explorer::try_explorer(cx).and_then(|explorer| {
            explorer
                .read(cx)
                .active_tab()
                .map(|tab| pulse::key(&tab.location.text()))
        });
        if shown.is_some_and(|shown| shown == pulse::key(folder)) {
            cx.notify();
            // "Changing now" has to go away by itself when the changes stop.
            self.changing_ends = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(CHANGING_ENDS).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            }));
        }
    }
}

/// The pointer came to rest on `entry` (a row of the list, a tile of the grid): once it has stayed
/// [`RESTS_FOR`], what isn't known about the item is found out, quietly, so its menu opens knowing it. The view
/// keeps the task while the pointer stays and drops it when it leaves, which asks nothing. None when the app has
/// no entity.
pub fn rest_on(entry: FileEntry, cx: &mut App) -> Option<Task<()>> {
    let aware = try_shared(cx)?;
    Some(cx.spawn(async move |cx| {
        cx.background_executor().timer(RESTS_FOR).await;
        aware.update(cx, |aware, cx| aware.look_ahead(std::slice::from_ref(&entry), cx));
    }))
}
