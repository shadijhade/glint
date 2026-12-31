//! Thumbnails for the grid view (and the list's icons), from Windows' own thumbnail cache: the one Explorer fills, read
//! through `IShellItemImageFactory`. Only what's on screen is asked for, and it's answered in two steps, so a slow file
//! never holds up a fast one:
//!
//! 1. Lookups: the thumbnail as Windows has it cached (`SIIGBF_INCACHEONLY`), about a millisecond each.
//! 2. Making: for those Windows hasn't seen yet (or has only at a smaller size), the file type's thumbnail handler
//!    decodes the file (20–35 ms for a photo), on lower-priority threads; Windows caches the result for next time.
//!
//! All of a large photo has to be read for that, which takes a hard disk a tenth of a second. So the small picture that its
//! camera saved at its beginning is shown between the two ([`Ask::early`]), and those of all photos on the screen are
//! read before the first whole one.
//!
//! All of it runs on worker threads of their own (each a COM apartment), never on the UI thread or the async runtime. An EPS
//! drawing without a picture in it is drawn by stet, if it is installed ([`crate::postscript`]): a few more threads wait
//! for that, so that nothing else does.
//!
//! A program or a shortcut is shown by its own icon, which is read from the file that has it, on the same threads.
//!
//! Requests wait in their tab's lane and are dropped when that tab scrolls them out of view or moves on.

use crate::host::State;
use crate::host::async_runtime::{JoinError, Sender, channel, spawn_blocking};
use crate::host::ipc::Channel;
use glint_model::file_types;
use glint_model::grid::LARGEST_THUMB;
use glint_model::num::nearest_f32;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::ffi::OsStr;
use std::num::NonZero;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Once, PoisonError};
use std::time::Instant;

/// Where a thumbnail came from: Glint's memory of it, Windows' cache, or made from the file just now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThumbFrom {
    /// Kept in Glint's own memory.
    Memory,
    /// Read from Windows' thumbnail cache, or from what is kept of a plugin's.
    Cache,
    /// Made from the file by the shell's handler or a plugin.
    Made,
}

/// What stands for a file in the place of its type's picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shows {
    /// A picture of what is in it.
    #[default]
    Contents,
    /// Its own icon (a program's, a shortcut's). It is smaller than was asked: [`glint_model::grid::icon_size`] at the
    /// most.
    Icon,
    /// The folder a shortcut leads to. It has no pixels, since the window draws folders itself.
    Folder,
}

/// A thumbnail as asked for: its pixels, or that the file has none.
#[derive(Clone, Debug)]
pub struct Thumbnail {
    /// The picture; None when the file has none.
    pub pixels: Option<Arc<Pixels>>,
    /// What it is a picture of.
    pub shows: Shows,
    /// Whether it stays so while the file is as it is. Without a picture, the file may have none yet (an online-only file, a
    /// handler that timed out). One that a plugin has drawn can have other files in it too.
    pub lasting: bool,
    /// Where it came from.
    pub from: ThumbFrom,
    /// Milliseconds the shell spent on it.
    pub ms: f32,
}

/// Why a request got no answer.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The request was dropped.
    #[error("{}", crate::cancel::CANCELLED)]
    Cancelled,
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Thumbnails kept here once made: about 800 tiles' worth at the grid's medium size, some ten screenfuls, and 30 at its
/// biggest, some three. The UI keeps the latest ones too, and Windows' cache has them all a few milliseconds away, so
/// one that nobody asks for any more goes ([`let_go_unused`]).
const MEMORY_BUDGET: usize = 32 << 20;

/// The sizes Windows' thumbnail cache keeps thumbnails at (`thumbcache_16.db` … `thumbcache_2560.db`).
const CACHE_SIZES: [u32; 9] = [16, 32, 48, 96, 256, 768, 1280, 1920, 2560];

/// Whether a lookup's answer is a smaller size Windows has cached in place of the one asked for. It
/// answers from whichever size it has, the list's 32 px icon for a tile, say, and those come at exactly
/// their cache size, so a picture that's small itself (it comes at its own size) isn't taken for one.
fn from_smaller_size(width: u32, height: u32, asked: u32) -> bool {
    let long = width.max(height);
    long < asked && CACHE_SIZES.contains(&long)
}

/// A thumbnail of a file as it is now (a changed file gets a new one), at one size.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct Key {
    /// Lowercase: Windows paths ignore case.
    path: String,
    size: u32,
    modified: i64,
    bytes: u64,
}

impl Key {
    /// The key of a request for `path` at `size` (16 pixels to `LARGEST_THUMB`), as the file is: `modified` and `bytes`
    /// as its listing gives them, exactly.
    fn of(path: &str, size: u32, modified: i64, bytes: u64) -> Key {
        Key {
            path: path.to_lowercase(),
            size: size.clamp(16, LARGEST_THUMB),
            modified,
            bytes,
        }
    }
}

