//! The PDF's own thread. Windows' PDF objects are opened and used only there, in the multithreaded apartment. The
//! view sends the pages it wants drawn and hears back the document's page count, the pages' sizes and the drawn pages.
//!
//! The renderer is a trait ([`PdfEngine`], [`Document`]) so tests use a fake. [`WindowsPdf`] is Windows' own.

use super::{LETTER, MAX_PAGES, MAX_SIDE, SIZE_BATCH};
use crate::unheard::{Unheard, unheard};
use gpui_kit::RenderImage;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// A page's size in device-independent pixels (96 to the inch: Windows.Data.Pdf's unit, a point is 4/3 of one).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageSize {
    pub width: f32,
    pub height: f32,
}

impl PageSize {
    /// The size as a page is laid out with: one longer than [`MAX_SIDE`] comes down to it, its proportions kept. None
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
    /// Windows couldn't draw it, or its pixels couldn't be read back.
    #[error(transparent)]
    Windows(#[from] glint_core::shell::WindowsError),
    #[error("the page's pixels didn't fit its size")]
    Size,
}

/// An open PDF. It lives, and is used, only on the thread that opened it (`work`).
pub trait Document {
    /// How many pages it has.
    fn page_count(&self) -> usize;
    /// Page `page`'s size (0 is the first) as the file has it, if it can be told.
    fn page_size(&mut self, page: usize) -> Option<PageSize>;
    /// Page `page` drawn `width` by `height` pixels, on white.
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

/// Where a PDF's text comes from, for Copy text and Find: the text of each page.
pub trait PdfText: Send + Sync + 'static {
    /// One string a page, in order (a page without text is an empty string).
    ///
    /// # Errors
    ///
    /// When the text can't be read out of the file.
    fn pages(&self, path: &Path) -> Result<Vec<String>, glint_core::doctext::WorkerError>;
}

/// glint-core's document reader (pdf-extract in a worker process of its own: a hostile PDF can't take the app down).
pub struct CoreText;

impl PdfText for CoreText {
    fn pages(&self, path: &Path) -> Result<Vec<String>, glint_core::doctext::WorkerError> {
        let lines = glint_core::doctext::read_isolated(path)?;
        Ok(pages_of(&lines))
    }
}

/// The lines of a document ("p. 3", the line) as one string a page. The labels are the reader's.
pub(super) fn pages_of(lines: &[(String, String)]) -> Vec<String> {
    let mut pages: Vec<String> = Vec::new();
    for (label, text) in lines {
        let Some(page) = label
            .strip_prefix("p. ")
            .and_then(|n| n.trim().parse::<usize>().ok())
            .filter(|n| (1..=MAX_PAGES).contains(n))
        else {
            continue;
        };
        if pages.len() < page {
            pages.resize(page, String::new());
        }
        let slot = &mut pages[page - 1];
        if !slot.is_empty() {
            slot.push('\n');
        }
        slot.push_str(text);
    }
    pages
}

/// Windows.Data.Pdf: the renderer Edge uses, built into Windows.
pub struct WindowsPdf;

/// `ERROR_WRONG_PASSWORD` as an HRESULT: what Windows answers when a PDF needs a password, or the one tried is wrong.
const WRONG_PASSWORD: i32 = 0x8007_052Bu32.cast_signed();

impl PdfEngine for WindowsPdf {
    fn open(&self, path: &Path, password: Option<&str>) -> Result<Box<dyn Document>, OpenError> {
        use windows::Data::Pdf::PdfDocument;
        use windows::Storage::StorageFile;
        use windows::core::HSTRING;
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
            Ok(document) => Ok(Box::new(WindowsDocument { document })),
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
    document: windows::Data::Pdf::PdfDocument,
}

impl Document for WindowsDocument {
    fn page_count(&self) -> usize {
        self.document.PageCount().map_or(0, |n| n as usize)
    }

    fn page_size(&mut self, page: usize) -> Option<PageSize> {
        let size = self.document.GetPage(u32::try_from(page).ok()?).ok()?.Size().ok()?;
        Some(PageSize {
            width: size.Width,
            height: size.Height,
        })
    }

