//! What other programs look like in the colors of a theme, as small drawings: each is made from the very file that goes
//! to the program, so what is seen here is what one has there.

use super::check::ink_on;
use super::color::{Fill, READ, contrast, fill_of, grounds_in, hex_of, middle, readable};
use super::js;
use super::letters::{is_space, is_word, trimmed};
use super::modes::of;
use super::poster::look::{disc, filled, lined, moved, rect};
use super::poster::words::{REGULAR, Words, say, wide_of};
use super::theme::Seen;
use crate::sdk::fault::{Done, Fault};
use glint_model::cut::Cut;
use glint_model::num::nearest_f64;
use serde_json::Value as Json;

/// How large they are drawn. They can be shown at twice of it.
const WIDE: f64 = 320.0;
const HIGH: f64 = 200.0;

/// The font of programs in which all letters are as wide as each other.
const CODE: &str = "Consolas";

/// A piece of a line, and the name of its color.
type Piece = (&'static str, &'static str);

/// What a program looks like with the file `text`, for a theme whose colors are `seen`.
///
/// # Errors
///
/// If the file is for an editor and isn't JSON.
pub fn screen_of(form: &str, text: &str, seen: &Seen) -> Done<String> {
    let drawn = match form {
        "terminal" | "alacritty" => terminal(text),
        "ghostty" | "kitty" | "wezterm" => terminal(&by_name(text)),
        "vscode" => editor(text)?,
        "obsidian" => notes(text, seen),
        "css" => website(seen),
        _ => palette(text, seen),
    };
    let [wide, high, across, down] = [WIDE, HIGH, WIDE * 2.0, HIGH * 2.0].map(js::text);
    Ok(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {wide} {high}" width="{across}" height="{down}">{drawn}</svg>"#
    ))
}

/// The "#rrggbb" that `text` begins with, if nothing goes on after it as a word would.
fn color_at(text: &str) -> Option<&str> {
    let digits = text.strip_prefix('#')?;
    let count = digits.bytes().take_while(u8::is_ascii_hexdigit).count();
    // A letter or a digit more, and it is something else.
    let is_color = count == 6 && !digits.cut(6..).starts_with(is_word);
    is_color.then(|| text.cut(..7))
}

/// The colors that a file names, by the names it has for them: in JSON, TOML, YAML or a style sheet.
struct Named<'file>(Vec<(&'file str, &'file str)>);

impl<'file> Named<'file> {
    fn in_file(text: &'file str) -> Self {
        let is_in_name = |sign: char| is_word(sign) || matches!(sign, '.' | '-');
        let mut all = Vec::new();
        let mut rest = text.trim_start_matches(|sign| !is_in_name(sign));
        while !rest.is_empty() {
            let after = rest.trim_start_matches(is_in_name);
            let name = rest.cut(..rest.len() - after.len());
            rest = after;
            if let Some((color, after)) = said_after(after) {
                all.push((name.strip_prefix("--").unwrap_or(name), color));
                rest = after;
            }
            rest = rest.trim_start_matches(|sign| !is_in_name(sign));
        }
        Self(all)
    }

    /// The first color that has this `name`.
    fn color(&self, name: &str) -> &'file str {
        let found = self.0.iter().find(|(known, _)| *known == name);
        found.map_or("#888888", |(_, color)| color)
    }
}

/// The color that is said right after a name, and what comes after that: `": "#1b2430"`, or `= #1b2430`.
fn said_after(name: &str) -> Option<(&str, &str)> {
    let rest = name.strip_prefix('"').unwrap_or(name).trim_start_matches(is_space);
    let rest = rest.strip_prefix([':', '='])?.trim_start_matches(is_space);
    let rest = rest.strip_prefix('"').unwrap_or(rest);
    let color = color_at(rest)?;
    Some((color, rest.cut(color.len()..)))
}

