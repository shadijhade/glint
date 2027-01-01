//! Tries the plugin in a window of Glint that the kit plays: this file the preview, and those below it all else.

mod convert;
mod files;
mod pictures;
mod printing;

use super::numbers::{sides_text, surface_text, volume_text};
use crate::made::{CLOUD, Triangle, box_at, box_of, obj_lines, stl_of, turned, without};
use crate::plugin;
use glint_plugin::test::{File, Page, Window};
use serde_json::{Value as Json, json};
use std::fmt::Write as _;

/// A window in which the plugin keeps this, with these files.
fn window_with(keeps: Json, files: &[(&str, &[u8])]) -> Window {
    let may = json!([{ "read": "chosen" }, { "read": "beside" }, { "read": "shown" }, { "write": "beside" }]);
    let window = Window::open(plugin(), &may, json!({}));
    if let Json::Object(keeps) = keeps {
        window.glint.store.borrow_mut().extend(keeps);
    }
    for (path, bytes) in files {
        window.around.files.borrow_mut().add(path, File::of_bytes(*bytes));
    }
    window
}

fn window(files: &[(&str, &[u8])]) -> Window {
    window_with(json!({}), files)
}

/// The preview of the first of these files.
fn preview_of(files: &[(&str, &[u8])]) -> Page {
    window(files).preview("model", files[0].0)
}

/// A picture of pixels: how wide and high it is, and four bytes for each pixel.
struct Seen {
    width: usize,
    height: usize,
    data: Vec<u8>,
}

impl Seen {
    fn of(picture: &Json, bytes: &[u8]) -> Self {
        let number = |value: &Json| value.as_u64().and_then(|n| usize::try_from(n).ok()).expect("a number");
        let (at, length) = (number(&picture["bytes"][0]), number(&picture["bytes"][1]));
        Self {
            width: number(&picture["width"]),
            height: number(&picture["height"]),
            data: bytes[at..at + length].to_vec(),
        }
    }

    /// The picture on a page.
    fn on(page: &Page) -> Self {
        let blocks = page.blocks();
        let picture = blocks
            .iter()
            .find(|block| block["picture"].is_object())
            .expect("a picture");
        Self::of(&picture["picture"], &page.pictures())
    }

    fn is_solid(&self, across: usize, down: usize) -> bool {
        self.data[(down * self.width + across) * 4 + 3] > 127
    }

    /// The pixels in which there is something of the model.
    fn places(&self) -> Vec<(usize, usize)> {
        let all = (0..self.height).flat_map(|down| (0..self.width).map(move |across| (across, down)));
        all.filter(|(across, down)| self.is_solid(*across, *down)).collect()
    }

    /// How wide and high the model is in it.
    fn size(&self) -> (usize, usize) {
        let places = self.places();
        let long = |of: fn(&(usize, usize)) -> usize| {
            let (low, high) = (places.iter().map(of).min(), places.iter().map(of).max());
            high.zip(low).map_or(0, |(high, low)| high - low)
        };
        (long(|place| place.0), long(|place| place.1))
    }

    /// Of red, green and blue, which there is most of.
    fn color(&self) -> usize {
        let sum = |part: usize| -> u64 {
            let pixels = self.data.as_chunks::<4>().0.iter();
            pixels.map(|pixel| u64::from(pixel[part]) * u64::from(pixel[3])).sum()
        };
        (0..3).max_by_key(|part| sum(*part)).expect("a part")
    }
}

/// Whether two sizes have the same shape, but for what gets lost between pixels.
fn is_shaped(seen: &Seen, wide: usize, high: usize) -> bool {
    let size = seen.size();
    (size.0 * high).abs_diff(size.1 * wide) * 50 < size.1 * wide
}

/// Two boxes in two colors: 10 wide, 20 deep and 30 high, and a small one far to the right of it.
fn two() -> String {
    let (large, small) = (box_of([10.0, 20.0, 30.0]), box_at([2.0; 3], [40.0, 0.0, 0.0]));
    let (large, small) = (obj_lines(&large, ""), obj_lines(&small, ""));
    format!("# Blender 5.1\nmtllib two.mtl\no red\nusemtl red\n{large}o blue\nusemtl blue\n{small}")
}

const TWO_COLORS: &[u8] = b"newmtl red\nKd 1 0 0\nnewmtl blue\nKd 0 0 1";

