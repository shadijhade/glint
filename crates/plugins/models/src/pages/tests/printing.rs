//! "Check for printing…": what its page says of a model, what "Repair" writes, and what is there the next time.

use super::*;

const CUBE: [f64; 3] = [20.0; 3];

fn cube() -> Vec<u8> {
    stl_of(&box_of(CUBE))
}

/// A cube without its upper side, with a triangle that faces inwards and one that is there twice.
fn faulty() -> Vec<u8> {
    let whole = box_of(CUBE);
    let mut triangles = vec![turned(whole[0])];
    triangles.extend(without(&whole, &[0, 2, 3]));
    triangles.push(whole[5]);
    stl_of(&triangles)
}

fn page_for(files: &[(&str, &[u8])]) -> Page {
    let paths: Vec<&str> = files.iter().map(|(path, _)| *path).collect();
    window(files).run("checkForPrinting", &paths)
}

/// The cells of the table on a page, row by row.
fn rows(page: &Page) -> Vec<Json> {
    let table = page.blocks().into_iter().find(|block| block["table"].is_object());
    let rows = table.map(|table| table["table"]["rows"].clone()).unwrap_or_default();
    let rows = rows.as_array().cloned().unwrap_or_default();
    rows.into_iter()
        .map(|row| row.get("cells").cloned().unwrap_or(row))
        .collect()
}

#[test]
fn a_model_without_faults_takes_so_much_plastic() {
    let page = page_for(&[("D:\\cube.stl", &cube())]);
    assert_eq!(page.texts(), ["A printer can make it as it is"]);
    assert_eq!(
        [page.fact("Dimensions"), page.fact("Fits the printer")],
        ["20 × 20 × 20 mm", "Yes"]
    );
    // Its walls are 2,400 mm² times 0.85 mm, and 15% of the rest is filled.
    assert_eq!(page.fact("Plastic"), "About 3.6 g, 1.2 m");
    page.fill("Infill", 100);
    assert_eq!(page.fact("Plastic"), "About 9.9 g, 3.3 m");
    page.fill("Plastic", "ABS");
    assert_eq!(page.fact("Plastic"), "About 8.3 g, 3.3 m");
    assert!(!page.can("Repair"));
    // What is there twice takes no more of it.
    let twice = [box_of(CUBE), box_of(CUBE)].concat();
    let page = page_for(&[("D:\\cube.stl", &stl_of(&twice))]);
    assert_eq!(
        page.texts(),
        ["A printer can make it. Repair takes out the triangles that aren't needed"]
    );
    assert_eq!(page.fact("Plastic"), "About 3.6 g, 1.2 m");
}

#[test]
fn the_printer_is_kept_as_it_was_typed() {
    let page = page_for(&[("D:\\cube.stl", &cube())]);
    page.fill("Printer height", 10);
    assert_eq!(
        page.fact("Fits the printer"),
        json!({ "chip": "Only at 50%", "tone": "warn" })
    );
    page.fill("Printer width", 100);
    let next = page.window.run("checkForPrinting", &["D:\\cube.stl"]);
    assert_eq!([next.held("Printer width"), next.held("Printer height")], [100, 10]);
    assert_eq!(next.held("Printer depth"), 256);
}

#[test]
fn the_faults_are_counted_and_mended_in_a_copy() {
    let file = faulty();
    let page = page_for(&[("D:\\cube.stl", &file)]);
    assert!(page.texts()[0].starts_with("Red: holes"), "{:?}", page.texts());
    assert_eq!(
        page.texts()[1],
        "A printer will have trouble with it. Repair writes a mended copy next to it"
    );
    for fault in ["Holes", "Triangles facing inwards", "Triangles there twice"] {
        assert_eq!(page.fact(fault), 1, "{fault}");
    }
    // Nobody can say how much is in something with a hole.
    assert_eq!(page.fact("Plastic"), Json::Null);
    page.press("Repair");
    assert!(
        page.says("“cube repaired.stl” is written, and a printer can make it"),
        "{:?}",
        page.texts()
    );
    assert_eq!(page.fact("Plastic"), "About 3.6 g, 1.2 m");
    assert_eq!(page.window.around.files.borrow().bytes("D:\\cube.stl"), file);
    let copy = page.window.preview("model", "D:\\cube repaired.stl");
    assert_eq!(
        [copy.fact("Triangles"), copy.fact("Volume")],
        [json!(12), json!("8 cm³")]
    );
}

