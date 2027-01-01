//! The pad for small signs: what a person draws on it, what becomes of the drawing, and the signs that are there. All
//! of it is also what the script made of the same: the files in `gold` have that.

use super::creature::{Dyes, creature};
use super::ornament::ornament;
use super::pad::{besides, ink_at, inks_of, outline_of, pad_of};
use super::{
    BEGINS, Begin, Ink, Look, MIRRORS, Mirror, Pad, SIZES, TOOLS, Tool, chance_sign, drawn_on, empty_pad, flipped,
    is_alike, moved, outlined, pad_from, pad_in, picture_of, resized, svg_of, turned,
};
use crate::making::chance::{Dice, dice, hash_of};
use crate::making::js;
use crate::making::options::before::in_its_words;
use crate::making::photo::Pixels;
use glint_model::num::{nearest_f64, saturating_i64, saturating_usize};
use serde_json::{Value as Json, json};
use std::collections::HashSet;
use std::fmt::Write as _;

/// The inks that pads are thrown in.
const INKS: [&str; 5] = ["@text", "@accent", "#ffffff", "@teal", "#1e1a2b"];

/// A pad as rows of letters: "#" for the ink "@text", "o" for any other, and a dot for nothing.
fn rows_of(pad: &Pad) -> Vec<String> {
    let letter = |ink: &Option<Ink>| match ink.as_deref() {
        Some("@text") => '#',
        Some(ink) if !ink.is_empty() => 'o',
        _ => '.',
    };
    let letters: Vec<char> = pad.cells.iter().map(letter).collect();
    let rows = (0..pad.size).map(|y| letters[y * pad.size..(y + 1) * pad.size].iter().collect());
    rows.collect()
}

/// These inks, each of them as one that is there.
fn some<'ink>(inks: &[&'ink str]) -> Vec<Option<&'ink str>> {
    inks.iter().copied().map(Some).collect()
}

/// A pad on which chance has painted each cell in one of the inks, or in none.
fn noise(size: usize, inks: &[&str], seed: f64) -> Pad {
    let mut chance = dice(seed);
    let all: Vec<Option<&str>> = std::iter::once(None).chain(some(inks)).collect();
    let cells = (0..size * size).map(|_| chance.one_of(&all).copied().flatten().map(str::to_owned));
    Pad {
        size,
        cells: cells.collect(),
    }
}

/// The paths of a drawing as the pad writes it: the ink of each, and its way.
fn paths_of(svg: &str) -> Vec<(&str, &str)> {
    let mut found = Vec::new();
    let mut rest = svg;
    while let Some((_, after)) = rest.split_once("<path fill='") {
        rest = after;
        let Some((ink, more)) = after.split_once('\'') else {
            break;
        };
        let way = more.strip_prefix(" d='").and_then(|more| more.split_once('\''));
        if let Some((way, more)) = way
            && !ink.is_empty()
            && !way.is_empty()
            && more.starts_with("/>")
        {
            found.push((ink, way));
        }
    }
    found
}

/// The steps of a way: the letter of each, and the two numbers after it, where they are there.
fn steps_of(way: &str) -> Vec<(char, i64, i64)> {
    let mut steps = Vec::new();
    let mut signs = way.chars().peekable();
    while let Some(step) = signs.next() {
        if !matches!(step, 'M' | 'h' | 'v' | 'z') {
            continue;
        }
        let mut written = String::new();
        while let Some(sign) = signs.next_if(|sign| matches!(*sign, '-' | ' ') || sign.is_ascii_digit()) {
            written.push(sign);
        }
        let mut numbers = written.split(' ').map(|number| number.parse().unwrap_or(0));
        steps.push((step, numbers.next().unwrap_or(0), numbers.next().unwrap_or(0)));
    }
    steps
}

/// What is seen in each cell of a drawing: the ink of the last path that goes round it.
fn seen_in(svg: &str, size: usize) -> Vec<Option<Ink>> {
    let mut cells: Vec<Option<Ink>> = vec![None; size * size];
    let edge = i64::try_from(size).unwrap();
    for (ink, way) in paths_of(svg) {
        let mut rounds = vec![0_i64; size * size];
        let (mut x, mut y, mut start_x, mut start_y) = (0, 0, 0, 0);
        for (step, first, second) in steps_of(way) {
            if step == 'M' {
                (x, y, start_x, start_y) = (first, second, first, second);
                continue;
            }
            let to_y = match step {
                'v' => y + first,
                'z' => start_y,
                _ => y,
            };
            for row in y.min(to_y)..y.max(to_y) {
                for column in x..edge {
                    rounds[usize::try_from(row * edge + column).unwrap()] += (to_y - y).signum();
                }
            }
            x = match step {
                'h' => x + first,
                'z' => start_x,
                _ => x,
            };
            y = to_y;
        }
        for (cell, many) in cells.iter_mut().zip(rounds) {
            if many != 0 {
                *cell = Some(ink.to_owned());
            }
        }
    }
    cells
}

/// Whether something is drawn in an ink.
fn is_ink(ink: Option<&Ink>) -> bool {
    ink.is_some_and(|ink| !ink.is_empty())
}

/// The cells that have a side in common with the one at `at`, and what is on them.
fn beside(pad: &Pad, at: usize) -> [(usize, Option<&Ink>); 4] {
    let edge = i64::try_from(pad.size).unwrap();
    let (x, y) = (
        i64::try_from(at % pad.size).unwrap(),
        i64::try_from(at / pad.size).unwrap(),
    );
    [[x, y - 1], [x + 1, y], [x, y + 1], [x - 1, y]].map(|[x, y]| {
        let is_inside = x >= 0 && y >= 0 && x < edge && y < edge;
        let at = usize::try_from(y * edge + x).unwrap_or(usize::MAX);
        (at, if is_inside { pad.cells[at].as_ref() } else { None })
    })
}

#[test]
fn a_pen_leaves_no_gaps_however_fast_it_goes() {
    let line = [[0.0, 0.1], [0.5, 0.1], [1.0, 1.0]];
    let pad = drawn_on(&empty_pad(8), Tool::Pen, &line, "@text", Mirror::None);
    assert_eq!(
        rows_of(&pad),
        [
            "#####...", "....#...", ".....#..", ".....#..", "......#.", "......#.", ".......#", ".......#",
        ]
    );
}

#[test]
fn a_circle_is_round_and_a_fill_stays_inside_it() {
    let line = [[0.0, 0.0], [1.0, 1.0]];
    let circle = drawn_on(&empty_pad(8), Tool::Circle, &line, "@text", Mirror::None);
    let filled = drawn_on(&circle, Tool::Fill, &[[0.5, 0.5]], "@accent", Mirror::None);
    assert_eq!(
        rows_of(&filled),
        [
            "..####..", ".#oooo#.", "#oooooo#", "#oooooo#", "#oooooo#", "#oooooo#", ".#oooo#.", "..####..",
        ]
    );
}

