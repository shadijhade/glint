#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]

mod copying;
mod files;
mod finding;
mod passage;
mod selecting;

use super::texts::PageReader;
use super::worker::{Bitmap, PageError, readable_size};
use super::*;
use crate::components::preview::tests::{Env, setup as preview_setup};
use crate::explorer::fake::file;
use crate::testing::written::on_letter;
use crate::testing::{self, Scratch, has};
use glint_core::doctext::WorkerError;
use glint_core::ocr;
use glint_model::page_text::PageText;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
use gpui_kit::{InputEvent as _, PlatformInput, ScrollDelta, TestAppContext, VisualTestContext};
use std::fmt::Write as _;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Holds the fakes' threads back while a test has it locked.
type Gate = Arc<Mutex<()>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A fake renderer: pages of the sizes given, a password if one is set, and a log of what was drawn.
#[derive(Clone)]
struct Fake {
    pages: Vec<PageSize>,
    /// How many pages it says it has, when not as many as there are.
    says: Option<usize>,
    password: Option<&'static str>,
    refuse: Option<fn() -> OpenError>,
    broken: Arc<Mutex<Vec<usize>>>,
    /// How long opening takes, to see that the view doesn't wait for it.
    slow: Duration,
    /// Closed, no page is drawn for the screen.
    screen: Gate,
    /// Closed, no page is drawn for the words in its picture.
    scans: Gate,
    drawn: Arc<Mutex<Vec<(usize, u32, u32)>>>,
    opened: Arc<Mutex<Vec<Option<String>>>>,
    /// Whether a document has its file open.
    has_file: Arc<Mutex<bool>>,
}

struct FakeDocument {
    fake: Fake,
}

impl Fake {
    fn letter(pages: usize) -> Self {
        Fake {
            pages: vec![LETTER; pages],
            says: None,
            password: None,
            refuse: None,
            broken: Arc::default(),
            slow: Duration::ZERO,
            screen: Arc::default(),
            scans: Arc::default(),
            drawn: Arc::default(),
            opened: Arc::default(),
            has_file: Arc::default(),
        }
    }

    fn drawn(&self) -> Vec<(usize, u32, u32)> {
        lock(&self.drawn).clone()
    }

    /// The pages drawn large for the words in their pictures, in the order they were.
    fn scanned(&self) -> Vec<usize> {
        let (width, height) = readable_size(LETTER);
        let drawn = self.drawn().into_iter();
        drawn
            .filter(|&(_, w, h)| (w, h) == (width, height))
            .map(|(page, ..)| page)
            .collect()
    }

    fn tried(&self) -> Vec<Option<String>> {
        lock(&self.opened).clone()
    }

    fn has_file(&self) -> bool {
        *lock(&self.has_file)
    }
}

impl PdfEngine for Fake {
    fn open(&self, _: &Path, password: Option<Secret>) -> Result<Box<dyn Document>, OpenError> {
        let password = password.map(|password| password.reveal().unwrap().to_string());
        lock(&self.opened).push(password.clone());
        std::thread::sleep(self.slow);
        if let Some(refuse) = self.refuse {
            return Err(refuse());
        }
        match (self.password, password) {
            (Some(want), Some(given)) if want == given => {}
            (Some(_), given) => return Err(OpenError::Password { wrong: given.is_some() }),
            (None, _) => {}
        }
        *lock(&self.has_file) = true;
        Ok(Box::new(FakeDocument { fake: self.clone() }))
    }
}

impl Document for FakeDocument {
    fn page_count(&self) -> usize {
        self.fake.says.unwrap_or(self.fake.pages.len())
    }

    fn page_size(&mut self, page: usize) -> Option<PageSize> {
        self.fake.pages.get(page).copied()
    }

    fn render(&mut self, page: usize, width: u32, height: u32) -> Result<Bitmap, PageError> {
        *lock(&self.fake.has_file) = true;
        let to_read = self
            .fake
            .pages
            .get(page)
            .is_some_and(|&size| readable_size(size) == (width, height));
        drop(lock(if to_read { &self.fake.scans } else { &self.fake.screen }));
        lock(&self.fake.drawn).push((page, width, height));
        if lock(&self.fake.broken).contains(&page) {
            return Err(PageError::Size);
        }
        let mut bgra = vec![255; (width * height * 4) as usize];
        // The page's number, for the fake that recognizes the words on it.
        bgra[0] = u8::try_from(page).unwrap_or(u8::MAX);
        Ok(Bitmap { width, height, bgra })
    }

    fn let_go(&mut self) {
        *lock(&self.fake.has_file) = false;
    }
}

impl Drop for FakeDocument {
    fn drop(&mut self) {
        self.let_go();
    }
}

/// What the fake reader finds on the pages.
#[derive(Clone, Default)]
struct FakeText {
    /// The text that the file has for each page: none for one that is a picture.
    pages: Vec<&'static str>,
    /// The words in the pictures of pages.
    pictures: Vec<(usize, &'static str)>,
    /// Why the file's text can't be read.
    unread: Option<&'static str>,
    /// Windows has no language installed to recognize words in.
    no_language: bool,
    /// Closed, no page is read.
    held: Gate,
    /// The pages read, in the order they were.
    read: Arc<Mutex<Vec<usize>>>,
    /// The passwords the file was to be opened with.
    passwords: Arc<Mutex<Vec<Option<String>>>>,
}

impl PdfText for FakeText {
    fn pages(&self, _: PathBuf, password: Option<Secret>) -> Box<dyn PageReader> {
        lock(&self.passwords).push(password.map(|password| password.reveal().unwrap().to_string()));
        Box::new(self.clone())
    }

