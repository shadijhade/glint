//! The calls into Windows behind thumbnails: the workers' COM apartments, the thumbnail cache, thumbnail handlers and
//! Windows' PDF renderer.

use super::{Outcome, Pixels, from_smaller_size, icon, jpeg, own, reading, straighten_alpha};
use crate::archive::extract;
use crate::{avif, device, ocr, postscript, textenc};
use glint_model::file_types;
use glint_model::num::{nearest_f32, saturating_u32};
use glint_model::paths::into_text;
use glint_win::CallError;
use glint_win::pdf::PageRenderer;
use glint_win::shell::device::is_on_device;
use glint_win::shell::{Making, PictureKind, ShellItem, ThumbnailCache, associations};
use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{E_FAIL, STG_E_FILENOTFOUND};
use windows::Win32::System::Registry::KEY_QUERY_VALUE;
use windows::Win32::UI::Shell::{WTS_E_EXTRACTIONPENDING, WTS_E_EXTRACTIONTIMEDOUT, WTS_E_SURROGATEUNAVAILABLE};
use windows::core::{HRESULT, HSTRING};
use windows_registry::{CURRENT_USER, Type};

/// `E_PENDING`, which the `windows` crate has only among the URL moniker API's (`Win32_System_Com_Urlmon`), which
/// Glint has no other use for.
const E_PENDING: HRESULT = HRESULT(0x8000_000A_u32.cast_signed());
/// Not in the thumbnail cache (`STG_E_FILENOTFOUND`), or being made elsewhere (`WTS_E_EXTRACTIONPENDING`,
/// `E_PENDING`).
const NOT_CACHED: [HRESULT; 3] = [STG_E_FILENOTFOUND, WTS_E_EXTRACTIONPENDING, E_PENDING];
/// Worth trying again later: the handler timed out (`WTS_E_EXTRACTIONTIMEDOUT`) or its surrogate
/// process wasn't there (`WTS_E_SURROGATEUNAVAILABLE`).
const TRANSIENT: [HRESULT; 2] = [WTS_E_EXTRACTIONTIMEDOUT, WTS_E_SURROGATEUNAVAILABLE];
/// Worth trying again too: the handler said that it can't read the file, but only after this long. With several videos
/// asked for at once, by File Explorer too, Windows' process gives some of them up that it makes the next time.
const LONGEST_NO: Duration = Duration::from_secs(2);
/// `IThumbnailProvider`, the key a file type's thumbnail handler is registered under.
const THUMBNAIL_PROVIDER: &str = "{e357fccd-a995-4576-b01f-234630154e96}";
/// `IExtractImage`, the key of the kind of handler there was before, which Windows still asks.
const IMAGE_EXTRACTOR: &str = "{BB2E617C-0920-11d1-9A0B-00C04FC2D6C1}";
/// Windows' own Photo Thumbnail Provider (PhotoMetadataHandler.dll, decoding with WIC): JPEG, GIF,
/// TIFF, WebP, HEIC, camera RAW…
const PHOTO_PROVIDER: &str = "{C7657C4A-9F68-40fa-A4DF-96BC08EB3551}";
/// What Windows' own codecs decode. WebP, HEIC, AVIF and RAW decoders are add-ons (from the Store,
/// or a camera maker or codec pack), so those stay in the isolated process.
const BUILT_IN: [&str; 14] = [
    ".jpg", ".jpeg", ".jpe", ".jfif", ".png", ".gif", ".tif", ".tiff", ".bmp", ".dib", ".ico", ".jxr", ".wdp", ".hdp",
];

/// Each worker thread is a single-threaded COM apartment, as thumbnail handlers expect; the ones
/// that decode files run below normal priority, so the window stays responsive. They wait for work
/// without a message loop, which an apartment can do when nothing calls into it from outside: every
/// object here is made, used and let go on its own thread, COM pumps messages itself during calls
/// out (to the isolated process), and without OLE1 DDE there's no window for broadcasts to reach.
pub(crate) fn init_thread(makes: bool) {
    glint_win::com::sta();
    if makes {
        let _ = glint_win::thread::below_normal_priority();
    }
}

/// Lookups (in the cache only: nothing is made) of a program and of a photo Windows ships, for what
/// the first ones load: the thumbnail cache, and what photos need. The first screenful that is asked
/// for after it comes sooner by what they take, about 45 ms.
pub(crate) fn warm_up() {
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    for file in ["explorer.exe", r"Web\Wallpaper\Windows\img0.jpg"] {
        let _ = cached(Path::new(&format!(r"{windows}\{file}")), 32);
    }
}

