//! Small drawings of what is hard to see in a look: words and signs in their own colors, as they stand in the window.

use super::check::Pair;
use super::color::{READ, contrast, grounds_in, middle, readable};
use super::js;
use super::modes::of;
use super::poster::cut::way_round;
use super::poster::look::{Look, Room, clipped, disc, filled, lined, look_of, painted, path, rect, round_of};
use super::poster::words::{self, At, REGULAR, say, wide_of};
use super::theme::{SIGNS, Seen, Theme};
use glint_model::num::nearest_f64;

const WIDE: f64 = 320.0;
/// How high a row is, how far what is on it is from the edges, and how large its words are.
const ROW: f64 = 36.0;
const EDGE: f64 = 14.0;
const SIZE: f64 = 14.0;

/// What the words on a sample are, and how they are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Words<'words> {
    /// The words.
    pub text: &'words str,
    /// Their font, where that isn't the one of Windows.
    pub font: Option<&'words str>,
    /// Whether they are written from the right.
    pub is_from_right: bool,
}

/// What is `drawn` on so many rows, with corners as round as those of the window's own parts.
fn drawing(high: f64, look: &Look, drawn: &str) -> String {
    let round = round_of(look, "Controls", 8.0, 16.0);
    let all = Room {
        x: 0.0,
        y: 0.0,
        wide: WIDE,
        high,
    };
    let room = clipped(look, "room", &way_round(look, "Controls", all, [round; 4]), drawn);
    let [wide, down] = [WIDE, high].map(js::text);
    let [twice, twice_down] = [WIDE, high].map(|long| js::text(long * 2.0));
    format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {} {}" width="{}" height="{}">"#,
            "<defs>{}</defs>{}</svg>"
        ),
        wide,
        down,
        twice,
        twice_down,
        look.defs.all(),
        room
    )
}

/// The words in the middle of the row that begins at `y`, `past` so much from the edge where one begins to read.
fn line(words: Words, y: f64, color: &str, past: f64) -> String {
    let Words {
        text,
        font,
        is_from_right,
    } = words;
    let font = Some(font.unwrap_or("Segoe UI"));
    let size = SIZE.min((WIDE - EDGE * 2.0 - past) / wide_of(text, font, REGULAR));
    let (x, at) = if is_from_right {
        (WIDE - EDGE - past, At::Right)
    } else {
        (EDGE + past, At::Left)
    };
    let how = words::Words {
        color,
        font,
        at,
        ..words::Words::sized(size)
    };
    say(text, x, y + ROW / 2.0 + 5.0, how)
}

