//! Dragging files out: the drag loop Windows runs, and the picture that follows the pointer (the first item's
//! thumbnail or icon on a card, with a count when there are several).

use super::super::Error;
use super::hwnd;
use glint_model::num::{nearest_f32, saturating_u8, size_u32};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{COLORREF, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP, HGDIOBJ,
};
use windows::Win32::System::Com::{IBindCtx, IDataObject};
use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, IDropSource};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, DSH_ALLOWDROPDESCRIPTIONTEXT, IDragSourceHelper2, ILCreateFromPathW, ILFree,
    IShellItemImageFactory, SHCreateItemFromParsingName, SHCreateShellItemArrayFromIDLists, SHDRAGIMAGE, SHDoDragDrop,
    SIIGBF_ICONONLY, SIIGBF_INCACHEONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};
use windows::core::{GUID, HSTRING, create_instance};

/// Runs on the UI thread (OLE is initialized there and the drag loop needs it).
///
/// # Errors
///
/// When the shell items or the drag data can't be made, or the drag fails.
pub fn start_drag(owner: isize, paths: &[PathBuf], copy_only: bool) -> Result<String, Error> {
    // SAFETY: this is the UI thread, where OLE is initialized, as `attach_drag_image` and the drag loop need. Each
    // ID list comes from `ILCreateFromPathW` and is freed once below, after the data object made from them (which
    // keeps its own copies) is done with; none that is null is used.
    unsafe {
        // The drag drops wherever the pointer is once the button is up, so if it was released while
        // this request was on its way, don't start: that would drop at once, under the pointer.
        let primary = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
            VK_RBUTTON
        } else {
            VK_LBUTTON
        };
        if GetAsyncKeyState(i32::from(primary.0)) >= 0 {
            return Ok("released".into());
        }
        let pidls: Vec<*mut ITEMIDLIST> = paths
            .iter()
            .map(|p| ILCreateFromPathW(&HSTRING::from(p.as_os_str())))
            .collect();
        let dragged = (|| {
            if pidls.iter().any(|p| p.is_null()) {
                return Err(Error::ItemsNotFound);
            }
            let list: Vec<*const ITEMIDLIST> = pidls.iter().map(|&p| p.cast_const()).collect();
            // The shell's data object carries every format Explorer offers (file list, shell IDs…).
            let data: IDataObject = SHCreateShellItemArrayFromIDLists(&list)
                .and_then(|items| items.BindToHandler(None::<&IBindCtx>, &BHID_DataObject))?;
            attach_drag_image(&data, paths);
            let allowed = if copy_only {
                DROPEFFECT_COPY
            } else {
                DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK
            };
            let effect = SHDoDragDrop(Some(hwnd(owner)), &data, None::<&IDropSource>, allowed)?;
            Ok(if effect.0 & DROPEFFECT_MOVE.0 != 0 {
                "move"
            } else if effect.0 & DROPEFFECT_COPY.0 != 0 {
                "copy"
            } else if effect.0 & DROPEFFECT_LINK.0 != 0 {
                "link"
            } else {
                "none"
            }
            .to_string())
        })();
        for pidl in pidls.into_iter().filter(|p| !p.is_null()) {
            ILFree(Some(pidl.cast_const()));
        }
        dragged
    }
}

/// Attaches a Windows 11-style translucent drag preview card (the first item's cached thumbnail
/// or icon, a stacked card behind it when dragging several items, and a count badge) plus
/// `DSH_ALLOWDROPDESCRIPTIONTEXT` so targets show "Move to Desktop", "Copy to Documents", etc.
///
/// # Safety
/// Must be called on the thread `data` was made on, with COM initialized there.
unsafe fn attach_drag_image(data: &IDataObject, paths: &[PathBuf]) {
    // SAFETY: COM calls on a live data object and a helper made here; the bitmap is the helper's once it takes it,
    // and deleted here when it doesn't.
    unsafe {
        const CLSID_DRAG_DROP_HELPER: GUID = GUID::from_u128(0x4657278a_411b_11d2_839a_00c04fd918d0);
        let Some(first) = paths.first() else { return };
        let Ok(helper) = create_instance::<IDragSourceHelper2>(&CLSID_DRAG_DROP_HELPER) else {
            return;
        };
        let _ = helper.SetFlags(DSH_ALLOWDROPDESCRIPTIONTEXT.0 as u32);
        if let Some(drag_img) = make_drag_bitmap(first, paths.len())
            && helper.InitializeFromBitmap(&raw const drag_img, data).is_err()
        {
            let _ = DeleteObject(HGDIOBJ(drag_img.hbmpDragImage.0));
        }
    }
}

