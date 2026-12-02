//! Thumbnails for the grid view (and the list's icons), from Windows' own thumbnail cache: the one
//! Explorer fills, read through `IShellItemImageFactory`. Only what's on screen is asked for, and it's
//! answered in two steps, so a slow file never holds up a fast one:
//!
//! 1. Lookups: the thumbnail as Windows has it cached (`SIIGBF_INCACHEONLY`), about a millisecond each.
//! 2. Making: for those Windows hasn't seen yet (or has only at a smaller size), the file type's
//!    thumbnail handler decodes the file (20–35 ms for a photo), on lower-priority threads; Windows
//!    caches the result for next time.
//!
//! A third, lowest lane serves prefetches: what the grid asks for one screenful ahead of where it is
//! scrolling. It is served only when no lookup and no make waits, a prefetch is promoted to a real request
//! when the same thumbnail is then asked for, and a tab can drop its prefetches (scroll reversed).
//!
//! Both run on worker threads of their own (each a COM apartment), never on the UI thread or the async
//! runtime. Requests wait in their tab's lane and are dropped when that tab scrolls them out of view or
//! moves on, and every thumbnail goes back as its pixels, kept in memory here too (shared, not copied).

use crate::host::State;
use crate::host::async_runtime::{JoinError, Sender, channel, spawn_blocking};
use glint_model::num::{saturating_i64, saturating_u64};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::num::NonZero;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Once, PoisonError};

/// Where a thumbnail came from: Glint's memory of it, Windows' cache, or made from the file just now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThumbFrom {
    Memory,
    Cache,
    Made,
}

/// A thumbnail as asked for: its pixels, or that the file has none.
#[derive(Clone, Debug)]
pub struct Thumbnail {
    /// The picture; None when the file has none.
    pub pixels: Option<Arc<Pixels>>,
    /// For none: the file has none for good, rather than none yet (an online-only file, a handler that timed out).
    pub lasting: bool,
    pub from: ThumbFrom,
    /// Milliseconds the shell spent on it.
    pub ms: f32,
}

/// Why a request got no answer.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The request was dropped.
    #[error("cancelled")]
    Cancelled,
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Thumbnails kept here once made: about 800 tiles' worth at the grid's medium size and 100 at its
/// biggest, some ten screenfuls either way (bigger tiles, fewer on screen). The UI keeps the latest ones
/// too, and Windows' cache has them all a few milliseconds away.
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

