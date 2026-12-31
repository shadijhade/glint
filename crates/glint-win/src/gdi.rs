//! Drawing in memory with GDI, for a glyph of an icon font as how much of each pixel it covers, reading the pixels of a
//! bitmap, the outlines of such glyphs ([`outline`]), and Windows' own drawings ([`metafile`]).

use crate::error::{CallError, Named};
use glint_num::size_u32;
use std::cell::OnceCell;
use std::ffi::c_void;
use windows::Win32::Foundation::{COLORREF, E_INVALIDARG, RECT};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, CreateCompatibleDC,
    CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CENTER, DT_NOPREFIX,
    DT_SINGLELINE, DT_VCENTER, DeleteDC, DrawTextW, FW_NORMAL, GdiFlush, GetDIBits, GetObjectW, GetTextFaceW, HBITMAP,
    HDC, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::core::{Free, HSTRING, Owned};

pub mod metafile;
pub mod outline;

/// How much of each pixel of a square a glyph covers, from 0 to 255, row by row from the top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Coverage {
    size: u16,
    alpha: Vec<u8>,
}

impl Coverage {
    /// The square's side, in pixels.
    #[must_use]
    pub fn size(&self) -> u16 {
        self.size
    }

    /// Each pixel's coverage, `size` times `size` of them.
    #[must_use]
    pub fn alpha(&self) -> &[u8] {
        &self.alpha
    }
}

/// Draws `glyph`, a character of the first font in `faces` that this PC has, `size` pixels square. `None` when it has
/// none of them, or `size` is zero.
///
/// # Errors
///
/// When GDI can't make the surface to draw on.
pub fn glyph(glyph: u16, size: u16, faces: &[&str]) -> Result<Option<Coverage>, CallError> {
    if size == 0 {
        return Ok(None);
    }
    let dc = MemoryDc::new()?;
    let surface = Surface::new(size)?;
    let _surface_in = Selected::new(&dc, &surface.bitmap);
    let height = -(i32::from(size) * 4 / 5);
    for face in faces {
        let Some(font) = dc.font(face, height) else {
            continue;
        };
        let _font_in = Selected::new(&dc, &font);
        dc.draw_white(glyph, size);
        // SAFETY: no arguments. Once it returns, the drawing is in the pixels.
        let _ = unsafe { GdiFlush() };
        let alpha = surface
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[0].max(p[1]).max(p[2]))
            .collect();
        return Ok(Some(Coverage { size, alpha }));
    }
    Ok(None)
}

/// A memory device context, deleted when dropped.
struct MemoryDc(HDC);

impl MemoryDc {
    /// A memory DC compatible with the screen.
    ///
    /// # Errors
    ///
    /// When GDI is out of resources.
    fn new() -> Result<Self, CallError> {
        // SAFETY: no arguments but a missing DC, which stands for the screen.
        let dc = unsafe { CreateCompatibleDC(None) };
        if dc.is_invalid() {
            return Err(CallError::last("CreateCompatibleDC"));
        }
        Ok(Self(dc))
    }

    /// The font called `face`, `height` pixels high (its em is that high where it is below zero). `None` where this PC
    /// doesn't have it: GDI picks another one then.
    fn font(&self, face: &str, height: i32) -> Option<Owned<HFONT>> {
        let name = HSTRING::from(face);
        // SAFETY: plain values, and a NUL-terminated name that outlives the call.
        let font = unsafe {
            CreateFontW(
                height,
                0,
                0,
                0,
                FW_NORMAL.0.cast_signed(),
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                u32::from(DEFAULT_PITCH.0),
                &name,
            )
        };
        if font.is_invalid() {
            return None;
        }
        // SAFETY: a font just made, which nothing else owns or deletes.
        let font = unsafe { Owned::new(font) };
        let is_it = {
            let _font_in = Selected::new(self, &font);
            self.text_face() == *name
        };
        is_it.then_some(font)
    }

    /// The name of the font selected into the DC.
    fn text_face(&self) -> Vec<u16> {
        let mut face = [0u16; 64];
        // SAFETY: the DC is alive, and the call writes at most the buffer's length, a NUL included.
        let written = unsafe { GetTextFaceW(self.0, Some(&mut face)) };
        // The count includes the NUL, and zero means the call failed.
        let length = usize::try_from(written).unwrap_or(0).saturating_sub(1);
        face.get(..length).unwrap_or_default().to_vec()
    }