#[test]
fn a_model_says_what_there_is_to_know_of_it() {
    let page = preview_of(&[("D:\\two.obj", two().as_bytes()), ("D:\\two.mtl", TWO_COLORS)]);
    for (name, value) in [
        // Blender writes an OBJ with its y up.
        ("Dimensions", json!("42 × 30 × 20 mm")),
        ("Triangles", json!(24)),
        ("Parts", json!(2)),
        ("Materials", json!("red, blue")),
        ("Made with", json!("Blender 5.1")),
        ("Surface", json!("22.24 cm²")),
        ("Volume", json!("6.008 cm³")),
        ("Closed", json!("Yes")),
    ] {
        assert_eq!(page.fact(name), value, "{name}");
    }
    // What is long is only begun.
    let long = format!(
        "# Created by {}\n{}",
        "Blenders".repeat(5_000),
        obj_lines(&box_of([1.0, 2.0, 3.0]), "")
    );
    let page = preview_of(&[("D:\\a.obj", long.as_bytes())]);
    assert_eq!(page.fact("Made with"), format!("{}…", "Blenders".repeat(10)));
    // What is a hair below 1 of a unit is 1 of it, and not 1,000 of the one below.
    assert_eq!(volume_text(999.999_94), "1 cm³");
    assert_eq!(surface_text(99.999_994), "1 cm²");
    assert_eq!(sides_text([999.999_94, 20.0, 10.0]), "1 × 0.02 × 0.01 m");
}

#[test]
fn nobody_knows_how_much_is_in_a_model_with_a_hole() {
    let triangles = box_of([10.0; 3]);
    let page = preview_of(&[("D:\\a.stl", &stl_of(&without(&triangles, &[2])))]);
    assert_eq!(page.fact("Closed"), json!({ "chip": "1 hole", "tone": "warn" }));
    assert_eq!(page.fact("Volume"), Json::Null);
    // One that faces inwards changes nothing in that.
    let mut inwards = triangles.clone();
    inwards[0] = turned(inwards[0]);
    let page = preview_of(&[("D:\\a.stl", &stl_of(&inwards))]);
    assert_eq!([page.fact("Volume"), page.fact("Surface")], ["1 cm³", "6 cm²"]);
    // Neither does one whose end is 1e-16 beside its begin, as programs make them.
    let around = |step: u32| {
        let angle = f64::from(step) * std::f64::consts::FRAC_PI_4;
        [angle.cos(), angle.sin(), 0.0]
    };
    let cone: Vec<Triangle> = (0..8)
        .flat_map(|step| {
            let (from, to) = (around(step), around(step + 1));
            [[from, to, [0.0, 0.0, 1.0]], [to, from, [0.0; 3]]]
        })
        .collect();
    assert_eq!(preview_of(&[("D:\\a.stl", &stl_of(&cone))]).fact("Closed"), "Yes");
}

#[test]
fn what_is_up_is_kept_for_the_next_file_of_the_type() {
    let (own, next) = (stl_of(&box_of([10.0, 20.0, 30.0])), stl_of(&box_of([1.0, 2.0, 3.0])));
    let window = window(&[("D:\\a.stl", &own), ("D:\\b.stl", &next)]);
    let page = window.preview("model", "D:\\a.stl");
    assert_eq!(window.around.renewals.get(), 0);
    page.fill("Up axis", "y");
    assert_eq!(page.fact("Dimensions"), "10 × 30 × 20 mm");
    // The thumbnails and the columns are others from now on.
    assert_eq!(window.around.renewals.get(), 1);
    assert_eq!(window.preview("model", "D:\\b.stl").fact("Dimensions"), "1 × 3 × 2 mm");
    assert_eq!(window.kept("up"), json!({ "stl": "y" }));
}

#[test]
fn a_model_is_seen_from_each_side_and_turned() {
    let page = preview_of(&[("D:\\a.stl", &stl_of(&box_of([10.0, 20.0, 30.0])))]);
    for (view, wide, high) in [("Side", 20, 30), ("Above", 10, 20), ("Front", 10, 30)] {
        page.press(view);
        assert!(
            is_shaped(&Seen::on(&page), wide, high),
            "{view}: {:?}",
            Seen::on(&page).size()
        );
    }
    let front = Seen::on(&page).size();
    // Nothing is around it.
    assert!(!Seen::on(&page).is_solid(0, 0));
    // Half of the picture's width is a quarter of a turn, so this is its side.
    page.drag(0.5, 0.0);
    assert!(is_shaped(&Seen::on(&page), 20, 30));
    assert!(!page.asks("Dragging"));
    page.press("Front");
    // It can be moved aside all the time, and however far that is, a part of it is there.
    page.pan(0.1, 0.0);
    assert_eq!(Seen::on(&page).size(), front);
    page.pan(9.0, 9.0);
    assert!(Seen::on(&page).size().0 > 0);
}

#[test]
fn a_large_model_can_be_moved_with_the_mouse_alone() {
    let page = preview_of(&[("D:\\a.stl", &stl_of(&box_of([10.0, 20.0, 30.0])))]);
    page.press("Front");
    let front = Seen::on(&page).size();
    page.zoom(1.5, [0.5, 0.5]);
    assert!((Seen::on(&page).size().0 * 2).abs_diff(front.0 * 3) < 6);
    page.fill("Dragging", "moves");
    page.drag(0.5, 0.0);
    // Its left half is at the right now, and it still faces the viewer.
    let seen = Seen::on(&page);
    let row: Vec<bool> = (0..seen.width)
        .map(|across| seen.is_solid(across, seen.height / 2))
        .collect();
    assert!(
        row.iter()
            .position(|is| *is)
            .is_some_and(|first| first > seen.width / 2)
    );
    assert_eq!(row.last(), Some(&true));
}