/// The ways to look at a pad in which it is the same when it was drawn with a mirror.
fn looks_of(mirror: Mirror) -> Vec<fn(&Pad) -> Pad> {
    let twice: fn(&Pad) -> Pad = |pad| turned(&turned(pad));
    let looks: &[fn(&Pad) -> Pad] = match mirror {
        Mirror::None => &[],
        Mirror::Sideways => &[flipped],
        Mirror::Both => &[flipped, twice],
        Mirror::Four => &[turned],
        Mirror::Eight => &[flipped, turned],
    };
    looks.to_vec()
}

#[test]
fn what_is_drawn_with_a_mirror_looks_the_same_in_it() {
    let ground = drawn_on(&empty_pad(12), Tool::Fill, &[[0.0, 0.0]], "@text", Mirror::None);
    let line = [[0.1, 0.2], [0.6, 0.4], [0.3, 0.35]];
    for mirror in MIRRORS.map(|mirror| mirror.id) {
        for tool in TOOLS.map(|tool| tool.id) {
            let pad = drawn_on(&ground, tool, &line, "@accent", mirror);
            assert_ne!(pad, ground, "{} does nothing", tool.name());
            for look in looks_of(mirror) {
                assert_eq!(look(&pad), pad, "{}, {}", tool.name(), mirror.name());
            }
        }
    }
}

#[test]
fn a_sign_that_was_turned_moved_or_made_larger_comes_back_as_it_was() {
    let before = BEGINS.clone();
    for begin in BEGINS.iter() {
        let (id, pad) = (begin.id, &begin.pad);
        assert_eq!(&turned(&turned(&turned(&turned(pad)))), pad, "{id}");
        assert_eq!(&flipped(&flipped(pad)), pad, "{id}");
        assert_eq!(&moved(&moved(pad, 5.0, -20.0), -5.0, 20.0), pad, "{id}");
        assert_eq!(&resized(&resized(pad, 32), 16), pad, "{id}");
        let _ = outlined(pad, "@text");
        let _ = drawn_on(pad, Tool::Eraser, &[[0.5, 0.5]], "@text", Mirror::Eight);
    }
    assert_eq!(*BEGINS, before);
}

/// A pad with another color in each of its cells.
fn longest() -> Pad {
    Pad {
        size: 32,
        cells: (0..1024).map(|at| Some(format!("#{at:06x}"))).collect(),
    }
}

#[test]
fn a_drawing_shows_each_cell_in_its_ink_and_is_small_enough_for_a_theme() {
    let sizes = [8, 12, 16, 24, 32];
    let mut pads: Vec<Pad> = Vec::new();
    for begin in BEGINS.iter() {
        pads.extend(sizes.map(|size| resized(&begin.pad, size)));
    }
    pads.extend(sizes.map(|size| noise(size, &["@text"], nearest_f64(size))));
    pads.extend(sizes.map(|size| noise(size, &["@accent", "@second", "#ffffff"], nearest_f64(size))));
    // Glint takes 64 KB for a drawing, and this is the longest that there can be.
    pads.push(longest());
    for pad in pads {
        let svg = svg_of(&pad);
        assert_eq!(seen_in(&svg, pad.size), pad.cells);
        assert!(js::length(&svg) < 64 * 1024, "{} is too long", js::length(&svg));
    }
}

#[test]
fn the_picture_to_draw_on_shows_each_cell_in_its_color_and_where_the_mirror_is() {
    let heart = &BEGINS[0].pad;
    let colors = |ink: &str| {
        let seen = if ink.starts_with('#') {
            ink
        } else {
            "#cc2244 to #cc2244 at 90"
        };
        seen.to_owned()
    };
    let [plain, halved] = [Mirror::None, Mirror::Sideways].map(|mirror| {
        let look = Look {
            is_dark: false,
            mirror,
            free: None,
        };
        picture_of(heart, 161, colors, look)
    });
    assert_eq!([plain.width, plain.height, plain.data.len()], [161, 161, 161 * 161 * 4]);
    assert!(
        plain
            .data
            .iter()
            .enumerate()
            .all(|(at, part)| at % 4 != 3 || *part == 255)
    );
    let at = heart
        .cells
        .iter()
        .position(|ink| ink.as_deref() == Some("@red"))
        .unwrap();
    let [x, y] = [at % 16, at / 16].map(|cell| saturating_usize(js::round(((nearest_f64(cell) + 0.5) * 161.0) / 16.0)));
    let pixel = (y * 161 + x) * 4;
    assert_eq!(plain.data[pixel..pixel + 3], [0xcc, 0x22, 0x44]);
    let changed = (0..halved.data.len()).filter(|at| halved.data[*at] != plain.data[*at]);
    assert_eq!(
        changed.map(|at| at / 4 % 161).collect::<HashSet<_>>(),
        HashSet::from([80])
    );
}

/// Whether an ink is one that the signs to begin from may have: a color, or one of the window's that every theme has.
fn is_known(ink: &str) -> bool {
    const NAMES: [&str; 10] = [
        "accent", "quiet", "red", "orange", "yellow", "green", "teal", "blue", "purple", "pink",
    ];
    if let Some(color) = ink.strip_prefix('#') {
        return color.len() == 6 && color.bytes().all(|digit| matches!(digit, b'0'..=b'9' | b'a'..=b'f'));
    }
    ink.strip_prefix('@').is_some_and(|name| NAMES.contains(&name))
}

#[test]
fn the_signs_to_begin_from_are_in_few_inks_that_go_with_every_theme() {
    assert!(BEGINS.len() >= 24 && BEGINS.len() <= 30);
    assert_eq!(
        BEGINS.iter().map(|begin| begin.id).collect::<HashSet<_>>().len(),
        BEGINS.len()
    );
    for begin in BEGINS.iter() {
        let (id, pad) = (begin.id, &begin.pad);
        let inks: HashSet<&str> = pad.cells.iter().flatten().map(String::as_str).collect();
        assert_eq!([pad.size, pad.cells.len()], [16, 256], "{id}");
        assert!(inks.len() >= 2 && inks.len() <= 5, "{id} has {} inks", inks.len());
        assert!(
            inks.iter().all(|ink| is_known(ink)) && inks.iter().any(|ink| ink.starts_with('@')),
            "{id}"
        );
    }
}

