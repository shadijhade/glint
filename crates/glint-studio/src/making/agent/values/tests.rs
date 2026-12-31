//! What an agent's words for an option are taken as is what the script took them as, and what it said of them.

use super::super::stickers::sticker_in;
use super::super::told::{all_options, keys_of, values_by};
use super::{BAR_PARTS, COLORS, Reading, motif, nearest, of_sides, read, read_fill};
use crate::making::options::{before, options};
use crate::making::poster::tests::{compare, print_of};
use crate::making::theme::{Part, most_stickers};
use serde_json::{Value as Json, json};

const GOLD: &str = include_str!("../../gold/agent_values.txt");

/// A value that was read as the script has it: with what it is, or with why it isn't.
fn read_as(reading: Reading) -> Json {
    match reading {
        Ok(read) => match read.note {
            Some(note) => json!({ "value": read.value, "note": note }),
            None => json!({ "value": read.value }),
        },
        Err(why) => json!({ "why": why }),
    }
}

/// One of a few lists, by its place among them.
fn one_of<'list>(lists: &'list [Vec<&'list str>], nth: &Json) -> &'list [&'list str] {
    let nth = nth.as_u64().and_then(|nth| usize::try_from(nth).ok());
    &lists[nth.expect("a place")]
}

#[test]
fn what_is_said_of_an_option_is_taken_as_the_script_took_it() {
    let _before = before::go_back();
    let lists = [
        COLORS.clone(),
        options().iter().map(|(key, _)| *key).collect(),
        vec!["still", "floats", "drifts", "glows", "passes"],
        vec!["folder", "folder-music", "folder-pictures", "file", "file-image"],
        vec!["", "a", "ab"],
        vec![],
    ];
    let drawn = [
        vec![],
        vec!["moon"],
        vec!["moon", "lamp", "scene", "scene-dark", "tall-ship"],
    ];
    let named = |names: &[&str]| -> Vec<String> { names.iter().map(|name| (*name).to_owned()).collect() };
    let text = |said: &Json| said.as_str().expect("a text").to_owned();
    compare(GOLD, |tag, asked| match tag {
        "lists" => json!([*COLORS, of_sides(), BAR_PARTS, most_stickers()]),
        "nearest" => json!(nearest(&text(&asked[1]), one_of(&lists, &asked[0]))),
        "fill" => read_as(read_fill(&text(&asked[0]), &asked[1])),
        "motif" => read_as(motif(&asked[1], &named(one_of(&drawn, &asked[0])))),
        "read" => read_as(read(&text(&asked[0]), &asked[1], &named(&["moon", "scene-dark"]))),
        "told" => values_by(&text(asked)).into(),
        "keys" => {
            let parts = [
                Part::Colors,
                Part::Background,
                Part::Shapes,
                Part::Files,
                Part::Bars,
                Part::Text,
                Part::Stickers,
            ];
            json!(parts.map(|part| keys_of(&[part])))
        }
        "all" => print_of(&all_options()),
        "sticker" => {
            let given = asked.as_object().expect("a sticker");
            let (sticker, refused) = sticker_in(given, &named(&["moon", "lamp"]));
            match sticker {
                Some(sticker) => json!({ "sticker": sticker, "refused": refused }),
                None => json!({ "refused": refused }),
            }
        }
        _ => panic!("no such tag: {tag}"),
    });
}