/// Lines of code, the first of them on `y`.
fn code<'color>(lines: &[&[Piece]], x: f64, y: f64, color: impl Fn(&str) -> &'color str) -> String {
    const SIZE: f64 = 10.5;
    const STEP: f64 = 15.5;
    // How wide each letter is where its size is 1.
    let letter = wide_of("a", Some(CODE), REGULAR);
    let long = |text: &str| nearest_f64(js::length(text)) * letter * SIZE;
    let mut drawn = String::new();
    for (row, line) in lines.iter().enumerate() {
        let mut at = x;
        for (name, text) in *line {
            // A drawing leaves out the spaces that a text begins with.
            let blank = text.cut(..text.len() - text.trim_start_matches(is_space).len());
            let from = at + long(blank);
            at += long(text);
            let words = Words {
                color: color(name),
                font: Some(CODE),
                ..Words::sized(SIZE)
            };
            drawn += &say(trimmed(text), from, y + nearest_f64(row) * STEP, words);
        }
    }
    drawn
}

/// How large a word is when nobody says it.
const SMALL: f64 = 9.5;

/// A word in a window's own letters.
fn word(text: &str, x: f64, y: f64, color: &str, size: f64, weight: f64) -> String {
    let words = Words {
        color,
        weight,
        ..Words::sized(size)
    };
    say(text, x, y, words)
}

/// A line that stands for words.
fn bar(x: f64, y: f64, wide: f64, color: &str, much: f64) -> String {
    rect(x, y, wide, 5.0, 2.5, &filled(color, much))
}

/// A room of one color.
fn block(x: f64, y: f64, wide: f64, high: f64, round: f64, color: &str) -> String {
    rect(x, y, wide, high, round, &filled(color, 1.0))
}

// ---------------------------------------------------------------------------------------------- The programs

const TERMINAL: [&[Piece]; 7] = [
    &[
        ("green", "studio"),
        ("blue", " ~/themes "),
        ("foreground", "> git status"),
    ],
    &[("foreground", "On branch main")],
    &[("green", "  new file: harbor.json")],
    &[("yellow", "  modified: night.json")],
    &[("red", "  deleted: gray.json")],
    &[("green", "studio"), ("blue", " ~/themes "), ("foreground", "> ls")],
    &[
        ("blue", "scenes  "),
        ("cyan", "poster.svg  "),
        ("purple", "rain.png  "),
        ("foreground", "notes.md"),
    ],
];

const INKS: [&str; 8] = ["black", "red", "green", "yellow", "blue", "purple", "cyan", "white"];

/// Whether a line ends with this `sign`.
const fn is_line_end(sign: char) -> bool {
    matches!(sign, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// The colors of a file that counts most of them, each with the name that [`terminal`] has for it: `palette = 1=#…`,
/// `color1 #…`, or a list of them after `ansi`.
fn by_name(text: &str) -> String {
    let mut lines = Vec::new();
    for line in text.split(is_line_end) {
        let (key, rest) = line.split_at(line.find(is_space).unwrap_or(line.len()));
        let colors: Vec<&str> = rest
            .match_indices('#')
            .filter_map(|(at, _)| color_at(rest.cut(at..)))
            .collect();
        let number = match key {
            "ansi" => {
                let named = INKS.iter().zip(&colors);
                lines.extend(named.map(|(name, color)| format!("{name} = {color}")));
                continue;
            }
            "palette" => trimmed(rest.trim_start_matches(|sign| sign == '=' || is_space(sign)))
                .split('=')
                .next(),
            _ => key.strip_prefix("color"),
        };
        let named = number.and_then(|number| INKS.get(number.parse::<usize>().ok()?));
        if let Some(color) = colors.first() {
            lines.push(format!("{} = {color}", named.copied().unwrap_or(key)));
        }
    }
    lines.join("\n")
}

fn terminal(text: &str) -> String {
    let named = Named::in_file(text);
    // What Windows Terminal calls purple is magenta elsewhere, and bright colors stand in a table of their own there.
    let has_magenta = text.split(is_line_end).any(|line| line.starts_with("magenta = "));
    let color = |name: &str| {
        named.color(if has_magenta && name == "purple" {
            "magenta"
        } else {
            name
        })
    };
    let (ground, ink) = (named.color("background"), named.color("foreground"));
    let blocks = INKS
        .iter()
        .enumerate()
        .map(|(at, name)| block(14.0 + nearest_f64(at) * 22.0, 176.0, 22.0, 12.0, 0.0, color(name)));
    let blocks: String = blocks.collect();
    [
        block(0.0, 0.0, WIDE, HIGH, 0.0, ground),
        rect(0.0, 0.0, WIDE, 24.0, 0.0, &filled(ink, 0.08)),
        word("Terminal", 14.0, 16.0, ink, SMALL, REGULAR),
        code(&TERMINAL, 14.0, 44.0, color),
        blocks,
    ]
    .concat()
}

const PROGRAM: [&[Piece]; 8] = [
    &[("comment", "// The light of every hour")],
    &[
        ("keyword", "import "),
        ("text", "{ glow } "),
        ("keyword", "from "),
        ("string", "\"./sky\""),
    ],
    &[],
    &[
        ("keyword", "export class "),
        ("entity.name.type", "Lamp "),
        ("text", "{"),
    ],
    &[
        ("variable.other.property", "  hours"),
        ("text", " = "),
        ("constant.numeric", "24"),
        ("text", ";"),
    ],
    &[
        ("entity.name.function", "  shine"),
        ("text", "("),
        ("variable.parameter", "at"),
        ("text", ") {"),
    ],
    &[
        ("keyword", "    return "),
        ("entity.name.function", "glow"),
        ("text", "(at, "),
        ("string", "\"warm\""),
        ("text", ");"),
    ],
    &[("text", "  }")],
];

/// The color of what a program calls `scope`, unless the file has none for it.
fn token_in<'file>(file: &'file Json, scope: &str) -> Option<&'file str> {
    let is_of = |token: &&Json| {
        let scopes = token.get("scope").and_then(Json::as_array);
        scopes.is_some_and(|scopes| scopes.iter().any(|one| one == scope))
    };
    let token = file.get("tokenColors")?.as_array()?.iter().find(is_of)?;
    token.pointer("/settings/foreground")?.as_str()
}

