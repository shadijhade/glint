//! Each topic of the guide can be read at once, and what stands in it is what Glint takes.

use super::GUIDE;
use crate::making::agent::changes::taken;
use crate::making::agent::drawing::checked;
use crate::making::agent::names::{BUTTONS, FRAMES};
use crate::making::agent::values::{COLORS, all_beside, of_sides};
use crate::making::letters::is_word;
use crate::making::options::{options, wholes};
use crate::making::record::Record;
use crate::making::theme::plain;
use crate::making::wholes::{Object, Takes, sticker, what};
use glint_model::style::OpCode;
use serde_json::{Map, Value as Json, json};

fn text_of(name: &str) -> String {
    let topic = GUIDE.iter().find(|topic| topic.name == name);
    topic.expect("a topic").text()
}

/// Where `word` stands by itself in `text`: what is before it, and what comes after it.
fn found<'text>(text: &'text str, word: &'text str) -> impl Iterator<Item = (&'text str, &'text str)> {
    text.match_indices(word).filter_map(move |(at, _)| {
        let (before, from) = text.split_at(at);
        let after = from.strip_prefix(word)?;
        let is_whole = !before.ends_with(is_word) && !after.starts_with(is_word);
        is_whole.then_some((before, after))
    })
}

/// Whether `word` stands by itself in `text`.
fn has(text: &str, word: &str) -> bool {
    found(text, word).next().is_some()
}

/// All that a text gives as an example of `changes`: each object that begins with a name.
fn examples(text: &str) -> Vec<Map<String, Json>> {
    let mut all = Vec::new();
    let mut rest = text;
    while let Some((before, _)) = rest.split_once("{ \"") {
        let (_, from) = rest.split_at(before.len());
        let mut read = serde_json::Deserializer::from_str(from).into_iter::<Json>();
        if let Some(Ok(Json::Object(example))) = read.next() {
            all.push(example);
            (_, rest) = from.split_at(read.byte_offset());
        } else {
            // One that leaves something out says so.
            let line = from.lines().next().unwrap_or_default();
            assert!(line.contains('…'), "this is no JSON: {line}");
            (_, rest) = from.split_at("{ \"".len());
        }
    }
    all
}

/// The names in everything that can stand in one place, down to the last.
fn names_in(takes: &Takes, all: &mut Vec<&'static str>) {
    let within = |object: &Object, all: &mut Vec<&'static str>| {
        for (name, takes) in &object.fields {
            all.push(name);
            names_in(takes, all);
        }
    };
    match takes {
        Takes::Object(object) | Takes::Effect(object) => within(object, all),
        Takes::List(of, ..) => names_in(of, all),
        Takes::Either(ways) => {
            for way in ways {
                names_in(way, all);
            }
        }
        _ => {}
    }
}

/// The next whole drawing in `text`, without its two ends, and what comes after it.
fn next_drawing(text: &str) -> Option<(&str, &str)> {
    let (_, from) = text.split_once("<svg viewBox")?;
    from.split_once("</svg>")
}

#[test]
fn a_topic_of_the_guide_can_be_read_at_once_and_each_drawing_in_it_is_one_that_glint_takes() {
    for topic in &GUIDE {
        let text = topic.text();
        assert!(text.len() < 12_000, "{} has {} letters", topic.name, text.len());
        let mut rest = text.as_str();
        while let Some((inside, after)) = next_drawing(rest) {
            let svg = format!("<svg viewBox{inside}</svg>");
            assert_eq!(checked(&svg).wrong, Vec::<String>::new(), "{}: {svg}", topic.name);
            rest = after;
        }
    }
    let [told, colors] = ["options", "colors"].map(text_of);
    for key in options()
        .iter()
        .map(|(key, _)| key)
        .chain(all_beside().iter().map(|(key, _)| key))
    {
        let is_told = |after: &str| after.lines().next().is_some_and(|line| line.contains(": "));
        assert!(found(&told, key).any(|(_, after)| is_told(after)), "{key}");
    }
    for color in COLORS.iter() {
        assert!(found(&colors, color).next().is_some(), "{color}");
    }
}

#[test]
fn each_example_of_what_is_more_than_one_choice_is_taken_just_as_it_stands() {
    let mut keys = Vec::new();
    for name in ["living", "frames", "colors", "stickers", "options"] {
        for example in examples(&text_of(name)) {
            // What a sticker says is no change by itself.
            let is_of_sticker = |key: &String| ["at", "pointerX"].contains(&key.as_str()) || sticker(key).is_some();
            if name == "stickers" && example.keys().any(is_of_sticker) {
                continue;
            }
            // A drawing is read by Glint before it is in a theme, which nothing here does.
            let drawings = example.get("drawings").and_then(Json::as_object);
            let read = drawings.into_iter().flatten().map(|(name, svg)| {
                let checked = checked(svg.as_str().unwrap_or_default());
                assert_eq!(checked.wrong, Vec::<String>::new(), "{name}");
                (name.clone(), checked.svg)
            });
            let taken = taken(&example, &plain("Tried"), &read.collect::<Record<String>>());
            let said = Json::Object(example.clone());
            assert_eq!(taken.refused, Vec::<String>::new(), "{name}: {said}");
            assert_eq!(taken.notes, Vec::<String>::new(), "{name}: {said}");
            assert!(taken.done.len() >= example.len(), "{name}: {said}");
            keys.extend(example.keys().cloned());
            let sides = ["light", "dark"]
                .into_iter()
                .filter_map(|side| example.get(side)?.as_object());
            keys.extend(sides.flat_map(|side| side.keys().cloned()));
        }
    }
    for (key, ..) in wholes() {
        assert!(
            keys.iter().any(|said| said == key) || *key == "treemap",
            "{key} has no example"
        );
    }
}

#[test]
fn all_that_glint_reads_is_told_of_somewhere() {
    let [living, frames, colors, stickers] = ["living", "frames", "colors", "stickers"].map(text_of);
    for (key, ..) in wholes() {
        let told = if ["syntax", "treemap"].contains(key) {
            &colors
        } else {
            &living
        };
        let mut all = vec![*key];
        names_in(what(key).expect("a table"), &mut all);
        for name in all {
            // What a side can say is in the topic about colors, and how a blend is written twice is Glint's own affair.
            let plainly = name.strip_suffix("Fill").unwrap_or(name);
            let is_said = [told, &colors].into_iter().any(|text| has(text, plainly));
            assert!(is_said, "{key}: {name}");
        }
    }
    for code in OpCode::ALL {
        assert!(has(&living, code.slot()), "{}", code.slot());
    }
    for (name, _) in FRAMES {
        assert!(has(&frames, name), "{name}");
    }
    for (name, _) in BUTTONS {
        assert!(frames.contains(&format!("\"btn-{name}\"")), "{name}");
    }
    for name in [
        "frames", "fps", "pingPong", "pivot", "speed", "reach", "parallax", "mode",
    ] {
        assert!(has(&stickers, name), "{name}");
    }
    for option in of_sides() {
        assert!(has(&colors, option), "{option}");
    }
    assert_eq!(examples("{ \"a\": 1 } and { \"b\": [2] }.").len(), 2);
    assert_eq!(json!(examples("{ \"a\": 1 }")), json!([{ "a": 1 }]));
}
