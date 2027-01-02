//! Goes through the pages as the script was gone through: both have to say the same, and to do the same with each picture.
//!
//! In `gold/walks.z` are made-up pictures of every kind, with what somebody did with them and what came of that. A test has no
//! Glint that draws: what is written of a picture is a text there that says what it is made of.

use crate::making::lettering::{shortened, width_of};
use crate::making::recipe::ratio_of;
use crate::{plugin, words};
use glint_num::{nearest_f64, saturating_usize};
use glint_plugin::js;
use glint_plugin::test::walks::{self, Walk, bytes_of, sum_of};
use glint_plugin::test::{File, Window};
use serde_json::{Map, Value as Json, json};

/// The walks, packed with zlib.
const WALKS: &[u8] = include_bytes!("gold/walks.z");

/// What the plugin may do, as its `plugin.json` says it.
fn may() -> Json {
    json!([{ "read": "chosen" }, { "write": "beside" }, { "read": "picked" }])
}

/// Pixels of a picture, of which `value` says each byte by its number.
fn pixels(width: u32, height: u32, value: fn(usize) -> usize) -> Vec<u8> {
    let count = width as usize * height as usize * 4;
    (0..count).map(|number| value(number).to_le_bytes()[0]).collect()
}

/// What the pictures of the walks show: one that is solid, one with gaps, and one with a few.
const PATTERNS: [fn(u32, u32) -> Vec<u8>; 3] = [
    |width, height| pixels(width, height, |n| if n % 4 == 3 { 255 } else { n * 37 }),
    |width, height| {
        pixels(width, height, |n| match n % 4 {
            3 => [0, 255, 128, 250, 249, 255, 255][n / 4 % 7],
            _ => n * 11,
        })
    },
    |width, height| {
        pixels(width, height, |n| match n % 4 {
            3 if (n / 4).is_multiple_of(251) => 0,
            3 => 251,
            _ => n,
        })
    },
];

/// What a picture is made of, with its keys in order. In the place of where its bytes are stands how many there are, and a sum
/// of them.
fn in_order(value: &Json, bytes: &[u8]) -> Json {
    match value {
        Json::Array(list) => list.iter().map(|one| in_order(one, bytes)).collect(),
        Json::Object(pairs) => {
            let mut keys: Vec<&String> = pairs.keys().collect();
            keys.sort();
            let pairs = keys.into_iter().map(|key| {
                let place = pairs[key].as_array().filter(|place| key == "bytes" && place.len() == 2);
                let own = place.map_or_else(
                    || in_order(&pairs[key], bytes),
                    |place| {
                        let [at, length] = [0, 1].map(|n| saturating_usize(place[n].as_f64().unwrap_or(0.0)));
                        json!([length, sum_of(&bytes[at..at + length])])
                    },
                );
                (key.clone(), own)
            });
            Json::Object(pairs.collect::<Map<String, Json>>())
        }
        other => other.clone(),
    }
}

/// What Glint would write of a picture, as the script was given it: a text that says what it is made of, as long as such a file
/// could be.
fn encoded(picture: &Json, bytes: &[u8]) -> Vec<u8> {
    let mut file = js::stringify(&in_order(picture, bytes)).into_bytes();
    let number = |key: &str| picture[key].as_f64().unwrap_or(0.0);
    let quality = if picture["as"] == "png" {
        1.0
    } else {
        number("quality") / 100.0
    };
    let most = js::round(300.0 + number("width") * number("height") / 400.0 * quality);
    let length = file.len().max(saturating_usize(most).min(60_000));
    file.resize(length, b' ');
    file
}

/// A picture of this size, whose file has so many bytes.
fn picture(width: u32, height: u32, length: u64) -> File {
    File::picture(width, height, PATTERNS[0]).as_large_as(length)
}

