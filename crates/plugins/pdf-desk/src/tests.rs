//! Goes through the pages as the script was gone through: both have to say the same, and to write the same PDFs byte for byte.
//!
//! In `gold/walks.z` are PDFs and pictures of every kind, some of them damaged, with what somebody did with them and what came
//! of that.

use crate::{plugin, words};
use glint_plugin::js;
use glint_plugin::test::walks::{self, Walk, bytes_of};
use glint_plugin::test::{File, Window};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

/// The walks, packed with zlib. The script went them by the clock of Greenwich and packed as the program does, and what nobody
/// can foresee was always the same.
const WALKS: &[u8] = include_bytes!("gold/walks.z");

/// A small picture of which Glint's in a test are made.
const JPEG: &[u8] = include_bytes!("gold/small.jpg");

/// What the plugin may do, as its `plugin.json` says it.
fn may() -> Json {
    json!([{ "read": "chosen" }, { "write": "beside" }, { "write": "chosen" }])
}

/// What Glint would write of a picture, as the script was given it: a JPEG or a PNG of the right size. How long it is goes by its
/// pixels and its quality.
fn encoded(picture: &Json, _: &[u8]) -> Vec<u8> {
    let side = |key: &str| u32::try_from(picture[key].as_u64().unwrap_or(0)).expect("a side");
    let (width, height) = (side("width"), side("height"));
    let steps = Some(&picture["steps"]).filter(|steps| !steps.is_null());
    let made_of = json!([steps.cloned().unwrap_or_else(|| json!([])), picture["file"]]);
    let seed = js::length(&js::stringify(&made_of));
    if picture["as"] == "jpeg" {
        let at = JPEG.windows(2).position(|part| part == b"\xff\xc0").expect("a frame");
        let quality = picture["quality"].as_f64().unwrap_or(85.0) / 100.0;
        let more = js::round(f64::from(width) * f64::from(height) * quality * quality / 12.0);
        let more = glint_num::saturating_usize(more) + seed % 7;
        let sides = [(height & 0xffff).to_be_bytes(), (width & 0xffff).to_be_bytes()].map(|side| [side[2], side[3]]);
        let colors = if (width + height).is_multiple_of(11) { 1 } else { 3 };
        let (head, rest) = (&JPEG[..at + 5], &JPEG[at + 10..JPEG.len() - 2]);
        let more = vec![b'g'; more.min(400_000)];
        return [head, &sides.concat(), &[colors], rest, &more, b"\xff\xd9"].concat();
    }
    let mut plain = Vec::new();
    for y in 0..height as usize {
        plain.push(0);
        plain.extend((0..width as usize * 3).map(|x| ((x * y + seed) & 15).to_le_bytes()[0]));
    }
    let chunk = |name: &[u8], data: &[u8]| {
        let length = u32::try_from(data.len()).expect("a length").to_be_bytes();
        [&length, name, data, &[0; 4]].concat()
    };
    let header = [&width.to_be_bytes()[..], &height.to_be_bytes(), &[8, 2, 0, 0, 0]].concat();
    [
        b"\x89PNG\r\n\x1a\n".to_vec(),
        chunk(b"IHDR", &header),
        chunk(b"IDAT", &stored(&plain)),
        chunk(b"IEND", b""),
    ]
    .concat()
}

/// Bytes in zlib's form without being packed.
fn stored(bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let mut parts = bytes.chunks(65_535).peekable();
    while let Some(part) = parts.next() {
        let length = u16::try_from(part.len()).expect("a part");
        out.push(u8::from(parts.peek().is_none()));
        out.extend(length.to_le_bytes());
        out.extend((!length).to_le_bytes());
        out.extend(part);
    }
    let (one, other) = bytes.iter().fold((1, 0), |(one, other), byte| {
        let one = (one + u32::from(*byte)) % 65_521;
        (one, (other + one) % 65_521)
    });
    out.extend((other * 65_536 + one).to_be_bytes());
    out
}

#[test]
fn each_walk_goes_as_it_went_with_the_script() {
    let wrong = walks::wrong(WALKS, |walk| {
        let walk = Walk::begin(plugin(), &may(), walk, bytes_of);
        walk.window.around.files.borrow_mut().encodes = Some(encoded);
        walk
    });
    assert!(wrong.is_empty(), "{} are wrong:\n{}", wrong.len(), wrong.join("\n\n"));
}

/// The objects of a PDF by their numbers.
type Objects = BTreeMap<usize, Vec<u8>>;

