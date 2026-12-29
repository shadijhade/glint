use super::clipboard::*;
use super::file_op::{that_move, transfer};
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
fn a_header_with_huge_dimensions_is_refused_not_overflowed() {
    // A header another process wrote: any width, height and bit count, which multiply past usize.
    let mut huge = vec![0u8; 40];
    huge[0..4].copy_from_slice(&40u32.to_le_bytes());
    huge[4..8].copy_from_slice(&i32::MAX.to_le_bytes());
    huge[8..12].copy_from_slice(&i32::MAX.to_le_bytes());
    huge[14..16].copy_from_slice(&64u16.to_le_bytes());
    assert_eq!(dib_pixels_at(&huge), None);
}

#[test]
fn a_photo_whose_orientation_cannot_be_read_is_not_turned() {
    use imp::pictures::turned_orientation;
    assert_eq!(turned_orientation(None, QuarterTurn::Clockwise), None);
    assert_eq!(turned_orientation(Some(3), QuarterTurn::Clockwise), Some(8));
}

#[test]
fn quarter_turns_go_round() {
    use imp::pictures::orientation_after;
    for start in 1..=8 {
        let mut at = start;
        for _ in 0..4 {
            at = orientation_after(at, QuarterTurn::Clockwise);
        }
        assert_eq!(at, start, "four turns of {start}");
        assert_eq!(
            orientation_after(
                orientation_after(start, QuarterTurn::Clockwise),
                QuarterTurn::Counterclockwise
            ),
            start,
            "a turn and back from {start}"
        );
    }
    // As taken, then turned right: the viewer turns it a quarter clockwise (EXIF 6).
    assert_eq!(orientation_after(1, QuarterTurn::Clockwise), 6);
    assert_eq!(orientation_after(0, QuarterTurn::Counterclockwise), 8);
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

/// The sweep of extracted copies asks on a thread without a window, and the rest of Glint on the UI thread.
#[test]
fn files_put_on_the_clipboard_are_there_for_every_thread_until_it_is_cleared() {
    glint_win::clipboard::testing::with_own_clipboard(
        "shell::tests::files_put_on_the_clipboard_are_there_for_every_thread_until_it_is_cleared",
        || {
            let paths = [r"C:\a\one.txt", r"C:\a\two"].map(PathBuf::from).to_vec();
            for mode in [ClipboardMode::Copy, ClipboardMode::Cut] {
                imp::set_clipboard_files(&paths, mode).unwrap();
                let paths = paths.clone();
                assert_eq!(imp::clipboard_files().unwrap(), Some(ClipboardFiles { paths, mode }));
            }
            let elsewhere = std::thread::spawn(clipboard_paths).join().unwrap().unwrap();
            assert_eq!(elsewhere, [r"C:\a\one.txt", r"C:\a\two"]);
            imp::clear_clipboard().unwrap();
            assert_eq!(imp::clipboard_files().unwrap(), None);
        },
    );
}

/// A program that knows PNG takes that, and another the bitmap: both are the picture in the file, the right way up.
#[test]
fn a_picture_is_put_on_the_clipboard_as_it_is_in_its_file() {
    glint_win::clipboard::testing::with_own_clipboard(
        "shell::tests::a_picture_is_put_on_the_clipboard_as_it_is_in_its_file",
        || {
            // Red and green on top, blue and nothing at all below.
            let rgba = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 0, 0, 0, 0];
            let folder = crate::testing::Scratch::new("copied-picture");
            let file = folder.path().join("four.png");
            std::fs::write(&file, png_of(2, 2, &rgba, png::Compression::Fast).unwrap()).unwrap();
            imp::Copied::read(&file).unwrap().to_clipboard().unwrap();
            let Some(Clip::Png(png)) = imp::clipboard_content().unwrap() else {
                panic!("there is no PNG");
            };
            assert_eq!(pixels(&png), rgba);
            let format = glint_win::clipboard::Format::DIBV5;
            let bitmap = glint_win::clipboard::Clipboard::open().unwrap().bytes(format).unwrap();
            assert_eq!(pixels(&dib_to_png(&bitmap).unwrap()), rgba);
            // What isn't a picture leaves the clipboard alone.
            std::fs::write(&file, "no picture").unwrap();
            assert!(imp::Copied::read(&file).is_err());
            assert!(matches!(imp::clipboard_content(), Ok(Some(Clip::Png(_)))));
        },
    );
}