    fn render(&mut self, page: usize, width: u32, height: u32) -> Result<Bitmap, PageError> {
        Ok(render_page(&self.document, page, width, height).map_err(glint_core::shell::WindowsError::from)?)
    }
}

/// Page `page` as BGRA pixels: drawn to a BMP in memory (no compression to undo), decoded to a bitmap, copied out.
///
/// # Errors
///
/// When the page doesn't exist, or any step of drawing, decoding or copying it fails (Windows' error).
fn render_page(
    document: &windows::Data::Pdf::PdfDocument,
    page: usize,
    width: u32,
    height: u32,
) -> windows::core::Result<Bitmap> {
    use windows::Data::Pdf::PdfPageRenderOptions;
    use windows::Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapEncoder, BitmapPixelFormat, SoftwareBitmap,
    };
    use windows::Storage::Streams::{Buffer, DataReader, InMemoryRandomAccessStream};
    let page = document.GetPage(
        u32::try_from(page).map_err(|_| windows::core::Error::from(windows::Win32::Foundation::E_INVALIDARG))?,
    )?;
    let options = PdfPageRenderOptions::new()?;
    options.SetDestinationWidth(width.max(1))?;
    options.SetDestinationHeight(height.max(1))?;
    options.SetBackgroundColor(windows::UI::Color {
        A: 255,
        R: 255,
        G: 255,
        B: 255,
    })?;
    options.SetBitmapEncoderId(BitmapEncoder::BmpEncoderId()?)?;
    let stream = InMemoryRandomAccessStream::new()?;
    page.RenderWithOptionsToStreamAsync(&stream, &options)?.join()?;
    stream.Seek(0)?;
    let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
    let bitmap = decoder.GetSoftwareBitmapAsync()?.join()?;
    let bitmap = SoftwareBitmap::ConvertWithAlpha(&bitmap, BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied)?;
    let (width, height) = (
        bitmap.PixelWidth()?.cast_unsigned(),
        bitmap.PixelHeight()?.cast_unsigned(),
    );
    let length = width.saturating_mul(height).saturating_mul(4);
    let buffer = Buffer::Create(length)?;
    bitmap.CopyToBuffer(&buffer)?;
    let mut bgra = vec![0u8; length as usize];
    DataReader::FromBuffer(&buffer)?.ReadBytes(&mut bgra)?;
    Ok(Bitmap { width, height, bgra })
}

/// A page wanted, and the pixel size to draw it at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Want {
    pub page: usize,
    pub width: u32,
    pub height: u32,
}

enum Request {
    /// The pages to draw now, most wanted first: replaces the list from before.
    Want(Vec<Want>),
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

/// The worker and the way to it. Dropping it ends the worker (its channel closes).
pub(super) struct Session {
    requests: async_channel::Sender<Request>,
}

impl Session {
    pub(super) fn start(
        engine: Arc<dyn PdfEngine>,
        path: PathBuf,
        password: Option<String>,
    ) -> (Session, async_channel::Receiver<Reply>) {
        let (requests, wanted) = async_channel::unbounded();
        let (reply, replies) = async_channel::unbounded();
        // If the thread can't start, `replies` closes unanswered: the view says the PDF can't be read.
        let started = std::thread::Builder::new().name("glint-pdf".into()).spawn(move || {
            work(engine.as_ref(), &path, password.as_deref(), &wanted, &reply);
        });
        if let Err(error) = started {
            glint_core::crash::note(format_args!("couldn't start the PDF reader's thread: {error}"));
        }
        (Session { requests }, replies)
    }

    pub(super) fn want(&self, list: Vec<Want>) {
        // The worker has ended only when it couldn't start or couldn't open the PDF, which the view hears from its
        // replies.
        unheard(self.requests.try_send(Request::Want(list)), Unheard::Left);
    }
}

/// The worker: opens the PDF, tells how many pages and how big, reads the other pages' sizes between requests,
/// and draws what is wanted. Ends when the view lets go of the session.
fn work(
    engine: &dyn PdfEngine,
    path: &Path,
    password: Option<&str>,
    wanted: &async_channel::Receiver<Request>,
    replies: &async_channel::Sender<Reply>,
) {
    let mut document = match engine.open(path, password) {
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
    let mut todo: VecDeque<Want> = VecDeque::new();
    loop {
        // The newest list of wanted pages replaces the one before, so a fast scroll skips what it passed.
        loop {
            match wanted.try_recv() {
                Ok(Request::Want(list)) => todo = list.into(),
                Err(async_channel::TryRecvError::Empty) => break,
                Err(async_channel::TryRecvError::Closed) => return,
            }
        }
        if let Some(want) = todo.pop_front() {
            let image = document
                .render(want.page, want.width, want.height)
                .and_then(|bitmap| image_of(bitmap).ok_or(PageError::Size));
            if replies.send_blocking(Reply::Page { want, image }).is_err() {
                return;
            }
            continue;
        }
        if next_size < count {
            let started = Instant::now();
            let from = next_size;
            let mut sizes = Vec::new();
            while next_size < count && sizes.len() < 2048 && started.elapsed() < SIZE_BATCH {
                sizes.push(size_of(document.as_mut(), next_size).unwrap_or(first));
                next_size += 1;
                // A request waiting goes first; the rest of the sizes follow.
                if !wanted.is_empty() {
                    break;
                }
            }
            if replies.send_blocking(Reply::Sizes { from, sizes }).is_err() {
                return;
            }
            continue;
        }
        match wanted.recv_blocking() {
            Ok(Request::Want(list)) => todo = list.into(),
            Err(_) => return,
        }
    }
}

/// Page `page`'s size as it is laid out with, if it can be told.
fn size_of(document: &mut dyn Document, page: usize) -> Option<PageSize> {
    document.page_size(page).and_then(PageSize::sane)
}

/// A drawn page as GPUI's picture type (no copy: the pixels are the picture's).
fn image_of(bitmap: Bitmap) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(bitmap.width, bitmap.height, bitmap.bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}
