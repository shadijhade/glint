//! A picture, drawn here: fitted, zoomed and moved about, with what shows through it, the colors lens, Copy picture,
//! Copy text, Rotate and Wallpaper.
//!
//! The file is read and decoded on a background thread, one in an archive from a temp copy of it. A picture that can't
//! be read here (HEIC, RAW…) is shown from Windows' own thumbnail of it, large, until more of its pixels are wanted than
//! that has: Windows' codecs give those. An AVIF is read by the core, all of it at once. An EPS drawing is shown as stet
//! draws it, where that tool is installed.
//! Only as many of a picture's pixels are held as it is drawn on: zoomed in past those it is read again for more, which
//! are let go of when it is zoomed out (`PictureView::keep_sharp`). What isn't shown any more is let go of the GPU's atlas
//! by the next frame ([`release_retired`]). A picture read before is kept so going back to it is not read again: up to a
//! budget, and for a minute or two after a view last drew it (`rest_later`). The next one is read ahead for Quick Look
//! (`ahead`).

pub(super) mod ahead;
mod corner;
mod decode;
mod draw;
mod loupe;
mod moves;
mod movie;
mod playback;
mod reduce;
pub(crate) mod stet;
mod text;
mod tools;
mod viewport;

use super::Place;
use super::on_page::Selection;
use super::room::Room;
use super::sources::NotDrawn;
use super::sources::{Sources, sources};
use super::states::{Waiting, copied_first};
use super::trouble::Trouble;
use crate::components::file_grid::thumbnail::Lru;
#[cfg(test)]
use crate::components::menus::Node;
use crate::components::menus::{OpenMenu, on_disk};
use crate::explorer;
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::{clipboard, t};
use decode::{Decoded, OwnSize, pixels_of};
pub(crate) use decode::{
    MAX_BYTES, NoPicture, Permits, Whole, drawing, is_for_codecs, open, sniff, svg_text, while_waited_for,
};
use glint_core::{metafile, postscript};
use glint_model::entries::FileEntry;
use glint_model::file_types::is_metafile;
use glint_model::format::plural;
use glint_model::num::saturating_u64;
use glint_model::page_text::PageText;
use gpui_kit::{AsyncWindowContext, EntityId, IsZero as _, RenderImage, ScrollEvent, Size, Task, WeakEntity, canvas};
use moves::Drag;
use playback::Playback;
pub(super) use reduce::halved;
use std::cell::{Cell, OnceCell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use stet::Stet;
use tools::{InRow, Tool};
use viewport::{Viewport, Zoom};

/// Pictures Windows' imaging component rotates in place (`ROTATE_EXTS`).
const ROTATE_EXTS: [&str; 7] = ["jpg", "jpeg", "png", "bmp", "tif", "tiff", "jfif"];
/// Those it can set as the desktop background (`WALLPAPER_EXTS`).
const WALLPAPER_EXTS: [&str; 10] = ["jpg", "jpeg", "png", "bmp", "gif", "tif", "tiff", "jfif", "webp", "jxr"];
/// How much larger than it is drawn a picture is made when it is zoomed in past the pixels held, not to be read again
/// at each step of the zoom.
const HEADROOM: f32 = 2.;

/// The most memory the pictures kept for going back take: ten frames of a 1600 x 1000 photo, or a folder of small
/// ones. A picture a view draws is held beyond it until that view lets it go.
const KEPT_BUDGET: u64 = 64 << 20;
/// The most pictures kept, however small they are.
const KEPT_COUNT: usize = 32;
/// How long a picture or a movie that no view shows is kept for going back to it: for this long at least, twice this at
/// most.
const REST: Duration = Duration::from_secs(60);

thread_local! {
    /// Pictures whose view has gone, until a frame can let them go of the GPU's atlas.
    static RETIRED: RefCell<Vec<Arc<RenderImage>>> = const { RefCell::new(Vec::new()) };
    /// What the pictures shown are decoded with, the pane's and Quick Look's.
    static PERMITS: Permits = Permits::default();
    /// The pictures read before, for going back to one: the most recently used kept.
    static KEPT: RefCell<KeptPictures> = RefCell::new(KeptPictures::new());
    /// The rounds of [`rest_later`] are under way.
    static RESTING: Cell<bool> = const { Cell::new(false) };
}

/// Hands over a picture that is no longer shown, which the next frame lets go of the GPU's atlas.
pub(crate) fn retire(image: Arc<RenderImage>) {
    RETIRED.with(|retired| retired.borrow_mut().push(image));
}

/// How large a picture that is `own` large by itself is drawn in `space`, all of it, on a screen with `density` of its
/// own pixels to each of these.
pub(super) fn drawn_in(own: Size<Pixels>, space: Size<Pixels>, density: f32) -> Size<Pixels> {
    let viewport = Viewport::new(space, own, density);
    viewport.drawn(viewport.times(Zoom::Fit))
}

/// Lets pictures that are no longer shown go of the GPU's atlas. Call once per frame from a view that has the
/// window (the pane's render does).
pub fn release_retired(window: &mut Window) {
    let retired = RETIRED.with(|retired| std::mem::take(&mut *retired.borrow_mut()));
    release_images(window, retired);
}

/// The rounds of [`rest_later`] end with their app. The next app on this thread starts its own.
struct Resting;

impl Drop for Resting {
    fn drop(&mut self) {
        RESTING.set(false);
    }
}

/// Has the pictures and the movies that no view shows let go of every [`REST`] from now on, until none is kept. They
/// stayed for as long as Glint ran, up to the budget: forty photos looked at in a narrow pane left 11 MB behind. A round
/// frees their tiles in every window itself: the pane would do it with its next frame, and it may draw none for a long
/// time.
fn rest_later(cx: &App) {
    if RESTING.replace(true) {
        return;
    }
    cx.spawn(async move |cx| {
        let _resting = Resting;
        loop {
            cx.background_executor().timer(REST).await;
            let movies = movie::let_go_unshown();
            let stills = KEPT.with_borrow_mut(KeptPictures::let_go_unshown);
            let retired = RETIRED.take();
            cx.update(|cx| release_images_everywhere(cx, retired));
            if !(movies || stills) {
                break;
            }
        }
    })
    .detach();
}

/// What shows through a transparent picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Backdrop {
    /// Checks.
    #[default]
    Checks,
    Dark,
    Light,
}

