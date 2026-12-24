use super::*;
use crate::components::preview::choose::View;
use crate::components::preview::find::FindCommand;
use crate::components::preview::tests::{Env, setup as preview_setup};
use crate::testing::allocations::allocations_of;
use crate::testing::around::{Around, turn_wheel};
use crate::testing::{self, entry_of, has};
use glint_model::entries::attr;
use glint_model::num::usize_from_u64;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// The paths a fake source was asked for, in order.
type PathLog = Arc<Mutex<Vec<String>>>;

/// A file of `size` bytes whose byte at `i` is `pattern(i)`, the paths it was read from, and the paths a copy
/// was asked for.
fn fake(size: u64, pattern: fn(u64) -> u8) -> (HexSource, PathLog, PathLog) {
    let read_log = Arc::new(Mutex::new(Vec::new()));
    let copy_log = Arc::new(Mutex::new(Vec::new()));
    let (reads, copies) = (read_log.clone(), copy_log.clone());
    let source = HexSource {
        bytes: Arc::new(move |path, offset, len| {
            if let Ok(mut log) = reads.lock() {
                log.push(path);
            }
            let end = size.min(offset + u64::from(len));
            let bytes: Vec<u8> = (offset.min(size)..end).map(pattern).collect();
            Box::pin(async move { Ok((size, bytes)) })
        }),
        copy: Arc::new(move |path| {
            if let Ok(mut log) = copies.lock() {
                log.push(path.clone());
            }
            Box::pin(async move { Ok(format!("C:\\temp\\copy-of-{}", glint_model::paths::base_name(&path))) })
        }),
    };
    (source, read_log, copy_log)
}

/// `source` with every read held until the returned sender is closed: a read under way is then a state the test
/// looks at for as long as it likes, however soon core's threads would answer.
fn held(source: HexSource) -> (HexSource, async_channel::Sender<()>) {
    let (release, released) = async_channel::bounded::<()>(1);
    let bytes = source.bytes.clone();
    let held = HexSource {
        bytes: Arc::new(move |path, offset, len| {
            let (asked, released) = (bytes(path, offset, len), released.clone());
            Box::pin(async move {
                // Nothing is ever sent: the wait ends when the channel closes.
                released.recv().await.unwrap_or(());
                asked.await
            })
        }),
        ..source
    };
    (held, release)
}

fn counting(i: u64) -> u8 {
    i.to_le_bytes()[0]
}

fn open(cx: &mut TestAppContext, path: &str, source: HexSource) -> (Entity<HexPreview>, VisualTestContext) {
    open_entry(cx, entry_of(path), source)
}

/// [`open`] for an entry as its listing has it.
fn open_entry(cx: &mut TestAppContext, entry: FileEntry, source: HexSource) -> (Entity<HexPreview>, VisualTestContext) {
    cx.update(testing::init);
    let (visual, view) = testing::open_window(cx, move |window, cx| {
        cx.new(|cx| HexPreview::with_source(&entry, source, window, cx))
    });
    (view, visual)
}

fn settle(cx: &mut VisualTestContext, done: impl FnMut(&mut VisualTestContext) -> bool) {
    testing::settle(cx, "the bytes", done);
}

/// Frames until the rows on screen have their bytes: a frame asks for the windows its rows need, and the next
/// comes once they are read.
fn frames(visual: &mut VisualTestContext, view: &Entity<HexPreview>) {
    loop {
        visual.update(TestWindowExt::render_frame);
        visual.run_until_parked();
        if !view.read_with(visual, |v, _| v.reading()) {
            return;
        }
        settle(visual, |cx| !view.read_with(cx, |v, _| v.reading()));
    }
}

/// Waits for the first rows to be on screen.
fn ready(view: &Entity<HexPreview>, visual: &mut VisualTestContext) {
    settle(visual, |cx| view.read_with(cx, |v, _| v.size().is_some()));
    frames(visual, view);
}