fn editor(file: &str) -> Done<String> {
    let file: Json = serde_json::from_str(file).map_err(|why| Fault::broken(why.to_string()))?;
    let of = |name: &str| {
        let color = file.get("colors").and_then(|colors| colors.get(name));
        color.and_then(Json::as_str).unwrap_or_default()
    };
    let color = |scope: &str| token_in(&file, scope).unwrap_or_else(|| of("editor.foreground"));
    let names = [of("gitDecoration.modifiedResourceForeground"), of("sideBar.foreground")];
    let row = |at: f64, wide: f64, name: usize| bar(44.0, 50.0 + at * 17.0, wide, names[name], 0.6);
    let rows = [
        row(0.0, 64.0, 0),
        row(1.0, 46.0, 1),
        row(2.0, 56.0, 1),
        row(3.0, 38.0, 0),
        row(4.0, 52.0, 1),
    ];
    let icon = |y: f64, much: f64| {
        let line = lined(of("activityBar.foreground"), 1.5, much);
        rect(8.0, y, 12.0, 12.0, 3.0, &line)
    };
    let numbers = (0..PROGRAM.len()).map(|row| {
        let words = Words {
            color: of(if row == 6 {
                "editorLineNumber.activeForeground"
            } else {
                "editorLineNumber.foreground"
            }),
            font: Some(CODE),
            ..Words::sized(9.0)
        };
        say(&(row + 1).to_string(), 130.0, 49.0 + nearest_f64(row) * 15.5, words)
    });
    let numbers: String = numbers.collect();
    let drawn = [
        block(0.0, 0.0, WIDE, HIGH, 0.0, of("editor.background")),
        block(0.0, 0.0, 28.0, HIGH, 0.0, of("activityBar.background")),
        block(28.0, 0.0, 90.0, HIGH, 0.0, of("sideBar.background")),
        block(117.5, 0.0, 1.0, HIGH, 0.0, of("sideBar.border")),
        block(0.0, 17.0, 2.0, 14.0, 0.0, of("activityBar.activeBorder")),
        block(28.0, 80.0, 90.0, 15.0, 0.0, of("list.activeSelectionBackground")),
        [icon(18.0, 1.0), icon(42.0, 0.4), icon(66.0, 0.4)].concat(),
        word("Explorer", 40.0, 30.0, of("sideBar.foreground"), SMALL, REGULAR),
        rows.concat(),
        block(118.5, 0.0, 202.0, 24.0, 0.0, of("editorGroupHeader.tabsBackground")),
        block(118.5, 0.0, 66.0, 24.0, 0.0, of("tab.activeBackground")),
        block(118.5, 0.0, 66.0, 1.5, 0.0, of("tab.activeBorderTop")),
        word("lamp.ts", 131.0, 16.0, of("tab.activeForeground"), SMALL, REGULAR),
        rect(118.5, 130.0, 202.0, 15.0, 0.0, &filled(of("editor.foreground"), 0.06)),
        numbers,
        code(&PROGRAM, 144.0, 49.0, color),
        block(0.0, 186.0, WIDE, 14.0, 0.0, of("statusBar.background")),
        block(0.0, 186.0, 22.0, 14.0, 0.0, of("statusBarItem.remoteBackground")),
        word("main", 28.0, 196.0, of("statusBar.foreground"), 8.0, REGULAR),
    ];
    Ok(drawn.concat())
}