impl Backdrop {
    /// What is behind `entry` at first. A metafile is made for white paper: many are black lines and nothing else, which a
    /// dark theme would hide.
    fn of(entry: &FileEntry) -> Self {
        if is_metafile(entry) {
            Backdrop::Light
        } else {
            Backdrop::default()
        }
    }

    fn next(self) -> Self {
        match self {
            Backdrop::Checks => Backdrop::Dark,
            Backdrop::Dark => Backdrop::Light,
            Backdrop::Light => Backdrop::Checks,
        }
    }

    fn label(self) -> SharedString {
        match self {
            Backdrop::Checks => t!("Checks"),
            Backdrop::Dark => t!("Dark"),
            Backdrop::Light => t!("Light"),
        }
    }
}

/// A picture made for one size.
struct Held {
    picture: Picture,
    /// How many pixels it has each way.
    pixels: Size<f32>,
    /// The file has no more of them to give.
    sharpest: bool,
}

impl Held {
    fn new(image: Arc<RenderImage>, sharpest: bool) -> Self {
        Self {
            pixels: pixels_of(&image),
            picture: Picture::new(image),
            sharpest,
        }
    }

    /// Whether it is as sharp as can be when `useful` of its pixels are wanted.
    fn is_enough_for(&self, useful: Size<f32>) -> bool {
        enough_for(self.pixels, self.sharpest, useful)
    }
}

/// A picture that was read.
struct Ready {
    own: OwnSize,
    /// Some of it is see-through: only then is there a backdrop to choose.
    see_through: bool,
    /// It in its space, as it was drawn last.
    viewport: Viewport,
    /// It as it was read first, all of it as large as its space shows it. It stays to go back to.
    fitted: Held,
    /// More of its pixels, while it is drawn larger than those of `fitted`.
    sharper: Option<Held>,
}

impl Ready {
    fn new(
        Reading {
            own, viewport, decoded, ..
        }: Reading,
    ) -> Self {
        Self {
            own,
            see_through: decoded.see_through,
            viewport,
            fitted: Held::new(decoded.image, decoded.sharpest),
            sharper: None,
        }
    }

    /// The sharpest of it there is here.
    fn held(&self) -> &Held {
        self.sharper.as_ref().unwrap_or(&self.fitted)
    }
}

/// What reading the file gave.
struct Reading {
    own: OwnSize,
    /// The picture in the space it was made for.
    viewport: Viewport,
    decoded: Decoded,
    movie: Option<movie::Source>,
}

/// What a kept picture is kept for: its file, and the date and size it had. A file written since is another
/// picture.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct KeptKey {
    path: PathBuf,
    modified: i64,
    size: u64,
}

impl KeptKey {
    fn of(entry: &FileEntry) -> Self {
        Self {
            path: entry.path.clone(),
            modified: entry.modified,
            size: entry.size,
        }
    }
}

/// A picture read before, kept for going back to it.
struct Kept {
    image: Arc<RenderImage>,
    /// Its own size, and whether it is drawn from shapes.
    own: OwnSize,
    /// How many pixels it has each way.
    pixels: Size<f32>,
    /// The file has no more of them to give.
    sharpest: bool,
    /// Some of it is see-through.
    see_through: bool,
}

impl Kept {
    /// The picture as it was made, `own` large by itself.
    fn of(own: OwnSize, decoded: &Decoded) -> Self {
        Self {
            image: decoded.image.clone(),
            own,
            pixels: pixels_of(&decoded.image),
            sharpest: decoded.sharpest,
            see_through: decoded.see_through,
        }
    }

    /// How many bytes its pixels take.
    fn bytes(&self) -> u64 {
        4 * saturating_u64(self.pixels.width) * saturating_u64(self.pixels.height)
    }

    /// Whether it is as sharp as can be when `useful` of its pixels are wanted.
    fn is_enough_for(&self, useful: Size<f32>) -> bool {
        enough_for(self.pixels, self.sharpest, useful)
    }
}

