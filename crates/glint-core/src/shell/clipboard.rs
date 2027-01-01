//! The file clipboard shared with Explorer: copy, cut and paste, with a wait while another app holds it.

use super::{Error, Window, imp, on_main, pasted};
use crate::host::async_runtime::spawn_blocking;
use crate::{device, fsx};
use glint_model::paths::{into_text, is_device_path};
use glint_win::clipboard::has_items;
use std::path::PathBuf;
use std::sync::Arc;

/// How files are on the clipboard, which decides what a paste does with them.
pub use glint_model::aware::ClipboardMode;

/// The files on the clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardFiles {
    /// The files, in the order the clipboard lists them.
    pub paths: Vec<PathBuf>,
    /// Whether they were copied or cut.
    pub mode: ClipboardMode,
}

/// How long a clipboard call keeps trying while another app holds the clipboard. Clipboard managers, Windows' own
/// clipboard history and editors all open it the moment something is copied, one after another, so Paste right
/// after Copy can find it held for longer than one try waits.
pub(super) const CLIPBOARD_PATIENCE: std::time::Duration = std::time::Duration::from_millis(1200);

/// The wait before the next try of a clipboard call, after `waited` so far and a last wait of `last` (none at the
/// first): 5 ms (a clipboard manager is usually done by then), doubling to at most 200 ms; None once
/// [`CLIPBOARD_PATIENCE`] is spent.
pub(super) fn clipboard_pause(
    waited: std::time::Duration,
    last: Option<std::time::Duration>,
) -> Option<std::time::Duration> {
    use std::time::Duration;
    if waited >= CLIPBOARD_PATIENCE {
        return None;
    }
    let pause = last.map_or(Duration::from_millis(5), |last| {
        (last * 2).min(Duration::from_millis(200))
    });
    Some(pause.min(CLIPBOARD_PATIENCE.saturating_sub(waited)))
}

/// Tries `attempt` until it is done with something other than a busy clipboard or [`CLIPBOARD_PATIENCE`] is spent,
/// waiting with `pause` between tries.
///
/// # Errors
///
/// The last error from `attempt` that isn't a busy clipboard, or the busy one when [`CLIPBOARD_PATIENCE`] is spent.
pub(super) async fn patiently<T, A, AF, P, PF>(mut attempt: A, mut pause: P) -> Result<T, Error>
where
    A: FnMut() -> AF,
    AF: Future<Output = Result<T, Error>>,
    P: FnMut(std::time::Duration) -> PF,
    PF: Future<Output = ()>,
{
    let (mut waited, mut last) = (std::time::Duration::ZERO, None);
    loop {
        match attempt().await {
            Err(Error::ClipboardBusy) => match clipboard_pause(waited, last) {
                Some(wait) => {
                    pause(wait).await;
                    waited += wait;
                    last = Some(wait);
                }
                None => return Err(Error::ClipboardBusy),
            },
            done => return done,
        }
    }
}

/// A clipboard call on the UI thread (see [`on_main`]), tried again while another app holds the clipboard. A try
/// never waits on the UI thread; the waits between tries are spent off it.
///
/// # Errors
///
/// Any error from `f`, or from running it on the UI thread.
async fn on_main_clipboard<T, F>(window: &Window, f: F) -> Result<T, Error>
where
    T: Send + 'static,
    F: Fn() -> Result<T, Error> + Clone + Send + 'static,
{
    patiently(|| async { on_main(window, f.clone()).await? }, off_the_ui_thread).await
}

/// Lets `wait` go by on a thread that may.
async fn off_the_ui_thread(wait: std::time::Duration) {
    let _ = spawn_blocking(move || std::thread::sleep(wait)).await;
}

