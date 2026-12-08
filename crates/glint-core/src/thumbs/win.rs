//! The calls into Windows behind thumbnails: the workers' COM apartments, the thumbnail cache, thumbnail handlers and
//! Windows' PDF renderer.

use super::{Outcome, Pixels, from_smaller_size, straighten_alpha};
use glint_model::num::{nearest_f32, saturating_u32, size_u32};
use std::path::Path;
use std::sync::OnceLock;
use std::time::Instant;
use windows::Win32::Foundation::{E_FAIL, SIZE};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, GetDIBits, GetObjectW,
    HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, IBindCtx};
use windows::Win32::System::Registry::KEY_QUERY_VALUE;
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
use windows::Win32::UI::Shell::{
    ASSOCF_NONE, ASSOCSTR_SHELLEXTENSION, AssocQueryStringW, ISharedBitmap, IShellItem, IShellItemImageFactory,
    IThumbnailCache, LocalThumbnailCache, SHCreateItemFromParsingName, SIIGBF_INCACHEONLY, SIIGBF_THUMBNAILONLY,
    WTS_EXTRACTINPROC, WTS_SCALETOREQUESTEDSIZE, WTSAT_RGB,
};
use windows::core::{HRESULT, HSTRING, Owned, PWSTR, create_instance};
use windows_registry::{CURRENT_USER, Type};

/// Not in the thumbnail cache (`STG_E_FILENOTFOUND`), or being made elsewhere (`WTS_E_EXTRACTIONPENDING`,
/// `E_PENDING`).
const NOT_CACHED: [HRESULT; 3] = [
    HRESULT(0x8003_0002u32.cast_signed()),
    HRESULT(0x8004_B205u32.cast_signed()),
    HRESULT(0x8000_000Au32.cast_signed()),
];
/// Worth trying again later: the handler timed out (`WTS_E_EXTRACTIONTIMEDOUT`) or its surrogate
/// process wasn't there (`WTS_E_SURROGATEUNAVAILABLE`).
const TRANSIENT: [HRESULT; 2] = [
    HRESULT(0x8004_B201u32.cast_signed()),
    HRESULT(0x8004_B202u32.cast_signed()),
];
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
pub fn init_thread(makes: bool) {
    // SAFETY: neither call takes a pointer of ours: the thread joins an apartment of its own, and its own
    // pseudo-handle sets its priority.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        if makes {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        }
    }
}

/// Lookups (in the cache only: nothing is made) of a program and of a photo Windows ships, for what
/// the first ones load, per process and per thread: the thumbnail cache, and what photos need. A
/// first screenful from the cache comes about a third sooner for it.
pub fn warm_up() {
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    for file in ["explorer.exe", r"Web\Wallpaper\Windows\img0.jpg"] {
        let _ = from_shell(Path::new(&format!(r"{windows}\{file}")), 32, true);
    }
}

pub fn outcome(path: &Path, size: u32, lookup: bool) -> Outcome {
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

/// The item's thumbnail through `IShellItemImageFactory`, at most `size` pixels on each side: only
/// from Windows' thumbnail cache with `cached_only` (a millisecond or two, at a smaller size when
/// that's all the cache has), otherwise made by the file type's thumbnail handler where Windows runs
/// it (an isolated process, usually, which makes about 50 a second however many ask), and cached.
/// Never an icon: the UI has its own for those.
///
/// # Errors
///
/// When Windows can't open the item or make or read its thumbnail.
pub fn from_shell(path: &Path, size: u32, cached_only: bool) -> windows::core::Result<Pixels> {
    // SAFETY: COM is initialized on the threads that call this (`init_thread`). The path is a NUL-terminated
    // `HSTRING` that lives until the item is made; the bitmap `GetImage` returns is ours: read, then deleted once.
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None::<&IBindCtx>)?;
        let flags = if cached_only {
            SIIGBF_THUMBNAILONLY | SIIGBF_INCACHEONLY
        } else {
            SIIGBF_THUMBNAILONLY
        };
        let edge = size.cast_signed();
        let bitmap = Owned::new(factory.GetImage(SIZE { cx: edge, cy: edge }, flags)?);
        read(*bitmap, false).ok_or_else(|| E_FAIL.into())
    }
}