/// A photo taken with the camera on its side is saved as the sensor saw it, with a word on how to turn it.
#[test]
fn a_photo_is_copied_the_way_up_it_is_shown() {
    // The fields of a TIFF: which, of what type (3 is a short, 4 a long), how many, and the value or where it is.
    let fields: [(u16, u16, u32, u32); 10] = [
        (256, 3, 1, 2),
        (257, 3, 1, 1),
        (258, 3, 3, 134),
        (259, 3, 1, 1),
        (262, 3, 1, 2),
        (273, 4, 1, 140),
        // To be turned a quarter clockwise.
        (274, 3, 1, 6),
        (277, 3, 1, 3),
        (278, 3, 1, 1),
        (279, 4, 1, 6),
    ];
    let mut photo = b"II\x2a\0\x08\0\0\0\x0a\0".to_vec();
    for (tag, kind, many, value) in fields {
        photo.extend(tag.to_le_bytes());
        photo.extend(kind.to_le_bytes());
        photo.extend(many.to_le_bytes());
        photo.extend(value.to_le_bytes());
    }
    photo.extend([0; 4]);
    photo.extend([8, 0, 8, 0, 8, 0]);
    // Red, and blue to the right of it.
    photo.extend([255, 0, 0, 0, 0, 255]);
    let folder = crate::testing::Scratch::new("copied-photo");
    let file = folder.path().join("photo.tif");
    std::fs::write(&file, photo).unwrap();
    assert_eq!(decoded_size(&file).unwrap(), (1, 2));
    let Decoded { own, pixels: shown } = decoded(&file).unwrap();
    assert_eq!((own, shown.width, shown.height), ((1, 2), 1, 2));
    assert_eq!(shown.bgra, [0, 0, 255, 255, 255, 0, 0, 255], "red is above blue");
}

/// Windows' codec for it comes with extensions that not every PC has, and gets 10 bits and what is see-through wrong.
#[test]
fn an_avif_is_read_in_its_own_colors_with_windows_codec_and_without_it() {
    use crate::avif::testing::{QUARTERS, SEE_THROUGH, TEN_BITS, quarters};
    let folder = crate::testing::Scratch::new("decoded-avif");
    for (name, file) in [
        ("photo.avif", QUARTERS),
        ("ten bits.avif", TEN_BITS),
        ("ten bits.jpg", TEN_BITS),
    ] {
        let path = folder.path().join(name);
        std::fs::write(&path, file).unwrap();
        assert_eq!(decoded_size(&path).unwrap(), (48, 32), "{name}");
        let Decoded { own, pixels } = decoded(&path).unwrap();
        assert_eq!((own, pixels.width, pixels.height), ((48, 32), 48, 32), "{name}");
        assert_eq!(quarters(&pixels, 2), "rgby", "{name}");
    }
    let half = folder.path().join("half.avif");
    std::fs::write(&half, SEE_THROUGH).unwrap();
    let pixels = decoded(&half).unwrap().pixels;
    assert_eq!([pixels.bgra[3], pixels.bgra[47 * 4 + 3]], [255, 0]);
    let cut = folder.path().join("cut.avif");
    std::fs::write(&cut, &QUARTERS[..200]).unwrap();
    assert!(decoded(&cut).is_err());
}