#[test]
fn a_sign_by_chance_is_one_thing_with_an_outline_the_same_on_both_sides() {
    let lists: [&[&str]; 3] = [
        &["#1e1a2b", "@accent", "@teal", "@yellow", "#ffffff"],
        &["@text", "@accent"],
        &["@text"],
    ];
    for inks in lists {
        let signs: Vec<Pad> = (0..300).map(|seed| chance_sign(f64::from(seed), inks)).collect();
        assert_eq!(signs[7], chance_sign(7.0, inks));
        let differing: HashSet<&Vec<Option<Ink>>> = signs.iter().map(|sign| &sign.cells).collect();
        assert!(differing.len() > 200, "too few that differ");
        for (seed, sign) in signs.iter().enumerate() {
            assert_eq!(&flipped(sign), sign, "{seed}");
            let drawn: Vec<usize> = (0..sign.cells.len())
                .filter(|at| is_ink(sign.cells[*at].as_ref()))
                .collect();
            let mut found = vec![drawn[0]];
            let mut next = 0;
            while let Some(at) = found.get(next).copied() {
                for (other, ink) in beside(sign, at) {
                    if is_ink(ink) && !found.contains(&other) {
                        found.push(other);
                    }
                }
                next += 1;
            }
            assert_eq!(found.len(), drawn.len(), "{seed} is in parts");
            let is_at_rim = |at: &&usize| beside(sign, **at).iter().any(|(_, ink)| !is_ink(*ink));
            let mut rim = drawn.iter().filter(is_at_rim);
            assert!(
                rim.all(|at| sign.cells[*at].as_deref() == inks.first().copied()),
                "{seed} has a gap in its outline"
            );
            let is_given = |at: &usize| inks.contains(&sign.cells[*at].as_deref().unwrap_or(""));
            assert!(drawn.iter().all(is_given), "{seed} has an ink of its own");
        }
    }
}

/// A picture that is red on the left half and blue on the right one, with nothing to see on its first and last 10
/// rows.
fn halves() -> Pixels {
    let (width, height) = (120, 60);
    let mut data = vec![0_u8; width * height * 4];
    for at in 600 * 2..(height - 10) * width {
        let color = if at % width < 60 {
            [214, 32, 24, 255]
        } else {
            [30, 90, 200, 255]
        };
        data[at * 4..at * 4 + 4].copy_from_slice(&color);
    }
    Pixels {
        data: data.into(),
        width,
        height,
    }
}

#[test]
fn a_picture_is_on_the_pad_with_all_that_is_seen_of_it_in_the_middle_and_in_its_own_colors() {
    let pad = pad_from(&halves(), 12).unwrap();
    let row = |y: usize| pad.cells[y * 12..y * 12 + 12].to_vec();
    assert_eq!([row(0), row(11)], [vec![None; 12], vec![None; 12]]);
    let (red, blue) = (Some("#d62018".to_owned()), Some("#1e5ac8".to_owned()));
    assert_eq!(row(5), [vec![red; 6], vec![blue; 6]].concat());
    let nothing = Pixels {
        data: vec![0; 64].into(),
        width: 4,
        height: 4,
    };
    assert_eq!(pad_from(&nothing, 12), None);
}

#[test]
fn a_pad_without_cells_has_a_picture_with_nothing_on_it() {
    let look = Look {
        is_dark: true,
        mirror: Mirror::Eight,
        free: Some(2),
    };
    let picture = picture_of(&empty_pad(0), 5, |_| String::new(), look);
    assert_eq!([picture.width, picture.height], [7, 5]);
    assert_eq!(picture.data.to_vec(), vec![0; 7 * 5 * 4]);
}

/// A drawing as Glint writes it again: with double quotes, and what a path says in another order.
fn rewritten(svg: &str) -> String {
    let svg = svg.replacen("<svg ", "<svg xmlns=\"http://www.w3.org/2000/svg\" ", 1);
    let mut text = String::new();
    let mut rest = svg.as_str();
    while let Some((before, after)) = rest.split_once("fill='") {
        let (ink, after) = after.split_once("' ").unwrap();
        let (more, after) = after.split_once("d='").unwrap();
        let (way, after) = after.split_once('\'').unwrap();
        write!(text, "{before}d=\"{way}\" {more} fill=\"{ink}\"").unwrap();
        rest = after;
    }
    text.push_str(rest);
    text
}

#[test]
fn a_drawing_can_be_read_again_from_what_a_look_has_of_it_and_from_what_glint_makes_of_that() {
    let small = &BEGINS[0].pad;
    for pad in [small.clone(), resized(small, 32), empty_pad(8)] {
        let svg = svg_of(&pad);
        for text in [svg.clone(), rewritten(&svg)] {
            assert!(pad_in(&text).is_some_and(|read| is_alike(&read, &pad)), "{text}");
        }
    }
    assert_eq!(pad_in("<svg viewBox='0 0 16 16'><circle r='4'/></svg>"), None);
}

/// The letter for the ink with this number among those of a pad.
fn letter_of(nth: usize) -> String {
    match u8::try_from(nth) {
        Ok(nth @ 0..26) => char::from(b'a' + nth).to_string(),
        Ok(nth @ 26..52) => char::from(b'A' + nth - 26).to_string(),
        _ => format!("{{{nth}}}"),
    }
}

/// A pad as a short text: its size, its inks in the order in which they come, and a letter for each cell.
fn text_of(pad: &Pad) -> String {
    let mut inks: Vec<&Ink> = Vec::new();
    let mut letters = String::new();
    for ink in &pad.cells {
        let Some(ink) = ink else {
            letters.push('.');
            continue;
        };
        if !inks.contains(&ink) {
            inks.push(ink);
        }
        letters.push_str(&letter_of(inks.iter().position(|known| *known == ink).unwrap()));
    }
    format!("{} {} {letters}", pad.size, serde_json::to_string(&inks).unwrap())
}

/// A pad as a short text, or that there is none.
fn text_or_none(pad: Option<&Pad>) -> String {
    pad.map_or_else(|| "none".to_owned(), text_of)
}

/// How long a text is, and what stands for it.
fn mark_of(text: &str) -> String {
    format!("{} {}", js::length(text), hash_of(text))
}

/// How long each pad is as a short text, and what stands for it.
fn marks_of(pads: &[Pad]) -> String {
    let marks: Vec<String> = pads.iter().map(|pad| mark_of(&text_of(pad))).collect();
    marks.join(" ")
}

/// A whole number from `least` to `most` that the dice throw.
fn whole(throws: &mut Dice, least: i64, most: i64) -> i64 {
    saturating_i64(throws.whole(nearest_f64(least), nearest_f64(most)))
}

/// How many of something the dice throw, from `least` to `most`.
fn count(throws: &mut Dice, least: usize, most: usize) -> usize {
    saturating_usize(throws.whole(nearest_f64(least), nearest_f64(most)))
}

