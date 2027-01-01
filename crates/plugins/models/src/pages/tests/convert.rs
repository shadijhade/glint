//! "Convert…": what is there without a question, what the page says of the new file, and what goes wrong.

use super::*;

/// An OBJ with two parts and two colors.
const COLORED: &str = "v 0 0 0 1 0 0\nv 1 0 0 1 0 0\nv 0 2 0 1 0 0\nv 0 0 3 0 0 1\nv 1 0 3 0 0 1\nv 0 2 3 0 0 1
o Lower\nf 1 2 3\no Upper\nf 4 5 6";

const FAR: &str = "STL has no room for places this far from zero, so the model moves closer to it";

fn block() -> Vec<u8> {
    stl_of(&box_of([10.0, 20.0, 30.0]))
}

/// The page for all of these files.
fn page_for(files: &[(&str, &[u8])]) -> Page {
    let paths: Vec<&str> = files.iter().map(|(path, _)| *path).collect();
    window(files).run("convert", &paths)
}

/// What the preview of the same window says of the sides of a file.
fn sides(page: &Page, path: &str) -> Json {
    page.window.preview("model", path).fact("Dimensions")
}

/// The first point of a binary STL.
fn first_point(bytes: &[u8]) -> [f32; 3] {
    std::array::from_fn(|along| {
        let at = 96 + along * 4;
        f32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"))
    })
}

#[test]
fn the_format_is_what_most_need_and_then_what_was_chosen_last() {
    for (path, data, format) in [
        ("D:\\a.stl", block(), "3mf"),
        ("D:\\a.ply", CLOUD.into(), "obj"),
        ("D:\\a.obj", COLORED.into(), "stl"),
    ] {
        let page = page_for(&[(path, &data)]);
        assert_eq!(page.held("New format"), format);
        assert_eq!(page.fact("New file"), format!("a.{format}"));
    }
    let page = page_for(&[("D:\\a.stl", &block())]);
    page.fill("New format", "glb");
    page.press("Convert");
    assert_eq!(page.notices(), ["The file is written"]);
    page.window.around.files.borrow_mut().add("D:\\b.obj", COLORED);
    assert_eq!(page.window.run("convert", &["D:\\b.obj"]).held("New format"), "glb");
    // A file that has it already becomes something else.
    assert_eq!(page.window.run("convert", &["D:\\a.glb"]).held("New format"), "stl");
}

#[test]
fn what_a_file_does_not_say_of_its_numbers_is_asked() {
    let page = page_for(&[("D:\\a.stl", &block())]);
    assert_eq!(page.fact("Dimensions"), "10 × 20 × 30 mm");
    page.fill("Old unit", "25.4");
    page.fill("Old up axis", "y");
    assert_eq!(page.fact("Dimensions"), "254 × 762 × 508 mm");
    page.press("Convert");
    assert_eq!(sides(&page, "D:\\a.3mf"), "254 × 762 × 508 mm");
    // What is up is kept for files of this type, and only for those.
    page.window.around.files.borrow_mut().add("D:\\a.obj", COLORED);
    assert_eq!(page.window.run("convert", &["D:\\a.stl"]).held("Old up axis"), "y");
    assert_eq!(page.window.run("convert", &["D:\\a.obj"]).held("Old up axis"), "z");
    // A 3MF says it all itself.
    let page = page.window.run("convert", &["D:\\a.3mf"]);
    assert!(!page.asks("Old unit") && !page.asks("Old up axis") && page.asks("New unit"));
}

#[test]
fn a_new_file_has_the_unit_and_the_way_up_that_its_program_needs() {
    for format in ["stl", "obj", "ply"] {
        let (path, data) = match format {
            "stl" => ("D:\\a.obj", obj_lines(&box_of([10.0, 20.0, 30.0]), "").into_bytes()),
            _ => ("D:\\a.stl", block()),
        };
        let page = page_for(&[(path, &data)]);
        page.fill("New format", format);
        page.fill("New unit", "10");
        page.fill("New up axis", "y");
        page.press("Convert");
        // An OBJ says what its numbers mean, so it is as large as before.
        let path = format!("D:\\a.{format}");
        let after = if format == "obj" {
            "10 × 20 × 30 mm"
        } else {
            "1 × 3 × 2 mm"
        };
        assert_eq!(sides(&page, &path), after, "{format}");
        let written = page.window.around.files.borrow().bytes(&path);
        let has_corner = String::from_utf8_lossy(&written).contains("\nv 1 3 0");
        assert_eq!(has_corner, format == "obj");
    }
}

#[test]
fn what_stays_behind_is_said_before_a_file_is_written() {
    let page = page_for(&[("D:\\a.obj", COLORED.as_bytes())]);
    let colors = "STL has no room for colors, so they stay behind";
    assert_eq!(
        page.texts(),
        [colors, "STL has no room for 2 parts, so they become one"]
    );
    page.fill("New format", "ply");
    assert_eq!(page.texts(), ["PLY has no room for 2 parts, so they become one"]);
    page.fill("New format", "glb");
    assert_eq!(page.texts(), [""; 0]);
    let page = page_for(&[("D:\\a.ply", CLOUD.as_bytes())]);
    page.fill("New format", "stl");
    assert_eq!(page.texts(), ["It has only points, and STL has only room for surfaces"]);
    assert!(!page.can("Convert"));
}

