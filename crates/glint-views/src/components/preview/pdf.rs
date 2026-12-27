//! PDF pages drawn natively with Windows.Data.Pdf.
//!
//! - A page is drawn at its size on screen times the window's scale (sharp at 125% and 150%), kept
//!   under [`MAX_PAGE_PIXELS`]. A page stays drawn at its old resolution, stretched, until the one for the new
//!   zoom arrives.
//! - The scroll is the view's own (the `Scroll` handle, also the scroll bar's), because the pages' places are
//!   known exactly and a zoom has to keep the page at the top of the box where it was.
//! - The text of the pages is read apart from their pictures (`texts.rs`), once something needs it: it is selected
//!   (`select.rs`) and copied (`copy.rs`), and words are found in it (`search.rs`), by the list's search too
//!   (`passage.rs`).

mod copy;
mod draw;
mod layout;
mod passage;
mod places;
mod search;
mod select;
mod texts;
mod worker;

use super::previewer::Previewer as _;
use super::room::Room;
use super::sources::{ArchiveError, Ask, sources};
use super::states::Waiting;
use super::toolbar::{ZoomCommand, pinch_zoom, wheel_zoom};
use super::trouble::Trouble;
use crate::frames::Frames;
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::t;
use copy::Copying;
use glint_model::entries::{FileEntry, is_archived};
use glint_model::page_text::Area;
use glint_model::text::typed_number;
use glint_win::security::secret::Secret;
use gpui_kit::{Bounds, FocusHandle, Focusable, KeyDownEvent, PinchEvent, RenderImage, ScrollEvent, Task, point, size};
pub use layout::{Anchor, Layout, device_size, zoom_in, zoom_out};
use passage::Wanted;
use places::{Place, Places};
use search::Search;
use select::{Drag, Selection, Spot};
use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use texts::Texts;
pub use texts::{CoreText, PdfText};
pub use worker::{Document, OpenError, PageSize, PdfEngine, Want, WindowsPdf};
use worker::{Reply, Session};

/// A PDF bigger than this isn't previewed.
pub const MAX_BYTES: u64 = 256 * 1024 * 1024;
/// Nor is one that says it has more pages than this: each takes a place in the column, and the number is only what the
/// file claims.
pub const MAX_PAGES: usize = 100_000;
/// The longest side a page is laid out with, in device-independent pixels: 200 inches, the format's own limit without
/// the scale a page can ask for. A longer page is shown smaller.
const MAX_SIDE: f32 = 19_200.;
/// The space around the pages, and between them, in pixels.
pub const PAD: f32 = 16.;
pub const GAP: f32 = 12.;
/// The zoom steps of the buttons and keys (Edge's viewer's, with room to see a whole sheet at the small end).
pub const ZOOM_STEPS: [f32; 19] = [
    0.1, 0.15, 0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1., 1.1, 1.25, 1.5, 1.75, 2., 2.5, 3., 4., 5.,
];
/// The zoom limits, and the biggest fit-to-width makes a small page.
pub const MIN_ZOOM: f32 = 0.05;
pub const MAX_ZOOM: f32 = 5.;
const MAX_FIT: f32 = 4.;
/// The most pixels one drawn page has (8 MP is 32 MB), so a zoomed-in page can't take the machine's memory.
pub const MAX_PAGE_PIXELS: u64 = 8_000_000;
/// All the drawn pages together are kept under this; the farthest from the box go first (never one on screen).
pub const CACHE_BUDGET: usize = 160 << 20;
/// Pages are asked for within this many box-heights of the box, and kept within [`KEEP`].
const NEAR: f32 = 1.;
const KEEP: f32 = 2.5;
/// What a wheel notch or an arrow key scrolls.
const LINE: f32 = 48.;
/// The size read pages' sizes for before they are sent in a batch.
const SIZE_BATCH: Duration = Duration::from_millis(25);
/// Letter, in device-independent pixels (96 to the inch), for a page whose size Windows can't tell.
const LETTER: PageSize = PageSize {
    width: 816.,
    height: 1056.,
};