/// A pad with a few patches on it, square ones and round ones, each in one of the inks or in none.
fn patched(size: usize, inks: &[Option<&str>], seed: f64) -> Pad {
    let mut chance = dice(seed);
    let edge = i64::try_from(size).unwrap();
    let mut cells: Vec<Option<Ink>> = vec![None; size * size];
    for _ in 0..whole(&mut chance, 1, 9) {
        let ink = chance.one_of(inks).copied().flatten().map(str::to_owned);
        let (left, top) = (whole(&mut chance, 0, edge - 1), whole(&mut chance, 0, edge - 1));
        let (wide, high) = (whole(&mut chance, 1, edge), whole(&mut chance, 1, edge));
        let is_round = chance.does(0.4);
        for y in top..edge.min(top + high) {
            for x in left..edge.min(left + wide) {
                let (across, down) = (2 * (x - left) + 1 - wide, 2 * (y - top) + 1 - high);
                let is_out = across * across * high * high + down * down * wide * wide > wide * wide * high * high;
                if !(is_round && is_out) {
                    cells[usize::try_from(y * edge + x).unwrap()] = ink.clone();
                }
            }
        }
    }
    Pad { size, cells }
}

/// A picture that the dice make: its size, its colors, how they lie, and a frame in which little or nothing is seen.
fn thrown(seed: f64) -> Pixels {
    let mut throws = dice(seed);
    let (width, height) = (count(&mut throws, 1, 40), count(&mut throws, 1, 40));
    let (kind, many) = (count(&mut throws, 0, 4), count(&mut throws, 1, 5));
    let byte = |throws: &mut Dice| u8::try_from(count(throws, 0, 255)).unwrap();
    let colors: Vec<[u8; 3]> = (0..many)
        .map(|_| [byte(&mut throws), byte(&mut throws), byte(&mut throws)])
        .collect();
    let (left, top) = (count(&mut throws, 0, width >> 1), count(&mut throws, 0, height >> 1));
    let (right, foot) = (
        count(&mut throws, width >> 1, width),
        count(&mut throws, height >> 1, height),
    );
    let mut data = Vec::new();
    for at in 0..width * height {
        let (x, y) = (at % width, at / width);
        let by_chance = count(&mut throws, 0, many - 1);
        let ways = [
            by_chance,
            x * many / width,
            y * many / height,
            (x + y) % many,
            ((x >> 2) + (y >> 2)) % many,
        ];
        let is_in = x >= left && x < right && y >= top && y < foot;
        let solid = if !is_in {
            throws.one(&[0, 0, 0, 127])
        } else if kind == 4 {
            throws.one(&[0, 127, 128, 200, 255])
        } else {
            255
        };
        data.extend(colors[ways[kind]]);
        data.push(solid);
    }
    Pixels {
        data: data.into(),
        width,
        height,
    }
}

/// Holds `lines` against what the script wrote, line by line.
fn check(lines: &[String], gold: &str) {
    let wanted: Vec<&str> = gold.lines().collect();
    for (at, line) in lines.iter().enumerate() {
        assert_eq!(Some(line.as_str()), wanted.get(at).copied(), "line {}", at + 1);
    }
    assert_eq!(lines.len(), wanted.len());
}

/// A sign to begin from as the script writes it.
fn written(begin: &Begin) -> Json {
    let pad = json!({ "size": begin.pad.size, "cells": begin.pad.cells });
    json!({ "id": begin.id, "label": begin.label, "pad": pad })
}

#[test]
fn the_signs_to_begin_from_are_those_that_the_script_has() {
    // Each sign as it is drawn, what stands for its drawing, its inks, and the same on pads of the other sizes; then
    // some drawings whole, and what stands for all the signs: `scratchpad/gold/pixels_begins.ts` under Deno.
    let mut lines = Vec::new();
    for begin in BEGINS.iter() {
        let (id, pad) = (begin.id, &begin.pad);
        lines.push(format!("{id} | {} | {}", begin.label, text_of(pad)));
        lines.push(format!("{id} svg {}", mark_of(&svg_of(pad))));
        let (inks, outline) = (inks_of(pad), outline_of(pad));
        let (inks, outline) = (
            serde_json::to_string(&inks).unwrap(),
            serde_json::to_string(&outline).unwrap(),
        );
        lines.push(format!("{id} inks {inks} {outline}"));
        for size in [8, 12, 24, 32] {
            let other = resized(pad, size);
            lines.push(format!(
                "{id} {size} {} {}",
                mark_of(&text_of(&other)),
                mark_of(&svg_of(&other))
            ));
        }
    }
    lines.extend([0, 1, 2, 7, 13, 23, 29].map(|nth| svg_of(&BEGINS[nth].pad)));
    lines.extend([3, 17].map(|nth| svg_of(&resized(&BEGINS[nth].pad, 32))));
    lines.extend([5, 11].map(|nth| text_of(&resized(&BEGINS[nth].pad, 12))));
    let all: Vec<Json> = BEGINS.iter().map(written).collect();
    lines.push(format!("all {}", mark_of(&serde_json::to_string(&all).unwrap())));
    check(&lines, include_str!("../gold/pixels_begins.txt"));
}

/// The dyes of creatures and ornaments: for the eyes, the skin, its marks and what catches the eye. Some are the same.
const DYES: [[&str; 4]; 6] = [
    ["face", "@a", "@b", "@c"],
    ["face", "@a", "@a", "@c"],
    ["face", "@a", "@b", "@a"],
    ["face", "@a", "@b", "@b"],
    ["face", "@a", "@a", "@a"],
    ["@l", "@l", "", "@c"],
];

/// The lists of inks that signs by chance are drawn in: the first of each is for the outline.
const LISTS: [&[&str]; 8] = [
    &["#1e1a2b", "@accent", "@teal", "@yellow", "#ffffff"],
    &["@text", "@accent"],
    &["@text"],
    &[],
    &["@text", "@text", "@text"],
    &["face", "@a", "@b"],
    &["@a", "@b", "@c"],
    &["@a", "@b", "@a", "@b"],
];

fn dyes_of([line, skin, mark, spark]: [&str; 4]) -> Dyes {
    Dyes {
        line: line.to_owned(),
        skin: skin.to_owned(),
        mark: mark.to_owned(),
        spark: spark.to_owned(),
    }
}

/// What stands for the signs of ten seeds from `from` on.
fn ten_of(from: u32, sign: &dyn Fn(f64) -> String) -> u32 {
    let all: Vec<String> = (from..from + 10).map(|seed| sign(f64::from(seed))).collect();
    hash_of(&all.join("\n"))
}

/// What stands for the creature and for the ornament of each seed in each of the dyes, and for ten of them at a time
/// beyond the first seeds; then some of them whole.
fn made_by_chance(lines: &mut Vec<String>) {
    for (nth, dyes) in DYES.into_iter().map(dyes_of).enumerate() {
        let creature_at = |seed: f64| text_of(&creature(&mut dice(seed), &dyes));
        let ornament_at = |seed: f64| text_of(&ornament(&mut dice(seed), &dyes));
        let (each, all) = if nth == 0 { (300, 6000) } else { (40, 400) };
        for seed in 0..each {
            let (one, other) = (creature_at(f64::from(seed)), ornament_at(f64::from(seed)));
            lines.push(format!("made {nth} {seed} {} {}", hash_of(&one), hash_of(&other)));
        }
        for from in (each..all).step_by(10) {
            let (one, other) = (ten_of(from, &creature_at), ten_of(from, &ornament_at));
            lines.push(format!("ten {nth} {from} {one} {other}"));
        }
    }
    let dyes = dyes_of(DYES[0]);
    for seed in 0..24 {
        lines.push(text_of(&creature(&mut dice(f64::from(seed)), &dyes)));
        lines.push(text_of(&ornament(&mut dice(f64::from(seed)), &dyes)));
    }
}