/// The sweep of extracted copies deletes by the answer, so a clipboard it can't read may not pass for an empty one.
#[test]
fn a_busy_clipboard_is_not_taken_for_an_empty_one() {
    glint_win::clipboard::testing::with_own_clipboard(
        "shell::tests::a_busy_clipboard_is_not_taken_for_an_empty_one",
        || {
            let mut clipboard = glint_win::clipboard::Clipboard::open().unwrap();
            clipboard.empty().unwrap();
            assert!(matches!(clipboard_paths(), Err(Error::ClipboardBusy)));
            drop(clipboard);
            assert_eq!(clipboard_paths().unwrap(), Vec::<String>::new());
        },
    );
}

/// Excel's cells come with a picture of themselves, and a paste makes a text file of them.
#[test]
fn the_clipboards_kind_is_what_a_paste_would_make_a_file_of() {
    use glint_model::aware::{Clip, copied_hash};
    use glint_win::clipboard::{Format, PROMISED};
    let png = Format::registered("PNG").expect("a registered format");
    let kind = |formats: &[Format], text| imp::clipboard::kind_of(|format| formats.contains(&format), text);
    assert_eq!(kind(&[Format::DIBV5, Format::DIB], None), Clip::Picture);
    assert_eq!(kind(&[Format::DIB], Some("1\t2\r\n")), Clip::Text(None));
    assert_eq!(kind(&[Format::DIB], Some(" \r\n")), Clip::Picture, "blank text");
    assert_eq!(kind(&[png], Some("1\t2\r\n")), Clip::Picture);
    assert_eq!(kind(&[], Some(" \r\n")), Clip::Empty);
    assert_eq!(kind(&[Format::FILES, Format::DIB], Some("C:\\a.png")), Clip::Empty);
    let promised = Format::registered(PROMISED).expect("a format");
    assert_eq!(kind(&[promised, Format::DIB], Some("From: Rana")), Clip::Promised);
    assert_eq!(kind(&[Format::FILES, promised], None), Clip::Empty);
    let md5 = "d41d8cd98f00b204e9800998ecf8427e";
    assert!(copied_hash(md5).is_some());
    assert_eq!(kind(&[], Some(md5)), Clip::Text(copied_hash(md5)));
    assert_eq!(kind(&[], Some("\"C:\\a b\"\r\n")), Clip::Path("C:\\a b".into()));
}

/// Of a phone: from File Explorer's address box, by its Copy as path, and from Glint.
#[test]
fn a_copied_path_of_something_on_a_phone_is_a_path() {
    use glint_model::aware::Clip;
    let kind = |text: &str| imp::clipboard::kind_of(|_| false, Some(text));
    for path in [
        r"This PC\Pixel 8\DCIM",
        r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\\?\usb#1a2b#{6ac27878-a6fa-4155-ba85-f98f491d4f33}\SID-{10001}",
        r"shell:Devices\Pixel 8\DCIM",
    ] {
        assert_eq!(kind(&format!("\"{path}\"\r\n")), Clip::Path(path.into()));
    }
    assert_eq!(kind("this and/or that"), Clip::Text(None));
}

/// A cloud file whose attributes can't be read fails with Windows' error as the cause, under its exact path, a name
/// with an unpaired surrogate included. Any such failure was "Can't find" with the path as lossy text, whatever Windows
/// had said.
#[test]
fn a_cloud_pin_that_fails_keeps_windows_error_and_the_exact_path() {
    use std::error::Error as _;
    use windows::Win32::Foundation::{ERROR_INVALID_NAME, ERROR_PATH_NOT_FOUND};
    let missing = std::env::temp_dir().join(format!("glint-cloud-pin-{}", std::process::id()));
    let cases = [
        (
            missing.join(crate::testing::name_with("a", 0xD800, ".txt")),
            ERROR_PATH_NOT_FOUND,
        ),
        (std::env::temp_dir().join("a<b.txt"), ERROR_INVALID_NAME),
    ];
    for (path, code) in cases {
        let error = imp::set_cloud_pin(std::slice::from_ref(&path), PinState::Keep).unwrap_err();
        let Error::CloudPin {
            path: at,
            error: windows,
        } = &error
        else {
            panic!("{error:?}");
        };
        assert_eq!((at, windows.code), (&path, code.to_hresult()));
        let cause = error.source().and_then(|cause| cause.downcast_ref::<WindowsError>());
        assert_eq!(cause.map(|w| w.code), Some(windows.code), "{error:?}");
    }
}

