//! Pictures: drawn here or from Windows' thumbnail, their tools, and the ones nobody can draw.

use super::*;
use crate::components::preview::picture;

#[gpui_kit::test]
fn a_picture_is_drawn_here_and_says_its_size(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    picture::force_inline(Some(2));
    let mut env = setup(cx);
    env.select("photo.bmp");
    assert_eq!(env.body(), Some(Body::Picture));
    let picture = env.picture();
    env.until("the picture decodes", |env| {
        picture.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    assert_eq!(picture.read_with(&env.visual, |p, _| p.dimensions()), Some((4, 2)));
    assert!(env.has("4 × 2 px"));
    assert!(env.has("Picture: photo.bmp"));
    // Windows' tools for a picture on disk, most used first, one row: BMPs rotate (and are wallpaper); the row
    // holds two, the rest are under "…". An opaque picture has no backdrop to choose.
    assert!(env.has_id("preview-rotate") && env.has_id("preview-colors"));
    assert!(!env.has_id("preview-copy-text") && !env.has_id("preview-wallpaper"));
    assert!(!env.has_id("preview-backdrop"), "nothing shows through it");
    env.click("preview-picture-more");
    let rows = picture.read_with(&env.visual, PictureView::menu_labels);
    assert_eq!(rows, ["Copy text", "Wallpaper"]);
}

#[gpui_kit::test]
fn a_see_through_picture_has_a_backdrop_and_a_jpeg_never_does(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    picture::force_inline(Some(2));
    let mut env = setup(cx);
    env.select("photo.bmp");
    let picture = env.picture();
    env.until("the picture decodes", |env| {
        picture.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    picture.update(&mut env.visual, |p, cx| p.set_alpha(true, cx));
    env.visual.update(TestWindowExt::render_frame);
    env.click("preview-picture-more");
    let rows = picture.read_with(&env.visual, PictureView::menu_labels);
    assert_eq!(rows, ["Copy text", "Wallpaper", "Backdrop: Checks"]);
    // Choosing it from the menu cycles it.
    env.click(("menu-row", 2usize));
    assert_eq!(picture.read_with(&env.visual, |p, _| p.backdrop()), Backdrop::Dark);
}

#[test]
fn a_picture_is_see_through_when_any_pixel_is_not_opaque() {
    assert!(!picture::has_alpha(&[1, 2, 3, 255, 4, 5, 6, 255]));
    assert!(picture::has_alpha(&[1, 2, 3, 255, 4, 5, 6, 254]));
    assert!(!picture::has_alpha(&[]));
}

#[gpui_kit::test]
fn zoom_backdrop_and_windows_tools_work_on_a_picture(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    picture::force_inline(Some(2));
    let mut env = setup(cx);
    env.select("photo.bmp");
    let picture = env.picture();
    env.until("the picture decodes", |env| {
        picture.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    env.visual.update(TestWindowExt::render_frame);
    // The wheel zooms by steps of 1.2; up zooms in.
    env.visual.update(|window, cx| {
        window.scroll("preview-picture", ScrollDelta::Pixels(point(px(0.), px(40.))), cx);
    });
    assert_eq!(picture.read_with(&env.visual, |p, _| p.zoom()), 1.2);
    assert!(env.has("Zoom: 1.2×"));
    // Clicking the zoom chip resets it; a double-click toggles 2×.
    env.click("preview-zoom");
    assert_eq!(picture.read_with(&env.visual, |p, _| p.zoom()), 1.);
    env.visual
        .update(|window, cx| window.double_click("preview-picture", cx));
    assert_eq!(picture.read_with(&env.visual, |p, _| p.zoom()), 2.);
    // The wheel down to 1 and no further.
    for _ in 0..8 {
        env.visual.update(|window, cx| {
            window.scroll("preview-picture", ScrollDelta::Pixels(point(px(0.), px(-40.))), cx);
        });
    }
    assert_eq!(picture.read_with(&env.visual, |p, _| p.zoom()), 1.);
    // Rotate (in the row) and Wallpaper (under "…") ask Windows.
    env.click("preview-rotate");
    env.click("preview-picture-more");
    env.click(("menu-row", 1usize));
    assert_eq!(env.fake.count("rotate"), 1);
    assert_eq!(env.fake.count("wallpaper"), 1);
}

/// A scroll with no vertical part (a tilt wheel, a touchpad moved sideways) zooms neither in nor out.
#[gpui_kit::test]
fn a_sideways_scroll_leaves_a_pictures_zoom_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    picture::force_inline(Some(2));
    let mut env = setup(cx);
    env.select("photo.bmp");
    let picture = env.picture();
    env.until("the picture decodes", |env| {
        picture.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    env.visual.update(TestWindowExt::render_frame);
    env.visual.update(|window, cx| {
        window.scroll("preview-picture", ScrollDelta::Pixels(point(px(0.), px(40.))), cx);
    });
    assert_eq!(picture.read_with(&env.visual, |p, _| p.zoom()), 1.2);
    for sideways in [px(40.), px(-40.)] {
        env.visual.update(|window, cx| {
            window.scroll("preview-picture", ScrollDelta::Pixels(point(sideways, px(0.))), cx);
        });
        assert_eq!(picture.read_with(&env.visual, |p, _| p.zoom()), 1.2);
    }
}

#[gpui_kit::test]
fn copy_text_puts_the_text_on_the_clipboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    picture::force_inline(Some(2));
    let mut env = setup(cx);
    *env.fake.lines.borrow_mut() = vec!["Invoice".into(), "2026-10-24".into()];
    env.select("photo.bmp");
    let picture = env.picture();
    env.until("the picture decodes", |env| {
        picture.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    env.click("preview-picture-more");
    env.click(("menu-row", 0usize));
    env.until("the text is copied", |env| {
        env.visual.read_from_clipboard().and_then(|item| item.text()).as_deref() == Some("Invoice\n2026-10-24")
    });
    // With the clipboard held by another program, nothing is copied and a notice says so.
    let _held = testing::held_clipboard(&mut env.visual, "before");
    env.click("preview-picture-more");
    env.click(("menu-row", 0usize));
    env.until("a notice", |env| testing::notices(&mut env.visual) > 0);
    assert!(testing::take_down_not_copied(&mut env.visual));
    assert_eq!(testing::clipboard_text(&mut env.visual).as_deref(), Some("before"));
}

/// What Windows read in a picture reaches the clipboard even when the window closed while Windows was reading.
#[gpui_kit::test]
fn the_text_in_a_picture_reaches_the_clipboard_after_its_window_closes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    picture::force_inline(Some(2));
    let mut env = setup(cx);
    *env.fake.lines.borrow_mut() = vec!["Invoice".into()];
    env.select("photo.bmp");
    let picture = env.picture();
    env.until("the picture decodes", |env| {
        picture.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    env.visual
        .write_to_clipboard(ClipboardItem::new_string("before".into()));
    let (release, gate) = async_channel::bounded(1);
    *env.fake.ocr_gate.borrow_mut() = Some(gate);
    env.click("preview-picture-more");
    env.click(("menu-row", 0usize));
    env.visual.update(|window, _| window.remove_window());
    release.try_send(()).expect("the gate opens");
    env.visual.run_until_parked();
    assert_eq!(testing::clipboard_text(&mut env.visual).as_deref(), Some("Invoice"));
}

#[gpui_kit::test]
fn the_color_picker_reads_the_pixel_under_the_pointer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("photo.bmp");
    let picture = env.picture();
    env.until("the picture decodes", |env| {
        picture.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    env.visual.update(TestWindowExt::render_frame);
    env.click("preview-colors");
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        window.hover("preview-picture", cx);
    });
    env.visual.update(TestWindowExt::render_frame);
    assert!(env.has("#336699"), "the BMP is one color");
    // Clicking the picture copies it.
    env.click("preview-picture");
    assert_eq!(
        env.visual.read_from_clipboard().and_then(|item| item.text()).as_deref(),
        Some("#336699")
    );
    // With the clipboard held by another program, nothing is copied and a notice says so.
    let _held = testing::held_clipboard(&mut env.visual, "before");
    env.click("preview-picture");
    assert_eq!(testing::clipboard_text(&mut env.visual).as_deref(), Some("before"));
    assert!(testing::take_down_not_copied(&mut env.visual));
}

#[gpui_kit::test]
fn a_picture_gpui_cannot_decode_is_shown_from_windows_thumbnail(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    // A "picture" of a kind GPUI can't read (HEIC); Windows has a thumbnail of it.
    std::fs::write(env.dir.join("shot.heic"), b"\0\0\0\x18ftypheic").expect("written");
    *env.fake.thumbnail.borrow_mut() = Some(thumbnail_answer(6, 3, [1, 2, 3]));
    let entry = file(&env.folder, "shot.heic", 14, 20);
    let view = env
        .visual
        .update(|window, cx| cx.new(|cx| PictureView::new(entry, window, cx)));
    env.until("the thumbnail stands in", |env| {
        view.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    assert_eq!(view.read_with(&env.visual, |p, _| p.dimensions()), Some((6, 3)));
    assert_eq!(env.fake.count("thumbnail"), 1);
}

#[gpui_kit::test]
fn a_picture_nobody_can_draw_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    std::fs::write(env.dir.join("broken.heic"), b"nothing a picture").expect("written");
    let entry = file(&env.folder, "broken.heic", 17, 21);
    let view = env
        .visual
        .update(|window, cx| cx.new(|cx| PictureView::new(entry, window, cx)));
    env.until("it fails", |env| {
        view.read_with(&env.visual, |p, _| p.failure().is_some())
    });
    assert_eq!(
        view.read_with(&env.visual, |p, _| p.failure().map(str::to_string))
            .as_deref(),
        Some("This image can't be shown here")
    );
}

#[gpui_kit::test]
fn a_picture_too_big_to_decode_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    std::fs::write(env.dir.join("huge.bmp"), bmp(2, 2, [0, 0, 0])).expect("written");
    let mut entry = file(&env.folder, "huge.bmp", 65 << 20, 22);
    entry.size = 65 << 20;
    let view = env
        .visual
        .update(|window, cx| cx.new(|cx| PictureView::new(entry, window, cx)));
    env.until("it is refused", |env| {
        view.read_with(&env.visual, |p, _| p.failure().is_some())
    });
    assert_eq!(
        view.read_with(&env.visual, |p, _| p.failure().map(str::to_string))
            .as_deref(),
        Some("Too big to preview here: open it to read it.")
    );
}