/// Lets the first lookup of a run be made with no other beside it. The first one loads what every later one uses (the
/// shell's folders down to the file's, the thumbnail cache, a photo's codec): 50 to 80 ms on one thread, and about
/// 120 ms on each of ten that do it at once. So the others wait for the first, and are then as quick as it made them.
pub(super) struct First {
    /// Set once the first one is through: nothing after it takes the lock.
    pub(super) done: AtomicBool,
    /// Whether the first one is being made.
    running: Mutex<bool>,
    through: Condvar,
}

impl First {
    /// How long the others wait for the first one at the most: it may be about a folder on a network that doesn't
    /// answer.
    pub(super) const LONGEST: Duration = Duration::from_millis(250);

    pub(super) const fn new() -> Self {
        Self {
            done: AtomicBool::new(false),
            running: Mutex::new(false),
            through: Condvar::new(),
        }
    }

    /// Runs `find`: the first one alone, each other one once the first is through or has taken [`First::LONGEST`],
    /// after which none waits for it any more. One that panics leaves the next to be the first.
    pub(super) fn alone<T>(&self, find: impl FnOnce() -> T) -> T {
        /// Tells the ones that wait, however the first one ends.
        struct Through<'a>(&'a First);
        impl Drop for Through<'_> {
            fn drop(&mut self) {
                *self.0.running.lock().unwrap_or_else(PoisonError::into_inner) = false;
                self.0.through.notify_all();
            }
        }
        if self.done.load(Ordering::Acquire) {
            return find();
        }
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        if *running {
            let waited = self
                .through
                .wait_timeout_while(running, Self::LONGEST, |running| *running);
            let (running, gave_up) = waited.unwrap_or_else(PoisonError::into_inner);
            drop(running);
            if gave_up.timed_out() {
                self.done.store(true, Ordering::Release);
            }
            return find();
        }
        if self.done.load(Ordering::Acquire) {
            drop(running);
            return find();
        }
        *running = true;
        drop(running);
        let _through = Through(self);
        let found = find();
        self.done.store(true, Ordering::Release);
        found
    }
}

/// The thumbnail that Windows' cache has of the file at `path` ([`from_shell`]), the first one of a run with no other
/// beside it.
///
/// # Errors
///
/// When Windows can't open the item, or its cache has no thumbnail of it.
fn cached(path: &Path, size: u32) -> Result<Pixels, Failed> {
    /// The first lookup that this process makes.
    static FIRST: First = First::new();
    FIRST.alone(|| from_shell(path, size, true))
}

/// What the file at `path`, on a phone or a camera, is shown by: its type's icon, or the thumbnail that the device has of
/// it, which Windows asks it for. Its contents aren't read.
fn on_device(path: &Path, size: u32, lookup: bool) -> Outcome {
    if let Some(icon) = icon::of_type::outcome(path, size) {
        return icon;
    }
    if lookup {
        return Outcome::NotCached;
    }
    let started = Instant::now();
    match device::thumbnail(path, || from_shell(path, size, false)) {
        Some(Ok(pixels)) => Outcome::Found {
            pixels,
            ms: nearest_f32(started.elapsed().as_secs_f64() * 1000.0),
        },
        // A device that another program copies from says the same as one that has none.
        _ => Outcome::Nothing { lasting: false },
    }
}