/// Glint's words for what Windows' shell couldn't do are in the interface's language. Windows' words and the paths go
/// in as they were given.
#[test]
fn what_the_shell_couldnt_do_is_said_in_the_interfaces_language() {
    use crate::host::async_runtime::{JoinError, block_on};
    use glint_model::i18n::{Language, speaking};
    use std::io;
    let denied = || io::Error::from(io::ErrorKind::PermissionDenied);
    let (unsent, unrun) = tokio::sync::oneshot::channel::<()>();
    drop(unsent);
    let unrun = block_on(unrun).expect_err("nothing was sent");
    let said = speaking(Language::Pseudo, || {
        [
            Error::NoAnswer(unrun),
            Error::Host(crate::host::Error::Gone),
            Error::Task(JoinError::Stopped),
            Error::ReadOnlyShadowCopy,
            Error::ClipboardBusy,
            Error::OutOfMemory,
            Error::NoProperties,
            Error::AccessDenied,
            Error::NotFound,
            Error::ItemsNotFound,
            Error::Terminal(denied()),
            Error::TooManyRuns,
            Error::LongCommandLine,
            Error::PromptInNetworkFolder,
            Error::PromptNeedsExtensions,
            Error::NoProgram("wt.exe".into()),
            Error::Program {
                name: "wt.exe".into(),
                error: denied(),
            },
            Error::NotADrive,
            Error::RunsFromHere,
            Error::NotEjected,
            Error::RotationPanicked,
            Error::Panicked,
            Error::NoName(r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy1".into()),
            Error::CopyOut {
                name: "a.txt".into(),
                error: denied(),
            },
            Error::TooBig(vec![r"C:\a.iso".into()]),
            Error::Taken(vec![Back {
                path: r"C:\$Recycle.Bin\$RA.txt".into(),
                folder: r"C:\".into(),
                name: "a.txt".into(),
            }]),
            Error::Incomplete {
                done: vec![Done {
                    from: r"C:\a.txt".into(),
                    to: Some(r"C:\b\a.txt".into()),
                }],
                error: Box::new(Error::AccessDenied),
            },
        ]
        .map(|error| error.to_string())
    });
    for text in said {
        assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
    }
    let item = Error::Folder {
        path: r"C:\a".into(),
        error: io::Error::other("The disk is full."),
    };
    assert_eq!(
        speaking(Language::Pseudo, || item.to_string()),
        r"C:\a: The disk is full."
    );
}

/// Only a share has to be reached. A path on this PC is as it was, there or not, an unpaired surrogate in it included.
#[test]
fn what_is_on_this_pc_is_reached_as_it_is() {
    let odd = std::env::temp_dir().join(crate::testing::name_with("a", 0xD800, ".txt"));
    let paths = vec![
        odd,
        PathBuf::from(r"C:\nowhere\for\glint"),
        PathBuf::from(r"\\?\C:\Windows"),
    ];
    assert_eq!(reached(paths.clone()), Ok(paths));
}

/// The answer comes from the shell's thread, whether or not the dialog could be shown.
#[test]
fn properties_that_windows_cant_show_are_said_not_to_be() {
    use crate::host::{AppHandle, async_runtime::block_on};
    let app = AppHandle::new(|_| {}, |_| {}, |_| {});
    let window = Window::new(app, "test", 0, || 1.);
    let missing = std::env::temp_dir().join(format!("glint-no-properties-{}", std::process::id()));
    let shown = block_on(show_properties(window.clone(), vec![missing.clone()]));
    assert!(matches!(shown, Err(Error::NoProperties)), "{shown:?}");
    // Several share one dialog, which has to have them all.
    let shown = block_on(show_properties(window, vec![std::env::temp_dir(), missing]));
    assert!(matches!(shown, Err(Error::ItemsNotFound)), "{shown:?}");
}

/// A folder for a test with a folder of each of `names` in it, made as they are written. Deleted at the end.
struct Named(PathBuf);

impl Named {
    fn new(test: &str, names: &[&str]) -> Self {
        let made = Self(std::env::temp_dir().join(format!("glint-exact-{test}-{}", std::process::id())));
        for name in names {
            std::fs::create_dir_all(glint_win::text::exact_path(&made.0.join(name))).unwrap();
        }
        made
    }

    /// The names in it now, in order.
    fn names(&self) -> Vec<std::ffi::OsString> {
        Self::names_of(&self.0)
    }

    /// The names in `folder` now, in order.
    fn names_of(folder: &Path) -> Vec<std::ffi::OsString> {
        let mut names: Vec<std::ffi::OsString> = crate::fsx::read_dir(folder)
            .unwrap()
            .into_iter()
            .map(|entry| entry.name)
            .collect();
        names.sort();
        names
    }
}

impl Drop for Named {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The new name goes to the folder asked for, not to the one whose name has no space or dot at its end, and undoing
/// the rename gives the old name back.
#[test]
fn a_folder_whose_name_ends_in_a_space_or_a_dot_is_renamed_itself() {
    for old in ["foo ", "foo."] {
        let top = Named::new(if old == "foo " { "space" } else { "dot" }, &["foo", old]);
        let rename = |from: &str, to: &str| {
            let op = FileOp::Rename {
                path: top.0.join(from),
                name: to.into(),
            };
            transfer(0, op, Mover::Glint)
        };
        let done = rename(old, "bar").unwrap();
        assert!(done.completed && done.uncarried.is_empty());
        assert_eq!(done.items[0].to, Some(top.0.join("bar")));
        assert_eq!(top.names(), ["bar", "foo"]);
        rename("bar", old).unwrap();
        assert_eq!(top.names(), ["foo", old]);
        assert!(
            matches!(rename(old, "foo"), Err(Error::NameTaken(name)) if name == "foo"),
            "a name that is taken"
        );
        assert_eq!(top.names(), ["foo", old]);
    }
}

/// Bug: one such name among the items kept all of them from going back.
#[test]
fn a_move_back_takes_names_that_end_in_a_space_or_a_dot() {
    for mover in [Mover::Glint, Mover::Windows] {
        let top = Named::new("back", &["to\\foo ", "to\\foo.\\in", "to\\bar", "to\\baz"]);
        let back = |name: &str, to: &str| Back {
            path: top.0.join("to").join(name),
            folder: top.0.join(to),
            name: Path::new(name).file_name().unwrap().to_owned(),
        };
        // What is in a folder goes before the folder does, and "from" isn't there any more.
        let items = ["bar", "foo ", "foo.\\in", "foo.", "baz"].map(|name| back(name, "from"));
        let done = transfer(0, FileOp::MoveBack { items: items.into() }, mover).unwrap();
        assert_eq!((done.completed, done.items.len(), done.uncarried.len()), (true, 5, 0));
        assert_eq!(top.names(), ["from", "to"]);
        assert_eq!(
            Named::names_of(&top.0.join("from")),
            ["bar", "baz", "foo ", "foo.", "in"]
        );

        // One that can't go back is said, and the others go.
        let top = Named::new("held", &["to\\foo.", "to\\bar", "from\\foo."]);
        let back = |name: &str| Back {
            path: top.0.join("to").join(name),
            folder: top.0.join("from"),
            name: name.into(),
        };
        let op = FileOp::MoveBack {
            items: ["foo.", "bar"].map(back).into(),
        };
        let Err(Error::Incomplete { done, error }) = transfer(0, op, mover) else {
            panic!("the name is taken");
        };
        assert!(matches!(*error, Error::NameTaken(name) if name == "foo."));
        assert_eq!(
            (done.len(), Named::names_of(&top.0.join("from"))),
            (1, vec!["bar".into(), "foo.".into()])
        );
    }
}

/// Bug: the folder was made for what goes into it before it came back itself, and Windows asked whether to merge the two.
#[test]
fn a_move_back_brings_a_folder_before_what_goes_into_it() {
    for mover in [Mover::Glint, Mover::Windows] {
        let top = Named::new("into", &["to\\all\\own", "to\\sub", "from"]);
        let back = |name: &str, to: &str| Back {
            path: top.0.join("to").join(name),
            folder: top.0.join(to),
            name: name.into(),
        };
        let op = FileOp::MoveBack {
            items: vec![back("all", "from"), back("sub", "from\\all\\deep")],
        };
        let done = transfer(0, op, mover).unwrap();
        assert_eq!((done.completed, done.items.len()), (true, 2));
        assert_eq!(Named::names_of(&top.0.join("to")), [""; 0]);
        assert_eq!(Named::names_of(&top.0.join("from\\all")), ["deep", "own"]);
        assert_eq!(Named::names_of(&top.0.join("from\\all\\deep")), ["sub"]);
    }
}

/// Bug: the second folder goes into the first, but Windows' copy engine tells only that both went. Undo put all of it where
/// one of them was.
#[test]
fn two_folders_of_one_name_go_into_one_and_each_back_to_where_it_was() {
    for mover in [Mover::Glint, Mover::Windows] {
        let top = Named::new(
            "one-name",
            &["a\\sub\\deep\\in a", "c\\sub\\deep\\in c", "c\\sub\\own", "to"],
        );
        let went = |done: Performed| {
            assert!(done.completed);
            let paths = |done: Done| (done.from, done.to.expect("it went"));
            done.items.into_iter().map(paths).collect::<Vec<_>>()
        };
        let op = FileOp::Move {
            sources: ["a\\sub", "c\\sub"].map(|name| top.0.join(name)).into(),
            dest: top.0.join("to"),
        };
        let moved = went(transfer(0, op, mover).unwrap());
        assert_eq!(top.names(), ["a", "c", "to"]);
        assert_eq!(Named::names_of(&top.0.join("to\\sub\\deep")), ["in a", "in c"]);
        // The first went whole. Windows says where to by the folders' long names, and the temp folder can have a short one.
        let (from, to) = &moved[0];
        assert!(*from == top.0.join("a\\sub") && to.ends_with("to\\sub"), "{moved:?}");
        assert_eq!(moved.len(), 3, "{moved:?}");

        let back = |(from, to): &(PathBuf, PathBuf)| Back {
            path: to.clone(),
            folder: from.parent().expect("a folder").to_path_buf(),
            name: from.file_name().expect("a name").to_owned(),
        };
        let op = FileOp::MoveBack {
            items: moved.iter().rev().map(back).collect(),
        };
        went(transfer(0, op, mover).unwrap());
        assert_eq!(Named::names_of(&top.0.join("to")), [""; 0]);
        for (folder, names) in [
            ("a\\sub", &["deep"][..]),
            ("a\\sub\\deep", &["in a"]),
            ("c\\sub", &["deep", "own"]),
            ("c\\sub\\deep", &["in c"]),
        ] {
            assert_eq!(Named::names_of(&top.0.join(folder)), names, "{folder}");
        }
    }
}

/// Bug: a folder was moved together with something in it, as search results have them, and Windows then asked about that, as it
/// wasn't there any more.
#[test]
fn what_is_in_a_folder_moves_along_with_it() {
    for mover in [Mover::Glint, Mover::Windows] {
        let top = Named::new("along", &["a\\sub\\in", "to"]);
        let op = FileOp::Move {
            sources: ["a\\sub\\in", "a\\sub"].map(|name| top.0.join(name)).into(),
            dest: top.0.join("to"),
        };
        let done = transfer(0, op, mover).unwrap();
        assert_eq!((done.completed, done.items.len()), (true, 1));
        assert_eq!(Named::names_of(&top.0.join("to")), ["sub"]);
        assert_eq!(Named::names_of(&top.0.join("to\\sub")), ["in"]);
        // Into the folder that it is in, it doesn't go, but what is in it comes out.
        let op = FileOp::Move {
            sources: ["to\\sub", "to\\sub\\in"].map(|name| top.0.join(name)).into(),
            dest: top.0.join("to"),
        };
        let done = transfer(0, op, mover).unwrap();
        assert_eq!((done.completed, done.items.len()), (true, 1));
        assert_eq!(Named::names_of(&top.0.join("to")), ["in", "sub"]);
    }
    // A folder that would go into itself doesn't, so what is in it is asked for by itself, and before it: Windows asks what
    // to do about the folder.
    let asked = |sources: &[&str], dest: &str| that_move(sources.iter().map(PathBuf::from).collect(), Path::new(dest));
    let sources = ["C:\\A", "C:\\a\\f", "C:\\a\\b", "C:\\a\\b\\f"];
    assert_eq!(
        asked(&sources, "C:\\a\\to"),
        ["C:\\a\\f", "C:\\a\\b", "C:\\A"].map(PathBuf::from)
    );
    assert_eq!(
        asked(&["C:\\a", "C:\\a\\b\\f", "C:\\a\\f"], "C:\\a"),
        ["C:\\a\\b\\f", "C:\\a"].map(PathBuf::from)
    );
    assert_eq!(
        asked(&["C:\\Über", "C:\\Über\\f"], "C:\\über\\to"),
        ["C:\\Über\\f", "C:\\Über"].map(PathBuf::from)
    );
}

/// Bug: what Glint did before Windows' engine did the rest was told after it. Of two files of one name, of which the second
/// replaced the first, Undo put the second where the first was.
#[test]
fn what_a_move_did_is_told_in_the_order_in_which_it_did_it() {
    let top = Named::new("order", &["a folder", "to"]);
    let file = top.0.join("notes.txt");
    std::fs::write(&file, "notes").unwrap();
    let sources = vec![top.0.join("a folder"), file];
    let op = FileOp::Move {
        sources: sources.clone(),
        dest: top.0.join("to"),
    };
    let done = transfer(0, op, Mover::Glint).unwrap();
    let from: Vec<PathBuf> = done.items.into_iter().map(|done| done.from).collect();
    assert_eq!(
        from,
        sources.into_iter().rev().collect::<Vec<_>>(),
        "Glint renames the file first"
    );
}

/// Windows' copy engine would ask about it in a window of its own. The case of an item's own name can change.
#[test]
fn a_rename_to_a_name_that_is_taken_fails_and_asks_nothing() {
    let top = Named::new("taken", &["Foo", "bar"]);
    let rename = |from: &str, to: &str| {
        let op = FileOp::Rename {
            path: top.0.join(from),
            name: to.into(),
        };
        transfer(0, op, Mover::Glint)
    };
    for taken in ["foo", "FOO"] {
        assert!(matches!(rename("bar", taken), Err(Error::NameTaken(name)) if name == taken));
    }
    assert_eq!(top.names(), ["Foo", "bar"]);
    assert!(rename("Foo", "foo").unwrap().completed);
    assert_eq!(top.names(), ["bar", "foo"]);
}

/// The copy engine would delete the folder whose name has no space at its end.
#[test]
fn the_copy_engine_is_not_given_a_path_it_reads_as_another() {
    let top = Named::new("engine", &["foo", "foo "]);
    let op = FileOp::Purge {
        paths: vec![top.0.join("foo ")],
    };
    // Bug: it said "The filename, directory name, or volume label syntax is incorrect", which nobody could make sense of.
    let Err(refused) = transfer(0, op, Mover::Windows) else {
        panic!("it was given to Windows");
    };
    assert!(
        matches!(&refused, Error::LooseEnding(name) if name == "foo "),
        "{refused}"
    );
    assert!(refused.to_string().ends_with("rename it first."), "{refused}");
    assert_eq!(top.names(), ["foo", "foo "]);
}