#[test]
fn what_is_pointed_at_stays_where_it_is_while_the_model_grows() {
    let page = preview_of(&[("D:\\a.stl", &stl_of(&box_of([10.0, 20.0, 30.0])))]);
    page.press("Front");
    // The lower left corner of its front, in thousandths of the picture.
    let corner = || {
        let seen = Seen::on(&page);
        let places = seen.places();
        let left = places.iter().map(|place| place.0).min().expect("a model");
        let low = places.last().expect("a model").1;
        (left * 1_000 / seen.width, low * 1_000 / seen.height)
    };
    let before = corner();
    let part = |thousandths: usize| f64::from(u32::try_from(thousandths).expect("it is small")) / 1_000.0;
    page.zoom(1.6, [part(before.0), part(before.1)]);
    let after = corner();
    assert!(
        before.0.abs_diff(after.0) < 10 && before.1.abs_diff(after.1) < 10,
        "{before:?}, {after:?}"
    );
}

#[test]
fn a_model_has_its_colors_or_a_color_for_each_part() {
    let page = preview_of(&[("D:\\two.obj", two().as_bytes()), ("D:\\two.mtl", TWO_COLORS)]);
    let own = Seen::on(&page);
    assert_eq!(own.color(), 0, "there is more of the red box");
    for look in ["edges", "shape", "parts"] {
        page.fill("Show", look);
        assert_ne!(Seen::on(&page).data, own.data, "{look}");
    }
    page.fill("Show", "own");
    assert_eq!(Seen::on(&page).data, own.data);
}

#[test]
fn a_cloud_of_points_has_nothing_else_to_say() {
    let page = preview_of(&[("D:\\a.ply", CLOUD.as_bytes())]);
    assert_eq!(
        [page.fact("Dimensions"), page.fact("Points")],
        [json!("1 × 1 × 1 mm"), json!(2)]
    );
    assert_eq!(page.fact("Closed"), Json::Null);
    assert!(page.asks("Up axis") && !page.asks("Show"));
}

#[test]
fn what_is_left_out_of_a_model_is_said_below_it() {
    let page = preview_of(&[(
        "D:\\a.obj",
        b"mtllib none.mtl\nusemtl red\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\nf 1 2 9",
    )]);
    let gone = [
        "1 broken triangle is left out",
        "Its colors aren't there, as “none.mtl” is missing",
    ];
    assert_eq!(page.texts(), gone);
    // Of many pictures that are gone, one is named.
    let mut looks = String::new();
    for number in 0..300 {
        writeln!(looks, "newmtl {number}\nmap_Kd wall {number}.png").expect("a text has room");
    }
    let model = b"mtllib a.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nusemtl 7\nf 1/1 2/1 3/1";
    let page = preview_of(&[("D:\\a.obj", model), ("D:\\a.mtl", looks.as_bytes())]);
    assert_eq!(page.texts(), ["300 pictures aren't there, such as “wall 0.png”"]);
    // And one that is there but that nothing reads is missed too.
    let looks = b"newmtl 7\nmap_Kd wood.tga";
    let page = preview_of(&[
        ("D:\\a.obj", model),
        ("D:\\a.mtl", looks),
        ("D:\\wood.tga", b"Of its own kind"),
    ]);
    assert_eq!(page.texts(), ["A picture on it can't be read"]);
    assert_eq!(page.fact("Triangles"), 1);
}

/// How many bytes of a file the plugin has asked for.
fn read_of(window: &Window, name: &str) -> u64 {
    let asked = window.glint.asked.borrow();
    let reads = asked.iter().filter(|(method, params)| {
        method == "fs.read" && params["path"].as_str().is_some_and(|path| path.ends_with(name))
    });
    reads
        .map(|(_, params)| params["length"].as_u64().unwrap_or(u64::MAX / 1_000))
        .sum()
}

#[test]
fn a_preview_that_is_closed_stops_to_read() {
    let triangles = vec![box_of([1.0; 3])[0]; 400_000];
    let file = stl_of(&triangles);
    let window = window(&[("D:\\a.stl", &file)]);
    window.glint.stops_at(f64::MIN_POSITIVE);
    window.begin_preview("model", "D:\\a.stl");
    let read = read_of(&window, "a.stl");
    assert!(read > 0 && read < file.len() as u64, "{read} of {}", file.len());
    assert!(window.glint.logged.borrow().is_empty());
}