/// Whether `pixels` of a picture, `sharpest` or not, are enough when `useful` of them are wanted.
fn enough_for(pixels: Size<f32>, sharpest: bool, useful: Size<f32>) -> bool {
    sharpest || (pixels.width >= useful.width && pixels.height >= useful.height)
}

/// The pictures read before, for going back to one: the least recently used let go of first, and only one no view
/// draws any more.
struct KeptPictures {
    pictures: Lru<KeptKey, Kept>,
    /// What the pictures take, in bytes.
    bytes: u64,
    budget: u64,
    count: usize,
    /// How recent the latest use was at the last round of `let_go_unshown` ([`Lru::now`]).
    rested: u64,
}

impl KeptPictures {
    fn new() -> Self {
        Self {
            pictures: Lru::new(),
            bytes: 0,
            budget: KEPT_BUDGET,
            count: KEPT_COUNT,
            rested: 0,
        }
    }

    /// The picture kept for `key`, now the most recently used.
    fn get(&mut self, key: &KeptKey) -> Option<&Kept> {
        self.pictures.touch(key);
        self.pictures.get(key)
    }

    /// Keeps `kept` for `key` in place of what was kept for it, and lets go of what no longer fits.
    fn remember(&mut self, key: KeptKey, kept: Kept) {
        self.bytes += kept.bytes();
        if let Some(old) = self.pictures.insert(key, kept) {
            self.bytes -= old.bytes();
        }
        while self.bytes > self.budget || self.pictures.len() > self.count {
            // A picture a view draws stays until that view lets it go.
            let Some((_, let_go)) = self.pictures.pop_oldest(|_, kept| Arc::strong_count(&kept.image) > 1) else {
                break;
            };
            self.bytes -= let_go.bytes();
            retire(let_go.image);
        }
    }

    /// Lets go of the pictures that no view draws and that nothing has asked for since the round before this one, and
    /// says whether one is left. One that a view draws counts as used at this round: it stays for a whole round after
    /// that view lets it go.
    fn let_go_unshown(&mut self) -> bool {
        let before = std::mem::replace(&mut self.rested, self.pictures.now());
        let is_drawn = |kept: &Kept| Arc::strong_count(&kept.image) > 1;
        let unused: Vec<KeptKey> = self.pictures.used_until(before).cloned().collect();
        for key in &unused {
            if self.pictures.get(key).is_some_and(|kept| !is_drawn(kept)) {
                self.forget(key);
            }
        }
        let drawn: Vec<KeptKey> = self
            .pictures
            .iter_mut()
            .filter(|(_, kept)| is_drawn(kept))
            .map(|(key, _)| key.clone())
            .collect();
        for key in &drawn {
            self.pictures.touch(key);
        }
        self.pictures.len() > 0
    }

    /// Forgets `key`'s picture: its file changed under it.
    fn forget(&mut self, key: &KeptKey) {
        if let Some(let_go) = self.pictures.remove(key) {
            self.bytes -= let_go.bytes();
            retire(let_go.image);
        }
    }

    /// Forgets all of them: there may be more to show of a file than when it was read.
    fn clear(&mut self) {
        while let Some((_, let_go)) = self.pictures.pop_oldest(|_, _| false) {
            self.bytes -= let_go.bytes();
            retire(let_go.image);
        }
    }
}

enum Load {
    Loading,
    Failed(Trouble),
    Ready(Ready),
}

impl From<&NoPicture> for Trouble {
    fn from(why: &NoPicture) -> Self {
        match why {
            NoPicture::Unread(error) => error.into(),
            NoPicture::TooBig => Self::too_big(),
            NoPicture::NotFlattened => Self::new(t!(
                "It was saved without the picture its layers make. Photoshop saves one with “Maximize compatibility” turned on."
            )),
            NoPicture::NoneInside => Self::new(t!(
                "Glint shows the small picture saved in an EPS file, and this one has none. Illustrator and Photoshop save one with “Preview” set to TIFF."
            ))
            .lacking(postscript::TOOL),
            NoPicture::NotDrawn(
                NotDrawn::Eps(postscript::Error::TooSlow) | NotDrawn::Metafile(metafile::Error::TooSlow),
            ) => Self::new(t!("It takes too long to draw.")).passing(),
            NoPicture::NotDrawn(NotDrawn::Eps(
                error @ (postscript::Error::Tool(_) | postscript::Error::Io(_) | postscript::Error::Windows(_)),
            )) => Self::new(t!("Glint couldn't run stet, the program that draws EPS files."))
                .passing()
                .with_raw(error),
            NoPicture::NotDrawn(_) | NoPicture::Unknown => {
                Self::new(t!("It's damaged, or Glint doesn't read its kind of picture."))
            }
        }
    }
}

/// The whole picture of `entry`, read from its file. `all` is whether every pixel is wanted of one that only Windows'
/// codecs read ([`open`]).
///
/// # Errors
///
/// Why it can't be shown, as the person is told it.
fn whole_of(
    entry: &FileEntry,
    sources: &Sources,
    all: bool,
    cx: &App,
) -> impl Future<Output = Result<Whole, Trouble>> + use<> {
    let (entry, sources) = (entry.clone(), sources.clone());
    let (renderer, background) = (cx.svg_renderer(), cx.background_executor().clone());
    let permits = PERMITS.with(Clone::clone);
    async move {
        let path = sources.file_of(&entry).await.map_err(|error| Trouble::from(&error))?;
        let whole = open(&path, &entry, &permits, &sources, renderer, &background, all).await;
        whole.map_err(|why| Trouble::from(&why))
    }
}