    fn recognize(&self, page: &Bitmap) -> Result<PageText, ocr::Error> {
        if self.no_language {
            return Err(ocr::Error::NoLanguage);
        }
        let number = usize::from(page.bgra[0]);
        let words = self.pictures.iter().find(|(page, _)| *page == number);
        Ok(on_letter(words.map_or("", |(_, words)| words)))
    }
}

impl PageReader for FakeText {
    fn read(&mut self, page: usize, goes_on: &dyn Fn() -> bool) -> Result<PageText, WorkerError> {
        drop(lock(&self.held));
        if !goes_on() {
            return Err(WorkerError::Ended);
        }
        lock(&self.read).push(page);
        match self.unread {
            Some(why) => Err(WorkerError::Unread(why.into())),
            None => Ok(on_letter(self.pages.get(page).unwrap_or(&""))),
        }
    }
}

/// A file that has the text of `pages`.
fn texts(pages: &[&'static str]) -> FakeText {
    FakeText {
        pages: pages.to_vec(),
        ..FakeText::default()
    }
}

fn open_named(
    cx: &mut TestAppContext,
    name: &str,
    size: u64,
    fake: Fake,
    text: FakeText,
) -> (Entity<PdfView>, VisualTestContext) {
    cx.update(testing::init);
    let entry = file("C:\\docs", name, size, 1);
    let (visual, view) = testing::open_window(cx, move |window, cx| {
        cx.new(|cx| PdfView::with_engine(entry, Arc::new(fake), Arc::new(text), None, window, cx))
    });
    (view, visual)
}

fn open(cx: &mut TestAppContext, fake: Fake) -> (Entity<PdfView>, VisualTestContext) {
    open_named(cx, "report.pdf", 1000, fake, texts(&[]))
}

/// Frames and parked work until `done`.
fn until(visual: &mut VisualTestContext, what: &str, done: impl FnMut(&mut VisualTestContext) -> bool) {
    let frame = |visual: &mut VisualTestContext| {
        visual.run_until_parked();
        visual.update(TestWindowExt::render_frame);
        visual.run_until_parked();
    };
    testing::until(visual, what, frame, done);
}

fn frames(visual: &mut VisualTestContext) {
    for _ in 0..4 {
        visual.update(TestWindowExt::render_frame);
        visual.run_until_parked();
    }
}

/// Open, with the first page drawn.
fn ready(view: &Entity<PdfView>, visual: &mut VisualTestContext) {
    until(visual, "the first page is drawn", |cx| {
        view.read_with(cx, |v, _| v.drawn_pages().contains(&1))
    });
    frames(visual);
}

fn role_of(visual: &mut VisualTestContext, label: &str) -> Option<Role> {
    visual.update(|window, _| window.find_by_label(label).role())
}

fn x_of(visual: &mut VisualTestContext, label: &str) -> f32 {
    visual.update(|window, _| f32::from(window.find_by_label(label).bounds().origin.x))
}

fn click(visual: &mut VisualTestContext, id: &'static str) {
    visual.update(|window, cx| window.click(id, cx));
    frames(visual);
}

fn focus(view: &Entity<PdfView>, visual: &mut VisualTestContext) {
    visual.update(|window, cx| {
        let handle = view.read(cx).focus.clone();
        window.focus(&handle, cx);
    });
}

fn press(visual: &mut VisualTestContext, key: &str) {
    visual.update(|window, cx| window.press(key, cx));
    frames(visual);
}

fn viewport(view: &Entity<PdfView>, visual: &VisualTestContext) -> (f32, f32) {
    view.read_with(visual, |v, _| v.scroll.viewport())
}

fn sheet(width: f32, height: f32) -> PageSize {
    PageSize { width, height }
}

#[test]
fn pages_are_stacked_with_a_margin_and_a_gap_and_found_by_the_box() {
    let mut layout = Layout::new(10, sheet(100., 200.));
    layout.rebuild(1.);
    assert_eq!(layout.top(0), PAD);
    assert_eq!(layout.top(1), PAD + 200. + GAP);
    assert_eq!(layout.height(), PAD + 10. * 200. + 9. * GAP + PAD);
    assert_eq!(layout.extent(3), (100., 200.));
    // The pages that meet the span.
    assert_eq!(layout.visible(0., 100.), 0..1);
    assert_eq!(layout.visible(0., PAD + 200. + GAP + 1.), 0..2);
    assert_eq!(layout.visible(PAD + 199., PAD + 200.), 0..1, "the last pixel of page 1");
    assert!(
        layout.visible(PAD + 201., PAD + 202.).is_empty(),
        "the gap holds no page"
    );
    assert_eq!(layout.visible(-500., -1.), 0..0);
    assert_eq!(layout.visible(layout.height(), layout.height() + 100.), 10..10);
    assert_eq!(layout.visible(0., layout.height()), 0..10);
    // The page at a place: the half gaps belong to the page before and after.
    assert_eq!(layout.page_at(-10.), 0);
    assert_eq!(layout.page_at(PAD + 205.), 0);
    assert_eq!(layout.page_at(PAD + 200. + GAP), 1);
    assert_eq!(layout.page_at(1e9), 9);
    // The zoom scales the pages, not the margin or the gap.
    layout.rebuild(2.);
    assert_eq!(layout.extent(0), (200., 400.));
    assert_eq!(layout.top(1), PAD + 400. + GAP);
    assert_eq!(layout.zoom(), 2.);
    assert!(Layout::new(0, sheet(1., 1.)).is_empty());
    assert_eq!(Layout::new(0, sheet(1., 1.)).page_at(5.), 0);
}

#[test]
fn sizes_arriving_later_move_the_pages_only_when_they_differ_from_the_estimate() {
    let mut layout = Layout::new(4, sheet(100., 200.));
    layout.rebuild(1.);
    let before = layout.height();
    assert!(
        !layout.set_sizes(1, &[sheet(100., 200.), sheet(100., 200.)]),
        "the estimate again"
    );
    assert_eq!(layout.height(), before);
    // A landscape page in the middle is wider and shorter.
    assert!(layout.set_sizes(2, &[sheet(300., 100.)]));
    assert_eq!(layout.size_of(2), sheet(300., 100.));
    assert_eq!(layout.height(), before - 100.);
    assert_eq!(
        layout.width(0.),
        300. + 2. * PAD,
        "the column is as wide as its widest page"
    );
    assert_eq!(layout.width(1000.), 1000.);
    // Sizes past the last page are ignored.
    assert!(!layout.set_sizes(9, &[sheet(5., 5.)]));
}

#[test]
fn fit_width_fills_the_box_and_the_steps_walk_the_ladder() {
    let layout = Layout::new(3, sheet(800., 1000.));
    assert!(
        (layout.fit_zoom(832.) - 1.).abs() < 1e-6,
        "a box 32 wider than the page"
    );
    assert!((layout.fit_zoom(432.) - 0.5).abs() < 1e-6);
    assert_eq!(
        layout.fit_zoom(100_000.),
        MAX_FIT,
        "a small page isn't blown up past 400%"
    );
    assert_eq!(layout.fit_zoom(10.), 1., "no box yet");
    assert_eq!(zoom_in(1.), 1.1);
    assert_eq!(zoom_in(1.186), 1.25, "from fit, to the next step up");
    assert_eq!(zoom_in(5.), 5.);
    assert_eq!(zoom_out(1.), 0.9);
    assert_eq!(zoom_out(1.186), 1.1);
    assert_eq!(zoom_out(0.1), 0.1);
    assert_eq!(zoom_out(0.07), 0.07, "never up when zooming out");
    assert!(ZOOM_STEPS.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn a_page_is_drawn_at_its_size_on_screen_times_the_scale_and_kept_under_the_cap() {
    assert_eq!(device_size(816., 1056., 1.), (816, 1056));
    assert_eq!(device_size(816., 1056., 1.25), (1020, 1320));
    assert_eq!(device_size(0., 0., 1.), (1, 1));
    let (w, h) = device_size(4080., 5280., 1.5);
    assert!(u64::from(w) * u64::from(h) <= MAX_PAGE_PIXELS, "{w} x {h}");
    // The shape is kept.
    assert!((glint_model::num::nearest_f32(w) / glint_model::num::nearest_f32(h) - 4080. / 5280.).abs() < 0.001);
    // A long receipt has few pixels, but a side that no texture has.
    assert_eq!(device_size(100., 20_480., 1.), (80, 16_384));
}

#[test]
fn a_page_to_recognize_words_on_is_as_sharp_as_a_scan_and_no_larger_than_windows_reads() {
    // 300 to the inch. Letter is longer than Windows reads at that, so it comes down to the limit.
    assert_eq!(readable_size(sheet(384., 480.)), (1200, 1500));
    assert_eq!(readable_size(sheet(816., 1056.)), (2009, 2600));
    let (w, h) = readable_size(sheet(MAX_SIDE, 10.));
    assert_eq!((w, h), (2600, 1));
}

#[test]
fn a_zoom_keeps_the_place_at_the_top_of_the_box() {
    let mut layout = Layout::new(20, sheet(600., 800.));
    layout.rebuild(1.);
    let y = layout.top(7) + 200.;
    let anchor = layout.anchor(y);
    assert_eq!(anchor.page, 7);
    assert!((anchor.fraction - 0.25).abs() < 1e-6);
    layout.rebuild(2.);
    assert!((layout.place(anchor) - (layout.top(7) + 400.)).abs() < 1e-3);
}

#[test]
fn the_icons_the_toolbar_draws_are_embedded() {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    for name in [
        IconName::ChevronUp,
        IconName::ChevronDown,
        IconName::ZoomIn,
        IconName::ZoomOut,
        IconName::MoveHorizontal,
        IconName::Copy,
        IconName::Search,
        IconName::FileLock,
        IconName::KeyRound,
        IconName::LoaderCircle,
    ] {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}

#[gpui_kit::test]
fn pages_are_drawn_near_the_box_only_and_the_ui_does_not_wait(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut fake = Fake::letter(500);
    // Opening takes a while on the worker: the UI thread doesn't wait for it, it shows the wait.
    fake.slow = Duration::from_millis(300);
    let (view, mut visual) = open(cx, fake.clone());
    assert_eq!(view.read_with(&visual, |v, _| v.state().clone()), State::Opening);
    assert!(view.read_with(&visual, |v, _| v.drawn_pages().is_empty()));
    ready(&view, &mut visual);
    assert_eq!(view.read_with(&visual, |v, _| v.state().clone()), State::Ready);
    assert_eq!(view.read_with(&visual, |v, _| v.page_count()), Some(500));
    // Fit to width is where it starts.
    let (vw, _) = viewport(&view, &visual);
    let zoom = view.read_with(&visual, |v, _| v.zoom());
    assert!(view.read_with(&visual, |v, _| v.is_fit()));
    assert!(
        (zoom - (vw - 2. * PAD) / 816.).abs() < 1e-3,
        "{zoom} in a box {vw} wide"
    );
    assert!(has(&mut visual, "Pages of report.pdf"));
    assert!(has(&mut visual, "Page 1"));
    assert!(has(&mut visual, "Page 1 of 500"));
    assert!(!has(&mut visual, "Page 40"), "a page far away isn't there");
    let asked: Vec<usize> = fake.drawn().iter().map(|d| d.0).collect();
    assert!(
        !asked.is_empty() && asked.iter().all(|&p| p < 4),
        "only the first pages were drawn: {asked:?}"
    );
    let on_screen = visual.update(|window, _| window.find_all_by_role(Role::ListItem).len());
    assert!(on_screen <= 4, "{on_screen} pages in the tree");
}

#[gpui_kit::test]
fn scrolling_far_draws_there_and_lets_go_of_the_pages_left_behind(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = open(cx, Fake::letter(500));
    ready(&view, &mut visual);
    view.update(&mut visual, |v, cx| assert!(v.go_to_page(300, cx)));
    until(&mut visual, "page 300 is drawn", |cx| {
        view.read_with(cx, |v, _| v.drawn_pages().contains(&300))
    });
    frames(&mut visual);
    let held = view.read_with(&visual, |v, _| v.drawn_pages());
    assert!(held.iter().all(|p| (290..=310).contains(p)), "pages kept: {held:?}");
    assert!(has(&mut visual, "Page 300"));
    assert!(!has(&mut visual, "Page 1"));
    // And back: the first page is drawn again, the far ones are let go.
    view.update(&mut visual, |v, cx| assert!(v.go_to_page(1, cx)));
    until(&mut visual, "page 1 is drawn again", |cx| {
        view.read_with(cx, |v, _| v.drawn_pages().contains(&1))
    });
    frames(&mut visual);
    assert!(view.read_with(&visual, |v, _| v.drawn_pages().iter().all(|&p| p < 10)));
    // No such page.
    view.update(&mut visual, |v, cx| {
        assert!(!v.go_to_page(0, cx) && !v.go_to_page(501, cx));
    });
}

#[gpui_kit::test]
fn a_page_let_go_of_leaves_the_gpu_atlas_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = open(cx, Fake::letter(200));
    ready(&view, &mut visual);
    let first = view.read_with(&visual, |v, _| v.drawn.get(&0).map(|d| d.image.clone()));
    let first = first.expect("page 1 is drawn");
    assert!(
        visual.update(|window, _| window.has_image_atlas_entry(&first)),
        "a page on screen is in the atlas"
    );
    view.update(&mut visual, |v, cx| {
        v.go_to_page(150, cx);
    });
    until(&mut visual, "page 150 is drawn", |cx| {
        view.read_with(cx, |v, _| v.drawn_pages().contains(&150))
    });
    frames(&mut visual);
    assert!(!view.read_with(&visual, |v, _| v.drawn_pages().contains(&1)));
    assert!(
        !visual.update(|window, _| window.has_image_atlas_entry(&first)),
        "a page let go of is dropped from the atlas"
    );
}

#[gpui_kit::test]
fn the_drawn_pages_stay_within_the_budget_and_never_lose_one_on_screen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = open(cx, Fake::letter(30));
    ready(&view, &mut visual);
    // Zoom out until many pages are near, then squeeze the budget: only what is on screen stays.
    for _ in 0..8 {
        click(&mut visual, "pdf-zoom-out");
    }
    until(&mut visual, "several pages are drawn", |cx| {
        view.read_with(cx, |v, _| v.drawn_pages().len() >= 3)
    });
    frames(&mut visual);
    assert!(view.read_with(&visual, |v, _| v.drawn_bytes()) <= CACHE_BUDGET);
    view.update(&mut visual, |v, cx| {
        // Each page now weighs half the budget, so the budget holds only two.
        for drawn in v.drawn.values_mut() {
            drawn.bytes = CACHE_BUDGET / 2 + 1;
        }
        cx.notify();
    });
    frames(&mut visual);
    let held = view.read_with(&visual, |v, _| v.drawn_pages());
    let top = view.read_with(&visual, |v, _| v.scrolled());
    let (_, vh) = viewport(&view, &visual);
    let visible: Vec<usize> = view.read_with(&visual, |v, _| {
        let range = v.layout.as_ref().map(|l| l.visible(top, top + vh)).unwrap_or(0..0);
        range.map(|p| p + 1).collect()
    });
    assert!(
        visible.iter().all(|p| held.contains(p)),
        "pages on screen {visible:?} are all kept; kept {held:?}"
    );
    assert!(
        held.len() <= visible.len().max(1),
        "{held:?} against {visible:?}: the rest were let go"
    );
}

#[gpui_kit::test]
fn zoom_buttons_and_keys_redraw_the_pages_at_the_new_size_and_keep_the_place(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let fake = Fake::letter(40);
    let (view, mut visual) = open(cx, fake.clone());
    ready(&view, &mut visual);
    view.update(&mut visual, |v, cx| {
        v.go_to_page(10, cx);
    });
    frames(&mut visual);
    let page_before = view.read_with(&visual, |v, _| v.current_page());
    assert_eq!(page_before, Some(10));
    assert_eq!(testing::by_id(&mut visual, "pdf-fit").checked(), Some(true));
    // Zoom in from fit (about 119%) goes to the next step up.
    click(&mut visual, "pdf-zoom-in");
    assert_eq!(view.read_with(&visual, |v, _| v.zoom()), 1.25);
    assert_eq!(testing::by_id(&mut visual, "pdf-fit").checked(), Some(false));
    assert!(has(&mut visual, "Zoom: 125%"));
    // The percent goes through the catalog too, so a language writes it its own way.
    {
        use glint_model::i18n::{Language, speaking};
        speaking(Language::Pseudo, || {
            let expected = t!("Zoom: {percent}", percent = t!("{n}%", n = 125));
            assert!(has(&mut visual, &expected), "{expected}");
        });
    }
    assert_eq!(
        view.read_with(&visual, |v, _| v.current_page()),
        page_before,
        "the same page is in the middle"
    );
    // At the window's scale: 816 x 1056 at 125%.
    let scale = visual.update(|window, _| window.scale_factor());
    let (w, h) = device_size(816. * 1.25, 1056. * 1.25, scale);
    until(&mut visual, "the pages are drawn at 125%", |_| {
        fake.drawn().contains(&(9, w, h))
    });
    // The keys, once the pages have the keyboard, which Tab brings to them.
    let pages = visual.update(|_, cx| view.focus_handle(cx));
    assert!(testing::tab_reaches(&mut visual, &pages));
    assert!(testing::has_id(&mut visual, "focus-ring"));
    press(&mut visual, "-");
    assert_eq!(view.read_with(&visual, |v, _| v.zoom()), 1.1);
    press(&mut visual, "=");
    assert_eq!(view.read_with(&visual, |v, _| v.zoom()), 1.25);
    press(&mut visual, "1");
    assert_eq!(view.read_with(&visual, |v, _| v.zoom()), 1.);
    press(&mut visual, "0");
    assert!(view.read_with(&visual, |v, _| v.is_fit()));
    click(&mut visual, "pdf-zoom-in");
    click(&mut visual, "pdf-fit");
    assert!(view.read_with(&visual, |v, _| v.is_fit()), "the Fit width button");
    // Zoom out as far as it goes.
    for _ in 0..30 {
        click(&mut visual, "pdf-zoom-out");
    }
    assert_eq!(view.read_with(&visual, |v, _| v.zoom()), 0.1);
    assert!(has(&mut visual, "Zoom: 10%"));
}

/// A touchpad says each small movement of the fingers, so a movement is no whole step.
#[gpui_kit::test]
fn the_fingers_and_the_wheel_with_ctrl_zoom_by_as_much_as_they_move(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = open(cx, Fake::letter(3));
    ready(&view, &mut visual);
    let zoom = |visual: &VisualTestContext| view.read_with(visual, |v, _| v.zoom());
    let send = |visual: &mut VisualTestContext, event: &dyn Fn(Point<Pixels>) -> PlatformInput| {
        visual.update(|window, cx| {
            let at = window.find("pdf-pages").bounds().center();
            window.dispatch_event(event(at), cx);
        });
        frames(visual);
    };
    let turned = |by: Point<Pixels>, at| {
        ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(by),
            modifiers: Modifiers::control(),
            ..ScrollEvent::default()
        }
        .to_platform_input()
    };
    let close = |a: f32, b: f32| (a - b).abs() < 0.001;
    let fitted = zoom(&visual);
    send(&mut visual, &|at| turned(point(px(20.), px(0.)), at));
    assert!(
        view.read_with(&visual, |v, _| v.is_fit()),
        "a sideways turn zooms nothing"
    );
    send(&mut visual, &|at| {
        PinchEvent {
            position: at,
            delta: 0.1,
            ..PinchEvent::default()
        }
        .to_platform_input()
    });
    let pinched = zoom(&visual);
    assert!(close(pinched, fitted * 1.1), "{fitted}, then {pinched}");
    send(&mut visual, &|at| turned(point(px(0.), px(-10.)), at));
    let now = zoom(&visual);
    assert!(close(now, pinched * 1.2_f32.powf(-0.1)), "{pinched}, then {now}");
}

#[gpui_kit::test]
fn the_wheel_scrolls_and_the_page_box_and_buttons_go_to_pages(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = open(cx, Fake::letter(40));
    ready(&view, &mut visual);
    assert_eq!(view.read_with(&visual, |v, _| v.scrolled()), 0.);
    visual.update(|window, cx| window.scroll("pdf-pages", ScrollDelta::Pixels(point(px(0.), px(-300.))), cx));
    assert_eq!(view.read_with(&visual, |v, _| v.scrolled()), 300.);
    visual.update(|window, cx| window.scroll("pdf-pages", ScrollDelta::Pixels(point(px(0.), px(100.))), cx));
    assert_eq!(view.read_with(&visual, |v, _| v.scrolled()), 200.);
    visual.update(|window, cx| window.scroll("pdf-pages", ScrollDelta::Pixels(point(px(0.), px(5000.))), cx));
    assert_eq!(view.read_with(&visual, |v, _| v.scrolled()), 0., "not past the top");
    // Page Down scrolls 0.85 of the box.
    let (_, vh) = viewport(&view, &visual);
    assert!(view.update(&mut visual, |v, cx| v.page(Page::Down, cx)));
    assert!((view.read_with(&visual, |v, _| v.scrolled()) - vh * 0.85).abs() < 0.01);
    assert!(view.update(&mut visual, |v, cx| v.page(Page::Up, cx)));
    assert!(
        !view.update(&mut visual, |v, cx| v.page(Page::Up, cx)),
        "already at the top"
    );
    // The next and previous page buttons.
    assert_eq!(view.read_with(&visual, |v, _| v.current_page()), Some(1));
    click(&mut visual, "pdf-next");
    assert_eq!(view.read_with(&visual, |v, _| v.current_page()), Some(2));
    click(&mut visual, "pdf-previous");
    assert_eq!(view.read_with(&visual, |v, _| v.current_page()), Some(1));
    // The page box takes a number, 1 to the last page.
    visual.update(|window, cx| {
        let go_to = view.read(cx).go_to.clone();
        go_to.update(cx, |input, cx| input.set_value("25", window, cx));
        view.update(cx, |v, cx| v.go_from_box(window, cx));
    });
    frames(&mut visual);
    assert_eq!(view.read_with(&visual, |v, _| v.current_page()), Some(25));
    assert_eq!(
        view.read_with(&visual, |v, cx| v.go_to.read(cx).value().to_string()),
        ""
    );
    visual.update(|window, cx| {
        let go_to = view.read(cx).go_to.clone();
        go_to.update(cx, |input, cx| input.set_value("41", window, cx));
        view.update(cx, |v, cx| v.go_from_box(window, cx));
    });
    frames(&mut visual);
    assert_eq!(
        view.read_with(&visual, |v, _| v.current_page()),
        Some(25),
        "there is no page 41"
    );
    // Home and End, with the keyboard.
    focus(&view, &mut visual);
    press(&mut visual, "home");
    assert_eq!(view.read_with(&visual, |v, _| v.scrolled()), 0.);
    press(&mut visual, "end");
    assert_eq!(view.read_with(&visual, |v, _| v.current_page()), Some(40));
    press(&mut visual, "pageup");
    assert!(view.read_with(&visual, |v, _| v.scrolled()) > 0.);
}

#[gpui_kit::test]
fn a_password_protected_pdf_says_so_asks_for_the_password_and_opens_with_the_right_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut fake = Fake::letter(3);
    fake.password = Some("secret");
    let (view, mut visual) = open(cx, fake.clone());
    until(&mut visual, "the password is asked for", |cx| {
        view.read_with(cx, |v, _| matches!(v.state(), State::Password { .. }))
    });
    assert_eq!(
        view.read_with(&visual, |v, _| v.state().clone()),
        State::Password { wrong: false }
    );
    assert!(has(&mut visual, "This file is password-protected."));
    assert!(has(&mut visual, "Password"));
    assert!(!has(&mut visual, "That password didn't open it."));
    let type_password = |visual: &mut VisualTestContext, text: &'static str| {
        visual.update(|window, cx| {
            let input = view.read(cx).password.as_ref().unwrap().input.clone();
            input.update(cx, |input, cx| input.set_value(text, window, cx));
        });
        frames(visual);
    };
    // A wrong one is said so, and the form stays.
    type_password(&mut visual, "nope");
    click(&mut visual, "pdf-password-open");
    until(&mut visual, "the wrong password is refused", |cx| {
        view.read_with(cx, |v, _| v.state() == &State::Password { wrong: true })
    });
    assert!(has(&mut visual, "That password didn't open it."));
    assert_eq!(role_of(&mut visual, "That password didn't open it."), Some(Role::Alert));
    // The right one opens it.
    type_password(&mut visual, "secret");
    click(&mut visual, "pdf-password-open");
    until(&mut visual, "the PDF opens", |cx| {
        view.read_with(cx, |v, _| v.state() == &State::Ready)
    });
    ready(&view, &mut visual);
    assert!(has(&mut visual, "Page 1"));
    assert_eq!(
        fake.tried(),
        [None, Some("nope".to_string()), Some("secret".to_string())]
    );
    // The box is gone, and what was typed in it.
    assert!(view.read_with(&visual, |v, _| v.password.is_none()));
}