pub(crate) fn outcome(path: &Path, size: u32, lookup: bool) -> Outcome {
    if is_on_device(path) {
        return on_device(path, size, lookup);
    }
    // A program or a shortcut is shown by its icon, which isn't in Windows' cache. Windows is only asked about a
    // shortcut that has none, for a picture of the file it leads to.
    if let Some(carrier) = icon::Carrier::of(path) {
        if lookup {
            return Outcome::NotCached;
        }
        if let Some(icon) = icon::outcome(carrier, path, size) {
            return icon;
        }
    }
    // Nothing of the file is read for its type's icon, which is remembered: it comes with the lookups.
    if let Some(icon) = icon::of_type::outcome(path, size) {
        return icon;
    }
    // A type Windows has no thumbnail handler for, and Glint makes its own of: nothing is cached to
    // look up, so it's made with the rest, on the threads that make.
    if let Some(own) = own_thumbnail(path) {
        return if lookup {
            Outcome::NotCached
        } else {
            own_outcome(own, path, size)
        };
    }
    // Windows has a wrong one in its cache, or would make it.
    if is_misread(path) {
        if lookup {
            return Outcome::NotCached;
        }
        if let made @ Outcome::Found { .. } = own_outcome(Own::Avif, path, size) {
            return made;
        }
    }
    if !lookup && is_source(path) {
        return Outcome::Nothing { lasting: true };
    }
    let mut started = Instant::now();
    // A small part of a large photo can be enough. Windows' cache, which was asked first, doesn't get to keep this one.
    if !lookup && let Some(pixels) = jpeg::of_a_part(path, size) {
        return Outcome::Found {
            pixels,
            ms: nearest_f32(started.elapsed().as_secs_f64() * 1000.0),
        };
    }
    let here = photo_provider(path);
    if !lookup {
        reading::in_one_go(path, here);
        // What the handler takes, without the wait for a hard disk that others read from.
        started = Instant::now();
    }
    let made = if lookup {
        cached(path, size)
    } else if extract::is_protected(path) {
        // Windows' cache keeps its thumbnails on the disk, where nobody asks for the password.
        from_cache(path, size, Making { here, kept: false })
    } else if here {
        from_cache(path, size, Making { here, kept: true })
    } else {
        from_shell(path, size, false)
    };
    let ms = || nearest_f32(started.elapsed().as_secs_f64() * 1000.0);
    match made {
        Ok(pixels) if lookup && from_smaller_size(pixels.width, pixels.height, size) => {
            Outcome::Smaller { pixels, ms: ms() }
        }
        Ok(pixels) => Outcome::Found { pixels, ms: ms() },
        Err(e) if lookup && (NOT_CACHED.contains(&e.code()) || after_handler(path).is_some()) => Outcome::NotCached,
        Err(e) if lookup => Outcome::Nothing {
            lasting: !TRANSIENT.contains(&e.code()),
        },
        Err(e) => without_handler(path, size, e.code(), started.elapsed()),
    }
}

/// What there is of `path` when the thumbnail handler of its type made nothing of it and said `code` after it `took` so
/// long: what Glint makes of it, if it can. The handler may have been left behind by a program that is gone, or not read
/// this one file.
pub(crate) fn without_handler(path: &Path, size: u32, code: HRESULT, took: Duration) -> Outcome {
    match after_handler(path).map(|own| own_outcome(own, path, size)) {
        None | Some(Outcome::Nothing { .. }) => Outcome::Nothing {
            lasting: !TRANSIENT.contains(&code) && took < LONGEST_NO,
        },
        Some(made) => made,
    }
}

/// What Glint makes itself of `path`, a file of the type `own`.
fn own_outcome(own: Own, path: &Path, size: u32) -> Outcome {
    let started = Instant::now();
    let made = match own {
        Own::PdfPage => pdf_page(path, size).ok(),
        Own::Photoshop => own::photoshop(path, size).ok(),
        Own::PostScript => own::postscript(path, size).ok(),
        Own::Avif => avif::fitted(path, size),
    };
    match made {
        Some(pixels) => Outcome::Found {
            pixels,
            ms: nearest_f32(started.elapsed().as_secs_f64() * 1000.0),
        },
        None if own != Own::PostScript => Outcome::Nothing { lasting: true },
        None if postscript::is_installed() => Outcome::Undrawn,
        None => Outcome::NeedsStet,
    }
}

/// The longest side of a thumbnail that is read back, in pixels.
const MAX_SIDE: u32 = 4096;

/// Why Windows gave no thumbnail.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Failed {
    #[error(transparent)]
    Call(#[from] CallError),
    #[error("Windows gave no pixels that could be read")]
    NoPixels,
}

impl Failed {
    /// Windows' error code, and `E_FAIL` for no pixels.
    fn code(&self) -> HRESULT {
        match self {
            Self::Call(error) => error.code(),
            Self::NoPixels => E_FAIL,
        }
    }
}

