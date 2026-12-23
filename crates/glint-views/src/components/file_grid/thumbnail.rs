//! Thumbnails for tiles and rows: the service that asks glint-core for them and keeps the decoded pictures.
//!
//! A view gives [`Thumbnails::show`] the whole set it shows whenever its range or rows change. The service asks for
//! what is new, cancels what is gone unless another view shows it, and touches what stays, so it is evicted last.
//! Pictures are held by decoded bytes, and a thumbnail that came back empty but may come later is asked again only
//! after it leaves the set and returns. The pixels are straight-alpha BGRA, as GPUI draws them, shared by every tile
//! that shows them. Each frame the view frees what was evicted ([`Thumbnails::take_evicted`]).

use crate::components::preview::picture::drawing;
use crate::core_bridge::CallError;
use crate::explorer::{self, ExplorerEvent};
use crate::kit::prelude::*;
use crate::theme;
use glint_model::entries::{FileEntry, is_archived, is_locked, is_online_only};
use glint_model::file_types::{Kind, has_own_icon, is_postscript};
use glint_model::grid::{icon_size, thumb_step};
use glint_model::num::{nearest_f32, saturating_i32};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::hash::{Hash, Hasher};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

mod look;
mod lru;
mod source;

use look::ARRIVE;
pub use look::{
    Corners, Drawn, FOLDER_FILLS, Look, PAGE_FILLS, corners, fit, kind_icon_filled, lowered, thumbnail_square,
};
pub(crate) use lru::Lru;
#[cfg(test)]
pub(crate) use source::Fut;
pub use source::{Ask, CoreThumbs, NoThumbs, Origin, Shows, ThumbSource, Thumbnail};

/// A decoded picture's budget: about 1,100 tiles' worth at the grid's medium size, ten screenfuls or more, and 40 at its
/// biggest, a few. Pictures on screen are always kept (`HELD_BUDGET`).
const HELD_BUDGET: usize = 48 << 20;

/// How many files' latest picture (at whatever size) is remembered as a stand-in for a tile's new size.
const LATEST_FILES: usize = 5000;

/// What a file with no thumbnail costs to remember: a little, so a folder of them can't grow this for ever.
const NONE_COST: usize = 64;

/// An SVG the grid draws itself, up to this size (`MAX_SVG`): Windows has no thumbnail handler for SVG as it comes.
const MAX_SVG: u64 = 4 << 20;

/// What an answer says besides its picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Header {
    /// For none: that the file has none for good, rather than none yet.
    pub lasting: bool,
    /// What the picture is of.
    pub shows: Shows,
    pub from: Origin,
    /// Milliseconds the shell spent on it.
    pub ms: f32,
}

impl Header {
    fn of(thumb: &Thumbnail) -> Header {
        Header {
            lasting: thumb.lasting,
            shows: thumb.shows,
            from: thumb.from,
            ms: thumb.ms,
        }
    }
}

use crate::core_bridge::{picture, pixels_of};

/// A file as it is now, at a size: a file that changes (or is downloaded, from online-only) gets a new
/// thumbnail.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Key {
    /// Lowercase ([`lower_into`]): Windows paths ignore case.
    path: String,
    step: u32,
    modified: i64,
    bytes: u64,
    cloud: bool,
}

/// A [`Key`]'s fields, however they are held: lets a map of keys be asked with a path still in a reusable buffer,
/// so that looking a tile up each frame allocates nothing (a `HashMap<Key, _>` can only be asked with a `&Key`,
/// which needs its own `String`).
trait KeyParts {
    fn parts(&self) -> (&str, u32, i64, u64, bool);
}

impl KeyParts for Key {
    fn parts(&self) -> (&str, u32, i64, u64, bool) {
        (&self.path, self.step, self.modified, self.bytes, self.cloud)
    }
}

/// A key whose path is borrowed.
struct KeyRef<'a> {
    path: &'a str,
    step: u32,
    modified: i64,
    bytes: u64,
    cloud: bool,
}

impl KeyParts for KeyRef<'_> {
    fn parts(&self) -> (&str, u32, i64, u64, bool) {
        (self.path, self.step, self.modified, self.bytes, self.cloud)
    }
}

// Both hash and compare through `parts`, as `Borrow` requires: a `Key` and the borrowed form of it are equal and
// hash alike.
impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.parts().hash(state);
    }
}

impl Hash for dyn KeyParts + '_ {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.parts().hash(state);
    }
}

impl PartialEq for dyn KeyParts + '_ {
    fn eq(&self, other: &Self) -> bool {
        self.parts() == other.parts()
    }
}

impl Eq for dyn KeyParts + '_ {}