/// The files on the clipboard (copied or cut), none when it holds none: what extracted copies may not be deleted for.
/// Asked off the UI thread, so while another app holds the clipboard it is tried again a few times with a moment
/// between.
///
/// # Errors
///
/// When the clipboard stays busy or can't be read: what it holds isn't known then, which isn't the same as nothing.
pub fn clipboard_paths() -> Result<Vec<String>, Error> {
    let mut tries = 0;
    loop {
        match imp::clipboard_paths() {
            Err(Error::ClipboardBusy) if tries < 3 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            // As text: they are only compared with the paths of Glint's own extracted copies (`archive::sweep`).
            read => return Ok(read?.into_iter().map(into_text).collect()),
        }
    }
}

/// Puts files on the clipboard, copied or cut as `mode` says, the way Explorer does, so they can be pasted there too.
///
/// # Errors
///
/// When the clipboard stays busy or can't be written.
pub async fn clipboard_set_files(window: Window, paths: Vec<PathBuf>, mode: ClipboardMode) -> Result<(), Error> {
    on_main_clipboard(&window, move || imp::set_clipboard_files(&paths, mode)).await
}

/// Puts the picture in the file at `path` on the clipboard, to be pasted into a document or a chat as a picture. All of it
/// is done off the UI thread: a photo takes a hundred megabytes there.
///
/// # Errors
///
/// When the picture can't be read, or the clipboard stays busy or can't be written.
pub async fn clipboard_set_picture(path: PathBuf) -> Result<(), Error> {
    let picture = Arc::new(spawn_blocking(move || imp::Copied::read(&path)).await??);
    let attempt = || {
        let picture = picture.clone();
        async move { spawn_blocking(move || picture.to_clipboard()).await? }
    };
    patiently(attempt, off_the_ui_thread).await
}

/// Files copied or cut here or in Explorer, if the clipboard holds any.
///
/// # Errors
///
/// When the clipboard stays busy or can't be read.
pub async fn clipboard_get_files(window: Window) -> Result<Option<ClipboardFiles>, Error> {
    let files = on_main_clipboard(&window, imp::clipboard_files).await?;
    // What is on a phone isn't among the files of the clipboard, but among the items of Windows' shell.
    if files.is_some() || !has_items() {
        return Ok(files);
    }
    patiently(
        || async { spawn_blocking(imp::clipboard_files_on_devices).await? },
        off_the_ui_thread,
    )
    .await
}

/// What can be pasted as a file when the clipboard holds no files.
pub enum Clip {
    /// A PNG as browsers and the Snipping Tool put one there.
    Png(Vec<u8>),
    /// A device-independent bitmap (`CF_DIBV5` or `CF_DIB)`: a screenshot, Paint's.
    Bitmap(Vec<u8>),
    /// Plain text.
    Text(String),
}

impl std::fmt::Debug for Clip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Png(bytes) => f.debug_tuple("Png").field(&bytes.len()).finish(),
            Self::Bitmap(bytes) => f.debug_tuple("Bitmap").field(&bytes.len()).finish(),
            Self::Text(text) => f.debug_tuple("Text").field(&text.len()).finish(),
        }
    }
}

/// Paste when the clipboard holds no files: its picture or its text as a new file in `folder`,
/// `"Pasted image <date and time>.png"` (a bitmap Glint can't make a PNG of, .bmp) or `"Pasted text
/// <date and time>.txt"` (UTF-8, and another ending or a link where the text is one), with " (2)" and so
/// on when that's taken. The file made, or None when there's nothing to paste.
///
/// # Errors
///
/// When the clipboard stays busy or can't be read, the file can't be written, or the task fails.
pub async fn clipboard_paste_file(window: Window, folder: String) -> Result<Option<String>, Error> {
    let Some(clip) = on_main_clipboard(&window, imp::clipboard_content).await? else {
        return Ok(None);
    };
    spawn_blocking(move || {
        let stamp = chrono::Local::now().format("%Y-%m-%d %H%M%S");
        let (name, bytes) = match clip {
            Clip::Png(png) => (format!("Pasted image {stamp}.png"), png),
            Clip::Bitmap(dib) => match dib_to_png(&dib) {
                Some(png) => (format!("Pasted image {stamp}.png"), png),
                None => (format!("Pasted image {stamp}.bmp"), dib_to_bmp(&dib)),
            },
            Clip::Text(text) => pasted::file_of(text, stamp),
        };
        if is_device_path(&folder) {
            let made = device::create_numbered(folder.as_ref(), name.as_ref(), fsx::NewItem::File, bytes)?;
            return Ok(Some(into_text(made)));
        }
        let path = fsx::create_numbered(&folder, &name, fsx::NewItem::File)?;
        if let Err(e) = std::fs::write(&path, &bytes) {
            fsx::tidy(std::fs::remove_file(&path));
            return Err(fsx::Error::File(e).into());
        }
        Ok(Some(path))
    })
    .await?
}

