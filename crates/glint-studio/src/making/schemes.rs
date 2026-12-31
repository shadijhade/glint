//! The colors of a terminal as other programs than Windows Terminal write them: Alacritty, Kitty, Ghostty, `WezTerm`,
//! foot and iTerm. They come out as a scheme of Windows Terminal, which Glint makes a theme of.

use super::color::hex_of;
use super::js;
use super::letters::{is_space, is_word, trimmed};
use super::record::Record;
use glint_model::num::saturating_usize;
use serde_json::{Map, Value as Json};

/// Colors by what Windows Terminal calls them.
type Scheme = Record<String>;

/// The colors that a terminal counts from 0 to 7. Those from 8 to 15 are the same, but brighter.
const COLORS: [&str; 8] = ["black", "red", "green", "yellow", "blue", "purple", "cyan", "white"];

/// All sixteen, as a terminal counts them.
const ALL: [&str; 16] = [
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "purple",
    "cyan",
    "white",
    "brightBlack",
    "brightRed",
    "brightGreen",
    "brightYellow",
    "brightBlue",
    "brightPurple",
    "brightCyan",
    "brightWhite",
];

/// What Glint can't make a theme without.
const NEEDED: [&str; 5] = ["background", "foreground", "red", "yellow", "blue"];

/// The other colors, by each name that they have somewhere, in small letters alone.
fn other(plain: &str) -> Option<&'static str> {
    match plain {
        "background" | "bg" => Some("background"),
        "foreground" | "fg" => Some("foreground"),
        "cursor" | "cursorbg" => Some("cursorColor"),
        "selection" | "selectionbg" | "selectionbackground" => Some("selectionBackground"),
        _ => None,
    }
}

/// The letters that `text` begins with of which `is` says so, and what comes after them.
fn run(text: &str, is: impl Fn(char) -> bool) -> (&str, &str) {
    let end = text.find(|letter| !is(letter)).unwrap_or(text.len());
    text.split_at_checked(end).unwrap_or((text, ""))
}

/// `text` without the blanks that it begins with.
fn unblank(text: &str) -> &str {
    run(text, is_space).1
}

/// The six digits of a color that `text` begins with, where no letter and no digit comes right after them.
fn six(text: &str) -> Option<&str> {
    let (digits, rest) = text.split_at_checked(6)?;
    (digits.bytes().all(|digit| digit.is_ascii_hexdigit()) && !rest.starts_with(is_word)).then_some(digits)
}

/// The digits of the color that a line gives, from where its name ends: after a colon, an equals sign or a blank,
/// in quotes or not, and with "#", "0x" or nothing before them.
fn digits_after(text: &str) -> Option<&str> {
    let (blank, rest) = run(text, is_space);
    let rest = match rest.strip_prefix([':', '=']) {
        Some(rest) => unblank(rest),
        None if blank.is_empty() => return None,
        None => rest,
    };
    let rest = rest.strip_prefix(['"', '\'']).unwrap_or(rest);
    let bare = rest
        .strip_prefix('#')
        .or_else(|| rest.strip_prefix("0x"))
        .or_else(|| rest.strip_prefix("0X"));
    six(bare.unwrap_or(rest))
}

/// A line that gives something a color: "color4 #89b4fa", "blue = '0x89b4fa'", "palette = 4=#89b4fa". What it is
/// called there, and the digits of the color.
fn colored(line: &str) -> Option<(&str, &str)> {
    let named = run(line, |letter| !is_word(letter)).1;
    if !named.starts_with(|letter: char| letter.is_ascii_alphabetic()) {
        return None;
    }
    let (name, after) = run(named, |letter| is_word(letter) || letter == '.' || letter == '-');
    // A name can have a number of its own: "palette = 4".
    let numbered = || {
        let (number, rest) = run(unblank(unblank(after).strip_prefix('=')?), |letter| {
            letter.is_ascii_digit()
        });
        let digits = (!number.is_empty()).then(|| digits_after(rest))??;
        Some((named.get(..named.len() - rest.len())?, digits))
    };
    numbered().or_else(|| Some((name, digits_after(after)?)))
}

/// A line that says what those below it are about: "[colors.bright]", or "bright:".
fn head_in(line: &str) -> Option<&str> {
    let line = unblank(line);
    let ends = |rest: &str| rest.chars().all(is_space);
    let table = || {
        let (table, rest) = run(line.strip_prefix('[')?, |letter| {
            is_word(letter) || letter == '.' || letter == '-'
        });
        (!table.is_empty() && ends(rest.strip_prefix(']')?)).then_some(table)
    };
    let over = || {
        let (over, rest) = run(line, |letter| is_word(letter) || letter == '-');
        (!over.is_empty() && ends(rest.strip_prefix(':')?)).then_some(over)
    };
    table().or_else(over)
}

