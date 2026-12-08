//! Where the preview gets what takes work: glint-core in the app, fakes in tests.
//!
//! Every method returns a future the view awaits in a GPUI task (as the explorer's `Source` does), so the UI
//! thread never waits. [`Sources::core`] runs them on core's runtime through [`on_core`]. The last field,
//! [`Native`], is the preview host (Windows' own preview handlers, `platform::preview_host`), behind the same
//! seam so a test can see what the pane asked of it. Where glint-core or the preview host takes a path as text,
//! the path is turned into text here.

use super::on_core::{self, TaskError};
use crate::components::menus::MenuEvent;
use crate::core_bridge;
use crate::platform::preview_host::{self, Event, PreviewError};
use glint_model::paths::into_text;
use gpui_kit::{App, Bounds, Global, Pixels, Window};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::rc::Rc;

/// A future the view awaits on the UI thread (so it needn't be `Send`).
pub type Fut<T> = Pin<Box<dyn Future<Output = T>>>;

/// One thing asked of the outside world about a path.
pub type Ask<T> = Rc<dyn Fn(&Path) -> Fut<T>>;

/// Windows' thumbnail of a picture, as core answers: the path, its date and its size.
pub type ThumbFn = Rc<dyn Fn(&Path, i64, u64) -> Fut<Result<glint_core::thumbs::Thumbnail, ThumbnailError>>>;

/// `preview_host::show`: the window, the claimant, the pane's bounds, the file, whether the theme is dark.
pub type ShowFn = Rc<
    dyn Fn(&Window, u32, Option<Bounds<Pixels>>, &Path, bool) -> Result<async_channel::Receiver<Event>, PreviewError>,
>;

/// Takes Windows' "downloaded from the internet" mark off a file, as the menus' Unblock does.
pub type UnblockFn = Rc<dyn Fn(&Path, &mut Window, &mut App)>;