/// A DIB (a BITMAPINFOHEADER, or its V4 or V5 form, then the pixels) as a .bmp file: the file header
/// before it, which says where the pixels start.
pub(super) fn dib_to_bmp(dib: &[u8]) -> Vec<u8> {
    let pixels = 14 + dib_pixels_at(dib).unwrap_or_else(|| dib.len().min(40));
    let mut bmp = Vec::with_capacity(14 + dib.len());
    bmp.extend(b"BM");
    bmp.extend(u32::try_from(14 + dib.len()).unwrap_or(u32::MAX).to_le_bytes());
    bmp.extend([0; 4]);
    bmp.extend(u32::try_from(pixels).unwrap_or(u32::MAX).to_le_bytes());
    bmp.extend(dib);
    bmp
}

/// Where a DIB's pixels start: after its header, the three colour masks a 40-byte header with
/// `BI_BITFIELDS` has after it, and its palette. A V4 or V5 header has the masks in it, but the `CF_DIBV5`
/// Windows makes of a bitmap repeats them after it too, when there's room for them.
pub(super) fn dib_pixels_at(dib: &[u8]) -> Option<usize> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(dib.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(dib.get(at..at + 4)?.try_into().ok()?));
    let header = u32_at(0)? as usize;
    let (width, height) = (u32_at(4)?.cast_signed(), u32_at(8)?.cast_signed());
    let (bits, compression, used) = (u16_at(14)?, u32_at(16)?, u32_at(32)? as usize);
    let image = (width.unsigned_abs() as usize)
        .checked_mul(bits as usize)?
        .div_ceil(32)
        .checked_mul(4)?
        .checked_mul(height.unsigned_abs() as usize)?;
    let repeated = header >= 108
        && dib.get(header..header + 12) == dib.get(40..52)
        && dib.len() >= header.saturating_add(12).saturating_add(image);
    let masks = if compression == 3 && (header == 40 || repeated) {
        12
    } else {
        0
    };
    let palette = if used > 0 {
        used
    } else if bits <= 8 {
        1 << bits
    } else {
        0
    };
    Some(header + masks + 4 * palette)
}

/// A 24- or 32-bit DIB as a PNG; None for any other kind (paletted, 16-bit, compressed) or one that
/// doesn't hold what its header says. 32-bit pixels keep their alpha when a V4 or V5 header says
/// they have one and some pixel isn't fully transparent (plain 32-bit DIBs leave it 0).
pub(super) fn dib_to_png(dib: &[u8]) -> Option<Vec<u8>> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(dib.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(dib.get(at..at + 4)?.try_into().ok()?));
    let header = u32_at(0)? as usize;
    let (width, height) = (u32_at(4)?.cast_signed(), u32_at(8)?.cast_signed());
    let (bits, compression) = (u16_at(14)?, u32_at(16)?);
    let bitfields = compression == 3;
    if header < 40 || !(compression == 0 || (bitfields && bits == 32)) || !(bits == 24 || bits == 32) {
        return None;
    }
    // A standard 32-bit layout only: blue, green, red (and alpha) bytes.
    if bitfields && (u32_at(40)?, u32_at(44)?, u32_at(48)?) != (0x00ff_0000, 0x0000_ff00, 0x0000_00ff) {
        return None;
    }
    let (w, h) = (width.unsigned_abs() as usize, height.unsigned_abs() as usize);
    if w == 0 || h == 0 || w > 32_768 || h > 32_768 {
        return None;
    }
    let step = bits as usize / 8;
    let stride = (w * bits as usize).div_ceil(32) * 4;
    let start = dib_pixels_at(dib)?;
    let pixels = dib.get(start..start.checked_add(stride.checked_mul(h)?)?)?;
    let alpha_mask = if header >= 108 { u32_at(52)? } else { 0 };
    let mut rgba = Vec::with_capacity(w * h * 4);
    // Bottom-up unless the height is negative.
    for row in 0..h {
        let line = if height > 0 { h - 1 - row } else { row };
        for px in pixels[line * stride..][..w * step].chunks_exact(step) {
            rgba.extend([px[2], px[1], px[0], if step == 4 { px[3] } else { 255 }]);
        }
    }
    if step == 4 && (alpha_mask != 0xff00_0000 || rgba.iter().skip(3).step_by(4).all(|&a| a == 0)) {
        rgba.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
    }
    let sides = (u32::try_from(w).ok()?, u32::try_from(h).ok()?);
    png_of(sides.0, sides.1, &rgba, png::Compression::default())
}

