//! The PDF's own thread. Windows' PDF objects are opened and used only there, in the multithreaded apartment. The
//! view sends the pages it wants drawn and hears back the document's page count, the pages' sizes and the drawn pages.
//!
//! The renderer is a trait ([`PdfEngine`], [`Document`]) so tests use a fake. [`WindowsPdf`] is Windows' own.

use super::layout::device_size;
use super::{LETTER, MAX_PAGES, MAX_SIDE, SIZE_BATCH};
use crate::unheard::{Unheard, unheard};
use async_channel::{Receiver, Sender};
use glint_core::ocr::LONGEST_SIDE;
use glint_core::shell::WindowsError;
use glint_model::num::nearest_f32;
use glint_win::CallError;
use glint_win::pdf::PageRenderer;
use glint_win::security::secret::Secret;
use gpui_kit::RenderImage;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;
use windows::Data::Pdf::{PdfDocument, PdfPage};
use windows::Storage::StorageFile;
use windows::core::HSTRING;

/// A page's size in device-independent pixels (96 to the inch: Windows.Data.Pdf's unit, a point is 4/3 of one).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageSize {
    pub width: f32,
    pub height: f32,
}

impl PageSize {
    /// The size as a page is laid out with: one longer than `MAX_SIDE` comes down to it, its proportions kept. None
    /// for what no page is, which a file can claim all the same: a side that isn't a number, or with no length to it.
    #[must_use]
    pub fn sane(self) -> Option<PageSize> {
        let longest = self.width.max(self.height);
        if !longest.is_finite() {
            return None;
        }
        let scale = (MAX_SIDE / longest).min(1.);
        let size = PageSize {
            width: self.width * scale,
            height: self.height * scale,
        };
        // False for a NaN too.
        (size.width >= 1. && size.height >= 1.).then_some(size)
    }
}

/// A drawn page: premultiplied BGRA, as GPUI draws pictures.
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// Why a PDF isn't shown.
#[derive(Debug)]
pub enum OpenError {
    /// It needs a password to open; `wrong` when one was tried.
    Password { wrong: bool },
    /// Not a PDF inside, whatever the name says.
    NotPdf,
    /// Windows can't read it.
    Damaged,
    /// It says it has more than [`MAX_PAGES`].
    TooManyPages,
    /// The file couldn't be read at all.
    Unreadable(std::io::Error),
}

/// Why a page wasn't drawn.
#[derive(Debug, thiserror::Error)]
pub enum PageError {
    /// The document doesn't have it.
    #[error("the page can't be opened")]
    Open(#[source] WindowsError),
    /// Windows couldn't draw it.
    #[error(transparent)]
    Draw(#[from] CallError),
    /// What was drawn isn't as large as it says.
    #[error("the page's pixels didn't fit its size")]
    Size,
}

/// An open PDF. It lives, and is used, only on the thread that opened it (`work`).
pub trait Document {
    /// How many pages it has.
    fn page_count(&self) -> usize;
    /// Page `page`'s size (0 is the first) as the file has it, if it can be told.
    fn page_size(&mut self, page: usize) -> Option<PageSize>;
    /// Page `page` drawn on white, exactly `width` by `height` pixels.
    ///
    /// # Errors
    ///
    /// When the page can't be drawn.
    fn render(&mut self, page: usize, width: u32, height: u32) -> Result<Bitmap, PageError>;
}

/// Where PDFs are opened: Windows' renderer in the app, a fake in tests. `open` runs on the worker thread.
pub trait PdfEngine: Send + Sync + 'static {
    /// Opens the PDF at `path`, with `password` when the person typed one.
    ///
    /// # Errors
    ///
    /// When the file isn't a PDF, needs a password that was missing or wrong, can't be read, or is damaged.
    fn open(&self, path: &Path, password: Option<&str>) -> Result<Box<dyn Document>, OpenError>;
}

/// Windows.Data.Pdf: the renderer Edge uses, built into Windows.
pub struct WindowsPdf;

/// `ERROR_WRONG_PASSWORD` as an HRESULT: what Windows answers when a PDF needs a password, or the one tried is wrong.
const WRONG_PASSWORD: i32 = 0x8007_052Bu32.cast_signed();

impl PdfEngine for WindowsPdf {
    fn open(&self, path: &Path, password: Option<&str>) -> Result<Box<dyn Document>, OpenError> {
        glint_win::com::mta();
        match looks_like_pdf(path) {
            Ok(true) => {}
            Ok(false) => return Err(OpenError::NotPdf),
            Err(e) => return Err(OpenError::Unreadable(e)),
        }
        let opened = (|| -> windows::core::Result<PdfDocument> {
            let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
            match password {
                Some(password) => PdfDocument::LoadFromFileWithPasswordAsync(&file, &HSTRING::from(password))?.join(),
                None => PdfDocument::LoadFromFileAsync(&file)?.join(),
            }
        })();
        match opened {
            Ok(document) => Ok(Box::new(WindowsDocument {
                document,
                renderer: None,
            })),
            Err(e) if e.code().0 == WRONG_PASSWORD => Err(OpenError::Password {
                wrong: password.is_some(),
            }),
            Err(_) => Err(OpenError::Damaged),
        }
    }
}

/// Whether the first kilobyte holds `%PDF-` (the header may follow some junk, within that).
///
/// # Errors
///
/// When `path` can't be opened or read.
fn looks_like_pdf(path: &Path) -> std::io::Result<bool> {
    use std::io::Read;
    let mut head = Vec::with_capacity(1024);
    std::fs::File::open(path)?.take(1024).read_to_end(&mut head)?;
    Ok(head.windows(5).any(|w| w == b"%PDF-"))
}

struct WindowsDocument {
    document: PdfDocument,
    /// What draws its pages, made for the first of them.
    renderer: Option<PageRenderer>,
}

impl WindowsDocument {
    /// Page `page` of the document.
    ///
    /// # Errors
    ///
    /// When the document has no such page, or Windows can't read it.
    fn page(&self, page: usize) -> windows::core::Result<PdfPage> {
        // No document has a page of the number that stands for those past `u32`.
        self.document.GetPage(u32::try_from(page).unwrap_or(u32::MAX))
    }
}

impl Document for WindowsDocument {
    fn page_count(&self) -> usize {
        self.document.PageCount().map_or(0, |n| n as usize)
    }