/// Reads an HBITMAP's top-down 32-bit BGRA pixels (up to 64×64) for the drag card.
///
/// # Safety
/// `bitmap` must be a bitmap that stays valid for the call.
unsafe fn bitmap_bgra(bitmap: HBITMAP) -> Option<(usize, usize, Vec<u8>)> {
    // SAFETY: `bitmap` is a live bitmap of the caller's; `bgra` has room for the `w` by `h` 32-bit pixels `info`
    // asks GetDIBits for.
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(
            HGDIOBJ(bitmap.0),
            size_u32::<BITMAP>().cast_signed(),
            Some((&raw mut bm).cast()),
        ) == 0
        {
            return None;
        }
        let (width, height) = (bm.bmWidth.unsigned_abs(), bm.bmHeight.unsigned_abs());
        if width == 0 || height == 0 || width > 256 || height > 256 {
            return None;
        }
        let (w, h) = (width as usize, height as usize);
        let mut info = BITMAPINFO {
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
        let mut bgra = vec![0u8; w * h * 4];
        let dc = CreateCompatibleDC(None);
        let got = GetDIBits(
            dc,
            bitmap,
            0,
            height,
            Some(bgra.as_mut_ptr().cast()),
            &raw mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        if got == 0 {
            return None;
        }
        // Opaque thumbnails (like JPEGs) come with alpha 0 everywhere: premultiply / make opaque.
        if bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
            for p in bgra.as_chunks_mut::<4>().0 {
                p[3] = 255;
            }
        } else if bgra
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] > p[3] || p[1] > p[3] || p[2] > p[3])
        {
            for p in bgra.as_chunks_mut::<4>().0 {
                let a = u32::from(p[3]);
                p[0] = ((u32::from(p[0]) * a + 127) / 255).to_le_bytes()[0];
                p[1] = ((u32::from(p[1]) * a + 127) / 255).to_le_bytes()[0];
                p[2] = ((u32::from(p[2]) * a + 127) / 255).to_le_bytes()[0];
            }
        }
        Some((w, h, bgra))
    }
}

/// Builds a 96×96 premultiplied ARGB DIB section for `SHDRAGIMAGE`. Uses `SIIGBF_INCACHEONLY`
/// first and falls back to `SIIGBF_ICONONLY` so it never blocks the UI thread.
///
/// # Safety
/// Must be called on a thread where COM is initialized. The bitmap in what it returns is the caller's, to hand to a
/// drag helper or to delete.
unsafe fn make_drag_bitmap(first: &Path, count: usize) -> Option<SHDRAGIMAGE> {
    const SIDE: i32 = 96;
    // SAFETY: shell and GDI calls on objects made here, each handed its own live locals.
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(&HSTRING::from(first.as_os_str()), None::<&IBindCtx>).ok()?;
        let ask = SIZE { cx: 56, cy: 56 };
        let hbmp = factory
            .GetImage(ask, SIIGBF_INCACHEONLY)
            .or_else(|_| factory.GetImage(ask, SIIGBF_ICONONLY))
            .ok()?;
        let extracted = bitmap_bgra(hbmp);
        let _ = DeleteObject(HGDIOBJ(hbmp.0));
        let (iw, ih, icon) = extracted?;

        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_u32::<BITMAPINFOHEADER>(),
                biWidth: SIDE,
                biHeight: -SIDE,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let dc = CreateCompatibleDC(None);
        let dib = CreateDIBSection(Some(dc), &raw const info, DIB_RGB_COLORS, &raw mut bits, None, 0).ok();
        let _ = DeleteDC(dc);
        let dib = dib?;
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(dib.0));
            return None;
        }
        let side = SIDE.cast_unsigned() as usize;
        let canvas = std::slice::from_raw_parts_mut(bits.cast::<u8>(), side * side * 4);
        draw_drag_card(canvas, side, &icon, iw, ih, count);

        Some(SHDRAGIMAGE {
            sizeDragImage: SIZE { cx: SIDE, cy: SIDE },
            ptOffset: POINT { x: 44, y: 52 },
            hbmpDragImage: dib,
            crColorKey: COLORREF(0xFF00_FF00),
        })
    }
}