/// A PDF with these objects and a right table.
fn pdf(objects: &Objects, trailer: &str) -> Vec<u8> {
    let (mut out, mut table) = (b"%PDF-1.4\n".to_vec(), "0000000000 65535 f \n".to_owned());
    let count = objects.keys().last().map_or(1, |last| last + 1);
    for number in 1..count {
        let Some(own) = objects.get(&number) else {
            table.push_str("0000000000 00000 f \n");
            continue;
        };
        writeln!(table, "{:010} 00000 n ", out.len()).expect("a text takes all");
        out.extend([format!("{number} 0 obj\n").as_bytes(), own, b"\nendobj\n"].concat());
    }
    let at = out.len();
    let end =
        format!("xref\n0 {count}\n{table}trailer\n<</Size {count}/Root 1 0 R{trailer}>>\nstartxref\n{at}\n%%EOF\n");
    out.extend(end.as_bytes());
    out
}

/// A stream with this in it, and this in what is said of it.
fn stream(data: &[u8], about: &str) -> Vec<u8> {
    let head = format!("<<{about}/Length {}>>\nstream\n", data.len());
    [head.as_bytes(), data, b"\nendstream"].concat()
}

/// The same, packed.
fn flat(data: &[u8], about: &str) -> Vec<u8> {
    let packed = miniz_oxide::deflate::compress_to_vec_zlib(data, 1);
    stream(&packed, &format!("{about}/Filter/FlateDecode"))
}

/// A page with this in it, and this in what is said of it.
fn page(more: &str, content: &[u8]) -> Objects {
    let page = format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 9 9]/Contents 4 0 R{more}>>");
    BTreeMap::from([
        (1, b"<</Type/Catalog/Pages 2 0 R>>".to_vec()),
        (2, b"<</Type/Pages/Count 1/Kids[3 0 R]>>".to_vec()),
        (3, page.into_bytes()),
        (4, stream(content, "")),
    ])
}

/// A page, and objects from 10 on of which each can name the next.
fn chain(more: &str, catalog: &str, content: &[u8], count: usize, own: impl Fn(usize) -> String) -> Vec<u8> {
    let mut objects = page(more, content);
    objects.insert(1, format!("<</Type/Catalog/Pages 2 0 R{catalog}>>").into_bytes());
    objects.extend((10..10 + count).map(|number| (number, own(number).into_bytes())));
    pdf(&objects, "")
}

/// A page whose document says this of itself.
fn with_xmp(xmp: &str) -> Vec<u8> {
    let mut objects = page("", b"");
    objects.insert(1, b"<</Type/Catalog/Pages 2 0 R/Metadata 5 0 R>>".to_vec());
    objects.insert(5, stream(xmp.as_bytes(), "/Subtype/XML"));
    pdf(&objects, "")
}