/// Whether a line ends with this letter.
fn is_line_end(letter: char) -> bool {
    matches!(letter, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// What the file calls the scheme: what comes after "name" and a colon or an equals sign, where a line begins with
/// that, or with that after what is neither a letter nor a digit.
fn name_in(text: &str) -> Option<&str> {
    let ends = text.char_indices().filter(|(_, letter)| is_line_end(*letter));
    let starts = std::iter::once(0).chain(ends.map(|(at, letter)| at + letter.len_utf8()));
    // Up to here, a line begins inside of what was skipped before, and so it has the same after it.
    let mut looked = 0;
    for start in starts {
        if start < looked {
            continue;
        }
        let (skipped, named) = run(text.get(start..)?, |letter| !is_word(letter));
        looked = start + skipped.len() + 1;
        if let Some(name) = name_at(named) {
            return Some(name);
        }
    }
    None
}

/// The name that is given where `text` begins with "name".
fn name_at(text: &str) -> Option<&str> {
    let (word, rest) = text.split_at_checked(4)?;
    if !word.eq_ignore_ascii_case("name") {
        return None;
    }
    let (blank, rest) = run(unblank(rest).strip_prefix([':', '='])?, is_space);
    let is_of_name = |letter: char| !matches!(letter, '"' | '\'' | '\r' | '\n');
    let begins = |rest: &&str| rest.starts_with(is_of_name);
    let quoted = rest.strip_prefix(['"', '\'']).filter(begins);
    if let Some(name) = quoted.or_else(|| Some(rest).filter(begins)) {
        return Some(run(name, is_of_name).0);
    }
    // Nothing is there but a blank: the last one that doesn't end a line is the name.
    let (at, last) = blank.char_indices().rfind(|(_, letter)| is_of_name(*letter))?;
    blank.get(at..at + last.len_utf8())
}

/// The scheme in `text` as Windows Terminal writes it, or nothing if there is none. It is called `name` unless it
/// says so.
#[must_use]
pub fn scheme_in(text: &str, name: &str) -> Option<String> {
    let found = in_lines(text).merged(&in_lists(text)).merged(&in_iterm(text));
    if !NEEDED
        .iter()
        .all(|key| found.get(key).is_some_and(|color| !color.is_empty()))
    {
        return None;
    }
    let mut scheme = Map::new();
    scheme.insert("name".to_owned(), Json::from(name_in(text).map_or(name, trimmed)));
    scheme.extend(found.to_json());
    Some(js::stringify(&Json::Object(scheme)))
}

/// What the color is here that is called `key` there, among those that `head` stands over.
fn place_of(key: &str, head: &str) -> Option<&'static str> {
    let lower = key.to_lowercase();
    let kept: String = lower
        .chars()
        .filter(|letter| letter.is_ascii_lowercase() || letter.is_ascii_digit())
        .collect();
    let plain = if lower.ends_with("color") {
        kept.strip_suffix("color").unwrap_or(&kept)
    } else {
        &kept
    };
    let numbered = ["color", "ansi", "palette", "regular", "bright"]
        .into_iter()
        .find_map(|word| {
            let number = plain.strip_prefix(word)?;
            (!number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit())).then_some((word, number))
        });
    if let Some((word, number)) = numbered {
        let at = js::number(number) + if word == "bright" { 8.0 } else { 0.0 };
        return if at < 16.0 {
            ALL.get(saturating_usize(at)).copied()
        } else {
            None
        };
    }
    if head == "selection" {
        return (plain == "background").then_some("selectionBackground");
    }
    let named = if plain == "magenta" { "purple" } else { plain };
    if let Some(at) = COLORS.iter().position(|color| *color == named) {
        return ALL.get(if head == "bright" { at + COLORS.len() } else { at }).copied();
    }
    other(plain)
}