/// A straight (blue, green, red, alpha) colour.
type Bgra = (u8, u8, u8, u8);

/// Over-blends `color` onto the pixel at (`x`, `y`) of a `side` wide premultiplied BGRA buffer; a
/// pixel outside it, or one with no alpha, is left alone.
fn blend(canvas: &mut [u8], side: usize, x: usize, y: usize, color: Bgra) {
    let (blue, green, red, alpha) = color;
    if x >= side || y >= side || alpha == 0 {
        return;
    }
    let idx = (y * side + x) * 4;
    let inv = 255 - u32::from(alpha);
    // Source is straight (blue, green, red, alpha); convert to premultiplied and over-blend.
    let sb = (u32::from(blue) * u32::from(alpha) + 127) / 255;
    let sg = (u32::from(green) * u32::from(alpha) + 127) / 255;
    let sr = (u32::from(red) * u32::from(alpha) + 127) / 255;
    canvas[idx] = (sb + (u32::from(canvas[idx]) * inv + 127) / 255).min(255) as u8;
    canvas[idx + 1] = (sg + (u32::from(canvas[idx + 1]) * inv + 127) / 255).min(255) as u8;
    canvas[idx + 2] = (sr + (u32::from(canvas[idx + 2]) * inv + 127) / 255).min(255) as u8;
    canvas[idx + 3] = (u32::from(alpha) + (u32::from(canvas[idx + 3]) * inv + 127) / 255).min(255) as u8;
}

/// Draws the rounded rectangle `(x0, y0, width, height)` with corner radius `rad`, `fill` inside and `border`
/// at its edge, anti-aliased.
fn rounded_rect(
    canvas: &mut [u8],
    side: usize,
    (x0, y0, width, height): (usize, usize, usize, usize),
    rad: f32,
    fill: Bgra,
    border: Bgra,
) {
    for y in y0..y0 + height {
        for x in x0..x0 + width {
            let lx = nearest_f32(x - x0) + 0.5;
            let ly = nearest_f32(y - y0) + 0.5;
            let dx = (lx - rad).max(0.0).max(lx - (nearest_f32(width) - rad));
            let dy = (ly - rad).max(0.0).max(ly - (nearest_f32(height) - rad));
            let dist = (dx * dx + dy * dy).sqrt() - rad;
            if dist <= 0.5 {
                let edge_cov = (0.5 - dist).clamp(0.0, 1.0);
                let inner = (dist + 1.0).clamp(0.0, 1.0);
                let blue = saturating_u8(f32::from(fill.0) * (1.0 - inner) + f32::from(border.0) * inner);
                let green = saturating_u8(f32::from(fill.1) * (1.0 - inner) + f32::from(border.1) * inner);
                let red = saturating_u8(f32::from(fill.2) * (1.0 - inner) + f32::from(border.2) * inner);
                let alpha = saturating_u8((f32::from(fill.3) * (1.0 - inner) + f32::from(border.3) * inner) * edge_cov);
                blend(canvas, side, x, y, (blue, green, red, alpha));
            }
        }
    }
}