/// The item's thumbnail through `IShellItemImageFactory`, at most `size` pixels on each side: only
/// from Windows' thumbnail cache with `cached_only` (a millisecond or two, at a smaller size when
/// that's all the cache has), otherwise made by the file type's thumbnail handler where Windows runs
/// it (an isolated process, usually, which makes about 50 a second however many ask), and cached.
/// Never an icon: the UI has its own for those.
///
/// # Errors
///
/// When Windows can't open the item or make or read its thumbnail.
pub(crate) fn from_shell(path: &Path, size: u32, cached_only: bool) -> Result<Pixels, Failed> {
    let kind = if cached_only {
        PictureKind::THUMBNAIL_ONLY | PictureKind::IN_CACHE_ONLY
    } else {
        PictureKind::THUMBNAIL_ONLY
    };
    // Thumbnails are asked for at 1024 pixels at most.
    let edge = u16::try_from(size).unwrap_or(u16::MAX);
    let bitmap = item_at(path)?.picture(edge, kind)?;
    finish(bitmap.pixels(MAX_SIDE), false)
}

/// The thumbnail that Windows' cache has of the file at `path` already, at most `size` pixels on each side. For any thread,
/// as the call has one of its own.
pub(super) fn kept(path: &Path, size: u32) -> Option<Pixels> {
    let look = || {
        glint_win::com::sta();
        from_shell(path, size, true).ok()
    };
    std::thread::scope(|scope| scope.spawn(look).join().ok().flatten())
}

/// The shell item of the file at `path`, made from its folder's item, which each thread keeps: a view asks for the
/// thumbnails of one folder's files, and Windows makes an item from its folder's in a tenth of a millisecond, where
/// walking a whole path down from the desktop takes two or three for a file ten folders deep.
///
/// # Errors
///
/// When Windows can't make an item of the path, as when nothing is there.
pub(super) fn item_at(path: &Path) -> Result<ShellItem, CallError> {
    thread_local! {
        /// The folder this thread last made an item in and the folder's own item (COM objects stay on the thread
        /// that made them), `None` where Windows makes none of the folder.
        static FOLDER: RefCell<Option<(PathBuf, Option<ShellItem>)>> = const { RefCell::new(None) };
    }
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return ShellItem::from_path(path);
    };
    if is_on_device(path) {
        return ShellItem::from_path(path);
    }
    let item = FOLDER.with_borrow_mut(|kept| {
        if kept.as_ref().is_none_or(|(at, _)| at != folder) {
            *kept = Some((folder.to_owned(), ShellItem::from_path(folder).ok()));
        }
        let (_, folder) = kept.as_ref()?;
        folder.as_ref()?.child(name).ok()
    });
    // By its whole path where its folder's item gives none, for what Windows says of the path itself.
    item.map_or_else(|| ShellItem::from_path(path), Ok)
}

/// The icon that Windows has of `item`, `size` pixels on each side.
///
/// # Errors
///
/// When Windows can't make it or give its pixels.
pub(super) fn icon_of(item: &ShellItem, size: u32) -> Result<Pixels, Failed> {
    let edge = u16::try_from(size).unwrap_or(u16::MAX);
    finish(item.picture(edge, PictureKind::ICON_ONLY)?.pixels(MAX_SIDE), false)
}

/// A thumbnail through Windows' cache, made as `making` says when it isn't there. A photo's is made on this thread by
/// Windows' own photo provider, and cached as if Explorer had made it. One thread makes as many a second as the
/// isolated process does; each thread more adds as many again.
///
/// # Errors
///
/// When Windows can't open the item, or its thumbnail handler can't make one.
pub(super) fn from_cache(path: &Path, size: u32, making: Making) -> Result<Pixels, Failed> {
    thread_local! {
        /// Each thread's own, as COM objects stay on the thread that made them; `None` where COM can't make one.
        static CACHE: OnceCell<Option<ThumbnailCache>> = const { OnceCell::new() };
    }
    let Some(cache) = CACHE.with(|c| c.get_or_init(|| ThumbnailCache::new().ok()).clone()) else {
        return if making.kept {
            from_shell(path, size, false)
        } else {
            Err(Failed::NoPixels)
        };
    };
    let item = item_at(path)?;
    let thumbnail = cache.thumbnail(&item, size, making)?.ok_or(Failed::NoPixels)?;
    let opaque = thumbnail.opaque();
    finish(thumbnail.pixels(MAX_SIDE), opaque)
}