/// A picture on screen, with its tools.
pub struct PictureView {
    entry: FileEntry,
    place: Place,
    playback: Option<Playback>,
    sources: Sources,
    load: Load,
    waiting: Entity<Waiting>,
    zoom: Zoom,
    /// How far the picture's middle is from its space's.
    pan: Point<Pixels>,
    drag: Option<Drag>,
    /// The text in the picture, once Copy text read it. Another cell is for the picture read anew: text read for the one
    /// before comes too late.
    text: Rc<OnceCell<PageText>>,
    /// What is selected of it.
    selection: Option<Selection<usize>>,
    /// There is a word under the pointer, as it was drawn last.
    over_text: bool,
    backdrop: Backdrop,
    /// Whether the colors lens is on, and where the pointer is over the picture then.
    colors: bool,
    pointer: Option<Point<Pixels>>,
    focus: FocusHandle,
    /// Where the space for the picture is in the window, measured while drawing (a frame later it is used).
    space: Rc<Cell<Bounds<Pixels>>>,
    /// The tool that copies, while it does: the picture, or the text in it.
    copying: Option<Tool>,
    rotating: bool,
    /// Where the picture is, and so where its tools go.
    room: Room,
    /// What the row under the picture had room for when it was drawn last.
    in_row: InRow,
    /// The menu with the rest, while it is open.
    menu: Option<OpenMenu>,
    /// What draws it, when it is an EPS file.
    stet: Stet,
    loading: Keep<Task<()>>,
    /// While it is read again for more of its pixels.
    sharpening: Option<Task<()>>,
}

impl PictureView {
    /// The picture of `entry`, which starts being read at once, off the UI thread.
    pub fn new(entry: FileEntry, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let waiting = cx.new(|cx| Waiting::new(&entry, copied_first(&entry), cx));
        let mut view = PictureView {
            backdrop: Backdrop::of(&entry),
            entry,
            place: Place::Pane,
            playback: None,
            sources: sources(cx),
            load: Load::Loading,
            waiting,
            zoom: Zoom::default(),
            pan: Point::default(),
            drag: None,
            text: Rc::default(),
            selection: None,
            over_text: false,
            colors: false,
            pointer: None,
            focus: cx.focus_handle().tab_stop(true),
            space: Rc::default(),
            copying: None,
            rotating: false,
            room: Room::new(cx),
            in_row: InRow::default(),
            menu: None,
            stet: Stet::default(),
            loading: Keep::default(),
            sharpening: None,
        };
        view.wait_for_stet(window, cx);
        view.load(window, cx);
        view
    }

    /// The picture drawn at `place`, which says how much room there is for its tools.
    #[must_use]
    pub(super) fn at(mut self, place: Place) -> Self {
        self.place = place;
        self.room.is_at(place);
        self
    }

    fn local(&self) -> bool {
        on_disk(&self.entry)
    }

    fn rotatable(&self) -> bool {
        self.local() && ROTATE_EXTS.contains(&self.entry.ext())
    }

    fn can_be_wallpaper(&self) -> bool {
        self.local() && WALLPAPER_EXTS.contains(&self.entry.ext())
    }

    /// Reads the picture, to show all of it in place of what is there now.
    fn load(&mut self, window: &Window, cx: &mut Context<Self>) {
        rest_later(cx);
        self.playback = None;
        self.sharpening = None;
        self.text = Rc::default();
        self.selection = None;
        self.zoom = Zoom::Fit;
        self.pan = Point::default();
        let key = KeptKey::of(&self.entry);
        if let Some(coming) = ahead::coming(&key) {
            self.loading.hold(cx.spawn_in(window, async move |this, cx| {
                // Nothing is sent: it closes once the picture was read, or couldn't be.
                coming.recv().await.ok();
                this.update_in(cx, |this, window, cx| {
                    this.load(window, cx);
                    cx.notify();
                })
                .ok();
            }));
            return;
        }
        if let Some(ticket) = movie::cached(&key) {
            let clip = &ticket.clip;
            self.load = Load::Ready(Ready {
                own: clip.own,
                see_through: clip.transparent(),
                viewport: self.viewport_of(clip.own, window),
                fitted: Held::new(clip.first.clone(), !clip.reduced()),
                sharper: None,
            });
            self.playback = Some(Playback::new(ticket));
            self.loading.hold(None);
            return;
        }
        if let Some(ready) = self.kept(window) {
            self.load = Load::Ready(ready);
            self.loading.hold(None);
            return;
        }
        let loading = self.read(false, window, cx, |this, read, cx| {
            this.load = match read {
                Ok(mut reading) => {
                    if let Some(source) = reading.movie.take() {
                        let ticket = source.start(KeptKey::of(&this.entry), cx);
                        // The other view may have finished reading the same GIF in the meantime.
                        reading.decoded.image = ticket.clip.first.clone();
                        reading.decoded.see_through = ticket.clip.transparent();
                        this.playback = Some(Playback::new(ticket));
                    } else {
                        let picture = Kept::of(reading.own, &reading.decoded);
                        KEPT.with_borrow_mut(|kept| kept.remember(KeptKey::of(&this.entry), picture));
                        rest_later(cx);
                    }
                    Load::Ready(Ready::new(reading))
                }
                Err(trouble) => {
                    if trouble.lacks().is_some() {
                        this.offer_stet(cx);
                    }
                    Load::Failed(trouble)
                }
            };
        });
        self.loading.hold(loading);
    }