impl<'a> std::borrow::Borrow<dyn KeyParts + 'a> for Key {
    fn borrow(&self) -> &(dyn KeyParts + 'a) {
        self
    }
}

/// `path` lowercased into `out` (which is cleared first), character by character, so that a buffer kept between
/// calls stops allocating once it has grown. Every key's path goes through here, so the two sides of a lookup
/// agree (`str::to_lowercase` differs only for a Greek final sigma).
fn lower_into(path: &str, out: &mut String) {
    out.clear();
    for c in path.chars() {
        if c.is_ascii() {
            out.push(c.to_ascii_lowercase());
        } else {
            out.extend(c.to_lowercase());
        }
    }
}

thread_local! {
    /// The buffer [`Thumbnails::look`] lowercases a path into.
    static LOWERED: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// Runs `look` with the key that `entry`'s picture has for a tile of `square` logical pixels at a window `scale`, whose
/// path is in a buffer that is kept; `None` for an entry that can have no picture.
fn with_key<T>(entry: &FileEntry, square: f32, scale: f32, look: impl FnOnce(&KeyRef<'_>) -> T) -> Option<T> {
    let text = picture_path(entry)?;
    Some(LOWERED.with_borrow_mut(|path| {
        lower_into(text, path);
        look(&KeyRef {
            path,
            step: thumb_step(square, scale),
            modified: entry.modified,
            bytes: entry.size,
            cloud: is_online_only(entry),
        })
    }))
}

/// One thumbnail a view shows (or is about to).
#[derive(Clone, Debug, PartialEq)]
pub struct Want {
    pub path: String,
    pub modified: i64,
    pub bytes: u64,
    pub cached_only: bool,
    /// The size to ask for, in device pixels (`glint_model::grid::thumb_step`).
    pub step: u32,
    /// The square it fits in, in logical pixels: a stand-in from another size must not be far smaller.
    pub square: f32,
    /// An SVG file the service draws itself instead of asking Windows ([`is_vector`]).
    pub vector: bool,
    /// An EPS file: one without a picture has one once stet is installed, which draws it ([`ask_for_undrawn`]).
    pub eps: bool,
}

impl Want {
    /// What a tile of `square` logical pixels (at a window `scale` of device pixels to one) asks for `entry`;
    /// `None` for what has no thumbnail to ask for: a folder, an item in an archive Glint can't read (locked) or one
    /// that only lists, a program in any archive, and an item whose path isn't Unicode.
    #[must_use]
    pub fn for_entry(entry: &FileEntry, square: f32, scale: f32) -> Option<Want> {
        Some(Want {
            path: picture_path(entry)?.to_owned(),
            modified: entry.modified,
            bytes: entry.size,
            cached_only: is_online_only(entry),
            step: thumb_step(square, scale),
            square,
            vector: is_vector(entry),
            eps: is_postscript(entry),
        })
    }

    fn key(&self) -> Key {
        let mut path = String::with_capacity(self.path.len());
        lower_into(&self.path, &mut path);
        Key {
            path,
            step: self.step,
            modified: self.modified,
            bytes: self.bytes,
            cloud: self.cached_only,
        }
    }
}

/// Whether Windows can have a thumbnail of this item at all. An SVG counts: the service draws it ([`is_vector`]) rather
/// than asking Windows, which has no handler for SVG as it comes.
#[must_use]
pub fn is_eligible(entry: &FileEntry) -> bool {
    picture_path(entry).is_some()
}

/// The path that `entry`'s pictures are asked for and kept by, if it can have any. The service takes paths as text,
/// so an item whose path isn't Unicode keeps its icon. So does a program in an archive: all of it would be unpacked for
/// the icon.
fn picture_path(entry: &FileEntry) -> Option<&str> {
    if entry.dir || is_locked(entry) || (is_archived(entry) && has_own_icon(entry)) {
        return None;
    }
    entry.path.to_str()
}

/// Whether the service draws this file itself: an SVG of up to 4 MB, not inside an archive. A cloud file that isn't on
/// this PC is not drawn (reading it would download it): it asks Windows' cache like any other file.
#[must_use]
pub fn is_vector(entry: &FileEntry) -> bool {
    is_eligible(entry)
        && matches!(entry.ext(), "svg" | "svgz")
        && !is_archived(entry)
        && !is_online_only(entry)
        && entry.size <= MAX_SVG
}

/// Draws the SVG file at `path` crisp for a square of `step` device pixels: parsed once, then rasterized at the size
/// that fits the square with its shape kept. `None` for a file that can't be read or isn't a drawing, which keeps its
/// icon.
fn draw_vector(path: &str, step: u32, renderer: &SvgRenderer) -> Option<Arc<RenderImage>> {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    // One byte past the limit tells a file that grew since it was listed.
    std::fs::File::open(path)
        .ok()?
        .take(MAX_SVG + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if u64::try_from(bytes.len()).ok()? > MAX_SVG {
        return None;
    }
    let svg = drawing(&bytes, MAX_SVG, renderer)?;
    let at = |width: i32| SvgSize::Size(size(DevicePixels(width), DevicePixels(width)));
    // Read intrinsic dimensions directly from the parsed SVG tree without rasterizing a throwaway probe pixmap.
    let natural = svg.size();
    if !(natural.width.is_finite() && natural.width > 0.0 && natural.height.is_finite() && natural.height > 0.0) {
        return None;
    }
    let step = i32::try_from(step).ok()?;
    // Wider than tall (or square): the square's width. Taller: the width at which its height is the square's.
    let width = if natural.height <= natural.width {
        step
    } else {
        let tall = f64::from(natural.height) / f64::from(natural.width);
        // Rounded; at least one pixel, at most the square.
        saturating_i32((f64::from(step) / tall).round()).clamp(1, step)
    };
    renderer.render_parsed(&svg, at(width)).ok()
}

/// A thumbnail on hand: its picture (or none, for a file that has none), where it was asked for, what it costs.
struct Held {
    /// When the picture came in, for a file that had none of any size before it: it fades in from then. None for
    /// a picture that took another size's place (a zoom), which is simply there.
    since: Option<Instant>,
    image: Option<Arc<RenderImage>>,
    /// What the picture is of. A folder that a shortcut leads to has none: Glint draws it.
    shows: Shows,
    /// The picture's size in device pixels.
    px: (u32, u32),
    /// The square it was asked for, in logical pixels.
    square: f32,
    /// What was asked, for an EPS file that has no picture as long as stet isn't here to draw one.
    undrawn: Option<Box<Want>>,
    cost: usize,
}

/// How large a file's own icon is in a tile of `square` logical pixels at a window `scale`, in logical pixels, if the
/// file has one that large.
fn icon_square(square: f32, scale: f32) -> f32 {
    nearest_f32(icon_size(thumb_step(square, scale))) / scale
}

/// A file's latest picture, whatever its size: the key it is held under, and the square it was asked for.
struct Latest {
    key: Key,
}

/// A request out at the source.
struct Request {
    seq: u32,
    lane: String,
    /// The burst it was timed in ([`ThumbRun`]), if its lane was being timed.
    run: Option<u64>,
    /// What was asked, to ask again exactly (a path's case matters inside an archive).
    want: Want,
    /// How often it was asked again after being cancelled while a view still showed it.
    retries: u8,
    /// A prefetch: no view shows it yet, and the status bar's burst doesn't count it.
    ahead: bool,
}

/// A thumbnail cancelled while a view still shows it is asked again this many times at the most, so a source
/// that keeps cancelling can't make a loop.
const MAX_RETRIES: u8 = 3;

/// What one view shows now.
struct Shown {
    lane: String,
    keys: HashSet<Key>,
}

/// A tab's latest burst of thumbnails, from its first request to its last answer (`ThumbRun`): the status bar
/// reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct ThumbRun {
    /// The folder or search shown (`Tab::view_key`) and the view: another one's thumbnails don't count.
    pub scope: String,
    /// When the burst's first request went out.
    pub started: Option<Instant>,
    pub pending: usize,
    /// Thumbnails that came, and from where: core's memory, Windows' cache, or made from the file.
    pub found: usize,
    pub memory: usize,
    pub cache: usize,
    pub made: usize,
    /// Milliseconds the shell spent making them, all told.
    pub made_ms: f64,
    /// From the first request to the last answer, ms.
    pub elapsed_ms: f64,
    id: u64,
}

impl ThumbRun {
    fn start_burst(&mut self) {
        self.started = Some(Instant::now());
        self.pending = 0;
        self.found = 0;
        self.memory = 0;
        self.cache = 0;
        self.made = 0;
        self.made_ms = 0.0;
        self.elapsed_ms = 0.0;
    }
}

/// The thumbnail service: asks the source for what views show, keeps what came, and says what to draw.
pub struct Thumbnails {
    source: Rc<dyn ThumbSource>,
    held: Lru<Key, Held>,
    held_bytes: usize,
    budget: usize,
    latest: Lru<String, Latest>,
    /// How many views show each thumbnail right now (those are never evicted).
    showing: HashMap<Key, u32>,
    viewers: HashMap<EntityId, Shown>,
    wanted: HashMap<Key, Request>,
    /// SVGs being drawn here (they are not asked of the source, so they are not in `wanted`).
    drawing: HashSet<Key>,
    seq: u32,
    runs: HashMap<String, ThumbRun>,
    run_ids: u64,
    /// Pictures let go of that the GPU's atlas may still hold: a view with a window frees them.
    evicted: Vec<Arc<RenderImage>>,
    /// The views are about to be told that pictures arrived (see `arrived`).
    telling: bool,
    _subscriptions: Vec<Subscription>,
}

/// Something worth redrawing for happened (a picture arrived, a burst ended). Views can observe the entity
/// instead; this is for the ones that want to know it was this.
pub struct Arrived;

impl EventEmitter<Arrived> for Thumbnails {}

/// The one service, in a GPUI `Global`.
struct ThumbnailsHandle(Entity<Thumbnails>);

impl Global for ThumbnailsHandle {}

/// The thumbnail service of the app, made on first use over glint-core (or over [`NoThumbs`] before core is up).
pub fn thumbnails(cx: &mut App) -> Entity<Thumbnails> {
    if let Some(handle) = cx.try_global::<ThumbnailsHandle>() {
        return handle.0.clone();
    }
    let source: Rc<dyn ThumbSource> = match cx.try_global::<crate::core_bridge::Core>() {
        Some(core) => Rc::new(CoreThumbs::new(core.app.clone())),
        None => Rc::new(NoThumbs),
    };
    init_with(cx, source)
}

/// [`thumbnails`] over a source of your own (tests, tools). Replaces the service already there.
pub fn init_with(cx: &mut App, source: Rc<dyn ThumbSource>) -> Entity<Thumbnails> {
    let service = cx.new(|cx| Thumbnails::new(source, cx));
    cx.set_global(ThumbnailsHandle(service.clone()));
    service
}

/// Asks again for the EPS files that had no picture, as stet was installed, which draws them.
pub fn ask_for_undrawn(cx: &mut App) {
    if let Some(service) = cx.try_global::<ThumbnailsHandle>().map(|handle| handle.0.clone()) {
        service.update(cx, Thumbnails::ask_for_undrawn);
    }
}

impl Thumbnails {
    /// A service over `source`. A tab that closes lets go of its thumbnails.
    pub fn new(source: Rc<dyn ThumbSource>, cx: &mut Context<Self>) -> Self {
        let mut subscriptions = Vec::new();
        if let Some(explorer) = explorer::try_explorer(cx) {
            subscriptions.push(cx.subscribe(&explorer, |this, _, event: &ExplorerEvent, cx| {
                if let ExplorerEvent::TabClosed { tab, .. } = event {
                    this.forget_lane(&tab.to_string(), cx);
                }
            }));
        }
        Thumbnails {
            source,
            held: Lru::new(),
            held_bytes: 0,
            budget: HELD_BUDGET,
            latest: Lru::new(),
            showing: HashMap::new(),
            viewers: HashMap::new(),
            wanted: HashMap::new(),
            drawing: HashSet::new(),
            seq: 0,
            runs: HashMap::new(),
            run_ids: 0,
            evicted: Vec::new(),
            telling: false,
            _subscriptions: subscriptions,
        }
    }

    /// `viewer` shows exactly `wants` now, for tab `lane`. New thumbnails are asked for in the order `wants` has them,
    /// ones it no longer shows are cancelled unless another view shows them, and the ones it still shows are kept
    /// fresh.
    pub fn show(&mut self, viewer: EntityId, lane: &str, wants: Vec<Want>, cx: &mut Context<Self>) {
        // Each with its place in `wants`.
        let mut new: HashMap<Key, (usize, Want)> = HashMap::with_capacity(wants.len());
        for (place, want) in wants.into_iter().enumerate() {
            new.insert(want.key(), (place, want));
        }
        let old = self.viewers.remove(&viewer);
        let (old_lane, old_keys) = match old {
            Some(old) => (old.lane, old.keys),
            None => (String::new(), HashSet::new()),
        };
        let same_lane = old_lane == lane;

        // Counts first: who shows what after this call.
        for key in &old_keys {
            self.stop_showing(key);
        }
        for key in new.keys() {
            *self.showing.entry(key.clone()).or_insert(0) += 1;
        }

        // Dropped: nobody shows them any more. Only the requests made up to now are cancelled, so the new asks
        // below (a zoomed tile's other size of the same file) are not.
        let mut cancels: HashMap<String, Vec<String>> = HashMap::new();
        for key in old_keys.iter().filter(|key| !same_lane || !new.contains_key(*key)) {
            if self.showing.contains_key(key) {
                continue;
            }
            if let Some(request) = self.wanted.remove(key) {
                self.count(&request, None);
                cancels.entry(request.lane).or_default().push(key.path.clone());
            }
        }
        let up_to = self.seq;
        for (cancelled_lane, paths) in cancels {
            self.source.cancel(&cancelled_lane, Some(paths), up_to);
        }

        // New: held ones are touched, the rest asked for.
        let fresh_for_lane = !same_lane;
        let mut to_ask = Vec::new();
        for (key, (place, want)) in &new {
            if self.held.contains(key) {
                self.held.touch(key);
                continue;
            }
            // Prefetched, and now shown: asked for for real (the service promotes the one it has).
            if self.wanted.get(key).is_some_and(|request| request.ahead) {
                self.wanted.remove(key);
                to_ask.push((*place, key.clone(), want.clone()));
                continue;
            }
            let is_new = fresh_for_lane || !old_keys.contains(key);
            if is_new && !self.wanted.contains_key(key) && !self.drawing.contains(key) {
                to_ask.push((*place, key.clone(), want.clone()));
            }
        }
        // The core makes them in the order they are asked for.
        to_ask.sort_unstable_by_key(|(place, ..)| *place);
        self.viewers.insert(
            viewer,
            Shown {
                lane: lane.to_string(),
                keys: new.into_keys().collect(),
            },
        );
        for (_, key, want) in to_ask {
            self.ask(key, &want, lane, 0, cx);
        }
        self.evict();
    }

    /// Asks for `wants` ahead of need, for tab `lane`: what its view will show once it scrolls on. They go in
    /// the service's lowest lane, behind every real ask, and a picture that arrives is kept like any other
    /// (so the tile has it on its first frame). What is held, already asked or drawn here is left alone.
    pub fn prefetch(&mut self, lane: &str, wants: Vec<Want>, cx: &mut Context<Self>) {
        for want in wants {
            if want.vector {
                continue;
            }
            let key = want.key();
            if self.held.contains(&key) || self.wanted.contains_key(&key) || self.drawing.contains(&key) {
                continue;
            }
            self.send(key, &want, lane, 0, true, cx);
        }
    }

    /// Drops what `lane` asked for ahead of need (the view scrolled the other way, or moved on); real asks stay.
    pub fn cancel_prefetches(&mut self, lane: &str) {
        let before = self.wanted.len();
        self.wanted
            .retain(|_, request| !(request.ahead && request.lane == lane));
        if self.wanted.len() != before {
            self.source.cancel_ahead(lane);
        }
    }

    /// `viewer` is gone (its view was released): what only it showed is cancelled.
    pub fn release(&mut self, viewer: EntityId, cx: &mut Context<Self>) {
        self.show(viewer, "", Vec::new(), cx);
        self.viewers.remove(&viewer);
    }

    /// Everything a tab waits for is dropped, and its views start over with their next `show`: its folder
    /// changed, or the tab closed.
    pub fn forget_lane(&mut self, lane: &str, cx: &mut Context<Self>) {
        self.runs.remove(lane);
        let gone: Vec<Key> = self
            .wanted
            .iter()
            .filter(|(_, request)| request.lane == lane)
            .map(|(key, _)| key.clone())
            .collect();
        for key in gone {
            self.wanted.remove(&key);
        }
        for shown in self.viewers.values_mut().filter(|shown| shown.lane == lane) {
            // Their sets are forgotten so that the next `show` asks for everything again.
            let keys = std::mem::take(&mut shown.keys);
            for key in keys {
                if let Some(n) = self.showing.get_mut(&key) {
                    *n = n.saturating_sub(1);
                    if *n == 0 {
                        self.showing.remove(&key);
                    }
                }
            }
        }
        self.source.cancel(lane, None, self.seq);
        cx.notify();
    }

    /// Asks again for the EPS files that had no picture: at once for those a view shows, and for the others when one
    /// shows them next.
    fn ask_for_undrawn(&mut self, cx: &mut Context<Self>) {
        for (key, held) in self.held.remove_where(|_, held| held.undrawn.is_some()) {
            self.held_bytes = self.held_bytes.saturating_sub(held.cost);
            if let Some((want, lane)) = held.undrawn.zip(self.lane_showing(&key)) {
                self.ask(key, &want, &lane, 0, cx);
            }
        }
    }

    /// The lane of a view that shows `key`, if one does.
    fn lane_showing(&self, key: &Key) -> Option<String> {
        let shown = self.viewers.values().find(|shown| shown.keys.contains(key));
        shown.map(|shown| shown.lane.clone())
    }

    fn stop_showing(&mut self, key: &Key) {
        if let Some(n) = self.showing.get_mut(key) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                self.showing.remove(key);
            }
        }
    }

    fn ask(&mut self, key: Key, want: &Want, lane: &str, retries: u8, cx: &mut Context<Self>) {
        if want.vector {
            self.draw(key, want, cx);
            return;
        }
        self.send(key, want, lane, retries, false, cx);
    }

    /// One request out at the source, for real or as a prefetch.
    fn send(&mut self, key: Key, want: &Want, lane: &str, retries: u8, ahead: bool, cx: &mut Context<Self>) {
        self.seq = self.seq.wrapping_add(1).max(1);
        let seq = self.seq;
        let run = if ahead {
            None
        } else {
            self.runs.get_mut(lane).map(|run| {
                if run.pending == 0 {
                    run.start_burst();
                }
                run.pending += 1;
                run.id
            })
        };
        self.wanted.insert(
            key.clone(),
            Request {
                seq,
                lane: lane.to_string(),
                run,
                want: want.clone(),
                retries,
                ahead,
            },
        );
        let running = self.source.thumbnail(Ask {
            path: want.path.clone(),
            size: want.step,
            modified: want.modified,
            bytes: want.bytes,
            cached_only: want.cached_only,
            lane: lane.to_string(),
            seq,
            ahead,
        });
        let square = want.square;
        cx.spawn(async move |this, cx| {
            let answer = running.await;
            // The pixels are copied into the picture off the UI thread.
            let decoded = cx
                .background_executor()
                .spawn(async move {
                    let thumb = answer?;
                    Ok::<_, CallError>((Header::of(&thumb), thumb.pixels.as_deref().and_then(picture)))
                })
                .await;
            this.update(cx, |this, cx| this.answered(key, seq, square, decoded, cx))
                .ok();
        })
        .detach();
    }

    /// Draws an SVG file on a background thread: no source, no lane, and so no part in the status bar's thumbnail run.
    fn draw(&mut self, key: Key, want: &Want, cx: &mut Context<Self>) {
        self.drawing.insert(key.clone());
        let renderer = cx.svg_renderer();
        let (path, step, square) = (want.path.clone(), want.step, want.square);
        cx.spawn(async move |this, cx| {
            let drawn = cx
                .background_executor()
                .spawn(async move { draw_vector(&path, step, &renderer) })
                .await;
            this.update(cx, |this, cx| {
                this.drawing.remove(&key);
                // A drawing that failed keeps the file's icon.
                if !this.held.contains(&key) {
                    this.hold(key, drawn, Shows::Contents, square, None);
                }
                this.evict();
                this.arrived(cx);
            })
            .ok();
        })
        .detach();
    }

    fn answered(
        &mut self,
        key: Key,
        seq: u32,
        square: f32,
        answer: Result<(Header, Option<Arc<RenderImage>>), CallError>,
        cx: &mut Context<Self>,
    ) {
        // An answer for a request no longer wanted (its view scrolled away, or asked again for the same file) is
        // dropped: it must neither end a newer request nor become the picture.
        if self.wanted.get(&key).map(|request| request.seq) != Some(seq) {
            return;
        }
        match answer {
            Ok((header, image)) => {
                let request = self.wanted.remove(&key);
                if let Some(request) = &request {
                    self.count(request, Some((&header, image.is_some())));
                }
                // A file with no thumbnail yet (online-only, or its handler timed out) is asked again next time
                // it is shown.
                if !self.held.contains(&key) && (image.is_some() || header.lasting) {
                    let want = request.map(|request| request.want);
                    let undrawn = want.filter(|want| image.is_none() && want.eps);
                    self.hold(key, image, header.shows, square, undrawn);
                }
            }
            Err(error) => {
                let request = self.wanted.remove(&key);
                if let Some(request) = &request {
                    self.count(request, None);
                }
                if error == CallError::Cancelled {
                    // Dropped with the tab that asked (it closed or moved on) while a view in another pane
                    // waits: asked again, in that view's tab.
                    if let Some(request) = request.filter(|request| request.retries < MAX_RETRIES)
                        && let Some(lane) = self.lane_showing(&key)
                    {
                        self.ask(key, &request.want, &lane, request.retries + 1, cx);
                    }
                } else {
                    // A thumbnail that failed isn't asked for again.
                    self.hold(key, None, Shows::Contents, square, None);
                }
            }
        }
        self.evict();
        self.arrived(cx);
    }

    /// Pictures arrived: the views that draw them (the grid and the list of each pane, the status bar, the
    /// preview's deck) are told once for all the answers already waiting on the UI thread, not once each. The
    /// telling is a task of its own, queued behind them.
    fn arrived(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.telling, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            this.update(cx, |this, cx| {
                this.telling = false;
                cx.emit(Arrived);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Keeps a picture and what it `shows`, as the file's latest, or that there is none: until stet comes for an
    /// `undrawn` one.
    fn hold(&mut self, key: Key, image: Option<Arc<RenderImage>>, shows: Shows, square: f32, undrawn: Option<Want>) {
        let px = image.as_deref().map_or((0, 0), pixels_of);
        let bytes = (px.0 as usize).saturating_mul(px.1 as usize).saturating_mul(4);
        let cost = if bytes == 0 { NONE_COST } else { bytes };
        // The file's first picture fades in over its icon; one that replaces another size's doesn't.
        let pictured = image.is_some() || shows == Shows::Folder;
        let since = (pictured && !self.latest.contains(&key.path)).then(Instant::now);
        if pictured {
            self.latest.insert(key.path.clone(), Latest { key: key.clone() });
        }
        self.held_bytes += cost;
        if let Some(old) = self.held.insert(
            key,
            Held {
                since,
                image,
                shows,
                px,
                square,
                undrawn: undrawn.map(Box::new),
                cost,
            },
        ) {
            self.held_bytes = self.held_bytes.saturating_sub(old.cost);
            self.evicted.extend(old.image);
        }
    }

    /// Lets go of the least recently shown pictures while over budget; the ones on screen stay, and so do those that
    /// stand in for one on screen that is still to come.
    fn evict(&mut self) {
        if self.held_bytes > self.budget {
            let real = self.wanted.iter().filter(|(_, request)| !request.ahead);
            let coming: HashSet<&str> = real
                .map(|(key, _)| key)
                .chain(&self.drawing)
                .map(|key| key.path.as_str())
                .collect();
            let stands_in = |key: &Key| {
                coming.contains(key.path.as_str())
                    && self.latest.get(&key.path).is_some_and(|latest| latest.key == *key)
            };
            while self.held_bytes > self.budget {
                let kept = |key: &Key, _: &Held| self.showing.contains_key(key) || stands_in(key);
                let Some((_, gone)) = self.held.pop_oldest(kept) else {
                    break;
                };
                self.held_bytes = self.held_bytes.saturating_sub(gone.cost);
                self.evicted.extend(gone.image);
            }
        }
        while self.latest.len() > LATEST_FILES {
            let Some(_) = self.latest.pop_oldest(|_, _| false) else {
                break;
            };
        }
    }

    /// The pictures let go of since the last call. A view with a window frees them from the GPU's atlas with
    /// `kit::release_images`, once per frame.
    pub fn take_evicted(&mut self) -> Vec<Arc<RenderImage>> {
        std::mem::take(&mut self.evicted)
    }

    /// What a tile of `square` logical pixels draws for `entry` at a window `scale` (device pixels to one): this
    /// size's picture, else another size's as a stand-in while it comes (unless far smaller), else the icon.
    #[must_use]
    pub fn look(&self, entry: &FileEntry, square: f32, scale: f32) -> Look {
        self.look_over(entry, square, scale, Duration::ZERO)
    }

    /// [`Thumbnails::look`], with a file's first picture fading in for a moment after it comes ([`Drawn::shown`]
    /// under 1). The view that draws it must keep drawing while [`Look::arriving`] says so
    /// (`window.request_animation_frame()`), or the picture would stay half there.
    #[must_use]
    pub fn look_arriving(&self, entry: &FileEntry, square: f32, scale: f32) -> Look {
        self.look_over(entry, square, scale, ARRIVE)
    }

    /// [`Thumbnails::look_arriving`], with the picture taking `arrives` to come.
    #[must_use]
    pub fn look_over(&self, entry: &FileEntry, square: f32, scale: f32, arrives: Duration) -> Look {
        let shown = |since: &Option<Instant>| match since.filter(|_| !arrives.is_zero()) {
            Some(since) => (since.elapsed().as_secs_f32() / arrives.as_secs_f32()).min(1.),
            None => 1.,
        };
        with_key(entry, square, scale, |key| {
            match self.held.get_by::<dyn KeyParts>(key) {
                // This size's picture is in.
                Some(Held {
                    image: Some(image),
                    shows,
                    px,
                    since,
                    ..
                }) => {
                    let (w, h) = (nearest_f32(px.0) / scale, nearest_f32(px.1) / scale);
                    let (width, height) = fit(w, h, square, square, false);
                    Look::Picture(Drawn {
                        image: image.clone(),
                        icon: *shows == Shows::Icon,
                        width,
                        height,
                        shown: shown(since),
                    })
                }
                Some(Held {
                    shows: Shows::Folder,
                    since,
                    ..
                }) => Look::Folder(shown(since)),
                // It has none, for good: the icon.
                Some(Held { image: None, .. }) => Look::Icon,
                None => self.stand_in(key.path, square, scale),
            }
        })
        .unwrap_or(Look::Icon)
    }

    /// Whether `entry` is known to have no picture.
    #[must_use]
    pub fn has_none(&self, entry: &FileEntry, square: f32, scale: f32) -> bool {
        with_key(entry, square, scale, |key| {
            let held = self.held.get_by::<dyn KeyParts>(key);
            held.is_some_and(|held| held.image.is_none())
        })
        .unwrap_or(true)
    }

    /// Whether `entry`'s picture of this size was asked for and isn't in yet.
    #[must_use]
    pub fn is_coming(&self, entry: &FileEntry, square: f32, scale: f32) -> bool {
        with_key(entry, square, scale, |key| {
            let key: &dyn KeyParts = key;
            self.wanted.contains_key(key) || self.drawing.contains(key)
        })
        .unwrap_or(false)
    }

    fn stand_in(&self, path: &str, square: f32, scale: f32) -> Look {
        let Some(latest) = self.latest.get_by::<str>(path) else {
            return Look::Icon;
        };
        // Not far smaller than the square (a picture a quarter of its size or less would be blown up).
        match self.held.get(&latest.key) {
            Some(Held {
                shows: Shows::Folder, ..
            }) => Look::Folder(1.),
            Some(Held {
                image: Some(image),
                shows,
                px,
                square: asked,
                ..
            }) if asked * 4.0 >= square => {
                let icon = *shows == Shows::Icon;
                let (w, h) = (nearest_f32(px.0) / scale, nearest_f32(px.1) / scale);
                // An icon fills a smaller square, in the middle of the tile's.
                let (filled, fills) = if icon {
                    (icon_square(*asked, scale), icon_square(square, scale))
                } else {
                    (*asked, square)
                };
                let (width, height) = fit(w, h, filled, fills, true);
                Look::StandIn(Drawn {
                    image: image.clone(),
                    icon,
                    width,
                    height,
                    shown: 1.,
                })
            }
            _ => Look::Icon,
        }
    }

    /// A view (grid, or list with thumbnails) opens `scope` in tab `lane`: its thumbnails are timed from here.
    pub fn time(&mut self, lane: &str, scope: &str, cx: &mut Context<Self>) {
        if self.runs.get(lane).is_some_and(|run| run.scope == scope) {
            return;
        }
        self.run_ids += 1;
        let mut run = ThumbRun {
            scope: scope.to_string(),
            started: None,
            pending: 0,
            found: 0,
            memory: 0,
            cache: 0,
            made: 0,
            made_ms: 0.0,
            elapsed_ms: 0.0,
            id: self.run_ids,
        };
        run.start_burst();
        self.runs.insert(lane.to_string(), run);
        cx.notify();
    }

    /// A tab's latest burst, for the status bar.
    #[must_use]
    pub fn run(&self, lane: &str) -> Option<&ThumbRun> {
        self.runs.get(lane)
    }

    /// Counts an answer in its burst; `None` for a request dropped (scrolled away), which ends the burst
    /// without counting (`count`). What isn't a picture of what is in the file isn't counted either.
    fn count(&mut self, request: &Request, answer: Option<(&Header, bool)>) {
        let Some(id) = request.run else { return };
        let Some(run) = self.runs.get_mut(&request.lane).filter(|run| run.id == id) else {
            return;
        };
        run.pending = run.pending.saturating_sub(1);
        if let Some((header, has_picture)) = answer {
            run.elapsed_ms = run.started.map_or(0.0, |at| at.elapsed().as_secs_f64() * 1000.0);
            if has_picture && header.shows == Shows::Contents {
                run.found += 1;
                match header.from {
                    Origin::Memory => run.memory += 1,
                    Origin::Cache => run.cache += 1,
                    Origin::Made => {
                        run.made += 1;
                        run.made_ms += f64::from(header.ms);
                    }
                }
            }
        }
    }

    /// How many thumbnails (pictures and "none"s) are on hand.
    #[cfg(test)]
    #[must_use]
    pub fn held_count(&self) -> usize {
        self.held.len()
    }

    /// How many requests are out (SVGs being drawn included).
    #[cfg(test)]
    #[must_use]
    pub fn pending_count(&self) -> usize {
        self.wanted.len() + self.drawing.len()
    }

    /// The decoded bytes held, against the budget.
    #[cfg(test)]
    #[must_use]
    pub fn held_bytes(&self) -> usize {
        self.held_bytes
    }

    /// Changes the budget (tests).
    #[cfg(test)]
    pub fn set_budget(&mut self, bytes: usize) {
        self.budget = bytes;
    }
}

#[cfg(test)]
pub(super) mod tests;