/// Whether files like `path` get their thumbnails from Windows' photo provider and its built-in
/// codecs, which is safe to run in this process. Every other handler (Office's, a cloud drive's, a
/// codec pack's) runs where Windows puts it. Asked once per extension: by the extension's
/// associations, and by the app the person chose to open it with, which could bring a handler of
/// its own.
pub(crate) fn photo_provider(path: &Path) -> bool {
    // Process-wide because the answer for an extension holds for the whole run.
    static KNOWN: [OnceLock<bool>; BUILT_IN.len()] = [const { OnceLock::new() }; BUILT_IN.len()];
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let Some(idx) = BUILT_IN
        .iter()
        .position(|e| e.trim_start_matches('.').eq_ignore_ascii_case(ext))
    else {
        return false;
    };
    *KNOWN[idx].get_or_init(|| {
        let dot_ext = BUILT_IN[idx];
        handler(dot_ext).is_some_and(|h| h.eq_ignore_ascii_case(PHOTO_PROVIDER))
            && user_choice(dot_ext)
                .and_then(|prog_id| handler(&prog_id))
                .is_none_or(|h| h.eq_ignore_ascii_case(PHOTO_PROVIDER))
    })
}

/// Whether the thumbnails of videos like the one at `path` are made in this process, by a codec pack's handler that asked
/// for that. Asked once per extension.
pub(super) fn makes_videos_here(path: &Path) -> bool {
    // Process-wide because the answer for an extension holds for the whole run.
    static KNOWN: Mutex<BTreeMap<String, bool>> = Mutex::new(BTreeMap::new());
    let Some(extension) = path.extension().and_then(OsStr::to_str) else {
        return false;
    };
    let dot_ext = format!(".{}", extension.to_ascii_lowercase());
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    *known.entry(dot_ext).or_insert_with_key(|dot_ext| {
        let of_the_app = user_choice(dot_ext).and_then(|prog_id| handler(&prog_id));
        let handler = of_the_app.or_else(|| handler(dot_ext));
        handler.is_some_and(|clsid| associations::runs_in_each_program(&clsid))
    })
}

/// How Glint makes the thumbnail of a file itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Own {
    /// The first page of a PDF, which an Illustrator drawing has inside.
    PdfPage,
    /// The picture all the layers of a Photoshop document make.
    Photoshop,
    /// The small picture saved in an EPS drawing.
    PostScript,
    /// An AVIF, for which not every PC has a codec, and which that codec can get wrong.
    Avif,
}

/// What Glint makes thumbnails of itself, where Windows has no handler for them or the one it has fails.
const OWN: [(&str, Own); 6] = [
    (".pdf", Own::PdfPage),
    (".ai", Own::PdfPage),
    (".psd", Own::Photoshop),
    (".psb", Own::Photoshop),
    (".eps", Own::PostScript),
    (".avif", Own::Avif),
];

/// Where files like `path` are in `OWN`, if they are.
fn own_index(path: &Path) -> Option<usize> {
    let ext = path.extension()?.to_str()?;
    OWN.iter()
        .position(|(e, _)| e.trim_start_matches('.').eq_ignore_ascii_case(ext))
}

/// How Glint can make the thumbnail of `path` when Windows has made nothing of it, if it can: by its type, or as an AVIF
/// that has another picture's name, as some do that were saved from the web.
fn after_handler(path: &Path) -> Option<Own> {
    if let Some(at) = own_index(path) {
        return Some(OWN[at].1);
    }
    let ext = path.extension()?.to_str()?;
    let is_picture = ocr::PICTURES.iter().any(|picture| picture.eq_ignore_ascii_case(ext));
    (is_picture && avif::is_one(path)).then_some(Own::Avif)
}

/// Whether `path` is an AVIF of which Windows' handler makes a wrong thumbnail. It is told by its name first, for no other
/// picture to be opened for that.
fn is_misread(path: &Path) -> bool {
    own_index(path).is_some_and(|at| OWN[at].1 == Own::Avif) && avif::is_misread(path)
}

/// Whether the file at `path` is TypeScript, and no recording with the same extension. Windows' handler for those takes a
/// tenth of a second to say that it can't read one, and a project has thousands.
pub(super) fn is_source(path: &Path) -> bool {
    /// How many of its bytes tell.
    const START: u64 = 8000;
    let extension = path.extension().and_then(OsStr::to_str).unwrap_or_default();
    if !file_types::is_source_or_video(&extension.to_ascii_lowercase()) {
        return false;
    }
    let mut start = Vec::new();
    let read = File::open(path).and_then(|file| file.take(START).read_to_end(&mut start));
    read.is_ok() && !textenc::decode(&start, true).binary
}