fn in_lines(text: &str) -> Scheme {
    let mut scheme = Scheme::new();
    let mut head = String::new();
    let mut lines = text.split('\n').peekable();
    while let Some(line) = lines.next() {
        // A line ends with "\r\n" or "\n", and the last one with neither.
        let line = match lines.peek() {
            Some(_) => line.strip_suffix('\r').unwrap_or(line),
            None => line,
        };
        if let Some(over) = head_in(line) {
            let over = over.to_lowercase();
            head = match over.strip_prefix("colors") {
                Some(rest) => {
                    let rest = rest.strip_prefix("-dark").unwrap_or(rest);
                    rest.strip_prefix('.').unwrap_or(rest).to_owned()
                }
                None => over,
            };
        }
        let Some((key, digits)) = colored(line) else {
            continue;
        };
        let is_scheme = ["", "primary", "normal", "bright", "cursor", "selection"].contains(&head.as_str());
        if is_scheme
            && let Some(place) = place_of(key, &head)
            && !scheme.has(place)
        {
            scheme.set(place, format!("#{}", digits.to_lowercase()));
        }
    }
    scheme
}

/// Eight colors in a row, where `text` begins with them: "ansi = ['#45475a', …]", and "brights" for those after
/// them. Whether they are the bright ones, the row, and how long all of it is.
fn list_at(text: &str) -> Option<(bool, &str, usize)> {
    let (is_bright, rest) = match text.strip_prefix("ansi") {
        Some(rest) => (false, rest),
        None => (true, text.strip_prefix("brights")?),
    };
    let rest = unblank(unblank(rest).strip_prefix('=')?).strip_prefix(['[', '{'])?;
    let (list, rest) = run(rest, |letter| letter != ']' && letter != '}');
    let rest = rest.strip_prefix([']', '}'])?;
    Some((is_bright, list, text.len() - rest.len()))
}

fn in_lists(text: &str) -> Scheme {
    let mut scheme = Scheme::new();
    let (mut at, mut before) = (0, None::<char>);
    while let Some(rest) = text.get(at..)
        && let Some(letter) = rest.chars().next()
    {
        // A row's name is no end of another word.
        let found = if before.is_some_and(is_word) {
            None
        } else {
            list_at(rest)
        };
        let Some((is_bright, list, length)) = found else {
            at += letter.len_utf8();
            before = Some(letter);
            continue;
        };
        let colors = list.match_indices('#').filter_map(|(at, _)| six(list.get(at + 1..)?));
        for (nth, digits) in colors.take(COLORS.len()).enumerate() {
            if let Some(place) = ALL.get(if is_bright { nth + COLORS.len() } else { nth }) {
                scheme.set(*place, format!("#{}", digits.to_lowercase()));
            }
        }
        at += length;
        before = Some(']');
    }
    scheme
}

/// A color of iTerm, where `text` begins with one: what it is called, its parts, and how long all of it is.
fn named_at(text: &str) -> Option<(&str, &str, usize)> {
    let (name, rest) = run(text.strip_prefix("<key>")?, |letter| is_word(letter) || letter == ' ');
    let key = name.strip_suffix(" Color").filter(|key| !key.is_empty())?;
    let rest = unblank(rest.strip_prefix("</key>")?).strip_prefix("<dict>")?;
    let (parts, rest) = rest.split_once("</dict>")?;
    Some((key, parts, text.len() - rest.len()))
}

/// A part of a color of iTerm, where `text` begins with one: which of red, green and blue, and how much of it.
fn part_at(text: &str) -> Option<(usize, f64)> {
    let rest = text.strip_prefix("<key>")?;
    let (which, rest) = ["Red", "Green", "Blue"]
        .into_iter()
        .enumerate()
        .find_map(|(which, part)| Some((which, rest.strip_prefix(part)?)))?;
    let rest = unblank(rest.strip_prefix(" Component</key>")?).strip_prefix("<real>")?;
    let (much, rest) = run(rest, |letter| {
        letter.is_ascii_digit() || matches!(letter, '.' | 'e' | '-')
    });
    (!much.is_empty() && rest.starts_with("</real>")).then(|| (which, js::number(much)))
}

/// "#rrggbb" as [`hex_of`] writes it, but with "NaN" for a part that is no number. So a color with a part that a
/// file writes wrongly is none, and doesn't pass for a darker one.
fn hex_written(rgb: [f64; 3]) -> String {
    if rgb.iter().all(|part| !part.is_nan()) {
        return hex_of(rgb);
    }
    let two = |part: f64| {
        if part.is_nan() {
            return "NaN".to_owned();
        }
        hex_of([part; 3]).chars().skip(1).take(2).collect()
    };
    let [red, green, blue] = rgb.map(two);
    format!("#{red}{green}{blue}")
}