/// The parts of a style sheet: each but the first begins with a line for one side of the theme.
fn sides_in(text: &str) -> Vec<&str> {
    let mut sides = Vec::new();
    let mut from = 0;
    for (at, _) in text.match_indices(".theme-") {
        if text.cut(..at).ends_with(is_line_end) {
            sides.push(text.cut(from..at));
            from = at;
        }
    }
    sides.push(text.cut(from..));
    sides
}

fn notes(text: &str, seen: &Seen) -> String {
    // A file for both has the light side first, and the other one is seen here in the dark.
    let ground = format!("--background-primary: {};", of(seen, "sheet"));
    let side = sides_in(text).into_iter().find(|side| side.contains(&ground));
    let named = Named::in_file(side.unwrap_or(text));
    let of = |name: &str| named.color(name);
    let [ink, quiet, side] = ["text-normal", "text-muted", "nav-item-color"].map(of);
    let row = |at: f64, wide: f64, color: &str| bar(16.0, 46.0 + at * 18.0, wide, color, 0.6);
    let rows = [
        row(0.0, 58.0, side),
        row(1.0, 44.0, of("nav-item-color-active")),
        row(2.0, 62.0, side),
        row(3.0, 36.0, side),
        row(4.0, 50.0, side),
        row(5.0, 40.0, side),
    ];
    let tide = Words {
        color: of("color-cyan"),
        font: Some(CODE),
        ..Words::sized(10.0)
    };
    let tag = |x: f64, wide: f64, color: &str| rect(x, 166.0, wide, 16.0, 8.0, &filled(color, 0.2));
    let point = |y: f64| disc(117.0, y, 2.0, &filled(quiet, 1.0));
    [
        block(0.0, 0.0, WIDE, HIGH, 0.0, of("background-primary")),
        block(0.0, 0.0, 96.0, HIGH, 0.0, of("background-secondary")),
        block(96.0, 0.0, WIDE - 96.0, 26.0, 0.0, of("tab-container-background")),
        block(104.0, 6.0, 76.0, 20.0, 5.0, of("background-primary")),
        block(104.0, 18.0, 76.0, 8.0, 0.0, of("background-primary")),
        word("Harbor", 114.0, 18.0, ink, SMALL, REGULAR),
        word("Notes", 16.0, 28.0, side, SMALL, 600.0),
        block(8.0, 57.0, 80.0, 18.0, 4.0, of("nav-item-background-active")),
        rows.concat(),
        word("Harbor", 114.0, 58.0, of("h1-color"), 19.0, 700.0),
        word("The boats come back at six.", 114.0, 80.0, ink, 10.5, REGULAR),
        word("Lanterns and nets", 126.0, 100.0, of("link-color"), 10.5, REGULAR),
        point(96.5),
        word("Salt, tar and rope", 126.0, 117.0, ink, 10.5, REGULAR),
        point(113.5),
        block(114.0, 130.0, 190.0, 24.0, 4.0, of("code-background")),
        say("tide = 6.4", 122.0, 146.0, tide),
        tag(114.0, 44.0, of("interactive-accent")),
        word("#coast", 122.0, 177.5, of("text-accent"), 9.0, REGULAR),
        tag(166.0, 38.0, of("color-green")),
        word("#calm", 173.0, 177.5, of("color-green"), 9.0, REGULAR),
    ]
    .concat()
}

