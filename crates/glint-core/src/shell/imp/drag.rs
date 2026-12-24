//! Dragging files out: the drag loop Windows runs, and the picture that follows the pointer (the first item's
//! thumbnail or icon on a card, with a count when there are several). Also dropping them on a program.

use super::super::{DragOutcome, Error};
use glint_model::num::{nearest_f32, saturating_u8};
use glint_win::input;
use glint_win::shell::drag::{DataObject, DragPicture, DropEffect};
use glint_win::shell::{PictureKind, ShellItem, ShellItems};
use glint_win::window::Hwnd;
use std::path::{Path, PathBuf};

/// Runs on the UI thread (OLE is initialized there and the drag loop needs it).
///
/// # Errors
///
/// When the shell items or the drag data can't be made, or the drag fails.
pub(crate) fn start_drag(owner: isize, paths: &[PathBuf], allowed: DropEffect) -> Result<DragOutcome, Error> {
    // The drag drops wherever the pointer is once the button is up, so if it was released while
    // this request was on its way, don't start: that would drop at once, under the pointer.
    if !input::primary_button_down() {
        return Ok(DragOutcome::Released);
    }
    // The shell's data object carries every format Explorer offers (file list, shell IDs…).
    let data = DataObject::of(&ShellItems::from_paths(paths)?)?;
    if let Some(picture) = paths.first().and_then(|first| drag_picture(first, paths.len())) {
        data.show_picture(&picture);
    }
    // Making the data takes its time on a slow drive, and the button may be up by now.
    if !input::primary_button_down() {
        return Ok(DragOutcome::Released);
    }
    let effect = data.drag(Some(Hwnd::from_raw(owner)), allowed)?;
    Ok(if effect.contains(DropEffect::MOVE) {
        DragOutcome::Moved
    } else if effect.contains(DropEffect::COPY) {
        DragOutcome::Copied
    } else if effect.contains(DropEffect::LINK) {
        DragOutcome::Linked
    } else {
        DragOutcome::NoEffect
    })
}

/// Drops `files` on `target`, for [`super::super::drop_on`]. The calling thread has OLE and lasts.
///
/// # Errors
///
/// When the shell can't find an item, or `target` doesn't take the files.
pub(crate) fn drop_on(target: &Path, files: &[PathBuf]) -> Result<(), Error> {
    let data = DataObject::of(&ShellItems::from_paths(files)?)?;
    data.drop_on(&ShellItems::from_paths(&[target.to_path_buf()])?)?;
    Ok(())
}

/// A Windows 11-style translucent drag preview card, 96 pixels square: the first item's cached thumbnail or icon, a
/// stacked card behind it when dragging several items, and a count badge. Only the thumbnail cache is asked, and then
/// the icon, so that the UI thread never waits on a thumbnail handler.
fn drag_picture(first: &Path, count: usize) -> Option<DragPicture> {
    const SIDE: u16 = 96;
    let item = ShellItem::from_path(first).ok()?;
    let mut icon = item
        .picture(56, PictureKind::IN_CACHE_ONLY)
        .or_else(|_| item.picture(56, PictureKind::ICON_ONLY))
        .ok()?
        .pixels(256)?;
    premultiply(&mut icon.bgra);
    let side = usize::from(SIDE);
    let mut pixels = vec![0; side * side * 4];
    draw_drag_card(&mut pixels, side, &icon.bgra, icon.width, icon.height, count);
    Some(DragPicture {
        side: SIDE,
        pixels,
        pointer: (44, 52),
    })
}

/// Premultiplies a thumbnail's colors by its alpha unless they already are, and makes it opaque when it has no alpha
/// at all.
fn premultiply(bgra: &mut [u8]) {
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
            let dist = dx.hypot(dy) - rad;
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
