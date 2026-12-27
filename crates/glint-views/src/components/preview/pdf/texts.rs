//! What is written on a PDF's pages. A thread of its own reads it out of the file, a page at a time, as the pages are
//! asked for. A page that the file has no text for, as one that was scanned, is drawn, and Windows recognizes the words
//! in the picture.

use super::worker::{Bitmap, Pictures};
use crate::unheard::{Unheard, unheard};
use async_channel::{Receiver, Sender};
use glint_core::doctext::{PdfPages, WorkerError};
use glint_core::ocr;
use glint_model::page_text::PageText;
use glint_win::security::secret::Secret;
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// How many bytes of text are kept: that of some ten thousand full pages.
const MOST: usize = 256 << 20;

/// Where the text of PDFs comes from: glint-core and Windows' OCR in the app, a fake in tests.
pub trait PdfText: Send + Sync + 'static {
    /// The way to the text of the PDF at `path`, opened with `password` when it needs one. Nothing is read before the
    /// first page is asked for. It is made, and used, on a thread of its own.
    fn pages(&self, path: PathBuf, password: Option<Secret>) -> Box<dyn PageReader>;

    /// The words Windows recognizes in the picture of a page. It blocks: ask in the background.
    ///
    /// # Errors
    ///
    /// When no OCR language is installed, or Windows can't read the picture.
    fn recognize(&self, page: &Bitmap) -> Result<PageText, ocr::Error>;
}

/// Reads the pages of one PDF.
pub trait PageReader {
    /// What is written on page `page` (0 is the first), as the file has it. It blocks until that is read, or until
    /// `goes_on` says no.
    ///
    /// # Errors
    ///
    /// When the file's text can't be read, which then is so for all of its pages, or when it was told to stop.
    fn read(&mut self, page: usize, goes_on: &dyn Fn() -> bool) -> Result<PageText, WorkerError>;
}

/// glint-core's reader, which is a process of its own, and Windows' OCR.
pub struct CoreText;

impl PdfText for CoreText {
    fn pages(&self, path: PathBuf, password: Option<Secret>) -> Box<dyn PageReader> {
        Box::new(PdfPages::new(path, password))
    }

    fn recognize(&self, page: &Bitmap) -> Result<PageText, ocr::Error> {
        ocr::text_in(&page.bgra, page.width, page.height)
    }
}

impl PageReader for PdfPages {
    fn read(&mut self, page: usize, goes_on: &dyn Fn() -> bool) -> Result<PageText, WorkerError> {
        PdfPages::read(self, page, goes_on)
    }
}

/// What is known of a page's text.
#[derive(Clone)]
pub(super) enum Written {
    /// Read from the file, or recognized in the page's picture. It is empty when Windows found no words there.
    Text(Arc<PageText>),
    /// The file has no text for the page, or none that can be read. Its words weren't looked for in its picture yet.
    Bare,
}

impl Written {
    fn bytes(&self) -> usize {
        match self {
            Written::Text(text) => text.bytes(),
            Written::Bare => 0,
        }
    }
}

/// The text of the pages read so far. When there is too much of it, that of the pages farthest from the screen goes.
struct Kept {
    pages: BTreeMap<usize, Written>,
    bytes: usize,
    most: usize,
    /// The pages on screen, which are never let go of.
    in_view: Range<usize>,
}

impl Kept {
    fn new(most: usize) -> Self {
        Kept {
            pages: BTreeMap::new(),
            bytes: 0,
            most,
            in_view: 0..0,
        }
    }

    fn keep(&mut self, page: usize, written: Written) {
        self.bytes += written.bytes();
        let mut gone = self.pages.insert(page, written);
        loop {
            self.bytes -= gone.as_ref().map_or(0, Written::bytes);
            if self.bytes <= self.most {
                return;
            }
            let Some(farthest) = self.farthest() else {
                return;
            };
            gone = self.pages.remove(&farthest);
        }
    }

    /// The page farthest from those on screen: the first or the last there is.
    fn farthest(&self) -> Option<usize> {
        let above = self
            .pages
            .keys()
            .next()
            .map(|&page| (self.in_view.start.saturating_sub(page), page));
        let below = self
            .pages
            .keys()
            .next_back()
            .map(|&page| ((page + 1).saturating_sub(self.in_view.end), page));
        above.max(below).filter(|&(away, _)| away > 0).map(|(_, page)| page)
    }
}

/// A page asked for, and where what the file has of it goes.
struct Ask {
    page: usize,
    answer: Sender<Written>,
}

/// The text of an open PDF's pages. Clones share it.
#[derive(Clone)]
pub(super) struct Texts {
    source: Arc<dyn PdfText>,
    pictures: Pictures,
    asks: Sender<Ask>,
    kept: Arc<Mutex<Kept>>,
}

impl Texts {
    /// The text of the PDF at `path`, which `password` opens when it needs one. `pictures` draws its pages.
    pub(super) fn of(source: Arc<dyn PdfText>, path: PathBuf, password: Option<Secret>, pictures: Pictures) -> Self {
        let kept = Arc::new(Mutex::new(Kept::new(MOST)));
        let (asks, asked) = async_channel::unbounded();
        let started = glint_core::spawn_named("glint-pdf-text", {
            let (source, kept) = (source.clone(), kept.clone());
            move || answer(source.pages(path, password), &asked, &kept)
        });
        // Without it, every page is one the file has no text for.
        if let Err(error) = started {
            glint_core::crash::note(format_args!(
                "couldn't start the thread that reads a PDF's text: {error}"
            ));
        }
        Texts {
            source,
            pictures,
            asks,
            kept,
        }
    }

