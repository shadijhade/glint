//! Goes through the pages as the script was gone through: both have to say the same, and to write the same photos byte for byte.
//!
//! In `gold/walks.z` are photos of every kind, some of them damaged, with what somebody did with them and what came of that.

use crate::{plugin, words};
use glint_plugin::test::walks::{self, Walk, bytes_of};
use glint_plugin::test::{File, Window};
use glint_plugin::unpack::crc32;
use serde_json::{Value as Json, json};
use std::time::{Duration, Instant};

/// The walks, packed with zlib. The script went them by the clock of Greenwich.
const WALKS: &[u8] = include_bytes!("gold/walks.z");

/// What the plugin may do, as its `plugin.json` says it.
fn may() -> Json {
    json!([
        { "read": "shown" }, { "read": "chosen" }, { "write": "beside" }, { "write": "chosen" }, { "plan": true }
    ])
}

#[test]
fn each_walk_goes_as_it_went_with_the_script() {
    let wrong = walks::wrong(WALKS, |walk| Walk::begin(plugin(), &may(), walk, bytes_of));
    assert!(wrong.is_empty(), "{} are wrong:\n{}", wrong.len(), wrong.join("\n\n"));
}

/// A number in so many bytes, the largest first.
fn large(number: usize, length: usize) -> Vec<u8> {
    number.to_be_bytes()[size_of::<usize>() - length..].to_vec()
}

/// A number in so many bytes, the smallest first.
fn small(number: usize, length: usize) -> Vec<u8> {
    number.to_le_bytes()[..length].to_vec()
}

/// A part of a JPEG behind its two letters.
fn segment(kind: u8, body: &[u8]) -> Vec<u8> {
    [&[0xff, kind], &large(body.len() + 2, 2)[..], body].concat()
}

/// A JPEG with these segments, with a picture of 5 by 5, and with something behind it.
fn jpeg(segments: &[u8], pixels: &[u8], behind: &[u8]) -> Vec<u8> {
    let frame = segment(0xc0, &[8, 0, 5, 0, 5, 1, 1, 0x11, 0]);
    let scan = segment(0xda, &[1, 1, 0, 0, 63, 0]);
    [b"\xff\xd8", segments, &frame, &scan, pixels, b"\xff\xd9", behind].concat()
}

/// A part of a PNG.
fn chunk(name: &[u8], body: &[u8]) -> Vec<u8> {
    let named = [name, body].concat();
    [
        &large(body.len(), 4)[..],
        &named,
        &large(crc32(&named).try_into().expect("a sum"), 4),
    ]
    .concat()
}

/// A PNG of 5 by 5 with these chunks.
fn png(chunks: &[u8]) -> Vec<u8> {
    let header = [large(5, 4), large(5, 4), vec![8, 2, 0, 0, 0]].concat();
    let [header, pixels, end] = [(b"IHDR", &header[..]), (b"IDAT", b"x"), (b"IEND", b"")].map(|(n, b)| chunk(n, b));
    [b"\x89PNG\r\n\x1a\n", &header[..], chunks, &pixels, &end].concat()
}

/// The same with this as what it says of itself. There is no limit for how long that is, as there is in a JPEG.
fn with_xmp(text: &str) -> Vec<u8> {
    let head = b"XML:com.adobe.xmp\0\0\0\0\0";
    png(&chunk(b"iTXt", &[head, text.as_bytes()].concat()))
}

/// A part of a HEIC.
fn boxed(name: &[u8], body: &[u8]) -> Vec<u8> {
    [&large(body.len() + 8, 4)[..], name, body].concat()
}

/// A HEIC with these parts in what it says of itself.
fn heic(parts: &[u8]) -> Vec<u8> {
    [
        boxed(b"ftyp", b"heic\0\0\0\0mif1"),
        boxed(b"meta", &[b"\0\0\0\0", parts].concat()),
        boxed(b"mdat", &[0; 1_000]),
    ]
    .concat()
}

/// An entry of a directory of a TIFF: its tag, its kind, how many there are, and the value or where that is.
fn entry([tag, kind, count, value]: [usize; 4]) -> Vec<u8> {
    [small(tag, 2), small(kind, 2), small(count, 4), small(value, 4)].concat()
}

/// A directory with these entries, and where the next one is.
fn directory(entries: &[[usize; 4]], next: usize) -> Vec<u8> {
    let all: Vec<u8> = entries.iter().copied().flat_map(entry).collect();
    [small(entries.len(), 2), all, small(next, 4)].concat()
}