#[test]
fn chance_draws_the_creatures_the_ornaments_and_the_signs_that_it_draws_in_the_script() {
    // Creatures and ornaments of many seeds, in dyes that differ and in dyes that are the same, and then the signs
    // that lists of inks give, some of them from seeds that are no counts: `scratchpad/gold/pixels_signs.ts` under
    // Deno. Most lines have only what stands for a sign, or for ten of them.
    let mut lines = Vec::new();
    made_by_chance(&mut lines);
    for (nth, inks) in LISTS.into_iter().enumerate() {
        let sign_at = |seed: f64| text_of(&chance_sign(seed, inks));
        let (each, all) = if nth == 0 { (200, 2000) } else { (60, 500) };
        for seed in 0..each {
            lines.push(format!("sign {nth} {seed} {}", hash_of(&sign_at(f64::from(seed)))));
        }
        for from in (each..all).step_by(10) {
            lines.push(format!("signs {nth} {from} {}", ten_of(from, &sign_at)));
        }
        lines.extend((0..10).map(|seed| sign_at(f64::from(seed))));
    }
    let odd = [
        -1.0,
        0.5,
        -0.7,
        1e10,
        4_294_967_301.0,
        9_007_199_254_740_992.0,
        -2_147_483_648.0,
        f64::NAN,
        f64::INFINITY,
    ];
    for seed in odd {
        lines.push(format!(
            "odd {} {}",
            js::text(seed),
            text_of(&chance_sign(seed, LISTS[0]))
        ));
    }
    check(&lines, include_str!("../gold/pixels_signs.txt"));
}

/// The sizes of the pads that are thrown: those that a pad has, and some that it doesn't.
const SIDES: [usize; 11] = [8, 12, 16, 24, 32, 1, 2, 3, 5, 7, 0];

/// The inks that the pad of a seed is thrown in: a few, or some with one that has no name, or with gaps.
fn inks_of_seed(seed: usize) -> Vec<Option<&'static str>> {
    if seed % 7 == 3 {
        return some(&[INKS[0], INKS[1], INKS[2], INKS[3], ""]);
    }
    if seed % 5 == 0 {
        return vec![None, Some(INKS[0]), Some(INKS[1])];
    }
    some(&INKS[..=seed % 4])
}

/// What becomes of a pad as a whole: moved, turned, flipped, outlined, on pads of other sizes, and beside others.
fn report(lines: &mut Vec<String>, seed: usize, pad: &Pad) {
    const FAR: [[f64; 2]; 10] = [
        [1.0, 0.0],
        [0.0, 1.0],
        [-1.0, -1.0],
        [5.0, -20.0],
        [-37.0, 64.0],
        [0.5, 0.0],
        [2.0, 0.25],
        [f64::NAN, 1.0],
        [3.0, f64::INFINITY],
        [-0.0, 2.0],
    ];
    const TO: [usize; 8] = [8, 12, 16, 24, 32, 1, 5, 0];
    let (size, edge) = (pad.size, nearest_f64(pad.size));
    let text = text_of(pad);
    lines.push(format!("pad {seed} {}", if seed < 33 { text } else { mark_of(&text) }));
    let (inks, outline) = (inks_of(pad), outline_of(pad));
    let (inks, outline) = (
        serde_json::to_string(&inks).unwrap(),
        serde_json::to_string(&outline).unwrap(),
    );
    lines.push(format!("inks {inks} {outline}"));
    let looks = [turned(pad), flipped(pad), outlined(pad, "@line"), outlined(pad, "")];
    lines.push(format!("looks {}", marks_of(&looks)));
    lines.push(format!(
        "moved {}",
        marks_of(&FAR.map(|[right, down]| moved(pad, right, down)))
    ));
    lines.push(format!("resized {}", marks_of(&TO.map(|to| resized(pad, to)))));
    let twice = resized(&resized(pad, size * 2), size);
    let short = Pad {
        size,
        cells: pad.cells[..pad.cells.len().saturating_sub(1)].to_vec(),
    };
    let moved_round = moved(pad, edge, -edge);
    let others = [
        pad.clone(),
        moved(pad, 0.0, 0.0),
        moved_round,
        turned(pad),
        twice,
        short,
        empty_pad(size),
    ];
    let alike = others
        .iter()
        .flat_map(|other| [is_alike(pad, other), is_alike(other, pad)]);
    let alike: String = alike.map(|is_so| if is_so { '1' } else { '0' }).collect();
    let small = u8::from(is_alike(&resized(pad, 8), &resized(pad, 12)));
    lines.push(format!("alike {alike} {small}"));
    let places = [
        [0.0, 0.0],
        [edge - 1.0, edge - 1.0],
        [-1.0, 0.0],
        [0.0, edge],
        [0.5, 0.0],
        [1.0, 0.5],
        [f64::NAN, 0.0],
        [0.0, f64::NAN],
        [edge - 0.5, 0.0],
        [-0.0, -0.0],
    ];
    let there: Vec<Option<&Ink>> = places.iter().map(|[x, y]| ink_at(pad, *x, *y)).collect();
    lines.push(format!("at {}", serde_json::to_string(&there).unwrap()));
    if seed < 12 {
        let shown = [
            turned(pad),
            outlined(pad, "@line"),
            moved(pad, 5.0, -20.0),
            resized(pad, 12),
            resized(pad, 5),
        ];
        lines.extend(shown.iter().map(text_of));
    }
}

#[test]
fn a_pad_as_a_whole_becomes_what_the_script_makes_of_it() {
    // Pads that dice throw, of the sizes that a pad has and of others, some with an ink that has no name; each moved
    // by whole cells and by amounts that are none, turned, flipped, outlined, on pads of other sizes and beside pads
    // that are like it or not; then the sizes that a pad has, and empty pads: `scratchpad/gold/pixels_pads.ts` under
    // Deno.
    let mut lines = Vec::new();
    for seed in 0..66 {
        let pad = patched(SIDES[seed % SIDES.len()], &inks_of_seed(seed), nearest_f64(seed));
        report(&mut lines, seed, &pad);
    }
    for seed in 100..110 {
        let pad = noise(SIDES[seed % 5], &INKS[..=seed % 3], nearest_f64(seed));
        report(&mut lines, seed, &pad);
    }
    // A pad that says another size than its cells are, and one with fewer cells than it says.
    let long = Pad {
        size: 4,
        cells: patched(8, &some(&INKS[..4]), 200.0).cells,
    };
    report(&mut lines, 200, &long);
    let short = Pad {
        size: 8,
        cells: patched(8, &some(&INKS[..4]), 201.0).cells[..30].to_vec(),
    };
    report(&mut lines, 201, &short);
    lines.push(format!("sizes {}", SIZES.map(|size| size.to_string()).join(" ")));
    for size in SIDES.into_iter().chain([4]) {
        lines.push(format!("empty {}", text_of(&empty_pad(size))));
    }
    let of = pad_of(3, |x, y| {
        (js::text(x) != js::text(y)).then(|| format!("@{}{}", js::text(x), js::text(y)))
    });
    lines.push(format!("of {}", text_of(&of)));
    let cells = [besides(0.0, 0.0), besides(3.0, 7.0), besides(-1.0, 2.5)];
    let cells = cells.map(|all| Json::from(all.map(|[x, y]| json!([js::num(x), js::num(y)])).to_vec()));
    lines.push(format!("besides {}", js::stringify(&Json::from(cells.to_vec()))));
    check(&lines, include_str!("../gold/pixels_pads.txt"));
}