const TOO_BIG: &str = "Can't show this file · Too big to preview here: open it to read it.";

#[gpui_kit::test]
fn what_cannot_be_shown_says_why(cx: &mut TestAppContext) {
    type Refusal = fn() -> OpenError;
    let _guard = testing::lock();
    testing::set_rtl(false);
    let refused = |error: Refusal| Fake {
        refuse: Some(error),
        ..Fake::letter(1)
    };
    let cases: [(Refusal, &str, bool); 3] = [
        (
            || OpenError::NotPdf,
            "Can't show this file · It isn't a PDF inside, whatever its name says.",
            false,
        ),
        (
            || OpenError::Damaged,
            "Can't show this file · This PDF is damaged.",
            false,
        ),
        (
            || OpenError::Unreadable(std::io::Error::from_raw_os_error(32)),
            "Can't show this file · Another app is using this file, so it can't be read right now.",
            true,
        ),
    ];
    for (error, sentence, passing) in cases {
        let fake = refused(error);
        let (view, mut visual) = open(cx, fake.clone());
        let fails = |visual: &mut VisualTestContext| {
            until(visual, "it fails", |cx| {
                view.read_with(cx, |v, _| matches!(v.state(), State::Failed(_)))
            });
        };
        fails(&mut visual);
        assert!(has(&mut visual, sentence), "{sentence}");
        assert_eq!(role_of(&mut visual, sentence), Some(Role::Alert));
        assert_eq!(has(&mut visual, "Try again"), passing, "{sentence}");
        if passing {
            click(&mut visual, "preview-try-again");
            fails(&mut visual);
            assert_eq!(fake.tried(), [None, None], "it is opened again");
        }
    }
    // An Illustrator drawing is shown by the PDF that is in it, which it may have been saved without.
    let drawing = refused(|| OpenError::NotPdf);
    let (view, mut visual) = open_named(cx, "logo.ai", 10, drawing, texts(&[]));
    until(&mut visual, "it fails", |cx| {
        view.read_with(cx, |v, _| matches!(v.state(), State::Failed(_)))
    });
    assert!(has(
        &mut visual,
        "Can't show this file · It has no PDF inside, which is what Glint shows of it. Illustrator saves one with “Create PDF Compatible File” turned on."
    ));
    // No pages at all.
    let (view, mut visual) = open(cx, Fake::letter(0));
    until(&mut visual, "it fails", |cx| {
        view.read_with(cx, |v, _| matches!(v.state(), State::Failed(_)))
    });
    assert!(has(&mut visual, "Can't show this file · This PDF has no pages."));
    // Too big isn't even opened.
    let big = Fake::letter(3);
    let (view, mut visual) = open_named(cx, "huge.pdf", MAX_BYTES + 1, big.clone(), texts(&[]));
    assert!(matches!(
        view.read_with(&visual, |v, _| v.state().clone()),
        State::Failed(_)
    ));
    assert!(has(&mut visual, TOO_BIG));
    assert_eq!(big.tried(), Vec::new());
}