/// Draws the `iw` × `ih` straight BGRA `icon`, centered inside the main card (10..78, 14..82).
fn draw_card_icon(canvas: &mut [u8], side: usize, icon: &[u8], iw: usize, ih: usize) {
    let ox = 10 + (68usize.saturating_sub(iw)) / 2;
    let oy = 14 + (68usize.saturating_sub(ih)) / 2;
    for y in 0..ih.min(68) {
        for x in 0..iw.min(68) {
            let s = (y * iw + x) * 4;
            let sa = u32::from(icon[s + 3]);
            if sa == 0 {
                continue;
            }
            let dx = ox + x;
            let dy = oy + y;
            if dx >= side || dy >= side {
                continue;
            }
            let d = (dy * side + dx) * 4;
            // Slightly translucent (92% opacity) so the drag ghost feels weightless.
            let sa = (sa * 235 + 127) / 255;
            let sb = (u32::from(icon[s]) * 235 + 127) / 255;
            let sg = (u32::from(icon[s + 1]) * 235 + 127) / 255;
            let sr = (u32::from(icon[s + 2]) * 235 + 127) / 255;
            let inv = 255 - sa;
            canvas[d] = (sb + (u32::from(canvas[d]) * inv + 127) / 255).min(255) as u8;
            canvas[d + 1] = (sg + (u32::from(canvas[d + 1]) * inv + 127) / 255).min(255) as u8;
            canvas[d + 2] = (sr + (u32::from(canvas[d + 2]) * inv + 127) / 255).min(255) as u8;
            canvas[d + 3] = (sa + (u32::from(canvas[d + 3]) * inv + 127) / 255).min(255) as u8;
        }
    }
}

/// Draws the pill with the number of items (99+ past 99) in the bottom-right corner of the card.
fn draw_count_pill(canvas: &mut [u8], side: usize, count: usize) {
    let label = if count > 99 {
        "99+".to_string()
    } else {
        count.to_string()
    };
    let chars: Vec<char> = label.chars().collect();
    let text_w = chars.len() * 6 - 1;
    let pill_w = (text_w + 10).max(20);
    let pill_h = 17;
    let px = (78 + 8usize).saturating_sub(pill_w);
    let py = 82 - pill_h + 6;
    // Glint pink accent (#db2777 -> BGR: 119, 39, 219).
    rounded_rect(
        canvas,
        side,
        (px, py, pill_w, pill_h),
        8.5,
        (119, 39, 219, 248),
        (255, 255, 255, 220),
    );
    let tx = px + (pill_w - text_w) / 2;
    let ty = py + (pill_h - 7) / 2;
    for (i, ch) in chars.into_iter().enumerate() {
        let glyph = digit_glyph(ch);
        for (row, &bits) in glyph.iter().enumerate() {
            for col in 0..5 {
                if (bits >> (4 - col)) & 1 != 0 {
                    blend(canvas, side, tx + i * 6 + col, ty + row, (255, 255, 255, 255));
                }
            }
        }
    }
}

/// Draws the translucent rounded drag card, optional stacked back-card, centered icon/thumbnail,
/// and multi-item count pill into a `side × side` premultiplied BGRA buffer.
pub(in crate::shell) fn draw_drag_card(
    canvas: &mut [u8],
    side: usize,
    icon: &[u8],
    iw: usize,
    ih: usize,
    count: usize,
) {
    // Back stacked card when dragging multiple items.
    if count > 1 {
        rounded_rect(
            canvas,
            side,
            (18, 8, 68, 68),
            10.0,
            (42, 42, 46, 175),
            (120, 120, 130, 195),
        );
    }
    // Main translucent card.
    rounded_rect(
        canvas,
        side,
        (10, 14, 68, 68),
        10.0,
        (32, 32, 36, 215),
        (110, 110, 120, 225),
    );
    draw_card_icon(canvas, side, icon, iw, ih);
    // Count pill badge in the bottom-right corner when dragging multiple items.
    if count > 1 {
        draw_count_pill(canvas, side, count);
    }
}

fn digit_glyph(ch: char) -> [u8; 7] {
    match ch {
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        _ => [0; 7],
    }
}
