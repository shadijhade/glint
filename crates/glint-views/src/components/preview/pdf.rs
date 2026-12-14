//! PDF pages drawn natively with Windows.Data.Pdf.
//!
//! - A page is drawn at its size on screen times the window's scale (sharp at 125% and 150%), kept
//!   under [`MAX_PAGE_PIXELS`]. A page stays drawn at its old resolution, stretched, until the one for the new
//!   zoom arrives.
//! - The scroll is the view's own (the `Scroll` handle, also the scroll bar's), because the pages' places are
//!   known exactly and a zoom has to keep the page at the top of the box where it was.

mod draw;
mod layout;
mod worker;

use super::previewer::Previewer as _;
use super::sources::{ArchiveError, Ask, sources};
use super::states::Waiting;
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::{clipboard, t};
use glint_model::entries::{FileEntry, is_archived};
use gpui_kit::{Bounds, FocusHandle, Focusable, KeyDownEvent, RenderImage, ScrollEvent, Task, point, size};
pub use layout::{Anchor, Layout, device_size, zoom_in, zoom_out};
use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
pub use worker::{CoreText, Document, OpenError, PageSize, PdfEngine, PdfText, Want, WindowsPdf};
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
/// A page is always white: the PDF is drawn for paper, so these are not the theme's.
const PAGE_WHITE: u32 = 0xff_ff_ff;
const PAGE_INK: u32 = 0x71_71_7a;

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
    /// Can't be shown (the sentence).
    Failed(SharedString),
    /// Open: the pages are drawn.
    Ready,
}

/// A page drawn, and the size it was drawn at.
struct Drawn {
    image: Arc<RenderImage>,
    want: (u32, u32),
    bytes: usize,
}

/// The pages' text, once read.
enum Texts {
    Unread,
    Reading,
    Ready(Arc<Vec<String>>),
    Failed(glint_core::doctext::WorkerError),
}

/// What was asked of the pages' text while it is read, all of it done once it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Then {
    /// Copy the text of this page (1 is the first), the one in view when Copy was pressed.
    copy: Option<usize>,
    /// Look for the find box's words.
    find: bool,
}

/// How the person asked for the zoom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Zoom {
    /// Fit to width: follows the box.
    Fit,
    /// A step (or the fit, once changed): 1 is 96 dots to the inch.
    Factor(f32),
}

