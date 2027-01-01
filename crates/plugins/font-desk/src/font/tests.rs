//! Compares what is made of made-up fonts with what the script of Font Desk 1.0.0 made of the same ones.

use super::container::Format;
use super::draw::Specimen;
use super::outline::Step;
use super::sort::{Known, Layout};
use super::*;
use crate::made::{Made, collection, woff};
use glint_plugin::plan;
use glint_plugin::unpack::crc32;
use serde_json::{Value as Json, json};

fn gold() -> Json {
    serde_json::from_str(include_str!("../gold/fonts.json")).expect("the lists are JSON")
}

/// A font file: what it is called in the lists, its name, what is in it, and which of its fonts is meant.
struct File(&'static str, &'static str, Vec<u8>, usize);

fn files() -> Vec<File> {
    let sans = Made::default().ttf();
    let mono = Made {
        family: "Aurora Mono",
        style: "Bold Italic",
        weight: 700,
        is_italic: true,
        is_mono: true,
        axes: &[("wght", "Weight", [100, 400, 900]), ("wdth", "Width", [75, 100, 125])],
        features: &["liga", "calt", "tnum"],
        letters: &[0x627..=0x63a, 0x410..=0x42f],
        ..Made::default()
    };
    let serif = Made {
        family: "Editorial Serif",
        serif: 2,
        foundry: "Brand & Söhne",
        license: ("Licensed under the Apache License, Version 2.0", ""),
        ..Made::default()
    };
    let bold = Made {
        style: "Bold",
        weight: 700,
        ..Made::default()
    };
    let bought = Made {
        family: "Brand Pro",
        foundry: "Brand Foundry",
        license: ("Commercial license — all rights reserved", ""),
        ..bold
    };
    vec![
        File("sans", "aurora.ttf", sans.clone(), 0),
        File("mono", "aurora-mono.ttf", mono.ttf(), 0),
        File("serif", "Editorial.otf", serif.otf(), 0),
        File("faces", "Aurora.ttc", collection(&[sans, bold.ttf()]), 1),
        File("woff", "BrandPro-Bold.woff", woff(&bought.ttf()), 0),
        // The same as "mono", with its drawings and widths written anew as WOFF2 has them.
        File(
            "woff2",
            "aurora mono.woff2",
            include_bytes!("../gold/aurora.woff2").to_vec(),
            0,
        ),
    ]
}

fn read(File(_, name, bytes, face): &File) -> Font {
    let (stem, _) = name.rsplit_once('.').expect("a name with a type");
    Font::read(bytes.clone(), stem, *face).expect("a font")
}

fn mark(bytes: &[u8]) -> String {
    format!("{:08x} {}", crc32(bytes), bytes.len())
}

/// Checks that `own` is `gold`, and says where it isn't. Whether a number is written with a point makes no difference.
fn same(at: &str, own: &Json, gold: &Json) {
    match (own, gold) {
        (Json::Object(own), Json::Object(gold)) => {
            assert_eq!(own.keys().len(), gold.keys().len(), "{at}: {own:?} and {gold:?}");
            for (key, gold) in gold {
                same(&format!("{at}.{key}"), own.get(key).unwrap_or(&Json::Null), gold);
            }
        }
        (Json::Array(own), Json::Array(gold)) => {
            assert_eq!(own.len(), gold.len(), "{at}: {own:?} and {gold:?}");
            for (nth, (own, gold)) in own.iter().zip(gold).enumerate() {
                same(&format!("{at}[{nth}]"), own, gold);
            }
        }
        (Json::Number(own), Json::Number(gold)) => assert_eq!(own.as_f64(), gold.as_f64(), "{at}"),
        _ => assert_eq!(own, gold, "{at}"),
    }
}

/// What a font says of itself, as the lists have it.
fn written(facts: &Facts) -> Json {
    let metrics = facts.metrics;
    let axes = facts
        .axes
        .iter()
        .map(|axis| json!([axis.tag, axis.name, axis.least, axis.usual, axis.most]));
    let scripts = facts
        .scripts
        .iter()
        .map(|(script, share)| json!([script.name(), share]));
    json!({
        "format": facts.format.id(),
        "outlines": if facts.outlines == Outlines::Cff { "cff" } else { "truetype" },
        "faces": facts.faces,
        // How small a table gets isn't the same with every program that packs it.
        "size": (facts.format != Format::Woff).then_some(facts.size),
        "unpacked": facts.unpacked,
        "family": facts.family,
        "style": facts.style,
        "name": facts.full_name,
        "id": facts.id,
        "version": facts.version,
        "designer": facts.designer,
        "foundry": facts.foundry,
        "copyright": facts.copyright,
        "license": facts.license.name(),
        "weight": facts.weight,
        "italic": facts.is_italic,
        "mono": facts.is_mono,
        "variable": facts.is_variable(),
        "class": facts.class.name(),
        "glyphs": facts.glyphs,
        "metrics": [metrics.units, metrics.ascender, metrics.descender, metrics.x_height, metrics.cap_height],
        "axes": axes.collect::<Vec<_>>(),
        "features": facts.features,
        "scripts": scripts.collect::<Vec<_>>(),
    })
}