    /// The picture of this file kept from before, ready to draw at the size it has now, if it is enough for that.
    fn kept(&self, window: &Window) -> Option<Ready> {
        let key = KeptKey::of(&self.entry);
        KEPT.with_borrow_mut(|kept| {
            let picture = kept.get(&key)?;
            let viewport = self.viewport_of(picture.own, window);
            let useful = self.useful(picture.own, viewport);
            // Before the first frame the room is taken to be the window's, which is more than the picture's space:
            // what was kept for that space is enough then, and the first frame measures it right.
            (self.space.get().size.is_zero() || picture.is_enough_for(useful)).then(|| Ready {
                own: picture.own,
                see_through: picture.see_through,
                viewport,
                fitted: Held::new(picture.image.clone(), picture.sharpest),
                sharper: None,
            })
        })
    }

    /// Reads the picture anew, after it couldn't be shown or when there may be more to show of it.
    fn again(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.load = Load::Loading;
        self.load(window, cx);
        cx.notify();
    }

    /// Reads the picture again when more of its pixels are wanted than are held, and lets go of those that aren't
    /// wanted any more. What is there stays on screen meanwhile.
    fn keep_sharp(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.playback.is_some() {
            self.keep_gif_colors(cx);
            return;
        }
        let Load::Ready(ready) = &self.load else { return };
        let useful = self.useful(ready.own, ready.viewport);
        if ready.fitted.is_enough_for(useful) {
            self.sharpening = None;
            if let Load::Ready(ready) = &mut self.load {
                ready.sharper = None;
            }
        } else if !ready.held().is_enough_for(useful) && self.sharpening.is_none() {
            self.sharpening = Some(self.read(true, window, cx, |this, read, _| {
                this.sharpening = None;
                let Load::Ready(ready) = &mut this.load else { return };
                match read {
                    Ok(Reading { own, decoded, .. }) if own == ready.own => {
                        ready.sharper = Some(Held::new(decoded.image, decoded.sharpest));
                    }
                    // The file isn't there any more, or is another picture by now, which the folder will tell. Until
                    // then, what is here is all there is.
                    _ => {
                        ready.sharper = None;
                        ready.fitted.sharpest = true;
                    }
                }
            }));
        }
    }