fn press(visual: &mut VisualTestContext, view: &Entity<HexPreview>, key: &str) {
    visual.update(|window, cx| {
        let focus = view.read(cx).focus.clone();
        window.focus(&focus, cx);
        window.press(key, cx);
    });
    frames(visual, view);
}

fn selected(visual: &VisualTestContext, view: &Entity<HexPreview>) -> Option<u64> {
    view.read_with(visual, |v, _| v.selected())
}

#[gpui_kit::test]
fn the_wheel_scrolls_the_rows_and_goes_on_to_the_pane_at_their_end(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    cx.update(testing::init);
    let (source, _, _) = fake(100_000, counting);
    let entry = entry_of("C:\\data\\blob.bin");
    let (mut visual, view, pane) = Around::open(cx, |window, cx| {
        cx.new(|cx| HexPreview::with_source(&entry, source, window, cx))
    });
    ready(&view, &mut visual);
    let mut left = |notches| turn_wheel(&mut visual, &pane, "hex-bytes", notches, Modifiers::default());
    assert!(left(1.), "they are at their start");
    assert!(!left(-1.));
    assert!(!left(1.), "back to their start");
    assert!(left(1.));
    press(&mut visual, &view, "ctrl-end");
    assert!(turn_wheel(&mut visual, &pane, "hex-bytes", -1., Modifiers::default()));
}

#[gpui_kit::test]
fn the_two_and_four_byte_readings_say_they_are_little_endian(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (source, _, _) = fake(100_000, counting);
    let (view, mut visual) = open(cx, "C:\\data\\blob.bin", source);
    ready(&view, &mut visual);
    assert!(
        view.read_with(&visual, |v, _| v.status_parts()).is_none(),
        "no byte, no readings"
    );
    view.update_in(&mut visual, |v, _, cx| v.select_at(2, cx));
    frames(&mut visual, &view);
    let parts = view
        .read_with(&visual, |v, _| v.status_parts())
        .unwrap_or_default()
        .into_iter()
        .map(|(text, tip)| (text, tip.map(|tip| tip.to_string())))
        .collect::<Vec<_>>();
    assert_eq!(parts.len(), 4, "offset, byte, u16, u32");
    assert_eq!(parts[0].1, None);
    assert_eq!(parts[1].1, None);
    assert!(parts[2].0.starts_with("u16 "));
    assert_eq!(parts[2].1.as_deref(), Some("The two bytes from here, little-endian"));
    assert!(parts[3].0.starts_with("u32 "));
    assert_eq!(parts[3].1.as_deref(), Some("The four bytes from here, little-endian"));
}