/// Why the start of a file couldn't be read.
#[derive(Debug, thiserror::Error)]
pub enum Unread {
    #[error(transparent)]
    Task(#[from] TaskError),
    #[error(transparent)]
    Read(#[from] glint_core::fsx::Error),
}

impl Unread {
    /// Its archive wants a password: none yet, or the one given doesn't open it.
    pub fn wants_password(&self) -> bool {
        matches!(self, Unread::Read(error) if error.wants_password())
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
    Archive(#[from] glint_core::archive::Error),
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

/// Why a picture wasn't turned, or made the desktop background.
#[derive(Debug, thiserror::Error)]
pub enum PictureError {
    #[error(transparent)]
    Task(#[from] TaskError),
    #[error(transparent)]
    Shell(#[from] glint_core::shell::Error),
}

/// Why Windows' OCR gave no lines.
#[derive(Debug, thiserror::Error)]
pub enum OcrError {
    #[error(transparent)]
    Task(#[from] TaskError),
    #[error(transparent)]
    Ocr(#[from] glint_core::ocr::Error),
}

/// What the start of a file says about it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Probe {
    /// Not text: the preview shows Windows' previewer for it, or its bytes.
    pub binary: bool,
    /// Nothing in it (or only blanks, and the whole file was read).
    pub empty: bool,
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
}

/// The preview host (Windows' preview handlers in an owned pop-up over the pane), as the views call it.
#[derive(Clone)]
pub struct Native {
    /// `preview_host::show`.
    pub show: ShowFn,
    /// `preview_host::set_rect`.
    pub set_rect: Rc<dyn Fn(u32, Bounds<Pixels>)>,
    /// `preview_host::hide`.
    pub hide: Rc<dyn Fn(u32)>,
    /// `preview_host::reveal`.
    pub reveal: Rc<dyn Fn(u32)>,
    /// `preview_host::unload`.
    pub unload: Rc<dyn Fn(u32)>,
}

impl Native {
    /// `platform::preview_host` itself.
    pub fn host() -> Self {
        Native {
            show: Rc::new(|window, claimant, bounds, path, dark| {
                preview_host::show(window, claimant, bounds, &into_text(path), dark)
            }),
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
    /// The start of a file, to tell text from bytes.
    pub probe: Ask<Result<Probe, Unread>>,
    /// What is directly inside a folder.
    pub counts: Ask<Result<Counts, CountError>>,
    /// A file in an archive (or on a remote), copied out to a temp file to be shown: its path.
    pub extract: Ask<Result<PathBuf, ArchiveError>>,
    /// What an archive holds.
    pub archive: Ask<Result<ArchiveFacts, ArchiveError>>,
    /// A photo's, video's or song's details; `None` for other files or when it says nothing.
    pub media: Ask<Option<Media>>,
    /// Windows' own thumbnail of a picture the preview can't decode itself, large: core's answer (the 8-byte
    /// header, then a BMP). Arguments: the path, its date and size.
    pub thumbnail: ThumbFn,
    /// Why a file in an archive can't be read, as the archive says (a missing volume, a method Glint lacks…).
    pub why_locked: Ask<Option<glint_core::fsx::Error>>,
    /// Turns a picture a quarter clockwise, in place.
    pub rotate: Ask<Result<(), PictureError>>,
    /// Sets a picture as the desktop background.
    pub wallpaper: Ask<Result<(), PictureError>>,
    /// The text in a picture, read by Windows' OCR, a line each.
    pub ocr: Ask<Result<Vec<String>, OcrError>>,
    /// Shows a file in File Explorer, selected.
    pub reveal: Rc<dyn Fn(&Path)>,
    /// Unblocks a file Windows' previewers refused as downloaded from the internet.
    pub unblock: UnblockFn,
    /// Windows' preview handlers.
    pub native: Native,
}

impl Sources {
    /// glint-core and the real preview host.
    pub fn core(cx: &App) -> Self {
        let app = cx.try_global::<core_bridge::Core>().map(|core| core.app.clone());
        Sources {
            probe: Rc::new(probe_file),
            counts: Rc::new(count_folder),
            extract: Rc::new(|path| {
                let running = on_core::try_run::<_, _, ArchiveError>(glint_core::archive::archive_extract(
                    into_text(path),
                    "preview".to_string(),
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
                        modified: glint_model::num::nearest_f64(modified),
                        bytes: glint_model::num::nearest_f64(bytes),
                        cached_only: false,
                        lane: "preview".to_string(),
                        seq: 0,
                    };
                    Ok::<_, ThumbnailError>(glint_core::thumbs::thumbnail(state, ask).await?)
                }))
            }),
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
                Box::pin(on_core::try_run(glint_core::shell::rotate_image(
                    path.to_path_buf(),
                    true,
                )))
            }),
            wallpaper: Rc::new(|path| {
                Box::pin(on_core::try_run(glint_core::shell::set_desktop_wallpaper(
                    path.to_path_buf(),
                )))
            }),
            ocr: Rc::new(|path| Box::pin(on_core::try_run(glint_core::ocr::ocr_text(path.to_path_buf())))),
            reveal: Rc::new(reveal_in_file_explorer),
            unblock: Rc::new(|path, window, cx| {
                let paths = vec![into_text(path)];
                crate::workspace::run_menu_command(&MenuEvent::Unblock { paths }, window, cx);
            }),
            native: Native::host(),
        }
    }
}

/// The start of a file: whether it is text, and whether it is empty.
fn probe_file(path: &Path) -> Fut<Result<Probe, Unread>> {
    let running = on_core::try_run::<_, _, Unread>(glint_core::fsx::read_text_preview(into_text(path), 4096, None));
    Box::pin(async move {
        let read = running.await?;
        // Blanks alone are "empty" only when that was the whole file.
        let blank = read.text.trim().is_empty() && !read.truncated;
        Ok(Probe {
            binary: read.binary,
            empty: !read.binary && blank,
        })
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
    let running = on_core::try_run::<_, _, ArchiveError>(glint_core::archive::archive_peek(into_text(path)));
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
        })
    })
}

/// Opens File Explorer with `path` selected (`/select,`).
fn reveal_in_file_explorer(path: &Path) {
    let mut select = std::ffi::OsString::from("/select,");
    select.push(path);
    // Explorer is a separate process; starting it waits for nothing, but still not on the UI thread.
    glint_core::named_thread("glint-reveal", move || {
        if let Err(error) = std::process::Command::new("explorer.exe").arg(select).spawn() {
            glint_core::crash::note(format_args!("couldn't start File Explorer: {error}"));
        }
    });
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
