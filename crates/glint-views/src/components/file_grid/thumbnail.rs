//! Thumbnails for tiles and rows: the service that asks glint-core for them and keeps the decoded pictures.
//!
//! A view gives [`Thumbnails::show`] the whole set it shows whenever its range or rows change. The service asks for
//! what is new, cancels what is gone unless another view shows it, and touches what stays, so it is evicted last.
//! Pictures are held by decoded bytes, and a thumbnail that came back empty but may come later is asked again only
//! after it leaves the set and returns. The pixels are straight-alpha BGRA, as GPUI draws them, shared by every tile
//! that shows them. Each frame the view frees what was evicted ([`Thumbnails::take_evicted`]). A picture that no view
//! has shown for two to four minutes is let go of, here, in glint-core and in the GPU's atlas
//! (`Thumbnails::let_go_unshown`).
//!
//! Where a plugin draws the files of a type (`drawers`), its code is asked first, and glint-core once that has nothing. A
//! picture that may be another by now (`Thumbnails::renew`) stays until the new one is there. So does the small picture that
//! a camera saved in a photo, which is shown while the thumbnail is made (`Thumbnails::comes_early`).

use crate::components::preview::picture::drawing;
use crate::components::row_facts::on_this_disk;
use crate::core_bridge::{self, CallError};
use crate::explorer::{self, ExplorerEvent};
use crate::kit::prelude::*;
use crate::plugins::{self, agreed_to, backend, making};
use crate::theme;
use drawers::{Drawers, extension_of};
use glint_core::plugins::Error;
use glint_core::thumbs::can_come_early;
use glint_model::entries::{FileEntry, is_locked, is_off_disk, is_online_only};
use glint_model::file_types::{Kind, has_own_icon};
use glint_model::grid::{icon_size, thumb_step};
use glint_model::num::{nearest_f32, saturating_i32};
use glint_win::shell::device::is_on_device;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

mod drawers;
mod look;
mod lru;
mod source;

#[cfg(test)]
pub(crate) use look::GIVEN_ICON;
pub(super) use look::has_windows_folders;
use look::{ARRIVE, is_sheet};
pub use look::{Corners, Drawn, Face, Look, corners, fit, icon_across, lowered, picture_of, thumbnail_square};
pub(crate) use lru::Lru;
#[cfg(test)]
pub(crate) use source::Fut;
pub use source::{Ask, CoreThumbs, NoThumbs, Origin, Shows, ThumbSource, Thumbnail};

/// A decoded picture's budget: about 1,100 tiles' worth at the grid's medium size, ten screenfuls or more, and 40 at its
/// biggest, a few. Pictures on screen are always kept (`HELD_BUDGET`).
const HELD_BUDGET: usize = 48 << 20;

/// How often the pictures that no view has shown since the time before are let go of (`Thumbnails::let_go_unshown`):
/// one stays for this long to twice this long after a view last showed it. Coming back to a folder within that time
/// finds its pictures here. After it they come from Windows' cache again: 20 to 50 ms for what a window shows.
const REST: Duration = Duration::from_secs(120);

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
    /// Whether all of the file is on this PC where its path says, so that a plugin can draw it.
    pub is_here: bool,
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
            is_here: on_this_disk(entry) && !is_online_only(entry),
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
/// so an item whose path isn't Unicode keeps its icon. So does a program in an archive or on a phone: all of it would be
/// copied out for the icon.
fn picture_path(entry: &FileEntry) -> Option<&str> {
    if entry.dir || is_locked(entry) || (is_off_disk(entry) && has_own_icon(entry)) {
        return None;
    }
    entry.path.to_str()
}