#[gpui_kit::test]
fn the_first_rows_show_their_bytes_and_arrows_move_the_selection(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (source, reads, _) = fake(100_000, counting);
    let (source, release) = held(source);
    let (view, mut visual) = open(cx, "C:\\data\\blob.bin", source);
    // Reading is under way, so there is no size yet, and nothing is selected.
    assert!(view.read_with(&visual, |v, _| v.reading()
        && v.size().is_none()
        && v.selected().is_none()));
    release.close();
    ready(&view, &mut visual);
    assert_eq!(
        reads.lock().ok().and_then(|r| r.first().cloned()).as_deref(),
        Some("C:\\data\\blob.bin")
    );
    let size_text = format!("{} ({} bytes)", format_size(100_000), format_count(100_000));
    assert!(has(&mut visual, &size_text), "the size, in full");
    assert!(has(
        &mut visual,
        "00000000: 00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F"
    ));
    assert!(has(
        &mut visual,
        "00000010: 10 11 12 13 14 15 16 17 18 19 1A 1B 1C 1D 1E 1F"
    ));
    assert!(has(&mut visual, "Click a byte, or go to an offset"));
    // The arrows start from the first byte and move one, a row, a page.
    press(&mut visual, &view, "right");
    // The first arrow moves from byte 0, not onto it.
    assert_eq!(selected(&visual, &view), Some(1));
    press(&mut visual, &view, "right");
    assert_eq!(selected(&visual, &view), Some(2));
    let expected = format!(
        "0x00000002 (2)   02 = 2   u16 {}   u32 {}",
        format_count(0x0302),
        format_count(0x0504_0302)
    );
    assert!(has(&mut visual, &expected), "{expected}");
    press(&mut visual, &view, "down");
    assert_eq!(selected(&visual, &view), Some(18));
    press(&mut visual, &view, "left");
    assert_eq!(selected(&visual, &view), Some(17));
    press(&mut visual, &view, "home");
    assert_eq!(selected(&visual, &view), Some(16));
    press(&mut visual, &view, "end");
    assert_eq!(selected(&visual, &view), Some(31));
    press(&mut visual, &view, "up");
    press(&mut visual, &view, "up");
    assert_eq!(selected(&visual, &view), Some(0), "the first byte is the start");
    // A printable byte is shown as its character too.
    view.update_in(&mut visual, |v, _, cx| v.select_at(0x41, cx));
    frames(&mut visual, &view);
    let printable = format!(
        "0x00000041 (65)   41 = 65 = 'A'   u16 {}   u32 {}",
        format_count(0x4241),
        format_count(0x4443_4241)
    );
    assert!(has(&mut visual, &printable), "{printable}");
    // A file longer than a window: the last byte's window is read when it's reached; past the end stays inside.
    view.update_in(&mut visual, |v, _, cx| v.select_at(i128::from(u64::MAX), cx));
    assert_eq!(selected(&visual, &view), Some(99_999), "kept inside the file");
    frames(&mut visual, &view);
    let last = format!(
        "0x0001869F ({})   {} = {}",
        format_count(99_999),
        hex(99_999 % 256, 2),
        99_999 % 256
    );
    assert!(has(&mut visual, &last), "{last}");
}

/// A row's text is made once, and not at every frame the row is on screen.
#[gpui_kit::test]
fn a_row_drawn_again_is_not_made_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (source, _, _) = fake(100_000, counting);
    let (view, mut visual) = open(cx, "C:\\data\\blob.bin", source);
    ready(&view, &mut visual);
    let mut drawn = || {
        view.update(&mut visual, |v, cx| {
            let (t, mono) = (theme::tokens(cx).clone(), theme::mono_font(cx));
            allocations_of(|| v.data_row(2000, 0, 16, &t, &mono, cx)).0
        })
    };
    let (first, again) = (drawn(), drawn());
    // What is left is what the row's elements take themselves.
    assert!(again <= 16 && again < first, "{first} allocations, then {again}");
}

#[gpui_kit::test]
fn page_down_and_page_up_scroll_the_rows_for_quick_look(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (source, _, _) = fake(100_000, counting);
    let (view, mut visual) = open(cx, "C:\\data\\blob.bin", source);
    ready(&view, &mut visual);
    assert!(
        !view.update_in(&mut visual, |v, _, cx| v.page(Page::Up, cx)),
        "already at the top"
    );
    assert!(
        view.update_in(&mut visual, |v, _, cx| v.page(Page::Down, cx)),
        "a long file scrolls"
    );
    frames(&mut visual, &view);
    // The rows after the first page are the ones on screen now.
    assert!(!has(
        &mut visual,
        "00000000: 00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F"
    ));
    assert!(view.update_in(&mut visual, |v, _, cx| v.page(Page::Up, cx)));
    frames(&mut visual, &view);
    assert!(has(
        &mut visual,
        "00000000: 00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F"
    ));
}