    fn page_size(&mut self, page: usize) -> Option<PageSize> {
        let size = self.page(page).ok()?.Size().ok()?;
        Some(PageSize {
            width: size.Width,
            height: size.Height,
        })
    }

    fn render(&mut self, page: usize, width: u32, height: u32) -> Result<Bitmap, PageError> {
        let page = self.page(page).map_err(|error| PageError::Open(error.into()))?;
        let mut renderer = match self.renderer.take() {
            Some(renderer) => renderer,
            None => PageRenderer::new()?,
        };
        let bgra = renderer.draw(&page, width, height)?;
        // Kept only once it has drawn: one that failed may be of no more use, and a page asked for again gets a new one.
        self.renderer = Some(renderer);
        Ok(Bitmap { width, height, bgra })
    }
}

/// A page wanted, and the pixel size to draw it at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Want {
    pub page: usize,
    pub width: u32,
    pub height: u32,
}

/// What the thread is to do, until it gets to it.
#[derive(Default)]
struct Queue {
    /// The pages to draw for the screen, most wanted first. A newer list takes the place of the one before, so a fast
    /// scroll skips what it passed.
    pages: VecDeque<Want>,
    /// The pages to draw for the words in them to be recognized, in the order they were asked for, and where the
    /// pictures go.
    pictures: VecDeque<(usize, Sender<Bitmap>)>,
    /// The view or the thread has let go of the other.
    closed: bool,
}

/// What the thread does next.
enum Order {
    /// Draws a page for the screen.
    Page(Want),
    /// Reads the sizes of the next pages.
    Sizes,
    /// Draws a page for its words to be recognized.
    Picture(usize, Sender<Bitmap>),
}

/// The queue between the view and the thread.
#[derive(Default)]
struct Orders {
    queue: Mutex<Queue>,
    changed: Condvar,
}