/// A photo's thumbnail made on this thread by Windows' own photo provider (`WTS_EXTRACTINPROC`), and
/// cached by Windows as if Explorer had made it. One thread makes as many a second as the
/// isolated process does; each thread more adds as many again.
///
/// # Errors
///
/// When Windows can't open the item or its photo provider can't make a thumbnail.
pub fn made_here(path: &Path, size: u32) -> windows::core::Result<Pixels> {
    thread_local! {
        static CACHE: std::cell::OnceCell<Option<IThumbnailCache>> = const { std::cell::OnceCell::new() };
    }
    // SAFETY: COM is initialized on the threads that call this (`init_thread`), and the cache is each thread's own.
    // `shared` is a local the call writes; the bitmap it shares stays its own, and it is alive while `read` reads
    // it.
    unsafe {
        let Some(cache) = CACHE.with(|c| c.get_or_init(|| create_instance(&LocalThumbnailCache).ok()).clone()) else {
            return from_shell(path, size, false);
        };
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None::<&IBindCtx>)?;
        let mut shared: Option<ISharedBitmap> = None;
        cache.GetThumbnail(
            &item,
            size,
            WTS_EXTRACTINPROC | WTS_SCALETOREQUESTEDSIZE,
            Some(&raw mut shared),
            None,
            None,
        )?;
        let shared = shared.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        // The bitmap stays the shared bitmap's.
        let opaque = shared.GetFormat().is_ok_and(|format| format == WTSAT_RGB);
        read(shared.GetSharedBitmap()?, opaque).ok_or_else(|| E_FAIL.into())
    }
}

/// Whether files like `path` get their thumbnails from Windows' photo provider and its built-in
/// codecs, which is safe to run in this process. Every other handler (Office's, a cloud drive's, a
/// codec pack's) runs where Windows puts it. Asked once per extension: by the extension's
/// associations, and by the app the person chose to open it with, which could bring a handler of
/// its own.
pub fn photo_provider(path: &Path) -> bool {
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
pub fn own_thumbnail(path: &Path) -> bool {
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
/// until a page says otherwise).
static PDF_PIXELS_PER_UNIT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3F80_0000);

/// A PDF's first page, `size` pixels on its long side: drawn by Windows' own PDF renderer (Windows.Data.Pdf,
/// Edge's) and read back to pixels by its own decoder, on a thread of the multithreaded apartment, where their
/// async calls are waited for. A PDF that needs a password to open has none.
///
/// # Errors
///
/// When the file isn't a PDF Windows can open, or its first page can't be drawn or read.
pub fn pdf_page(path: &Path, size: u32) -> windows::core::Result<Pixels> {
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
    let mut buf = [0u16; 64];
    let mut len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
    // SAFETY: both names are NUL-terminated `HSTRING`s that live until the call returns; `buf` is 64 units long and
    // `len` says so.
    let hr = unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR_SHELLEXTENSION,
            &HSTRING::from(assoc),
            &HSTRING::from(THUMBNAIL_PROVIDER),
            Some(PWSTR(buf.as_mut_ptr())),
            &raw mut len,
        )
    };
    hr.is_ok()
        .then(|| String::from_utf16_lossy(&buf[..(len as usize).saturating_sub(1)]))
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
    let text = key.get_hstring("ProgId").ok()?.to_string_lossy();
    (!text.is_empty()).then_some(text)
}

/// The bitmap's pixels as straight-alpha BGRA (`opaque` when it's known to have no alpha).
///
/// # Safety
/// `bitmap` must be a bitmap that stays valid for the call.
unsafe fn read(bitmap: HBITMAP, opaque: bool) -> Option<Pixels> {
    // SAFETY: `bitmap` is a live bitmap of the caller's; `bgra` is sized from the bitmap's own width and height,
    // which is what `header` asks GetDIBits for.
    unsafe {
        struct MemDc(HDC);
        impl Drop for MemDc {
            fn drop(&mut self) {
                if !self.0.is_invalid() {
                    // SAFETY: the DC is this thread's own from `CreateCompatibleDC`, not invalid (checked), and
                    // deleted once, here.
                    unsafe {
                        let _ = DeleteDC(self.0);
                    }
                }
            }
        }
        // Made once for each thread and kept, rather than made and deleted for every bitmap read.
        thread_local! {
            static DC: std::cell::OnceCell<MemDc> = const { std::cell::OnceCell::new() };
        }
        let mut info = BITMAP::default();
        if GetObjectW(
            HGDIOBJ(bitmap.0),
            size_u32::<BITMAP>().cast_signed(),
            Some((&raw mut info).cast()),
        ) == 0
        {
            return None;
        }
        let (width, height) = (info.bmWidth, info.bmHeight.abs());
        if width <= 0 || height <= 0 || width > 4096 || height > 4096 {
            return None;
        }
        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_u32::<BITMAPINFOHEADER>(),
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bgra = vec![0u8; width.cast_unsigned() as usize * height.cast_unsigned() as usize * 4];
        let lines = DC.with(|cell| {
            let dc = cell.get_or_init(|| MemDc(CreateCompatibleDC(None))).0;
            GetDIBits(
                dc,
                bitmap,
                0,
                height.cast_unsigned(),
                Some(bgra.as_mut_ptr().cast()),
                &raw mut header,
                DIB_RGB_COLORS,
            )
        });
        if lines != height {
            return None;
        }
        if opaque {
            bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
        } else {
            straighten_alpha(&mut bgra);
        }
        Some(Pixels {
            width: width.cast_unsigned(),
            height: height.cast_unsigned(),
            bgra,
        })
    }
}