/// How many pages a PDF has is only what it says: a number no memory holds is refused before a place is made for each.
#[gpui_kit::test]
fn a_pdf_that_says_it_has_too_many_pages_is_not_laid_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let says = |pages| Fake {
        says: Some(pages),
        ..Fake::letter(1)
    };
    for pages in [usize::MAX, MAX_PAGES + 1] {
        let (view, mut visual) = open(cx, says(pages));
        until(&mut visual, "it fails", |cx| {
            view.read_with(cx, |v, _| matches!(v.state(), State::Failed(_)))
        });
        assert!(has(&mut visual, TOO_BIG));
        assert!(view.read_with(&visual, |v, _| v.layout.is_none()), "{pages} pages");
    }
    let (view, mut visual) = open(cx, says(MAX_PAGES));
    ready(&view, &mut visual);
    assert_eq!(view.read_with(&visual, |v, _| v.page_count()), Some(MAX_PAGES));
}

#[test]
fn a_page_size_no_page_has_is_none_and_a_long_page_comes_down_to_the_most() {
    let sane = |width, height| PageSize { width, height }.sane();
    assert_eq!(sane(816., 1056.), Some(LETTER), "a page as it is");
    assert_eq!(
        sane(MAX_SIDE, 100.),
        Some(sheet(MAX_SIDE, 100.)),
        "the longest there is"
    );
    assert_eq!(
        sane(MAX_SIDE * 10., MAX_SIDE * 5.),
        Some(sheet(MAX_SIDE, MAX_SIDE / 2.))
    );
    for (width, height) in [
        (f32::NAN, 100.),
        (100., f32::NAN),
        (f32::INFINITY, 100.),
        (100., f32::NEG_INFINITY),
        (0., 100.),
        (100., -100.),
        (0.5, 100.),
        (f32::MAX, 1.),
    ] {
        assert_eq!(sane(width, height), None, "{width} by {height}");
    }
}

