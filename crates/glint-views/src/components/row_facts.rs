//! Tags and media facts for the rows a view shows, read in batches through core and kept per folder.
//!
//! A view asks for the entries it draws (`RowFacts::ask`, once a frame) and draws from what is kept
//! ([`RowFacts::marks_of`], [`RowFacts::media_of`], [`media_cells`]). Asking again for what is read, or being read,
//! costs a lookup. Only the rows shown and a few ahead are read, so a folder of 10,000 files scrolls like one of ten;
//! a sort, group or filter by what rows hold needs every row's, which [`super::marked`] reads whole.
//! A few folders are kept, each up to [`MOST_PER_FOLDER`] reads. A listing or a tag change reads the rows on screen
//! again while the old dots keep showing, and a failed read says nothing: the rows stay unread and are asked again a
//! few times, then once the folder is listed again.
//! Reads run on core's runtime, never on the UI thread. Tests give `init_with` fakes, whose reads run in place.

use crate::components::preview::details::has_details;
use crate::explorer::tags::{self, Backend, Fut, TagsChanged};
use crate::explorer::{self, ExplorerEvent, Tab};
use crate::i18n;
use crate::kit::prelude::*;
use crate::t;
use glint_core::host::async_runtime::{self, JoinError};
use glint_core::media::{Medium, medium_of};
use glint_model::columns::clock_time;
use glint_model::entries::{FileEntry, MediaFacts, is_off_disk, is_recycled};
use glint_model::format::{format_date, format_frame_rate, format_full_date};
use glint_model::marks::Marks;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// How many paths one `tags_read` call is given.
const TAGS_BATCH: usize = 200;
/// How many files one `media_details_many` call is given.
const MEDIA_BATCH: usize = 300;
/// How many folders' reads are kept (two panes, a few tabs).
const KEEP_FOLDERS: usize = 8;
/// The most reads a folder keeps; past it the folder starts over (the rows on screen are read again).
pub const MOST_PER_FOLDER: usize = 20_000;
/// How many times a read that failed is asked again before the folder is listed again.
const READ_RETRIES: u8 = 2;
/// The folders drawn by themselves are kept as those of a folder of this name, which no view has.
const BY_THEMSELVES: &str = "by themselves";
/// The same for the folders that views show as small icons ([`RowFacts::ask_in_passing`]).
const IN_PASSING: &str = "in passing";

/// Which files to read what they say about themselves for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Media {
    /// None: no media column is shown.
    #[default]
    None,
    /// Photos, videos and songs.
    All,
}

impl Media {
    /// Whether the details of `entry` are read under this choice.
    #[must_use]
    pub fn reads(self, entry: &FileEntry) -> bool {
        match self {
            Media::None => false,
            Media::All => has_details(entry),
        }
    }
}

/// What to read for the entries asked about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Want {
    /// Each entry's tags (the dots).
    pub tags: bool,
    /// What the files say about themselves (the Taken, Dimensions, Duration, Frame rate, Artist and Album columns).
    pub media: Media,
}

/// Photos and videos: the files that can say when they were taken.
#[must_use]
pub fn can_be_taken(entry: &FileEntry) -> bool {
    !entry.dir && matches!(medium_of(entry.ext()), Some(Medium::Picture | Medium::Video))
}

/// Whether the files behind `entry` can be asked for their tags: not an item inside an archive or on a phone, not one in
/// the Recycle Bin (its path is not where the file is).
#[must_use]
pub fn on_this_disk(entry: &FileEntry) -> bool {
    !is_off_disk(entry) && !is_recycled(entry)
}