    /// Reads the picture, makes it as large as it is drawn by then, and hands it to `done`, or why it can't be shown. When
    /// it is `sharper` than what is there and zoomed, it gets some [`HEADROOM`]: one that only fits its space has no
    /// step of the zoom to be ahead of, and was held whole where a quarter of it served (one that the pane read before
    /// its space grew, or before Quick Look took it over). It stops when the task is dropped.
    fn read(
        &self,
        sharper: bool,
        window: &Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Result<Reading, Trouble>, &mut Context<Self>) + 'static,
    ) -> Task<()> {
        let whole = whole_of(&self.entry, &self.sources, sharper, cx);
        let headroom = if sharper && self.zoom != Zoom::Fit {
            HEADROOM
        } else {
            1.
        };
        cx.spawn_in(window, async move |this, cx| {
            let read = match whole.await {
                Ok(whole) => {
                    let made = Self::make(&this, whole, headroom, cx).await;
                    made.map_err(|why| Trouble::from(&why))
                }
                Err(trouble) => Err(trouble),
            };
            this.update(cx, |this, cx| {
                done(this, read, cx);
                cx.notify();
            })
            .ok();
        })
    }

    /// Makes of the `whole` picture the one to draw, `headroom` times as large as it is drawn now: only once it was read
    /// is it known how large it is, and so where.
    ///
    /// # Errors
    ///
    /// Why there is none. Nobody hears it when the view has gone.
    async fn make(
        this: &WeakEntity<Self>,
        whole: Whole,
        headroom: f32,
        cx: &mut AsyncWindowContext,
    ) -> Result<Reading, NoPicture> {
        let own = whole.own_size();
        let placed = this.update_in(cx, |this, window, _| {
            let viewport = this.viewport_of(own, window);
            (viewport, this.useful(own, viewport))
        });
        let (viewport, useful) = placed.map_err(|_| NoPicture::Unknown)?;
        let drawn = useful.map(|side| side * headroom);
        let background = cx.background_executor().clone();
        let (decoded, movie) =
            while_waited_for(&background, move |waited_for| whole.preview(drawn, waited_for)).await?;
        Ok(Reading {
            own,
            viewport,
            decoded,
            movie,
        })
    }

    /// The room there is for the picture. Until it was measured that is taken to be the window's.
    fn space_for(&self, window: &Window) -> Size<Pixels> {
        let measured = self.space.get().size;
        if measured.is_zero() {
            window.viewport_size()
        } else {
            measured
        }
    }

    /// The picture, `own` large, in the room there is for it.
    fn viewport_of(&self, own: OwnSize, window: &Window) -> Viewport {
        let density = window.scale_factor();
        Viewport::new(self.space_for(window), own.on_screen(density), density)
    }

    /// Where it is drawn, in the window.
    #[must_use]
    pub fn placed(&self) -> Option<Bounds<Pixels>> {
        let Load::Ready(ready) = &self.load else { return None };
        let mut placed = ready.viewport.placed(ready.viewport.times(self.zoom), self.pan);
        placed.origin += self.space.get().origin;
        Some(placed)
    }

    /// Takes in how the picture is in the space that was measured last. The frame being made may have another for it, so
    /// what is moved stays where it is until then.
    fn measure(&mut self, window: &Window) {
        let Load::Ready(ready) = &self.load else { return };
        let viewport = self.viewport_of(ready.own, window);
        if let Load::Ready(ready) = &mut self.load {
            ready.viewport = viewport;
        }
    }

    /// Takes in the space that this frame has for the picture, which is another once the pane or the window was resized,
    /// or once Quick Look's box has taken the picture's shape.
    fn follow_space(&mut self, window: &Window) {
        self.measure(window);
        let Load::Ready(ready) = &self.load else { return };
        if self.place == Place::QuickLook && !self.space.get().size.is_zero() {
            (self.zoom, self.pan) = ahead::looked_into(&self.entry.path, ready.own, self.zoom, self.pan);
        }
        self.pan = ready.viewport.held(self.pan, ready.viewport.times(self.zoom));
    }

    /// How many of the picture's pixels there is a use for: as many as it is drawn on, and all of them while the colors
    /// lens is on, which shows them one by one.
    fn useful(&self, own: OwnSize, viewport: Viewport) -> Size<f32> {
        if self.colors && !own.shapes {
            own.size
        } else {
            viewport.pixels(viewport.times(self.zoom))
        }
    }

    /// Copy text: the text in it, read by Windows' OCR, to the clipboard. The text goes there even if the window
    /// closed meanwhile, as only the notice needs the window. From then on the words can be selected, and are there to
    /// be copied again.
    fn copy_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.copying.is_some() {
            return;
        }
        self.copying = Some(Tool::CopyText);
        cx.notify();
        let (ocr, path) = (self.sources.ocr.clone(), self.entry.path.clone());
        let text = self.text.clone();
        cx.spawn_in(window, async move |this, cx| {
            let read = match text.get() {
                Some(read) => Ok(read),
                None => ocr(&path).await.map(|read| text.get_or_init(|| read)),
            };
            let notice = AsyncApp::update(cx, |cx| match read {
                Ok(read) if read.is_empty() => Notification::info(t!("No text found in this picture")),
                Ok(read) => {
                    let read = read.as_str();
                    match clipboard::copy_text(cx, read.to_owned()) {
                        Ok(()) => {
                            let title = match read.lines().count() {
                                1 => t!("Copied a line of text"),
                                lines => t!("Copied {lines} of text", lines = plural(lines, "line")),
                            };
                            let first = read.lines().next().unwrap_or_default();
                            Notification::success(first.to_owned()).title(title)
                        }
                        Err(clipboard::NotCopied) => clipboard::not_copied(t!("Couldn't copy the text in the picture")),
                    }
                }
                Err(error) => Notification::error(error.to_string()).title(t!("Couldn't read the text")),
            });
            // A picture that closed meanwhile has nothing to show, and a window that closed no one to tell.
            this.update(cx, |this, cx| {
                this.copying = None;
                cx.notify();
            })
            .ok();
            cx.update(|window, cx| window.push_notification(notice, cx)).ok();
        })
        .detach();
    }

    /// Copy picture: the picture itself, to the clipboard. Once it is there, `say` says so.
    fn copy(&mut self, say: impl FnOnce(&mut Window, &mut App) + 'static, window: &Window, cx: &mut Context<Self>) {
        if self.copying.is_some() {
            return;
        }
        self.copying = Some(Tool::Copy);
        cx.notify();
        let copying = copy_and_say(&self.entry.path, say, window, cx);
        cx.spawn(async move |this, cx| {
            copying.await;
            this.update(cx, |this, cx| {
                this.copying = None;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Rotate: a quarter clockwise, in place; the folder is read again.
    fn rotate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rotating {
            return;
        }
        self.rotating = true;
        cx.notify();
        let running = (self.sources.rotate)(&self.entry.path);
        let name = self.entry.name.clone();
        cx.spawn_in(window, async move |this, cx| {
            let done = running.await;
            this.update_in(cx, |this, window, cx| {
                this.rotating = false;
                match done {
                    Ok(()) => {
                        // The file is another picture now, whatever its entry still says.
                        KEPT.with_borrow_mut(|kept| kept.forget(&KeptKey::of(&this.entry)));
                        this.load(window, cx);
                        if let Some(explorer) = explorer::try_explorer(cx) {
                            explorer.update(cx, |explorer, cx| explorer.reload(None, cx).detach());
                        }
                    }
                    Err(error) => window.push_notification(
                        Notification::error(error.to_string()).title(t!("Couldn't rotate “{name}”", name = name)),
                        cx,
                    ),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Wallpaper: sets it as the desktop background.
    fn set_wallpaper(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let running = (self.sources.wallpaper)(&self.entry.path);
        let name = self.entry.name.clone();
        cx.spawn_in(window, async move |this, cx| {
            let done = running.await;
            this.update_in(cx, |_, window, cx| match done {
                Ok(()) => window.push_notification(
                    Notification::success(t!("“{name}” is now your desktop background", name = name)),
                    cx,
                ),
                Err(error) => window.push_notification(
                    Notification::error(error.to_string()).title(t!("Couldn't set the desktop background")),
                    cx,
                ),
            })
            .ok();
        })
        .detach();
    }
}

/// "Copy picture": puts the picture in the file at `path` on the clipboard, to be pasted into a chat or a document as a
/// picture, and says that it is there or why it isn't. It gets there even if the window closes meanwhile.
pub fn copy_picture(path: &Path, window: &Window, cx: &mut App) -> Task<()> {
    copy_and_say(path, say_copied, window, cx)
}

/// Copies the picture as [`copy_picture`] does, with `say` to say that it is on the clipboard.
fn copy_and_say(
    path: &Path,
    say: impl FnOnce(&mut Window, &mut App) + 'static,
    window: &Window,
    cx: &mut App,
) -> Task<()> {
    let copying = (sources(cx).copy)(path);
    window.spawn(cx, async move |cx| {
        let copied = copying.await;
        cx.update(|window, cx| match copied {
            Ok(()) => say(window, cx),
            Err(error) => {
                let notice = Notification::error(error.to_string()).title(t!("Couldn't copy the picture"));
                window.push_notification(notice, cx);
            }
        })
        .ok();
    })
}

/// Says in a notice that a picture is on the clipboard.
fn say_copied(window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::success(t!("Copied the picture")), cx);
}

impl Focusable for PictureView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

#[cfg(test)]
impl PictureView {
    /// The picture's own size, once it was read.
    #[must_use]
    pub fn dimensions(&self) -> Option<(f32, f32)> {
        let Load::Ready(ready) = &self.load else { return None };
        Some((ready.own.size.width, ready.own.size.height))
    }

    /// Why it isn't shown.
    #[must_use]
    pub fn failure(&self) -> Option<&Trouble> {
        match &self.load {
            Load::Failed(trouble) => Some(trouble),
            _ => None,
        }
    }

    /// How many of its pixels are held, each way.
    #[must_use]
    pub fn held(&self) -> Option<(f32, f32)> {
        let Load::Ready(ready) = &self.load else { return None };
        let pixels = ready.held().pixels;
        Some((pixels.width, pixels.height))
    }

    /// The space it is drawn in, in the window.
    #[must_use]
    pub fn space(&self) -> Bounds<Pixels> {
        self.space.get()
    }

    /// What shows through it.
    #[must_use]
    pub fn backdrop(&self) -> Backdrop {
        self.backdrop
    }

    /// The labels of the rows of its menu, while that is open.
    pub fn menu_labels(&self, cx: &App) -> Vec<String> {
        let Some(open) = &self.menu else { return Vec::new() };
        let rows = open.view().read(cx).nodes().iter().filter_map(|node| match node {
            Node::Item(entry) => Some(entry.label.to_string()),
            _ => None,
        });
        rows.collect()
    }
}

/// How a turn of the wheel zooms by `step`: in for up, out for down, and not at all for a scroll with no vertical
/// part (a tilt wheel, or a touchpad moved sideways).
pub(crate) fn wheel_zoom(event: &ScrollEvent, step: f32) -> Option<f32> {
    match event.delta.pixel_delta(px(16.)).y.partial_cmp(&px(0.))? {
        std::cmp::Ordering::Greater => Some(step),
        std::cmp::Ordering::Less => Some(1. / step),
        std::cmp::Ordering::Equal => None,
    }
}

/// A canvas over the space a picture has that keeps in `space` where that is in the window, and asks the view `id` for a
/// frame when it changes.
pub fn measuring(space: Rc<Cell<Bounds<Pixels>>>, id: EntityId) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            if space.get() != bounds {
                space.set(bounds);
                // Not `cx.notify` here: GPUI drops a redraw asked for during a draw. After this frame, it counts.
                window.on_next_frame(move |_, cx| cx.notify(id));
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::ImageFormat;

    #[test]
    fn formats_are_told_by_their_first_bytes_and_svg_by_its_text() {
        assert_eq!(sniff(&[0x89, b'P', b'N', b'G', 0, 0], "png"), Some(ImageFormat::Png));
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0], "bin"), Some(ImageFormat::Jpeg));
        assert_eq!(sniff(b"GIF89a....", "gif"), Some(ImageFormat::Gif));
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 ", "webp"), Some(ImageFormat::Webp));
        assert_eq!(sniff(b"BM\0\0", "bmp"), Some(ImageFormat::Bmp));
        assert_eq!(sniff(&[b'I', b'I', 42, 0, 8], "tif"), Some(ImageFormat::Tiff));
        assert_eq!(sniff(&[0, 0, 1, 0, 1, 0], "ico"), Some(ImageFormat::Ico));
        assert_eq!(sniff(b"P6\n1 1\n255\n", "ppm"), Some(ImageFormat::Pnm));
        assert_eq!(
            sniff(b"<?xml version=\"1.0\"?><svg xmlns=\"x\"/>", "txt"),
            Some(ImageFormat::Svg)
        );
        assert_eq!(sniff(b"anything", "svg"), Some(ImageFormat::Svg));
        // HEIC and the rest are not GPUI's: Windows' thumbnail stands in.
        assert_eq!(sniff(b"\0\0\0\x18ftypheic", "heic"), None);
    }

    #[test]
    fn a_metafile_that_isnt_drawn_says_why() {
        use metafile::{Error, Failed};
        let trouble = |why: Error| Trouble::from(&NoPicture::from(why));
        let slow = Trouble::new("It takes too long to draw.").passing();
        assert_eq!(trouble(Error::TooSlow), slow);
        assert_eq!(trouble(Failed::TooLarge.into()), Trouble::too_big());
        let damaged = Trouble::new("It's damaged, or Glint doesn't read its kind of picture.");
        for why in [Error::Ended, Failed::Broken.into(), Failed::ForPlus.into()] {
            assert_eq!(trouble(why), damaged);
        }
    }

    #[test]
    fn the_backdrop_cycles_through_checks_dark_and_light() {
        let mut b = Backdrop::Checks;
        let mut seen = Vec::new();
        for _ in 0..4 {
            seen.push(b);
            b = b.next();
        }
        assert_eq!(
            seen,
            [Backdrop::Checks, Backdrop::Dark, Backdrop::Light, Backdrop::Checks]
        );
    }

    /// A kept picture of 4 x 4 pixels, taking [`ONE_FRAME`] bytes.
    fn kept_frame() -> Kept {
        Kept {
            image: Arc::new(RenderImage::new([image::Frame::new(image::RgbaImage::new(4, 4))])),
            own: OwnSize {
                size: size(4., 4.),
                shapes: false,
            },
            pixels: size(4., 4.),
            sharpest: true,
            see_through: false,
        }
    }

    /// The bytes one [`kept_frame`] takes.
    const ONE_FRAME: u64 = 4 * 4 * 4;

    fn key(name: &str) -> KeptKey {
        KeptKey {
            path: name.into(),
            modified: 0,
            size: 0,
        }
    }

    #[test]
    fn a_picture_past_the_budget_lets_go_of_the_oldest_one_nobody_draws() {
        let mut kept = KeptPictures {
            budget: 2 * ONE_FRAME,
            ..KeptPictures::new()
        };
        for name in ["a", "b", "c"] {
            kept.remember(key(name), kept_frame());
        }
        assert!(kept.get(&key("a")).is_none(), "the oldest went");
        assert!(kept.get(&key("b")).is_some() && kept.get(&key("c")).is_some());
        // One a view draws stays, and the next oldest goes in its place.
        let drawn = kept.get(&key("b")).expect("b is kept").image.clone();
        kept.remember(key("d"), kept_frame());
        assert!(kept.get(&key("c")).is_none(), "c went in b's place");
        assert!(kept.get(&key("b")).is_some(), "b is drawn");
        drop(drawn);
    }

    /// Bug: the pictures looked at stayed for as long as Glint ran, up to the budget: forty photos in a narrow pane
    /// left 11 MB behind.
    #[test]
    fn a_picture_left_behind_is_let_go_of_after_a_whole_round_without_a_view() {
        let mut kept = KeptPictures::new();
        kept.remember(key("a"), kept_frame());
        kept.remember(key("b"), kept_frame());
        let drawn = kept.get(&key("a")).expect("a is kept").image.clone();
        assert!(kept.let_go_unshown(), "both were read since the round before");
        assert!(kept.get(&key("b")).is_some(), "b was asked for");
        assert!(kept.let_go_unshown() && kept.let_go_unshown());
        assert!(
            kept.pictures.get(&key("b")).is_none(),
            "nothing asked for b for a whole round"
        );
        assert!(
            kept.let_go_unshown() && kept.pictures.get(&key("a")).is_some(),
            "a view draws a"
        );
        drop(drawn);
        assert!(kept.let_go_unshown(), "a was drawn at the round before");
        assert!(!kept.let_go_unshown(), "nothing is left");
        assert_eq!(kept.bytes, 0);
    }

    #[test]
    fn a_picture_read_ahead_stays_when_it_and_the_one_on_screen_are_past_the_budget() {
        KEPT.with_borrow_mut(|kept| kept.budget = ONE_FRAME);
        let on_screen = kept_frame();
        let _drawn = on_screen.image.clone();
        KEPT.with_borrow_mut(|kept| kept.remember(key("a"), on_screen));
        ahead::set(key("b"), kept_frame());
        assert!(ahead::coming(&key("b")).is_none(), "it is here");
        assert!(KEPT.with_borrow_mut(|kept| kept.get(&key("b")).is_some()));
    }
}