/// PDFs that somebody has made to take long or to be too deep, by what is in them.
type Hostile = Vec<(&'static str, Vec<u8>)>;

/// Those in which hardly anything is what it should be.
fn with_much_of_nothing() -> Hostile {
    let many = |text: &str, times: usize| text.repeat(times);
    let said = |more: String| pdf(&page(&more, b"BT (x) Tj ET"), "");
    let plain = |text: String| format!("%PDF-1.4\n{text}").into_bytes();
    let packs = "1 0 obj<</Type/ObjStm/N 9/First 9>>stream\nendstream\n";
    vec![
        ("lists", said(format!("/A {}", many("[", 1_000_000)))),
        ("dictionaries", said(format!("/A {}", many("<</A", 300_000)))),
        ("texts", said(format!("/A ({}", many("(", 1_000_000)))),
        ("names", said(format!("/A {}", many("/#41", 500_000)))),
        ("comments", said(many("%\n", 1_000_000))),
        ("objects without a table", plain(many("1 0 obj\n", 500_000))),
        ("numbers", plain(format!("{}obj", many("1 ", 1_000_000)))),
        ("packs without a table", plain(many(packs, 60_000))),
        ("trailers", plain(many("trailer<</Root 1 0 R>>", 50_000))),
    ]
}

/// Those with long ways from one thing to the next.
fn with_long_ways() -> Hostile {
    let ways = |catalog: &str, count: usize, own: &dyn Fn(usize) -> String| chain("", catalog, b"", count, own);
    let numbers: Vec<String> = (0..100_000).map(|number| format!("{number}<</S/D>>")).collect();
    let files = "(a)<<>>".repeat(3_000);
    let fields = "/AcroForm<</Fields[10 0 R]>>";
    vec![
        (
            "bookmarks in bookmarks",
            ways("/Outlines 10 0 R", 3_000, &|number| {
                format!("<</Title(x)/Dest[3 0 R/Fit]/First {} 0 R/Count 1>>", number + 1)
            }),
        ),
        (
            "bookmarks",
            ways("/Outlines<</First 10 0 R>>", 20_000, &|number| {
                format!("<</Title(x)/Dest[3 0 R/Fit]/Next {} 0 R>>", number + 1)
            }),
        ),
        (
            "fields in fields",
            chain("/Annots[3000 0 R]", fields, b"", 3_000, |number| {
                format!("<</T(x)/Kids[{} 0 R]>>", number + 1)
            }),
        ),
        (
            "names in names",
            ways("/Names<</Dests 10 0 R>>", 25_000, &|number| {
                format!("<</Names[(a)[3 0 R]]/Kids[{} 0 R]>>", number + 1)
            }),
        ),
        (
            "labels",
            ways(&format!("/PageLabels<</Nums[{}]>>", numbers.join(" ")), 0, &|_| {
                String::new()
            }),
        ),
        (
            "files with one name",
            ways(&format!("/Names<</EmbeddedFiles<</Names[{files}]>>>>"), 0, &|_| {
                String::new()
            }),
        ),
    ]
}

/// Those with much in little room.
fn with_much_in_streams() -> Hostile {
    let packs = |bytes: &[u8]| miniz_oxide::deflate::compress_to_vec_zlib(bytes, 1);
    let many = |text: &str, times: usize| text.repeat(times).into_bytes();
    let content = |stream: Vec<u8>| {
        let mut objects = page("", b"");
        objects.insert(4, stream);
        pdf(&objects, "")
    };
    let form = |content: &[u8], next: usize| {
        let about = format!("/Type/XObject/Subtype/Form/Resources<</XObject<</F {next} 0 R>>>>");
        String::from_utf8_lossy(&stream(content, &about)).into_owned()
    };
    let drawn = "/Resources<</XObject<</F 10 0 R>>>>";
    let rows = |columns: u32| format!("/DecodeParms<</Predictor 15/Columns {columns}>>");
    let bomb = packs(&packs(&vec![0; 200_000_000]));
    vec![
        ("a bomb", content(flat(&vec![0; 400_000_000], ""))),
        (
            "a bomb in a bomb",
            content(stream(&bomb, "/Filter[/FlateDecode/FlateDecode]")),
        ),
        (
            "filters",
            content(stream(b"x", &format!("/Filter[{}]", "/Crypt".repeat(50_000)))),
        ),
        ("zeros", content(stream(&many("z", 2_000_000), "/Filter/ASCII85Decode"))),
        (
            "wide rows",
            content(flat(&many("\x04abc", 300_000), &rows(999_999_999))),
        ),
        ("narrow rows", content(flat(&many("\x04a", 2_000_000), &rows(1)))),
        (
            "forms in forms",
            chain(drawn, "", &many("/F Do ", 3), 40, |number| {
                form(&many("q 1.01 0 0 1 0 0 cm /F Do Q ", 3), number + 1)
            }),
        ),
        (
            "a form in itself",
            chain(drawn, "", b"/F Do", 1, |number| {
                form(&many("2 0 0 2 0 0 cm /F Do ", 300), number)
            }),
        ),
        ("pictures", content(stream(&many("BI /W 1 ID xEIx", 200_000), ""))),
        (
            "steps",
            chain(drawn, "", &many("1 2 3 4 5 6 cm q ", 300_000), 0, |_| String::new()),
        ),
    ]
}

/// Those that say too much of themselves.
fn with_much_about_it() -> Hostile {
    let purl = "http://purl.org/dc/elements/1.1/";
    let prefixes: Vec<String> = (0..1_000)
        .map(|number| format!(" xmlns:p{number}=\"{purl}\""))
        .collect();
    let (titles, makers) = ("<dc:title>".repeat(60_000), "<pdf:Producer a=\"".repeat(60_000));
    let signs = "&".repeat(500_000);
    vec![
        (
            "XMP without an end",
            with_xmp(&format!("<x xmlns:dc=\"{purl}\">{titles}{makers}")),
        ),
        ("XMP with many prefixes", with_xmp(&prefixes.concat())),
        (
            "XMP with signs",
            with_xmp(&format!("<x xmlns:dc=\"{purl}\"><dc:title>{signs}</dc:title>")),
        ),
    ]
}

#[test]
fn a_pdf_that_is_made_to_take_long_ends_as_any_other() {
    let window = Window::open(plugin(), &may(), json!({}));
    let mut slow = Vec::new();
    let all = [
        with_much_of_nothing(),
        with_long_ways(),
        with_much_in_streams(),
        with_much_about_it(),
    ];
    for (name, bytes) in all.into_iter().flatten() {
        let path = format!("C:\\Docs\\{name}.pdf");
        window.around.files.borrow_mut().add(&path, File::of_bytes(bytes));
        let began = Instant::now();
        for command in ["about", "split", "arrange", "smaller"] {
            window.begin(command, &[&path]).close();
        }
        let took = began.elapsed();
        if took > Duration::from_secs(30) {
            slow.push(format!("{name}: {took:?}"));
        }
    }
    assert!(slow.is_empty(), "{}", slow.join("\n"));
}

#[test]
fn every_language_has_every_sentence() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    assert_eq!(glint_plugin::test::words::wrong(&source, words::LANGUAGES), [""; 0]);
}