/// An answer: the pixels, or that the file has none.
#[derive(Debug)]
struct Thumb {
    pixels: Option<Arc<Pixels>>,
    shows: Shows,
    /// For none: that the file has none for good, rather than none yet (an online-only file Windows
    /// has no thumbnail of, or a handler that timed out): only those are remembered.
    lasting: bool,
    source: ThumbFrom,
    /// Milliseconds the shell spent on it.
    ms: f32,
}

impl Thumb {
    fn none(lasting: bool) -> Arc<Thumb> {
        Arc::new(Thumb {
            pixels: None,
            shows: Shows::Contents,
            lasting,
            source: ThumbFrom::Cache,
            ms: 0.0,
        })
    }

    fn found(pixels: Pixels, source: ThumbFrom, ms: f32) -> Thumb {
        Thumb {
            pixels: Some(Arc::new(pixels)),
            shows: Shows::Contents,
            lasting: true,
            source,
            ms,
        }
    }

    /// The answer, saying where it came from this time.
    fn answer(&self, from: ThumbFrom) -> Thumbnail {
        Thumbnail {
            pixels: self.pixels.clone(),
            shows: self.shows,
            lasting: self.lasting,
            from,
            ms: self.ms,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Lookup,
    /// The small picture in a photo is read, for those who wait to see it until the thumbnail is made.
    Glance,
    Make,
    /// Only stet can draw it.
    Draw,
}

/// Whether a worker has a job, and how it counts against `Queue::ahead_cap`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Run {
    Idle,
    Running,
    /// A worker is making it as a prefetch (counted against `Queue::ahead_cap`).
    MakingAhead,
}

/// Someone waiting for a thumbnail: a tab, which can drop the requests it no longer needs.
struct Waiter<R> {
    lane: String,
    /// The UI numbers its requests, so dropping the old ones never drops one made since.
    seq: u32,
    /// A prefetch: asked for ahead of need, served last (see [`Queue::next`]).
    ahead: bool,
    /// The small picture in the photo is still to be shown to it first. Never a prefetch.
    glances: bool,
    reply: R,
}

/// Where the thumbnail of a video is made.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Place {
    /// In the process that Windows has for thumbnail handlers.
    Apart,
    /// In this one, by a codec pack's handler.
    Here,
}

/// How many videos' thumbnails are being made in a [`Place`], and how many may be at once ([`videos_at_once`]).
#[derive(Clone, Copy, Debug)]
struct Turns {
    taken: usize,
    most: usize,
}

struct Job<R> {
    path: String,
    size: u32,
    /// Every waiter's file is online-only: making a thumbnail would download it, so only Windows'
    /// cache is asked.
    cached_only: bool,
    phase: Phase,
    run: Run,
    /// Only prefetches wait for it: it is in a lane behind the real ones, until someone really asks.
    ahead: bool,
    waiters: Vec<Waiter<R>>,
    /// The smaller one Windows has cached or the photo has in it, while a thumbnail at the size asked is made: the answer if
    /// that fails.
    smaller: Option<Arc<Thumb>>,
    /// Where it is made, if it is a video's. Only a few of them are at once.
    video: Option<Place>,
}

/// What a worker found.
#[derive(Debug)]
pub(crate) enum Outcome {
    Found {
        pixels: Pixels,
        ms: f32,
    },
    /// The file's own icon (only from making it), or its type's.
    Icon {
        pixels: Pixels,
        ms: f32,
    },
    /// A shortcut to a folder (only from making it).
    Folder,
    /// Windows doesn't have it cached (only from a lookup).
    NotCached,
    /// Windows has it cached only at a smaller size (only from a lookup; see `from_smaller_size`).
    Smaller {
        pixels: Pixels,
        ms: f32,
    },
    /// No thumbnail; `lasting` unless it may work next time (a timeout, a busy surrogate).
    Nothing {
        lasting: bool,
    },
    /// The file has no picture in it, and stet can draw one (only from making it).
    Undrawn,
    /// The same, and stet isn't installed.
    NeedsStet,
    /// Nobody waited for the drawing any more (only from drawing it).
    Stopped,
}

/// The next thing for a worker to do.
#[derive(Debug, PartialEq)]
struct Task {
    key: Key,
    path: String,
    size: u32,
    phase: Phase,
    is_video: bool,
}

impl Task {
    /// The job of `key` for a worker.
    fn of<R>(key: Key, job: &Job<R>) -> Self {
        Task {
            path: job.path.clone(),
            size: job.size,
            key,
            phase: job.phase,
            is_video: job.video.is_some(),
        }
    }
}

/// Thumbnails kept in memory, the least recently used dropped first once over budget.
struct Memory {
    map: HashMap<Key, (Arc<Thumb>, u64)>,
    order: BTreeMap<u64, Key>,
    tick: u64,
    /// `tick` as it was when [`Memory::let_go_unused`] last ran.
    rested: u64,
    bytes: usize,
    budget: usize,
}

impl Memory {
    fn new(budget: usize) -> Self {
        Memory {
            map: HashMap::new(),
            order: BTreeMap::new(),
            tick: 0,
            rested: 0,
            bytes: 0,
            budget,
        }
    }