/// Pages whose sizes make no sense are as big as the first; the ones after them are where they should be.
#[gpui_kit::test]
fn pages_with_impossible_sizes_are_laid_out_like_the_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut fake = Fake::letter(1);
    fake.pages = vec![
        sheet(400., 300.),
        sheet(f32::NAN, 100.),
        sheet(-1., f32::INFINITY),
        sheet(MAX_SIDE * 2., MAX_SIDE),
        sheet(500., 600.),
    ];
    let (view, mut visual) = open(cx, fake);
    ready(&view, &mut visual);
    let sizes = |view: &PdfView| -> Vec<PageSize> {
        let layout = view.layout.as_ref().expect("the PDF is open");
        (0..layout.len()).map(|page| layout.size_of(page)).collect()
    };
    let last = sheet(500., 600.);
    until(&mut visual, "the sizes arrive", |cx| {
        view.read_with(cx, |v, _| sizes(v).last() == Some(&last))
    });
    let first = sheet(400., 300.);
    let wide = sheet(MAX_SIDE, MAX_SIDE / 2.);
    assert_eq!(
        view.read_with(&visual, |v, _| sizes(v)),
        [first, first, first, wide, last]
    );
    assert!(view.read_with(&visual, |v, _| {
        v.layout.as_ref().is_some_and(|l| l.height().is_finite())
    }));
}