/// A place that the dice choose: most of them on the pad, some at its very edges, beyond them, or nowhere.
fn place_of(throws: &mut Dice) -> [f64; 2] {
    match count(throws, 0, 24) {
        0 => [f64::NAN, throws.next()],
        1 => [throws.next(), f64::INFINITY],
        2 => [f64::NEG_INFINITY, f64::NAN],
        3 => [0.0, 1.0],
        4 => [1.0, 0.0],
        5 => [throws.between(-0.4, 1.4), throws.between(-0.4, 1.4)],
        _ => [throws.next(), throws.next()],
    }
}

/// Each tool with each mirror on the same ground, along a line of places on the pad.
fn each_tool(lines: &mut Vec<String>) {
    for size in SIZES {
        let inks = [Some(INKS[0]), Some(INKS[1]), Some(INKS[2]), None];
        let ground = patched(size, &inks, nearest_f64(size));
        lines.push(format!("ground {size} {}", text_of(&ground)));
        for tool in TOOLS.map(|tool| tool.id) {
            for mirror in MIRRORS.map(|mirror| mirror.id) {
                let seed = size * 100 + tool.name().len() * 10 + mirror.name().len();
                let mut throws = dice(nearest_f64(seed));
                let places = count(&mut throws, 1, 4);
                let line: Vec<[f64; 2]> = (0..places).map(|_| [throws.next(), throws.next()]).collect();
                let text = text_of(&drawn_on(&ground, tool, &line, "@wet", mirror));
                let shown = if size < 16 { text } else { mark_of(&text) };
                lines.push(format!("{} {} {} {shown}", tool.name(), mirror.name(), line.len()));
            }
        }
    }
}

/// Strokes one after another, each on what the last one left.
fn strokes(lines: &mut Vec<String>) {
    for seed in 0..60 {
        let mut throws = dice(f64::from(seed));
        let size = throws.one(&SIZES);
        let mut pad = if throws.does(0.5) {
            empty_pad(size)
        } else {
            patched(size, &some(&INKS[..3]), f64::from(seed))
        };
        for nth in 0..14 {
            let (tool, mirror) = (throws.one(&TOOLS).id, throws.one(&MIRRORS).id);
            let ink = throws.one(&[INKS[0], INKS[1], INKS[2], "@wet", ""]);
            let places = count(&mut throws, 0, 5);
            let line: Vec<[f64; 2]> = (0..places).map(|_| place_of(&mut throws)).collect();
            pad = drawn_on(&pad, tool, &line, ink, mirror);
            let text = text_of(&pad);
            let shown = if seed < 16 && size < 24 { text } else { mark_of(&text) };
            let (tool, mirror) = (tool.name(), mirror.name());
            lines.push(format!("stroke {seed} {nth} {tool} {mirror} {} {shown}", line.len()));
        }
    }
}

#[test]
fn each_tool_leaves_on_a_pad_what_it_leaves_in_the_script() {
    // The mirrors and the tools as they are to choose from; every tool with every mirror on a ground of each size;
    // then strokes one after another, with places at the very edges, beyond them and nowhere, and with an ink that
    // has no name: the pad after each. Then lines of no place, of one and of the same again, and pads of no cell, of
    // one and of four: `scratchpad/gold/pixels_tools.ts` under Deno.
    let mut lines = Vec::new();
    for mirror in MIRRORS {
        assert_eq!(Mirror::of(mirror.id.name()), Some(mirror.id));
        lines.push(format!("mirror {} | {}", mirror.id.name(), mirror.label));
    }
    for tool in TOOLS {
        assert_eq!(Tool::of(tool.id.name()), Some(tool.id));
        let label = in_its_words(tool.label);
        lines.push(format!("tool {} | {label} | {}", tool.id.name(), tool.icon));
    }
    assert_eq!([Mirror::of("pen"), Mirror::of("")], [None, None]);
    assert_eq!([Tool::of("none"), Tool::of("Pen")], [None, None]);
    each_tool(&mut lines);
    strokes(&mut lines);
    let ground = patched(12, &some(&INKS[..3]), 7.0);
    let few: [&[[f64; 2]]; 5] = [
        &[],
        &[[0.5, 0.5]],
        &[[0.2, 0.9], [0.2, 0.9], [0.2, 0.9]],
        &[[1.0, 1.0], [0.0, 0.0]],
        &[[0.99, 0.01]],
    ];
    for tool in TOOLS.map(|tool| tool.id) {
        let pads = few.map(|line| drawn_on(&ground, tool, line, "@wet", Mirror::Eight));
        lines.push(format!("few {} {}", tool.name(), marks_of(&pads)));
    }
    for size in [0, 1, 2] {
        let line = [[0.3, 0.7], [0.9, 0.1]];
        let pads = TOOLS.map(|tool| text_of(&drawn_on(&empty_pad(size), tool.id, &line, "@wet", Mirror::Four)));
        lines.push(format!("small {size} {}", pads.join(" | ")));
    }
    check(&lines, include_str!("../gold/pixels_tools.txt"));
}

/// A pad of 64 cells, each in the ink that `ink` gives for its number.
fn made(ink: impl Fn(usize) -> Option<&'static str>) -> Pad {
    Pad {
        size: 8,
        cells: (0..64).map(|at| ink(at).map(str::to_owned)).collect(),
    }
}

