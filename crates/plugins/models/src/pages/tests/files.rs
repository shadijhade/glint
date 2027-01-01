//! The thumbnails and the columns in the lists of files.

use super::*;
use crate::made::{base64, zipped};

const MODEL: [&str; 1] = ["120 × 80 × 35 mm"];

/// What the two columns say of the file at `path`.
fn columns(window: &Window, path: &str) -> [Json; 2] {
    let mut row = window.columns(&["dimensions", "triangles"], &[path]).remove(0);
    let triangles = row.pop().expect("two columns");
    [row.pop().expect("two columns"), triangles]
}

fn board() -> Vec<u8> {
    stl_of(&box_of([120.0, 80.0, 35.0]))
}

/// A model in each format, as the plugin itself writes it.
fn in_each_format(stl: &[u8]) -> Vec<(String, Vec<u8>)> {
    let window = window(&[("D:\\a.stl", stl)]);
    let others = ["obj", "3mf", "glb", "ply"].map(|format| {
        let page = window.run("convert", &["D:\\a.stl"]);
        page.fill("New format", format);
        page.press("Convert");
        let path = format!("D:\\a.{format}");
        let bytes = window.around.files.borrow().bytes(&path);
        (path, bytes)
    });
    let mut all = vec![("D:\\a.stl".to_owned(), stl.to_vec())];
    all.extend(others);
    all
}

#[test]
fn a_model_has_the_same_thumbnail_and_columns_in_every_format() {
    for (path, bytes) in in_each_format(&board()) {
        let window = window(&[(&path, &bytes)]);
        assert_eq!(columns(&window, &path), [json!(MODEL[0]), json!(12)], "{path}");
        let (picture, bytes) = window
            .thumbnail("thumbnail", &path)
            .expect("no fault")
            .expect("a picture");
        let seen = Seen::of(&picture, &bytes);
        assert_eq!((seen.width, seen.height), (256, 256));
        assert!(
            seen.is_solid(128, 128) && !seen.is_solid(0, 0) && !seen.is_solid(255, 255),
            "{path}"
        );
        let (wide, _) = seen.size();
        assert!(
            wide > 230,
            "{path}: it is as large as there is room for it, and not {wide}"
        );
        assert!(window.glint.logged.borrow().is_empty());
    }
}

#[test]
fn a_thumbnail_has_the_colors_that_lie_beside_the_file() {
    let model = b"mtllib a.mtl\nusemtl red\nv 0 0 0\nv 9 0 0\nv 9 0 9\nv 0 0 9\nf 1 2 3 4";
    let window = window(&[("D:\\a.obj", model), ("D:\\a.mtl", b"newmtl red\nKd 1 0 0")]);
    let (picture, bytes) = window
        .thumbnail("thumbnail", "D:\\a.obj")
        .expect("no fault")
        .expect("a picture");
    assert_eq!(Seen::of(&picture, &bytes).color(), 0);
    // For a column nobody looks there.
    window.glint.asked.borrow_mut().clear();
    assert_eq!(columns(&window, "D:\\a.obj"), [json!("9 × 0 × 9 mm"), json!(2)]);
    assert_eq!(read_of(&window, "a.mtl"), 0);
}

#[test]
fn what_is_up_counts_in_the_lists_too() {
    let (up, file) = (json!({ "up": { "stl": "y" } }), board());
    let window = window_with(up, &[("D:\\a.stl", &file)]);
    assert_eq!(columns(&window, "D:\\a.stl")[0], "120 × 35 × 80 mm");
    let own = window
        .thumbnail("thumbnail", "D:\\a.stl")
        .expect("no fault")
        .expect("a picture");
    let other = super::window(&[("D:\\a.stl", &file)]).thumbnail("thumbnail", "D:\\a.stl");
    assert_ne!(own.1, other.expect("no fault").expect("a picture").1);
}

#[test]
fn both_columns_read_a_file_once_until_it_changes() {
    let window = window(&[]);
    let add = |bytes: Vec<u8>, modified| {
        let file = File::of_bytes(bytes).changed_at(modified);
        window.around.files.borrow_mut().add("D:\\a.stl", file);
    };
    add(board(), 1);
    columns(&window, "D:\\a.stl");
    let read = read_of(&window, "a.stl");
    columns(&window, "D:\\a.stl");
    assert_eq!(read_of(&window, "a.stl"), read);
    add(stl_of(&box_of([1.0, 2.0, 3.0])), 2);
    assert_eq!(columns(&window, "D:\\a.stl")[0], "1 × 2 × 3 mm");
}

#[test]
fn only_the_head_of_a_large_glb_is_read_for_a_column() {
    let triangles: Vec<Triangle> = (0..50_000)
        .map(|at| box_at([1.0; 3], [f64::from(at), f64::from(at % 7), 0.0])[0])
        .collect();
    let (_, glb) = in_each_format(&stl_of(&triangles)).swap_remove(3);
    let window = window(&[("D:\\a.glb", &glb)]);
    assert_eq!(columns(&window, "D:\\a.glb")[1], 50_000);
    assert!(
        glb.len() > 1_000_000 && read_of(&window, "a.glb") < 100_000,
        "{}",
        read_of(&window, "a.glb")
    );
}