/// A PDF's pages, drawn by Windows and shown in a scrolling column with zoom, a page box, Copy text and Find.
pub struct PdfView {
    entry: FileEntry,
    engine: Arc<dyn PdfEngine>,
    text: Arc<dyn PdfText>,
    extract: Option<Ask<Result<PathBuf, ArchiveError>>>,
    state: State,
    waiting: Entity<Waiting>,
    session: Option<Session>,
    /// The path the worker opens (the archive's copy, when it is in one).
    path: PathBuf,
    layout: Option<Layout>,
    zoom: Zoom,
    scroll: Scroll,
    drawn: HashMap<usize, Drawn>,
    /// Pages that failed to draw at a size, so they aren't asked for again at it.
    failed: HashMap<usize, (u32, u32)>,
    /// The last list sent to the worker.
    asked: Vec<Want>,
    /// Pictures let go of, until a frame can drop them from the GPU's atlas.
    retired: Vec<Arc<RenderImage>>,
    focus: FocusHandle,
    go_to: Entity<InputState>,
    password: Entity<InputState>,
    password_busy: bool,
    drag: Option<(Point<Pixels>, (f32, f32))>,
    texts: Texts,
    then: Then,
    finding: bool,
    find: Entity<InputState>,
    matches: Vec<usize>,
    task: Keep<Task<()>>,
    pump: Keep<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl PdfView {
    /// The pages of the PDF `entry`, drawn by Windows. Opening starts at once, off the UI thread.
    pub fn new(entry: FileEntry, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let extract = is_archived(&entry).then(|| sources(cx).extract);
        Self::with_engine(entry, Arc::new(WindowsPdf), Arc::new(CoreText), extract, window, cx)
    }

    /// [`PdfView::new`] over `engine` and `text` (tests pass fakes); `extract` copies a file out of an archive.
    pub fn with_engine(
        entry: FileEntry,
        engine: Arc<dyn PdfEngine>,
        text: Arc<dyn PdfText>,
        extract: Option<Ask<Result<PathBuf, ArchiveError>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let extracting = extract.as_ref().map(|_| t!("Extracting from the archive…"));
        let waiting = cx.new(|cx| Waiting::new(&entry, extracting, cx));
        let go_to = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Page")));
        let find = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Find in this PDF")));
        let password = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder(t!("Password")));
        let subscriptions = vec![
            cx.subscribe_in(&go_to, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.go_from_box(window, cx);
                }
            }),
            cx.subscribe_in(&find, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.find_step(true, window, cx),
                InputEvent::Change => this.search(cx),
                _ => {}
            }),
            cx.subscribe_in(
                &password,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.submit_password(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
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
            text,
            extract,
            state: State::Opening,
            waiting,
            session: None,
            layout: None,
            zoom: Zoom::Fit,
            scroll: Scroll::default(),
            drawn: HashMap::new(),
            failed: HashMap::new(),
            asked: Vec::new(),
            retired: Vec::new(),
            focus: cx.focus_handle(),
            go_to,
            password,
            password_busy: false,
            drag: None,
            texts: Texts::Unread,
            then: Then::default(),
            finding: false,
            find,
            matches: Vec::new(),
            task: Keep::default(),
            pump: Keep::default(),
            _subscriptions: subscriptions,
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

    /// The pages (1 is the first) that Find found words on.
    #[cfg(test)]
    #[must_use]
    pub fn found_on(&self) -> Vec<usize> {
        self.matches.iter().map(|p| p + 1).collect()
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
            self.state = State::Failed(t!("Too big to preview here: open it to read it."));
            return;
        }
        self.state = State::Opening;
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
                        Err(error) => this.fail(error.to_string().into(), cx),
                    })
                    .ok();
                }));
            }
            None => self.open(None, window, cx),
        }
    }

    /// Opens the PDF on a worker thread with `password`, and listens for what it says.
    fn open(&mut self, password: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let (session, replies) = Session::start(self.engine.clone(), self.path.clone(), password);
        self.session = Some(session);
        self.asked.clear();
        self.pump.hold(cx.spawn_in(window, async move |this, cx| {
            while let Ok(reply) = replies.recv().await {
                if this
                    .update_in(cx, |this, window, cx| this.heard(reply, window, cx))
                    .is_err()
                {
                    return;
                }
            }
            // The worker ended without opening it (it could not start, or died).
            this.update_in(cx, |this, _, cx| {
                if this.state == State::Opening {
                    this.fail(t!("This PDF is damaged, so it can't be shown."), cx);
                }
            })
            .ok();
        }));
        cx.notify();
    }

    fn fail(&mut self, note: SharedString, cx: &mut Context<Self>) {
        self.state = State::Failed(note);
        self.session = None;
        self.password_busy = false;
        cx.notify();
    }

    fn heard(&mut self, reply: Reply, window: &mut Window, cx: &mut Context<Self>) {
        match reply {
            Reply::Opened { pages, first } => {
                self.password_busy = false;
                self.password.update(cx, |input, cx| input.set_value("", window, cx));
                if pages == 0 {
                    self.fail(t!("This PDF has no pages."), cx);
                    return;
                }
                self.layout = Some(Layout::new(pages, first));
                self.scroll.edit(|s| {
                    s.x = 0.;
                    s.y = 0.;
                });
                // Not focused: the file list keeps the keyboard while the selection moves; a click on the pages takes
                // it.
                self.state = State::Ready;
            }
            Reply::Failed(error) => {
                self.session = None;
                self.password_busy = false;
                match error {
                    OpenError::Password { wrong } => self.state = State::Password { wrong },
                    OpenError::NotPdf => self.fail(t!("This file isn't a PDF inside, so it isn't shown."), cx),
                    OpenError::Damaged => self.fail(t!("This PDF is damaged, so it can't be shown."), cx),
                    OpenError::TooManyPages => self.fail(t!("Too big to preview here: open it to read it."), cx),
                    OpenError::Unreadable(error) => {
                        self.fail(t!("Couldn't read the PDF: {reason}", reason = error.to_string()), cx);
                    }
                }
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

    /// The place at the top of the box, as a page and a fraction.
    fn anchor(&self) -> Option<Anchor> {
        let layout = self.layout.as_ref()?;
        Some(layout.anchor(self.scroll.get().y))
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
    fn sync(&mut self, window: &mut Window) {
        let (vw, vh) = self.scroll.viewport();
        if vw <= 0. || vh <= 0. {
            return;
        }
        let anchor = self.anchor();
        let Some(moved) = self.follow_zoom() else { return };
        self.fit_column(vw, moved, anchor);
        let Some(layout) = self.layout.as_ref() else { return };
        let top = self.scroll.get().y;
        let near = layout.visible(top - NEAR * vh, top + vh + NEAR * vh);
        let keep = layout.visible(top - KEEP * vh, top + vh + KEEP * vh);
        let on_screen = layout.visible(top, top + vh);
        let middle = top + vh / 2.;
        self.let_go_of_far(&keep);
        self.keep_to_budget(&on_screen, middle);
        self.ask_for_near(near, middle, window.scale_factor());
        release_images(window, self.retired.drain(..));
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

    /// Scrolls so that page `n` (1 is the first) is at the top; false when there is no such page.
    pub fn go_to_page(&mut self, n: usize, cx: &mut Context<Self>) -> bool {
        let Some(layout) = self.layout.as_ref().filter(|l| n >= 1 && n <= l.len()) else {
            return false;
        };
        let y = layout.top(n - 1) - PAD;
        let x = self.scroll.get().x;
        self.scroll.set(x, y);
        cx.notify();
        true
    }

    /// The page box: a number, 1 to the last page.
    fn go_from_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.go_to.read(cx).value().to_string();
        let count = self.page_count().unwrap_or(0);
        match text.trim().parse::<usize>() {
            Ok(n) if n >= 1 && n <= count => {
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

    fn wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(px(LINE));
        let (dx, dy) = (f32::from(delta.x), f32::from(delta.y));
        if event.modifiers.control || event.modifiers.platform {
            if dy > 0. {
                self.zoom_in(cx);
            } else if dy < 0. {
                self.zoom_out(cx);
            }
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
        // The pages' own keys: not for what is typed in the page box or the Find box under them.
        if !self.focus.is_focused(window) {
            return;
        }
        let keystroke = &event.keystroke;
        let key = keystroke.key.as_str();
        let typed = keystroke.key_char.as_deref().unwrap_or("");
        let (_, vh) = self.scroll.viewport();
        let moved = match (key, typed) {
            ("=" | "+" | "plus", _) | (_, "+") => {
                self.zoom_in(cx);
                true
            }
            ("-" | "minus", _) | (_, "-") => {
                self.zoom_out(cx);
                true
            }
            ("0", _) => {
                self.fit_width(cx);
                true
            }
            ("pagedown", _) => self.page(Page::Down, cx),
            ("pageup", _) => self.page(Page::Up, cx),
            ("down", _) => self.scroll.by(0., LINE),
            ("up", _) => self.scroll.by(0., -LINE),
            ("right", _) => self.scroll.by(LINE, 0.),
            ("left", _) => self.scroll.by(-LINE, 0.),
            ("home", _) => self.scroll.set(self.scroll.get().x, 0.),
            ("end", _) => {
                let (_, my) = self.scroll.max();
                self.scroll.set(self.scroll.get().x, my.max(vh))
            }
            ("f", _) if keystroke.modifiers.control || keystroke.modifiers.platform => {
                self.toggle_find(window, cx);
                true
            }
            _ => return,
        };
        if moved {
            cx.notify();
        }
        cx.stop_propagation();
    }

    fn pointer_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let s = self.scroll.get();
        self.drag = Some((event.position, (s.x, s.y)));
    }

    fn pointer_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some((from, (x, y))) = self.drag else { return };
        if !event.dragging() {
            self.drag = None;
            return;
        }
        let (dx, dy) = (
            f32::from(event.position.x - from.x),
            f32::from(event.position.y - from.y),
        );
        if self.scroll.set(x - dx, y - dy) {
            cx.notify();
        }
    }

    fn submit_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.password.read(cx).value().to_string();
        if typed.is_empty() || self.password_busy || !matches!(self.state, State::Password { .. }) {
            return;
        }
        self.password_busy = true;
        self.open(Some(typed), window, cx);
    }

    /// Reads the pages' text in the background, unless it is read or being read, and then does what `then` asks.
    fn read_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.texts {
            Texts::Ready(_) => return self.text_ready(window, cx),
            Texts::Reading => return,
            Texts::Unread | Texts::Failed(_) => {}
        }
        self.texts = Texts::Reading;
        cx.notify();
        let text = self.text.clone();
        let path = self.path.clone();
        cx.spawn_in(window, async move |this, cx| {
            let read = cx.background_spawn(async move { text.pages(&path) }).await;
            this.update_in(cx, |this, window, cx| {
                this.texts = match read {
                    Ok(pages) => Texts::Ready(Arc::new(pages)),
                    Err(error) => Texts::Failed(error),
                };
                this.text_ready(window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn text_ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let then = std::mem::take(&mut self.then);
        let pages = match &self.texts {
            Texts::Ready(pages) => pages.clone(),
            Texts::Failed(error) => {
                if then != Then::default() {
                    let note = Notification::error(error.to_string()).title(t!("Couldn't read the text"));
                    window.push_notification(note, cx);
                }
                return;
            }
            Texts::Unread | Texts::Reading => return,
        };
        if let Some(page) = then.copy {
            Self::copy_page(&pages, page, window, cx);
        }
        if then.find {
            self.search(cx);
        }
    }

    /// Puts the text of `page` (1 is the first) on the clipboard, and says how that went.
    fn copy_page(pages: &[String], page: usize, window: &mut Window, cx: &mut App) {
        let text = page
            .checked_sub(1)
            .and_then(|index| pages.get(index))
            .map(|text| text.trim().to_string())
            .unwrap_or_default();
        let notice = if text.is_empty() {
            Notification::info(t!("No text on this page: it may be a scan, which is only a picture"))
        } else {
            match clipboard::copy_text(cx, text) {
                Ok(()) => Notification::success(t!("Copied the text of page {n}", n = page)),
                Err(clipboard::NotCopied) => clipboard::not_copied(t!("Couldn't copy the text of page {n}", n = page)),
            }
        };
        window.push_notification(notice, cx);
    }

    /// Copy text: the text of the page in the middle of the box when it is pressed.
    pub fn copy_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.current_page() {
            self.then.copy = Some(page);
            self.read_text(window, cx);
        }
    }

    fn toggle_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.finding {
            self.close_find(window, cx);
            return;
        }
        self.finding = true;
        self.then.find = true;
        self.read_text(window, cx);
        self.find.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    /// Takes the find row away. The pages have the keyboard if it had.
    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finding = false;
        if self.find.focus_handle(cx).is_focused(window) {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// Finds the words in the pages' text: which pages have them (case ignored).
    fn search(&mut self, cx: &mut Context<Self>) {
        let query = self.find.read(cx).value().trim().to_lowercase();
        self.matches = match &self.texts {
            Texts::Ready(pages) if !query.is_empty() => pages
                .iter()
                .enumerate()
                .filter(|(_, text)| text.to_lowercase().contains(&query))
                .map(|(i, _)| i)
                .collect(),
            _ => Vec::new(),
        };
        cx.notify();
    }

    /// Goes to the next (or previous) page that has the words, after the page in view, round to the first.
    fn find_step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.texts, Texts::Unread | Texts::Failed(_)) {
            self.then.find = true;
            return self.read_text(window, cx);
        }
        self.search(cx);
        let here = self.current_page().unwrap_or(1) - 1;
        let target = if forward {
            self.matches
                .iter()
                .copied()
                .find(|&p| p > here)
                .or_else(|| self.matches.first().copied())
        } else {
            self.matches
                .iter()
                .rev()
                .copied()
                .find(|&p| p < here)
                .or_else(|| self.matches.last().copied())
        };
        if let Some(page) = target {
            self.go_to_page(page + 1, cx);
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