#[gpui_kit::test]
fn a_page_that_will_not_draw_says_so_and_is_drawn_again_when_asked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let fake = Fake::letter(5);
    lock(&fake.broken).push(0);
    let (view, mut visual) = open(cx, fake.clone());
    until(&mut visual, "page 2 is drawn", |cx| {
        view.read_with(cx, |v, _| v.drawn_pages().contains(&2))
    });
    frames(&mut visual);
    std::thread::sleep(Duration::from_millis(50));
    frames(&mut visual);
    let tries = |fake: &Fake| fake.drawn().iter().filter(|d| d.0 == 0).count();
    assert_eq!(tries(&fake), 1, "the broken page was tried once");
    assert!(has(&mut visual, "Page 1"), "its place is still there");
    assert!(has(&mut visual, "Couldn't draw this page"));
    assert!(!view.read_with(&visual, |v, _| v.drawn_pages().contains(&1)));
    // Asked for again, it fails once more, and then goes well.
    click(&mut visual, "pdf-draw-again");
    until(&mut visual, "page 1 fails again", |cx| {
        tries(&fake) == 2 && has(cx, "Try again")
    });
    lock(&fake.broken).clear();
    click(&mut visual, "pdf-draw-again");
    until(&mut visual, "page 1 is drawn", |cx| {
        view.read_with(cx, |v, _| v.drawn_pages().contains(&1))
    });
    frames(&mut visual);
    assert!(!has(&mut visual, "Couldn't draw this page"));
}

/// The picture has the pixels of the page's box, so that it is drawn one for one: a border around it would squeeze it.
#[gpui_kit::test]
fn a_pages_picture_is_as_large_as_its_place(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = open(cx, Fake::letter(1));
    ready(&view, &mut visual);
    for width in [1000., 731., 640.] {
        visual.simulate_resize(size(px(width), px(700.)));
        frames(&mut visual);
        let scale = visual.update(|window, _| window.scale_factor());
        let (page, picture) = visual.update(|window, _| {
            (
                window.find_by_label("Page 1").bounds(),
                window.find("pdf-picture").bounds(),
            )
        });
        assert_eq!(picture, page, "in a window {width} wide");
        let wanted = view.read_with(&visual, |v, _| v.drawn.get(&0).map(|drawn| drawn.want));
        let pixels = |length: Pixels| glint_model::num::saturating_u32(f32::from(length * scale).round());
        until(&mut visual, "the page is drawn at this size", |cx| {
            let wanted = view.read_with(cx, |v, _| v.drawn.get(&0).map(|drawn| drawn.want));
            wanted == Some((pixels(page.size.width), pixels(page.size.height)))
        });
        assert!(wanted.is_some(), "the one before is shown until then");
    }
}

/// A pane whose edge is dragged has another room in each frame, and pages that are a frame late wobble beside it.
#[gpui_kit::test]
fn the_pages_fit_their_pane_in_the_very_frame_that_the_pane_is_resized_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = open(cx, Fake::letter(3));
    ready(&view, &mut visual);
    for width in [700., 640., 760.] {
        visual.simulate_resize(size(px(width), px(700.)));
        let (page, pages) = visual.update(|window, cx| {
            window.render_frame(cx);
            (
                window.find_by_label("Page 1").bounds(),
                window.find("pdf-pages").bounds(),
            )
        });
        let (before, after) = (page.left() - pages.left(), pages.right() - page.right());
        assert!(
            (f32::from(before) - PAD).abs() < 1.,
            "{before:?} before it in a window {width} wide"
        );
        assert!(
            (f32::from(after) - PAD).abs() < 1.,
            "{after:?} after it in a window {width} wide"
        );
    }
}

/// Going on while a page is drawn leaves the pages in between undrawn: only the last list of wanted pages counts.
#[gpui_kit::test]
fn pages_scrolled_past_while_one_is_drawn_are_not_drawn(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let fake = Fake::letter(400);
    let (view, mut visual) = open(cx, fake.clone());
    ready(&view, &mut visual);
    until(&mut visual, "the pages next to it are drawn", |cx| {
        view.read_with(cx, |v, _| v.drawn_pages().len() >= 2)
    });
    let drawing = lock(&fake.screen);
    for page in (20..=380).step_by(20) {
        view.update(&mut visual, |v, cx| assert!(v.go_to_page(page, cx)));
        frames(&mut visual);
    }
    let before = fake.drawn().len();
    drop(drawing);
    until(&mut visual, "the last page gone to is drawn", |cx| {
        view.read_with(cx, |v, _| v.drawn_pages().contains(&380))
    });
    frames(&mut visual);
    // One was on its way when the gate closed; the rest are around the place gone to last.
    let drawn: Vec<usize> = fake.drawn()[before..].iter().map(|&(page, ..)| page + 1).collect();
    let far: Vec<&usize> = drawn.iter().filter(|page| !(375..=385).contains(*page)).collect();
    assert!(far.len() <= 1, "drawn after the gate opened: {drawn:?}");
}

#[gpui_kit::test]
fn a_pdf_is_opened_again_where_it_was_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let place = |view: &Entity<PdfView>, visual: &VisualTestContext| {
        view.read_with(visual, |v, _| {
            (v.current_page(), v.zoom(), v.place.map(|place| (place.x, place.top)))
        })
    };
    let (view, mut visual) = open(cx, Fake::letter(40));
    ready(&view, &mut visual);
    click(&mut visual, "pdf-zoom-in");
    click(&mut visual, "pdf-zoom-in");
    view.update(&mut visual, |v, cx| assert!(v.go_to_page(17, cx)));
    visual.update(|window, cx| window.scroll("pdf-pages", ScrollDelta::Pixels(point(px(-120.), px(-333.))), cx));
    frames(&mut visual);
    let left = place(&view, &visual);
    assert_eq!((left.0, left.1), (Some(17), 1.5));
    let (again, mut visual) = open(cx, Fake::letter(40));
    until(&mut visual, "page 17 is drawn", |cx| {
        again.read_with(cx, |v, _| v.drawn_pages().contains(&17))
    });
    assert_eq!(place(&again, &visual), left);
    // Another PDF begins at its top, as wide as the box.
    let (other, mut visual) = open_named(cx, "other.pdf", 1000, Fake::letter(40), texts(&[]));
    ready(&other, &mut visual);
    assert!(other.read_with(&visual, |v, _| v.is_fit() && v.scrolled() == 0.));
}