#[derive(Clone, Copy, Default)]
struct ScrollState {
    x: f32,
    y: f32,
    viewport: Bounds<Pixels>,
    content: (f32, f32),
}

/// The view's scroll position, shared with the scroll bar (which drags it) and the measuring canvas.
#[derive(Clone, Default)]
struct Scroll(Rc<Cell<ScrollState>>);

impl Scroll {
    fn get(&self) -> ScrollState {
        self.0.get()
    }

    fn edit(&self, f: impl FnOnce(&mut ScrollState)) {
        let mut state = self.0.get();
        f(&mut state);
        self.0.set(state);
    }

    fn viewport(&self) -> (f32, f32) {
        let s = self.get().viewport.size;
        (f32::from(s.width), f32::from(s.height))
    }

    /// The farthest the column can be scrolled either way.
    fn max(&self) -> (f32, f32) {
        let s = self.get();
        let (w, h) = self.viewport();
        ((s.content.0 - w).max(0.), (s.content.1 - h).max(0.))
    }

    /// Moves to `(x, y)`, kept inside the column; true when that moved it.
    fn set(&self, x: f32, y: f32) -> bool {
        let (mx, my) = self.max();
        let before = self.get();
        let (x, y) = (x.clamp(0., mx), y.clamp(0., my));
        self.edit(|s| {
            s.x = x;
            s.y = y;
        });
        (before.x - x).abs() > 0.01 || (before.y - y).abs() > 0.01
    }

    fn by(&self, dx: f32, dy: f32) -> bool {
        let s = self.get();
        self.set(s.x + dx, s.y + dy)
    }
}

impl base::ScrollbarHandle for Scroll {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.get().viewport
    }

    fn offset(&self) -> Point<Pixels> {
        let s = self.get();
        point(px(-s.x), px(-s.y))
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        self.set(-f32::from(offset.x), -f32::from(offset.y));
    }

    fn content_size(&self) -> Size<Pixels> {
        let s = self.get();
        size(px(s.content.0), px(s.content.1))
    }
}

/// What the view is doing with the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Being opened.
    Opening,
    /// Needs a password (`wrong`: the one tried didn't open it).
    Password { wrong: bool },
    /// Can't be shown, and why.
    Failed(Trouble),
    /// Open: the pages are drawn.
    Ready,
}

/// A page drawn, and the size it was drawn at.
struct Drawn {
    image: Arc<RenderImage>,
    want: (u32, u32),
    bytes: usize,
}

/// How the person asked for the zoom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Zoom {
    /// Fit to width: follows the box.
    Fit,
    /// A step (or the fit, once changed): 1 is 96 dots to the inch.
    Factor(f32),
}

/// Where the password of a locked PDF is typed.
struct PasswordBox {
    input: Entity<InputState>,
    /// What was typed is being tried.
    busy: bool,
    _heard: Subscription,
}

/// A PDF's pages, drawn by Windows and shown in a scrolling column with zoom, a page box, Copy text and Find.
pub struct PdfView {
    entry: FileEntry,
    engine: Arc<dyn PdfEngine>,
    source: Arc<dyn PdfText>,
    extract: Option<Ask<Result<PathBuf, ArchiveError>>>,
    state: State,
    waiting: Entity<Waiting>,
    session: Option<Session>,
    /// What is written on the pages, of the PDF that the session opens.
    texts: Option<Texts>,
    /// The path the worker opens (the archive's copy, when it is in one).
    path: PathBuf,
    layout: Option<Layout>,
    zoom: Zoom,
    scroll: Scroll,
    places: Places,
    /// Where it is opened, until its pages are laid out: where it was looked at last.
    opens_at: Option<Place>,
    /// Where it is, as it was drawn last.
    place: Option<Place>,
    /// Where its pages are drawn, and so where its tools go.
    room: Room,
    drawn: HashMap<usize, Drawn>,
    /// Pages that failed to draw at a size, so they aren't asked for again at it.
    failed: HashMap<usize, (u32, u32)>,
    /// The last list sent to the worker.
    asked: Vec<Want>,
    /// Pictures let go of, until a frame can drop them from the GPU's atlas.
    retired: Vec<Arc<RenderImage>>,
    focus: FocusHandle,
    go_to: Entity<InputState>,
    /// The box for the password, while it is asked for.
    password: Option<PasswordBox>,
    drag: Option<Drag>,
    /// Scrolls on while text is being selected.
    pulling: Keep<Frames>,
    selection: Option<Selection>,
    copying: Option<Copying>,
    /// There is text under the pointer, as it was drawn last.
    over_text: bool,
    /// The text of the pages in view is wanted: the pointer was over them, say.
    reads: bool,
    /// The pages whose text was asked for last, as they were in view.
    read: Range<usize>,
    reading: Keep<Task<()>>,
    search: Option<Search>,
    /// What the list's search found on a page, until that is shown.
    wanted: Option<Wanted>,
    task: Keep<Task<()>>,
    pump: Keep<Task<()>>,
    subscriptions: Vec<Subscription>,
}

