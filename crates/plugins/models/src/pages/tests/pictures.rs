//! "Save pictures…": the size, the ground and the angle that somebody chooses, and files that are there already.

use super::*;

fn page_for(files: &[(&str, &[u8])]) -> Page {
    let paths: Vec<&str> = files.iter().map(|(path, _)| *path).collect();
    window(files).run("savePictures", &paths)
}

fn block() -> Vec<u8> {
    stl_of(&box_of([10.0, 20.0, 30.0]))
}

/// What Glint was asked to write to the picture at `path`.
fn written(window: &Window, path: &str) -> Json {
    let bytes = window.around.files.borrow().bytes(path);
    let about = bytes.strip_prefix(b"\x89PNG").expect("a PNG");
    serde_json::from_slice(about).expect("what was asked for")
}

#[test]
fn a_picture_is_as_large_as_somebody_says() {
    let page = page_for(&[("D:\\a.stl", &block())]);
    assert_eq!(page.fact("New file"), "a.png");
    page.fill("Width", 640);
    page.fill("Height", 360);
    page.press("Save the picture");
    let picture = written(&page.window, "D:\\a.png");
    assert_eq!([&picture["width"], &picture["height"]], [640, 360]);
    assert_eq!(picture["steps"][0]["on"][2], "#ffffff");
    assert_eq!(page.notices(), ["The file is written"]);
}

#[test]
fn the_ground_is_kept_and_can_be_nothing_at_all() {
    let page = page_for(&[("D:\\a.stl", &block())]);
    page.fill("Background", "other");
    page.fill("Color", "#ff8000");
    page.press("Save the picture");
    assert_eq!(written(&page.window, "D:\\a.png")["steps"][0]["on"][2], "#ff8000");
    let again = page.window.run("savePictures", &["D:\\a.stl"]);
    assert_eq!([again.held("Background"), again.held("Color")], ["other", "#ff8000"]);
    again.fill("Background", "none");
    again.press("Save the picture");
    // The first one is still there.
    assert!(written(&page.window, "D:\\a (2).png")["steps"][0]["on"].is_null());
}

#[test]
fn what_is_seen_has_the_shape_of_what_is_saved() {
    let page = page_for(&[("D:\\a.stl", &block())]);
    page.fill("Width", 3_000);
    page.fill("Height", 1_000);
    let seen = Seen::on(&page);
    assert_eq!((seen.width, seen.height), (800, 267));
    page.fill("Height", 8_000);
    page.fill("Width", 8_000);
    assert_eq!(page.field("Width")["wrong"], "The picture is too large");
    assert!(!page.can("Save the picture"));
}

#[test]
fn all_models_get_one_and_a_broken_one_is_named() {
    let file = block();
    let page = page_for(&[("D:\\a.stl", &file), ("D:\\b.stl", &file), ("D:\\c.stl", b"solid")]);
    page.press("Save 3 pictures");
    let files = page.window.around.files.borrow();
    assert_eq!(
        ["a", "b", "c"].map(|name| files.has(&format!("D:\\{name}.png"))),
        [true, true, false]
    );
    drop(files);
    let shown = page.shown().to_string();
    assert!(
        shown.contains("c.stl") && shown.contains("It isn't a 3D model"),
        "{shown}"
    );
}
