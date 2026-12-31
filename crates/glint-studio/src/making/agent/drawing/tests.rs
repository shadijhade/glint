//! What is said of a drawing is what the script said of it, also where the drawing is damaged.

use super::{INKS, checked, is_fixed, shapes_in, size_of};
use crate::making::chance::hash_of;
use crate::making::js::{length, num};
use crate::making::poster::tests::compare;
use serde_json::{Value as Json, json};

const GOLD: &str = include_str!("../../gold/agent_drawing.txt");

/// All that there is to say of a drawing. It is told by itself only where something of it was taken off.
fn seen(text: &str) -> Json {
    let one = checked(text);
    let svg = if one.svg == text {
        json!(0)
    } else if length(&one.svg) > 400 {
        json!(hash_of(&one.svg))
    } else {
        json!(one.svg)
    };
    json!([
        [svg, one.wrong, one.notes],
        size_of(text).map(num),
        shapes_in(text),
        is_fixed(text)
    ])
}

#[test]
fn a_drawing_is_looked_at_as_the_script_did() {
    let many = GOLD.lines().filter(|line| line.starts_with("whole\t")).count();
    compare(GOLD, |tag, asked| match tag {
        "inks" => json!(INKS),
        "many" => json!(many),
        "odd" | "whole" | "damaged" => seen(asked.as_str().expect("a drawing")),
        _ => panic!("no such tag: {tag}"),
    });
}