#[test]
fn a_mended_copy_stands_as_the_model_does_and_has_its_colors() {
    for (head, sides) in [
        ("# Blender 4.2.1", "10 × 30 × 20 mm"),
        ("# Exported from SketchUp\n# File units = inches", "254 × 762 × 508 mm"),
        ("# This file uses centimeters as units", "100 × 300 × 200 mm"),
    ] {
        let lines = obj_lines(&without(&box_of([10.0, 20.0, 30.0]), &[0]), "");
        let model = format!("{head}\nmtllib a.mtl\nusemtl red\n{lines}");
        let window = window(&[("D:\\a.obj", model.as_bytes()), ("D:\\a.mtl", b"newmtl red\nKd 1 0 0")]);
        let page = window.run("checkForPrinting", &["D:\\a.obj"]);
        assert_eq!(page.fact("Dimensions"), sides);
        page.press("Repair");
        assert_eq!(page.fact("Dimensions"), sides);
        assert_eq!(window.columns(&["dimensions"], &["D:\\a repaired.obj"])[0][0], sides);
        let files = window.around.files.borrow();
        assert!(files.text("D:\\a repaired.obj").contains("\nmtllib a repaired.mtl\n"));
        assert!(files.text("D:\\a repaired.mtl").contains("\nnewmtl red\nKd 1 0 0\n"));
    }
}

#[test]
fn of_several_files_the_first_with_a_fault_is_shown() {
    let (cube, faulty) = (cube(), faulty());
    let page = page_for(&[
        ("D:\\a.stl", &cube),
        ("D:\\b.stl", &faulty),
        ("D:\\c.stl", b""),
        ("D:\\d.stl", &faulty),
    ]);
    let said = json!(rows(&page)).to_string();
    assert_eq!(
        [said.matches("Ready").count(), said.matches("Needs repair").count()],
        [1, 2],
        "{said}"
    );
    assert!(said.contains("It is empty"), "{said}");
    assert_eq!(page.list("table").ticked(), [1]);
    page.press("Repair 2 models");
    let files = page.window.around.files.borrow();
    let is_mended = ["a", "b", "c", "d"].map(|name| files.has(&format!("D:\\{name} repaired.stl")));
    assert_eq!(is_mended, [false, true, false, true]);
    drop(files);
    assert_eq!(json!(rows(&page)).to_string().matches("Ready").count(), 3);
    assert_eq!(page.fact("Plastic for all of them"), "About 11 g, 3.7 m");
    page.list("table").open(2);
    assert!(page.says("It is empty"));
}

#[test]
fn what_somebody_stops_can_go_on() {
    let (cube, faulty) = (cube(), faulty());
    let window = window(&[("D:\\a.stl", &cube), ("D:\\b.stl", &cube), ("D:\\c.stl", &cube)]);
    // As the second begins, before Glint has given anything of it. Once it is read, it can be over before anybody hears how
    // far it is.
    window.glint.stops_at(1.0);
    let page = window.begin("checkForPrinting", &["D:\\a.stl", "D:\\b.stl", "D:\\c.stl"]);
    assert_eq!(json!(rows(&page)).to_string().matches("Ready").count(), 1);
    page.press("Go on checking");
    assert_eq!(json!(rows(&page)).to_string().matches("Ready").count(), 3);
    assert!(!page.has("Go on checking"));
    // A repair leaves no half file, and what wasn't mended can be.
    let window = super::window(&[("D:\\a.stl", &faulty), ("D:\\b.stl", &faulty)]);
    let page = window.run("checkForPrinting", &["D:\\a.stl", "D:\\b.stl"]);
    window.glint.stops_at(1.4);
    page.starts("Repair 2 models");
    let has = |name: &str| window.around.files.borrow().has(&format!("D:\\{name} repaired.stl"));
    assert_eq!([has("a"), has("b")], [true, false]);
    page.press("Show it");
    page.press("Repair");
    assert!(has("b"));
}

#[test]
fn what_has_no_surface_can_not_be_printed() {
    let line = [[1.0; 3], [2.0, 1.0, 1.0], [3.0, 1.0, 1.0]];
    for (path, data, why) in [
        (
            "D:\\a.ply",
            CLOUD.into(),
            "It has only points, and no surface that could be printed",
        ),
        (
            "D:\\a.stl",
            stl_of(&[line, line]),
            "None of its triangles has an area, so there is no surface that could be printed",
        ),
    ] {
        let page = window(&[(path, &data)]).begin("checkForPrinting", &[path]);
        assert_eq!(page.failed(page.number), why);
    }
    // A tiny one has another unit most of the time.
    let page = page_for(&[("D:\\a.stl", &stl_of(&box_of([0.1; 3])))]);
    assert!(page.says("It is tiny. If its numbers aren't millimeters, convert it and choose its unit there"));
}