/// A glyph as the lists have it: its number, how wide it is, and how it is drawn.
fn glyph(font: &Font, character: char) -> Json {
    let glyph = font.glyph(character.into());
    let mut written = vec![json!(glyph), json!(font.width(glyph))];
    if let Some(outline) = font.outline(glyph) {
        let bounds = outline.bounds;
        let step = |step: &Step| {
            let (sign, places) = match *step {
                Step::Move(to) => ("M", vec![to]),
                Step::Line(to) => ("L", vec![to]),
                Step::Quad(by, to) => ("Q", vec![by, to]),
                Step::Cubic(by, other, to) => ("C", vec![by, other, to]),
                Step::Close => ("Z", Vec::new()),
            };
            let places = places
                .iter()
                .map(|place| format!(" {} {}", js::text(place.x), js::text(place.y)));
            format!("{sign}{}", places.collect::<String>())
        };
        written.push(json!([bounds.left, bounds.low, bounds.right, bounds.high]));
        written.push(json!(outline.steps.iter().map(step).collect::<Vec<_>>().join(" ")));
    }
    Json::Array(written)
}

#[test]
fn a_font_is_read_and_drawn_as_the_script_did() {
    let gold = gold();
    let files = files();
    assert_eq!(gold["fonts"].as_object().map(serde_json::Map::len), Some(files.len()));
    for file in &files {
        let (name, gold) = (file.0, &gold["fonts"][file.0]);
        if !gold["file"].is_null() {
            assert_eq!(
                mark(&file.2),
                gold["file"],
                "{name} is another file than the script had"
            );
        }
        let font = read(file);
        same(name, &written(&font.facts), &gold["facts"]);
        assert_eq!(font.characters().len(), gold["characters"], "{name}");
        for (character, gold) in gold["glyphs"].as_object().expect("glyphs") {
            let character = character.chars().next().expect("a character");
            same(&format!("{name} '{character}'"), &glyph(&font, character), gold);
        }

        let shown = Specimen {
            text: "Aa Ág 01".into(),
            size: 44.0,
            tracking: 0.0,
            is_waterfall: false,
            has_guides: true,
            is_dark: true,
        };
        let lines = Specimen {
            text: "  Two <lines> & more\n\nнет Ж ا ب word\tword ".repeat(3),
            size: 72.0,
            tracking: 40.0,
            has_guides: false,
            is_dark: false,
            ..shown.clone()
        };
        let waterfall = Specimen {
            text: "Quick brown fox".into(),
            is_waterfall: true,
            is_dark: false,
            ..shown.clone()
        };
        let characters: Vec<u32> = font
            .characters()
            .into_iter()
            .filter(|sign| *sign > 0x20)
            .take(48)
            .collect();
        let drawn = json!({
            "thumbnail": draw::thumbnail(&font),
            "specimen": draw::specimen(&font, &shown),
            "lines": draw::specimen(&font, &lines),
            "waterfall": draw::specimen(&font, &waterfall),
            "glyphs": draw::glyphs(&font, &characters, true),
            "light_glyphs": draw::glyphs(&font, &[0x41, 0xc1, 0x1_f600], false),
            "tile": draw::tile(&font, " Hamburgefonts ", true),
            "light_tile": draw::tile(&font, "", false),
            "poster": draw::poster(&font, "", true),
            "light_poster": draw::poster(&font, "Wide & <open> headlines", false),
        });
        let drawn = drawn.as_object().expect("drawings");
        assert_eq!(drawn.len(), gold["drawn"].as_object().map_or(0, serde_json::Map::len));
        for (what, svg) in drawn {
            let svg = svg.as_str().unwrap_or_default();
            assert_eq!(mark(svg.as_bytes()), gold["drawn"][what], "{name}, {what}: {svg}");
        }
    }
    assert_eq!(draw::thumbnail(&read(&files[0])), gold["thumbnail"]);
}