/// Whether `path` is on another computer (a share, `\\server\share\…`, or a mapped network drive). A row there
/// doesn't ask for its tags: each read is a trip over the network, one per row on screen. The selection's still
/// are read (`ask_tags_of`), for the menus and the Tags dialog. A drive's kind is asked of Windows once a minute.
pub(crate) fn on_network(path: &str) -> bool {
    if path.starts_with(r"\\") {
        return !path.starts_with(r"\\?\") || path.starts_with(r"\\?\UNC\");
    }
    let Some(letter) = path
        .as_bytes()
        .first()
        .filter(|l| l.is_ascii_alphabetic() && path.as_bytes().get(1) == Some(&b':'))
    else {
        return false;
    };
    // Per UI thread on purpose: drive letters are probed from the UI thread only, and the answer is cached briefly.
    thread_local! {
        static DRIVES: std::cell::RefCell<[Option<(bool, std::time::Instant)>; 26]> =
            const { std::cell::RefCell::new([None; 26]) };
    }
    let index = usize::from(letter.to_ascii_uppercase() - b'A');
    DRIVES.with(|drives| {
        let mut drives = drives.borrow_mut();
        match drives[index] {
            Some((remote, asked)) if asked.elapsed() < std::time::Duration::from_secs(60) => remote,
            _ => {
                let remote = glint_core::fsx::on_other_computer(&format!("{}:\\", char::from(*letter)));
                drives[index] = Some((remote, std::time::Instant::now()));
                remote
            }
        }
    })
}

/// The one call into glint-core's media.rs that the rows need. The app uses [`CoreMedia`]; tests a fake.
pub trait MediaSource: Send + Sync {
    /// What each file says (`media_details_many`, without covers): None for a file that says nothing.
    fn read(&self, paths: Vec<String>) -> Fut<Vec<Option<MediaFacts>>>;
}

/// glint-core's media details.
pub struct CoreMedia;

impl MediaSource for CoreMedia {
    fn read(&self, paths: Vec<String>) -> Fut<Vec<Option<MediaFacts>>> {
        Box::pin(async move {
            let found = glint_core::media::media_details_many(paths.into_iter().map(PathBuf::from).collect()).await?;
            Ok(found
                .iter()
                .map(|details| details.as_ref().map(MediaFacts::from))
                .collect())
        })
    }
}

/// A path's marks as read (its tags among them), and when.
struct TagsRead {
    /// None for an item that has none: most have none, and a folder that is read whole keeps one read for each item.
    marks: Option<Box<Marks>>,
    /// The store's epoch when read. Fresh while it equals the store's; 0 never does (a mark change named this
    /// path), so the next ask reads it again while `marks` keeps showing.
    epoch: u64,
}

impl TagsRead {
    fn new(marks: &Marks, epoch: u64) -> Self {
        Self {
            marks: (!marks.is_empty()).then(|| Box::new(marks.clone())),
            epoch,
        }
    }

    fn marks(&self) -> &Marks {
        static NONE: Marks = Marks {
            label: None,
            tags: Vec::new(),
            comment: None,
        };
        self.marks.as_deref().unwrap_or(&NONE)
    }
}

/// Which version of a file it is: its modified time, which in the Gallery is when a photo was taken, and its size.
type Version = (i64, u64);

fn version_of(entry: &FileEntry) -> Version {
    (entry.modified, entry.size)
}

/// A file's media facts as read, for one version of the file.
struct MediaRead {
    version: Version,
    facts: Option<MediaFacts>,
}

/// Everything read for one folder. Facts are kept by the path as text, the way glint-core reads them, so an entry
/// whose path isn't valid Unicode has none.
struct Store {
    /// The marks read, by the path the listing gave (they began as tags: the name stayed).
    tags: HashMap<Rc<str>, TagsRead>,
    /// Paths being read, with the ticket of the read that counts (a tag change cancels it by dropping it).
    tags_inflight: HashMap<Rc<str>, u64>,
    /// Paths whose read failed, and how many times: asked again up to [`READ_RETRIES`], then only after the folder
    /// is listed again or a mark in it changes.
    tags_failed: HashMap<String, u8>,
    /// The paths in `tags` and `tags_inflight` by their lowercase, for a tag change, which names paths in whatever
    /// case. The two have each path under the text that this holds of it.
    spellings: Spellings,
    media: HashMap<String, MediaRead>,
    /// Paths being read, and the version they were asked for.
    media_inflight: HashMap<String, Version>,
    /// Paths whose media read failed, with the version asked and how many times: asked again up to
    /// [`READ_RETRIES`], then only after the folder is listed again.
    media_failed: HashMap<String, (Version, u8)>,
    /// A whole read of the folder's marks has landed (`ask_all`): a sort needs every row, so `trim` leaves it be.
    whole: bool,
    /// The ticket of the whole read on its way.
    whole_inflight: Option<u64>,
    /// How many entries the last whole read was asked with: a list that has more since (a search's results come in
    /// batches under one view) isn't whole until what came after is read too.
    whole_count: usize,
    /// Every entry's media facts were asked for in one go (`ask_all_media`) and have landed, for the version of each
    /// that was asked: a sort by them needs every row, so `trim` leaves it be.
    media_whole: bool,
    /// A whole read of the media facts is on its way: it lands when nothing is left in `media_inflight`.
    media_whole_inflight: bool,
    /// How many entries the last whole read of the media facts was asked with (as `whole_count`).
    media_whole_count: usize,
    /// Counts the times the folder was listed again; starts at 1 so that 0 can mean "stale".
    epoch: u64,
}

impl Store {
    fn new() -> Self {
        Store {
            tags: HashMap::new(),
            tags_inflight: HashMap::new(),
            tags_failed: HashMap::new(),
            spellings: Spellings::default(),
            media: HashMap::new(),
            media_inflight: HashMap::new(),
            media_failed: HashMap::new(),
            whole: false,
            whole_inflight: None,
            whole_count: 0,
            media_whole: false,
            media_whole_inflight: false,
            media_whole_count: 0,
            epoch: 1,
        }
    }

    /// The folder holds too many reads: it starts over, and the rows on screen are asked for again.
    fn trim(&mut self) {
        if self.whole || self.whole_inflight.is_some() || self.media_whole || self.media_whole_inflight {
            return;
        }
        if self.tags.len() + self.media.len() > MOST_PER_FOLDER {
            self.tags.clear();
            self.media.clear();
            self.tags_inflight.clear();
            self.tags_failed.clear();
            self.spellings = Spellings::default();
            self.media_inflight.clear();
            self.media_failed.clear();
        }
    }

    /// `path`'s tags are asked for, by the read with `ticket`.
    fn asking(&mut self, path: &str, ticket: u64) {
        let path = self.spellings.add(path);
        self.tags_inflight.insert(path, ticket);
    }

    /// Keeps what was read for `path`.
    fn keep_read(&mut self, path: &str, read: TagsRead) {
        let path = self.spellings.add(path);
        self.tags.insert(path, read);
    }

    /// `path`'s tags read brought nothing: it stays unread, and is asked again up to [`READ_RETRIES`] times.
    fn tags_lost(&mut self, path: &str) {
        self.tags_inflight.remove(path);
        let tries = self.tags_failed.entry(path.to_owned()).or_insert(0);
        *tries = tries.saturating_add(1);
    }

    /// `path`'s media read brought nothing: as [`Store::tags_lost`], for one version of the file.
    fn media_lost(&mut self, path: &str, version: Version) {
        self.media_inflight.remove(path);
        let tries = self.media_failed.entry(path.to_owned()).or_insert((version, 0));
        if tries.0 != version {
            *tries = (version, 0);
        }
        tries.1 = tries.1.saturating_add(1);
    }
}

/// Whether a read of `path` failed too often to be asked again before the folder is listed again.
fn gave_up(failed: &HashMap<String, u8>, path: &str) -> bool {
    failed.get(path).is_some_and(|&tries| tries > READ_RETRIES)
}

/// As [`gave_up`], for the media facts of one version of a file.
fn gave_up_media(failed: &HashMap<String, (Version, u8)>, path: &str, version: Version) -> bool {
    failed
        .get(path)
        .is_some_and(|&(asked, tries)| asked == version && tries > READ_RETRIES)
}

/// The spellings that paths were met in (one each, unless a folder holds names that differ only in case), by a number
/// made of the path in lowercase. A folder of 100,000 files has as many: so none of them is kept as text a second and
/// a third time, as its lowercase and as its spelling, and what is kept by a path shares the text with this.
#[derive(Default)]
struct Spellings(HashMap<u64, Spelled>);

/// The spellings under one number.
enum Spelled {
    One(Rc<str>),
    Several(Vec<Rc<str>>),
}

impl Spelled {
    fn all(&self) -> &[Rc<str>] {
        match self {
            Self::One(spelling) => std::slice::from_ref(spelling),
            Self::Several(all) => all,
        }
    }
}

impl Spellings {
    /// The number that a path is kept under which is `low` in lowercase.
    fn number(low: &str) -> u64 {
        let mut hasher = DefaultHasher::new();
        low.hash(&mut hasher);
        hasher.finish()
    }

    /// `path` as it is kept: met now, unless it was before.
    fn add(&mut self, path: &str) -> Rc<str> {
        match self.0.entry(Self::number(&path.to_lowercase())) {
            Entry::Vacant(new) => {
                let spelling: Rc<str> = path.into();
                new.insert(Spelled::One(spelling.clone()));
                spelling
            }
            Entry::Occupied(mut known) => {
                let known = known.get_mut();
                if let Some(spelling) = known.all().iter().find(|spelling| spelling.as_ref() == path) {
                    return spelling.clone();
                }
                let spelling: Rc<str> = path.into();
                let mut all = known.all().to_vec();
                all.push(spelling.clone());
                *known = Spelled::Several(all);
                spelling
            }
        }
    }

    /// The spellings kept under the number of `low`.
    fn under(&self, low: &str) -> &[Rc<str>] {
        self.0.get(&Self::number(low)).map_or(&[][..], Spelled::all)
    }

    /// The spellings met of `path`, in any case.
    fn of<'s>(&'s self, path: &str) -> impl Iterator<Item = &'s str> + use<'s> {
        let low = path.to_lowercase();
        // Two paths can have one number.
        self.under(&low)
            .iter()
            .map(|spelling| &**spelling)
            .filter(move |spelling| spelling.to_lowercase() == low)
    }

    /// [`Self::of`] the path that is `low` in lowercase: a path asked of every folder is lowered once.
    fn of_lowered<'s>(&'s self, low: &'s str) -> impl Iterator<Item = &'s str> {
        self.under(low)
            .iter()
            .map(|spelling| &**spelling)
            .filter(move |spelling| spelling.to_lowercase() == low)
    }
}