    /// Draws `glyph` of the selected font in white, centered in the square of `size` at the top left.
    fn draw_white(&self, glyph: u16, size: u16) {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: i32::from(size),
            bottom: i32::from(size),
        };
        // SAFETY: the DC is alive, and `rect` and the one-character text are locals that the calls read and write.
        unsafe {
            SetTextColor(self.0, COLORREF(0x00FF_FFFF));
            SetBkMode(self.0, TRANSPARENT);
            DrawTextW(
                self.0,
                &mut [glyph],
                &raw mut rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
        }
    }
}

impl Drop for MemoryDc {
    fn drop(&mut self) {
        // SAFETY: the DC came from CreateCompatibleDC and is deleted once, here.
        let _ = unsafe { DeleteDC(self.0) };
    }
}

/// A GDI object selected into a memory DC, and taken out again when dropped. The borrows keep both alive until then.
struct Selected<'a> {
    dc: &'a MemoryDc,
    previous: HGDIOBJ,
}

impl<'a> Selected<'a> {
    /// Selects `object` into `dc`.
    fn new<T: Copy + Free>(dc: &'a MemoryDc, object: &'a Owned<T>) -> Self
    where
        HGDIOBJ: From<T>,
    {
        // SAFETY: the DC and the object are alive while they are borrowed.
        let previous = unsafe { SelectObject(dc.0, HGDIOBJ::from(**object)) };
        Self { dc, previous }
    }
}

impl Drop for Selected<'_> {
    fn drop(&mut self) {
        // SAFETY: puts back what the DC held before, and the DC is alive while it is borrowed.
        unsafe { SelectObject(self.dc.0, self.previous) };
    }
}

/// A 32-bit bitmap, top-down, whose pixels are in this process's memory while it is alive.
pub(crate) struct Surface {
    bitmap: Owned<HBITMAP>,
    bits: *mut c_void,
    /// How many bytes the pixels take, four for each.
    len: usize,
}

impl Surface {
    /// A surface `size` pixels square, every pixel zero.
    ///
    /// # Errors
    ///
    /// When GDI is out of resources, or `size` is zero.
    pub(crate) fn new(size: u16) -> Result<Self, CallError> {
        Self::of(u32::from(size), u32::from(size))
    }

    /// A surface of `width` by `height` pixels, every pixel zero.
    ///
    /// # Errors
    ///
    /// When GDI is out of resources, a side is zero, or the pixels take more than 4 GB.
    fn of(width: u32, height: u32) -> Result<Self, CallError> {
        // A surface of no pixels has no pixel memory: GDI could answer with a null bits pointer, which `pixels`
        // would make a slice from. Of a larger one than Windows can count the bytes of, it would be too short.
        let sides = i32::try_from(width).ok().zip(i32::try_from(height).ok());
        let bytes = width.checked_mul(height).and_then(|pixels| pixels.checked_mul(4));
        let ((width, height), len) = sides
            .zip(bytes.filter(|bytes| *bytes > 0))
            .ok_or_else(|| windows::core::Error::from(E_INVALIDARG))
            .named("CreateDIBSection")?;
        let header = BITMAPINFO {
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
        let mut bits = std::ptr::null_mut();
        // SAFETY: the header describes the bitmap, and `bits` is a local the call writes. With DIB_RGB_COLORS the call
        // needs no DC.
        let bitmap = unsafe { CreateDIBSection(None, &raw const header, DIB_RGB_COLORS, &raw mut bits, None, 0) }
            .named("CreateDIBSection")?;
        Ok(Self {
            // SAFETY: a bitmap just made, which nothing else owns or deletes.
            bitmap: unsafe { Owned::new(bitmap) },
            bits,
            len: len as usize,
        })
    }

    /// The pixels, each as blue, green, red and alpha.
    fn pixels(&self) -> &[u8] {
        // SAFETY: the bitmap keeps `len` bytes at `bits` for as long as it is alive, which the borrow ensures.
        unsafe { std::slice::from_raw_parts(self.bits.cast::<u8>(), self.len) }
    }

    /// The pixels, to write.
    pub(crate) fn pixels_mut(&mut self) -> &mut [u8] {
        // SAFETY: as for `pixels`, and the borrow is the only one.
        unsafe { std::slice::from_raw_parts_mut(self.bits.cast::<u8>(), self.len) }
    }

    /// The bitmap as windows-rs takes it.
    pub(crate) fn bitmap(&self) -> HBITMAP {
        *self.bitmap
    }

    /// The bitmap, for a call that takes it over.
    pub(crate) fn into_bitmap(self) -> HBITMAP {
        Owned::into_raw(self.bitmap)
    }
}

/// A bitmap that GDI made for this process, deleted when dropped.
#[derive(Debug)]
pub struct Bitmap(Owned<HBITMAP>);

impl Bitmap {
    /// Takes over a bitmap a call made.
    ///
    /// # Safety
    ///
    /// `bitmap` must be a bitmap that nothing else deletes.
    pub(crate) unsafe fn from_raw(bitmap: HBITMAP) -> Self {
        // SAFETY: the caller vouches that the bitmap is this value's alone to delete.
        Self(unsafe { Owned::new(bitmap) })
    }