/// A TIFF whose first directory begins with this.
fn tiff(body: &[u8]) -> Vec<u8> {
    [b"II*\0\x08\0\0\0", body].concat()
}

/// Photos that somebody has made to take long or to be too deep, by their names.
type Hostile = Vec<(&'static str, Vec<u8>)>;

/// JPEGs with very many parts, or with such as lead back to where they began.
fn jpegs() -> Hostile {
    let exif = [b"Exif\0\0", &tiff(&directory(&[[0x10f, 2, 4, 0x41_4141]], 0))[..]].concat();
    let whole = jpeg(&segment(0xe1, &exif), b"", b"");
    let photoshop = |blocks: &[u8]| segment(0xed, &[b"Photoshop 3.0\0", blocks].concat());
    let back = [b"8BIM\x04\x04\0\0", &large(0xffff_fff4, 4)[..], &[0; 40]].concat();
    let words = b"\x1c\x02\x5a\0\x01a".repeat(10_000);
    let words = [b"8BIM\x04\x04\0\0", &large(words.len(), 4)[..], &words].concat();
    vec![
        ("segments.jpg", jpeg(&segment(0xe1, b"").repeat(200_000), b"", b"")),
        ("fill.jpg", jpeg(&[0xff; 500_000], b"", b"")),
        ("comments.jpg", jpeg(&segment(0xfe, b"x").repeat(50_000), b"", b"")),
        ("exif.jpg", jpeg(&segment(0xe1, &exif).repeat(20_000), b"", b"")),
        ("in a row.jpg", whole.repeat(20_000)),
        ("pixels.jpg", jpeg(b"", &b"\xff\0".repeat(2_000_000), b"x")),
        (
            "scans.jpg",
            jpeg(b"", &b"\xff\xda\0\x02\x12\xff\xd0".repeat(200_000), b"x"),
        ),
        ("zeros.jpg", jpeg(b"", b"", &vec![0; 20_000_000])),
        ("back.jpg", jpeg(&photoshop(&back), b"", b"")),
        (
            "blocks.jpg",
            jpeg(
                &photoshop(&b"8BIM\0\x01\0\0\0\0\0\0".repeat(5_000)).repeat(20),
                b"",
                b"",
            ),
        ),
        ("words.jpg", jpeg(&photoshop(&words).repeat(5), b"", b"")),
    ]
}

/// What says something of itself as XMP does, without an end or a beginning.
fn with_much_xmp() -> Hostile {
    let head = "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:a=\"urn:a\">";
    let many = |text: &str, times: usize| text.repeat(times);
    let own = |text: String| with_xmp(&format!("{head}{text}"));
    let title = |text: String| own(format!("<dc:title>{text}</dc:title>"));
    let two = |one: &str, other: &str| own([many(one, 50_000), many(other, 50_000)].concat());
    let prefixes: Vec<String> = (0..20_000)
        .map(|number| format!("xmlns:p{number}=\"u{number}\""))
        .collect();
    let others: Vec<String> = (0..30_000)
        .map(|number| format!("<a:b{number}>x</a:b{number}>"))
        .collect();
    vec![
        ("nested.png", own(many("<a:b>", 200_000))),
        ("nested and closed.png", two("<a:b>", "</a:b>")),
        ("attributes in attributes.png", own(many("<a:b c:d=\"x\">", 5_000))),
        ("attributes.png", own(format!("<a:b {}/>", many("a:c=\"x\" ", 50_000)))),
        ("open attributes.png", own(many("<a b='", 100_000))),
        ("comments.png", own(many("<!--", 200_000))),
        ("instructions.png", own(many("<?", 200_000))),
        ("signs.png", title(format!("{};", many("&", 500_000)))),
        ("spaces.png", title(format!("{}x", many(" ", 1_000_000)))),
        ("prefixes.png", with_xmp(&format!("<x {}/>", prefixes.join(" ")))),
        ("others closed.png", two("<a:b>", "</a:c>")),
        ("one name.png", own(many("<a:b>x</a:b>", 30_000))),
        ("names.png", own(others.concat())),
    ]
}

/// The other kinds.
fn in_boxes_and_directories() -> Hostile {
    let pieces = (0..500).map(|number| [large(number, 2), large(0, 2), large(65_535, 2)].concat());
    let pieces: Vec<u8> = pieces.flatten().collect();
    let items = (0..20_000).map(|number| [large(number, 2), large(0, 2), b"Exif\0".to_vec()].concat());
    let items: Vec<u8> = items
        .flat_map(|item| boxed(b"infe", &[b"\x02\0\0\0", &item[..]].concat()))
        .collect();
    let places = (0..20_000).map(|number| {
        [
            large(number, 2),
            large(0, 2),
            large(1, 2),
            large(0, 4),
            large(900_000, 4),
        ]
        .concat()
    });
    let places: Vec<u8> = places.flatten().collect();
    let list = |name: &[u8], head: &[u8], all: &[u8]| boxed(name, &[head, all].concat());
    let many_items = [
        list(b"iinf", &[vec![0; 4], large(65_535, 2)].concat(), &items),
        list(
            b"iloc",
            &[vec![0, 0, 0, 0, 0x44, 0], large(20_000, 2)].concat(),
            &places,
        ),
    ];
    let row = |number: usize| 8 + (number + 1) * 18;
    let in_a_row = (0..50_000).flat_map(|number| directory(&[[0x10f, 2, 4, 0x41_4141]], row(number)));
    let nested = (0..30_000).flat_map(|number| directory(&[[0x14a, 4, 1, row(number)]], 0));
    let whole: Vec<[usize; 4]> = (0..20_000)
        .map(|number| [40_000 + number, 1, 30_000_000, 8 + 2 + 20_000 * 12 + 4])
        .collect();
    let strips = [
        [0x100, 3, 1, 5],
        [0x101, 3, 1, 5],
        [0x111, 4, 1_000_000, 62],
        [0x117, 4, 1_000_000, 62],
    ];
    vec![
        ("chunks.png", png(&chunk(b"abCd", b"").repeat(100_000))),
        ("texts.png", png(&chunk(b"tEXt", b"a\0b").repeat(50_000))),
        (
            "pieces.heic",
            heic(&list(b"iloc", &[vec![0; 6], large(65_535, 2)].concat(), &pieces)),
        ),
        ("items.heic", heic(&many_items.concat())),
        ("boxes.heic", heic(&boxed(b"free", b"").repeat(200_000))),
        ("in a row.tif", tiff(&in_a_row.collect::<Vec<u8>>())),
        ("nested.tif", tiff(&nested.collect::<Vec<u8>>())),
        ("a ring.tif", tiff(&directory(&[[0x10f, 2, 4, 0x41_4141]], 8))),
        (
            "strips.tif",
            tiff(&[directory(&strips, 0), vec![0; 4_000_100]].concat()),
        ),
        (
            "the whole file again.tif",
            tiff(&[directory(&whole, 0), vec![0; 30_000_000]].concat()),
        ),
    ]
}

#[test]
fn a_photo_that_is_made_to_take_long_ends_as_any_other() {
    let window = Window::open(plugin(), &may(), json!({}));
    let (mut slow, mut shown) = (Vec::new(), 0);
    for (name, bytes) in [jpegs(), with_much_xmp(), in_boxes_and_directories()]
        .into_iter()
        .flatten()
    {
        let path = format!("C:\\Photos\\{name}");
        window.around.files.borrow_mut().add(&path, File::of_bytes(bytes));
        let began = Instant::now();
        window.columns(&["taken", "camera", "pixels", "place"], &[&path]);
        for command in ["facts", "clock", "takeOut"] {
            let page = window.begin(command, &[&path]);
            shown += usize::from(window.glint.shown.borrow().contains_key(&page.number));
            if command == "takeOut" && page.asks("way") {
                page.fill("way", "all");
                let buttons = page.buttons();
                if let Some(save) = buttons.iter().find(|label| label.starts_with("Save")) {
                    page.starts(save);
                }
            }
            page.close();
        }
        let took = began.elapsed();
        if took > Duration::from_secs(30) {
            slow.push(format!("{name}: {took:?}"));
        }
    }
    assert!(slow.is_empty(), "{}", slow.join("\n"));
    // What they are is still seen.
    assert!(shown > 40, "{shown} pages");
}

#[test]
fn facts_without_an_end_are_cut_and_counted() {
    let window = Window::open(plugin(), &may(), json!({}));
    let comments = jpeg(&segment(0xfe, b"x").repeat(7_000), b"", b"");
    let path = "C:\\Photos\\comments.jpg";
    window.around.files.borrow_mut().add(path, File::of_bytes(comments));
    let page = window.run("facts", &[path]);
    assert_eq!(page.fact("…"), json!({ "number": 2_001 }));
}

#[test]
fn every_language_has_every_sentence() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    assert_eq!(glint_plugin::test::words::wrong(&source, words::LANGUAGES), [""; 0]);
}
