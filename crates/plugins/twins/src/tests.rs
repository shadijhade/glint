//! Goes through the pages as the script was gone through: both have to find the same, say the same and plan the same.
//!
//! In `gold/walks.z` are made-up folders with copies, links and pictures that look more or less alike, with what somebody did
//! there and what came of that. What they show is painted here as it was for the script.

use crate::finding::files::{names_of, touching};
use crate::finding::looks::{Look, SAME, SIDE};
use crate::{plugin, words};
use glint_plugin::files::Item;
use glint_plugin::picture::Pixels;
use glint_plugin::test::walks::{self, Walk, bytes_of};
use glint_plugin::test::{File, Page, Window};
use serde_json::{Value as Json, json};

/// The walks, packed with zlib.
const WALKS: &[u8] = include_bytes!("gold/walks.z");

/// What the script made of the painted pictures: their numbers, their looks, and how alike each is to the one before.
const LOOKS: &str = include_str!("gold/looks.txt");

/// The first of January 2026.
const NOW: u64 = 1_767_225_600_000;

/// What the plugin may do, as its `plugin.json` says it.
fn may() -> Json {
    json!([{ "read": "chosen" }, { "read": "picked" }, { "plan": true }])
}

/// A wave that goes up and down in straight lines, from -32 to 32.
const fn zigzag(at: i32) -> i32 {
    ((at & 127) - 64).abs() - 32
}

/// The picture with this number: one of forty scenes, with one of six degrees of what a worse file does to it. There is
/// nothing in it but whole numbers, so that it is the same as the script was shown.
fn painted(number: i32, width: u32, height: u32) -> Vec<u8> {
    let (scene, degree) = (number / 6, number % 6);
    let fault = [0, 0, 6, 20, 50, 110][usize::try_from(degree).expect("a degree")];
    let more = |by: i32| if scene > 8 { scene % by } else { 0 };
    let (wide, high) = (1 + scene % 4 + more(7), 1 + scene % 3 + more(5));
    let shift = i32::from(degree == 1);
    let place = |at: u32, side: u32| i32::try_from(at * 64 / side).expect("a place");
    let mut pixels = Vec::new();
    for (y, x) in (0..height).flat_map(|y| (0..width).map(move |x| (y, x))) {
        let (across, down) = (place(x, width) + shift, place(y, height));
        let wave = if scene > 5 { zigzag((across * down) >> 2) } else { 0 };
        let light = 128 + zigzag(across * wide * 3 + scene * 17) + zigzag(down * high * 4 + scene * 29) + wave;
        for (color, by) in (0..).zip([0, 9, -14]) {
            let seed = (across - shift) * 31 + down * 1_733 + color * 7_919 + number * 104_729;
            let chance = seed.cast_unsigned().wrapping_mul(2_654_435_761) >> 24;
            let noise = chance.cast_signed() % (2 * fault + 1) - fault;
            let value = light + by * (1 + scene % 3) + if fault > 0 { noise } else { 0 };
            pixels.push(u8::try_from(value.clamp(0, 255)).expect("a byte"));
        }
        pixels.push(match scene {
            4 if across - shift > 40 => 0,
            7 => 128 + u8::try_from(down & 31).expect("a byte"),
            _ => 255,
        });
    }
    pixels
}

/// What a picture looks like whose pixels `paint` gives.
fn look_of(paint: impl Fn(u32, u32) -> Vec<u8>) -> Look {
    let side = u32::try_from(SIDE).expect("a side");
    Look::of(&Pixels {
        width: SIDE,
        height: SIDE,
        data: paint(side, side).into(),
    })
}

#[test]
fn each_walk_goes_as_it_went_with_the_script() {
    let wrong = walks::wrong(WALKS, |walk| {
        let own = Walk::begin(plugin(), &may(), walk, bytes_of);
        for (path, about) in walk["files"].as_object().into_iter().flatten() {
            let number = about["pattern"].as_i64().and_then(|number| i32::try_from(number).ok());
            if let Some(number) = number {
                let mut files = own.window.around.files.borrow_mut();
                files.paint(path, painted, number);
            }
        }
        own
    });
    assert!(wrong.is_empty(), "{} are wrong:\n{}", wrong.len(), wrong.join("\n\n"));
}