    fn cost(thumb: &Thumb) -> usize {
        thumb.pixels.as_ref().map_or(0, |pixels| pixels.bgra.len()) + 128
    }

    fn get(&mut self, key: &Key) -> Option<Arc<Thumb>> {
        let (thumb, tick) = self.map.get_mut(key)?;
        self.order.remove(tick);
        self.tick += 1;
        *tick = self.tick;
        self.order.insert(self.tick, key.clone());
        Some(thumb.clone())
    }

    fn put(&mut self, key: Key, thumb: Arc<Thumb>) {
        self.tick += 1;
        self.bytes += Self::cost(&thumb);
        if let Some((old, tick)) = self.map.insert(key.clone(), (thumb, self.tick)) {
            self.bytes -= Self::cost(&old);
            self.order.remove(&tick);
        }
        self.order.insert(self.tick, key);
        while self.bytes > self.budget {
            let Some((_, oldest)) = self.order.pop_first() else {
                break;
            };
            if let Some((gone, _)) = self.map.remove(&oldest) {
                self.bytes -= Self::cost(&gone);
            }
        }
    }

    /// Takes out what was neither put nor got since the call before this one. Called every so often, it leaves each
    /// thumbnail here for one to two of those waits after its last use.
    fn let_go_unused(&mut self) -> Vec<Arc<Thumb>> {
        let before = std::mem::replace(&mut self.rested, self.tick);
        let mut gone = Vec::new();
        while let Some(oldest) = self.order.first_entry().filter(|oldest| *oldest.key() <= before) {
            if let Some((thumb, _)) = self.map.remove(&oldest.remove()) {
                self.bytes -= Self::cost(&thumb);
                gone.push(thumb);
            }
        }
        gone
    }
}

/// The requests waiting or being worked on, and the thumbnails made. `R` is how a waiter is answered.
struct Queue<R> {
    jobs: HashMap<Key, Job<R>>,
    lookups: VecDeque<Key>,
    /// The photos in which the small picture is read next. Nothing is read of one ahead of need.
    glances: VecDeque<Key>,
    makes: VecDeque<Key>,
    /// The prefetch lane: lookups, then makes, behind everything above.
    ahead_lookups: VecDeque<Key>,
    ahead_makes: VecDeque<Key>,
    /// What stet is to draw. Nothing is drawn ahead of need.
    draws: VecDeque<Key>,
    /// How many prefetches are being made at once at the most, so that real requests find a free thread.
    ahead_cap: usize,
    ahead_making: usize,
    /// The videos' that are made apart, and here.
    video_turns: [Turns; 2],
    memory: Memory,
}

impl<R> Queue<R> {
    fn new(budget: usize) -> Self {
        Queue {
            jobs: HashMap::new(),
            lookups: VecDeque::new(),
            glances: VecDeque::new(),
            makes: VecDeque::new(),
            ahead_lookups: VecDeque::new(),
            ahead_makes: VecDeque::new(),
            draws: VecDeque::new(),
            ahead_cap: 1,
            ahead_making: 0,
            video_turns: [Turns { taken: 0, most: 1 }; 2],
            memory: Memory::new(budget),
        }
    }

    /// Adds a waiter for `key`: to the job for it if there's one (several panes can show one
    /// folder), otherwise as a new lookup (in the prefetch lane for a prefetch). A real request for a
    /// job that only prefetches wait for promotes it to the real lanes. One that is to see the small picture in a photo
    /// has that read first, unless a worker has the photo already.
    fn want(&mut self, key: Key, path: String, cached_only: bool, waiter: Waiter<R>) {
        if let Some(job) = self.jobs.get_mut(&key) {
            job.cached_only &= cached_only;
            let is_promoted = job.ahead && !waiter.ahead;
            job.ahead &= waiter.ahead;
            if job.run == Run::Idle {
                let glances = waiter.glances && job.phase == Phase::Make;
                if glances {
                    job.phase = Phase::Glance;
                }
                if glances || is_promoted {
                    match job.phase {
                        Phase::Lookup => self.lookups.push_back(key),
                        Phase::Glance => self.glances.push_back(key),
                        Phase::Make => self.makes.push_back(key),
                        Phase::Draw => self.draws.push_back(key),
                    }
                }
            }
            job.waiters.push(waiter);
            return;
        }
        let size = key.size;
        let ahead = waiter.ahead;
        let extension = Path::new(&path).extension().and_then(OsStr::to_str).unwrap_or_default();
        let is_video = file_types::is_video(&extension.to_ascii_lowercase(), key.bytes);
        if ahead {
            self.ahead_lookups.push_back(key.clone());
        } else {
            self.lookups.push_back(key.clone());
        }
        self.jobs.insert(
            key,
            Job {
                path,
                size,
                cached_only,
                phase: Phase::Lookup,
                run: Run::Idle,
                ahead,
                waiters: vec![waiter],
                smaller: None,
                video: is_video.then_some(Place::Apart),
            },
        );
    }

    /// The video of `key` is one that a handler in this process makes the thumbnail of.
    fn is_made_here(&mut self, key: &Key) {
        if let Some(job) = self.jobs.get_mut(key) {
            job.video = Some(Place::Here);
        }
    }

