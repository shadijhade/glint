//! Drawing in memory with GDI, for a glyph of an icon font as how much of each pixel it covers.

use crate::abi::size_u32;
use crate::error::{CallError, Named};
use std::ffi::c_void;
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, CreateCompatibleDC,
    CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CENTER, DT_NOPREFIX,
    DT_SINGLELINE, DT_VCENTER, DeleteDC, DrawTextW, FW_NORMAL, GdiFlush, GetTextFaceW, HBITMAP, HDC, HGDIOBJ,
    OUT_DEFAULT_PRECIS, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::core::{Free, HSTRING, Owned};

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
        let name = HSTRING::from(*face);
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
            continue;
        }
        // SAFETY: a font just made, which nothing else owns or deletes.
        let font = unsafe { Owned::new(font) };
        let _font_in = Selected::new(&dc, &font);
        // GDI picks another font for one that isn't there, and only the named font itself will do.
        if dc.text_face() != *name {
            continue;
        }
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

/// A 32-bit bitmap, `size` pixels square and top-down, whose pixels are in this process's memory while it is alive.
pub(crate) struct Surface {
    bitmap: Owned<HBITMAP>,
    bits: *mut c_void,
    size: u16,
}

impl Surface {
    /// A surface `size` pixels square, every pixel zero.
    ///
    /// # Errors
    ///
    /// When GDI is out of resources, or `size` is zero.
    pub(crate) fn new(size: u16) -> Result<Self, CallError> {
        let header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_u32::<BITMAPINFOHEADER>(),
                biWidth: i32::from(size),
                biHeight: -i32::from(size),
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
            size,
        })
    }

    /// How many bytes the pixels take, four for each.
    fn len(&self) -> usize {
        usize::from(self.size) * usize::from(self.size) * 4
    }

    /// The pixels, each as blue, green, red and alpha.
    fn pixels(&self) -> &[u8] {
        // SAFETY: the bitmap keeps `len()` bytes at `bits` for as long as it is alive, which the borrow ensures.
        unsafe { std::slice::from_raw_parts(self.bits.cast::<u8>(), self.len()) }
    }

    /// The pixels, to write.
    pub(crate) fn pixels_mut(&mut self) -> &mut [u8] {
        // SAFETY: as for `pixels`, and the borrow is the only one.
        unsafe { std::slice::from_raw_parts_mut(self.bits.cast::<u8>(), self.len()) }
    }

    /// The bitmap as windows-rs takes it.
    pub(crate) fn bitmap(&self) -> HBITMAP {
        *self.bitmap
    }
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
}