    /// A bitmap of `pixels`, a square, that Windows can draw over something: each color weighed by its alpha. `None`
    /// for other shapes, or when GDI is out of resources.
    pub(crate) fn weighed(pixels: &Pixels) -> Option<Self> {
        let size = u16::try_from(pixels.width)
            .ok()
            .filter(|_| pixels.width == pixels.height)?;
        let mut surface = Surface::new(size).ok()?;
        let from = pixels.bgra.as_chunks::<4>().0;
        for (into, &[blue, green, red, alpha]) in surface.pixels_mut().as_chunks_mut::<4>().0.iter_mut().zip(from) {
            let weigh = |color: u8| {
                let weighed = (u16::from(color) * u16::from(alpha) + 127) / 255;
                u8::try_from(weighed).unwrap_or(u8::MAX)
            };
            *into = [weigh(blue), weigh(green), weigh(red), alpha];
        }
        // SAFETY: the surface gives its bitmap away, so it is this value's alone to delete.
        Some(unsafe { Self::from_raw(surface.into_bitmap()) })
    }

    /// The bitmap as windows-rs takes it.
    pub(crate) fn get(&self) -> HBITMAP {
        *self.0
    }

    /// Its pixels as 32 bits each. `None` when GDI can't read them all, or a side is zero or longer than `max_side`.
    #[must_use]
    pub fn pixels(&self, max_side: u32) -> Option<Pixels> {
        // SAFETY: the bitmap is this value's, alive while it is borrowed.
        unsafe { read(*self.0, max_side) }
    }
}

/// The pixels of `bitmap` as 32 bits each, read with a memory DC that each thread keeps. `None` when GDI can't read
/// them all, or a side is zero or longer than `max_side`.
///
/// # Safety
///
/// `bitmap` must be a live bitmap, which nothing deletes during the call.
pub(crate) unsafe fn read(bitmap: HBITMAP, max_side: u32) -> Option<Pixels> {
    thread_local! {
        /// Made the first time a thread reads a bitmap and kept, rather than made and deleted for every read.
        static DC: OnceCell<Option<MemoryDc>> = const { OnceCell::new() };
    }
    let mut info = BITMAP::default();
    // SAFETY: the caller vouches for the bitmap, and `info` is a local as large as the call is told.
    let got = unsafe {
        GetObjectW(
            HGDIOBJ::from(bitmap),
            size_u32::<BITMAP>().cast_signed(),
            Some((&raw mut info).cast()),
        )
    };
    if got == 0 {
        return None;
    }
    let (width, height) = (info.bmWidth.unsigned_abs(), info.bmHeight.unsigned_abs());
    if width == 0 || height == 0 || width > max_side || height > max_side {
        return None;
    }
    let mut header = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_u32::<BITMAPINFOHEADER>(),
            biWidth: width.cast_signed(),
            biHeight: -height.cast_signed(),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let (columns, rows) = (width as usize, height as usize);
    let mut bgra = vec![0u8; columns * rows * 4];
    let lines = DC.with(|dc| {
        let dc = dc.get_or_init(|| MemoryDc::new().ok()).as_ref()?;
        // SAFETY: the DC and the bitmap are alive, and `bgra` has room for the 32-bit pixels of the lines `header`
        // asks for.
        Some(unsafe {
            GetDIBits(
                dc.0,
                bitmap,
                0,
                height,
                Some(bgra.as_mut_ptr().cast()),
                &raw mut header,
                DIB_RGB_COLORS,
            )
        })
    })?;
    (lines == height.cast_signed()).then_some(Pixels {
        width: columns,
        height: rows,
        bgra,
    })
}

/// A picture's pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pixels {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// Each pixel as blue, green, red and alpha, row by row from the top, as GDI gives them.
    pub bgra: Vec<u8>,
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A square of `size` pixels, each covered by half.
    pub(crate) fn square(size: u16) -> Coverage {
        Coverage {
            size,
            alpha: vec![128; usize::from(size) * usize::from(size)],
        }
    }