/// Whether the service draws this file itself: an SVG of up to 4 MB, not inside an archive nor on a phone. A cloud file
/// that isn't on this PC is not drawn (reading it would download it): it asks Windows' cache like any other file.
#[must_use]
pub fn is_vector(entry: &FileEntry) -> bool {
    is_eligible(entry)
        && matches!(entry.ext(), "svg" | "svgz")
        && !is_off_disk(entry)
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
    /// Whether the picture is a sheet ([`Drawn::is_sheet`]).
    is_sheet: bool,
    /// The picture's size in device pixels.
    px: (u32, u32),
    /// The square it was asked for, in logical pixels.
    square: f32,
    /// Whether there is no other one while the file is as it is. A plugin's can go by other files too, and where a plugin
    /// had nothing it may have something later on.
    lasts: bool,
    /// Whether there may be another by now, as for the small picture in a photo. A view that shows it asks again.
    is_old: bool,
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

/// A request out at the source, or at a plugin before that.
struct Request {
    seq: u32,
    lane: String,
    /// The burst it was timed in ([`ThumbRun`]), if its lane was being timed.
    run: Option<u64>,
    /// How often it was asked again after being cancelled while a view still showed it.
    retries: u8,
    /// A prefetch: no view shows it yet, and the status bar's burst doesn't count it.
    ahead: bool,
    /// The plugin that draws it had nothing, so it is out at the source.
    is_without: bool,
    /// The plugin that draws it. It stops once nobody wants the picture any more.
    _draws: Option<Task<()>>,
}

/// What came of a request: what there is to say of the thumbnail, and its picture unless the file has none.
type Answer = Result<(Header, Option<Arc<RenderImage>>), CallError>;

/// The `answer` with its picture. The pixels are copied into that off the UI thread.
///
/// # Errors
///
/// When there was no answer.
async fn decoded(answer: Result<Thumbnail, CallError>, cx: &AsyncApp) -> Answer {
    let decodes = cx.background_executor().spawn(async move {
        let thumb = answer?;
        Ok((Header::of(&thumb), thumb.pixels.as_deref().and_then(picture)))
    });
    decodes.await
}

/// A thumbnail cancelled while a view still shows it is asked again this many times at the most, so a source
/// that keeps cancelling can't make a loop.
const MAX_RETRIES: u8 = 3;

/// What one view shows now.
struct Shown {
    lane: String,
    /// Each with its place in the view.
    wants: HashMap<Key, (usize, Want)>,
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
    drawers: Drawers,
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
    /// How recent the latest use of a picture was ([`Lru::now`]) at the last round of `let_go_unshown`.
    rested: u64,
    /// The rounds of `let_go_unshown` are under way (`rest_later`).
    resting: bool,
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
    let source: Rc<dyn ThumbSource> = match cx.try_global::<core_bridge::Core>() {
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

/// Has the service `act`, if somebody has made it.
fn with_service(cx: &mut App, act: impl FnOnce(&mut Thumbnails, &mut Context<Thumbnails>)) {
    if let Some(service) = cx.try_global::<ThumbnailsHandle>().map(|handle| handle.0.clone()) {
        service.update(cx, act);
    }
}

/// Asks again for the EPS files that had no picture, as stet was installed, which draws them.
pub fn ask_for_undrawn(cx: &mut App) {
    let has_none = |held: &Held| held.image.is_none();
    let is_undrawn = |path: &str, held: Option<&Held>| extension_of(path) == "eps" && held.is_none_or(has_none);
    with_service(cx, |service, cx| service.renew(is_undrawn, cx));
}

/// Asks again for what the plugin called `id` draws, as that was changed.
pub(crate) fn draw_anew(id: &str, cx: &mut App) {
    with_service(cx, |service, cx| {
        service.drawers.begin_anew();
        let types = service.drawers.types_of(id);
        service.renew(|path, _| types.contains(extension_of(path)), cx);
    });
}

/// The person comes back to the window. Something has changed meanwhile around some of the pictures in sight that go by
/// other files too.
pub(crate) fn come_back(cx: &mut App) {
    with_service(cx, |service, cx| service.renew(|_, _| false, cx));
}

/// The person wants to see all anew: each picture may be another that can be another while its file is as it is.
pub(crate) fn refresh(cx: &mut App) {
    with_service(cx, |service, cx| {
        service.drawers.begin_anew();
        service.renew(|_, held| held.is_some_and(|held| !held.lasts), cx);
    });
}

impl Thumbnails {
    /// A service over `source`. A tab that closes lets go of its thumbnails.
    pub fn new(source: Rc<dyn ThumbSource>, cx: &mut Context<Self>) -> Self {
        let known = plugins::known(cx);
        let mut subscriptions = vec![cx.observe(&known, |this, known, cx| {
            let drawers = Drawers::of(known.read(cx));
            this.are_drawn_by(drawers, cx);
        })];
        if let Some(explorer) = explorer::try_explorer(cx) {
            subscriptions.push(
                cx.subscribe(&explorer, |this, _, event: &ExplorerEvent, cx| match event {
                    ExplorerEvent::TabClosed { tab, .. } => this.forget_lane(&tab.to_string(), cx),
                    ExplorerEvent::ListingChanged { same, .. } => this.are_older(*same),
                    // A phone may have the thumbnails now that it didn't give while it was copied from.
                    ExplorerEvent::ListAgain => {
                        this.ask_again(|path, held| held.is_none() && is_on_device(Path::new(path)), cx);
                    }
                    _ => {}
                }),
            );
        }
        Thumbnails {
            source,
            drawers: Drawers::of(known.read(cx)),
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
            rested: 0,
            resting: false,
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
        let (old_lane, old_wants) = match old {
            Some(old) => (old.lane, old.wants),
            None => (String::new(), HashMap::new()),
        };
        let same_lane = old_lane == lane;

        // Counts first: who shows what after this call.
        for key in old_wants.keys() {
            self.stop_showing(key);
        }
        for key in new.keys() {
            *self.showing.entry(key.clone()).or_insert(0) += 1;
        }

        // Dropped: nobody shows them any more. Only the requests made up to now are cancelled, so the new asks
        // below (a zoomed tile's other size of the same file) are not.
        let gone = old_wants.keys().filter(|key| !self.showing.contains_key(*key));
        let gone: Vec<&Key> = gone.collect();
        self.take_back(gone);

        // New: held ones are touched, the rest asked for, and those that there may be another of by now.
        let fresh_for_lane = !same_lane;
        let mut to_ask = Vec::new();
        for (key, (place, want)) in &new {
            if let Some(is_old) = self.held.get(key).map(|held| held.is_old) {
                self.held.touch(key);
                if !is_old {
                    continue;
                }
            }
            // Prefetched, and now shown: asked for for real (the service promotes the one it has).
            if self.wanted.get(key).is_some_and(|request| request.ahead) {
                self.wanted.remove(key);
                to_ask.push((*place, key.clone(), want.clone()));
                continue;
            }
            let is_new = fresh_for_lane || !old_wants.contains_key(key);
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
                wants: new,
            },
        );
        for (_, key, want) in to_ask {
            self.ask(key, &want, lane, 0, cx);
        }
        self.evict();
    }

    /// Asks for `wants` ahead of need, for tab `lane`: what its view will show once it scrolls on. They go in
    /// the service's lowest lane, behind every real ask, and a picture that arrives is kept like any other
    /// (so the tile has it on its first frame). What is held, already asked or drawn here is left alone, and so is what
    /// a plugin draws, whose code does one thing after another.
    pub fn prefetch(&mut self, lane: &str, wants: Vec<Want>, cx: &mut Context<Self>) {
        for want in wants {
            if want.vector || self.drawer_of(&want).is_some() {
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
        self.drawers.begin_anew();
        let gone: Vec<Key> = self
            .wanted
            .iter()
            .filter(|(_, request)| request.lane == lane)
            .map(|(key, _)| key.clone())
            .collect();
        for key in &gone {
            self.wanted.remove(key);
        }
        let of_lane = self.viewers.values_mut().filter(|shown| shown.lane == lane);
        // Their sets are forgotten so that the next `show` asks for everything again.
        let wants: Vec<Key> = of_lane
            .flat_map(|shown| std::mem::take(&mut shown.wants).into_keys())
            .collect();
        for key in &wants {
            self.stop_showing(key);
        }
        self.source.cancel(lane, None, self.seq);
        // A view in another tab can wait for one of them.
        for key in gone {
            if let Some((want, lane)) = self.shown(&key) {
                self.ask(key, &want, &lane, 0, cx);
            }
        }
        cx.notify();
    }

    /// Takes back the requests for these.
    fn take_back<'a>(&mut self, keys: impl IntoIterator<Item = &'a Key>) {
        let mut cancels: HashMap<String, Vec<String>> = HashMap::new();
        for key in keys {
            if let Some(request) = self.wanted.remove(key) {
                self.count(&request, None);
                cancels.entry(request.lane).or_default().push(key.path.clone());
            }
        }
        for (lane, paths) in cancels {
            self.source.cancel(&lane, Some(paths), self.seq);
        }
    }

    /// There may be another picture by now of each file that `is_meant` tells, by its path in lower case and what is held of
    /// it. Those that a view shows are asked for again at once, and the others when one shows them next.
    fn renew(&mut self, is_meant: impl Fn(&str, Option<&Held>) -> bool, cx: &mut Context<Self>) {
        for (key, held) in self.held.iter_mut() {
            held.is_old |= is_meant(&key.path, Some(held));
        }
        let under_way = self.wanted.keys().filter(|key| is_meant(&key.path, None));
        let under_way: Vec<Key> = under_way.cloned().collect();
        self.take_back(&under_way);
        let is_wanted = |path: &str, held: Option<&Held>| match held {
            Some(held) => held.is_old,
            None => is_meant(path, None),
        };
        self.ask_again(is_wanted, cx);
    }

    /// Asks again for each file that a view shows and `is_wanted` tells, by its path in lower case and what is held of it.
    /// Not where it is asked for already.
    fn ask_again(&mut self, is_wanted: impl Fn(&str, Option<&Held>) -> bool, cx: &mut Context<Self>) {
        let mut to_ask = Vec::new();
        for shown in self.viewers.values() {
            let wants = shown.wants.iter();
            let wants = wants.filter(|(key, _)| is_wanted(&key.path, self.held.get(*key)));
            to_ask.extend(wants.map(|(key, (place, want))| (*place, key.clone(), want.clone(), shown.lane.clone())));
        }
        to_ask.sort_unstable_by_key(|(place, ..)| *place);
        for (_, key, want, lane) in to_ask {
            if !self.wanted.contains_key(&key) && !self.drawing.contains(&key) {
                self.ask(key, &want, &lane, 0, cx);
            }
        }
    }

    /// A folder is listed, or anew because something `has_changed` in it: a picture that goes by other files too may be
    /// another by now. Those in sight are only asked for again once the person comes back, as a folder can change all the
    /// time.
    fn are_older(&mut self, has_changed: bool) {
        for (key, held) in self.held.iter_mut() {
            held.is_old |= !held.lasts && (has_changed || !self.showing.contains_key(key));
        }
    }

    /// These `drawers` have the word from now on. The files on which another plugin has it than before are drawn anew.
    fn are_drawn_by(&mut self, drawers: Drawers, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.drawers, drawers);
        let others = self.drawers.others_than(&before);
        if !others.is_empty() {
            self.renew(|path, _| others.contains(extension_of(path)), cx);
        }
    }

    /// The id of the plugin that draws what is wanted, if there is one.
    fn drawer_of(&self, want: &Want) -> Option<&str> {
        self.drawers.of_file(&want.path).filter(|_| want.is_here)
    }

    /// What a view that shows `key` wants there, and its lane, if one does.
    fn shown(&self, key: &Key) -> Option<(Want, String)> {
        let mut each = self.viewers.values();
        each.find_map(|shown| Some((shown.wants.get(key)?.1.clone(), shown.lane.clone())))
    }

    fn stop_showing(&mut self, key: &Key) {
        if let Some(n) = self.showing.get_mut(key) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                self.showing.remove(key);
                // Shown until now: it is the last to make room, and stays for a while yet (`let_go_unshown`).
                self.held.touch(key);
            }
        }
    }

    fn ask(&mut self, key: Key, want: &Want, lane: &str, retries: u8, cx: &mut Context<Self>) {
        if want.vector && self.drawer_of(want).is_none() {
            self.draw(key, want, cx);
            return;
        }
        self.send(key, want, lane, retries, false, cx);
    }

    /// One request out, for real or as a prefetch: at the plugin that draws the file, if there is one, or else at the
    /// source.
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
        let ask = Ask {
            path: want.path.clone(),
            size: want.step,
            modified: want.modified,
            bytes: want.bytes,
            cached_only: want.cached_only,
            lane: lane.to_string(),
            seq,
            ahead,
        };
        let draws = if let Some(plugin) = self.drawer_of(want) {
            Some(Self::ask_plugin(plugin.to_owned(), key.clone(), ask, want.square, cx))
        } else {
            let is_early = !ahead && self.comes_early(&key, want);
            self.ask_source(key.clone(), ask, want.square, is_early, cx);
            None
        };
        self.wanted.insert(
            key,
            Request {
                seq,
                lane: lane.to_string(),
                run,
                retries,
                ahead,
                is_without: false,
                _draws: draws,
            },
        );
    }

    /// Whether the small picture in what is wanted is shown until the thumbnail is there: that of a large photo of which no
    /// picture is here to stand in.
    fn comes_early(&self, key: &Key, want: &Want) -> bool {
        want.is_here
            && can_come_early(&want.path, want.bytes, want.step)
            && matches!(self.stand_in(&key.path, want.square, 1.), Look::Icon)
    }

    /// Asks the source, also for the small picture in a photo if `is_early`.
    fn ask_source(&self, key: Key, ask: Ask, square: f32, is_early: bool, cx: &mut Context<Self>) {
        let seq = ask.seq;
        let (running, small) = if is_early {
            let (early, small) = core_bridge::stream();
            (self.source.thumbnail_after(ask, early), Some(small))
        } else {
            (self.source.thumbnail(ask), None)
        };
        cx.spawn(async move |this, cx| {
            // Without one, that ends with the answer.
            if let Some(small) = small
                && let Ok(small) = small.recv().await
            {
                let small = decoded(Ok(small), cx).await;
                this.update(cx, |this, cx| this.came_early(&key, seq, square, small, cx))
                    .ok();
            }
            let answer = decoded(running.await, cx).await;
            this.update(cx, |this, cx| this.answered(key, seq, square, answer, cx))
                .ok();
        })
        .detach();
    }

    /// Has the code of the `plugin` draw the file that `ask` is about.
    fn ask_plugin(plugin: String, key: Key, ask: Ask, square: f32, cx: &mut Context<Self>) -> Task<()> {
        let agreed = agreed_to(&plugin, cx);
        let drawing = backend(cx).thumbnail(plugin.clone(), ask.path.clone().into(), ask.size, agreed);
        cx.spawn(async move |this, cx| {
            let drawn = drawing.await;
            let error = drawn.as_ref().err();
            this.update(cx, |this, cx| this.has_drawn(&plugin, error, cx)).ok();
            if let Ok(Some(thumb)) = drawn {
                let answer = decoded(Ok(thumb), cx).await;
                this.update(cx, |this, cx| this.answered(key, ask.seq, square, answer, cx))
                    .ok();
            } else {
                this.update(cx, |this, cx| this.goes_on_without(key, ask, square, cx))
                    .ok();
            }
        })
    }

    /// The plugin called `id` has drawn something or had nothing, or it gave no answer because of this `error`. It isn't
    /// asked any more once that was so too often.
    fn has_drawn(&mut self, id: &str, error: Option<&Error>, cx: &mut Context<Self>) {
        if let Some(error) = error {
            making::has_failed(id, error, cx);
        }
        if self.drawers.has_answered(id, error) {
            let types = self.drawers.types_of(id);
            self.renew(|path, held| held.is_none() && types.contains(extension_of(path)), cx);
        }
    }

    /// The plugin has nothing for what `ask` is about: it is drawn as if there were none.
    fn goes_on_without(&mut self, key: Key, ask: Ask, square: f32, cx: &mut Context<Self>) {
        let Some(request) = self.wanted.get_mut(&key).filter(|request| request.seq == ask.seq) else {
            return;
        };
        request.is_without = true;
        match self.shown(&key) {
            Some((want, _)) if want.vector => {
                self.take_back([&key]);
                self.draw(key, &want, cx);
            }
            _ => self.ask_source(key, ask, square, false, cx),
        }
    }

    /// Draws an SVG file on a background thread: no source, no lane, and so no part in the status bar's thumbnail run.
    fn draw(&mut self, key: Key, want: &Want, cx: &mut Context<Self>) {
        self.drawing.insert(key.clone());
        let lasts = self.drawer_of(want).is_none();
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
                this.hold(key, drawn, Shows::Contents, square, lasts);
                this.evict();
                this.rest_later(cx);
                this.arrived(cx);
            })
            .ok();
        })
        .detach();
    }

    /// The `small` picture in a photo is there, which the request `seq` is still out for.
    fn came_early(&mut self, key: &Key, seq: u32, square: f32, small: Answer, cx: &mut Context<Self>) {
        let is_wanted = self.wanted.get(key).is_some_and(|request| request.seq == seq);
        let Ok((header, Some(image))) = small else {
            return;
        };
        if !is_wanted || self.held.contains(key) {
            return;
        }
        self.hold(key.clone(), Some(image), header.shows, square, false);
        if let Some(held) = self.held.get_mut(key) {
            held.is_old = true;
        }
        self.evict();
        self.rest_later(cx);
        self.arrived(cx);
    }

    fn answered(&mut self, key: Key, seq: u32, square: f32, answer: Answer, cx: &mut Context<Self>) {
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
                if image.is_some() || header.lasting {
                    let is_without = request.is_some_and(|request| request.is_without);
                    self.hold(key, image, header.shows, square, header.lasting && !is_without);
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
                        && let Some((want, lane)) = self.shown(&key)
                    {
                        self.ask(key, &want, &lane, request.retries + 1, cx);
                    }
                } else {
                    // A thumbnail that failed isn't asked for again.
                    self.hold(key, None, Shows::Contents, square, true);
                }
            }
        }
        self.evict();
        self.rest_later(cx);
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

    /// Keeps a picture and what it `shows`, as the file's latest, or that there is none. An old one makes room for it.
    /// Whether it is the only one for the file as it is says `lasts`.
    fn hold(&mut self, key: Key, image: Option<Arc<RenderImage>>, shows: Shows, square: f32, lasts: bool) {
        let px = image.as_deref().map_or((0, 0), pixels_of);
        let is_sheet = image.as_deref().is_some_and(is_sheet);
        let bytes = (px.0 as usize).saturating_mul(px.1 as usize).saturating_mul(4);
        let cost = if bytes == 0 { NONE_COST } else { bytes };
        // The file's first picture fades in over its icon; one that replaces another size's doesn't. One that takes the place
        // of a small one goes on with that.
        let pictured = image.is_some() || shows == Shows::Folder;
        let before = self.held.get(&key).and_then(|small| small.since);
        let since = if self.latest.contains(&key.path) {
            before
        } else {
            Some(Instant::now())
        };
        let since = since.filter(|_| pictured);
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
                is_sheet,
                px,
                square,
                lasts,
                is_old: false,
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

    /// Has the pictures that nothing shows let go of every [`REST`] from now on (`let_go_unshown`), until none is held
    /// and two more rounds have passed: by then the source has let go of what it was last asked for, too.
    fn rest_later(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.resting, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let mut empty = 0;
            loop {
                cx.background_executor().timer(REST).await;
                let goes_on = this.update(cx, |this, cx| {
                    empty = if this.let_go_unshown(cx) { 0 } else { empty + 1 };
                    this.resting = empty < 2;
                    this.resting
                });
                if !goes_on.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Lets go of the pictures that no view has shown since the round before this one, and has the source do the same
    /// with what it keeps: a picture costs its bytes here, there and in the GPU's atlas, and a folder of photos left
    /// behind kept all three for as long as Glint ran. The latest picture of a file in sight stays: it stands in for
    /// the size its view asks for, also when that one never comes. Whether a picture is still held.
    fn let_go_unshown(&mut self, cx: &mut Context<Self>) -> bool {
        self.source.let_go_unused();
        let before = std::mem::replace(&mut self.rested, self.held.now());
        let in_sight: HashSet<&str> = self.showing.keys().map(|key| key.path.as_str()).collect();
        let rests = |key: &&Key| {
            let is_latest = || self.latest.get(&key.path).is_some_and(|latest| latest.key == **key);
            let stands_in = in_sight.contains(key.path.as_str()) && is_latest();
            !self.showing.contains_key(*key) && !stands_in
        };
        let gone: Vec<Key> = self.held.used_until(before).filter(rests).cloned().collect();
        let mut pictures = Vec::new();
        for key in &gone {
            if let Some(held) = self.held.remove(key) {
                self.held_bytes = self.held_bytes.saturating_sub(held.cost);
                pictures.extend(held.image);
            }
        }
        // Taken out of every window's atlas here: a view would only do it with its next frame, and a window that shows
        // none of them may draw none for a long time.
        let windows = if pictures.is_empty() { Vec::new() } else { cx.windows() };
        for window in windows {
            let freed = window.update(cx, |_, window, _| {
                for picture in &pictures {
                    if let Err(error) = window.drop_image(picture.clone()) {
                        glint_core::crash::note(format_args!("couldn't free a thumbnail's GPU memory: {error}"));
                    }
                }
            });
            // A window that closed meanwhile has no atlas any more.
            freed.ok();
        }
        self.held.len() > 0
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
                    is_sheet,
                    px,
                    since,
                    ..
                }) => {
                    let (w, h) = (nearest_f32(px.0) / scale, nearest_f32(px.1) / scale);
                    let (width, height) = fit(w, h, square, square, false);
                    Look::Picture(Drawn {
                        image: image.clone(),
                        icon: *shows == Shows::Icon,
                        is_sheet: *is_sheet,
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
                is_sheet,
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
                    is_sheet: *is_sheet,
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
            if run.pending == 0 {
                crate::perf::say(|| {
                    let (at, found, memory) = (run.elapsed_ms, run.found, run.memory);
                    let (cache, made) = (run.cache, run.made);
                    format!("thumbs in at={at:.2} pictures={found} memory={memory} cache={cache} made={made}")
                });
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