    /// Takes out the oldest thumbnail to make, or to make ahead of need. While as many videos' are being made as may be at
    /// once, the others' keep their places, and what comes after them goes first.
    fn take_one_to_make(&mut self, ahead: bool) -> Option<Key> {
        let lane = if ahead { &mut self.ahead_makes } else { &mut self.makes };
        let has_a_turn = |key| {
            let video = self.jobs.get(key).and_then(|job| job.video);
            let turns = video.map(|place| self.video_turns[place as usize]);
            turns.is_none_or(|turns| turns.taken < turns.most)
        };
        let at = lane.iter().position(has_a_turn)?;
        lane.remove(at)
    }

    /// The oldest lookup, or else the oldest photo with a small picture to read, or for a thread that makes thumbnails
    /// (`makes`), the oldest one to make once none of these waits; prefetches come after all of those (lookups first),
    /// and no more than `ahead_cap` of them are made at once. Requests dropped meanwhile are skipped.
    fn next(&mut self, makes: bool) -> Option<Task> {
        loop {
            let may_make_ahead = makes && self.ahead_making < self.ahead_cap;
            let (key, phase, ahead) = self
                .lookups
                .pop_front()
                .map(|key| (key, Phase::Lookup, false))
                .or_else(|| self.glances.pop_front().map(|key| (key, Phase::Glance, false)))
                .or_else(|| {
                    makes
                        .then(|| self.take_one_to_make(false))
                        .flatten()
                        .map(|key| (key, Phase::Make, false))
                })
                .or_else(|| self.ahead_lookups.pop_front().map(|key| (key, Phase::Lookup, true)))
                .or_else(|| {
                    may_make_ahead
                        .then(|| self.take_one_to_make(true))
                        .flatten()
                        .map(|key| (key, Phase::Make, true))
                })?;
            if let Some(job) = self
                .jobs
                .get_mut(&key)
                .filter(|job| job.run == Run::Idle && job.phase == phase && job.ahead == ahead)
            {
                job.run = if ahead && phase == Phase::Make {
                    self.ahead_making += 1;
                    Run::MakingAhead
                } else {
                    Run::Running
                };
                if let Some(place) = job.video.filter(|_| phase == Phase::Make) {
                    self.video_turns[place as usize].taken += 1;
                }
                return Some(Task::of(key, job));
            }
        }
    }

    /// The oldest drawing for stet. Requests dropped meanwhile are skipped.
    fn next_drawing(&mut self) -> Option<Task> {
        loop {
            let key = self.draws.pop_front()?;
            if let Some(job) = self
                .jobs
                .get_mut(&key)
                .filter(|job| job.run == Run::Idle && job.phase == Phase::Draw)
            {
                job.run = Run::Running;
                return Some(Task::of(key, job));
            }
        }
    }

    /// Whether `key` is on the screen: a request waits for it that isn't a prefetch.
    fn is_wanted(&self, key: &Key) -> bool {
        self.jobs
            .get(key)
            .is_some_and(|job| job.waiters.iter().any(|waiter| !waiter.ahead))
    }

    /// Records that the `small` picture in the photo of `key` was read, or that there is none. The photo goes on to be made.
    /// Returns who gets to see it.
    fn has_glanced(&mut self, key: &Key, small: Option<&Arc<Thumb>>) -> Vec<R>
    where
        R: Clone,
    {
        let Some(job) = self.jobs.get_mut(key) else {
            return Vec::new();
        };
        if job.waiters.is_empty() {
            self.jobs.remove(key);
            return Vec::new();
        }
        (job.run, job.phase) = (Run::Idle, Phase::Make);
        job.smaller = job.smaller.take().or_else(|| small.cloned());
        self.makes.push_back(key.clone());
        let glancing = job.waiters.iter_mut().filter(|waiter| waiter.glances);
        let shown = glancing.map(|waiter| {
            waiter.glances = false;
            waiter.reply.clone()
        });
        shown.collect()
    }