/// How Glint makes the thumbnail of files like `path`, if it does: a type in `OWN` with no thumbnail
/// handler, for its extension or for the app chosen to open it (Acrobat's, say, wins). Asked once
/// per extension.
pub(crate) fn own_thumbnail(path: &Path) -> Option<Own> {
    // Process-wide because the answer for an extension holds for the whole run.
    static KNOWN: [OnceLock<bool>; OWN.len()] = [const { OnceLock::new() }; OWN.len()];
    let at = own_index(path)?;
    let (dot_ext, own) = OWN[at];
    KNOWN[at]
        .get_or_init(|| {
            handler(dot_ext).is_none() && user_choice(dot_ext).and_then(|prog_id| handler(&prog_id)).is_none()
        })
        .then_some(own)
}

/// A PDF's first page, `size` pixels on its long side, drawn by Windows' own PDF reader (Windows.Data.Pdf, Edge's) on a
/// thread of the multithreaded apartment, where its async calls are waited for. A PDF that needs a password to open has
/// none.
///
/// # Errors
///
/// When the file isn't a PDF Windows can open, or its first page can't be drawn.
pub(crate) fn pdf_page(path: &Path, size: u32) -> windows::core::Result<Pixels> {
    use windows::Data::Pdf::PdfDocument;
    use windows::Storage::StorageFile;
    let path = HSTRING::from(path.as_os_str());
    std::thread::scope(|scope| {
        scope
            .spawn(|| -> windows::core::Result<Pixels> {
                glint_win::com::mta();
                let file = StorageFile::GetFileFromPathAsync(&path)?.join()?;
                let page = PdfDocument::LoadFromFileAsync(&file)?.join()?.GetPage(0)?;
                let drawn = page.Size()?;
                let scale = nearest_f32(size) / drawn.Width.max(drawn.Height).max(1.0);
                let pixels = |side: f32| saturating_u32((side * scale).round()).max(1);
                let (width, height) = (pixels(drawn.Width), pixels(drawn.Height));
                let bgra = PageRenderer::new()?.draw(&page, width, height)?;
                Ok(Pixels { width, height, bgra })
            })
            .join()
            .unwrap_or_else(|_| Err(E_FAIL.into()))
    })
}

/// Whether Windows makes thumbnails of files with the extension `dot_ext`: it has a handler for them, or for the app
/// chosen to open them.
pub(super) fn makes_thumbnails(dot_ext: &str) -> bool {
    let has_one = |assoc: &str| {
        let extension = |interface| associations::shell_extension(OsStr::new(assoc), interface);
        handler(assoc).or_else(|| extension(IMAGE_EXTRACTOR)).is_some()
    };
    has_one(dot_ext) || user_choice(dot_ext).is_some_and(|prog_id| has_one(&prog_id))
}

/// The thumbnail handler registered for `assoc` (an extension or a `ProgID`), as a CLSID string.
fn handler(assoc: &str) -> Option<String> {
    associations::shell_extension(OsStr::new(assoc), THUMBNAIL_PROVIDER)
}

/// The `ProgID` of the app chosen in Windows' "Open with" for `ext`, if one was.
fn user_choice(ext: &str) -> Option<String> {
    let key = CURRENT_USER
        .options()
        .access(KEY_QUERY_VALUE.0)
        .open(format!(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{ext}\UserChoice"
        ))
        .ok()?;
    if key.get_type("ProgId").ok()? != Type::String {
        return None;
    }
    // A `ProgID` names registry keys, which are text here.
    let text = into_text(key.get_hstring("ProgId").ok()?.to_os_string());
    (!text.is_empty()).then_some(text)
}

/// Pixels read from a bitmap Windows gave, as straight-alpha BGRA (`opaque` when they're known to have no alpha).
///
/// # Errors
///
/// When there are none.
fn finish(read: Option<glint_win::gdi::Pixels>, opaque: bool) -> Result<Pixels, Failed> {
    let mut read = read.ok_or(Failed::NoPixels)?;
    let (Ok(width), Ok(height)) = (u32::try_from(read.width), u32::try_from(read.height)) else {
        return Err(Failed::NoPixels);
    };
    if opaque {
        read.bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
    } else {
        straighten_alpha(&mut read.bgra);
    }
    Ok(Pixels {
        width,
        height,
        bgra: read.bgra,
    })
}