#[test]
fn many_fonts_are_sorted_and_looked_through_as_the_script_did() {
    let gold = gold();
    let mut fonts: Vec<Known> = files()
        .iter()
        .map(|file| Known {
            item: Item {
                path: format!("C:\\Fonts\\{}", file.1),
                name: file.1.into(),
                size: if file.0 == "woff" {
                    280_000.0
                } else {
                    glint_num::nearest_f64(file.2.len())
                },
                ..Item::default()
            },
            facts: read(file).facts,
        })
        .collect();
    let mut copy = fonts[0].clone();
    copy.item.name = "copy of aurora.ttf".into();
    copy.item.path = "C:\\Fonts\\copy of aurora.ttf".into();
    fonts.push(copy);

    let css = sort::css_of(fonts.iter().map(|font| (&font.item, &font.facts)), "./fonts/");
    assert_eq!(css, gold["css"]);
    let findings = sort::findings(&fonts);
    let findings = findings
        .iter()
        .map(|one| json!([one.item.name, one.tone, one.issue, one.advice]));
    same("findings", &findings.collect(), &gold["findings"]);

    for layout in [Layout::Family, Layout::Foundry, Layout::License, Layout::Class] {
        for (is_renamed, more) in [(false, ""), (true, " renamed")] {
            let moves = sort::moves(&fonts, "C:\\Fonts", layout, is_renamed);
            let steps = sort::steps_of(&moves, "C:\\Fonts");
            let steps = steps.iter().map(|step| match step {
                plan::Step::Rename { from, to } => json!(["rename", from, to]),
                plan::Step::Move { from, to } => json!(["move", from, to]),
                other => panic!("nobody asked for {other:?}"),
            });
            let steps: Json = steps.collect();
            let moves = moves
                .iter()
                .map(|one| json!([one.item.name, one.folder, one.name, one.what]));
            let own = json!({ "moves": moves.collect::<Json>(), "steps": steps });
            same(
                &format!("{layout}{more}"),
                &own,
                &gold["sorted"][format!("{layout}{more}")],
            );
        }
    }
}

#[test]
fn a_font_that_is_in_its_folder_already_stays_there() {
    let facts = read(&files()[0]).facts;
    let item = Item {
        path: "C:\\Fonts\\Aurora Sans\\Aurora Sans Regular.ttf".into(),
        name: "Aurora Sans Regular.ttf".into(),
        ..Item::default()
    };
    let fonts = [Known { item, facts }];
    assert!(sort::moves(&fonts, "C:\\Fonts\\", Layout::Family, true).is_empty());
    let moves = sort::moves(&fonts, "C:\\Fonts", Layout::Class, true);
    assert_eq!(moves[0].folder, "Sans-serif\\Aurora Sans");
}

#[test]
fn what_is_no_font_says_why() {
    let bytes = |begin: &[u8], count: usize| {
        let mut bytes = begin.to_vec();
        bytes.resize(count, 0);
        bytes
    };
    for (bytes, why) in [
        (bytes(&[1, 2, 3], 3), "too small"),
        (bytes(&[], 64), "recognized font header"),
        (bytes(b"wOF2", 32), "WOFF2 header is incomplete"),
        (bytes(b"wOFF", 32), "WOFF header is incomplete"),
    ] {
        let fault = Font::read(bytes, "broken", 0).expect_err("no font");
        assert!(fault.to_string().contains(why), "{fault} and not {why}");
    }
}

/// Whoever opens a folder with a broken font sees it without its picture. Nothing else comes of it, wherever the font ends
/// and whichever of its bytes is another one.
#[test]
fn a_broken_font_breaks_nothing_else() {
    for File(name, _, bytes, face) in files() {
        let mut count = 0;
        let mut read = |bytes: Vec<u8>| {
            count += 1;
            let Ok(font) = Font::read(bytes, "broken", face) else {
                return;
            };
            for glyph in 0..font.facts.glyphs.min(16) {
                let _ = (font.width(glyph), font.outline(glyph));
            }
            let _ = (draw::thumbnail(&font), draw::tile(&font, "Ág", true));
        };
        for end in (0..bytes.len()).step_by(13) {
            read(bytes[..end].to_vec());
        }
        for at in (0..bytes.len()).step_by(5) {
            for byte in [0, 0x7f, 0xff] {
                let mut bytes = bytes.clone();
                bytes[at] = byte;
                read(bytes);
            }
        }
        assert!(count > 600, "{name}: {count}");
    }
}