fn in_iterm(text: &str) -> Scheme {
    let mut scheme = Scheme::new();
    let mut rest = text;
    while let Some(from) = rest.find("<key>").and_then(|at| rest.get(at..)) {
        let Some((key, parts, length)) = named_at(from) else {
            rest = from.get(1..).unwrap_or_default();
            continue;
        };
        let mut rgb = [0.0; 3];
        for (which, much) in parts
            .match_indices("<key>")
            .filter_map(|(at, _)| part_at(parts.get(at..)?))
        {
            rgb[which] = much;
        }
        if let Some(place) = place_of(key, "") {
            scheme.set(place, hex_written(rgb));
        }
        rest = from.get(length..).unwrap_or_default();
    }
    scheme
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::chance::{dice, hash_of};
    use serde_json::json;

    fn scheme_of(text: &str) -> Json {
        scheme_in(text, "Pasted").map_or(Json::Null, |scheme| serde_json::from_str(&scheme).expect("JSON"))
    }

    /// What each of these texts says.
    fn scheme() -> Json {
        json!({
            "name": "Pasted",
            "background": "#1e1e2e",
            "foreground": "#cdd6f4",
            "red": "#f38ba8",
            "yellow": "#f9e2af",
            "blue": "#89b4fa",
            "brightBlue": "#74c7ec",
        })
    }

    fn with(mut scheme: Json, key: &str, value: &str) -> Json {
        scheme[key] = Json::from(value);
        scheme
    }

    #[test]
    fn a_scheme_of_kitty_has_numbers_for_its_colors_and_its_name_in_a_comment() {
        let text = "## name: Mocha
background            #1e1e2e
foreground            #CDD6F4
selection_foreground  #1e1e2e
active_tab_background #cba6f7
color1  #f38ba8
color3  #f9e2af
color4  #89b4fa
color12 #74c7ec";
        assert_eq!(scheme_of(text), with(scheme(), "name", "Mocha"));
    }

    #[test]
    fn a_scheme_of_ghostty_has_them_in_a_palette() {
        let text = "palette = 1=#f38ba8
palette = 3=#f9e2af
palette = 4=#89b4fa
palette = 12=#74c7ec
background = 1e1e2e
foreground = cdd6f4
selection-background = 585b70";
        assert_eq!(scheme_of(text), with(scheme(), "selectionBackground", "#585b70"));
    }

    #[test]
    fn a_scheme_of_foot_has_the_eight_colors_twice_and_may_have_others_for_the_light() {
        let text = "[colors-dark]
background=1e1e2e
foreground=cdd6f4
regular1=f38ba8
regular3=f9e2af
regular4=89b4fa
bright4=74c7ec
[colors-light]
background=eff1f5";
        assert_eq!(scheme_of(text), scheme());
    }

    #[test]
    fn a_scheme_of_alacritty_has_them_under_heads_as_it_was_written_before_and_as_it_is_now() {
        let now = r##"[colors.primary]
background = "#1e1e2e"
foreground = "#cdd6f4"
[colors.search.matches]
background = "#a6adc8"
[colors.selection]
background = "#585b70"
[colors.normal]
red = "#f38ba8"
yellow = "#f9e2af"
blue = "#89b4fa"
[colors.bright]
blue = "#74c7ec""##;
        let before = "colors:
  primary:
    background: '0x1e1e2e'
    foreground: '0xcdd6f4'
  selection:
    background: '0x585b70'
  normal:
    red: '0xf38ba8'
    yellow: '0xf9e2af'
    blue: '0x89b4fa'
  bright:
    blue: '0x74c7ec'";
        assert_eq!(scheme_of(now), with(scheme(), "selectionBackground", "#585b70"));
        assert_eq!(scheme_of(before), scheme_of(now));
    }

    #[test]
    fn a_scheme_of_wezterm_has_them_in_two_lists() {
        let text = r##"[colors]
background = "#1e1e2e"
foreground = "#cdd6f4"
cursor_bg = "#f5e0dc"
ansi = [
    "#45475a", "#f38ba8", "#a6e3a1", "#f9e2af",
    "#89b4fa", "#f5c2e7", "#94e2d5", "#bac2de",
]
brights = ["#585b70", "#f38ba8", "#a6e3a1", "#f9e2af", "#74c7ec", "#f5c2e7", "#94e2d5", "#a6adc8"]
[metadata]
name = "Mocha""##;
        let scheme = scheme_of(text);
        let part = |key: &str| scheme[key].as_str().expect(key);
        assert_eq!(
            [part("name"), part("purple"), part("brightWhite")],
            ["Mocha", "#f5c2e7", "#a6adc8"]
        );
        assert_eq!([part("cursorColor"), part("brightBlue")], ["#f5e0dc", "#74c7ec"]);
    }

    #[test]
    fn a_scheme_of_iterm_has_the_parts_of_each_color() {
        let parts: [(&str, [u8; 3]); 6] = [
            ("Background", [30, 30, 46]),
            ("Foreground", [205, 214, 244]),
            ("Ansi 1", [243, 139, 168]),
            ("Ansi 3", [249, 226, 175]),
            ("Ansi 4", [137, 180, 250]),
            ("Ansi 12", [116, 199, 236]),
        ];
        let colors = parts.map(|(key, rgb)| {
            let says = ["Red", "Green", "Blue"].iter().zip(rgb).map(|(part, much)| {
                let much = js::text(f64::from(much) / 255.0);
                format!("<key>{part} Component</key>\n<real>{much}</real>")
            });
            format!(
                "<key>{key} Color</key>\n<dict>\n{}\n</dict>",
                says.collect::<Vec<_>>().join("\n")
            )
        });
        let text = format!("<plist version=\"1.0\"><dict>{}</dict></plist>", colors.join("\n"));
        assert_eq!(scheme_of(&text), scheme());
    }

    #[test]
    fn other_texts_have_none() {
        let texts = [
            "",
            "background: #1e1e2e; color: #cdd6f4",
            "red #f38ba8, blue #89b4fa",
            "{ \"background\": 1 }",
        ];
        for text in texts {
            assert_eq!(scheme_in(text, "Pasted"), None, "{text}");
        }
    }

    /// A scheme that has every color, under a head that begins it anew.
    const WHOLE: &str = "\n[colors]\nbackground #010101\nforeground #020202\ncursor #030303\nselection #040404\n\
        color0 #101010\ncolor1 #111111\ncolor2 #121212\ncolor3 #131313\ncolor4 #141414\ncolor5 #151515\n\
        color6 #161616\ncolor7 #171717\ncolor8 #181818\ncolor9 #191919\ncolor10 #1a1a1a\ncolor11 #1b1b1b\n\
        color12 #1c1c1c\ncolor13 #1d1d1d\ncolor14 #1e1e1e\ncolor15 #1f1f1f";

    fn found_in(text: &str) -> String {
        scheme_in(text, "Pasted").unwrap_or_else(|| "none".to_owned())
    }

    #[test]
    fn schemes_are_found_as_the_script_finds_them() {
        let gold = include_str!("gold/basey_schemes.txt").trim().replace("\r\n", "\n");
        let mut lines = gold.lines();
        let mut texts = 0;
        // Texts that were written for it: each one, and then what is found in it.
        while let Some(line) = lines.next() {
            if line == "by chance" {
                break;
            }
            let text: String = serde_json::from_str(line).expect("a text");
            assert_eq!(Some(found_in(&text).as_str()), lines.next(), "{line}");
            texts += 1;
        }
        assert!(texts > 80, "{texts}");
        // Texts thrown together of the words that come next, a hundred at a time, each before a scheme that has
        // every color: what stands for all that is found in them.
        let words: Vec<Vec<String>> = serde_json::from_str(lines.next().expect("words")).expect("lists of words");
        let (of_line, others) = words.split_at(6);
        let [heads, lists, names, iterms, ends, whole] = others else {
            panic!("{} lists of words", words.len());
        };
        assert_eq!(whole.concat(), WHOLE);
        let mut throws = dice(77.0);
        let mut rounds = 0;
        for wanted in lines {
            let mut all = Vec::new();
            for _ in 0..100 {
                let mut text = String::new();
                for _ in 0..=throws.place(8) {
                    let kind = throws.place(10);
                    if kind <= 5 {
                        for words in of_line {
                            text += throws.one_of(words).expect("a word");
                        }
                    } else {
                        text += throws.one_of([heads, lists, names, iterms][kind - 6]).expect("a word");
                    }
                    text += throws.one_of(ends).expect("an end");
                }
                text.push_str(WHOLE);
                all.push(found_in(&text));
            }
            assert_eq!(hash_of(&all.join("\n")).to_string(), wanted, "round {rounds}");
            rounds += 1;
        }
        assert_eq!(rounds, 60);
    }

    #[test]
    fn a_name_that_every_object_of_a_script_has_is_no_color() {
        let scheme = scheme_of(&format!("constructor #123456{WHOLE}"));
        assert_eq!(scheme.as_object().map(Map::len), Some(21));
    }
}