/// Why a read brought nothing back.
#[derive(Debug, thiserror::Error)]
enum ReadError {
    /// The task that made the read panicked or was cancelled.
    #[error("the read didn't finish: {0}")]
    Task(#[source] JoinError),
    /// The backend failed.
    #[error(transparent)]
    Backend(JoinError),
}

/// Where a backend's reads run.
#[derive(Clone, Copy, Debug)]
enum Runner {
    /// On core's runtime, never on the UI thread.
    Core,
    /// In the task that waits for them, so that a test's `run_until_parked` sees a read through and no test waits
    /// for another thread. Only for [`init_with`]'s fakes, which need no runtime.
    #[cfg(test)]
    InPlace,
}

impl Runner {
    /// Runs a backend's read.
    ///
    /// # Errors
    ///
    /// When the task didn't finish, or the backend failed.
    async fn run<T: Send + 'static>(self, read: Fut<T>) -> Result<T, ReadError> {
        match self {
            Runner::Core => async_runtime::spawn(read)
                .await
                .map_err(ReadError::Task)?
                .map_err(ReadError::Backend),
            #[cfg(test)]
            Runner::InPlace => read.await.map_err(ReadError::Backend),
        }
    }
}

/// A read to make, for the folder `folder`.
struct TagsAsk {
    folder: String,
    path: String,
    ticket: u64,
    /// A whole read only: what the index says can be older than this item's change, so it is read from its file.
    file: bool,
}

/// A folder's marks to read in one go ([`RowFacts::ask_all`]).
struct WholeAsk {
    ticket: u64,
    asks: Vec<TagsAsk>,
    /// The folder the items are right inside, to ask the index for; None where they are not all in one.
    folder: Option<String>,
}

struct MediaAsk {
    folder: String,
    path: String,
    version: Version,
}

/// The reads of one frame, taken to be made.
struct Batch {
    tags: Vec<TagsAsk>,
    /// A folder's marks read in one call, with the ticket that tells the read still counts.
    whole: Vec<WholeAsk>,
    media: Vec<MediaAsk>,
    backend: Arc<dyn Backend>,
    source: Arc<dyn MediaSource>,
    runner: Runner,
}

impl Batch {
    /// Takes out the folders shown as small icons whose disk stands still.
    async fn leave_sleeping(&mut self) -> Vec<TagsAsk> {
        let in_passing = |ask: &TagsAsk| ask.folder == IN_PASSING;
        let paths: Vec<String> = self
            .tags
            .iter()
            .filter(|ask| in_passing(ask))
            .map(|ask| ask.path.clone())
            .collect();
        if paths.is_empty() {
            return Vec::new();
        }
        let awake = self.runner.run(self.backend.are_awake(paths)).await;
        let mut awake = awake.unwrap_or_default().into_iter();
        let (read, asleep) = std::mem::take(&mut self.tags)
            .into_iter()
            .partition(|ask| !in_passing(ask) || awake.next().unwrap_or(false));
        self.tags = read;
        asleep
    }
}

/// The tags and media facts of the rows views show. One per app ([`shared`]); see the module notes.
pub struct RowFacts {
    source: Arc<dyn MediaSource>,
    runner: Runner,
    stores: HashMap<String, Store>,
    /// The folders asked about, the most recent last.
    order: Vec<String>,
    pending_tags: Vec<TagsAsk>,
    pending_whole: Vec<WholeAsk>,
    pending_media: Vec<MediaAsk>,
    /// A task is reading (or about to): it takes whatever is pending when it looks.
    flushing: bool,
    next_ticket: u64,
    _subscriptions: Vec<Subscription>,
}

impl RowFacts {
    /// A model reading media through `source`, tags through the shared tags backend, listening for folders listed
    /// again and for tags changed.
    pub fn new(source: Arc<dyn MediaSource>, cx: &mut Context<Self>) -> Self {
        let mut subscriptions = Vec::new();
        if let Some(explorer) = explorer::try_explorer(cx) {
            subscriptions.push(cx.subscribe(&explorer, |this, explorer, event: &ExplorerEvent, cx| {
                if matches!(event, ExplorerEvent::DrivesChanged) {
                    // What wasn't there had no marks, and may be there now.
                    this.listed_again(IN_PASSING, cx);
                }
                if let ExplorerEvent::ListingChanged { tab, .. } = event {
                    let key = explorer.read(cx).tab(*tab).map(Tab::view_key);
                    if let Some(key) = key {
                        this.listed_again(&key, cx);
                    }
                    this.listed_again(BY_THEMSELVES, cx);
                    // A disk that stood still may be awake now.
                    if let Some(store) = this.stores.get_mut(IN_PASSING) {
                        store.tags_failed.clear();
                    }
                }
            }));
        }
        let hub = tags::hub(cx);
        subscriptions.push(cx.subscribe(&hub, |this, _, event: &TagsChanged, cx| {
            this.tags_changed(&event.paths, cx);
        }));
        RowFacts {
            source,
            runner: Runner::Core,
            stores: HashMap::new(),
            order: Vec::new(),
            pending_tags: Vec::new(),
            pending_whole: Vec::new(),
            pending_media: Vec::new(),
            flushing: false,
            next_ticket: 0,
            _subscriptions: subscriptions,
        }
    }