/// The PNG of a picture whose pixels are `rgba`, four bytes each, from the top.
pub(crate) fn png_of(width: u32, height: u32, rgba: &[u8], compression: png::Compression) -> Option<Vec<u8>> {
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(compression);
    encoder.write_header().ok()?.write_image_data(rgba).ok()?;
    Some(png)
}

/// A picture whose pixels are `bgra` as the clipboard has one (`CF_DIBV5`): a V5 header, then the rows from the bottom up.
/// Word pastes nothing of one whose rows are from the top.
pub(super) fn bitmap_of(width: u32, height: u32, bgra: &[u8]) -> Vec<u8> {
    /// The bytes of a V5 header, and where its rendering intent is in it.
    const HEADER: u32 = 124;
    const INTENT: usize = 108;
    let mut bitmap = Vec::with_capacity(HEADER as usize + bgra.len());
    let mut fields = |fields: &[u32]| bitmap.extend(fields.iter().flat_map(|field| field.to_le_bytes()));
    fields(&[HEADER, width, height]);
    // One plane, and 32 bits to a pixel.
    fields(&[1 | (32 << 16)]);
    // Where red, green, blue and alpha are in those bits (BI_BITFIELDS).
    let size = u32::try_from(bgra.len()).unwrap_or(u32::MAX);
    fields(&[3, size, 0, 0, 0, 0]);
    fields(&[0x00ff_0000, 0x0000_ff00, 0x0000_00ff, 0xff00_0000]);
    // The colors are sRGB's (LCS_sRGB).
    fields(&[0x7352_4742]);
    bitmap.resize(INTENT, 0);
    // A photo's (LCS_GM_IMAGES).
    bitmap.extend(4_u32.to_le_bytes());
    bitmap.resize(HEADER as usize, 0);
    let row = width as usize * 4;
    bgra.chunks_exact(row.max(1)).rev().for_each(|row| bitmap.extend(row));
    bitmap
}

/// What [`clipboard_paste_file`] would make a file of, to say so before it does. A picture isn't read to know that it is
/// there: a screenshot of a 4K display takes 17 ms to copy, and the program that put it there may draw it only once it
/// is asked for. A path that nothing is at ([`fsx::peek_path`]) is text like any other.
///
/// # Errors
///
/// When the clipboard stays busy.
pub async fn clipboard_kind(window: Window) -> Result<glint_model::aware::Clip, Error> {
    use glint_model::aware::Clip;
    Ok(match on_main_clipboard(&window, imp::clipboard_kind).await? {
        Clip::Path(path) => fsx::peek_path(path).await.map_or(Clip::Text(None), Clip::Path),
        kind => kind,
    })
}

/// Empties the clipboard.
///
/// # Errors
///
/// When the clipboard stays busy or can't be emptied.
pub async fn clipboard_clear(window: Window) -> Result<(), Error> {
    on_main_clipboard(&window, imp::clear_clipboard).await
}
