//! Tests of the shell module.

use super::clipboard::*;
use super::*;

/// A 2 by 2 DIB: red and green on top, blue and white below, as a 40-byte header (or a V5 one with
/// colour masks, repeated after it with `repeat` as Windows does) and its rows, bottom-up unless
/// `top_down`; 32-bit pixels carry `alpha`.
fn dib_with(bits: u16, v5: bool, top_down: bool, alpha: u8, repeat: bool) -> Vec<u8> {
    let masks = [0x00ff_0000u32, 0x0000_ff00, 0x0000_00ff];
    let mut d = Vec::new();
    d.extend((if v5 { 124u32 } else { 40 }).to_le_bytes());
    d.extend(2i32.to_le_bytes());
    d.extend((if top_down { -2i32 } else { 2 }).to_le_bytes());
    d.extend(1u16.to_le_bytes());
    d.extend(bits.to_le_bytes());
    d.extend((if v5 { 3u32 } else { 0 }).to_le_bytes());
    d.extend([0u8; 20]);
    if v5 {
        for mask in masks.into_iter().chain([0xff00_0000]) {
            d.extend(mask.to_le_bytes());
        }
        d.resize(124, 0);
        if repeat {
            d.extend(masks.iter().flat_map(|m| m.to_le_bytes()));
        }
    }
    // Blue, green, red bytes.
    let (top, bottom) = ([[0, 0, 255], [0, 255, 0]], [[255, 0, 0], [255, 255, 255]]);
    for row in if top_down { [top, bottom] } else { [bottom, top] } {
        let mut line: Vec<u8> = Vec::new();
        for px in row {
            line.extend(px);
            if bits == 32 {
                line.push(alpha);
            }
        }
        line.resize(line.len().div_ceil(4) * 4, 0);
        d.extend(line);
    }
    d
}

fn dib(bits: u16, v5: bool, top_down: bool, alpha: u8) -> Vec<u8> {
    dib_with(bits, v5, top_down, alpha, false)
}

fn pixels(png: &[u8]) -> Vec<u8> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
    let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgba).unwrap();
    assert_eq!((info.width, info.height, info.color_type), (2, 2, png::ColorType::Rgba));
    rgba
}

#[test]
fn makes_pngs_of_bitmaps() {
    let opaque = |a: u8| vec![255, 0, 0, a, 0, 255, 0, a, 0, 0, 255, a, 255, 255, 255, a];
    // 24-bit, bottom-up, as a screenshot is.
    assert_eq!(pixels(&dib_to_png(&dib(24, false, false, 0)).unwrap()), opaque(255));
    // 32-bit with an alpha a V5 header vouches for, top-down.
    assert_eq!(pixels(&dib_to_png(&dib(32, true, true, 128)).unwrap()), opaque(128));
    // A plain 32-bit DIB leaves alpha 0: it's opaque, not invisible.
    assert_eq!(pixels(&dib_to_png(&dib(32, false, false, 0)).unwrap()), opaque(255));
    // Windows' own CF_DIBV5 of a bitmap: its masks again after the header, then the pixels.
    assert_eq!(
        pixels(&dib_to_png(&dib_with(32, true, false, 0, true)).unwrap()),
        opaque(255)
    );
    // Paletted, or cut short: no PNG, so a .bmp of it as it is.
    let paletted = dib(8, false, false, 0);
    assert!(dib_to_png(&paletted).is_none());
    let full = dib(24, false, false, 0);
    assert!(dib_to_png(&full[..full.len() - 3]).is_none());
    let bmp = dib_to_bmp(&full);
    assert_eq!(&bmp[..2], b"BM");
    assert_eq!(
        u32::from_le_bytes(bmp[2..6].try_into().unwrap()) as usize,
        14 + full.len()
    );
    assert_eq!(u32::from_le_bytes(bmp[10..14].try_into().unwrap()), 14 + 40);
    assert_eq!(dib_pixels_at(&paletted), Some(40 + 4 * 256));
}

#[test]
fn quarter_turns_go_round() {
    for start in 1..=8 {
        let mut at = start;
        for _ in 0..4 {
            at = imp::pictures::turn(at, true);
        }
        assert_eq!(at, start, "four turns of {start}");
        assert_eq!(
            imp::pictures::turn(imp::pictures::turn(start, true), false),
            start,
            "a turn and back from {start}"
        );
    }
    // As taken, then turned right: the viewer turns it a quarter clockwise (EXIF 6).
    assert_eq!(imp::pictures::turn(1, true), 6);
    assert_eq!(imp::pictures::turn(0, false), 8);
}