#[test]
fn a_model_moves_in_an_stl_only_where_it_would_lose_its_shape() {
    let near = box_at([10.0, 20.0, 30.25], [9_000.5, -20_000.0, 12.0]);
    let far = box_at([10.0, 20.0, 30.25], [4_500_000.25, -5_500_000.0, 100.0]);
    for (triangles, texts, first) in [
        (near, vec![], [9_000.5, -20_000.0, 12.0]),
        (far, vec![FAR], [0.25, 0.0, 100.0]),
    ] {
        let page = page_for(&[("D:\\a.obj", obj_lines(&triangles, "").as_bytes())]);
        assert_eq!(page.texts(), texts);
        page.press("Convert");
        let written = page.window.around.files.borrow().bytes("D:\\a.stl");
        assert_eq!(first_point(&written).map(f64::from), first);
    }
    // It can also be too far only in its new unit.
    let page = page_for(&[(
        "D:\\a.obj",
        obj_lines(&box_at([1.0, 2.0, 3.0], [9_000.123_4, 0.0, 0.0]), "").as_bytes(),
    )]);
    assert_eq!(page.texts(), [""; 0]);
    page.fill("Old unit", "1000");
    assert_eq!(page.texts(), [FAR]);
}

#[test]
fn files_that_are_there_stay_as_they_are() {
    let model = format!("mtllib a.mtl\n{COLORED}\nusemtl red\nf 1 2 6");
    let window = window(&[("D:\\a.obj", model.as_bytes()), ("D:\\a.mtl", b"newmtl red\nKd 1 0 0")]);
    let page = window.run("convert", &["D:\\a.obj"]);
    page.fill("New format", "glb");
    page.press("Convert");
    let glb = window.around.files.borrow().bytes("D:\\a.glb");
    let window = super::window(&[("D:\\a.glb", &glb), ("D:\\a.mtl", b"mine"), ("D:\\a.stl", b"mine")]);
    let page = window.run("convert", &["D:\\a.glb"]);
    page.fill("New format", "obj");
    page.press("Convert");
    let files = window.around.files.borrow();
    assert!(!files.has("D:\\a.obj"));
    assert_eq!([files.text("D:\\a.mtl"), files.text("D:\\a.stl")], ["mine", "mine"]);
    // The new one still finds its own colors.
    assert!(files.text("D:\\a (2).obj").contains("\nmtllib a (2).mtl\n"));
    assert!(
        files
            .text("D:\\a (2).mtl")
            .starts_with("# Written by Models for Glint\n")
    );
}

#[test]
fn a_name_can_have_signs_that_mean_something_in_the_files() {
    let name = "50% 'ünï' & #1 立方体";
    let (model, looks) = (format!("D:\\{name}.obj"), format!("D:\\{name}.mtl"));
    let text = format!("mtllib {name}.mtl\nusemtl red\n{COLORED}");
    let files: [(&str, &[u8]); 3] = [
        (&model, text.as_bytes()),
        (&looks, b"newmtl red\nmap_Kd a b.png"),
        ("D:\\a b.png", b"\x89PNG"),
    ];
    for format in ["3mf", "glb", "ply", "stl"] {
        let page = window(&files).run("convert", &[&model]);
        page.fill("New format", format);
        page.press("Convert");
        let written = page.window.preview("model", &format!("D:\\{name}.{format}"));
        assert_eq!(written.fact("Triangles"), 2, "{format}");
    }
}

#[test]
fn a_broken_file_does_not_stop_the_others() {
    let file = block();
    let page = page_for(&[("D:\\a.stl", &file), ("D:\\b.stl", b""), ("D:\\c.stl", &file)]);
    page.press("Convert 3 files");
    assert!(page.says("2 of 3 files are written"), "{:?}", page.texts());
    let shown = page.shown().to_string();
    assert!(shown.contains("b.stl") && shown.contains("It is empty"), "{shown}");
    let files = page.window.around.files.borrow();
    assert_eq!(
        ["a", "b", "c"].map(|name| files.has(&format!("D:\\{name}.3mf"))),
        [true, false, true]
    );
    drop(files);
    // A format can have no room for what is left of a model.
    let line = [[0.0; 3], [0.0; 3], [1.0, 0.0, 0.0]];
    let page = page_for(&[("D:\\a.stl", &stl_of(&[line]))]);
    page.press("Convert");
    assert!(
        page.shown()
            .to_string()
            .contains("None of its triangles has an area, and 3MF has no room for those")
    );
    assert!(!page.window.around.files.borrow().has("D:\\a.3mf"));
}

#[test]
fn what_is_written_when_somebody_stops_it_stays() {
    let file = block();
    let page = page_for(&[("D:\\a.stl", &file), ("D:\\b.stl", &file), ("D:\\c.stl", &file)]);
    page.window.glint.stops_at(1.5);
    page.starts("Convert 3 files");
    assert_eq!(page.texts(), ["1 of 3 files are written"]);
    let paths = page.window.around.files.borrow().paths();
    assert_eq!(
        paths,
        ["D:\\a.3mf", "D:\\a.stl", "D:\\b.stl", "D:\\c.stl"],
        "no half files"
    );
}