#[test]
fn a_picture_looks_as_it_did_to_the_script() {
    let mut before: Option<Look> = None;
    let mut count = 0;
    for line in LOOKS.lines() {
        let parts: Vec<&str> = line.split(' ').collect();
        let [number, gold, like] = parts[..] else {
            panic!("a number, a look and how alike it is: {line}");
        };
        let number = number.parse().expect("a number");
        let look = look_of(|width, height| painted(number, width, height));
        assert_eq!(look.written(), gold, "{number}");
        assert_eq!(Look::read(gold).as_ref(), Some(&look), "{number}");
        let own = look.likeness(before.as_ref().unwrap_or(&look), 0.0);
        let like: f64 = like.parse().expect("a number");
        assert_eq!(
            own.to_bits(),
            like.to_bits(),
            "{number}: {own}, and the script had {like}"
        );
        before = Some(look);
        count += 1;
    }
    assert_eq!(count, 160);
    assert!(Look::read("").is_none() && Look::read("AAAA").is_none() && Look::read("?").is_none());
}

#[test]
fn pictures_are_as_alike_as_the_share_of_their_waves_that_both_have() {
    let look = |first: u64, count: u32| Look {
        waves: [first, 0, 0, 0],
        count,
        colors: [0; 48],
    };
    let (one, other) = (look(0xb_ffff_ffff, 35), look(0xe_ffff_0000, 19));
    // Of 54 waves, 18 are only in one of them.
    assert!((one.likeness(&other, 0.0) - 100.0 * 2.0 / 3.0).abs() < 1e-9);
    assert!(one.likeness(&other, 70.0).total_cmp(&0.0).is_eq());
    // A plain color has no waves, and is as far from another one as it looks.
    let plain = |red: u8, blue: u8| look_of(|width, height| [red, 30, blue, 255].repeat((width * height) as usize));
    assert!(plain(200, 30).likeness(&plain(200, 30), 0.0) > 99.9);
    assert!(plain(200, 30).likeness(&plain(30, 200), 0.0) < 60.0);
    // What is see-through is looked at on white, whatever color is under it.
    let nothing = look_of(|width, height| [0, 0, 0, 0].repeat((width * height) as usize));
    let white = look_of(|width, height| [255; 4].repeat((width * height) as usize));
    assert!(nothing.likeness(&white, 0.0) >= SAME);
}

#[test]
fn a_folder_in_which_something_was_unticked_is_so_too_once_the_other_folder_lacks_all_of_it() {
    let is_unwanted = touching(&[r"C:\Photos\Private\b.txt", r"C:\Photos\Old"]);
    for (path, is) in [
        (r"C:\Photos\Private", true),
        (r"C:\Photos\Old\1.txt", true),
        (r"C:\Photos\Private\a.txt", false),
        (r"C:\Photos\Old times", false),
    ] {
        assert_eq!(is_unwanted(path), is, "{path}");
    }
}