#[test]
fn what_is_no_model_stays_empty() {
    let (file, none) = (board(), stl_of(&[]));
    let files: [(&str, &[u8]); 6] = [
        ("D:\\empty.stl", b""),
        ("D:\\none.stl", &none),
        ("D:\\broken.glb", &file),
        ("D:\\broken.3mf", &file),
        ("D:\\words.obj", b"Only some words"),
        ("D:\\none.ply", b"ply"),
    ];
    let window = window(&files);
    let online = File::of_bytes(file.clone()).online();
    window.around.files.borrow_mut().add("D:\\online.stl", online);
    for (path, _) in files {
        assert_eq!(columns(&window, path), [Json::Null, Json::Null], "{path}");
        assert_eq!(window.thumbnail("thumbnail", path), Ok(None), "{path}");
    }
    // What would have to be downloaded first isn't touched.
    assert_eq!(columns(&window, "D:\\online.stl"), [Json::Null, Json::Null]);
    assert_eq!(read_of(&window, "online.stl"), 0);
    assert_eq!(*window.glint.logged.borrow(), []);
    let cloud = CLOUD.replace("1 1 1", "1 2 1500");
    let window = super::window(&[("D:\\a.ply", cloud.as_bytes())]);
    assert_eq!(
        columns(&window, "D:\\a.ply"),
        [json!("0.001 × 0.002 × 1.5 m"), Json::Null]
    );
}

/// The bytes of a picture's file that is called `name`. Nobody looks into it here.
fn drawn(name: &str) -> Vec<u8> {
    format!("{name} ").repeat(40).into_bytes()
}

/// Which of those the thumbnail of a file is.
fn shows(window: &Window, function: &str, path: &str) -> Option<String> {
    let (_, bytes) = window.thumbnail(function, path).expect("no fault")?;
    String::from_utf8(bytes).ok()?.split(' ').next().map(str::to_owned)
}

/// A picture as slicers write it into a text.
fn written(name: &str, sides: &str, kind: &str) -> String {
    let packed = base64(&drawn(name));
    let lines: Vec<&str> = packed
        .as_bytes()
        .chunks(78)
        .filter_map(|line| std::str::from_utf8(line).ok())
        .collect();
    format!(
        ";\n; {kind} begin {sides} 99\n; {}\n; {kind} end\n;\n",
        lines.join("\n; ")
    )
}

#[test]
fn a_sliced_model_shows_the_picture_in_it() {
    let pictures = [
        written("tiny", "16x16", "thumbnail"),
        written("large", "640x480", "thumbnail_JPG"),
        written("small", "220x124", "thumbnail"),
        written("strange", "300x300", "thumbnail_QOI"),
    ];
    let text = format!(
        "; generated by PrusaSlicer 2.8.0\n{}\nG28 ; home\n",
        pictures.join("\n")
    );
    let window = window(&[
        ("D:\\a.gcode", text.as_bytes()),
        ("D:\\old.gco", text.replace('\n', "\r\n").as_bytes()),
        ("D:\\tiny.gcode", pictures[0].as_bytes()),
        ("D:\\none.gcode", b"G28\nG1 X10\n"),
    ]);
    assert_eq!(shows(&window, "sliced", "D:\\a.gcode").as_deref(), Some("large"));
    assert_eq!(shows(&window, "sliced", "D:\\old.gco").as_deref(), Some("large"));
    assert_eq!(shows(&window, "sliced", "D:\\tiny.gcode"), None);
    assert_eq!(shows(&window, "sliced", "D:\\none.gcode"), None);
    assert!(window.glint.logged.borrow().is_empty());
}

#[test]
fn a_binary_sliced_model_has_it_in_front_of_the_moves() {
    let block = |kind: u16, about: &[u16], name: &str| {
        let data = drawn(name);
        let size = u32::try_from(data.len()).expect("it is small").to_le_bytes();
        let about: Vec<u8> = about.iter().flat_map(|one| one.to_le_bytes()).collect();
        // It isn't packed, and has a checksum behind it.
        [&kind.to_le_bytes()[..], &[0; 2], &size, &about, &data, &[0; 4]].concat()
    };
    let head = b"GCDE\x01\0\0\0\x01\0".to_vec();
    let blocks = [
        head,
        block(3, &[0], "printer"),
        block(5, &[2, 313, 173], "strange"),
        block(5, &[0, 380, 285], "right"),
        block(1, &[0], "moves"),
        block(5, &[0, 260, 260], "late"),
    ];
    let file = blocks.concat();
    let window = window(&[
        ("D:\\a.bgcode", &file),
        ("D:\\cut.bgcode", &file[..300]),
        ("D:\\b.bgcode", b"GCDE"),
    ]);
    assert_eq!(shows(&window, "sliced", "D:\\a.bgcode").as_deref(), Some("right"));
    assert_eq!(shows(&window, "sliced", "D:\\cut.bgcode"), None);
    assert_eq!(shows(&window, "sliced", "D:\\b.bgcode"), None);
    assert!(window.glint.logged.borrow().is_empty());
}

#[test]
fn a_3mf_without_a_model_shows_what_its_program_drew() {
    let links = |path: &str| {
        format!(
            "<Relationships><Relationship Target=\"/3D/3dmodel.model\" \
             Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/><Relationship \
             Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail\" \
             Target=\"{path}\"/></Relationships>"
        )
    };
    let plate = drawn("plate");
    let file = |links: &str| {
        let all: [(&str, &[u8]); 3] = [
            ("3D/3dmodel.model", b"<model><build/></model>"),
            ("Metadata/plate_1.png", &plate),
            ("_rels/.rels", links.as_bytes()),
        ];
        zipped(&all)
    };
    let (there, gone) = (
        file(&links("/Metadata/plate_1.png")),
        file(&links("/Metadata/plate_2.png")),
    );
    let window = window(&[("D:\\a.3mf", &there), ("D:\\gone.3mf", &gone)]);
    assert_eq!(shows(&window, "thumbnail", "D:\\a.3mf").as_deref(), Some("plate"));
    assert_eq!(shows(&window, "thumbnail", "D:\\gone.3mf"), None);
}