    #[test]
    fn a_bitmap_to_draw_over_something_has_its_colors_weighed_by_their_alpha() {
        let mut pixels = Pixels {
            width: 2,
            height: 2,
            bgra: vec![255, 128, 0, 255, 255, 128, 0, 128, 255, 255, 255, 0, 10, 20, 30, 255],
        };
        let bitmap = Bitmap::weighed(&pixels).expect("a square");
        let weighed = bitmap.pixels(2).expect("its pixels");
        assert_eq!(
            weighed.bgra,
            [255, 128, 0, 255, 128, 64, 0, 128, 0, 0, 0, 0, 10, 20, 30, 255]
        );
        pixels.height = 1;
        assert!(Bitmap::weighed(&pixels).is_none(), "not a square");
    }

    #[test]
    fn a_missing_font_or_no_size_draws_nothing() {
        assert_eq!(glyph(0x41, 16, &["Glint No Such Font"]).ok(), Some(None));
        assert_eq!(glyph(0x41, 0, &["Arial"]).ok(), Some(None));
    }

    #[test]
    fn a_glyph_covers_some_pixels_and_not_others() {
        // Arial is on every Windows. A capital I is a bar in the middle, and the corners stay empty.
        let coverage = glyph(0x49, 32, &["Glint No Such Font", "Arial"])
            .expect("a surface")
            .expect("Arial");
        assert_eq!(coverage.size(), 32);
        assert_eq!(coverage.alpha().len(), 32 * 32);
        assert!(coverage.alpha().iter().any(|&alpha| alpha > 200), "the bar is drawn");
        assert_eq!(coverage.alpha().first(), Some(&0), "the corner is empty");
    }

    #[test]
    fn a_new_surface_is_clear_and_takes_pixels() {
        let mut surface = Surface::new(4).expect("a surface");
        assert!(surface.pixels().iter().all(|&byte| byte == 0));
        surface.pixels_mut().fill(7);
        assert_eq!(surface.pixels().len(), 64);
        assert!(surface.pixels().iter().all(|&byte| byte == 7));
    }

    /// A surface of no pixels has no pixel memory: if GDI answered with a null bits pointer, `pixels` would make a
    /// slice from null.
    #[test]
    fn a_surface_of_no_pixels_is_refused() {
        assert!(Surface::new(0).is_err());
        assert!(Surface::of(0, 3).is_err());
        assert!(Surface::of(1 << 16, 1 << 16).is_err(), "more bytes than Windows counts");
    }

    #[test]
    fn a_bitmap_reads_back_as_drawn() {
        let mut surface = Surface::new(3).expect("a surface");
        // Each pixel differs, so that rows read in the wrong order show. Alpha stays zero, as GDI may not keep it.
        for (at, pixel) in surface.pixels_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let at = u8::try_from(at).expect("nine pixels");
            *pixel = [at, at + 10, at + 20, 0];
        }
        let drawn = surface.pixels().to_vec();
        // SAFETY: the surface hands its bitmap over.
        let bitmap = unsafe { Bitmap::from_raw(surface.into_bitmap()) };
        let pixels = bitmap.pixels(3).expect("GDI reads the bitmap");
        assert_eq!((pixels.width, pixels.height), (3, 3));
        assert_eq!(pixels.bgra, drawn);
        assert!(bitmap.pixels(2).is_none(), "a side longer than allowed");
    }
}