impl PdfView {
    /// The pages of the PDF `entry`, drawn by Windows. Opening starts at once, off the UI thread.
    pub fn new(entry: FileEntry, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let extract = is_archived(&entry).then(|| sources(cx).extract);
        Self::with_engine(entry, Arc::new(WindowsPdf), Arc::new(CoreText), extract, window, cx)
    }

    /// The pages drawn at `place`, which says how much room there is for their tools. What the list's search finds on
    /// them is shown there.
    #[must_use]
    pub(super) fn at(mut self, place: super::Place, cx: &mut Context<Self>) -> Self {
        self.room.is_at(place);
        self.show_passages(place, cx);
        self
    }

    /// [`PdfView::new`] over `engine` and the text from `source` (tests pass fakes); `extract` copies a file out of an
    /// archive.
    pub fn with_engine(
        entry: FileEntry,
        engine: Arc<dyn PdfEngine>,
        source: Arc<dyn PdfText>,
        extract: Option<Ask<Result<PathBuf, ArchiveError>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let extracting = extract.as_ref().map(|_| t!("Extracting from the archive…"));
        let waiting = cx.new(|cx| Waiting::new(&entry, extracting, cx));
        let go_to = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Page")));
        let subscriptions = vec![
            cx.subscribe_in(&go_to, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.go_from_box(window, cx);
                }
            }),
            // The pictures let go of the GPU's atlas, window or no window left.
            cx.on_release_in(window, |this, window, _| {
                release_images(window, this.drawn.drain().map(|(_, drawn)| drawn.image));
                release_images(window, this.retired.drain(..));
            }),
        ];
        let mut view = PdfView {
            path: entry.path.clone(),
            entry,
            engine,
            source,
            extract,
            state: State::Opening,
            waiting,
            session: None,
            texts: None,
            layout: None,
            zoom: Zoom::Fit,
            scroll: Scroll::default(),
            places: Places::of(cx),
            opens_at: None,
            place: None,
            room: Room::new(cx),
            drawn: HashMap::new(),
            failed: HashMap::new(),
            asked: Vec::new(),
            retired: Vec::new(),
            focus: cx.focus_handle().tab_stop(true),
            go_to,
            password: None,
            drag: None,
            pulling: Keep::default(),
            selection: None,
            copying: None,
            over_text: false,
            reads: false,
            read: 0..0,
            reading: Keep::default(),
            search: None,
            wanted: None,
            task: Keep::default(),
            pump: Keep::default(),
            subscriptions,
        };
        view.start(window, cx);
        view
    }

    /// What the view is doing: opening, asking for a password, failed, or showing pages.
    #[cfg(test)]
    #[must_use]
    pub fn state(&self) -> &State {
        &self.state
    }

    /// How many pages the PDF has, once it is open.
    pub fn page_count(&self) -> Option<usize> {
        self.layout.as_ref().map(Layout::len)
    }

    /// The page at the middle of the box (1 is the first), once open.
    #[must_use]
    pub fn current_page(&self) -> Option<usize> {
        let layout = self.layout.as_ref()?;
        let state = self.scroll.get();
        let (_, h) = self.scroll.viewport();
        Some(layout.page_at(state.y + h / 2.) + 1)
    }

    /// The zoom now (1 is 96 dots to the inch, the PDF at its own size).
    #[must_use]
    pub fn zoom(&self) -> f32 {
        match (self.zoom, &self.layout) {
            (Zoom::Factor(zoom), _) => zoom,
            (Zoom::Fit, Some(layout)) => layout.fit_zoom(self.scroll.viewport().0),
            (Zoom::Fit, None) => 1.,
        }
    }

    /// Whether the zoom follows the width of the box.
    #[must_use]
    pub fn is_fit(&self) -> bool {
        self.zoom == Zoom::Fit
    }

    /// The pages held drawn now (1 is the first), for the tests of what is let go.
    #[cfg(test)]
    #[must_use]
    pub fn drawn_pages(&self) -> Vec<usize> {
        let mut pages: Vec<usize> = self.drawn.keys().map(|p| p + 1).collect();
        pages.sort_unstable();
        pages
    }

    /// The bytes of the pages held drawn.
    #[cfg(test)]
    #[must_use]
    pub fn drawn_bytes(&self) -> usize {
        self.drawn.values().map(|d| d.bytes).sum()
    }

    /// Where the scroll is: pixels from the top of the first page's margin.
    #[cfg(test)]
    #[must_use]
    pub fn scrolled(&self) -> f32 {
        self.scroll.get().y
    }

    /// Starts over: the archive's copy first, then the worker.
    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.entry.size > MAX_BYTES {
            self.state = State::Failed(Trouble::too_big());
            return;
        }
        self.state = State::Opening;
        cx.notify();
        match self.extract.clone() {
            Some(extract) => {
                let running = extract(&self.entry.path);
                self.task.hold(cx.spawn_in(window, async move |this, cx| {
                    let copy = running.await;
                    this.update_in(cx, |this, window, cx| match copy {
                        Ok(path) => {
                            this.path = path;
                            this.open(None, window, cx);
                        }
                        Err(error) => this.fail(Trouble::from(&error), cx),
                    })
                    .ok();
                }));
            }
            None => self.open(None, window, cx),
        }
    }

    /// Opens the PDF on a worker thread with `password`, and listens for what it says.
    fn open(&mut self, password: Option<Secret>, window: &mut Window, cx: &mut Context<Self>) {
        let (session, replies) = Session::start(self.engine.clone(), self.path.clone(), password.clone());
        let pictures = session.pictures();
        self.texts = Some(Texts::of(self.source.clone(), self.path.clone(), password, pictures));
        self.session = Some(session);
        self.asked.clear();
        self.read = 0..0;
        self.pump.hold(cx.spawn_in(window, async move |this, cx| {
            while let Ok(reply) = replies.recv().await {
                if this
                    .update_in(cx, |this, window, cx| this.heard(reply, window, cx))
                    .is_err()
                {
                    return;
                }
            }
            // The worker ended without opening it: it could not start, or died.
            this.update_in(cx, |this, _, cx| {
                if this.state == State::Opening {
                    this.fail(Trouble::broken_off(), cx);
                }
            })
            .ok();
        }));
        cx.notify();
    }

    fn fail(&mut self, trouble: Trouble, cx: &mut Context<Self>) {
        self.state = State::Failed(trouble);
        self.session = None;
        self.password = None;
        cx.notify();
    }

    fn heard(&mut self, reply: Reply, window: &mut Window, cx: &mut Context<Self>) {
        match reply {
            Reply::Opened { pages, first } => {
                self.password = None;
                if pages == 0 {
                    self.fail(Trouble::new(t!("This PDF has no pages.")), cx);
                    return;
                }
                self.layout = Some(Layout::new(pages, first));
                self.opens_at = self.places.get(&self.entry.path);
                self.zoom = self.opens_at.map_or(Zoom::Fit, |place| place.zoom);
                let x = self.opens_at.map_or(0., |place| place.x);
                self.scroll.edit(|s| (s.x, s.y) = (x, 0.));
                // Not focused: the file list keeps the keyboard while the selection moves; a click on the pages takes
                // it.
                self.state = State::Ready;
                self.begin_search(cx);
            }
            Reply::Failed(error) => {
                self.session = None;
                if matches!(error, OpenError::Password { .. }) {
                    self.ask_password(window, cx);
                } else {
                    self.password = None;
                }
                self.state = match error {
                    OpenError::Password { wrong } => State::Password { wrong },
                    OpenError::NotPdf if self.entry.ext() == "ai" => State::Failed(Trouble::new(t!(
                        "It has no PDF inside, which is what Glint shows of it. Illustrator saves one with “Create PDF Compatible File” turned on."
                    ))),
                    OpenError::NotPdf => {
                        State::Failed(Trouble::new(t!("It isn't a PDF inside, whatever its name says.")))
                    }
                    OpenError::Damaged => State::Failed(Trouble::new(t!("This PDF is damaged."))),
                    OpenError::TooManyPages => State::Failed(Trouble::too_big()),
                    OpenError::Unreadable(error) => State::Failed(Trouble::from(&error)),
                };
            }
            Reply::Sizes { from, sizes } => {
                let anchor = self.anchor();
                if let Some(layout) = self.layout.as_mut()
                    && layout.set_sizes(from, &sizes)
                {
                    self.relayout(anchor);
                }
            }
            Reply::Page { want, image } => match image {
                Ok(image) => {
                    let bytes = image.as_bytes(0).map_or(0, <[u8]>::len);
                    let drawn = Drawn {
                        image,
                        want: (want.width, want.height),
                        bytes,
                    };
                    if let Some(old) = self.drawn.insert(want.page, drawn) {
                        self.retired.push(old.image);
                    }
                    self.failed.remove(&want.page);
                }
                Err(_) => {
                    self.failed.insert(want.page, (want.width, want.height));
                }
            },
        }
        cx.notify();
    }

    /// The place at the top of the box, as a page and a fraction. Until the pages are laid out that is where the PDF is
    /// opened.
    fn anchor(&self) -> Option<Anchor> {
        let layout = self.layout.as_ref()?;
        let top = || layout.anchor(self.scroll.get().y);
        Some(self.opens_at.map_or_else(top, |place| place.top))
    }

    /// The pages in view, or a part of them.
    fn pages_in_view(&self) -> Range<usize> {
        let (_, height) = self.scroll.viewport();
        let top = self.scroll.get().y;
        self.layout
            .as_ref()
            .map_or(0..0, |layout| layout.visible(top, top + height))
    }

    /// Where the first line in view begins. While the text of its page isn't known, where that page does.
    fn first_in_view(&self) -> Spot {
        let Some(layout) = &self.layout else {
            return Spot::default();
        };
        let top = self.scroll.get().y;
        // A page that is gone to has a margin over it, in which the one before may end.
        let page = layout.page_at(top + PAD);
        let Some(text) = self.known_text(page) else {
            return Spot { page, at: 0 };
        };
        let (width, height) = layout.extent(page);
        let above = top - layout.top(page);
        let is_below = |area: &Area| area.on_page(width, height)[3] > above;
        let mut lines = text.lines().zip(text.areas_of(text.lines()));
        lines
            .find(|(_, areas)| areas.iter().any(is_below))
            .map_or(Spot { page: page + 1, at: 0 }, |(line, _)| Spot {
                page,
                at: line.start,
            })
    }

    /// Scrolls until `area` of page `page` is in view, if it isn't: then a third of the box is before it.
    fn reveal(&self, page: usize, area: Area) {
        let Some(layout) = &self.layout else { return };
        let (vw, vh) = self.scroll.viewport();
        let scroll = self.scroll.get();
        let (width, height) = layout.extent(page);
        let (from_left, from_top) = ((layout.width(vw) - width) / 2., layout.top(page));
        let [left, top, right, bottom] = area.on_page(width, height);
        let shown = |at: f32, from: f32, to: f32, room: f32| {
            if from >= at && to <= at + room {
                at
            } else {
                from - room / 3.
            }
        };
        self.scroll.set(
            shown(scroll.x, from_left + left, from_left + right, vw),
            shown(scroll.y, from_top + top, from_top + bottom, vh),
        );
    }

    /// Puts the scroll back at `anchor` after the places moved, and sets the column's size.
    fn relayout(&mut self, anchor: Option<Anchor>) {
        let Some(layout) = self.layout.as_ref() else { return };
        let (vw, _) = self.scroll.viewport();
        let content = (layout.width(vw), layout.height());
        self.scroll.edit(|s| s.content = content);
        if let Some(anchor) = anchor {
            let y = layout.place(anchor);
            let x = self.scroll.get().x;
            self.scroll.set(x, y);
        }
    }

    /// Brings the places up to date with the zoom and the box, and works out which pages to draw, ask for and let
    /// go of. Called as the view is drawn; sends to the worker but never notifies.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (vw, vh) = self.scroll.viewport();
        if vw <= 0. || vh <= 0. {
            return;
        }
        let anchor = self.anchor();
        let Some(moved) = self.follow_zoom() else { return };
        self.fit_column(vw, moved || self.opens_at.is_some(), anchor);
        self.opens_at = None;
        self.show_wanted();
        self.show_match();
        self.keep_place();
        let Some(layout) = self.layout.as_ref() else { return };
        let top = self.scroll.get().y;
        let near = layout.visible(top - NEAR * vh, top + vh + NEAR * vh);
        let keep = layout.visible(top - KEEP * vh, top + vh + KEEP * vh);
        let on_screen = layout.visible(top, top + vh);
        let middle = top + vh / 2.;
        self.let_go_of_far(&keep);
        self.keep_to_budget(&on_screen, middle);
        self.ask_for_near(near, middle, window.scale_factor());
        self.read_text(on_screen, window, cx);
        self.over_text = self.is_over_text(window.mouse_position());
        release_images(window, self.retired.drain(..));
    }

    /// Notes where in the PDF one is, when that changed.
    fn keep_place(&mut self) {
        let Some(top) = self.anchor() else { return };
        let place = Place {
            top,
            x: self.scroll.get().x,
            zoom: self.zoom,
        };
        if self.place.replace(place).is_some_and(|before| before != place) {
            self.places.keep(&self.entry.path, place);
        }
    }

    /// Has the text of `pages`, the ones in view, read once something needs it: the pointer over them, words that are
    /// looked for, a selection, or a screen reader.
    fn read_text(&mut self, pages: Range<usize>, window: &Window, cx: &mut Context<Self>) {
        self.reads |= self.search.is_some() || self.selection.is_some() || window.is_a11y_active();
        let Some(texts) = self.texts.clone().filter(|_| self.reads && self.read != pages) else {
            return;
        };
        self.read = pages.clone();
        texts.look_at(pages.clone());
        self.reading.hold(cx.spawn(async move |this, cx| {
            for page in pages {
                if texts.known(page).is_some() {
                    continue;
                }
                texts.written(page).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        }));
    }

    /// Lays the pages out again if the zoom changed, and says whether it did (None before there is a layout).
    fn follow_zoom(&mut self) -> Option<bool> {
        let zoom = self.zoom();
        let layout = self.layout.as_mut()?;
        let moved = (layout.zoom() - zoom).abs() > f32::EPSILON;
        if moved {
            layout.rebuild(zoom);
        }
        Some(moved)
    }

    /// Sizes the column to the pages and the box, keeping the place at the top of the box after a zoom.
    fn fit_column(&mut self, vw: f32, moved: bool, anchor: Option<Anchor>) {
        let content = self.layout.as_ref().map(|l| (l.width(vw), l.height()));
        if let Some(content) = content
            && (moved || self.scroll.get().content != content)
        {
            self.scroll.edit(|s| s.content = content);
            if moved {
                self.relayout(anchor);
            } else {
                // Only the box changed: keep the scroll inside the column.
                let s = self.scroll.get();
                self.scroll.set(s.x, s.y);
            }
        }
    }

    /// Lets go of the drawn pages outside `keep`, and forgets the ones that failed there.
    fn let_go_of_far(&mut self, keep: &Range<usize>) {
        let far: Vec<usize> = self.drawn.keys().copied().filter(|p| !keep.contains(p)).collect();
        for page in far {
            if let Some(drawn) = self.drawn.remove(&page) {
                self.retired.push(drawn.image);
            }
        }
        self.failed.retain(|p, _| keep.contains(p));
    }

    /// Lets go of drawn pages over the budget, the farthest from `middle` first, never one on screen.
    fn keep_to_budget(&mut self, on_screen: &Range<usize>, middle: f32) {
        let Some(layout) = self.layout.as_ref() else { return };
        let mut bytes: usize = self.drawn.values().map(|d| d.bytes).sum();
        if bytes <= CACHE_BUDGET {
            return;
        }
        let mut by_distance: Vec<(usize, f32)> = self
            .drawn
            .keys()
            // `*p`: a `&usize` keeps `contains` unambiguous once another crate adds `PartialOrd<_> for usize`.
            .filter(|p| !on_screen.contains(*p))
            .map(|&p| {
                let (_, h) = layout.extent(p);
                (p, (layout.top(p) + h / 2. - middle).abs())
            })
            .collect();
        by_distance.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (page, _) in by_distance {
            if bytes <= CACHE_BUDGET {
                break;
            }
            if let Some(drawn) = self.drawn.remove(&page) {
                bytes = bytes.saturating_sub(drawn.bytes);
                self.retired.push(drawn.image);
            }
        }
    }

    /// Asks the worker for the pages in `near` not drawn at the size they will be shown, nearest `middle` first.
    fn ask_for_near(&mut self, near: Range<usize>, middle: f32, scale: f32) {
        let Some(layout) = self.layout.as_ref() else { return };
        let mut wanted: Vec<(Want, f32)> = Vec::new();
        for page in near {
            let (w, h) = layout.extent(page);
            let (dw, dh) = device_size(w, h, scale);
            let current = |(cw, ch): (u32, u32)| cw.abs_diff(dw) <= 1 && ch.abs_diff(dh) <= 1;
            if self.drawn.get(&page).is_some_and(|d| current(d.want))
                || self.failed.get(&page).is_some_and(|&f| current(f))
            {
                continue;
            }
            wanted.push((
                Want {
                    page,
                    width: dw,
                    height: dh,
                },
                (layout.top(page) + h / 2. - middle).abs(),
            ));
        }
        wanted.sort_by(|a, b| a.1.total_cmp(&b.1));
        let wanted: Vec<Want> = wanted.into_iter().map(|(want, _)| want).collect();
        if wanted != self.asked {
            if let Some(session) = &self.session {
                session.want(wanted.clone());
            }
            self.asked = wanted;
        }
    }

    /// Draws page `page` again, which couldn't be drawn.
    fn draw_again(&mut self, page: usize, cx: &mut Context<Self>) {
        self.failed.remove(&page);
        self.asked.clear();
        cx.notify();
    }

    /// Scrolls so that page `page` (0 is the first) is at the top.
    fn put_at_top(&self, page: usize) {
        if let Some(layout) = &self.layout {
            self.scroll.set(self.scroll.get().x, layout.top(page) - PAD);
        }
    }

    /// Scrolls so that page `n` (1 is the first) is at the top; false when there is no such page.
    pub fn go_to_page(&mut self, n: usize, cx: &mut Context<Self>) -> bool {
        let there = self.page_count().is_some_and(|count| (1..=count).contains(&n));
        if there {
            self.put_at_top(n - 1);
            cx.notify();
        }
        there
    }

    /// The page box: a number, 1 to the last page.
    fn go_from_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.go_to.read(cx).value().to_string();
        let count = self.page_count().unwrap_or(0);
        match typed_number(&text) {
            Some(n) if n >= 1 && n <= count => {
                self.go_to_page(n, cx);
                self.go_to.update(cx, |input, cx| input.set_value("", window, cx));
                window.focus(&self.focus, cx);
            }
            _ => window.push_notification(Notification::error(t!("Type a page number, 1 to {n}", n = count)), cx),
        }
    }

    fn set_zoom(&mut self, zoom: Zoom, cx: &mut Context<Self>) {
        if let Zoom::Factor(f) = zoom {
            self.zoom = Zoom::Factor(f.clamp(MIN_ZOOM, MAX_ZOOM));
        } else {
            self.zoom = zoom;
        }
        cx.notify();
    }

    /// The next zoom step up.
    pub fn zoom_in(&mut self, cx: &mut Context<Self>) {
        self.set_zoom(Zoom::Factor(zoom_in(self.zoom())), cx);
    }

    /// The next zoom step down.
    pub fn zoom_out(&mut self, cx: &mut Context<Self>) {
        self.set_zoom(Zoom::Factor(zoom_out(self.zoom())), cx);
    }

    /// Fit to the width of the box, and follow it.
    pub fn fit_width(&mut self, cx: &mut Context<Self>) {
        self.set_zoom(Zoom::Fit, cx);
    }

    /// Makes the pages `factor` times as large. A wheel turned sideways makes them no larger, and leaves them fitted.
    fn zoom_by(&mut self, factor: f32, cx: &mut Context<Self>) {
        if (factor - 1.).abs() > f32::EPSILON {
            self.set_zoom(Zoom::Factor(self.zoom() * factor), cx);
        }
    }

    /// Two fingers on a touchpad going apart or together.
    fn pinch(&mut self, event: &PinchEvent, cx: &mut Context<Self>) {
        self.zoom_by(pinch_zoom(event), cx);
    }

    fn wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(px(LINE));
        let (dx, dy) = (f32::from(delta.x), f32::from(delta.y));
        if event.modifiers.control || event.modifiers.platform {
            self.zoom_by(wheel_zoom(&event.delta), cx);
        } else if event.modifiers.shift {
            // Shift turns the wheel sideways.
            if self.scroll.by(-(dx + dy), 0.) {
                cx.notify();
            }
        } else if self.scroll.by(-dx, -dy) {
            cx.notify();
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The pages' own keys: not for what is typed in the page box under them.
        if !self.focus.is_focused(window) {
            return;
        }
        let keystroke = &event.keystroke;
        if let Some(command) = ZoomCommand::of(keystroke) {
            self.zoom_with(command, cx);
            cx.stop_propagation();
            return;
        }
        let ctrl = keystroke.modifiers.control || keystroke.modifiers.platform;
        let (_, vh) = self.scroll.viewport();
        let moved = match keystroke.key.as_str() {
            "a" if ctrl => {
                self.select_everything(cx);
                false
            }
            "c" if ctrl && self.selected().is_some() => {
                self.copy_selection(window, cx);
                false
            }
            // With nothing to give up the key goes on to what the pages are in.
            "escape" if self.give_up(cx) => false,
            "pagedown" => self.page(Page::Down, cx),
            "pageup" => self.page(Page::Up, cx),
            "down" => self.scroll.by(0., LINE),
            "up" => self.scroll.by(0., -LINE),
            "right" => self.scroll.by(LINE, 0.),
            "left" => self.scroll.by(-LINE, 0.),
            "home" => self.scroll.set(self.scroll.get().x, 0.),
            "end" => {
                let (_, my) = self.scroll.max();
                self.scroll.set(self.scroll.get().x, my.max(vh))
            }
            _ => return,
        };
        if moved {
            cx.notify();
        }
        cx.stop_propagation();
    }

    /// Has the password typed, again in the box there is if one was tried.
    fn ask_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(password) = &mut self.password {
            password.busy = false;
            return;
        }
        let input = password_box(t!("Password"), window, cx);
        let heard = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.submit_password(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        self.password = Some(PasswordBox {
            input,
            busy: false,
            _heard: heard,
        });
    }

    fn submit_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(password) = self.password.as_mut().filter(|password| !password.busy) else {
            return;
        };
        let typed = password.input.read(cx).value();
        if typed.is_empty() {
            return;
        }
        match Secret::new(&typed) {
            Ok(secret) => {
                password.busy = true;
                self.open(Some(secret), window, cx);
            }
            Err(error) => self.fail(Trouble::new(error.to_string()), cx),
        }
    }
}

impl Focusable for PdfView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

#[cfg(test)]
mod tests;