impl Orders {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut Queue)) {
        change(&mut self.queue());
        self.changed.notify_one();
    }

    /// The next order, waited for while there is none: what is on screen comes first, and the sizes, if some are left,
    /// before a picture to recognize words in. None once the view has let go.
    fn next(&self, sizes_left: bool) -> Option<Order> {
        let mut queue = self.queue();
        loop {
            if queue.closed {
                return None;
            }
            if let Some(want) = queue.pages.pop_front() {
                return Some(Order::Page(want));
            }
            if sizes_left {
                return Some(Order::Sizes);
            }
            if let Some((page, answer)) = queue.pictures.pop_front() {
                return Some(Order::Picture(page, answer));
            }
            queue = self.changed.wait(queue).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// What the worker says.
pub(super) enum Reply {
    Opened {
        pages: usize,
        first: PageSize,
    },
    Failed(OpenError),
    /// The sizes of pages `from..`.
    Sizes {
        from: usize,
        sizes: Vec<PageSize>,
    },
    Page {
        want: Want,
        image: Result<Arc<RenderImage>, PageError>,
    },
}

/// An end of the talk between the view and the drawing thread, which have one each. When either lets go of its own,
/// nothing more is drawn.
pub(super) struct Session(Arc<Orders>);

impl Drop for Session {
    fn drop(&mut self) {
        // Whoever waits for a picture hears that none will come.
        self.0.change(|queue| {
            *queue = Queue {
                closed: true,
                ..Queue::default()
            };
        });
    }
}

impl Session {
    pub(super) fn start(
        engine: Arc<dyn PdfEngine>,
        path: PathBuf,
        password: Option<Secret>,
    ) -> (Session, Receiver<Reply>) {
        let orders = Arc::new(Orders::default());
        // Each drawn page is some megabytes, so the thread waits for the view to take them.
        let (reply, replies) = async_channel::bounded(2);
        let session = Session(orders.clone());
        // If the thread can't start, `replies` closes unanswered: the view says the PDF can't be read.
        let started = std::thread::Builder::new().name("glint-pdf".into()).spawn(move || {
            work(engine.as_ref(), &path, password, &session, &reply);
        });
        if let Err(error) = started {
            glint_core::crash::note(format_args!("couldn't start the PDF reader's thread: {error}"));
        }
        (Session(orders), replies)
    }

    pub(super) fn want(&self, list: Vec<Want>) {
        self.0.change(|queue| queue.pages = list.into());
    }

    pub(super) fn pictures(&self) -> Pictures {
        Pictures(self.0.clone())
    }
}

/// The way to pages drawn large enough to recognize the words in them.
#[derive(Clone)]
pub(super) struct Pictures(Arc<Orders>);

impl Pictures {
    /// Page `page`, drawn after the ones for the screen. None when it can't be.
    pub(super) async fn of(&self, page: usize) -> Option<Bitmap> {
        let (sender, picture) = async_channel::bounded(1);
        self.0.change(|queue| {
            if !queue.closed {
                queue.pictures.push_back((page, sender));
            }
        });
        picture.recv().await.ok()
    }
}

/// The worker: opens the PDF, tells how many pages and how big, reads the other pages' sizes between orders, and draws
/// what is wanted. Ends when the view lets go of its session.
fn work(engine: &dyn PdfEngine, path: &Path, password: Option<Secret>, session: &Session, replies: &Sender<Reply>) {
    let mut document = match open(engine, path, password) {
        Ok(document) => document,
        Err(e) => {
            // A view that let go of the session meanwhile has no one to tell.
            unheard(replies.send_blocking(Reply::Failed(e)), Unheard::Left);
            return;
        }
    };
    let count = document.page_count();
    if count > MAX_PAGES {
        unheard(
            replies.send_blocking(Reply::Failed(OpenError::TooManyPages)),
            Unheard::Left,
        );
        return;
    }
    let first = if count > 0 { size_of(document.as_mut(), 0) } else { None }.unwrap_or(LETTER);
    if replies.send_blocking(Reply::Opened { pages: count, first }).is_err() {
        return;
    }
    let mut next_size = 1;
    while let Some(order) = session.0.next(next_size < count) {
        let reply = match order {
            Order::Page(want) => {
                let image = document
                    .render(want.page, want.width, want.height)
                    .and_then(|bitmap| image_of(bitmap).ok_or(PageError::Size));
                Reply::Page { want, image }
            }
            Order::Sizes => {
                let (started, from) = (Instant::now(), next_size);
                let mut sizes = Vec::new();
                while next_size < count && sizes.len() < 2048 && started.elapsed() < SIZE_BATCH {
                    sizes.push(size_of(document.as_mut(), next_size).unwrap_or(first));
                    next_size += 1;
                }
                Reply::Sizes { from, sizes }
            }
            Order::Picture(page, sender) => {
                // Not for a search that was given up meanwhile. A page that can't be drawn sends nothing: the view says
                // on the page itself that it can't be.
                if !sender.is_closed() {
                    let (width, height) = readable_size(size_of(document.as_mut(), page).unwrap_or(first));
                    if let Ok(picture) = document.render(page, width, height) {
                        unheard(sender.send_blocking(picture), Unheard::Left);
                    }
                }
                continue;
            }
        };
        if replies.send_blocking(reply).is_err() {
            return;
        }
    }
}

/// Opens the PDF at `path`. Its password is decrypted for no longer than that.
///
/// # Errors
///
/// As [`PdfEngine::open`], and when Windows can't decrypt the password.
fn open(engine: &dyn PdfEngine, path: &Path, password: Option<Secret>) -> Result<Box<dyn Document>, OpenError> {
    let password = password.map(|password| password.reveal()).transpose();
    let password = password.map_err(|error| OpenError::Unreadable(windows::core::Error::from(error).into()))?;
    engine.open(path, password.as_deref())
}

/// Page `page`'s size as it is laid out with, if it can be told.
fn size_of(document: &mut dyn Document, page: usize) -> Option<PageSize> {
    document.page_size(page).and_then(PageSize::sane)
}

/// The pixels to draw a page of this size at for its words to be recognized: 300 to the inch, as paper is scanned, and
/// no more a side than Windows takes.
pub(super) fn readable_size(size: PageSize) -> (u32, u32) {
    let most = nearest_f32(LONGEST_SIDE) / size.width.max(size.height);
    device_size(size.width, size.height, most.min(300. / 96.))
}

/// A drawn page as GPUI's picture type (no copy: the pixels are the picture's).
fn image_of(bitmap: Bitmap) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(bitmap.width, bitmap.height, bitmap.bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}