/// An answer: the pixels, or that the file has none.
#[derive(Debug)]
struct Thumb {
    pixels: Option<Arc<Pixels>>,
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
            lasting,
            source: ThumbFrom::Cache,
            ms: 0.0,
        })
    }

    fn found(pixels: Pixels, source: ThumbFrom, ms: f32) -> Thumb {
        Thumb {
            pixels: Some(Arc::new(pixels)),
            lasting: true,
            source,
            ms,
        }
    }

    /// The answer, saying where it came from this time.
    fn answer(&self, from: ThumbFrom) -> Thumbnail {
        Thumbnail {
            pixels: self.pixels.clone(),
            lasting: self.lasting,
            from,
            ms: self.ms,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Lookup,
    Make,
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
    reply: R,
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
    /// The smaller one Windows has cached, while a thumbnail at the size asked is made: the answer if
    /// that fails.
    smaller: Option<Thumb>,
}

/// What a worker found.
#[derive(Debug)]
pub(crate) enum Outcome {
    Found {
        pixels: Pixels,
        ms: f32,
    },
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
}

/// The next thing for a worker to do.
#[derive(Debug, PartialEq)]
struct Task {
    key: Key,
    path: String,
    size: u32,
    phase: Phase,
}

/// Thumbnails kept in memory, the least recently used dropped first once over budget.
struct Memory {
    map: HashMap<Key, (Arc<Thumb>, u64)>,
    order: BTreeMap<u64, Key>,
    tick: u64,
    bytes: usize,
    budget: usize,
}

impl Memory {
    fn new(budget: usize) -> Self {
        Memory {
            map: HashMap::new(),
            order: BTreeMap::new(),
            tick: 0,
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
}

/// The requests waiting or being worked on, and the thumbnails made. `R` is how a waiter is answered.
struct Queue<R> {
    jobs: HashMap<Key, Job<R>>,
    lookups: VecDeque<Key>,
    makes: VecDeque<Key>,
    /// The prefetch lane: lookups, then makes, behind everything above.
    ahead_lookups: VecDeque<Key>,
    ahead_makes: VecDeque<Key>,
    /// How many prefetches are being made at once at the most, so that real requests find a free thread.
    ahead_cap: usize,
    ahead_making: usize,
    memory: Memory,
}

impl<R> Queue<R> {
    fn new(budget: usize) -> Self {
        Queue {
            jobs: HashMap::new(),
            lookups: VecDeque::new(),
            makes: VecDeque::new(),
            ahead_lookups: VecDeque::new(),
            ahead_makes: VecDeque::new(),
            ahead_cap: 1,
            ahead_making: 0,
            memory: Memory::new(budget),
        }
    }

    /// Adds a waiter for `key`: to the job for it if there's one (several panes can show one
    /// folder), otherwise as a new lookup (in the prefetch lane for a prefetch). A real request for a
    /// job that only prefetches wait for promotes it to the real lanes.
    fn want(&mut self, key: Key, path: String, cached_only: bool, waiter: Waiter<R>) {
        if let Some(job) = self.jobs.get_mut(&key) {
            job.cached_only &= cached_only;
            if job.ahead && !waiter.ahead {
                job.ahead = false;
                if job.run == Run::Idle {
                    match job.phase {
                        Phase::Lookup => self.lookups.push_back(key),
                        Phase::Make => self.makes.push_back(key),
                    }
                }
            }
            job.waiters.push(waiter);
            return;
        }
        let size = key.size;
        let ahead = waiter.ahead;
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
            },
        );
    }

    /// The oldest lookup, or for a thread that makes thumbnails (`makes`), the oldest one to make
    /// once no lookup waits; prefetches come after all of those (lookups first), and no more than
    /// `ahead_cap` of them are made at once. Requests dropped meanwhile are skipped.
    fn next(&mut self, makes: bool) -> Option<Task> {
        loop {
            let may_make_ahead = makes && self.ahead_making < self.ahead_cap;
            let (key, phase, ahead) = self
                .lookups
                .pop_front()
                .map(|key| (key, Phase::Lookup, false))
                .or_else(|| {
                    makes
                        .then(|| self.makes.pop_front())
                        .flatten()
                        .map(|key| (key, Phase::Make, false))
                })
                .or_else(|| self.ahead_lookups.pop_front().map(|key| (key, Phase::Lookup, true)))
                .or_else(|| {
                    may_make_ahead
                        .then(|| self.ahead_makes.pop_front())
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
                return Some(Task {
                    path: job.path.clone(),
                    size: job.size,
                    key,
                    phase,
                });
            }
        }
    }

    /// Records what a worker found for `key`. Returns the answer and who gets it, or None when the job
    /// goes on to be made (or nobody waits any more).
    fn finish(&mut self, key: &Key, outcome: Outcome) -> Option<(Arc<Thumb>, Vec<R>)> {
        let job = self.jobs.get_mut(key)?;
        if std::mem::replace(&mut job.run, Run::Idle) == Run::MakingAhead {
            self.ahead_making = self.ahead_making.saturating_sub(1);
        }
        if matches!(outcome, Outcome::NotCached | Outcome::Smaller { .. })
            && !job.cached_only
            && !job.waiters.is_empty()
        {
            if let Outcome::Smaller { pixels, ms } = outcome {
                job.smaller = Some(Thumb::found(pixels, ThumbFrom::Cache, ms));
            }
            job.phase = Phase::Make;
            if job.ahead {
                self.ahead_makes.push_back(key.clone());
            } else {
                self.makes.push_back(key.clone());
            }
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
            // Online-only files stay as they are until Windows has a thumbnail of them (making one would
            // download the file), at whatever size it has; that's not kept for once they're downloaded.
            Outcome::Smaller { pixels, ms } => Arc::new(Thumb::found(pixels, ThumbFrom::Cache, ms)),
            Outcome::NotCached => Thumb::none(false),
            // Making a bigger one failed: the smaller one Windows has will do (kept unless it may work later).
            Outcome::Nothing { lasting } => {
                let thumb = job.smaller.take().map_or_else(|| Thumb::none(lasting), Arc::new);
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

type Reply = Sender<Arc<Thumb>>;

struct Shared {
    queue: Mutex<Queue<Reply>>,
    work: Condvar,
    /// Dedicated condvar for thumbnail maker threads so Lookup -> Make transitions don't wake lookup threads.
    makers: Condvar,
    idle_lookups: std::sync::atomic::AtomicUsize,
    started: Once,
}

/// The thumbnail service: its queue, memory and worker threads.
pub struct Thumbs(Arc<Shared>);

impl Default for Thumbs {
    fn default() -> Self {
        let mut queue = Queue::new(MEMORY_BUDGET);
        // Prefetches take half the threads that make thumbnails at the most.
        queue.ahead_cap = (workers().1 / 2).max(1);
        Thumbs(Arc::new(Shared {
            queue: Mutex::new(queue),
            work: Condvar::new(),
            makers: Condvar::new(),
            idle_lookups: std::sync::atomic::AtomicUsize::new(0),
            started: Once::new(),
        }))
    }
}

impl Thumbs {
    /// Starts the worker threads a moment after the app opens (once its first folder is up), so the
    /// first thumbnails don't wait for the shell to load its thumbnail cache: about 50 ms, once.
    pub fn warm_up(&self) {
        let shared = self.0.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(1));
            start(&shared);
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
    let cores = std::thread::available_parallelism().map_or(4, NonZero::get);
    (2, (cores / 2).clamp(2, 8))
}

fn start(shared: &Arc<Shared>) {
    shared.started.call_once(|| {
        let (lookups, makers) = workers();
        for n in 0..lookups + makers {
            let shared = shared.clone();
            let makes_thumbs = n >= lookups;
            let _ = std::thread::Builder::new()
                .name(format!("thumbs-{n}"))
                .spawn(move || work(&shared, makes_thumbs));
        }
    });
}

fn work(shared: &Shared, makes: bool) {
    win::init_thread(makes);
    win::warm_up();
    loop {
        let task = {
            let mut queue = shared.lock();
            loop {
                if let Some(task) = queue.next(makes) {
                    break task;
                }
                if makes {
                    queue = shared.makers.wait(queue).unwrap_or_else(PoisonError::into_inner);
                } else {
                    shared.idle_lookups.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    queue = shared.work.wait(queue).unwrap_or_else(PoisonError::into_inner);
                    shared.idle_lookups.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                }
            }
        };
        // A bug here mustn't take the thread down with its job left running (its tiles would wait for good).
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            win::outcome(Path::new(&task.path), task.size, task.phase == Phase::Lookup)
        }))
        .unwrap_or(Outcome::Nothing { lasting: false });
        let answer = shared.lock().finish(&task.key, outcome);
        match answer {
            Some((thumb, replies)) => {
                for reply in replies {
                    let _ = reply.try_send(thumb.clone());
                }
            }
            // On to a single thread that makes thumbnails (never waking lookup-only threads).
            None => shared.makers.notify_one(),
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
#[expect(clippy::too_many_arguments, reason = "one argument per field of a thumbnail request")]
pub async fn thumbnail(
    state: State<'_, Thumbs>,
    path: String,
    size: u32,
    modified: f64,
    bytes: f64,
    cached_only: bool,
    lane: String,
    seq: u32,
) -> Result<Thumbnail, Error> {
    let ask = Ask {
        path,
        size,
        modified,
        bytes,
        cached_only,
        lane,
        seq,
    };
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
#[expect(clippy::too_many_arguments, reason = "one argument per field of a thumbnail request")]
pub async fn thumbnail_ahead(
    state: State<'_, Thumbs>,
    path: String,
    size: u32,
    modified: f64,
    bytes: f64,
    cached_only: bool,
    lane: String,
    seq: u32,
) -> Result<Thumbnail, Error> {
    let ask = Ask {
        path,
        size,
        modified,
        bytes,
        cached_only,
        lane,
        seq,
    };
    request(state, ask, true).await
}

/// What a tab asks for: a thumbnail of a file as it is (`modified`, `bytes`), at `size`.
struct Ask {
    path: String,
    size: u32,
    modified: f64,
    bytes: f64,
    cached_only: bool,
    lane: String,
    seq: u32,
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
    } = ask;
    let key = Key {
        path: path.to_lowercase(),
        size: size.clamp(16, 1024),
        modified: saturating_i64(modified),
        bytes: saturating_u64(bytes),
    };
    // A file in an archive: the thumbnail is made of a temp copy of it (extracted once, within a
    // budget); one that can't be extracted has none.
    if ahead && crate::archive::maybe_inside(&path) {
        return Ok(Thumb::none(false).answer(ThumbFrom::Cache));
    }
    // A file in an archive is drawn from a copy of it; the check looks at the disk, so it's made on a blocking thread,
    // and only for a path whose names say it could be in one.
    let path = if crate::archive::maybe_inside(&path) {
        let asked = path.clone();
        match spawn_blocking(move || crate::archive::thumbnail_source(&asked)).await? {
            None => path,
            Some(Ok(copy)) => copy,
            Some(Err(_)) => return Ok(Thumb::none(true).answer(ThumbFrom::Cache)),
        }
    } else {
        path
    };
    let shared = &state.0;
    let (mut answer, wake_lookup) = {
        let mut queue = shared.lock();
        if let Some(thumb) = queue.memory.get(&key) {
            return Ok(thumb.answer(ThumbFrom::Memory));
        }
        let (reply, answer) = channel(1);
        queue.want(
            key,
            path,
            cached_only,
            Waiter {
                lane,
                seq,
                ahead,
                reply,
            },
        );
        (
            answer,
            shared.idle_lookups.load(std::sync::atomic::Ordering::Relaxed) > 0,
        )
    };
    start(shared);
    if wake_lookup {
        shared.work.notify_one();
    } else {
        shared.makers.notify_one();
    }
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

/// A thumbnail's pixels: top-down rows of straight-alpha BGRA, as the window draws them.
#[derive(Clone, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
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

pub(crate) mod win {
    use super::{Outcome, Pixels, from_smaller_size, straighten_alpha};
    use glint_model::num::{nearest_f32, saturating_u32, size_u32};
    use std::path::Path;
    use std::sync::OnceLock;
    use std::time::Instant;
    use windows::Win32::Foundation::{E_FAIL, SIZE};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject,
        GetDIBits, GetObjectW, HBITMAP, HDC, HGDIOBJ,
    };
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx,
        IBindCtx,
    };
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    use windows::Win32::UI::Shell::{
        ASSOCF_NONE, ASSOCSTR_SHELLEXTENSION, AssocQueryStringW, ISharedBitmap, IShellItem, IShellItemImageFactory,
        IThumbnailCache, LocalThumbnailCache, SHCreateItemFromParsingName, SIIGBF_INCACHEONLY, SIIGBF_THUMBNAILONLY,
        WTS_EXTRACTINPROC, WTS_SCALETOREQUESTEDSIZE, WTSAT_RGB,
    };
    use windows::core::{HRESULT, HSTRING, PWSTR};

    /// Not in the thumbnail cache (`STG_E_FILENOTFOUND`), or being made elsewhere (`WTS_E_EXTRACTIONPENDING`,
    /// `E_PENDING`).
    const NOT_CACHED: [HRESULT; 3] = [
        HRESULT(0x8003_0002_u32.cast_signed()),
        HRESULT(0x8004_B205_u32.cast_signed()),
        HRESULT(0x8000_000A_u32.cast_signed()),
    ];
    /// Worth trying again later: the handler timed out (`WTS_E_EXTRACTIONTIMEDOUT`) or its surrogate
    /// process wasn't there (`WTS_E_SURROGATEUNAVAILABLE`).
    const TRANSIENT: [HRESULT; 2] = [
        HRESULT(0x8004_B201_u32.cast_signed()),
        HRESULT(0x8004_B202_u32.cast_signed()),
    ];
    /// `IThumbnailProvider`, the key a file type's thumbnail handler is registered under.
    const THUMBNAIL_PROVIDER: &str = "{e357fccd-a995-4576-b01f-234630154e96}";
    /// Windows' own Photo Thumbnail Provider (PhotoMetadataHandler.dll, decoding with WIC): JPEG, GIF,
    /// TIFF, WebP, HEIC, camera RAW…
    const PHOTO_PROVIDER: &str = "{C7657C4A-9F68-40fa-A4DF-96BC08EB3551}";
    /// What Windows' own codecs decode. WebP, HEIC, AVIF and RAW decoders are add-ons (from the Store,
    /// or a camera maker or codec pack), so those stay in the isolated process.
    const BUILT_IN: [&str; 14] = [
        ".jpg", ".jpeg", ".jpe", ".jfif", ".png", ".gif", ".tif", ".tiff", ".bmp", ".dib", ".ico", ".jxr", ".wdp",
        ".hdp",
    ];

    /// Each worker thread is a single-threaded COM apartment, as thumbnail handlers expect; the ones
    /// that decode files run below normal priority, so the window stays responsive. They wait for work
    /// without a message loop, which an apartment can do when nothing calls into it from outside: every
    /// object here is made, used and let go on its own thread, COM pumps messages itself during calls
    /// out (to the isolated process), and without OLE1 DDE there's no window for broadcasts to reach.
    pub fn init_thread(makes: bool) {
        // SAFETY: neither call takes a pointer of ours: the thread joins an apartment of its own, and its own
        // pseudo-handle sets its priority.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
            if makes {
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
            }
        }
    }

    /// Lookups (in the cache only: nothing is made) of a program and of a photo Windows ships, for what
    /// the first ones load, per process and per thread: the thumbnail cache, and what photos need. A
    /// first screenful from the cache comes about a third sooner for it.
    pub fn warm_up() {
        let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        for file in [r"explorer.exe", r"Web\Wallpaper\Windows\img0.jpg"] {
            let _ = from_shell(Path::new(&format!(r"{windows}\{file}")), 32, true);
        }
    }

    pub fn outcome(path: &Path, size: u32, lookup: bool) -> Outcome {
        let started = Instant::now();
        // A type Windows has no thumbnail handler for, and Glint makes its own of: nothing is cached to
        // look up, so it's made with the rest, on the threads that make.
        if own_thumbnail(path) {
            if lookup {
                return Outcome::NotCached;
            }
            return match pdf_page(path, size) {
                Ok(pixels) => Outcome::Found {
                    pixels,
                    ms: nearest_f32(started.elapsed().as_secs_f64() * 1000.0),
                },
                Err(_) => Outcome::Nothing { lasting: true },
            };
        }
        let made = if lookup {
            from_shell(path, size, true)
        } else if photo_provider(path) {
            made_here(path, size)
        } else {
            from_shell(path, size, false)
        };
        let ms = || nearest_f32(started.elapsed().as_secs_f64() * 1000.0);
        match made {
            Ok(pixels) if lookup && from_smaller_size(pixels.width, pixels.height, size) => {
                Outcome::Smaller { pixels, ms: ms() }
            }
            Ok(pixels) => Outcome::Found { pixels, ms: ms() },
            Err(e) if lookup && NOT_CACHED.contains(&e.code()) => Outcome::NotCached,
            Err(e) => Outcome::Nothing {
                lasting: !TRANSIENT.contains(&e.code()),
            },
        }
    }

    /// The item's thumbnail through `IShellItemImageFactory`, at most `size` pixels on each side: only
    /// from Windows' thumbnail cache with `cached_only` (a millisecond or two, at a smaller size when
    /// that's all the cache has), otherwise made by the file type's thumbnail handler where Windows runs
    /// it (an isolated process, usually, which makes about 50 a second however many ask), and cached.
    /// Never an icon: the UI has its own for those.
    ///
    /// # Errors
    ///
    /// When Windows can't open the item or make or read its thumbnail.
    pub fn from_shell(path: &Path, size: u32, cached_only: bool) -> windows::core::Result<Pixels> {
        // SAFETY: COM is initialized on the threads that call this (`init_thread`). The path is a NUL-terminated
        // `HSTRING` that lives until the item is made; the bitmap `GetImage` returns is ours: read, then deleted once.
        unsafe {
            let factory: IShellItemImageFactory =
                SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None::<&IBindCtx>)?;
            let flags = if cached_only {
                SIIGBF_THUMBNAILONLY | SIIGBF_INCACHEONLY
            } else {
                SIIGBF_THUMBNAILONLY
            };
            let edge = size.cast_signed();
            let bitmap = factory.GetImage(SIZE { cx: edge, cy: edge }, flags)?;
            let pixels = read(bitmap, false);
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
            pixels.ok_or_else(|| E_FAIL.into())
        }
    }

    /// A photo's thumbnail made on this thread by Windows' own photo provider (`WTS_EXTRACTINPROC`), and
    /// cached by Windows as if Explorer had made it. One thread makes as many a second as the
    /// isolated process does; each thread more adds as many again.
    ///
    /// # Errors
    ///
    /// When Windows can't open the item or its photo provider can't make a thumbnail.
    pub fn made_here(path: &Path, size: u32) -> windows::core::Result<Pixels> {
        thread_local! {
            static CACHE: std::cell::OnceCell<Option<IThumbnailCache>> = const { std::cell::OnceCell::new() };
        }
        // SAFETY: COM is initialized on the threads that call this (`init_thread`), and the cache is each thread's own.
        // `shared` is a local the call writes; the bitmap it shares stays its own, and it is alive while `read` reads
        // it.
        unsafe {
            let Some(cache) = CACHE.with(|c| {
                c.get_or_init(|| CoCreateInstance(&LocalThumbnailCache, None, CLSCTX_INPROC_SERVER).ok())
                    .clone()
            }) else {
                return from_shell(path, size, false);
            };
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None::<&IBindCtx>)?;
            let mut shared: Option<ISharedBitmap> = None;
            cache.GetThumbnail(
                &item,
                size,
                WTS_EXTRACTINPROC | WTS_SCALETOREQUESTEDSIZE,
                Some(&raw mut shared),
                None,
                None,
            )?;
            let shared = shared.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
            // The bitmap stays the shared bitmap's.
            let opaque = shared.GetFormat().is_ok_and(|format| format == WTSAT_RGB);
            read(shared.GetSharedBitmap()?, opaque).ok_or_else(|| E_FAIL.into())
        }
    }

    /// Whether files like `path` get their thumbnails from Windows' photo provider and its built-in
    /// codecs, which is safe to run in this process. Every other handler (Office's, a cloud drive's, a
    /// codec pack's) runs where Windows puts it. Asked once per extension: by the extension's
    /// associations, and by the app the person chose to open it with, which could bring a handler of
    /// its own.
    pub fn photo_provider(path: &Path) -> bool {
        static KNOWN: [OnceLock<bool>; BUILT_IN.len()] = [const { OnceLock::new() }; BUILT_IN.len()];
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return false;
        };
        let Some(idx) = BUILT_IN
            .iter()
            .position(|e| e.trim_start_matches('.').eq_ignore_ascii_case(ext))
        else {
            return false;
        };
        *KNOWN[idx].get_or_init(|| {
            let dot_ext = BUILT_IN[idx];
            handler(dot_ext).is_some_and(|h| h.eq_ignore_ascii_case(PHOTO_PROVIDER))
                && user_choice(dot_ext)
                    .and_then(|prog_id| handler(&prog_id))
                    .is_none_or(|h| h.eq_ignore_ascii_case(PHOTO_PROVIDER))
        })
    }

    /// What Glint makes thumbnails of itself, where Windows has no handler for them: a PDF's first page.
    const OWN: [&str; 1] = [".pdf"];

    /// Whether files like `path` get their thumbnail from Glint: a type in `OWN` with no thumbnail
    /// handler, for its extension or for the app chosen to open it (Acrobat's, say, wins). Asked once
    /// per extension.
    pub fn own_thumbnail(path: &Path) -> bool {
        static KNOWN: [OnceLock<bool>; OWN.len()] = [const { OnceLock::new() }; OWN.len()];
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return false;
        };
        let Some(idx) = OWN
            .iter()
            .position(|e| e.trim_start_matches('.').eq_ignore_ascii_case(ext))
        else {
            return false;
        };
        *KNOWN[idx].get_or_init(|| {
            let dot_ext = OWN[idx];
            handler(dot_ext).is_none() && user_choice(dot_ext).and_then(|prog_id| handler(&prog_id)).is_none()
        })
    }

    /// How many pixels Windows' PDF renderer draws for each unit of the size it is asked for (an `f32`'s bits; 1.0
    /// until a page says otherwise).
    static PDF_PIXELS_PER_UNIT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3F80_0000);

    /// A PDF's first page, `size` pixels on its long side: drawn by Windows' own PDF renderer (Windows.Data.Pdf,
    /// Edge's) and read back to pixels by its own decoder, on a thread of the multithreaded apartment, where their
    /// async calls are waited for. A PDF that needs a password to open has none.
    ///
    /// # Errors
    ///
    /// When the file isn't a PDF Windows can open, or its first page can't be drawn or read.
    pub fn pdf_page(path: &Path, size: u32) -> windows::core::Result<Pixels> {
        use std::sync::atomic::Ordering;
        use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
        use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapEncoder, BitmapPixelFormat};
        use windows::Storage::StorageFile;
        use windows::Storage::Streams::{Buffer, DataReader, InMemoryRandomAccessStream};
        use windows::Win32::System::Com::COINIT_MULTITHREADED;
        let path = HSTRING::from(path.as_os_str());
        std::thread::scope(|scope| {
            scope
                .spawn(|| -> windows::core::Result<Pixels> {
                    // SAFETY: the call takes no pointer of ours: it puts this thread, made for this work, in the
                    // multithreaded apartment the WinRT calls below need.
                    unsafe {
                        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    }
                    let file = StorageFile::GetFileFromPathAsync(&path)?.join()?;
                    let document = PdfDocument::LoadFromFileAsync(&file)?.join()?;
                    let page = document.GetPage(0)?;
                    let page_size = page.Size()?;
                    let long = page_size.Width.max(page_size.Height).max(1.0);
                    let options = PdfPageRenderOptions::new()?;
                    options.SetBitmapEncoderId(BitmapEncoder::BmpEncoderId()?)?;
                    // The size is asked for in the display's own units: at 140% Windows draws 134 pixels for 96, twice
                    // the pixels to draw and to keep. Nothing says which display it goes by, so its scale is learned
                    // from the first page that comes out another size, and that page alone is drawn again.
                    let draw =
                        |per_unit: f32| -> windows::core::Result<(windows::Graphics::Imaging::SoftwareBitmap, f32)> {
                            let scale = nearest_f32(size) / long / per_unit;
                            let units = |side: f32| saturating_u32((side * scale).round()).max(1);
                            options.SetDestinationWidth(units(page_size.Width))?;
                            options.SetDestinationHeight(units(page_size.Height))?;
                            let stream = InMemoryRandomAccessStream::new()?;
                            page.RenderWithOptionsToStreamAsync(&stream, &options)?.join()?;
                            stream.Seek(0)?;
                            let bitmap = BitmapDecoder::CreateAsync(&stream)?
                                .join()?
                                .GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Straight)?
                                .join()?;
                            let drawn = nearest_f32(bitmap.PixelWidth()?.max(bitmap.PixelHeight()?));
                            Ok((bitmap, drawn / nearest_f32(units(long))))
                        };
                    let known = f32::from_bits(PDF_PIXELS_PER_UNIT.load(Ordering::Relaxed));
                    let (mut bitmap, per_unit) = draw(known)?;
                    if (i64::from(bitmap.PixelWidth()?.max(bitmap.PixelHeight()?)) - i64::from(size)).abs() > 1 {
                        let per_unit = per_unit.clamp(0.25, 8.0);
                        PDF_PIXELS_PER_UNIT.store(per_unit.to_bits(), Ordering::Relaxed);
                        bitmap = draw(per_unit)?.0;
                    }
                    let (width, height) = (
                        bitmap.PixelWidth()?.cast_unsigned(),
                        bitmap.PixelHeight()?.cast_unsigned(),
                    );
                    let buffer = Buffer::Create(width * height * 4)?;
                    bitmap.CopyToBuffer(&buffer)?;
                    let mut bgra = vec![0u8; buffer.Length()? as usize];
                    DataReader::FromBuffer(&buffer)?.ReadBytes(&mut bgra)?;
                    Ok(Pixels { width, height, bgra })
                })
                .join()
                .unwrap_or_else(|_| Err(E_FAIL.into()))
        })
    }

    /// The thumbnail handler registered for `assoc` (an extension or a `ProgID`), as a CLSID string.
    fn handler(assoc: &str) -> Option<String> {
        let mut buf = [0u16; 64];
        let mut len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        // SAFETY: both names are NUL-terminated `HSTRING`s that live until the call returns; `buf` is 64 units long and
        // `len` says so.
        let hr = unsafe {
            AssocQueryStringW(
                ASSOCF_NONE,
                ASSOCSTR_SHELLEXTENSION,
                &HSTRING::from(assoc),
                &HSTRING::from(THUMBNAIL_PROVIDER),
                Some(PWSTR(buf.as_mut_ptr())),
                &raw mut len,
            )
        };
        hr.is_ok()
            .then(|| String::from_utf16_lossy(&buf[..(len as usize).saturating_sub(1)]))
    }

    /// The `ProgID` of the app chosen in Windows' "Open with" for `ext`, if one was.
    fn user_choice(ext: &str) -> Option<String> {
        let key = HSTRING::from(format!(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{ext}\UserChoice"
        ));
        let mut buf = [0u16; 260];
        let mut bytes = u32::try_from(buf.len() * 2).unwrap_or(u32::MAX);
        // SAFETY: the key and the value's name are NUL-terminated `HSTRING`s that live until the call returns; `buf` is
        // 260 units long and `bytes` gives that in bytes.
        let found = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &key,
                &HSTRING::from("ProgId"),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&raw mut bytes),
            )
        };
        // A name too long for the buffer fails with the length it needs, so it's read only once found.
        if found.is_err() {
            return None;
        }
        let units = (bytes as usize / 2).min(buf.len());
        let text = String::from_utf16_lossy(&buf[..units])
            .trim_end_matches('\0')
            .to_string();
        (!text.is_empty()).then_some(text)
    }

    /// The bitmap's pixels as straight-alpha BGRA (`opaque` when it's known to have no alpha).
    ///
    /// # Safety
    /// `bitmap` must be a bitmap that stays valid for the call.
    unsafe fn read(bitmap: HBITMAP, opaque: bool) -> Option<Pixels> {
        // SAFETY: `bitmap` is a live bitmap of the caller's; `bgra` is sized from the bitmap's own width and height,
        // which is what `header` asks GetDIBits for.
        unsafe {
            struct MemDc(HDC);
            impl Drop for MemDc {
                fn drop(&mut self) {
                    if !self.0.is_invalid() {
                        // SAFETY: the DC is the one made for this read, not invalid (checked), and deleted once, here.
                        unsafe {
                            let _ = DeleteDC(self.0);
                        }
                    }
                }
            }
            thread_local! {
                static DC: std::cell::OnceCell<MemDc> = const { std::cell::OnceCell::new() };
            }
            let mut info = BITMAP::default();
            if GetObjectW(
                HGDIOBJ(bitmap.0),
                size_u32::<BITMAP>().cast_signed(),
                Some((&raw mut info).cast()),
            ) == 0
            {
                return None;
            }
            let (width, height) = (info.bmWidth, info.bmHeight.abs());
            if width <= 0 || height <= 0 || width > 4096 || height > 4096 {
                return None;
            }
            let mut header = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_u32::<BITMAPINFOHEADER>(),
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bgra = vec![0u8; width.cast_unsigned() as usize * height.cast_unsigned() as usize * 4];
            let lines = DC.with(|cell| {
                let dc = cell.get_or_init(|| MemDc(CreateCompatibleDC(None))).0;
                GetDIBits(
                    dc,
                    bitmap,
                    0,
                    height.cast_unsigned(),
                    Some(bgra.as_mut_ptr().cast()),
                    &raw mut header,
                    DIB_RGB_COLORS,
                )
            });
            if lines != height {
                return None;
            }
            if opaque {
                bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
            } else {
                straighten_alpha(&mut bgra);
            }
            Some(Pixels {
                width: width.cast_unsigned(),
                height: height.cast_unsigned(),
                bgra,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write as _;

    fn key(path: &str) -> Key {
        Key {
            path: path.into(),
            size: 96,
            modified: 1,
            bytes: 2,
        }
    }

    fn waiter(lane: &str, seq: u32, reply: u32) -> Waiter<u32> {
        Waiter {
            lane: lane.into(),
            seq,
            ahead: false,
            reply,
        }
    }

    fn ahead_waiter(lane: &str, seq: u32, reply: u32) -> Waiter<u32> {
        Waiter {
            ahead: true,
            ..waiter(lane, seq, reply)
        }
    }

    /// A picture of one "pixel" of these bytes.
    fn px(bgra: &[u8]) -> Pixels {
        Pixels {
            width: 1,
            height: 1,
            bgra: bgra.to_vec(),
        }
    }

    fn bgra(thumb: &Thumb) -> &[u8] {
        thumb.pixels.as_deref().map_or(&[][..], |p| p.bgra.as_slice())
    }

    fn found() -> Outcome {
        Outcome::Found {
            pixels: px(&[1, 2, 3]),
            ms: 1.5,
        }
    }

    #[test]
    fn looks_up_first_then_makes_what_windows_lacks() {
        let mut q: Queue<u32> = Queue::new(1 << 20);
        q.want(key("a"), "A".into(), false, waiter("tab1", 1, 10));
        q.want(key("b"), "B".into(), false, waiter("tab1", 2, 20));
        // Only threads that make thumbnails take what has to be made; lookups go first for everyone.
        let a = q.next(false).unwrap();
        assert_eq!((a.path.as_str(), a.phase), ("A", Phase::Lookup));
        assert!(q.finish(&a.key, Outcome::NotCached).is_none(), "on to be made");
        let b = q.next(false).unwrap();
        assert_eq!((b.path.as_str(), b.phase), ("B", Phase::Lookup));
        assert!(q.next(false).is_none(), "a lookup thread doesn't make thumbnails");
        let make = q.next(true).unwrap();
        assert_eq!((make.path.as_str(), make.phase), ("A", Phase::Make));
        let (thumb, replies) = q.finish(&make.key, found()).unwrap();
        assert_eq!(
            (thumb.pixels.is_some(), thumb.source, replies),
            (true, ThumbFrom::Made, vec![10])
        );
        // Kept in memory for the next request.
        assert_eq!(bgra(&q.memory.get(&key("a")).unwrap()), [1, 2, 3]);
        let (thumb, replies) = q.finish(&b.key, found()).unwrap();
        assert_eq!((thumb.source, replies), (ThumbFrom::Cache, vec![20]));
        assert!(q.jobs.is_empty());
    }

    #[test]
    fn prefetches_wait_behind_every_lookup_and_make() {
        let mut q: Queue<u32> = Queue::new(1 << 20);
        q.ahead_cap = 4;
        q.want(key("p1"), "P1".into(), false, ahead_waiter("t", 1, 1));
        q.want(key("a"), "A".into(), false, waiter("t", 2, 2));
        q.want(key("p2"), "P2".into(), false, ahead_waiter("t", 3, 3));
        // The real lookup first, though the prefetch asked earlier; a thread that only looks up takes prefetches too.
        let a = q.next(false).unwrap();
        assert_eq!((a.path.as_str(), a.phase), ("A", Phase::Lookup));
        assert!(q.finish(&a.key, Outcome::NotCached).is_none());
        // Its make beats the prefetch lookups on a thread that makes; a lookup-only thread skips it.
        let p1 = q.next(false).unwrap();
        assert_eq!(p1.path, "P1");
        let make = q.next(true).unwrap();
        assert_eq!((make.path.as_str(), make.phase), ("A", Phase::Make));
        // A real lookup arriving while prefetches wait goes before them.
        q.want(key("b"), "B".into(), false, waiter("t", 4, 4));
        assert_eq!(q.next(false).unwrap().path, "B");
        assert_eq!(q.next(false).unwrap().path, "P2");
        // A prefetch Windows hasn't cached is made, but behind real makes.
        assert!(q.finish(&p1.key, Outcome::NotCached).is_none());
        q.want(key("c"), "C".into(), false, waiter("t", 5, 5));
        let c = q.next(false).unwrap();
        q.finish(&c.key, Outcome::NotCached);
        assert_eq!(q.next(true).unwrap().path, "C");
        let ahead_make = q.next(true).unwrap();
        assert_eq!((ahead_make.path.as_str(), ahead_make.phase), ("P1", Phase::Make));
        assert!(q.next(true).is_none());
    }

    #[test]
    fn prefetches_are_made_a_few_at_a_time() {
        let mut q: Queue<u32> = Queue::new(1 << 20);
        q.ahead_cap = 1;
        for (n, name) in (0u32..).zip(["p1", "p2"]) {
            q.want(key(name), name.into(), false, ahead_waiter("t", n + 1, n));
            let task = q.next(false).unwrap();
            assert!(q.finish(&task.key, Outcome::NotCached).is_none());
        }
        let first = q.next(true).unwrap();
        assert!(
            q.next(true).is_none(),
            "one prefetch make at a time leaves the other threads free"
        );
        // Real makes aren't held by it.
        q.want(key("a"), "A".into(), false, waiter("t", 3, 3));
        let a = q.next(false).unwrap();
        q.finish(&a.key, Outcome::NotCached);
        assert_eq!(q.next(true).unwrap().path, "A");
        let (_, replies) = q.finish(&first.key, found()).unwrap();
        assert_eq!(replies.len(), 1);
        assert_eq!(q.next(true).unwrap().path, "p2");
    }

    #[test]
    fn a_real_request_promotes_a_prefetch_and_both_are_answered() {
        let mut q: Queue<u32> = Queue::new(1 << 20);
        q.want(key("p"), "P".into(), false, ahead_waiter("t", 1, 1));
        q.want(key("x"), "X".into(), false, waiter("t", 2, 2));
        q.want(key("p"), "P".into(), false, waiter("t", 3, 3));
        // The promoted job is in the real lane now, behind what was already there.
        assert_eq!(q.next(false).unwrap().path, "X");
        let p = q.next(false).unwrap();
        assert_eq!(p.path, "P");
        // The stale entry in the prefetch lane doesn't run it twice.
        assert!(q.next(true).is_none());
        let (_, replies) = q.finish(&p.key, found()).unwrap();
        assert_eq!(replies, [1, 3]);
        assert!(!q.jobs.contains_key(&key("p")));
    }

    #[test]
    fn a_prefetch_in_its_make_phase_is_promoted_to_the_real_makes() {
        let mut q: Queue<u32> = Queue::new(1 << 20);
        q.want(key("p"), "P".into(), false, ahead_waiter("t", 1, 1));
        let lookup = q.next(false).unwrap();
        q.finish(&lookup.key, Outcome::NotCached);
        q.want(key("a"), "A".into(), false, waiter("t", 2, 2));
        let a = q.next(false).unwrap();
        q.finish(&a.key, Outcome::NotCached);
        q.want(key("p"), "P".into(), false, waiter("t", 3, 3));
        // Both makes are real now: in the order they became real.
        assert_eq!(q.next(true).unwrap().path, "A");
        let p = q.next(true).unwrap();
        assert_eq!((p.path.as_str(), p.phase), ("P", Phase::Make));
        assert!(q.next(true).is_none());
        assert_eq!(q.finish(&p.key, found()).unwrap().1, [1, 3]);
    }

    #[test]
    fn a_lane_cancels_its_prefetches_and_nothing_else() {
        let mut q: Queue<u32> = Queue::new(1 << 20);
        q.want(key("p1"), "P1".into(), false, ahead_waiter("t", 1, 1));
        q.want(key("p2"), "P2".into(), false, ahead_waiter("other", 2, 2));
        q.want(key("r"), "R".into(), false, waiter("t", 3, 3));
        // Shared with a real request of another lane: that request stays, this lane's wait goes.
        q.want(key("p2"), "P2".into(), false, ahead_waiter("t", 4, 4));
        q.want(key("p3"), "P3".into(), false, ahead_waiter("t", 5, 5));
        q.want(key("p3"), "P3".into(), false, waiter("other", 6, 6));
        let mut dropped = q.cancel_ahead("t");
        dropped.sort_unstable();
        assert_eq!(dropped, [1, 4, 5]);
        assert!(!q.jobs.contains_key(&key("p1")));
        assert_eq!(q.jobs[&key("p2")].waiters.len(), 1);
        assert_eq!(q.jobs[&key("p3")].waiters.len(), 1);
        assert_eq!(q.next(false).unwrap().path, "R");
        assert_eq!(q.next(false).unwrap().path, "P3");
        assert_eq!(q.next(false).unwrap().path, "P2");
        assert!(q.next(true).is_none(), "the cancelled one isn't looked up");
    }

    #[test]
    fn a_prefetch_a_worker_has_is_finished_and_kept_after_its_cancel() {
        let mut q: Queue<u32> = Queue::new(1 << 20);
        q.ahead_cap = 1;
        q.want(key("p"), "P".into(), false, ahead_waiter("t", 1, 1));
        let lookup = q.next(false).unwrap();
        q.finish(&lookup.key, Outcome::NotCached);
        let make = q.next(true).unwrap();
        assert_eq!(q.ahead_making, 1);
        assert_eq!(q.cancel_ahead("t"), [1]);
        assert_eq!(q.finish(&make.key, found()).map(|(_, r)| r), Some(vec![]));
        assert_eq!(q.ahead_making, 0, "the thread is counted free again");
        assert!(
            q.memory.get(&key("p")).is_some(),
            "so the real request finds it in memory"
        );
    }

    #[test]
    fn shares_one_job_between_panes() {
        let mut q: Queue<u32> = Queue::new(1 << 20);
        q.want(key("a"), "A".into(), false, waiter("left", 1, 1));
        q.want(key("a"), "A".into(), false, waiter("right", 2, 2));
        let task = q.next(false).unwrap();
        assert!(q.next(true).is_none(), "one job for both");
        // One pane scrolls away; the other still waits for it.
        assert_eq!(q.cancel("left", None, 9), [1]);
        let (_, replies) = q.finish(&task.key, found()).unwrap();
        assert_eq!(replies, [2]);
    }

    #[test]
    fn drops_requests_that_scrolled_away() {
        let mut q: Queue<u32> = Queue::new(1 << 20);
        q.want(key("a"), "A".into(), false, waiter("tab1", 1, 1));
        q.want(key("b"), "B".into(), false, waiter("tab1", 2, 2));
        q.want(key("c"), "C".into(), false, waiter("tab2", 3, 3));
        let only: HashSet<String> = ["a".to_string()].into();
        assert_eq!(q.cancel("tab1", Some(&only), 5), [1]);
        // A request made after the cancel was sent survives it.
        q.want(key("b"), "B".into(), false, waiter("tab1", 7, 4));
        assert_eq!(q.cancel("tab1", None, 5), [2]);
        assert_eq!(q.next(false).unwrap().path, "B");
        assert_eq!(q.next(false).unwrap().path, "C");
        assert!(q.next(true).is_none());
    }

    #[test]
    fn finishes_what_a_worker_started_even_when_dropped() {
        let mut q: Queue<u32> = Queue::new(1 << 20);
        q.want(key("a"), "A".into(), false, waiter("tab1", 1, 1));
        let task = q.next(true).unwrap();
        assert!(q.cancel("tab1", None, 1).len() == 1 && q.jobs.contains_key(&key("a")));
        // Nobody waits: a lookup that missed isn't made, but a thumbnail found is kept.
        assert_eq!(q.finish(&task.key, Outcome::NotCached).map(|(_, r)| r), Some(vec![]));
        q.want(key("b"), "B".into(), false, waiter("tab1", 2, 2));
        let task = q.next(true).unwrap();
        q.cancel("tab1", None, 2);
        q.finish(&task.key, found());
        assert!(q.memory.get(&key("b")).is_some());
    }

    #[test]
    fn makes_what_windows_has_only_at_a_smaller_size() {
        let mut q: Queue<u32> = Queue::new(1 << 20);
        q.want(key("a"), "A".into(), false, waiter("tab1", 1, 1));
        let task = q.next(false).unwrap();
        // Windows has the list's little one: a tile's is made at its own size.
        assert!(
            q.finish(
                &task.key,
                Outcome::Smaller {
                    pixels: px(&[9]),
                    ms: 1.0
                }
            )
            .is_none(),
            "on to be made"
        );
        let make = q.next(true).unwrap();
        assert_eq!((make.path.as_str(), make.phase), ("A", Phase::Make));
        let (thumb, replies) = q.finish(&make.key, found()).unwrap();
        assert_eq!(
            (thumb.source, bgra(&thumb), replies),
            (ThumbFrom::Made, &[1, 2, 3][..], vec![1])
        );
        // Making it fails: the smaller one will do.
        q.want(key("b"), "B".into(), false, waiter("tab1", 2, 2));
        let task = q.next(false).unwrap();
        q.finish(
            &task.key,
            Outcome::Smaller {
                pixels: px(&[9]),
                ms: 1.0,
            },
        );
        let make = q.next(true).unwrap();
        let (thumb, _) = q.finish(&make.key, Outcome::Nothing { lasting: true }).unwrap();
        assert_eq!(
            (thumb.pixels.is_some(), thumb.source, bgra(&thumb)),
            (true, ThumbFrom::Cache, &[9][..])
        );
        assert!(q.memory.get(&key("b")).is_some_and(|t| t.pixels.is_some()));
        // Online-only files aren't made (that would download them), and nothing's kept for later.
        q.want(key("c"), "C".into(), true, waiter("tab1", 3, 3));
        let task = q.next(false).unwrap();
        let (thumb, replies) = q
            .finish(
                &task.key,
                Outcome::Smaller {
                    pixels: px(&[9]),
                    ms: 1.0,
                },
            )
            .unwrap();
        assert_eq!(
            (thumb.pixels.is_some(), thumb.source, replies),
            (true, ThumbFrom::Cache, vec![3])
        );
        assert!(q.memory.get(&key("c")).is_none());
        // Nobody waits any more: not kept either, so the next tile to ask has it made.
        q.want(key("d"), "D".into(), false, waiter("tab1", 4, 4));
        let task = q.next(false).unwrap();
        q.cancel("tab1", None, 4);
        assert_eq!(
            q.finish(
                &task.key,
                Outcome::Smaller {
                    pixels: px(&[9]),
                    ms: 1.0
                }
            )
            .map(|(_, r)| r),
            Some(vec![])
        );
        assert!(q.memory.get(&key("d")).is_none());
    }

    #[test]
    fn tells_smaller_cached_sizes_from_small_pictures() {
        // Windows' 32 and 256 px versions, for a 120 px tile and a 320 px one.
        assert!(from_smaller_size(32, 20, 120) && from_smaller_size(256, 160, 320) && from_smaller_size(60, 96, 120));
        // What was asked for, and pictures that are that small themselves.
        assert!(
            !from_smaller_size(120, 75, 120) && !from_smaller_size(200, 150, 320) && !from_smaller_size(96, 60, 96)
        );
    }

    #[test]
    fn online_only_files_are_only_looked_up() {
        let mut q: Queue<u32> = Queue::new(1 << 20);
        q.want(key("a"), "A".into(), true, waiter("tab1", 1, 1));
        let task = q.next(true).unwrap();
        let (thumb, replies) = q.finish(&task.key, Outcome::NotCached).unwrap();
        assert_eq!(
            (thumb.pixels.is_some(), thumb.lasting, replies),
            (false, false, vec![1])
        );
        // Not remembered: once the file is downloaded (or Windows has its thumbnail), it's asked again.
        assert!(q.memory.get(&key("a")).is_none());
        // Someone who may download it (the same file, not online-only any more) gets it made.
        q.want(key("a"), "A".into(), true, waiter("tab1", 2, 2));
        q.want(key("a"), "A".into(), false, waiter("tab1", 3, 3));
        let task = q.next(true).unwrap();
        assert!(q.finish(&task.key, Outcome::NotCached).is_none());
    }

    #[test]
    fn remembers_files_without_thumbnails_unless_it_may_work_later() {
        let mut q: Queue<u32> = Queue::new(1 << 20);
        q.want(key("a"), "A".into(), false, waiter("tab1", 1, 1));
        let task = q.next(true).unwrap();
        let (none, _) = q.finish(&task.key, Outcome::Nothing { lasting: true }).unwrap();
        assert!(none.lasting && q.memory.get(&key("a")).unwrap().pixels.is_none());
        q.want(key("b"), "B".into(), false, waiter("tab1", 2, 2));
        let task = q.next(true).unwrap();
        let (none, _) = q.finish(&task.key, Outcome::Nothing { lasting: false }).unwrap();
        assert!(!none.lasting && q.memory.get(&key("b")).is_none());
    }

    #[test]
    fn memory_drops_the_least_recently_used() {
        let thumb = |n: usize| Arc::new(Thumb::found(px(&vec![0; n]), ThumbFrom::Made, 0.0));
        let mut memory = Memory::new(3 * (100 + 128));
        memory.put(key("a"), thumb(100));
        memory.put(key("b"), thumb(100));
        memory.put(key("c"), thumb(100));
        assert!(memory.get(&key("a")).is_some());
        memory.put(key("d"), thumb(100));
        assert!(memory.get(&key("b")).is_none(), "b was used least recently");
        assert!(memory.get(&key("a")).is_some() && memory.get(&key("c")).is_some() && memory.get(&key("d")).is_some());
        assert_eq!(memory.bytes, 3 * 228);
        // Replacing an entry doesn't count it twice.
        memory.put(key("a"), thumb(10));
        assert_eq!(memory.bytes, 2 * 228 + 138);
    }

    #[test]
    fn answers_share_the_pixels_and_say_where_they_came_from() {
        let thumb = Thumb::found(px(&[1, 2, 3, 255]), ThumbFrom::Made, 2.5);
        let answer = thumb.answer(ThumbFrom::Memory);
        assert_eq!((answer.from, answer.ms, answer.lasting), (ThumbFrom::Memory, 2.5, true));
        assert!(
            Arc::ptr_eq(answer.pixels.as_ref().unwrap(), thumb.pixels.as_ref().unwrap()),
            "shared, not copied"
        );
        // None yet: the window asks again next time.
        let none = Thumb::none(false).answer(ThumbFrom::Cache);
        assert!(none.pixels.is_none() && !none.lasting);
    }

    #[test]
    fn straightens_alpha() {
        // No alpha at all: opaque.
        let mut none = vec![10, 20, 30, 0, 40, 50, 60, 0];
        straighten_alpha(&mut none);
        assert_eq!(none, [10, 20, 30, 255, 40, 50, 60, 255]);
        // Premultiplied: colors divided back out.
        let mut pre = vec![64, 32, 0, 128, 0, 0, 0, 0, 255, 255, 255, 255];
        straighten_alpha(&mut pre);
        assert_eq!(pre, [128, 64, 0, 128, 0, 0, 0, 0, 255, 255, 255, 255]);
        // Already straight (a color above its alpha): left alone.
        let mut straight = vec![200, 10, 10, 100];
        straighten_alpha(&mut straight);
        assert_eq!(straight, [200, 10, 10, 100]);
    }

    /// Windows' answers for real files: a wallpaper Windows ships (made once, then from its cache), and
    /// files that have no thumbnail.
    #[test]
    fn reads_windows_thumbnails() {
        win::init_thread(false);
        let wallpaper = r"C:\Windows\Web\Wallpaper\Windows\img0.jpg";
        if Path::new(wallpaper).exists() {
            let made = win::outcome(Path::new(wallpaper), 96, false);
            let Outcome::Found { pixels, .. } = made else {
                panic!("no thumbnail of {wallpaper}: {made:?}")
            };
            let (width, height) = (pixels.width, pixels.height);
            assert!(width == 96 && (40..=96).contains(&height), "{width}x{height}");
            assert_eq!(pixels.bgra.len(), (width * height * 4) as usize);
            assert!(
                matches!(win::outcome(Path::new(wallpaper), 96, true), Outcome::Found { .. }),
                "cached now"
            );
        }
        assert!(matches!(
            win::outcome(Path::new(r"C:\Windows\win.ini"), 96, false),
            Outcome::Nothing { lasting: true }
        ));
        // Only photo types are made in this process; text files have no handler, nameless ones no type.
        assert!(
            !win::photo_provider(Path::new(r"C:\Windows\win.ini"))
                && !win::photo_provider(Path::new(r"C:\Windows\no-extension"))
        );
        assert!(matches!(
            win::outcome(Path::new(r"C:\no\such\file.jpg"), 96, true),
            Outcome::Nothing { lasting: true }
        ));
    }

    #[test]
    fn draws_a_pdfs_first_page() {
        // A one-page PDF (200 × 100 points, a filled rectangle), its cross-references worked out as it's written.
        let content = "0 0 1 rg 20 20 160 60 re f";
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R >>".to_string(),
            format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
        ];
        let mut pdf = String::from("%PDF-1.4\n");
        let mut offsets = Vec::new();
        for (i, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            let _ = write!(pdf, "{} 0 obj\n{object}\nendobj\n", i + 1);
        }
        let xref = pdf.len();
        let _ = write!(pdf, "xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
        for offset in offsets {
            let _ = writeln!(pdf, "{offset:010} 00000 n ");
        }
        let _ = writeln!(
            pdf,
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF",
            objects.len() + 1
        );
        let dir = std::env::temp_dir().join(format!("glint-thumbs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("page.pdf");
        std::fs::write(&path, pdf).unwrap();
        let page = win::pdf_page(&path, 96);
        let missing = win::pdf_page(&dir.join("nope.pdf"), 96);
        let _ = std::fs::remove_dir_all(&dir);
        let page = page.unwrap();
        // The long side at the size asked, the shape kept, whatever the display's scale (it drew 134 by 67 at 140%
        // before the scale was learned). Off 100% a side can be a pixel off: the renderer takes whole units.
        let (width, height) = (page.width as usize, page.height as usize);
        assert!(
            width.abs_diff(96) <= 1 && height.abs_diff(48) <= 1,
            "{width} by {height}"
        );
        assert_eq!(page.bgra.len(), width * height * 4);
        let pixel = |x: usize, y: usize| &page.bgra[(y * width + x) * 4..][..4];
        // The page is white, the rectangle on it blue (BGRA, opaque).
        assert_eq!(pixel(2, 2), [255, 255, 255, 255]);
        let middle = pixel(48, 24);
        assert!(
            middle[0] > 200 && middle[1] < 60 && middle[2] < 60 && middle[3] == 255,
            "{middle:?}"
        );
        assert!(missing.is_err());
    }
}