#[test]
fn draws_drag_preview_card_with_badge() {
    let side = 96;
    let icon = vec![255u8; 16 * 16 * 4];
    let mut single = vec![0u8; side * side * 4];
    let mut multi = vec![0u8; side * side * 4];
    imp::drag::draw_drag_card(&mut single, side, &icon, 16, 16, 1);
    imp::drag::draw_drag_card(&mut multi, side, &icon, 16, 16, 12);
    // Center of the card is opaque/translucent; multi-item card also draws the stacked card and badge.
    assert!(single[(44 * side + 44) * 4 + 3] > 200);
    assert_ne!(single, multi);
}

#[test]
fn a_busy_clipboard_is_waited_for_with_growing_pauses_for_about_a_second() {
    use std::time::Duration;
    let ms = Duration::from_millis;
    let mut pauses = Vec::new();
    let (mut waited, mut last) = (Duration::ZERO, None);
    while let Some(pause) = clipboard_pause(waited, last) {
        pauses.push(pause);
        waited += pause;
        last = Some(pause);
    }
    assert_eq!(pauses[..7], [ms(5), ms(10), ms(20), ms(40), ms(80), ms(160), ms(200)]);
    assert!(pauses.iter().all(|&p| p <= ms(200)));
    assert_eq!(waited, CLIPBOARD_PATIENCE, "the waits add up to the patience exactly");
}

#[test]
fn a_clipboard_call_is_tried_again_while_busy_and_not_after_another_error() {
    use std::cell::Cell;
    use std::time::Duration;
    let run = |busy_for: usize, then: fn() -> Result<u8, Error>| {
        let (tries, waited) = (Cell::new(0usize), Cell::new(Duration::ZERO));
        let answer = crate::host::async_runtime::block_on(patiently(
            || {
                tries.set(tries.get() + 1);
                let answer = if tries.get() <= busy_for {
                    Err(Error::ClipboardBusy)
                } else {
                    then()
                };
                async move { answer }
            },
            |wait| {
                waited.set(waited.get() + wait);
                async {}
            },
        ));
        (answer, tries.get(), waited.get())
    };
    // Held by another app for three tries, then free: the fourth try reads it.
    let (answer, tries, waited) = run(3, || Ok(7));
    assert!(matches!(answer, Ok(7)), "{answer:?}");
    assert_eq!((tries, waited), (4, Duration::from_millis(5 + 10 + 20)));
    // Another error is said at once.
    let (answer, tries, waited) = run(0, || Err(Error::OutOfMemory));
    assert!(matches!(answer, Err(Error::OutOfMemory)), "{answer:?}");
    assert_eq!((tries, waited), (1, Duration::ZERO));
    // Held for good: tried for the whole patience, then said.
    let (answer, tries, waited) = run(usize::MAX, || Ok(0));
    assert!(matches!(answer, Err(Error::ClipboardBusy)), "{answer:?}");
    assert!(tries > 5);
    assert_eq!(waited, CLIPBOARD_PATIENCE);
}

#[test]
fn dropped_files_keep_names_that_are_not_unicode() {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    use windows::Win32::UI::Shell::HDROP;
    use windows::core::Owned;
    let units = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    let paths = vec![
        PathBuf::from(OsString::from_wide(
            &[units(r"C:\a"), vec![0xD800], units("b.txt")].concat(),
        )),
        PathBuf::from(OsString::from_wide(
            &[units(r"C:\dir"), vec![0xDC00], units("x")].concat(),
        )),
        PathBuf::from(r"C:\plain.txt"),
    ];
    let bytes = imp::clipboard::drop_files(&paths);
    // SAFETY: the block is made here with room for the bytes and filled while it is locked; it holds a CF_HDROP block
    // while it is read, and `Owned` frees it once.
    let read = unsafe {
        let block = Owned::new(GlobalAlloc(GMEM_MOVEABLE, bytes.len()).unwrap());
        let at = GlobalLock(*block).cast::<u8>();
        assert!(!at.is_null());
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), at, bytes.len());
        let _ = GlobalUnlock(*block);
        imp::clipboard::dropped(HDROP(block.0))
    };
    assert_eq!(read, paths);
}