#[test]
fn folders_are_told_apart_by_as_much_of_their_paths_as_it_takes() {
    let names = |paths: &[&str]| {
        let folders = paths.iter().map(|path| Item {
            path: (*path).to_owned(),
            ..Item::default()
        });
        names_of(&folders.collect::<Vec<Item>>())
    };
    assert_eq!(names(&[r"C:\Me\Photos"]), ["Photos"]);
    assert_eq!(names(&[r"C:\Me\Photos", r"E:\Photos"]), [r"Me\Photos", r"E:\Photos"]);
    assert_eq!(names(&[r"D:\", r"\\nas\share"]), ["D:", "share"]);
    // One that is there twice has no name of its own.
    assert_eq!(names(&[r"C:\a", r"C:\a"]), [r"C:\a", r"C:\a"]);
}

/// A window on a PC with these files, each changed so many days after the first.
fn window_with<'a>(files: impl IntoIterator<Item = (&'a str, &'a str, u64)>) -> Window {
    let window = Window::open(plugin(), &may(), json!({}));
    for (path, text, day) in files {
        let file = File::from(text).changed_at(NOW + day * 86_400_000);
        window.around.files.borrow_mut().add(path, file);
    }
    window
}

/// The names in the table, with a tick before those that are to go.
fn shown(page: &Page) -> Vec<String> {
    let list = page.list_of("copies");
    let ticked = list.ticked();
    let named = |(number, row): (usize, Json)| {
        let name = row[0]["file"].as_str().unwrap_or_default();
        format!("{}{name}", if ticked.contains(&number) { "✓ " } else { "" })
    };
    list.tiles().into_iter().enumerate().map(named).collect()
}

#[test]
fn a_copy_that_has_changed_since_stays_and_so_do_all_when_the_one_to_keep_is_gone() {
    let window = window_with([
        (r"D:\a\1.txt", "the same", 1),
        (r"D:\a\2.txt", "the same", 2),
        (r"D:\a\3.txt", "the same", 3),
        (r"D:\a\4.md", "also the same", 1),
        (r"D:\a\5.md", "also the same", 2),
        (r"D:\a\6.iso", "these are the same", 1),
        (r"D:\a\7.iso", "these are the same", 2),
        (r"D:\a\8.iso", "these are the same", 3),
    ]);
    let page = window.run("twins", &[r"D:\a"]);
    assert_eq!(
        shown(&page),
        [
            "6.iso",
            "✓ 7.iso",
            "✓ 8.iso",
            "1.txt",
            "✓ 2.txt",
            "✓ 3.txt",
            "4.md",
            "✓ 5.md"
        ]
    );
    {
        let mut files = window.around.files.borrow_mut();
        files.remove(r"D:\a\1.txt");
        files.add(r"D:\a\7.iso", File::from("but not any more.."));
    }
    page.press("Recycle 5 files and free 65 B");
    assert_eq!(window.around.plans.borrow().len(), 1);
    let left = ["2.txt", "3.txt", "4.md", "6.iso", "7.iso"].map(|name| format!(r"D:\a\{name}"));
    assert_eq!(window.around.files.borrow().paths(), left);
    assert!(page.says("2 files have changed since they were compared, such as “7.iso”. They stay"));
    assert!(page.says("31 B are in the Recycle Bin, and free once it is emptied"));
}

#[test]
fn a_search_that_is_stopped_keeps_what_it_has_found() {
    let pairs: Vec<(String, String)> = (0..40)
        .flat_map(|pair| {
            let text = "x".repeat(100 - pair);
            [
                (format!(r"D:\a\{pair}.txt"), text.clone()),
                (format!(r"D:\a\{pair} (2).txt"), text),
            ]
        })
        .collect();
    let window = window_with(pairs.iter().map(|(path, text)| (path.as_str(), text.as_str(), 0)));
    // Two files are read for each of them, so that ten are found before the 21st is asked for.
    window.glint.holds_back("fs.hash", 21);
    let page = window.begin("twins", &[r"D:\a"]);
    assert!(page.has("Stop looking"));
    page.press("Stop looking");
    assert!(
        page.says("It was stopped before it had seen everything"),
        "{:?}",
        page.texts()
    );
    assert!(!page.has("Stop looking"));
    assert_eq!(page.fact("Copies"), 10);
    // What is found can be recycled while the rest of it comes to its end.
    page.press("Recycle 10 files and free 955 B");
    window.glint.lets_go();
    page.checks(page.number);
    assert_eq!(
        (page.fact("Copies"), window.around.files.borrow().paths().len()),
        (json!(0), 70)
    );
    assert!(page.says("It was stopped before it had seen everything"));
}

#[test]
fn what_is_kept_can_be_anything() {
    let window = window_with([
        (r"D:\a\1.jpg", "one", 0),
        (r"D:\a\2.jpg", "one", 0),
        (r"D:\b\3.jpg", "one", 0),
    ]);
    for kept in [
        json!(null),
        json!(5),
        json!("x"),
        json!([1, 2]),
        json!({"kind": 3, "least": "x", "skip": [], "0": [1]}),
    ] {
        for key in ["twins", "keeps", "alike", "likeness", "sheet", "sheet 0", "sheet 39"] {
            window.glint.store.borrow_mut().insert(key.into(), kept.clone());
        }
        for (command, folders) in [
            ("twins", &[r"D:\a"][..]),
            ("alike", &[r"D:\a"][..]),
            ("compare", &[r"D:\a", r"D:\b"][..]),
        ] {
            let page = window.run(command, folders);
            assert!(!page.title().is_empty(), "{command} with {kept}");
            page.close();
        }
    }
}

#[test]
fn every_language_has_every_sentence() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    assert_eq!(glint_plugin::test::words::wrong(&source, words::LANGUAGES), [""; 0]);
}