#[gpui_kit::test]
fn different_sized_pages_are_laid_out_as_their_sizes_arrive(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut fake = Fake::letter(6);
    // Page 3 is a wide sheet, 5 a small card.
    fake.pages[2] = sheet(1200., 600.);
    fake.pages[4] = sheet(400., 300.);
    let (view, mut visual) = open(cx, fake);
    until(&mut visual, "every size is read", |cx| {
        view.read_with(cx, |v, _| {
            v.layout
                .as_ref()
                .is_some_and(|l| l.size_of(2) == sheet(1200., 600.) && l.size_of(4) == sheet(400., 300.))
        })
    });
    frames(&mut visual);
    // Fit follows the widest page.
    let (vw, _) = viewport(&view, &visual);
    let zoom = view.read_with(&visual, |v, _| v.zoom());
    assert!((zoom - (vw - 2. * PAD) / 1200.).abs() < 1e-3, "{zoom}");
    // The column is as tall as the sheets are.
    let height = view.read_with(&visual, |v, _| v.layout.as_ref().map(Layout::height));
    let expected = PAD * 2. + GAP * 5. + zoom * (1056. * 4. + 600. + 300.);
    assert!(
        (height.unwrap_or(0.) - expected).abs() < 0.5,
        "{height:?} against {expected}"
    );
}

#[gpui_kit::test]
fn the_tools_are_named_and_mirror_in_arabic_with_an_arabic_file_name(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (view, mut visual) = open_named(cx, "تقرير الربع.pdf", 1000, Fake::letter(3), texts(&[]));
    ready(&view, &mut visual);
    // (Opening a test window starts in English; the direction is turned after, and the view drawn again.)
    testing::set_rtl(true);
    view.update(&mut visual, |_, cx| cx.notify());
    frames(&mut visual);
    assert!(has(&mut visual, "Pages of تقرير الربع.pdf"));
    // In Arabic a name is the catalog's where it has one ("PDF tools" does), else the English.
    for name in [
        t!("Previous page"),
        t!("Next page"),
        t!("Go to page"),
        t!("Zoom out"),
        t!("Zoom in"),
        t!("Fit width"),
        t!("Find"),
        t!("Copy text"),
        t!("PDF tools"),
        t!("Page {n} of {count}", n = 1, count = 3),
    ] {
        assert!(has(&mut visual, &name), "{name}");
    }
    assert_eq!(role_of(&mut visual, "Zoom in"), Some(Role::Button));
    assert_eq!(role_of(&mut visual, "Page 1"), Some(Role::ListItem));
    assert_eq!(role_of(&mut visual, "Pages of تقرير الربع.pdf"), Some(Role::List));
    assert_eq!(role_of(&mut visual, &t!("PDF tools")), Some(Role::Toolbar));
    // Right to left: the previous page button is at the start, which is the right.
    let (previous, next) = (x_of(&mut visual, "Previous page"), x_of(&mut visual, "Next page"));
    assert!(previous > next, "previous at {previous}, next at {next}");
    // A page is a page whatever the direction: the first one is still centred.
    let (vw, _) = viewport(&view, &visual);
    let page = visual.update(|w, _| w.find_by_label("Page 1").bounds());
    let middle = f32::from(page.origin.x) + f32::from(page.size.width) / 2.;
    assert!((middle - vw / 2.).abs() < 2., "{middle} against {}", vw / 2.);
    testing::set_rtl(false);
    view.update(&mut visual, |_, cx| cx.notify());
    frames(&mut visual);
    assert!(x_of(&mut visual, "Previous page") < x_of(&mut visual, "Next page"));
}

#[gpui_kit::test]
fn no_accessible_name_appears_twice(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = open(cx, Fake::letter(2));
    ready(&view, &mut visual);
    let names = visual.update(|window, _| {
        let mut names: Vec<String> = [Role::Button, Role::ListItem, Role::Status, Role::Group, Role::List]
            .into_iter()
            .flat_map(|role| window.find_all_by_role(role))
            .filter_map(|e| e.label().map(str::to_string))
            .collect();
        names.sort();
        names
    });
    let mut deduped = names.clone();
    deduped.dedup();
    assert_eq!(names, deduped, "a name twice");
}

/// The find bar in Quick Look, opened with the PDF's button: what is typed goes to it, spaces and arrows too, and one
/// Escape is the bar's.
#[gpui_kit::test]
fn in_quick_look_the_find_bar_is_typed_in_and_the_file_stays(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = preview_setup(cx);
    let pdf = written_pdf(3, 200, 100);
    env.open_files("pages", &[("a.pdf", &pdf), ("b.pdf", &pdf)]);
    env.select("a.pdf");
    env.look();
    env.click_in_look("pdf-find");
    env.settle();
    env.type_in("a b");
    env.press("left");
    assert_eq!(env.words(), "a b");
    assert_eq!(env.looked_at().as_deref(), Some("a.pdf"));
    env.press("escape");
    assert_eq!(
        env.looked_at().as_deref(),
        Some("a.pdf"),
        "the first Escape is the find bar's"
    );
    assert!(!env.has_id("quick-look-find"));
    env.press("escape");
    assert_eq!(env.looked_at(), None);
}

#[gpui_kit::test]
fn ctrl_g_goes_to_a_page_in_the_digits_that_the_keyboard_has(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = preview_setup(cx);
    env.open_files("pages", &[("a.pdf", &written_pdf(20, 200, 100))]);
    env.select("a.pdf");
    env.look();
    let pdf = env.looked_as::<PdfView>();
    let page = |env: &Env| pdf.read_with(&env.visual, |pdf, _| pdf.current_page());
    env.press("ctrl-g");
    env.type_in("١٢");
    env.press("enter");
    env.settle();
    assert_eq!(page(&env), Some(12));
    env.press("ctrl-g");
    env.type_in("٩٩");
    env.press("enter");
    env.settle();
    assert_eq!(page(&env), Some(12), "it has no such page");
}

/// A press on the pages gives them the keyboard. With nothing selected on them the key is Quick Look's still.
#[gpui_kit::test]
fn ctrl_c_copies_the_file_while_the_pages_have_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = preview_setup(cx);
    env.open_files("pages", &[("a.pdf", &written_pdf(3, 200, 100))]);
    env.select("a.pdf");
    env.look();
    let pdf = env.looked_as::<PdfView>();
    env.focus(&pdf);
    env.press("ctrl-c");
    env.settle();
    let copied = env.disk.clipboard().expect("a file is on the clipboard");
    assert_eq!(copied.paths, [PathBuf::from(env.path("a.pdf"))]);
}

/// A PDF written here: `pages` pages, each `width` by `height` points with a blue rectangle in it.
fn written_pdf(pages: usize, width: u32, height: u32) -> Vec<u8> {
    let content = "0 0 1 rg 20 20 160 60 re f";
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {pages} >>",
            (0..pages)
                .map(|i| format!("{} 0 R", 3 + 2 * i))
                .collect::<Vec<_>>()
                .join(" ")
        ),
    ];
    for i in 0..pages {
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Contents {} 0 R >>",
            4 + 2 * i
        ));
        objects.push(format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()));
    }
    with_cross_references(&objects, "")
}

