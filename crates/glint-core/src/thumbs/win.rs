//! The calls into Windows behind thumbnails: the workers' COM apartments, the thumbnail cache, thumbnail handlers and
//! Windows' PDF renderer.

use super::{Outcome, Pixels, from_smaller_size, straighten_alpha};
use glint_model::num::{nearest_f32, saturating_u32};
use glint_model::paths::into_text;
use glint_win::CallError;
use glint_win::shell::{PictureKind, ShellItem, ThumbnailCache, associations};
use std::cell::OnceCell;
use std::ffi::OsStr;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Instant;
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
/// `IThumbnailProvider`, the key a file type's thumbnail handler is registered under.
const THUMBNAIL_PROVIDER: &str = "{e357fccd-a995-4576-b01f-234630154e96}";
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
/// the first ones load, per process and per thread: the thumbnail cache, and what photos need. A
/// first screenful from the cache comes about a third sooner for it.
pub(crate) fn warm_up() {
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    for file in ["explorer.exe", r"Web\Wallpaper\Windows\img0.jpg"] {
        let _ = from_shell(Path::new(&format!(r"{windows}\{file}")), 32, true);
    }
}

pub(crate) fn outcome(path: &Path, size: u32, lookup: bool) -> Outcome {
    let started = Instant::now();
    // A type Windows has no thumbnail handler for, and Glint makes its own of: nothing is cached to
    // look up, so it's made with the rest, on the threads that make.
    if own_thumbnail(path) {
        if lookup {
            return Outcome::NotCached;
        }
        return match pdf_page(path, size) {
            Ok(pixels) => Outcome::Found {
                pixels,
                ms: nearest_f32(started.elapsed().as_secs_f64() * 1000.0),
            },
            Err(_) => Outcome::Nothing { lasting: true },
        };
    }
    let made = if lookup {
        from_shell(path, size, true)
    } else if photo_provider(path) {
        made_here(path, size)
    } else {
        from_shell(path, size, false)
    };
    let ms = || nearest_f32(started.elapsed().as_secs_f64() * 1000.0);
    match made {
        Ok(pixels) if lookup && from_smaller_size(pixels.width, pixels.height, size) => {
            Outcome::Smaller { pixels, ms: ms() }
        }
        Ok(pixels) => Outcome::Found { pixels, ms: ms() },
        Err(e) if lookup && NOT_CACHED.contains(&e.code()) => Outcome::NotCached,
        Err(e) => Outcome::Nothing {
            lasting: !TRANSIENT.contains(&e.code()),
        },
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
    let bitmap = ShellItem::from_path(path)?.picture(edge, kind)?;
    finish(bitmap.pixels(MAX_SIDE), false)
}

/// A photo's thumbnail made on this thread by Windows' own photo provider (`WTS_EXTRACTINPROC`), and
/// cached by Windows as if Explorer had made it. One thread makes as many a second as the
/// isolated process does; each thread more adds as many again.
///
/// # Errors
///
/// When Windows can't open the item or its photo provider can't make a thumbnail.
pub(crate) fn made_here(path: &Path, size: u32) -> Result<Pixels, Failed> {
    thread_local! {
        /// Each thread's own, as COM objects stay on the thread that made them; `None` where COM can't make one.
        static CACHE: OnceCell<Option<ThumbnailCache>> = const { OnceCell::new() };
    }
    let Some(cache) = CACHE.with(|c| c.get_or_init(|| ThumbnailCache::new().ok()).clone()) else {
        return from_shell(path, size, false);
    };
    let item = ShellItem::from_path(path)?;
    let thumbnail = cache.thumbnail(&item, size)?.ok_or(Failed::NoPixels)?;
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

/// What Glint makes thumbnails of itself, where Windows has no handler for them: a PDF's first page.
const OWN: [&str; 1] = [".pdf"];

/// Whether files like `path` get their thumbnail from Glint: a type in `OWN` with no thumbnail
/// handler, for its extension or for the app chosen to open it (Acrobat's, say, wins). Asked once
/// per extension.
pub(crate) fn own_thumbnail(path: &Path) -> bool {
    // Process-wide because the answer for an extension holds for the whole run.
    static KNOWN: [OnceLock<bool>; OWN.len()] = [const { OnceLock::new() }; OWN.len()];
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let Some(idx) = OWN
        .iter()
        .position(|e| e.trim_start_matches('.').eq_ignore_ascii_case(ext))
    else {
        return false;
    };
    *KNOWN[idx].get_or_init(|| {
        let dot_ext = OWN[idx];
        handler(dot_ext).is_none() && user_choice(dot_ext).and_then(|prog_id| handler(&prog_id)).is_none()
    })
}

/// How many pixels Windows' PDF renderer draws for each unit of the size it is asked for (an `f32`'s bits; 1.0
/// until a page says otherwise). Process-wide, as one page's ratio saves every later thumbnail a second drawing.
static PDF_PIXELS_PER_UNIT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3F80_0000);

/// A PDF's first page, `size` pixels on its long side: drawn by Windows' own PDF renderer (Windows.Data.Pdf,
/// Edge's) and read back to pixels by its own decoder, on a thread of the multithreaded apartment, where their
/// async calls are waited for. A PDF that needs a password to open has none.
///
/// # Errors
///
/// When the file isn't a PDF Windows can open, or its first page can't be drawn or read.
pub(crate) fn pdf_page(path: &Path, size: u32) -> windows::core::Result<Pixels> {
    use std::sync::atomic::Ordering;
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapEncoder, BitmapPixelFormat};
    use windows::Storage::StorageFile;
    use windows::Storage::Streams::{Buffer, DataReader, InMemoryRandomAccessStream};
    let path = HSTRING::from(path.as_os_str());
    std::thread::scope(|scope| {
        scope
            .spawn(|| -> windows::core::Result<Pixels> {
                glint_win::com::mta();
                let file = StorageFile::GetFileFromPathAsync(&path)?.join()?;
                let document = PdfDocument::LoadFromFileAsync(&file)?.join()?;
                let page = document.GetPage(0)?;
                let page_size = page.Size()?;
                let long = page_size.Width.max(page_size.Height).max(1.0);
                let options = PdfPageRenderOptions::new()?;
                options.SetBitmapEncoderId(BitmapEncoder::BmpEncoderId()?)?;
                // The size is asked for in the display's own units: at 140% Windows draws 134 pixels for 96, twice
                // the pixels to draw and to keep. Nothing says which display it goes by, so its scale is learned
                // from the first page that comes out another size, and that page alone is drawn again.
                let draw = |per_unit: f32| -> windows::core::Result<(windows::Graphics::Imaging::SoftwareBitmap, f32)> {
                    let scale = nearest_f32(size) / long / per_unit;
                    let units = |side: f32| saturating_u32((side * scale).round()).max(1);
                    options.SetDestinationWidth(units(page_size.Width))?;
                    options.SetDestinationHeight(units(page_size.Height))?;
                    let stream = InMemoryRandomAccessStream::new()?;
                    page.RenderWithOptionsToStreamAsync(&stream, &options)?.join()?;
                    stream.Seek(0)?;
                    let bitmap = BitmapDecoder::CreateAsync(&stream)?
                        .join()?
                        .GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Straight)?
                        .join()?;
                    let drawn = nearest_f32(bitmap.PixelWidth()?.max(bitmap.PixelHeight()?));
                    Ok((bitmap, drawn / nearest_f32(units(long))))
                };
                let known = f32::from_bits(PDF_PIXELS_PER_UNIT.load(Ordering::Relaxed));
                let (mut bitmap, per_unit) = draw(known)?;
                if (i64::from(bitmap.PixelWidth()?.max(bitmap.PixelHeight()?)) - i64::from(size)).abs() > 1 {
                    let per_unit = per_unit.clamp(0.25, 8.0);
                    PDF_PIXELS_PER_UNIT.store(per_unit.to_bits(), Ordering::Relaxed);
                    bitmap = draw(per_unit)?.0;
                }
                let (width, height) = (
                    bitmap.PixelWidth()?.cast_unsigned(),
                    bitmap.PixelHeight()?.cast_unsigned(),
                );
                let buffer = Buffer::Create(width * height * 4)?;
                bitmap.CopyToBuffer(&buffer)?;
                let mut bgra = vec![0u8; buffer.Length()? as usize];
                DataReader::FromBuffer(&buffer)?.ReadBytes(&mut bgra)?;
                Ok(Pixels { width, height, bgra })
            })
            .join()
            .unwrap_or_else(|_| Err(E_FAIL.into()))
    })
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