    /// What is known of page `page` by now.
    pub(super) fn known(&self, page: usize) -> Option<Written> {
        lock(&self.kept).pages.get(&page).cloned()
    }

    /// The text of page `page`, if it is known by now.
    pub(super) fn known_text(&self, page: usize) -> Option<Arc<PageText>> {
        match self.known(page)? {
            Written::Text(text) => Some(text),
            Written::Bare => None,
        }
    }

    /// `pages` are on screen now.
    pub(super) fn look_at(&self, pages: Range<usize>) {
        lock(&self.kept).in_view = pages;
    }

    /// What the file has of page `page`.
    pub(super) async fn written(&self, page: usize) -> Written {
        if let Some(known) = self.known(page) {
            return known;
        }
        let (answer, written) = async_channel::bounded(1);
        // When the thread is gone, `answer` is dropped here, and nothing comes.
        unheard(self.asks.try_send(Ask { page, answer }), Unheard::Covered);
        written.recv().await.unwrap_or(Written::Bare)
    }

    /// The text of page `page`: what the file has, or else what Windows recognizes in its picture. That blocks for a
    /// while: await it in the background.
    ///
    /// # Errors
    ///
    /// When the file has none, and Windows can't look for words in pictures.
    pub(super) async fn read(self, page: usize) -> Result<Arc<PageText>, ocr::Error> {
        if let Written::Text(text) = self.written(page).await {
            return Ok(text);
        }
        // A page that can't be drawn says so itself, and has no words to find.
        let Some(picture) = self.pictures.of(page).await else {
            return Ok(Arc::default());
        };
        let text = Arc::new(self.source.recognize(&picture)?);
        lock(&self.kept).keep(page, Written::Text(text.clone()));
        Ok(text)
    }
}

fn lock(kept: &Mutex<Kept>) -> MutexGuard<'_, Kept> {
    kept.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The thread's work: answers what is asked until no one is left who could ask.
fn answer(reader: Box<dyn PageReader>, asked: &Receiver<Ask>, kept: &Mutex<Kept>) {
    let mut reader = Some(reader);
    while let Ok(Ask { page, answer }) = asked.recv_blocking() {
        // Nobody waits for it any more: the page was scrolled out of view, or the search was given up.
        if answer.is_closed() {
            continue;
        }
        let known = lock(kept).pages.get(&page).cloned();
        let written = known.or_else(|| {
            let read = reader.as_mut().map(|reader| reader.read(page, &|| !answer.is_closed()));
            let written = match read {
                Some(Ok(text)) if !text.is_empty() => Written::Text(Arc::new(text)),
                Some(Err(_)) if answer.is_closed() => return None,
                Some(Err(error)) => {
                    // What is wrong with the file isn't news: its pages are read in their pictures then.
                    if !matches!(error, WorkerError::Unread(_)) {
                        glint_core::crash::note(format_args!("gave up reading the text of a PDF: {error}"));
                    }
                    reader = None;
                    Written::Bare
                }
                Some(Ok(_)) | None => Written::Bare,
            };
            lock(kept).keep(page, written.clone());
            Some(written)
        });
        if let Some(written) = written {
            unheard(answer.send_blocking(written), Unheard::Left);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::page_text::{Glyph, Vector};

    /// A page that says `word`.
    fn saying(word: &str) -> Written {
        let glyph = Glyph::word(word.into(), Vector::new(10., 10.), Vector::new(1., 0.), 50., 10.);
        let text = PageText::read([vec![glyph]], Vector::new(100., 100.));
        assert_eq!(text.as_str(), word);
        Written::Text(Arc::new(text))
    }

    #[test]
    fn the_pages_farthest_from_the_screen_are_let_go_of_first() {
        let page = saying("word").bytes();
        let mut kept = Kept::new(3 * page);
        let pages = |kept: &Kept| kept.pages.keys().copied().collect::<Vec<_>>();
        kept.in_view = 4..6;
        for n in [0, 4, 5, 9] {
            kept.keep(n, saying("word"));
        }
        assert_eq!(
            pages(&kept),
            [0, 4, 5],
            "0 and 9 are both four pages away: the later one goes"
        );
        kept.keep(7, saying("word"));
        assert_eq!((pages(&kept), kept.bytes), (vec![4, 5, 7], 3 * page));
        // What is on screen stays, however much it is.
        kept.in_view = 0..100;
        kept.keep(8, saying("word"));
        assert_eq!((pages(&kept), kept.bytes), (vec![4, 5, 7, 8], 4 * page));
    }

    #[test]
    fn a_page_that_is_read_again_takes_the_place_of_the_one_before() {
        let mut kept = Kept::new(MOST);
        kept.keep(3, Written::Bare);
        assert_eq!(kept.bytes, 0);
        kept.keep(3, saying("word"));
        kept.keep(3, saying("words"));
        assert_eq!((kept.pages.len(), kept.bytes), (1, saying("words").bytes()));
    }
}