#[gpui_kit::test]
fn in_quick_look_the_arrows_move_the_byte_and_a_space_is_typed_in_the_go_to_box(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = preview_setup(cx);
    let bytes: Vec<u8> = (0..=255).cycle().take(4096).collect();
    env.open_files("data", &[("a.txt", &bytes), ("b.txt", &bytes)]);
    env.select("a.txt");
    env.show_as(View::Hex);
    env.look();
    let hex = env.looked_as::<HexPreview>();
    let at = |env: &Env| hex.read_with(&env.visual, |hex, _| hex.selected());
    env.tab_to(&hex);
    env.press("right");
    let first = at(&env).expect("a byte is chosen");
    env.press("right");
    env.press("down");
    assert_eq!(env.looked_at().as_deref(), Some("a.txt"), "the same file");
    assert!(
        at(&env).is_some_and(|now| now > first + 1),
        "the byte moved: {:?}",
        at(&env)
    );
    let typed = hex.read_with(&env.visual, |hex, _| hex.typed.clone());
    env.press("ctrl-g");
    env.type_in("32");
    env.press("enter");
    assert_eq!(at(&env), Some(32), "Ctrl+G goes to an offset");
    env.press("ctrl-g");
    env.type_in("0x 10");
    assert_eq!(
        typed.read_with(&env.visual, |typed, _| typed.value().to_string()),
        "0x 10"
    );
    env.press("escape");
    assert_eq!(typed.read_with(&env.visual, |typed, _| typed.value().to_string()), "");
    assert_eq!(env.looked_at().as_deref(), Some("a.txt"));
    env.press("escape");
    assert_eq!(env.looked_at(), None);
}

#[gpui_kit::test]
fn go_to_takes_hex_and_decimal_and_says_what_is_wrong(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (source, _, _) = fake(4096, counting);
    let (view, mut visual) = open(cx, "C:\\data\\small.bin", source);
    ready(&view, &mut visual);
    let go = |visual: &mut VisualTestContext, text: &str| {
        let text = text.to_string();
        visual.update(|window, cx| {
            view.update(cx, |v, cx| {
                v.typed.update(cx, |input, cx| input.set_value(text, window, cx));
                v.go(window, cx);
            });
        });
        visual.run_until_parked();
    };
    go(&mut visual, "0x20");
    assert_eq!(selected(&visual, &view), Some(32));
    go(&mut visual, "256");
    assert_eq!(selected(&visual, &view), Some(256));
    // Not an offset, and past the end: the selection stays, and a notification says why.
    go(&mut visual, "zzz");
    assert_eq!(selected(&visual, &view), Some(256));
    go(&mut visual, "4096");
    assert_eq!(selected(&visual, &view), Some(256));
    go(&mut visual, "FFh");
    assert_eq!(selected(&visual, &view), Some(255));
    // The box is named.
    assert!(has(&mut visual, "Go to offset"));
}

#[gpui_kit::test]
fn a_huge_file_is_shown_a_page_at_a_time(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let five_gib = 5u64 << 30;
    let (source, _, _) = fake(five_gib, |i| (i.wrapping_mul(7) % 251) as u8);
    let (view, mut visual) = open(cx, "D:\\images\\disk.img", source);
    ready(&view, &mut visual);
    assert!(has(&mut visual, "The part before"));
    assert!(has(&mut visual, "The part after"));
    let page = PAGE_ROWS * 16;
    assert!(has(
        &mut visual,
        &format!("The part shown: {}–{}", hex(0, 8), hex(page - 1, 8))
    ));
    // Going into the third page moves to it: the rows are that page's, read from where they are.
    let target = 2 * page + 5;
    view.update_in(&mut visual, |v, _, cx| v.select_at(i128::from(target), cx));
    frames(&mut visual, &view);
    assert!(has(
        &mut visual,
        &format!("The part shown: {}–{}", hex(2 * page, 8), hex(3 * page - 1, 8))
    ));
    let bytes: Vec<String> = (0..16u64)
        .map(|k| hex((2 * page + k).wrapping_mul(7) % 251, 2))
        .collect();
    assert!(
        has(&mut visual, &format!("{}: {}", hex(2 * page, 8), bytes.join(" "))),
        "the page's first row"
    );
    // The buttons step by a page, from the page's start.
    visual.update(|window, cx| window.click("hex-before", cx));
    visual.run_until_parked();
    assert_eq!(selected(&visual, &view), Some(page));
    // Only the windows near the rows on screen are kept.
    assert!(view.read_with(&visual, |v, _| v.chunks.len()) <= KEPT_WINDOWS);
}