/// Pads that are drawn by a rule: one ink all over, a ring in a ring, a board of checkers, two inks that have as much
/// of the edge, an ink without a name, and pads that say another size than their cells are.
fn ruled() -> Vec<(&'static str, Pad)> {
    let ring = |at: usize| {
        (nearest_f64(at % 8) - 3.5)
            .abs()
            .max((nearest_f64(at >> 3) - 3.5).abs())
    };
    let short = Pad {
        size: 8,
        cells: patched(8, &some(&INKS[..4]), 5.0).cells[..41].to_vec(),
    };
    let long = Pad {
        size: 4,
        cells: patched(8, &some(&INKS[..4]), 6.0).cells,
    };
    let one = Pad {
        size: 1,
        cells: vec![Some("#123456".to_owned())],
    };
    vec![
        ("full", made(|_| Some("@text"))),
        ("rings", made(|at| (ring(at) % 2.0 > 1.0).then_some("@a"))),
        (
            "nested",
            made(|at| [Some("@a"), Some("@b"), None, Some("@a")][saturating_usize(ring(at).floor())]),
        ),
        (
            "checkers",
            made(|at| Some(if (at + (at >> 3)) % 2 == 0 { "@b" } else { "@a" })),
        ),
        ("sparse", made(|at| ((at + (at >> 3)) % 2 != 0).then_some("@a"))),
        ("halves", made(|at| Some(if at % 8 < 4 { "@left" } else { "@right" }))),
        ("nameless", made(|at| (at % 3 != 0).then_some(""))),
        ("short", short),
        ("long", long),
        ("one", one),
    ]
}

#[test]
fn a_pad_is_written_as_the_drawing_that_the_script_writes() {
    // Empty pads, pads with patches and pads of noise in one ink and in several, the longest drawing that there can
    // be, and pads that are drawn by a rule, each with its cells: `scratchpad/gold/pixels_drawing.ts` under Deno. The
    // drawings of small pads are there whole, and of the others what stands for them.
    let show = |name: &str, pad: &Pad, is_whole: bool| {
        let svg = svg_of(pad);
        format!("{name} {}", if is_whole { svg } else { mark_of(&svg) })
    };
    let mut lines = Vec::new();
    for size in SIZES.into_iter().chain([0, 1, 3]) {
        lines.push(show(&format!("empty {size}"), &empty_pad(size), true));
    }
    for seed in 0..80 {
        let size = SIZES[seed % SIZES.len()];
        let inks = if seed % 7 == 3 {
            some(&[INKS[0], INKS[1], INKS[2], INKS[3], ""])
        } else {
            some(&INKS[..=seed % 4])
        };
        let pad = patched(size, &inks, nearest_f64(seed));
        lines.push(show(&format!("patched {seed}"), &pad, size < 16 || seed < 5));
    }
    for seed in 0..40 {
        let pad = noise(SIZES[seed % SIZES.len()], &INKS[..=seed % 4], nearest_f64(seed));
        lines.push(show(&format!("noise {seed}"), &pad, seed < 6));
    }
    lines.push(show("longest", &longest(), false));
    for (name, pad) in ruled() {
        lines.push(show(name, &pad, true));
        lines.push(format!("{name} {}", text_of(&pad)));
    }
    check(&lines, include_str!("../gold/pixels_drawing.txt"));
}

/// A drawing as a look has it: its first path ends with moves to places of its own, where nothing is drawn.
fn named(svg: &str, number: usize) -> String {
    let digits: Vec<char> = format!("{number:08o}").chars().collect();
    let mut moves = String::new();
    for pair in digits.chunks(2) {
        match pair {
            [one, other] => write!(moves, "M{one} {other}").unwrap(),
            rest => moves.extend(rest),
        }
    }
    svg.replacen("z'/>", &format!("z{moves}'/>"), 1)
}

/// Drawings of pads, read again: as the pad writes them, as Glint writes them again, and as a look has them.
fn read_again() -> Vec<String> {
    let mut lines = Vec::new();
    for seed in 0..60 {
        let pad = patched(SIZES[seed % SIZES.len()], &some(&INKS[..=seed % 4]), nearest_f64(seed));
        let svg = svg_of(&pad);
        let (again, known) = (rewritten(&svg), named(&svg, seed * 7919));
        let read = [&svg, &again, &known].map(|text| pad_in(text));
        let alike = read
            .iter()
            .map(|other| other.as_ref().is_some_and(|other| is_alike(other, &pad)));
        let alike: String = alike.map(|is_so| if is_so { '1' } else { '0' }).collect();
        let marks: Vec<String> = read
            .iter()
            .map(|other| mark_of(&text_or_none(other.as_ref())))
            .collect();
        lines.push(format!("round {seed} {alike} {}", marks.join(" ")));
        if seed < 3 {
            lines.extend([again, known]);
        }
    }
    for seed in 0..20 {
        let pad = noise(SIZES[seed % SIZES.len()], &INKS[..=seed % 4], nearest_f64(seed));
        let read = pad_in(&svg_of(&pad)).unwrap_or_else(|| empty_pad(0));
        lines.push(format!("noise {seed} {}", u8::from(is_alike(&read, &pad))));
    }
    let heart = &BEGINS[0].pad;
    for pad in [heart.clone(), resized(heart, 32), empty_pad(8)] {
        let text = rewritten(&svg_of(&pad));
        let read = text_or_none(pad_in(&text).as_ref());
        lines.push(format!("again {} {}", mark_of(&text), mark_of(&read)));
    }
    lines
}

#[test]
fn a_text_is_read_as_the_pad_that_the_script_reads_in_it() {
    // First drawings of pads that are thrown here as they are there, read again in three ways. Then texts with what
    // the script read in each: drawings by hand with every kind of frame, of what a path says, of ink and of way,
    // whole ones and broken ones, and drawings of the pad with slips of the pen in them:
    // `scratchpad/gold/pixels_read.ts` under Deno.
    let gold = include_str!("../gold/pixels_read.txt");
    let mut lines = read_again();
    let (mut texts, mut pads) = (0, 0);
    for line in gold.lines() {
        if let Some(written) = line.strip_prefix("in ") {
            let text: String = serde_json::from_str(written).unwrap();
            let read = pad_in(&text);
            lines.push(line.to_owned());
            lines.push(format!("out {}", text_or_none(read.as_ref())));
            texts += 1;
            pads += usize::from(read.is_some());
        }
    }
    check(&lines, gold);
    assert_eq!([texts, pads], [TEXTS, PADS]);
}

/// How many texts the script read.
const TEXTS: usize = 733;
/// In how many of them it found a pad.
const PADS: usize = 210;