/// A PDF whose page has no content, locked to open with the password "secret" (40-bit RC4, revision 2; the
/// owner password is "owner"). The O and U entries were worked out once, by the standard security handler's
/// algorithms 3 and 4, with a script; nothing else in the file needs encrypting.
fn locked_pdf() -> Vec<u8> {
    let o = "92fe0f4454ad4c9644693f33c07cb54f587dce1e2682fe9ecea6107a1ef630dd";
    let u = "49ecc2152a5aa9a4640923d0daf38ac2ceab69380b5caf562e5b9c72ee266a25";
    let id = "0123456789abcdef0123456789abcdef";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] >>".to_string(),
        format!("<< /Filter /Standard /V 1 /R 2 /O <{o}> /U <{u}> /P -4 >>"),
    ];
    with_cross_references(&objects, &format!("/Encrypt 4 0 R /ID [<{id}><{id}>]"))
}

/// The objects as a file, its cross-references worked out as it is written.
fn with_cross_references(objects: &[String], trailer: &str) -> Vec<u8> {
    let mut pdf = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        let _ = writeln!(pdf, "{} 0 obj\n{object}\nendobj", i + 1);
    }
    let xref = pdf.len();
    let _ = writeln!(pdf, "xref\n0 {}\n0000000000 65535 f ", objects.len() + 1);
    for offset in offsets {
        let _ = writeln!(pdf, "{offset:010} 00000 n ");
    }
    let _ = writeln!(
        pdf,
        "trailer\n<< /Size {} /Root 1 0 R {trailer} >>\nstartxref\n{xref}\n%%EOF",
        objects.len() + 1
    );
    pdf.into_bytes()
}

/// Page one drawn: a blue rectangle on white, read back from the pixels.
#[test]
fn windows_draws_page_one_of_a_pdf_written_here() {
    let dir = Scratch::new("pdf-drawn");
    let path = dir.join("two.pdf");
    std::fs::write(&path, written_pdf(2, 200, 100)).expect("a temp file");
    // Windows' PDF objects are used on a thread of their own, as the view does.
    let drawn = std::thread::spawn(move || {
        let mut document = WindowsPdf.open(&path, None).map_err(|e| format!("{e:?}"))?;
        let sizes = (
            document.page_count(),
            document.page_size(0),
            document.page_size(1),
            document.page_size(2),
        );
        let page = document.render(0, 200, 100).map_err(|e| e.to_string())?;
        Ok::<_, String>((sizes, page))
    })
    .join();
    let ((count, first, second, third), page) = drawn.expect("the thread ran").expect("it drew");
    assert_eq!(count, 2);
    // 200 x 100 points are 266.67 x 133.33 device-independent pixels.
    let first = first.expect("page 1 has a size");
    assert!(
        (first.width - 266.67).abs() < 0.1 && (first.height - 133.33).abs() < 0.1,
        "{first:?}"
    );
    assert_eq!(second, Some(first));
    assert_eq!(third, None, "no third page");
    assert_eq!((page.width, page.height), (200, 100));
    assert_eq!(page.bgra.len(), 200 * 100 * 4);
    let pixel = |x: usize, y: usize| {
        let i = (y * 200 + x) * 4;
        [page.bgra[i], page.bgra[i + 1], page.bgra[i + 2], page.bgra[i + 3]]
    };
    // The PDF fills (20, 20) to (180, 80) of 200 x 100 points in blue; the page is white.
    assert_eq!(pixel(100, 50), [255, 0, 0, 255], "blue in the middle (B, G, R, A)");
    assert_eq!(pixel(2, 2), [255, 255, 255, 255], "white at the corner");
    assert_eq!(pixel(100, 5), [255, 255, 255, 255], "white above the rectangle");
}

/// The whole way: a PDF on disk, Windows' renderer on its worker thread, the page as a picture in the view.
#[gpui_kit::test]
fn the_view_shows_a_pdf_written_here_through_windows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let dir = Scratch::new("pdf-shown");
    let path = dir.join("تقرير.pdf");
    std::fs::write(&path, written_pdf(3, 200, 100)).expect("a temp file");
    cx.update(testing::init);
    let mut entry = file(&dir.to_string_lossy(), "تقرير.pdf", 1000, 1);
    entry.path = path;
    let (mut visual, view) = testing::open_window(cx, move |window, cx| {
        cx.new(|cx| PdfView::with_engine(entry, Arc::new(WindowsPdf), Arc::new(texts(&[])), None, window, cx))
    });
    ready(&view, &mut visual);
    assert_eq!(view.read_with(&visual, |v, _| v.page_count()), Some(3));
    assert!(has(&mut visual, "Pages of تقرير.pdf"));
    // The page is the picture Windows drew: blue in the middle of the rectangle, white at the corner.
    let (w, h, centre, corner) = view.read_with(&visual, |v, _| {
        let drawn = v.drawn.get(&0).expect("page 1 is drawn");
        let bytes = drawn.image.as_bytes(0).expect("pixels");
        let (w, h) = drawn.want;
        let at = |x: u32, y: u32| {
            let i = ((y * w + x) * 4) as usize;
            [bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]
        };
        (w, h, at(w / 2, h / 2), at(2, 2))
    });
    assert_eq!(centre, [255, 0, 0, 255], "blue in the middle of a {w} x {h} page");
    assert_eq!(corner, [255, 255, 255, 255]);
    assert!(
        (glint_model::num::nearest_f32(w) / glint_model::num::nearest_f32(h) - 2.).abs() < 0.01,
        "the page is twice as wide as it is tall"
    );
}

#[test]
fn windows_tells_a_locked_pdf_a_wrong_password_a_damaged_file_and_a_file_that_is_no_pdf() {
    let dir = Scratch::new("pdf-told-apart");
    let locked = dir.join("locked.pdf");
    std::fs::write(&locked, locked_pdf()).expect("a temp file");
    let damaged = dir.join("damaged.pdf");
    let mut bytes = written_pdf(1, 200, 100);
    bytes.truncate(bytes.len() / 2);
    std::fs::write(&damaged, bytes).expect("a temp file");
    let not_pdf = dir.join("page.pdf");
    std::fs::write(&not_pdf, "<html><script>alert(1)</script></html>").expect("a temp file");
    let missing = dir.join("missing.pdf");
    let answers = std::thread::spawn(move || {
        let kind = |result: Result<Box<dyn Document>, OpenError>| result.err();
        let none = kind(WindowsPdf.open(&locked, None));
        let password = |text| Some(Secret::new(text).unwrap());
        let wrong = kind(WindowsPdf.open(&locked, password("nope")));
        let right = WindowsPdf
            .open(&locked, password("secret"))
            .map(|mut document| {
                document.let_go();
                (document.page_count(), document.page_size(0).is_some())
            })
            .map_err(|e| format!("{e:?}"));
        let damaged = kind(WindowsPdf.open(&damaged, None));
        let not_pdf = kind(WindowsPdf.open(&not_pdf, None));
        let missing = kind(WindowsPdf.open(&missing, None));
        (none, wrong, right, damaged, not_pdf, missing)
    })
    .join();
    let (none, wrong, right, damaged, not_pdf, missing) = answers.expect("the thread ran");
    assert!(matches!(none, Some(OpenError::Password { wrong: false })), "{none:?}");
    assert!(matches!(wrong, Some(OpenError::Password { wrong: true })), "{wrong:?}");
    assert_eq!(right, Ok((1, true)), "the right password opens it, again too");
    assert!(matches!(damaged, Some(OpenError::Damaged)), "{damaged:?}");
    assert!(matches!(not_pdf, Some(OpenError::NotPdf)), "{not_pdf:?}");
    assert!(matches!(missing, Some(OpenError::Unreadable(_))), "{missing:?}");
}