/// When a file is cut short while a later page is shown, the next window read finds it shorter, and the selection
/// and the rows stay inside what is left.
#[gpui_kit::test]
fn a_file_cut_short_keeps_the_selection_inside_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let page = PAGE_ROWS * 16;
    let size = Arc::new(AtomicU64::new(3 * page));
    let now = size.clone();
    let source = HexSource {
        bytes: Arc::new(move |_, offset, len| {
            let size = now.load(Ordering::SeqCst);
            let end = size.min(offset + u64::from(len));
            let bytes: Vec<u8> = (offset.min(size)..end).map(counting).collect();
            Box::pin(async move { Ok((size, bytes)) })
        }),
        copy: Arc::new(|path| Box::pin(async move { Ok(path) })),
    };
    let (view, mut visual) = open(cx, "D:\\logs\\service.log", source);
    ready(&view, &mut visual);
    view.update_in(&mut visual, |v, _, cx| v.select_at(i128::from(2 * page + 5), cx));
    frames(&mut visual, &view);
    size.store(100, Ordering::SeqCst);
    // Reading a window not read yet finds the file shorter.
    view.update_in(&mut visual, |v, _, cx| v.select_at(i128::from(page + 5), cx));
    frames(&mut visual, &view);
    assert_eq!(view.read_with(&visual, |v, _| v.size()), Some(100));
    assert_eq!(selected(&visual, &view), Some(99));
    let first: Vec<String> = (0..16u64).map(|k| hex(k, 2)).collect();
    assert!(
        has(&mut visual, &format!("{}: {}", hex(0, 8), first.join(" "))),
        "the first page's rows"
    );
}

#[gpui_kit::test]
fn empty_failed_and_archived_files_each_say_what_they_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (source, _, _) = fake(0, counting);
    let (view, mut visual) = open(cx, "C:\\data\\empty.bin", source);
    settle(&mut visual, |cx| view.read_with(cx, |v, _| v.size() == Some(0)));
    assert!(has(&mut visual, "This file is empty."));

    let failing = HexSource {
        bytes: Arc::new(|_, _, _| {
            let denied = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "Access is denied. (os error 5)");
            Box::pin(async { Err(denied.into()) })
        }),
        copy: Arc::new(|path| Box::pin(async move { Ok(path) })),
    };
    let (view, mut visual) = open(cx, "C:\\data\\locked.bin", failing);
    settle(&mut visual, |cx| {
        view.read_with(cx, |v, _| matches!(v.readable, Readable::Failed(_)))
    });
    assert!(has(
        &mut visual,
        "Can't show this file · You don't have permission to read this file."
    ));

    // In an archive, the bytes come from a copy made for the preview.
    let (source, reads, copies) = fake(300, counting);
    let mut inside = entry_of("C:\\backup\\old.zip\\inside\\data.bin");
    inside.attrs |= attr::IN_ARCHIVE;
    let (view, mut visual) = open_entry(cx, inside, source);
    ready(&view, &mut visual);
    assert_eq!(
        copies.lock().map(|c| c.clone()).unwrap_or_default(),
        ["C:\\backup\\old.zip\\inside\\data.bin"]
    );
    assert_eq!(
        reads.lock().ok().and_then(|r| r.first().cloned()).as_deref(),
        Some("C:\\temp\\copy-of-data.bin")
    );
    assert!(has(
        &mut visual,
        "00000000: 00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F"
    ));
    // A zip file itself is read where it is.
    let (source, reads, copies) = fake(300, counting);
    let (view, mut visual) = open(cx, "C:\\backup\\old.zip", source);
    ready(&view, &mut visual);
    assert!(copies.lock().is_ok_and(|c| c.is_empty()));
    assert_eq!(
        reads.lock().ok().and_then(|r| r.first().cloned()).as_deref(),
        Some("C:\\backup\\old.zip")
    );
}