/// A tick in this `color` at the end of the row that begins at `y`.
fn tick(y: f64, color: &str, is_from_right: bool) -> String {
    let x = if is_from_right { EDGE } else { WIDE - EDGE - 12.0 };
    let [x, y, right, up] = [x, y + 18.0, x + 12.0, y + 13.0].map(js::text);
    path(
        &format!("M{x} {y}l4.5 4.5L{right} {up}"),
        &format!(r#"{} stroke-linecap="round""#, lined(color, 2.0, 1.0)),
    )
}

/// What can't be read well in `theme`, in the colors that there are `now`, and below that in those that it has `then`.
/// The words are the same both times.
#[must_use]
pub fn sample_of(pair: &Pair, theme: &Theme, [now, then]: [&Seen; 2], words: Words) -> String {
    let look = look_of(theme, now);
    // Those that are too faint now are the ones to look at in both rows.
    let is_faint = |key: &&str| contrast(of(now, key), of(now, "sheet")) < pair.least;
    let faint: Vec<&str> = SIGNS.into_iter().filter(is_faint).take(6).collect();
    let row = |seen: &Seen, y: f64, is_last: bool| {
        // The colors that this is about, where it isn't about words.
        let shown: Vec<String> = match pair.id {
            "signs" => faint.iter().map(|key| of(seen, key).to_owned()).collect(),
            "folder" => vec![of(seen, "folder").to_owned()],
            "accent" => vec![middle(of(seen, "accent"))],
            _ => Vec::new(),
        };
        let dots = shown.iter().enumerate().map(|(nth, color)| {
            let x = EDGE + 6.0 + nearest_f64(nth) * 18.0;
            let x = if words.is_from_right { WIDE - x } else { x };
            disc(x, y + ROW / 2.0, 6.0, &filled(color, 1.0))
        });
        let dots: String = dots.collect();
        let ground = of(seen, pair.on);
        let (ink, past) = if shown.is_empty() {
            (of(seen, pair.text).to_owned(), 0.0)
        } else {
            let ink = readable(of(seen, "text"), &grounds_in(ground), READ);
            (ink, nearest_f64(shown.len()) * 18.0 + 4.0)
        };
        [
            rect(0.0, y, WIDE, ROW, 0.0, &painted(&look, ground, 1.0)),
            dots,
            line(words, y, &ink, past),
            if is_last {
                tick(y, &ink, words.is_from_right)
            } else {
                String::new()
            },
        ]
        .concat()
    };
    let rows = [row(now, 0.0, false), row(then, ROW, true)].concat();
    drawing(ROW * 2.0, &look, &rows)
}

/// Colors that look alike, each pair in a row on the files' ground with words that say what they are of.
#[must_use]
pub fn alike_of(pairs: &[(&str, &str, Words)], theme: &Theme, seen: &Seen) -> String {
    let look = look_of(theme, seen);
    let sheet = of(seen, "sheet");
    let ink = readable(of(seen, "text"), &[sheet], READ);
    let rows = pairs.iter().enumerate().map(|(at, (one, other, words))| {
        let y = nearest_f64(at) * ROW;
        let dot = |color: &str, x: f64| {
            let x = if words.is_from_right { WIDE - x } else { x };
            disc(x, y + ROW / 2.0, 8.0, &filled(color, 1.0))
        };
        [
            dot(one, EDGE + 8.0),
            dot(other, EDGE + 20.0),
            line(*words, y, &ink, 40.0),
        ]
        .concat()
    });
    let rows: String = rows.collect();
    let high = ROW * nearest_f64(pairs.len());
    let ground = rect(0.0, 0.0, WIDE, high, 0.0, &filled(sheet, 1.0));
    drawing(high, &look, &[ground, rows].concat())
}

#[cfg(test)]
mod tests {
    use super::super::check::pairs;
    use super::super::eyes::alike;
    use super::super::poster::tests::{THEMES, compare, print_of, theme_in};
    use super::super::seen::seen_of;
    use super::*;
    use serde_json::{Value as Json, json};

    const GOLD: &str = include_str!("gold/poster_samples.txt");

    /// What stands on the samples, one after another, as the script says it.
    fn said() -> Vec<Json> {
        let lines = GOLD.lines().filter_map(|line| line.strip_prefix("words\t"));
        let words = lines.map(|line| line.split_once('\t').expect("words").1);
        words.map(|words| serde_json::from_str(words).expect("JSON")).collect()
    }

    fn words_in(said: &Json) -> Words<'_> {
        Words {
            text: said["text"].as_str().expect("a text"),
            font: said["font"].as_str(),
            is_from_right: said["isFromRight"] == true,
        }
    }

    /// The samples of all that is read in the first of two sides.
    fn samples(asked: &Json, words: &[Words]) -> Vec<(&'static str, String)> {
        let (theme, is_dark) = theme_in(asked);
        let (now, then) = (seen_of(theme, is_dark), seen_of(theme, !is_dark));
        let at = usize::try_from(asked[0].as_u64().expect("a place")).expect("a place");
        let all = pairs(&now, "sheet").into_iter().enumerate();
        all.map(|(nth, pair)| {
            let words = words[(at + nth) % words.len()];
            (pair.id, sample_of(&pair, theme, [&now, &then], words))
        })
        .collect()
    }

    /// The sample of all colors that are alike for an eye.
    fn alike_in(asked: &Json, words: &[Words]) -> Json {
        let (theme, is_dark) = theme_in(asked);
        let seen = seen_of(theme, is_dark);
        let pairs = alike(&seen, asked[2].as_str().expect("an eye")).into_iter().enumerate();
        let pairs: Vec<(&str, &str, Words)> = pairs
            .map(|(nth, (one, other))| (of(&seen, one), of(&seen, other), words[nth % words.len()]))
            .collect();
        let print = print_of(&alike_of(&pairs, theme, &seen));
        json!([pairs.len(), print[0], print[1]])
    }

    #[test]
    fn samples_are_what_the_script_makes_of_the_same_colors_and_words() {
        let said = said();
        let words: Vec<Words> = said.iter().map(words_in).collect();
        compare(GOLD, |tag, asked| match tag {
            "words" => said[usize::try_from(asked.as_u64().expect("a place")).expect("a place")].clone(),
            "samples" => {
                let samples = samples(asked, &words);
                let prints = samples.iter().flat_map(|(id, drawn)| {
                    let print = print_of(drawn);
                    [json!(id), print[0].clone(), print[1].clone()]
                });
                prints.collect()
            }
            "whole" => samples(asked, &words).into_iter().map(|(_, drawn)| drawn).collect(),
            "alike" => alike_in(asked, &words),
            "pairs" => {
                let pairs = [
                    ("#ff0000", "#00ff00", words[0]),
                    ("#123456", "#654321", words[2]),
                    ("#abcdef", "#fedcba", words[3]),
                ];
                json!(alike_of(&pairs, &THEMES[3], &seen_of(&THEMES[3], true)))
            }
            "none" => json!(alike_of(&[], &THEMES[3], &seen_of(&THEMES[3], false))),
            _ => panic!("nothing is known of {tag}"),
        });
    }
}