    /// Records what a worker found for `key`. Returns the answer and who gets it, or None when the job
    /// goes on to be made or drawn (or nobody waits any more).
    fn finish(&mut self, key: &Key, outcome: Outcome) -> Option<(Arc<Thumb>, Vec<R>)> {
        let wanted = self.is_wanted(key);
        let job = self.jobs.get_mut(key)?;
        if std::mem::replace(&mut job.run, Run::Idle) == Run::MakingAhead {
            self.ahead_making = self.ahead_making.saturating_sub(1);
        }
        if let Some(place) = job.video.filter(|_| job.phase == Phase::Make) {
            let turns = &mut self.video_turns[place as usize];
            turns.taken = turns.taken.saturating_sub(1);
        }
        if matches!(outcome, Outcome::NotCached | Outcome::Smaller { .. })
            && !job.cached_only
            && !job.waiters.is_empty()
        {
            if let Outcome::Smaller { pixels, ms } = outcome {
                job.smaller = Some(Arc::new(Thumb::found(pixels, ThumbFrom::Cache, ms)));
            }
            let lane;
            (job.phase, lane) = if job.waiters.iter().any(|waiter| waiter.glances) {
                (Phase::Glance, &mut self.glances)
            } else if job.ahead {
                (Phase::Make, &mut self.ahead_makes)
            } else {
                (Phase::Make, &mut self.makes)
            };
            lane.push_back(key.clone());
            return None;
        }
        // A drawing stopped for want of anyone waiting may be asked for again by now.
        if wanted && matches!(outcome, Outcome::Undrawn | Outcome::Stopped) {
            job.phase = Phase::Draw;
            self.draws.push_back(key.clone());
            return None;
        }
        let thumb = match outcome {
            Outcome::Found { pixels, ms } => {
                let source = if job.phase == Phase::Lookup {
                    ThumbFrom::Cache
                } else {
                    ThumbFrom::Made
                };
                let thumb = Arc::new(Thumb::found(pixels, source, ms));
                self.memory.put(key.clone(), thumb.clone());
                thumb
            }
            Outcome::Icon { pixels, ms } => {
                let thumb = Arc::new(Thumb {
                    shows: Shows::Icon,
                    ..Thumb::found(pixels, ThumbFrom::Made, ms)
                });
                self.memory.put(key.clone(), thumb.clone());
                thumb
            }
            Outcome::Folder => {
                let thumb = Arc::new(Thumb {
                    pixels: None,
                    shows: Shows::Folder,
                    lasting: true,
                    source: ThumbFrom::Made,
                    ms: 0.0,
                });
                self.memory.put(key.clone(), thumb.clone());
                thumb
            }
            // Online-only files stay as they are until Windows has a thumbnail of them (making one would
            // download the file), at whatever size it has; that's not kept for once they're downloaded.
            Outcome::Smaller { pixels, ms } => Arc::new(Thumb::found(pixels, ThumbFrom::Cache, ms)),
            Outcome::NotCached => Thumb::none(false),
            // Nothing is drawn for a prefetch: it is asked for again once it is shown.
            Outcome::Undrawn | Outcome::Stopped => job.smaller.take().unwrap_or_else(|| Thumb::none(false)),
            // That isn't remembered, for the file to be looked at again when stet is there.
            Outcome::NeedsStet => job.smaller.take().unwrap_or_else(|| Thumb::none(true)),
            // Making a bigger one failed: the smaller one there is will do (kept unless it may work later).
            Outcome::Nothing { lasting } => {
                let thumb = job.smaller.take().unwrap_or_else(|| Thumb::none(lasting));
                if lasting {
                    self.memory.put(key.clone(), thumb.clone());
                }
                thumb
            }
        };
        let job = self.jobs.remove(key)?;
        Some((thumb, job.waiters.into_iter().map(|w| w.reply).collect()))
    }

    /// Drops the waits of `lane` for `paths` (lowercase; all of its waits when None), up to request
    /// number `up_to`. Jobs nobody waits for any more go, unless a worker has them already (they're
    /// finished and kept for next time). Returns the replies dropped.
    fn cancel(&mut self, lane: &str, paths: Option<&HashSet<String>>, up_to: u32) -> Vec<R> {
        let mut dropped = Vec::new();
        self.jobs.retain(|key, job| {
            if paths.is_some_and(|p| !p.contains(&key.path)) {
                return true;
            }
            let mut kept = Vec::with_capacity(job.waiters.len());
            for waiter in job.waiters.drain(..) {
                if waiter.lane == lane && waiter.seq <= up_to {
                    dropped.push(waiter.reply);
                } else {
                    kept.push(waiter);
                }
            }
            job.waiters = kept;
            job.run != Run::Idle || !job.waiters.is_empty()
        });
        dropped
    }

    /// Drops the prefetches of `lane`: what it asked for ahead of need and no longer wants (it scrolled
    /// back, or its folder changed). Real requests, its own or others', stay. Returns the replies dropped.
    fn cancel_ahead(&mut self, lane: &str) -> Vec<R> {
        let mut dropped = Vec::new();
        self.jobs.retain(|_, job| {
            if !job.waiters.iter().any(|w| w.ahead && w.lane == lane) {
                return true;
            }
            let mut kept = Vec::with_capacity(job.waiters.len());
            for waiter in job.waiters.drain(..) {
                if waiter.ahead && waiter.lane == lane {
                    dropped.push(waiter.reply);
                } else {
                    kept.push(waiter);
                }
            }
            job.waiters = kept;
            job.run != Run::Idle || !job.waiters.is_empty()
        });
        dropped
    }
}

/// Where the answer to a request goes.
#[derive(Clone)]
struct Reply {
    thumb: Sender<Arc<Thumb>>,
    /// Where the small picture in a photo goes before that.
    early: Option<Channel<Thumbnail>>,
}

struct Shared {
    queue: Mutex<Queue<Reply>>,
    work: Condvar,
    /// Dedicated condvar for thumbnail maker threads so Lookup -> Make transitions don't wake lookup threads.
    makers: Condvar,
    started: Once,
    /// Wakes the threads that wait for stet.
    drawers: Condvar,
    drawers_started: Once,
}

