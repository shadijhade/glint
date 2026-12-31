//! Where the preview gets what takes work: glint-core in the app, fakes in tests.
//!
//! Every method returns a future the view awaits in a GPUI task (as the explorer's `Source` does), so the UI
//! thread never waits. [`Sources::core`] runs them on core's runtime through [`on_core`]. The last field,
//! [`Native`], is the preview host (Windows' own preview handlers, `platform::preview_host`), behind the same
//! seam so a test can see what the pane asked of it. Where glint-core or the preview host takes a path as text,
//! the path is turned into text here.

use super::on_core::{self, TaskError};
use crate::components::menus::{self, MenuEvent};
use crate::components::settings::{Backend, CoreBackend};
use crate::core_bridge;
use crate::platform::preview_host::{self, Event, Options, PreviewError, Token};
use glint_core::archive::{self, ExtractPurpose};
use glint_core::doctext::{self, Reading};
use glint_core::fsx::TextPreview as TextRead;
use glint_core::metafile;
use glint_core::postscript;
use glint_core::shell::{self, QuarterTurn};
use glint_model::entries::{FileEntry, is_off_disk};
use glint_model::page_text::PageText;
use glint_model::paths::into_text;
use gpui_kit::{App, Bounds, Global, Pixels, Window};
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;

/// A future the view awaits on the UI thread (so it needn't be `Send`).
pub type Fut<T> = Pin<Box<dyn Future<Output = T>>>;

/// One thing asked of the outside world about a path.
pub type Ask<T> = Rc<dyn Fn(&Path) -> Fut<T>>;

/// How much of a file is read to show it as text.
pub const TEXT_BYTES: usize = 256 * 1024;

/// The start of a file as text: the path, how many bytes of it, and the encoding to read it as (`None`: as detected).
pub type TextFn = Rc<dyn Fn(&Path, usize, Option<String>) -> Fut<Result<TextRead, Unread>>>;

/// Windows' thumbnail of a picture, as core answers: the path, its date and its size.
pub type ThumbFn = Rc<dyn Fn(&Path, i64, u64) -> Fut<Result<glint_core::thumbs::Thumbnail, ThumbnailError>>>;

/// Windows' codecs, which read pictures the preview can't decode itself. An AVIF is read by the core, and by them only
/// when that fails. Both are work for a background thread.
#[derive(Clone)]
pub struct Codecs {
    /// How many pixels the picture at a path has each way.
    pub size: CodecFn<(u32, u32)>,
    /// The picture at a path, with all the pixels they give.
    pub read: CodecFn<shell::Decoded>,
}

/// One thing that Windows' codecs say of the picture at a path.
pub type CodecFn<T> = Arc<dyn Fn(&Path) -> Result<T, shell::Error> + Send + Sync>;

/// Why something [`Drawable`] can't be drawn.
#[derive(Debug, thiserror::Error)]
pub enum NotDrawn {
    /// It is an EPS drawing, which stet draws.
    #[error(transparent)]
    Eps(#[from] postscript::Error),
    /// It is a metafile, which a process of Glint's draws.
    #[error(transparent)]
    Metafile(#[from] metafile::Error),
}

impl NotDrawn {
    /// Nobody waits for the drawing any more.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        matches!(
            self,
            Self::Eps(postscript::Error::Stopped) | Self::Metafile(metafile::Error::Stopped)
        )
    }
}

/// What can be drawn at any size by another process: an EPS drawing, by stet in the app, or a metafile.
pub trait Drawable: Send {
    /// How wide and high it is, in points: 72 of them are an inch.
    fn size(&self) -> (f64, f64);

    /// It with `scale` pixels to each of its points. This waits for what draws it, for as long as `waited_for` says that
    /// somebody waits for the drawing.
    ///
    /// # Errors
    ///
    /// When it can't be drawn, or was stopped.
    fn drawn(&self, scale: f64, waited_for: &dyn Fn() -> bool) -> Result<glint_core::thumbs::Pixels, NotDrawn>;