    /// These entries of `folder` are on screen: reads what `want` says of the ones not read yet (together with
    /// whatever else is asked for in the same moment). Nothing here waits for core.
    pub fn ask<'a>(
        &mut self,
        folder: &str,
        entries: impl IntoIterator<Item = &'a FileEntry>,
        want: Want,
        cx: &mut Context<Self>,
    ) {
        if !want.tags && want.media == Media::None {
            return;
        }
        let ticket = &mut self.next_ticket;
        let store = Self::store_for(&mut self.stores, &mut self.order, folder);
        let (mut tags, mut media) = (Vec::new(), Vec::new());
        for entry in entries {
            if want.tags
                && on_this_disk(entry)
                && let Some(path) = entry.path.to_str()
                && !on_network(path)
            {
                ask_tags(store, folder, path, ticket, &mut tags);
            }
            if want.media.reads(entry) && on_this_disk(entry) {
                ask_media(store, folder, entry, &mut media);
            }
        }
        self.queue(tags, Vec::new(), media, cx);
    }

    /// [`RowFacts::ask`] for tags only, by path: the items a menu will be about (the selection), which may be
    /// off screen.
    pub fn ask_tags_of<'a>(&mut self, folder: &str, paths: impl IntoIterator<Item = &'a str>, cx: &mut Context<Self>) {
        let ticket = &mut self.next_ticket;
        let store = Self::store_for(&mut self.stores, &mut self.order, folder);
        let mut tags = Vec::new();
        for path in paths {
            ask_tags(store, folder, path, ticket, &mut tags);
        }
        self.queue(tags, Vec::new(), Vec::new(), cx);
    }

    /// [`RowFacts::ask_tags_of`] for a folder that a view draws by itself (at the head of its pane, in its preview): the
    /// rows on screen needn't have it. Not over the network, where the rows' aren't read either.
    pub(crate) fn ask_by_itself(&mut self, folder: &str, cx: &mut Context<Self>) {
        if !on_network(folder) {
            self.ask_tags_of(BY_THEMSELVES, [folder], cx);
        }
    }

    /// [`RowFacts::ask_tags_of`] for a folder that a view shows as a small icon: among the tabs, in the sidebar. It is
    /// read once, and again after its marks or the drives change. Not over the network, and no disk is woken for it.
    pub(crate) fn ask_in_passing(&mut self, folder: &str, cx: &mut Context<Self>) {
        if !on_network(folder) {
            self.ask_tags_of(IN_PASSING, [folder], cx);
        }
    }

    /// The marks of a folder that a view shows as a small icon: its own, which are the ones that anything read last
    /// ([`RowFacts::keep_in_passing`]), or those that something else has.
    pub(crate) fn marks_in_passing(&self, folder: &str) -> Option<&Marks> {
        self.marks_of(IN_PASSING, folder)
            .or_else(|| self.marks_anywhere(folder))
    }

    /// The folder's store, made if it is new, and now the most recently used; the oldest beyond [`KEEP_FOLDERS`]
    /// are let go.
    fn store_for<'s>(stores: &'s mut HashMap<String, Store>, order: &mut Vec<String>, folder: &str) -> &'s mut Store {
        if order.last().map(String::as_str) != Some(folder) {
            order.retain(|known| known != folder);
            order.push(folder.to_string());
            while order.len() > KEEP_FOLDERS {
                let oldest = order.remove(0);
                stores.remove(&oldest);
            }
        }
        stores.entry(folder.to_string()).or_insert_with(Store::new)
    }

    /// Puts the reads to make in line, and starts the task that makes them if none is running.
    fn queue(&mut self, tags: Vec<TagsAsk>, whole: Vec<WholeAsk>, media: Vec<MediaAsk>, cx: &mut Context<Self>) {
        if tags.is_empty() && whole.is_empty() && media.is_empty() {
            return;
        }
        self.pending_tags.extend(tags);
        self.pending_whole.extend(whole);
        self.pending_media.extend(media);
        if self.flushing {
            return;
        }
        self.flushing = true;
        // The task starts after the frame that asked, so everything that frame asks for goes out together.
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(batch) = this.update(cx, RowFacts::take) else {
                    return;
                };
                let Some(mut batch) = batch else { return };
                let asleep = batch.leave_sleeping().await;
                if this.update(cx, |this, _| this.lose(&asleep)).is_err() {
                    return;
                }
                for part in batch.tags.chunks(TAGS_BATCH) {
                    let paths = part.iter().map(|ask| ask.path.clone()).collect();
                    let read = batch.runner.run(batch.backend.read_marks(paths)).await;
                    if this.update(cx, |this, cx| this.tags_arrived(part, read, cx)).is_err() {
                        return;
                    }
                }
                // A folder read whole is one call, however long (core reads a long list on every core).
                for whole in &batch.whole {
                    let read: Result<_, ReadError> = Ok(read_whole(&batch.backend, batch.runner, whole).await);
                    let landed = this.update(cx, |this, cx| this.whole_arrived(whole.ticket, &whole.asks, read, cx));
                    if landed.is_err() {
                        return;
                    }
                }
                for part in batch.media.chunks(MEDIA_BATCH) {
                    let paths = part.iter().map(|ask| ask.path.clone()).collect();
                    let read = batch.runner.run(batch.source.read(paths)).await;
                    if this.update(cx, |this, cx| this.media_arrived(part, read, cx)).is_err() {
                        return;
                    }
                }
            }
        })
        .detach();
    }

    /// Reads are being made, or wait to be. Tests wait for them.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn reading(&self) -> bool {
        self.flushing
    }

    /// Takes the reads waiting. With none, the task is over (and the next ask starts another).
    fn take(&mut self, cx: &mut Context<Self>) -> Option<Batch> {
        if self.pending_tags.is_empty() && self.pending_whole.is_empty() && self.pending_media.is_empty() {
            self.flushing = false;
            return None;
        }
        Some(Batch {
            tags: std::mem::take(&mut self.pending_tags),
            whole: std::mem::take(&mut self.pending_whole),
            media: std::mem::take(&mut self.pending_media),
            backend: tags::hub(cx).read(cx).backend(),
            source: self.source.clone(),
            runner: self.runner,
        })
    }

    /// Nothing came for these paths. They stay unread (no dots, not "no marks") and are asked again: a failure is no
    /// answer.
    fn lose(&mut self, asked: &[TagsAsk]) {
        for ask in asked {
            let Some(store) = self.stores.get_mut(&ask.folder) else {
                continue;
            };
            if store.tags_inflight.get(ask.path.as_str()) == Some(&ask.ticket) {
                store.tags_lost(&ask.path);
            }
        }
    }

    fn tags_arrived(&mut self, asked: &[TagsAsk], read: Result<Vec<Marks>, ReadError>, cx: &mut Context<Self>) {
        if self.keep_marks(asked, read) {
            cx.notify();
        }
    }

    /// A folder read whole landed: its marks are kept, and the folder counts as read whole unless it was listed
    /// again or a mark in it changed meanwhile.
    fn whole_arrived(
        &mut self,
        ticket: u64,
        asked: &[TagsAsk],
        read: Result<Vec<Marks>, ReadError>,
        cx: &mut Context<Self>,
    ) {
        let kept = self.keep_marks(asked, read);
        let finished = if let Some(store) = asked.first().and_then(|ask| self.stores.get_mut(&ask.folder))
            && store.whole_inflight == Some(ticket)
        {
            store.whole_inflight = None;
            store.whole = true;
            // It held every path of the folder a moment ago.
            store.tags_inflight.shrink_to_fit();
            true
        } else {
            false
        };
        if kept || finished {
            cx.notify();
        }
    }

    /// Keeps what a read answered for the paths asked; whether anything shown is different now.
    fn keep_marks(&mut self, asked: &[TagsAsk], read: Result<Vec<Marks>, ReadError>) -> bool {
        let read = match read {
            Ok(read) => read,
            Err(error) => {
                glint_core::crash::note(format_args!(
                    "couldn't read the marks of {} items: {error}",
                    asked.len()
                ));
                self.lose(asked);
                return false;
            }
        };
        let mut lists = read.into_iter();
        let mut changed = false;
        for ask in asked {
            let marks = lists.next();
            let Some(store) = self.stores.get_mut(&ask.folder) else {
                continue;
            };
            // Cancelled by a tag change, or asked for again since: another read is on its way.
            if store.tags_inflight.get(ask.path.as_str()) != Some(&ask.ticket) {
                continue;
            }
            let Some(marks) = marks else {
                // A short answer says nothing for the paths it lacks: they stay unread and are asked again.
                store.tags_lost(&ask.path);
                continue;
            };
            store.tags_inflight.remove(ask.path.as_str());
            store.tags_failed.remove(&ask.path);
            store.trim();
            let shown = store.tags.get(ask.path.as_str()).map(TagsRead::marks);
            // (Until its own were read, a folder drawn by itself was drawn with those another store has.)
            changed |= ask.folder == BY_THEMSELVES
                || ask.folder == IN_PASSING
                || shown.map_or_else(|| marks != Marks::default(), |shown| *shown != marks);
            let read = TagsRead::new(&marks, store.epoch);
            store.keep_read(&ask.path, read);
            if ask.folder != IN_PASSING {
                changed |= self.keep_in_passing(&ask.path, &marks);
            }
        }
        changed
    }

    /// The marks of `path` were read for a list or the head of a pane. A folder that is shown as a small icon too has
    /// them from now on: it isn't read again by itself. Whether it had others.
    fn keep_in_passing(&mut self, path: &str, marks: &Marks) -> bool {
        let Some(store) = self.stores.get_mut(IN_PASSING) else {
            return false;
        };
        let mut changed = false;
        for spelling in store.spellings.of(path) {
            if let Some(read) = store.tags.get_mut(spelling) {
                changed |= read.marks() != marks;
                *read = TagsRead::new(marks, store.epoch);
            }
        }
        changed
    }

    fn media_arrived(
        &mut self,
        asked: &[MediaAsk],
        read: Result<Vec<Option<MediaFacts>>, ReadError>,
        cx: &mut Context<Self>,
    ) {
        let found = match read {
            Ok(found) => found,
            Err(error) => {
                glint_core::crash::note(format_args!(
                    "couldn't read the media facts of {} files: {error}",
                    asked.len()
                ));
                // The files stay unread and are asked again, as the marks are after a failure.
                for ask in asked {
                    let Some(store) = self.stores.get_mut(&ask.folder) else {
                        continue;
                    };
                    if store.media_inflight.get(&ask.path) != Some(&ask.version) {
                        continue;
                    }
                    store.media_lost(&ask.path, ask.version);
                    if store.media_whole_inflight && store.media_inflight.is_empty() {
                        // A whole read that failed is not whole: asked again for what is left.
                        store.media_whole_inflight = false;
                        store.media_whole = false;
                    }
                }
                return;
            }
        };
        let mut found = found.into_iter();
        let mut changed = false;
        for ask in asked {
            let facts = found.next().flatten();
            let Some(store) = self.stores.get_mut(&ask.folder) else {
                continue;
            };
            if store.media_inflight.get(&ask.path) != Some(&ask.version) {
                continue;
            }
            store.media_inflight.remove(&ask.path);
            store.media_failed.remove(&ask.path);
            store.trim();
            store.media.insert(
                ask.path.clone(),
                MediaRead {
                    version: ask.version,
                    facts,
                },
            );
            // The last one a whole read waited for: every row's facts are in.
            if store.media_whole_inflight && store.media_inflight.is_empty() {
                store.media_whole_inflight = false;
                store.media_whole = true;
            }
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    /// The folder was listed again: its tags are read again for the rows shown, keeping what was read on screen
    /// meanwhile, and its media facts are whole again only once the next whole read finds each file's version read.
    fn listed_again(&mut self, folder: &str, cx: &mut Context<Self>) {
        let Some(store) = self.stores.get_mut(folder) else {
            return;
        };
        store.epoch += 1;
        // Reads under way may predate the listing: they are asked again, and so are the ones that failed.
        store.tags_inflight.clear();
        store.tags_failed.clear();
        store.media_failed.clear();
        store.whole = false;
        store.whole_inflight = None;
        // (A media read is of one version of a file, so one under way still counts for a file that kept it.)
        store.media_whole = false;
        store.media_whole_inflight = false;
        cx.notify();
    }

    /// Tags were set on `paths` (named in any case): they are read again, keeping the old dots until the new ones
    /// arrive. Only the paths named are looked up.
    fn tags_changed(&mut self, paths: &[String], cx: &mut Context<Self>) {
        for store in self.stores.values_mut() {
            let mut touched = false;
            for named in paths {
                for path in store.spellings.of(named) {
                    if let Some(read) = store.tags.get_mut(path) {
                        read.epoch = 0;
                        touched = true;
                    }
                    store.tags_inflight.remove(path);
                    store.tags_failed.remove(path);
                }
            }
            if touched {
                store.whole = false;
                store.whole_inflight = None;
            }
        }
        cx.notify();
    }

    /// The tags read for `path` in `folder`, or None while they are unread. Empty for an item with none.
    #[cfg(test)]
    pub fn tags_of(&self, folder: &str, path: impl AsRef<Path>) -> Option<&[String]> {
        self.stores
            .get(folder)?
            .tags
            .get(path.as_ref().to_str()?)
            .map(|read| read.marks().tags.as_slice())
    }

    /// The marks read for `path` in `folder`, or None while they are unread (draw nothing).
    pub fn marks_of(&self, folder: &str, path: impl AsRef<Path>) -> Option<&Marks> {
        self.stores
            .get(folder)?
            .tags
            .get(path.as_ref().to_str()?)
            .map(TagsRead::marks)
    }

    /// Whether every mark of `folder` was read in one go (`ask_all`) and is still good: false again once the
    /// folder is listed again or a mark in it changes, until the next `ask_all` lands.
    #[must_use]
    pub fn has_all(&self, folder: &str) -> bool {
        self.stores.get(folder).is_some_and(|store| store.whole)
    }

    /// Reads the marks of every entry of `folder` on core's now lane, for a list sorted, grouped or filtered by a
    /// mark; the rows are built again once they are in.
    ///
    /// Everything `ask` would read marks for and that is neither fresh nor on its way is read in one call. Asking
    /// again while that read is on its way, or when everything is fresh, calls nothing.
    ///
    /// Where instant search covers the folder, its one answer gives each item's label and tags (an item it leaves
    /// out has no marks), and only the items it says have a comment are read from their files, for its text. An
    /// item a change was named for since (`TagsChanged`), and every item where the index can't say, is read from
    /// the file.
    pub fn ask_all(&mut self, folder: &str, entries: &[FileEntry], cx: &mut Context<Self>) {
        let ticket = &mut self.next_ticket;
        let store = Self::store_for(&mut self.stores, &mut self.order, folder);
        if store.whole_inflight.is_some() || (store.whole && store.whole_count == entries.len()) {
            return;
        }
        // Not whole until what is asked now has landed (the entries that came since the last whole read, if any).
        store.whole = false;
        store.whole_count = entries.len();
        let mut asks = Vec::new();
        for entry in entries {
            let Some(path) = entry.path.to_str() else {
                continue;
            };
            if !on_this_disk(entry) || on_network(path) || store.tags_inflight.contains_key(path) {
                continue;
            }
            if gave_up(&store.tags_failed, path) {
                continue;
            }
            let file = match store.tags.get(path) {
                Some(read) if read.epoch == store.epoch => continue,
                // Zero: a change was named for it since.
                Some(read) => read.epoch == 0,
                None => false,
            };
            *ticket += 1;
            store.asking(path, *ticket);
            asks.push(TagsAsk {
                folder: folder.to_string(),
                path: path.to_string(),
                ticket: *ticket,
                file,
            });
        }
        if asks.is_empty() {
            // Nothing left to read: if no batch is still on its way, every row is read.
            if store.tags_inflight.is_empty() {
                store.whole = true;
                cx.notify();
            }
            return;
        }
        *ticket += 1;
        store.whole_inflight = Some(*ticket);
        let in_folder = common_parent(asks.iter().filter(|ask| !ask.file).map(|ask| ask.path.as_str()));
        let whole = vec![WholeAsk {
            ticket: *ticket,
            asks,
            folder: in_folder,
        }];
        self.queue(Vec::new(), whole, Vec::new(), cx);
    }

    /// What `entry` says of itself, as read for its current version.
    pub fn media_of(&self, folder: &str, entry: &FileEntry) -> MediaState<'_> {
        let Some(read) = entry
            .path
            .to_str()
            .and_then(|path| self.stores.get(folder)?.media.get(path))
        else {
            return MediaState::Unread;
        };
        if read.version != version_of(entry) {
            return MediaState::Unread;
        }
        read.facts.as_ref().map_or(MediaState::Silent, MediaState::Said)
    }

    /// Reads what every photo, video and song among the entries of `folder` says of itself, for a list sorted by
    /// what they say; the rows are sorted again once all of it is in.
    ///
    /// Every file `ask` would read whose version is neither read nor on its way is put in line, in `ask`'s
    /// batches. Asking again while those are on their way, or when every version is read, puts nothing in line.
    pub fn ask_all_media(&mut self, folder: &str, entries: &[FileEntry], cx: &mut Context<Self>) {
        let store = Self::store_for(&mut self.stores, &mut self.order, folder);
        if store.media_whole_inflight || (store.media_whole && store.media_whole_count == entries.len()) {
            return;
        }
        store.media_whole = false;
        store.media_whole_count = entries.len();
        let mut media = Vec::new();
        for entry in entries {
            if Media::All.reads(entry) && on_this_disk(entry) {
                ask_media(store, folder, entry, &mut media);
            }
        }
        if store.media_inflight.is_empty() {
            // Every version is read already.
            store.media_whole = true;
            cx.notify();
            return;
        }
        // Whole once nothing is on its way: what was just put in line, and what the rows on screen asked before.
        store.media_whole_inflight = true;
        self.queue(Vec::new(), Vec::new(), media, cx);
    }

    /// Whether what every entry of `folder` says of itself was read (`ask_all_media`) and still counts: false again
    /// once the folder is listed again, until the next `ask_all_media` finds every file's version read.
    #[must_use]
    pub fn has_all_media(&self, folder: &str) -> bool {
        self.stores.get(folder).is_some_and(|store| store.media_whole)
    }

    /// What these entries of `folder` say of themselves, as read for their versions now, by the path the listing gave.
    /// A file that says nothing or isn't read is left out.
    #[must_use]
    pub fn media_among(&self, folder: &str, entries: &[FileEntry]) -> HashMap<PathBuf, MediaFacts> {
        let Some(store) = self.stores.get(folder) else {
            return HashMap::new();
        };
        entries
            .iter()
            .filter_map(|entry| {
                let read = store
                    .media
                    .get(entry.path.to_str()?)
                    .filter(|read| read.version == version_of(entry))?;
                Some((entry.path.clone(), read.facts.clone()?))
            })
            .collect()
    }

    /// The marks read for `path` in any folder, or None while they are unread. Several folders can have it, such as a
    /// search it was found by, and one that isn't on screen isn't read again after a change: those read since count, of
    /// them the ones of the folder asked about last.
    #[must_use]
    pub fn marks_anywhere(&self, path: &str) -> Option<&Marks> {
        self.marks_of_lowered(&path.to_lowercase())
    }

    /// [`Self::marks_anywhere`] for the path that is `low` in lowercase.
    fn marks_of_lowered(&self, low: &str) -> Option<&Marks> {
        let mut old = None;
        for store in self.order.iter().rev().filter_map(|folder| self.stores.get(folder)) {
            // In any case: the store keeps the spelling the listing gave.
            let mut spellings = store.spellings.of_lowered(low);
            let Some(read) = spellings.find_map(|spelling| store.tags.get(spelling)) else {
                continue;
            };
            if read.epoch == store.epoch {
                return Some(read.marks());
            }
            old = old.or_else(|| Some(read.marks()));
        }
        old
    }

    /// The marks read for these paths in any folder, by path in lower case. Paths not read are left out.
    pub fn marks_among<'a>(&self, paths: impl IntoIterator<Item = &'a str>) -> HashMap<String, Marks> {
        paths
            .into_iter()
            .filter_map(|path| {
                let low = path.to_lowercase();
                let marks = self.marks_of_lowered(&low)?.clone();
                Some((low, marks))
            })
            .collect()
    }

    /// How many folders are kept (tests).
    #[cfg(test)]
    pub(crate) fn folders_kept(&self) -> usize {
        self.stores.len()
    }
}