fn website(seen: &Seen) -> String {
    let [title, window, sheet] = ["title", "window", "sheet"].map(|key| of(seen, key));
    let [text, quiet, line] = ["text", "quiet", "line"].map(|key| of(seen, key));
    let accent = middle(of(seen, "accent"));
    let on = |ground: &str| readable(of(seen, ink_on(seen, ground)), &grounds_in(ground), READ);
    let ink = on(window);
    let card = |at: f64, sign: &str| {
        let inside = [
            rect(
                0.0,
                0.0,
                86.0,
                74.0,
                8.0,
                &format!(r#"{} stroke="{line}""#, filled(sheet, 1.0)),
            ),
            block(10.0, 10.0, 20.0, 20.0, 5.0, of(seen, sign)),
            bar(10.0, 40.0, 50.0, text, 0.8),
            bar(10.0, 52.0, 64.0, quiet, 0.6),
            bar(10.0, 61.0, 42.0, quiet, 0.6),
        ];
        moved(20.0 + at * 97.0, 112.0, 1.0, &inside.concat(), 0.0)
    };
    let Fill { from, to, .. } = fill_of(window);
    let to = to.unwrap_or_else(|| from.clone());
    let way = format!(
        concat!(
            r#"<defs><linearGradient id="way" x1="0" y1="0" x2="0" y2="1"><stop stop-color="{}"/>"#,
            r#"<stop offset="1" stop-color="{}"/></linearGradient></defs>"#
        ),
        from, to
    );
    [
        way,
        rect(0.0, 0.0, WIDE, HIGH, 0.0, r#"fill="url(#way)""#),
        block(0.0, 0.0, WIDE, 26.0, 0.0, &middle(title)),
        disc(20.0, 13.0, 5.0, &filled(&accent, 1.0)),
        [200.0, 238.0, 276.0]
            .map(|x| bar(x, 10.5, 26.0, &on(title), 0.6))
            .concat(),
        word("Fresh air", 20.0, 58.0, &ink, 24.0, 700.0),
        bar(20.0, 68.0, 130.0, &ink, 0.6),
        block(20.0, 82.0, 62.0, 20.0, 6.0, &accent),
        word("Come in", 32.0, 95.5, &on(&accent), SMALL, 600.0),
        rect(90.0, 82.0, 54.0, 20.0, 6.0, &lined(&accent, 1.2, 1.0)),
        word(
            "Read on",
            99.0,
            95.5,
            &readable(&accent, &[middle(window)], READ),
            SMALL,
            REGULAR,
        ),
        [card(0.0, "red"), card(1.0, "yellow"), card(2.0, "green")].concat(),
    ]
    .concat()
}

/// The red, green and blue that `text` begins with, each up to 255 and with a tab after them, and what comes after that.
fn parts_at(text: &str) -> Option<([f64; 3], &str)> {
    let mut rest = text;
    let mut parts = [0.0; 3];
    for (nth, part) in parts.iter_mut().enumerate() {
        let from = rest.trim_start_matches(is_space);
        if nth > 0 && from.len() == rest.len() {
            return None;
        }
        rest = from.trim_start_matches(|sign: char| sign.is_ascii_digit());
        let digits = from.cut(..from.len() - rest.len());
        if digits.is_empty() {
            return None;
        }
        *part = js::number(digits) / 255.0;
    }
    rest.strip_prefix('\t').map(|after| (parts, after))
}

/// The colors of a file one after another, as a box of paints.
fn palette(text: &str, seen: &Seen) -> String {
    let mut colors: Vec<String> = Vec::new();
    let mut add = |color: String| {
        if !colors.contains(&color) {
            colors.push(color);
        }
    };
    let mut rest = Some(text);
    while let Some(begun) = rest {
        let after = if let Some((parts, after)) = parts_at(begun) {
            add(hex_of(parts));
            after
        } else {
            begun
        };
        rest = after.split_once(is_line_end).map(|(_, next)| next);
    }
    text.match_indices('#')
        .filter_map(|(at, _)| color_at(text.cut(at..)))
        .for_each(|color| add(color.to_owned()));
    colors.truncate(32);
    let across = if colors.len() > 16 { 8 } else { 4 };
    let down = colors.len().div_ceil(across);
    let (wide, high) = ((WIDE - 24.0) / nearest_f64(across), (HIGH - 24.0) / nearest_f64(down));
    let ground = of(seen, "sheet");
    let boxes = colors.iter().enumerate().map(|(at, color)| {
        let (x, y) = (
            12.0 + nearest_f64(at % across) * wide,
            12.0 + nearest_f64(at / across) * high,
        );
        let edge = if contrast(color, ground) < 1.15 {
            format!(r#" stroke="{}""#, of(seen, "line"))
        } else {
            String::new()
        };
        let paint = format!("{}{edge}", filled(color, 1.0));
        let name = if across == 4 {
            word(
                color,
                x + 11.0,
                y + high - 11.0,
                &readable(ground, &[color], READ),
                8.5,
                REGULAR,
            )
        } else {
            String::new()
        };
        [rect(x + 3.0, y + 3.0, wide - 6.0, high - 6.0, 6.0, &paint), name].concat()
    });
    let boxes: String = boxes.collect();
    [block(0.0, 0.0, WIDE, HIGH, 0.0, ground), boxes].concat()
}

#[cfg(test)]
mod tests {
    use super::super::chance::dice;
    use super::super::poster::tests::{THEMES, compare, print_of, said_in, theme_in, thrown, words_of};
    use super::super::seen::seen_of;
    use super::super::take::{FORMS, Form, forms};
    use super::*;
    use serde_json::json;

    const GOLD: &str = include_str!("gold/poster_screens.txt");

    /// What a program looks like with the file that it gets for one side of a theme, which says something about the
    /// other side too where that is asked for.
    fn screen(form: &Form, asked: &Json, has_both: bool) -> String {
        let (theme, is_dark) = theme_in(asked);
        let (seen, other) = (seen_of(theme, is_dark), seen_of(theme, !is_dark));
        let text = (form.write)(theme, &seen, is_dark, has_both.then_some(&other));
        screen_of(form.id, &text, &seen).expect("a screen")
    }

    /// Files that chance puts together: all that is drawn of them.
    fn thrown_in(sides: &[Seen; 2], bits: &[&str], seed: f64) -> String {
        let mut throws = dice(seed);
        let all = (0..24).map(|at| {
            let text = thrown(&mut throws, bits, 60.0);
            screen_of(["terminal", "obsidian", "gimp"][at % 3], &text, &sides[at % 2]).expect("a screen")
        });
        all.collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn a_terminal_that_counts_its_colors_looks_as_one_that_names_them() {
        let theme = &THEMES[1];
        let seen = seen_of(theme, true);
        let drawn = |id: &str| {
            let form = forms().into_iter().find(|form| form.id == id).expect("a form");
            let text = (form.write)(theme, &seen, true, None);
            screen_of(id, &text, &seen).expect("a screen")
        };
        let known = drawn("alacritty");
        for id in ["ghostty", "kitty", "wezterm"] {
            assert_eq!(drawn(id), known, "{id}");
        }
    }

    #[test]
    fn a_program_looks_as_the_script_draws_it_with_the_same_file() {
        let bits = said_in(GOLD, "bits");
        let odd = [seen_of(&THEMES[0], true), seen_of(&THEMES[3], false)];
        compare(GOLD, |tag, asked| match tag {
            "bits" => bits.clone(),
            "any" => {
                let seed = asked.as_f64().expect("a seed");
                print_of(&thrown_in(&odd, &words_of(&bits), seed))
            }
            "screens" => {
                let at = usize::try_from(asked[0].as_u64().expect("a place")).expect("a place");
                let forms = FORMS.iter().enumerate();
                let prints = forms.flat_map(|(nth, form)| {
                    let print = print_of(&screen(form, asked, (at + nth) % 2 == 1));
                    [print[0].clone(), print[1].clone()]
                });
                prints.collect()
            }
            "whole" => {
                let form = FORMS.iter().find(|form| asked[2] == form.id).expect("a form");
                json!(screen(form, asked, asked[3] == true))
            }
            "odd" => {
                let [form, text] = [0, 1].map(|at| asked[at].as_str().expect("a text"));
                let is_odd = asked[2].as_u64().expect("a place") % 2 == 1;
                json!(screen_of(form, text, &odd[usize::from(is_odd)]).expect("a screen"))
            }
            _ => panic!("nothing is known of {tag}"),
        });
    }

    #[test]
    fn a_file_for_an_editor_that_is_no_json_is_a_fault() {
        let seen = seen_of(&THEMES[0], false);
        assert!(matches!(screen_of("vscode", "{", &seen), Err(Fault::Broken(_))));
    }
}