    /// The small picture of it that there may be without drawing it.
    fn small(&self) -> Option<glint_core::thumbs::Pixels>;
}

impl Drawable for postscript::Drawing {
    fn size(&self) -> (f64, f64) {
        self.size()
    }

    fn drawn(&self, scale: f64, waited_for: &dyn Fn() -> bool) -> Result<glint_core::thumbs::Pixels, NotDrawn> {
        Ok(self.drawn(scale, postscript::Limits::PREVIEW, waited_for)?)
    }

    fn small(&self) -> Option<glint_core::thumbs::Pixels> {
        self.small()
    }
}

impl Drawable for metafile::Drawing {
    fn size(&self) -> (f64, f64) {
        self.size()
    }

    fn drawn(&self, scale: f64, waited_for: &dyn Fn() -> bool) -> Result<glint_core::thumbs::Pixels, NotDrawn> {
        Ok(self.drawn(scale, waited_for)?)
    }

    fn small(&self) -> Option<glint_core::thumbs::Pixels> {
        self.small()
    }
}

/// The EPS drawing at a path, or None without stet to draw it. It looks for both, which is work for a background thread.
pub type DrawingFn = Arc<dyn Fn(&Path) -> io::Result<Option<Box<dyn Drawable>>> + Send + Sync>;

/// The metafile at a path, or None when what is there is none, for as long as somebody waits for it. This is work for a
/// background thread.
pub type MetafileFn =
    Arc<dyn Fn(&Path, &dyn Fn() -> bool) -> Result<Option<Box<dyn Drawable>>, metafile::Error> + Send + Sync>;

/// `preview_host::show`: the window, the box's bounds, the file, and what else the preview depends on.
pub type ShowFn = Rc<
    dyn Fn(
        &Window,
        Option<Bounds<Pixels>>,
        &Path,
        Options,
    ) -> Result<(Token, async_channel::Receiver<Event>), PreviewError>,
>;

/// Takes Windows' "downloaded from the internet" mark off a file, as the menus' Unblock does.
pub type UnblockFn = Rc<dyn Fn(&Path, &mut App)>;