/// The folder every path is right inside (any case), or None for no path or paths in several.
fn common_parent<'a>(paths: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut found: Option<&str> = None;
    for path in paths {
        let (parent, _) = path.rsplit_once(['\\', '/'])?;
        match found {
            Some(known) if !known.eq_ignore_ascii_case(parent) => return None,
            _ => found = Some(parent),
        }
    }
    // A drive's root keeps its slash ("C:\").
    found.map(|parent| {
        if parent.ends_with(':') {
            format!("{parent}\\")
        } else {
            parent.to_string()
        }
    })
}

/// What a whole read of a folder's marks says, in the order of its asks: the index's answer where it can give one,
/// the files' for the rest and for every item with a comment (the index never sends a comment's text).
async fn read_whole(backend: &Arc<dyn Backend>, runner: Runner, whole: &WholeAsk) -> Vec<Marks> {
    let mut marks = vec![Marks::default(); whole.asks.len()];
    let mut files: Vec<usize> = Vec::new();
    let mut indexed: Vec<usize> = Vec::new();
    for (i, ask) in whole.asks.iter().enumerate() {
        if ask.file { files.push(i) } else { indexed.push(i) }
    }
    let answer = match &whole.folder {
        Some(folder) if !indexed.is_empty() => runner.run(backend.marks_in(folder.clone())).await.ok().flatten(),
        _ => None,
    };
    match answer {
        Some(items) => {
            let by_name: HashMap<String, _> = items.into_iter().map(|item| (item.name.to_lowercase(), item)).collect();
            for i in indexed {
                let path = &whole.asks[i].path;
                let name = path.rsplit(['\\', '/']).next().unwrap_or(path).to_lowercase();
                let Some(item) = by_name.get(&name) else { continue };
                if item.comment {
                    files.push(i);
                } else {
                    marks[i] = Marks {
                        label: item.label.clone(),
                        tags: item.tags.clone(),
                        comment: None,
                    };
                }
            }
        }
        None => files.extend(indexed),
    }
    if !files.is_empty() {
        let paths = files.iter().map(|&i| whole.asks[i].path.clone()).collect();
        // A failed read says nothing for these items, as it always has.
        if let Ok(read) = runner.run(backend.read_marks(paths)).await {
            for (&i, read) in files.iter().zip(read) {
                marks[i] = read;
            }
        }
    }
    marks
}