#[test]
fn each_walk_goes_as_it_went_with_the_script() {
    let wrong = walks::wrong(WALKS, |walk| {
        let own = Walk::begin(plugin(), &may(), walk, bytes_of);
        {
            let mut files = own.window.around.files.borrow_mut();
            files.encodes = Some(encoded);
            let pictures = walk["files"].as_object().into_iter().flatten();
            for (path, about) in pictures {
                let number = |key: &str| about[key].as_u64().and_then(|number| u32::try_from(number).ok());
                let mut file = match number("pattern").map(|pattern| PATTERNS[pattern as usize]) {
                    Some(pattern) => {
                        File::picture(number("width").unwrap_or(1), number("height").unwrap_or(1), pattern)
                    }
                    None => File::of_bytes(bytes_of(about)),
                };
                (file.pages, file.length) = (number("pages"), about["size"].as_u64());
                file.modified = about["modified"].as_u64();
                file.fails = about["fails"].as_str().map(str::to_owned);
                files.add(path, file);
            }
        }
        own
    });
    assert!(wrong.is_empty(), "{} are wrong:\n{}", wrong.len(), wrong.join("\n\n"));
}

/// The window in which a command is called for nine photos.
fn window_with_nine() -> (Window, Vec<String>) {
    let window = Window::open(plugin(), &may(), json!({}));
    window.around.files.borrow_mut().encodes = Some(encoded);
    let paths: Vec<String> = (0..9).map(|number| format!("D:\\Photos\\{number}.jpg")).collect();
    for path in &paths {
        window.around.files.borrow_mut().add(path, picture(400, 300, 9_000_000));
    }
    (window, paths)
}

#[test]
fn after_a_stop_each_picture_is_made_once_and_has_the_number_it_would_have_had() {
    for (command, word) in [("resize", "Make"), ("shrink", "Make"), ("mark", "Mark")] {
        // Four are made at once, so the last one begins when five are there.
        for stopped_at in [1.0, 2.0, 4.0, 5.0] {
            let (window, paths) = window_with_nine();
            let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
            let page = window.run(command, &paths);
            page.fill("names", "Trip {number}");
            let main = || {
                let mut buttons = page.buttons().into_iter();
                buttons.find(|label| label.starts_with(word) && label.contains("picture"))
            };
            window.glint.stops_at(stopped_at);
            page.starts(&main().expect("a button that makes them"));
            let made = || {
                let paths = window.around.files.borrow().paths();
                let made = paths.into_iter().filter(|path| path.contains("Trip"));
                made.collect::<Vec<String>>()
            };
            let count = made().len();
            let is_right = nearest_f64(count) >= stopped_at && count < 9;
            assert!(is_right, "{command}, stopped at {stopped_at}: {count} were made");
            let rest = main().expect("a button that makes the rest");
            let says = format!("{word} {} picture", 9 - count);
            let is_one = count == 8 && rest.contains("the picture");
            assert!(rest.starts_with(&says) || is_one, "{rest}, and {count} are made");
            page.press(&rest);
            let wanted: Vec<String> = (1..=9).map(|number| format!("D:\\Photos\\Trip {number}.jpg")).collect();
            assert_eq!(made(), wanted, "{command}, stopped at {stopped_at}");
        }
    }
}

#[test]
fn a_shape_is_two_numbers_with_a_sign_between_them() {
    for (shape, ratio) in [
        ("16:9", Some(16.0 / 9.0)),
        (" 4 x 3 ", Some(4.0 / 3.0)),
        ("2,5×1", Some(2.5)),
        ("1/2", Some(0.5)),
        ("0:1", None),
        ("1:0", None),
        ("1:2:3", None),
        ("1.:2", None),
        ("-1:2", None),
        ("٣:٢", None),
        ("same", None),
    ] {
        assert_eq!(ratio_of(shape), ratio, "{shape}");
    }
}

#[test]
fn a_long_name_loses_its_middle_between_two_signs() {
    assert_eq!(shortened("Holiday 2041.jpg", 100.0), "Holiday 2041.jpg");
    assert_eq!(shortened("Holiday in the mountains 2041.jpg", 6.0), "Holid…1.jpg");
    // A family is one sign, and no half of it is left.
    let family = "👨‍👩‍👧‍👦";
    let short = shortened(&family.repeat(5), width_of(family) * 2.5);
    assert_eq!(short, format!("{family}…{family}"));
    assert_eq!(shortened("wide", 0.1), "…");
}

#[test]
fn every_language_has_every_sentence() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    assert_eq!(glint_plugin::test::words::wrong(&source, words::LANGUAGES), [""; 0]);
}