/// Why a file couldn't be read to show what is written in it.
#[derive(Debug, thiserror::Error)]
pub enum Unread {
    #[error(transparent)]
    Task(#[from] TaskError),
    /// Its start couldn't be read as text.
    #[error(transparent)]
    Read(#[from] glint_core::fsx::Error),
    /// It couldn't be copied out of the archive it is in.
    #[error(transparent)]
    Copy(#[from] ArchiveError),
    /// It couldn't be read as a document.
    #[error(transparent)]
    Document(#[from] doctext::Error),
}

impl Unread {
    /// Its archive wants a password: none yet, or the one given doesn't open it.
    #[must_use]
    pub fn wants_password(&self) -> bool {
        match self {
            Unread::Read(error) => error.wants_password(),
            Unread::Copy(error) => error.wants_password(),
            Unread::Document(_) | Unread::Task(_) => false,
        }
    }
}

/// Why what is inside a folder wasn't counted.
#[derive(Debug, thiserror::Error)]
pub enum CountError {
    #[error(transparent)]
    Task(#[from] TaskError),
    /// The folder couldn't be listed.
    #[error("{}", .0.message)]
    List(glint_core::fsx::ListError),
}

/// Why an archive's list of entries wasn't read, or a file in it wasn't copied out.
#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    #[error(transparent)]
    Task(#[from] TaskError),
    #[error(transparent)]
    Archive(#[from] archive::Error),
}

impl ArchiveError {
    /// The archive wants a password: none yet, or the one given doesn't open it.
    #[must_use]
    pub fn wants_password(&self) -> bool {
        matches!(self, Self::Archive(archive::Error::Failure(failure)) if failure.wants_password())
    }
}

/// Why Windows gave no thumbnail of a picture.
#[derive(Debug, thiserror::Error)]
pub enum ThumbnailError {
    #[error(transparent)]
    Task(#[from] TaskError),
    /// Glint's engine, which keeps the thumbnails, isn't started.
    #[error("Glint's engine isn't up")]
    NoEngine,
    #[error(transparent)]
    Thumbs(#[from] glint_core::thumbs::Error),
}

/// Why a picture wasn't turned, made the desktop background or copied.
#[derive(Debug, thiserror::Error)]
pub enum PictureError {
    #[error(transparent)]
    Task(#[from] TaskError),
    #[error(transparent)]
    Shell(#[from] shell::Error),
}

/// Why Windows' OCR gave no text.
#[derive(Debug, thiserror::Error)]
pub enum OcrError {
    #[error(transparent)]
    Task(#[from] TaskError),
    #[error(transparent)]
    Ocr(#[from] glint_core::ocr::Error),
}

/// What is directly inside a folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub folders: usize,
    pub files: usize,
    /// The files' sizes added up.
    pub bytes: u64,
}

/// What an archive holds, from its list of entries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArchiveFacts {
    /// "ZIP", "7z"…
    pub format: String,
    pub packed: u64,
    /// `None` for a big compressed tar, which keeps no list: it is read when opened, not on selection.
    pub entries: Option<usize>,
    pub unpacked: Option<u64>,
}

/// A photo's, video's or song's details (`MediaDetails`): label and value, in the order shown, the label in
/// English ("Camera", [`glint_core::media::PLACE`]), translated where it's shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Media {
    pub rows: Vec<(&'static str, String)>,
    /// Latitude and longitude, where it was taken.
    pub place: Option<[f64; 2]>,
    /// How many pixels a picture or a video has each way, as it shows.
    pub pixels: Option<(u32, u32)>,
}

/// The preview host (Windows' preview handlers in an owned pop-up over the pane), as the views call it.
#[derive(Clone)]
pub struct Native {
    /// `preview_host::show`.
    pub show: ShowFn,
    /// `preview_host::set_rect`.
    pub set_rect: Rc<dyn Fn(Token, Bounds<Pixels>)>,
    /// `preview_host::hide`.
    pub hide: Rc<dyn Fn(Token)>,
    /// `preview_host::reveal`.
    pub reveal: Rc<dyn Fn(Token)>,
    /// `preview_host::unload`.
    pub unload: Rc<dyn Fn(Token)>,
}

impl Native {
    /// `platform::preview_host` itself.
    pub fn host() -> Self {
        Native {
            show: Rc::new(preview_host::show),
            set_rect: Rc::new(preview_host::set_rect),
            hide: Rc::new(preview_host::hide),
            reveal: Rc::new(preview_host::reveal),
            unload: Rc::new(preview_host::unload),
        }
    }
}

/// Everything the preview asks of the outside world.
#[derive(Clone)]
pub struct Sources {
    /// The start of a file as text, [`TEXT_BYTES`] of it, or that it isn't text.
    pub text: TextFn,
    /// A document as Markdown, one of those in [`doctext::READABLE`].
    pub document: Ask<Result<Reading, Unread>>,
    /// What is directly inside a folder.
    pub counts: Ask<Result<Counts, CountError>>,
    /// A file in an archive or on a phone, copied out to a temp file to be shown: its path.
    pub extract: Ask<Result<PathBuf, ArchiveError>>,
    /// What an archive holds.
    pub archive: Ask<Result<ArchiveFacts, ArchiveError>>,
    /// A photo's, video's or song's details; `None` for other files or when it says nothing.
    pub media: Ask<Option<Media>>,
    /// Windows' own thumbnail of a picture the preview can't decode itself, large: core's answer (the 8-byte
    /// header, then a BMP). Arguments: the path, its date and size.
    pub thumbnail: ThumbFn,
    /// What reads all of such a picture.
    pub codecs: Codecs,
    /// An EPS drawing, where there is something to draw it.
    pub drawing: DrawingFn,
    /// A metafile.
    pub metafile: MetafileFn,
    /// What installs the tools that a preview needs; `None` without core.
    pub tools: Option<Arc<dyn Backend>>,
    /// Why a file in an archive can't be read, as the archive says (a missing volume, a method Glint lacks…).
    pub why_locked: Ask<Option<glint_core::fsx::Error>>,
    /// Turns a picture a quarter clockwise, in place.
    pub rotate: Ask<Result<(), PictureError>>,
    /// Sets a picture as the desktop background.
    pub wallpaper: Ask<Result<(), PictureError>>,
    /// Puts a picture on the clipboard, as a picture.
    pub copy: Ask<Result<(), PictureError>>,
    /// The text in a picture, read by Windows' OCR, and where it is.
    pub ocr: Ask<Result<PageText, OcrError>>,
    /// Unblocks a file Windows' previewers refused as downloaded from the internet.
    pub unblock: UnblockFn,
    /// Windows' preview handlers.
    pub native: Native,
}

impl Sources {
    /// glint-core and the real preview host.
    pub fn core(cx: &App) -> Self {
        let app = cx.try_global::<core_bridge::Core>().map(|core| core.app.clone());
        let tools = app.clone().map(CoreBackend::new);
        Sources {
            text: Rc::new(|path, bytes, encoding| {
                Box::pin(on_core::try_run(glint_core::fsx::read_text_preview(
                    into_text(path),
                    bytes,
                    encoding,
                )))
            }),
            document: Rc::new(read_converted),
            counts: Rc::new(count_folder),
            extract: Rc::new(|path| {
                let running = on_core::try_run::<_, _, ArchiveError>(archive::archive_extract(
                    into_text(path),
                    ExtractPurpose::Preview,
                ));
                Box::pin(async move { running.await.map(PathBuf::from) })
            }),
            archive: Rc::new(peek_archive),
            media: Rc::new(read_media),
            thumbnail: Rc::new(move |path, modified, bytes| {
                let path = into_text(path);
                let app = app.clone();
                Box::pin(on_core::try_run(async move {
                    use glint_core::host::Manager as _;
                    let core = app.ok_or(ThumbnailError::NoEngine)?;
                    let state = core.state::<glint_core::thumbs::Thumbs>();
                    let ask = glint_core::thumbs::Ask {
                        path,
                        size: 1600,
                        modified,
                        bytes,
                        cached_only: false,
                        lane: "preview".to_string(),
                        seq: 0,
                        early: None,
                    };
                    Ok::<_, ThumbnailError>(glint_core::thumbs::thumbnail(state, ask).await?)
                }))
            }),
            codecs: Codecs {
                size: Arc::new(shell::decoded_size),
                read: Arc::new(shell::decoded),
            },
            drawing: Arc::new(|path| {
                if !postscript::is_installed() {
                    return Ok(None);
                }
                Ok(Some(Box::new(postscript::Drawing::open(path)?)))
            }),
            metafile: Arc::new(|path, waited_for| {
                let drawing = metafile::Drawing::open(path, waited_for)?;
                Ok(drawing.map(|drawing| Box::new(drawing) as Box<dyn Drawable>))
            }),
            tools: tools.map(|tools| Arc::new(tools) as Arc<dyn Backend>),
            why_locked: Rc::new(|path| {
                let running = on_core::run(glint_core::fsx::read_text_preview(into_text(path), 1, None));
                Box::pin(async move {
                    match running.await {
                        Ok(Err(error)) => Some(error),
                        Ok(Ok(_)) => None,
                        Err(error) => {
                            glint_core::crash::note(format_args!(
                                "couldn't ask why a file in an archive can't be read: {error}"
                            ));
                            None
                        }
                    }
                })
            }),
            rotate: Rc::new(|path| {
                Box::pin(on_core::try_run(shell::rotate_image(
                    path.to_path_buf(),
                    QuarterTurn::Clockwise,
                )))
            }),
            wallpaper: Rc::new(|path| Box::pin(on_core::try_run(shell::set_desktop_wallpaper(path.to_path_buf())))),
            copy: Rc::new(|path| Box::pin(on_core::try_run(shell::clipboard_set_picture(path.to_path_buf())))),
            ocr: Rc::new(|path| Box::pin(on_core::try_run(glint_core::ocr::ocr_text(path.to_path_buf())))),
            unblock: Rc::new(|path, cx| {
                menus::run(
                    MenuEvent::Unblock {
                        paths: [path.to_path_buf()].into(),
                    },
                    cx,
                );
            }),
            native: Native::host(),
        }
    }

    /// The file of `entry` on this PC's disk: its own, or the copy made of one in an archive or on a phone.
    pub fn file_of(&self, entry: &FileEntry) -> Fut<Result<PathBuf, ArchiveError>> {
        if is_off_disk(entry) {
            return (self.extract)(&entry.path);
        }
        let path = entry.path.clone();
        Box::pin(async move { Ok(path) })
    }
}

/// A document as Markdown, read until the future is dropped.
fn read_converted(path: &Path) -> Fut<Result<Reading, Unread>> {
    // It goes with the future, which tells the reading that nobody waits for it any more.
    let waiting = Arc::new(());
    let waited_for = Arc::downgrade(&waiting);
    let running = on_core::try_run(doctext::read_markdown(path.to_path_buf(), move || {
        waited_for.strong_count() > 0
    }));
    Box::pin(async move {
        let read = running.await;
        drop(waiting);
        read
    })
}

/// What is directly inside a folder.
fn count_folder(path: &Path) -> Fut<Result<Counts, CountError>> {
    let path = into_text(path);
    Box::pin(on_core::try_run(async move {
        // A folder on disk is counted as it's read; anything else is listed, then counted.
        let counted = match glint_core::fsx::count_dir(path.clone())
            .await
            .map_err(TaskError::from)?
        {
            Some(counted) => counted,
            None => glint_core::fsx::list_folder(path, |listing| {
                let (glint_core::fsx::Listing::Folder { entries, .. }
                | glint_core::fsx::Listing::Items { entries, .. }) = listing;
                let mut counts = glint_core::fsx::DirCounts::default();
                for entry in &entries {
                    counts.add(entry.dir, entry.size);
                }
                counts
            })
            .await
            .map_err(CountError::List)?,
        };
        Ok::<_, CountError>(Counts {
            folders: counted.folders,
            files: counted.files,
            bytes: counted.bytes,
        })
    }))
}

/// What an archive holds, from its list of entries.
fn peek_archive(path: &Path) -> Fut<Result<ArchiveFacts, ArchiveError>> {
    let running = on_core::try_run::<_, _, ArchiveError>(archive::archive_peek(into_text(path)));
    Box::pin(async move {
        let peek = running.await?;
        Ok(ArchiveFacts {
            format: peek.format.to_string(),
            packed: peek.packed,
            entries: peek.entries.and_then(|n| usize::try_from(n).ok()),
            unpacked: peek.unpacked,
        })
    })
}

/// A photo's, video's or song's details.
fn read_media(path: &Path) -> Fut<Option<Media>> {
    let running = on_core::try_run::<_, _, TaskError>(glint_core::media::media_details(path.to_path_buf()));
    Box::pin(async move {
        let details = running.await.unwrap_or_else(|error| {
            glint_core::crash::note(format_args!("couldn't read a file's details: {error}"));
            None
        })?;
        Some(Media {
            rows: details.rows,
            place: details.place,
            pixels: details.width.zip(details.height),
        })
    })
}

/// The sources in use, in a GPUI global: [`sources`] reads them.
struct Shared(Sources);

impl Global for Shared {}

/// Sets the sources the preview uses (tests; the app uses [`Sources::core`] without this).
pub fn init_with(cx: &mut App, sources: Sources) {
    cx.set_global(Shared(sources));
}

/// The sources in use: glint-core's unless [`init_with`] set others.
pub fn sources(cx: &mut App) -> Sources {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    let core = Sources::core(cx);
    init_with(cx, core);
    cx.global::<Shared>().0.clone()
}

/// The first `bytes` of the file at `path` as text, in `encoding` (`None`: as detected), made into what is shown by
/// `ready`. Both the reading and the making are done off the UI thread.
pub fn read_text<T: Send + 'static>(
    path: &Path,
    bytes: usize,
    encoding: Option<String>,
    ready: impl FnOnce(TextRead) -> T + Send + 'static,
    cx: &mut App,
) -> Fut<Result<T, Unread>> {
    let reading = (sources(cx).text)(path, bytes, encoding);
    let background = cx.background_executor().clone();
    Box::pin(async move {
        let read = reading.await?;
        Ok(background.spawn(async move { ready(read) }).await)
    })
}

/// The document in `entry`'s file as Markdown, made into what is shown by `ready`, which gets the file it is in too:
/// the copy made of one in an archive. The UI thread does none of it.
pub fn read_document<T: Send + 'static>(
    entry: &FileEntry,
    ready: impl FnOnce(PathBuf, Reading) -> T + Send + 'static,
    cx: &mut App,
) -> Fut<Result<T, Unread>> {
    let sources = sources(cx);
    let file = sources.file_of(entry);
    let background = cx.background_executor().clone();
    Box::pin(async move {
        let file = file.await?;
        let reading = (sources.document)(&file).await?;
        Ok(background.spawn(async move { ready(file, reading) }).await)
    })
}

/// Texts that aren't on the disk, for tests.
#[cfg(test)]
pub mod fake {
    use super::{App, Path, PathBuf, Rc, TextRead, Unread, init_with, sources};
    use std::cell::RefCell;

    /// Each text asked for: its path, and the encoding to read it in.
    pub type Asked = Rc<RefCell<Vec<(PathBuf, Option<String>)>>>;

    /// Reads every text as `answer`, made afresh for each read since errors aren't `Clone`.
    pub fn texts(cx: &mut App, answer: impl Fn() -> Result<TextRead, Unread> + 'static) -> Asked {
        texts_of(cx, move |_, _| answer())
    }

    /// Reads every text as `answer` says for the bytes asked for and the encoding, if one is.
    pub fn texts_of(cx: &mut App, answer: impl Fn(usize, Option<&str>) -> Result<TextRead, Unread> + 'static) -> Asked {
        let asked = Asked::default();
        let log = asked.clone();
        let mut fake = sources(cx);
        fake.text = Rc::new(move |path: &Path, bytes, encoding: Option<String>| {
            let answer = answer(bytes, encoding.as_deref());
            log.borrow_mut().push((path.to_path_buf(), encoding));
            Box::pin(async move { answer })
        });
        init_with(cx, fake);
        asked
    }

    /// Holds every read asked for from now on until the returned sender is closed: a read under way is then a state a
    /// test can look at for as long as it likes.
    pub fn hold_texts(cx: &mut App) -> async_channel::Sender<()> {
        let (release, released) = async_channel::bounded::<()>(1);
        let mut held = sources(cx);
        let text = held.text.clone();
        held.text = Rc::new(move |path: &Path, bytes, encoding| {
            let (read, released) = (text(path, bytes, encoding), released.clone());
            Box::pin(async move {
                // Nothing is ever sent: the wait ends when the channel closes.
                released.recv().await.ok();
                read.await
            })
        });
        init_with(cx, held);
        release
    }
}