/// Queues `path` for a read of its tags if they are neither fresh nor on their way, nor failed too often.
fn ask_tags(store: &mut Store, folder: &str, path: &str, ticket: &mut u64, queue: &mut Vec<TagsAsk>) {
    let fresh = store.tags.get(path).is_some_and(|read| read.epoch == store.epoch);
    if fresh || store.tags_inflight.contains_key(path) || gave_up(&store.tags_failed, path) {
        return;
    }
    *ticket += 1;
    store.asking(path, *ticket);
    queue.push(TagsAsk {
        folder: folder.to_string(),
        path: path.to_string(),
        ticket: *ticket,
        file: false,
    });
}

/// Queues `entry` for a read of its details if this version of it is neither read nor on its way, nor failed too
/// often.
fn ask_media(store: &mut Store, folder: &str, entry: &FileEntry, queue: &mut Vec<MediaAsk>) {
    let Some(path) = entry.path.to_str() else {
        return;
    };
    let version = version_of(entry);
    let read = store.media.get(path).is_some_and(|read| read.version == version);
    if read || store.media_inflight.get(path) == Some(&version) || gave_up_media(&store.media_failed, path, version) {
        return;
    }
    store.media_inflight.insert(path.to_string(), version);
    queue.push(MediaAsk {
        folder: folder.to_string(),
        path: path.to_string(),
        version,
    });
}

struct SharedFacts(Entity<RowFacts>);

impl Global for SharedFacts {}

/// The media source, and where the reads run, chosen before the model was made (tests).
struct Chosen {
    source: Arc<dyn MediaSource>,
    runner: Runner,
}

impl Global for Chosen {}