#[test]
fn a_picture_comes_to_the_pad_as_the_script_brings_it() {
    // Pictures that dice throw on pads of each size, the picture of the test above, pictures with fewer pixels than
    // they say, and pictures in which there is little or nothing: `scratchpad/gold/pixels_brought.ts` under Deno.
    let mut lines = Vec::new();
    let text = |picture: &Pixels, size: usize| text_or_none(pad_from(picture, size).as_ref());
    for seed in 0..150 {
        let picture = thrown(nearest_f64(seed));
        let size = SIZES[seed % SIZES.len()];
        let shown = text(&picture, size);
        let shown = if seed < 40 && size < 24 { shown } else { mark_of(&shown) };
        lines.push(format!(
            "thrown {seed} {} {} {size} {shown}",
            picture.width, picture.height
        ));
        if seed % 10 == 0 {
            let others = [1, 2, 5, 8, 12, 16, 0].map(|other| mark_of(&text(&picture, other)));
            lines.push(format!("sizes {seed} {}", others.join(" ")));
        }
    }
    lines.extend([8, 12, 16, 5].map(|size| format!("halves {size} {}", text(&halves(), size))));
    for seed in [3, 4, 11] {
        let picture = thrown(f64::from(seed));
        let all = i64::try_from(picture.data.len()).unwrap();
        for bytes in [all - 1, all - 3, all - 4, all - 5, all >> 1, (all >> 1) + 2, 7, 4, 3, 0] {
            let short = Pixels {
                data: picture
                    .data
                    .iter()
                    .copied()
                    .take(usize::try_from(bytes).unwrap_or(0))
                    .collect(),
                ..picture
            };
            lines.push(format!("short {seed} {bytes} {}", text(&short, 8)));
        }
    }
    let none: [(Vec<u8>, usize, usize); 8] = [
        (Vec::new(), 0, 7),
        (Vec::new(), 7, 0),
        (vec![0; 64], 4, 4),
        (vec![255; 4], 1, 1),
        (vec![128; 4], 1, 1),
        (vec![127; 4], 1, 1),
        (vec![200; 40], 10, 1),
        (vec![200; 40], 1, 10),
    ];
    for (nth, (data, width, height)) in none.into_iter().enumerate() {
        let picture = Pixels {
            data: data.into(),
            width,
            height,
        };
        lines.push(format!("none {nth} {}", text(&picture, 8)));
    }
    check(&lines, include_str!("../gold/pixels_brought.txt"));
}

/// How an ink is seen in a window: a color as it is, and a name as the color or the way from one to another behind
/// it.
fn window_color(ink: &str) -> String {
    let seen = match ink {
        "@text" => "#1c1c22",
        "@accent" => "#3b82f6 to #a855f7 at 90",
        "@teal" => "#14b8a6",
        "@red" => "#cc2244 to #cc2244 at 90",
        "@purple" => "#7c3aed",
        "@pink" => "#ec4899 to #f9a8d4",
        color if color.starts_with('#') => color,
        _ => "#808080",
    };
    seen.to_owned()
}

/// How wide and high a picture is, how many bytes it has, and what stands for them.
fn mark_of_picture(picture: &Pixels) -> String {
    let signs: String = picture.data.iter().map(|part| char::from(*part)).collect();
    let (width, height) = (picture.width, picture.height);
    format!("{width} {height} {} {}", picture.data.len(), hash_of(&signs))
}

/// The bytes of a picture, two digits each.
fn hex_of(picture: &Pixels) -> String {
    picture.data.iter().fold(String::new(), |mut hex, part| {
        write!(hex, "{part:02x}").unwrap();
        hex
    })
}

/// The pads whose pictures are made, each with its name.
fn pictured() -> Vec<(&'static str, Pad)> {
    let heart = &BEGINS[0].pad;
    let inks = some(&INKS);
    let nameless = (0..64).map(|at| Some(if at % 3 == 0 { "@teal" } else { "" }.to_owned()));
    vec![
        ("heart", heart.clone()),
        ("heart8", resized(heart, 8)),
        ("heart32", resized(heart, 32)),
        ("robot12", resized(&BEGINS[23].pad, 12)),
        ("whale24", resized(&BEGINS[29].pad, 24)),
        ("empty16", empty_pad(16)),
        ("patched8", patched(8, &inks, 1.0)),
        ("patched12", patched(12, &inks, 2.0)),
        ("patched32", patched(32, &inks, 3.0)),
        (
            "nameless",
            Pad {
                size: 8,
                cells: nameless.collect(),
            },
        ),
        (
            "short",
            Pad {
                size: 8,
                cells: patched(8, &inks, 4.0).cells[..20].to_vec(),
            },
        ),
    ]
}

#[test]
fn the_picture_to_draw_on_has_the_pixels_that_the_script_gives_it() {
    // Pads of each size at many widths, with each mirror, for the light and for the dark, and with room on the right:
    // how large each picture is and what stands for its bytes, and small ones whole. At the end how often it asked
    // for the color of an ink, and for which: `scratchpad/gold/pixels_picture.ts` under Deno.
    const WIDE: [usize; 18] = [161, 160, 112, 111, 96, 57, 56, 55, 33, 32, 16, 9, 8, 7, 3, 2, 1, 0];
    let pads = pictured();
    let (heart, small) = (&pads[0].1, &pads[6].1);
    let tiny = Pad {
        size: 3,
        cells: [
            Some("@text"),
            None,
            Some("@teal"),
            None,
            Some("@accent"),
            None,
            Some("#ffffff"),
            Some("@text"),
            None,
        ]
        .map(|ink| ink.map(str::to_owned))
        .to_vec(),
    };
    let mut lines = Vec::new();
    for (name, pad) in &pads {
        for (nth, side) in WIDE.into_iter().enumerate() {
            let (mirror, is_dark) = (MIRRORS[nth % MIRRORS.len()].id, nth % 2 == 0);
            let free = [None, Some(0), Some(12), Some(1)][nth % 4];
            let picture = picture_of(pad, side, window_color, Look { is_dark, mirror, free });
            let (mirror, free) = (
                mirror.name(),
                free.map_or_else(|| "undefined".to_owned(), |free| free.to_string()),
            );
            lines.push(format!(
                "{name} {side} {mirror} {is_dark} {free} {}",
                mark_of_picture(&picture)
            ));
        }
    }
    for mirror in MIRRORS.map(|mirror| mirror.id) {
        for is_dark in [false, true] {
            for side in [161, 64, 23] {
                let look = Look {
                    is_dark,
                    mirror,
                    free: Some(5),
                };
                let mark = mark_of_picture(&picture_of(heart, side, window_color, look));
                lines.push(format!("heart {} {is_dark} {side} {mark}", mirror.name()));
            }
            let look = Look {
                is_dark,
                mirror,
                free: Some(2),
            };
            let hex = hex_of(&picture_of(small, 10, window_color, look));
            lines.push(format!("small {} {is_dark} {hex}", mirror.name()));
        }
        let look = Look {
            is_dark: true,
            mirror,
            free: None,
        };
        lines.push(format!(
            "grid {} {}",
            mirror.name(),
            hex_of(&picture_of(&tiny, 22, window_color, look))
        ));
    }
    let mut asked: Vec<String> = Vec::new();
    let colors = |ink: &str| {
        asked.push(ink.to_owned());
        window_color(ink)
    };
    let look = Look {
        is_dark: false,
        mirror: Mirror::None,
        free: None,
    };
    let _ = picture_of(small, 20, colors, look);
    lines.push(format!("asked {} {}", asked.len(), hash_of(&asked.join(" "))));
    check(&lines, include_str!("../gold/pixels_picture.txt"));
}