#[gpui_kit::test]
fn the_arabic_interface_names_the_parts_and_keeps_the_bytes_left_to_right(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(true);
    let (source, _, _) = fake(2000, counting);
    let (view, mut visual) = open(cx, "C:\\مستندات\\ملف.bin", source);
    ready(&view, &mut visual);
    assert!(has(&mut visual, &t!("Go to offset")));
    assert!(has(&mut visual, &t!("Bytes")));
    assert!(has(
        &mut visual,
        "00000000: 00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F"
    ));
    assert!(has(&mut visual, &t!("Click a byte, or go to an offset")));
    testing::set_rtl(false);
}

#[test]
fn every_icon_the_hex_views_draw_is_embedded() {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    for name in [IconName::ChevronLeft, IconName::ChevronRight] {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}

/// Has the view do what the find bar asks, and waits until the search is over. Gives what there is to say of it.
fn find(visual: &mut VisualTestContext, view: &Entity<HexPreview>, command: FindCommand) -> String {
    view.update_in(visual, |v, window, cx| v.find_with(command, window, cx));
    settle(visual, |cx| {
        view.read_with(cx, |v, cx| !v.find_status(cx).is_some_and(|status| status.searching))
    });
    let status = view.read_with(visual, Previewer::find_status);
    status.map(|status| status.text.to_string()).unwrap_or_default()
}

/// Looking for `words`.
fn look(words: &'static str) -> FindCommand {
    FindCommand::Look(words.into())
}

/// How much of a file a search reads at a time.
const PIECE: u64 = 1024 * 1024;
/// Where the words are in the file of [`needles`]: the second place is over the end of a piece.
const NEEDLES: [u64; 2] = [1000, 2 * PIECE - 3];

/// The bytes of a file that is zeros but for "needle" at each of [`NEEDLES`].
fn needles(i: u64) -> u8 {
    let place = NEEDLES.iter().rfind(|&&place| place <= i);
    let letter = place.and_then(|place| b"needle".get(usize_from_u64(i - place)));
    letter.copied().unwrap_or(0)
}

#[gpui_kit::test]
fn characters_and_bytes_are_found_all_through_the_file(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (source, _, _) = fake(3 * PIECE, needles);
    let (view, mut visual) = open(cx, "C:\\data\\blob.bin", source);
    ready(&view, &mut visual);
    assert_eq!(find(&mut visual, &view, look("needle")), "1 of 2");
    assert_eq!(selected(&visual, &view), Some(NEEDLES[0]));
    assert_eq!(find(&mut visual, &view, FindCommand::Next), "2 of 2");
    assert_eq!(selected(&visual, &view), Some(NEEDLES[1]));
    frames(&mut visual, &view);
    assert!(has(
        &mut visual,
        "001FFFF0: 00 00 00 00 00 00 00 00 00 00 00 00 00 6E 65 65"
    ));
    // The bytes themselves, and from the byte that is selected on.
    assert_eq!(find(&mut visual, &view, look("6E 65 65")), "2 of 2");
    view.update_in(&mut visual, |v, _, cx| v.select_at(0, cx));
    assert_eq!(find(&mut visual, &view, look("6e6565")), "1 of 2");
    assert_eq!(find(&mut visual, &view, look("nettle")), "No matches");
    assert_eq!(selected(&visual, &view), Some(NEEDLES[0]), "nothing to go to");
    assert_eq!(find(&mut visual, &view, look("")), "");
}

#[gpui_kit::test]
fn a_search_goes_on_behind_what_it_found_and_ends_with_its_words(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (source, log, _) = fake(3 * PIECE, needles);
    let (view, mut visual) = open(cx, "C:\\data\\blob.bin", source.clone());
    ready(&view, &mut visual);
    let read = || log.lock().map(|reads| reads.len()).unwrap_or_default();
    // The next reads are held: the search is under way for as long as the test looks at it.
    let (held, release) = held(source);
    let before = read();
    view.update_in(&mut visual, |v, window, cx| {
        v.source = held;
        v.find_with(look("needle"), window, cx);
    });
    visual.run_until_parked();
    let status = view
        .read_with(&visual, Previewer::find_status)
        .expect("words are looked for");
    assert_eq!(status.text, "Searching…");
    assert!(status.searching && !status.any);
    // Without its words it reads nothing more.
    view.update_in(&mut visual, |v, window, cx| v.find_with(look(""), window, cx));
    visual.run_until_parked();
    release.close();
    assert_eq!(find(&mut visual, &view, look("")), "");
    visual.run_until_parked();
    assert_eq!(read(), before + 1, "the read under way was the last");
}

#[gpui_kit::test]
fn a_file_that_stops_being_read_says_why_beside_what_was_found(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (source, _, _) = fake(3 * PIECE, needles);
    let bytes = source.bytes.clone();
    let source = HexSource {
        bytes: Arc::new(move |path, offset, len| {
            if offset == PIECE {
                let gone = std::io::Error::other("the disk went away");
                return Box::pin(async { Err(gone.into()) });
            }
            bytes(path, offset, len)
        }),
        ..source
    };
    let (view, mut visual) = open(cx, "C:\\data\\blob.bin", source);
    ready(&view, &mut visual);
    assert_eq!(find(&mut visual, &view, look("needle")), "the disk went away");
    let status = view
        .read_with(&visual, Previewer::find_status)
        .expect("words are looked for");
    assert!(status.any, "what was found before is there to go to");
    assert_eq!(selected(&visual, &view), Some(NEEDLES[0]));
}

#[gpui_kit::test]
fn words_looked_for_in_a_file_in_an_archive_wait_for_its_copy(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (source, _, _) = fake(4096, needles);
    let mut entry = entry_of("C:\\data\\a.zip\\blob.bin");
    entry.attrs |= attr::IN_ARCHIVE;
    let (view, mut visual) = open_entry(cx, entry, source);
    view.update_in(&mut visual, |v, window, cx| {
        v.find_with(look("needle"), window, cx);
    });
    ready(&view, &mut visual);
    settle(&mut visual, |cx| {
        view.read_with(cx, |v, cx| {
            v.find_status(cx).is_some_and(|status| status.text == "1 of 1")
        })
    });
    assert_eq!(selected(&visual, &view), Some(NEEDLES[0]));
}

#[gpui_kit::test]
fn the_matches_of_a_row_are_drawn_under_its_bytes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (source, _, _) = fake(4096, |i| if i % 8 < 4 { b'a' } else { b'b' });
    let (view, mut visual) = open(cx, "C:\\data\\blob.bin", source);
    ready(&view, &mut visual);
    find(&mut visual, &view, look("bbbba"));
    let t = visual.update(|_, cx| theme::tokens(cx).clone());
    let grounds = |row: u64| view.read_with(&visual, |v, _| v.grounds(row, 16, &t));
    let (others, found) = (theme::match_tone(&t), theme::found_tone(&t));
    // The match gone to begins on the first row, with the selected byte; the next one goes over its end.
    assert_eq!(
        grounds(0),
        [
            (4..9, others),
            (12..16, others),
            (4..5, t.primary.opacity(0.22)),
            (4..9, found)
        ]
    );
    assert_eq!(grounds(16), [(0..1, others), (4..9, others), (12..16, others)]);
}

#[test]
fn a_run_is_parted_where_a_ground_begins_and_ends() {
    let t = theme::Tokens::light();
    let (a, b) = (theme::match_tone(&t), theme::found_tone(&t));
    let runs = [(0..6, ByteClass::Text), (6..10, ByteClass::Null)];
    let parts = |grounds: &[Ground]| {
        let parts = highlights(&runs, grounds, &t);
        parts
            .map(|(range, style)| (range, style.background_color))
            .collect::<Vec<_>>()
    };
    assert_eq!(parts(&[]), [(0..6, None), (6..10, None)]);
    assert_eq!(
        parts(&[(2..8, a)]),
        [(0..2, None), (2..6, Some(a)), (6..8, Some(a)), (8..10, None)]
    );
    // Of grounds over each other the last one counts.
    assert_eq!(
        parts(&[(2..6, a), (3..5, b)]),
        [
            (0..2, None),
            (2..3, Some(a)),
            (3..5, Some(b)),
            (5..6, Some(a)),
            (6..10, None)
        ]
    );
}