/// Makes the media reads go through `source` (the app uses core's; tests a fake), for the model made later and
/// the one made already. Every read then runs in place, as fakes need no runtime.
#[cfg(test)]
pub fn init_with(cx: &mut App, source: Arc<dyn MediaSource>) {
    cx.set_global(Chosen {
        source: source.clone(),
        runner: Runner::InPlace,
    });
    if let Some(shared) = cx.try_global::<SharedFacts>().map(|shared| shared.0.clone()) {
        shared.update(cx, |facts, _| {
            facts.source = source;
            facts.runner = Runner::InPlace;
        });
    }
}

/// The shared model, made on first use. The tags are read through the tags hub's backend (`explorer::tags`).
pub fn shared(cx: &mut App) -> Entity<RowFacts> {
    if let Some(shared) = cx.try_global::<SharedFacts>() {
        return shared.0.clone();
    }
    let (source, runner): (Arc<dyn MediaSource>, Runner) = match cx.try_global::<Chosen>() {
        Some(chosen) => (chosen.source.clone(), chosen.runner),
        None => (Arc::new(CoreMedia), Runner::Core),
    };
    let facts = cx.new(|cx| RowFacts {
        runner,
        ..RowFacts::new(source, cx)
    });
    cx.set_global(SharedFacts(facts.clone()));
    facts
}

/// The shared model, if a view has made it already (for code that only reads).
pub fn try_shared(cx: &App) -> Option<Entity<RowFacts>> {
    cx.try_global::<SharedFacts>().map(|shared| shared.0.clone())
}

/// What reading a file's media facts came to.
#[derive(Clone, Copy, Debug)]
pub enum MediaState<'a> {
    /// Not read yet, or read for an older version of the file: draw nothing.
    Unread,
    /// Read, and the file says nothing.
    Silent,
    /// Read, and this is what it says.
    Said(&'a MediaFacts),
}

impl MediaState<'_> {
    /// Whether the file has been read.
    #[must_use]
    pub fn is_read(self) -> bool {
        !matches!(self, Self::Unread)
    }
}

/// What a row's media cells say, all empty while unread.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MediaCells {
    /// When it was taken; a picture or video that doesn't say shows when it was modified, as File Explorer's Date
    /// does (but muted: see `taken_says`).
    pub taken: String,
    /// The file itself said when it was taken.
    pub taken_says: bool,
    /// The tooltip of the date: the full date, or why the date is the modified one.
    pub taken_title: Option<String>,
    /// "1920 × 1080".
    pub dimensions: String,
    /// "1920", and "1080".
    pub width: String,
    pub height: String,
    /// "3:05" or "1:02:03".
    pub duration: String,
    /// "29.97 fps".
    pub frame_rate: String,
    pub artist: String,
    pub album: String,
}

/// "1920 × 1080", or nothing when either is missing or 0.
#[must_use]
pub fn dimensions_text(facts: &MediaFacts) -> String {
    match (facts.width, facts.height) {
        (Some(width), Some(height)) if width != 0 && height != 0 => format!("{width} × {height}"),
        _ => String::new(),
    }
}

/// How many pixels one side of a picture or video has, or nothing when it is missing or 0.
fn side_text(side: Option<u32>) -> String {
    side.filter(|&side| side != 0)
        .map(|side| side.to_string())
        .unwrap_or_default()
}

/// A video's or song's length as a clock time, or nothing when it is 0 or missing.
#[must_use]
pub fn duration_text(facts: &MediaFacts) -> String {
    match facts.duration {
        Some(seconds) if seconds != 0. && !seconds.is_nan() => clock_time(seconds),
        _ => String::new(),
    }
}

/// How many pictures a second a video shows, or nothing when it is 0 or missing.
#[must_use]
pub fn frame_rate_text(facts: &MediaFacts) -> String {
    let rate = facts.frame_rate.filter(|&rate| rate != 0);
    rate.map(format_frame_rate).unwrap_or_default()
}

/// What the media cells of `entry` say, given what was read of it (`media_of`): empty while `read` is `Unread` and
/// for folders. The date is written in the interface's language.
pub fn media_cells(entry: &FileEntry, read: MediaState<'_>) -> MediaCells {
    if entry.dir {
        return MediaCells::default();
    }
    let facts = match read {
        MediaState::Said(facts) => Some(facts),
        MediaState::Unread | MediaState::Silent => None,
    };
    let says = facts.and_then(|facts| facts.taken).filter(|&ms| ms != 0);
    // A picture that doesn't say shows when it was modified, once its file has been read.
    let shown =
        says.or_else(|| (read.is_read() && can_be_taken(entry) && entry.modified != 0).then_some(entry.modified));
    let taken_title = match (says, shown) {
        (Some(ms), _) => Some(t!("Taken {date}", date = format_full_date(ms)).to_string()),
        (None, Some(ms)) => Some(
            t!(
                "It doesn't say when it was taken: modified {date}",
                date = format_full_date(ms)
            )
            .to_string(),
        ),
        (None, None) => None,
    };
    MediaCells {
        taken: shown
            .map(|ms| format_date(ms, None, i18n::language()))
            .unwrap_or_default(),
        taken_says: says.is_some(),
        taken_title,
        dimensions: facts.map(dimensions_text).unwrap_or_default(),
        width: side_text(facts.and_then(|facts| facts.width)),
        height: side_text(facts.and_then(|facts| facts.height)),
        duration: facts.map(duration_text).unwrap_or_default(),
        frame_rate: facts.map(frame_rate_text).unwrap_or_default(),
        artist: facts.and_then(|facts| facts.artist.clone()).unwrap_or_default(),
        album: facts.and_then(|facts| facts.album.clone()).unwrap_or_default(),
    }
}

/// Fakes for the tests of the rows, the file list and the menus: a tags backend and a media source that keep what
/// they were asked.
#[cfg(test)]
pub(crate) mod fake {
    use super::*;
    use crate::core_bridge;
    use glint_model::marks::NotMarked;
    use std::sync::Mutex;

    /// A tags backend over a map (by path in lower case), logging each `read`'s paths.
    #[derive(Default)]
    pub(crate) struct Tags {
        pub by_path: Mutex<HashMap<String, Vec<String>>>,
        pub reads: Mutex<Vec<Vec<String>>>,
        /// Every read fails.
        pub fails: Mutex<bool>,
        /// Every read answers only its first path.
        pub short: Mutex<bool>,
    }

    impl Tags {
        pub(crate) fn with(items: &[(&str, &[&str])]) -> Arc<Self> {
            let fake = Tags::default();
            for (path, tags) in items {
                fake.put(path, tags);
            }
            Arc::new(fake)
        }

        pub(crate) fn put(&self, path: &str, tags: &[&str]) {
            if let Ok(mut map) = self.by_path.lock() {
                map.insert(path.to_lowercase(), tags.iter().map(ToString::to_string).collect());
            }
        }

        /// The paths of each `read` so far.
        pub(crate) fn calls(&self) -> Vec<Vec<String>> {
            self.reads.lock().map(|r| r.clone()).unwrap_or_default()
        }

        /// How many paths were read in all.
        pub(crate) fn paths_read(&self) -> usize {
            self.calls().iter().map(Vec::len).sum()
        }
    }