/// The thumbnail service: its queue, memory and worker threads.
pub struct Thumbs(Arc<Shared>);

impl std::fmt::Debug for Thumbs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Thumbs").finish_non_exhaustive()
    }
}

impl Default for Thumbs {
    fn default() -> Self {
        let mut queue = Queue::new(MEMORY_BUDGET);
        // Prefetches take half the threads that make thumbnails at the most.
        queue.ahead_cap = (workers().1 / 2).max(1);
        for place in [Place::Apart, Place::Here] {
            queue.video_turns[place as usize].most = videos_at_once(place, cores());
        }
        Thumbs(Arc::new(Shared {
            queue: Mutex::new(queue),
            work: Condvar::new(),
            makers: Condvar::new(),
            started: Once::new(),
            drawers: Condvar::new(),
            drawers_started: Once::new(),
        }))
    }
}

impl Thumbs {
    /// Starts the worker threads a moment after the app opens (once its first folder is up), so the
    /// first thumbnails don't wait for the shell to load its thumbnail cache: about 50 ms, once.
    pub fn warm_up(&self) {
        let shared = self.0.clone();
        crate::named_thread("thumbs-warm-up", move || {
            std::thread::sleep(std::time::Duration::from_secs(1));
            start(&shared, true);
        });
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queue<Reply>> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Threads that only look thumbnails up (always free for the next screenful), and threads that make
/// them, at lower priority, and look up too when there's nothing to make.
fn workers() -> (usize, usize) {
    (2, (cores() / 2).clamp(2, 8))
}

/// How many videos' thumbnails are made at once in a `place`, on a PC with so many `cores`. Windows makes them one after the
/// other in its process for them, and gives some up of more than three that wait there. A codec pack's handler has threads
/// for all of the cores for each video and some hundred megabytes, but it waits for most of the time: four are made in two
/// thirds of the time that two at once take, and more are hardly sooner.
fn videos_at_once(place: Place, cores: usize) -> usize {
    match place {
        Place::Apart => (cores / 8).clamp(1, 2),
        Place::Here => (cores / 4).clamp(1, 4),
    }
}

/// How many threads this PC runs at once.
fn cores() -> usize {
    std::thread::available_parallelism().map_or(4, NonZero::get)
}

/// Starts the threads, `ahead` of the first request or for it. Ahead of it there is time for one of them to make
/// lookups that nobody asked for ([`win::warm_up`]); a request is itself the first lookup, which is sooner than after
/// those.
fn start(shared: &Arc<Shared>, ahead: bool) {
    shared.started.call_once(|| {
        let (lookups, makers) = workers();
        for n in 0..lookups + makers {
            let shared = shared.clone();
            let makes_thumbs = n >= lookups;
            crate::spawn_or_note(&format!("thumbs-{n}"), move || {
                work(&shared, makes_thumbs, ahead && n == 0);
            });
        }
    });
}

/// Starts the threads that wait for stet, the first time there is a drawing for it: a few, as each has one running.
fn start_drawers(shared: &Arc<Shared>) {
    shared.drawers_started.call_once(|| {
        for n in 0..(cores() / 4).clamp(1, 4) {
            let shared = shared.clone();
            crate::spawn_or_note(&format!("thumbs-draw-{n}"), move || draw(&shared));
        }
    });
}

fn draw(shared: &Arc<Shared>) -> ! {
    let _ = glint_win::thread::below_normal_priority();
    loop {
        let task = {
            let mut queue = shared.lock();
            loop {
                if let Some(task) = queue.next_drawing() {
                    break task;
                }
                queue = shared.drawers.wait(queue).unwrap_or_else(PoisonError::into_inner);
            }
        };
        let is_wanted = || shared.lock().is_wanted(&task.key);
        settle(shared, &task.key, || {
            own::drawn(Path::new(&task.path), task.size, is_wanted)
        });
    }
}

/// Finds out what there is for `key` and tells those who wait for it, or leaves what is still to do to the threads that
/// can.
fn settle(shared: &Arc<Shared>, key: &Key, find: impl FnOnce() -> Outcome) {
    // A bug here mustn't take the thread down with its job left running (its tiles would wait for good).
    let outcome =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(find)).unwrap_or(Outcome::Nothing { lasting: false });
    let for_stet = matches!(outcome, Outcome::Undrawn | Outcome::Stopped);
    let answer = shared.lock().finish(key, outcome);
    match answer {
        Some((thumb, replies)) => {
            for reply in replies {
                let _ = reply.thumb.try_send(thumb.clone());
            }
        }
        None if for_stet => {
            start_drawers(shared);
            shared.drawers.notify_one();
        }
        // On to a single thread that makes thumbnails (never waking lookup-only threads).
        None => shared.makers.notify_one(),
    }
}

/// Reads the small picture in the photo of `task` for those who are to see it first, and leaves the photo to the threads that
/// make thumbnails.
fn glance(shared: &Shared, task: &Task) {
    let started = Instant::now();
    // As in `settle`, a bug here mustn't leave the job running for good.
    let read = std::panic::catch_unwind(|| jpeg::at_a_glance(Path::new(&task.path), task.size));
    let ms = nearest_f32(started.elapsed().as_secs_f64() * 1000.0);
    let small = read.ok().flatten();
    let small = small.map(|pixels| Arc::new(Thumb::found(pixels, ThumbFrom::Made, ms)));
    let replies = shared.lock().has_glanced(&task.key, small.as_ref());
    shared.makers.notify_one();
    if let Some(small) = small {
        for early in replies.into_iter().filter_map(|reply| reply.early) {
            let _ = early.send(small.answer(small.source));
        }
    }
}

fn work(shared: &Arc<Shared>, makes: bool, warms: bool) -> ! {
    win::init_thread(makes);
    if warms {
        win::warm_up();
    }
    loop {
        let task = {
            let mut queue = shared.lock();
            loop {
                if let Some(task) = queue.next(makes) {
                    break task;
                }
                let woken = if makes { &shared.makers } else { &shared.work };
                queue = woken.wait(queue).unwrap_or_else(PoisonError::into_inner);
            }
        };
        let path = Path::new(&task.path);
        let is_lookup = task.phase == Phase::Lookup;
        if is_lookup && task.is_video && win::makes_videos_here(path) {
            shared.lock().is_made_here(&task.key);
        }
        if task.phase == Phase::Glance {
            glance(shared, &task);
        } else {
            settle(shared, &task.key, || win::outcome(path, task.size, is_lookup));
        }
    }
}

/// One item's thumbnail at `size` device pixels (the UI asks for a few steps, so sizes are shared).
/// `modified` and `bytes` are the file's, from its listing, so a file
/// that changed isn't answered from memory. Waits in `lane` (the tab asking) as request `seq`, until
/// it's answered or dropped ([`Error::Cancelled`]).
///
/// # Errors
///
/// [`Error::Cancelled`] when the tab drops the request before it is answered.
pub async fn thumbnail(state: State<'_, Thumbs>, ask: Ask) -> Result<Thumbnail, Error> {
    request(state, ask, false).await
}

/// The same, as a prefetch: for what the grid will show once it scrolls on. It waits behind every real
/// request, is made on a few threads only, becomes a real request when the same thumbnail is asked for
/// with [`thumbnail`], and goes with [`cancel_prefetches`]. A file in an archive, which would cost a
/// copy, is left for when it is really shown (the answer is "none yet").
///
/// # Errors
///
/// [`Error::Cancelled`] when the tab drops the request before it is answered.
pub async fn thumbnail_ahead(state: State<'_, Thumbs>, ask: Ask) -> Result<Thumbnail, Error> {
    request(state, ask, true).await
}

/// What a tab asks for: a thumbnail of a file as it is (`modified`, `bytes`), at `size`.
#[derive(Debug)]
pub struct Ask {
    /// The file's path.
    pub path: String,
    /// The size to make, in pixels.
    pub size: u32,
    /// The file's last write time, in milliseconds since 1970. A changed value asks for a new thumbnail.
    pub modified: i64,
    /// The file's size in bytes. A changed value asks for a new thumbnail.
    pub bytes: u64,
    /// Answer from the caches only, without running a handler.
    pub cached_only: bool,
    /// The tab that asks. Its requests are queued and dropped together.
    pub lane: String,
    /// The request's number within `lane`.
    pub seq: u32,
    /// Where the small picture that a photo has in it goes, if the thumbnail has to be made: as large as that will be, to be
    /// shown until it is there. It is for photos that [`can_come_early`] tells, and not read for a prefetch.
    pub early: Option<Channel<Thumbnail>>,
}

/// Whether the file at `path`, with so many `bytes`, can be a photo whose small picture is worth showing while its thumbnail
/// of this `size` is made ([`Ask::early`]).
#[must_use]
pub fn can_come_early(path: &str, bytes: u64, size: u32) -> bool {
    /// A smaller photo is read as soon as its beginning.
    const LEAST: u64 = 1 << 20;
    /// Windows makes a smaller thumbnail of the same picture itself. In one that is more than four times as large as the
    /// 160 pixels that the picture has, it can't be told any more what it shows.
    const SIZES: std::ops::RangeInclusive<u32> = 97..=640;
    bytes >= LEAST && SIZES.contains(&size) && jpeg::is_called_one(Path::new(path))
}

/// Queues a thumbnail request and waits for its answer.
///
/// # Errors
///
/// [`Error::Cancelled`] when the tab drops the request before it is answered, or the task that opens an archive
/// fails.
async fn request(state: State<'_, Thumbs>, ask: Ask, ahead: bool) -> Result<Thumbnail, Error> {
    let Ask {
        path,
        size,
        modified,
        bytes,
        cached_only,
        lane,
        seq,
        early,
    } = ask;
    let key = Key::of(&path, size, modified, bytes);
    // A file in an archive: the thumbnail is made of a temp copy of it (extracted once, within a
    // budget); one that can't be extracted has none.
    if ahead && crate::archive::maybe_inside(&path) {
        return Ok(Thumb::none(false).answer(ThumbFrom::Cache));
    }
    // A file in an archive is drawn from a copy of it, unless it is shown by its type's icon; the check looks at the
    // disk, so it's made on a blocking thread, and only for a path whose names say it could be in one.
    let path = if crate::archive::maybe_inside(&path) {
        let asked = path.clone();
        let copied = move || {
            let needs_none = icon::of_type::is_shown_by(Path::new(&asked));
            if needs_none {
                None
            } else {
                crate::archive::thumbnail_source(&asked)
            }
        };
        match spawn_blocking(copied).await? {
            None => path,
            Some(Ok(copy)) => copy,
            Some(Err(_)) => return Ok(Thumb::none(true).answer(ThumbFrom::Cache)),
        }
    } else {
        path
    };
    let shared = &state.0;
    let mut answer = {
        let mut queue = shared.lock();
        if let Some(thumb) = queue.memory.get(&key) {
            return Ok(thumb.answer(ThumbFrom::Memory));
        }
        let (thumb, answer) = channel(1);
        queue.want(
            key,
            path,
            cached_only,
            Waiter {
                lane,
                seq,
                ahead,
                glances: early.is_some() && !ahead,
                reply: Reply { thumb, early },
            },
        );
        answer
    };
    start(shared, false);
    // Each request wakes a thread that only looks up and one that makes thumbnails, which looks up first
    // (`Queue::next`): a view asks for a screenful at once, and the two that only look up take it one after the other.
    shared.work.notify_one();
    shared.makers.notify_one();
    match answer.recv().await {
        Some(thumb) => Ok(thumb.answer(thumb.source)),
        None => Err(Error::Cancelled),
    }
}

/// Drops `lane`'s requests up to number `up_to` for `paths` (they scrolled out of view), or all of
/// them (its folder changed, or the tab closed).
pub fn cancel_thumbnails(state: &State<'_, Thumbs>, lane: &str, paths: Option<Vec<String>>, up_to: u32) {
    let paths: Option<HashSet<String>> = paths.map(|p| p.iter().map(|p| p.to_lowercase()).collect());
    // Dropping the replies answers their requests with `Error::Cancelled`.
    let dropped = state.0.lock().cancel(lane, paths.as_ref(), up_to);
    drop(dropped);
}

/// Drops the prefetches of `lane` (the grid scrolled the other way, or moved on), and only those.
pub fn cancel_prefetches(state: &State<'_, Thumbs>, lane: &str) {
    let dropped = state.0.lock().cancel_ahead(lane);
    drop(dropped);
}

/// Lets go of the thumbnails kept in memory that nobody asked for since the call before this one. The window calls it
/// every two minutes while it keeps pictures of its own: a folder left for four minutes costs no memory here, and
/// neither do the pictures the window keeps while it shows them.
pub fn let_go_unused(state: &State<'_, Thumbs>) {
    let gone = state.0.lock().memory.let_go_unused();
    // Freed once the lock is let go of.
    drop(gone);
}

/// The thumbnail that Windows has of the file at `path` already, at most `size` pixels on each side. Nothing is made.
pub(crate) fn kept(path: &Path, size: u32) -> Option<Pixels> {
    win::kept(path, size)
}

/// A thumbnail's pixels: top-down rows of straight-alpha BGRA, as the window draws them.
#[derive(Clone, PartialEq, Eq)]
pub struct Pixels {
    /// The width in pixels.
    pub width: u32,
    /// The height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes, the first row at the top.
    pub bgra: Vec<u8>,
}

impl std::fmt::Debug for Pixels {
    /// The size, not every byte.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Pixels({} x {}, {} bytes)", self.width, self.height, self.bgra.len())
    }
}

/// The shell hands out premultiplied alpha (what `AlphaBlend` wants), and some thumbnails, JPEGs' among
/// them, with alpha 0 everywhere. Turns either into what a browser shows: straight alpha, opaque when
/// the bitmap has no alpha at all.
pub fn straighten_alpha(bgra: &mut [u8]) {
    let pixels = bgra.as_chunks_mut::<4>().0;
    if pixels.iter().all(|p| p[3] == 0) {
        for p in &mut *pixels {
            p[3] = 255;
        }
        return;
    }
    // Premultiplied colors never exceed their alpha; a bitmap where one does has straight alpha already.
    if pixels.iter().any(|p| p[0] > p[3] || p[1] > p[3] || p[2] > p[3]) {
        return;
    }
    for p in pixels.iter_mut() {
        let a = u32::from(p[3]);
        if a != 0 && a != 255 {
            for c in &mut p[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

mod icon;
mod jpeg;
mod own;
mod reading;
pub use icon::of_folder::{FolderIcon, giving as folder_icon, icon_of_folders};
pub use icon::of_type::icon_of_type;
pub use icon::{icon_of_program, pointer};
pub(crate) use own::{decoded_png, postscript, smaller};
pub(crate) mod win;

#[cfg(test)]
mod tests;