    impl Backend for Tags {
        fn read(&self, paths: Vec<String>) -> Fut<Vec<Vec<String>>> {
            let failure = self
                .fails
                .lock()
                .is_ok_and(|f| *f)
                .then(|| core_bridge::panicked("access denied"));
            let short = self.short.lock().is_ok_and(|s| *s);
            let known = self.by_path.lock().map(|m| m.clone()).unwrap_or_default();
            if let Ok(mut reads) = self.reads.lock() {
                reads.push(paths.clone());
            }
            Box::pin(async move {
                if let Some(error) = failure {
                    return Err(error);
                }
                let mut answered: Vec<Vec<String>> = paths
                    .iter()
                    .map(|p| known.get(&p.to_lowercase()).cloned().unwrap_or_default())
                    .collect();
                if short {
                    answered.truncate(1);
                }
                Ok(answered)
            })
        }

        fn set(&self, paths: Vec<String>, add: Vec<String>, remove: Vec<String>) -> Fut<Vec<(String, NotMarked)>> {
            if let Ok(mut map) = self.by_path.lock() {
                for path in &paths {
                    let tags = map.entry(path.to_lowercase()).or_default();
                    tags.retain(|t| !remove.iter().any(|r| r.eq_ignore_ascii_case(t)));
                    for tag in &add {
                        if !tags.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
                            tags.push(tag.clone());
                        }
                    }
                }
            }
            Box::pin(async { Ok(Vec::new()) })
        }
    }

    /// A backend that knows marks: it answers `read_marks` from a map (by path in lower case), logging each call's
    /// paths, and counts the tags-only `read`s it should never be asked.
    #[derive(Default)]
    pub(crate) struct MarksBackend {
        pub marks: Mutex<HashMap<String, Marks>>,
        pub reads: Mutex<Vec<Vec<String>>>,
        pub tags_reads: Mutex<usize>,
        /// What the index says of the folder (`marks_in`); None: it can't say.
        pub index: Mutex<Option<Vec<glint_core::marks::MarkedIn>>>,
        /// The folders `marks_in` was asked about.
        pub index_calls: Mutex<Vec<String>>,
        /// The letter of a drive whose disk stands still.
        pub asleep: Mutex<Option<char>>,
    }

    impl MarksBackend {
        /// Makes the index answer for the folder with these items.
        pub(crate) fn indexed(&self, items: Vec<glint_core::marks::MarkedIn>) {
            if let Ok(mut index) = self.index.lock() {
                *index = Some(items);
            }
        }

        pub(crate) fn index_asked(&self) -> Vec<String> {
            self.index_calls.lock().map(|c| c.clone()).unwrap_or_default()
        }

        pub(crate) fn with(items: &[(&str, Marks)]) -> Arc<Self> {
            let fake = MarksBackend::default();
            for (path, marks) in items {
                fake.put(path, marks.clone());
            }
            Arc::new(fake)
        }

        pub(crate) fn put(&self, path: &str, marks: Marks) {
            if let Ok(mut map) = self.marks.lock() {
                map.insert(path.to_lowercase(), marks);
            }
        }

        /// Gives `path` other marks, and says so as the app does.
        pub(crate) fn change(&self, path: &str, marks: Marks, cx: &mut App) {
            self.put(path, marks);
            let paths = vec![path.to_string()];
            tags::hub(cx).update(cx, |_, cx| cx.emit(TagsChanged { paths }));
        }

        /// The paths of each `read_marks` so far.
        pub(crate) fn calls(&self) -> Vec<Vec<String>> {
            self.reads.lock().map(|r| r.clone()).unwrap_or_default()
        }

        pub(crate) fn paths_read(&self) -> usize {
            self.calls().iter().map(Vec::len).sum()
        }
    }

    impl Backend for MarksBackend {
        fn read(&self, _: Vec<String>) -> Fut<Vec<Vec<String>>> {
            if let Ok(mut n) = self.tags_reads.lock() {
                *n += 1;
            }
            Box::pin(async { Ok(Vec::new()) })
        }

        fn set(&self, _: Vec<String>, _: Vec<String>, _: Vec<String>) -> Fut<Vec<(String, NotMarked)>> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn read_marks(&self, paths: Vec<String>) -> Fut<Vec<Marks>> {
            let known = self.marks.lock().map(|m| m.clone()).unwrap_or_default();
            if let Ok(mut reads) = self.reads.lock() {
                reads.push(paths.clone());
            }
            Box::pin(async move {
                Ok(paths
                    .iter()
                    .map(|p| known.get(&p.to_lowercase()).cloned().unwrap_or_default())
                    .collect())
            })
        }

        fn are_awake(&self, paths: Vec<String>) -> Fut<Vec<bool>> {
            let asleep = self.asleep.lock().ok().and_then(|letter| *letter);
            Box::pin(async move { Ok(paths.iter().map(|path| path.chars().next() != asleep).collect()) })
        }

        fn marks_in(&self, folder: String) -> Fut<Option<Vec<glint_core::marks::MarkedIn>>> {
            if let Ok(mut calls) = self.index_calls.lock() {
                calls.push(folder);
            }
            let answer = self.index.lock().map(|i| i.clone()).unwrap_or_default();
            Box::pin(async move { Ok(answer) })
        }
    }

    /// A media source over a map (by path), logging each `read`'s paths.
    #[derive(Default)]
    pub(crate) struct Media {
        pub facts: Mutex<HashMap<String, MediaFacts>>,
        pub reads: Mutex<Vec<Vec<String>>>,
        /// Every read fails.
        pub fails: Mutex<bool>,
    }

    impl Media {
        pub(crate) fn with(items: Vec<(&str, MediaFacts)>) -> Arc<Self> {
            let fake = Media::default();
            if let Ok(mut map) = fake.facts.lock() {
                for (path, facts) in items {
                    map.insert(path.to_string(), facts);
                }
            }
            Arc::new(fake)
        }

        /// The paths of each `read` so far.
        pub(crate) fn calls(&self) -> Vec<Vec<String>> {
            self.reads.lock().map(|r| r.clone()).unwrap_or_default()
        }

        /// How many paths were read in all.
        pub(crate) fn paths_read(&self) -> usize {
            self.calls().iter().map(Vec::len).sum()
        }
    }

    impl MediaSource for Media {
        fn read(&self, paths: Vec<String>) -> Fut<Vec<Option<MediaFacts>>> {
            let failure = self
                .fails
                .lock()
                .is_ok_and(|f| *f)
                .then(|| core_bridge::panicked("no media reader"));
            let known = self.facts.lock().map(|m| m.clone()).unwrap_or_default();
            if let Ok(mut reads) = self.reads.lock() {
                reads.push(paths.clone());
            }
            Box::pin(async move {
                if let Some(error) = failure {
                    return Err(error);
                }
                Ok(paths.iter().map(|p| known.get(p).cloned()).collect())
            })
        }
    }

    /// Runs the app until `done` holds. The fakes' reads run in place, so a round runs every read asked so far and
    /// waits for no other thread and no clock. A few rounds are allowed, as `done` may draw a frame that asks for
    /// more.
    ///
    /// # Panics
    ///
    /// When `done` still doesn't hold after those rounds.
    pub(crate) fn settle(cx: &mut TestAppContext, mut done: impl FnMut(&mut TestAppContext) -> bool) {
        const ROUNDS: usize = 8;
        for _ in 0..ROUNDS {
            cx.run_until_parked();
            if done(cx) {
                return;
            }
        }
        panic!("the rows' facts didn't reach the state the test waits for in {ROUNDS} rounds");
    }
}

#[cfg(test)]
mod tests;
