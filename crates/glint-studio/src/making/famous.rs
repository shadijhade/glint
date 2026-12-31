//! Palettes that people know by heart, for the light and the dark, in the very colors that their makers have written
//! down: Nord by Sven Greb, Dracula by Zeno Rocha, Gruvbox by Pavel Pertsev, Solarized by Ethan Schoonover,
//! Catppuccin and Rosé Pine by their communities, Everforest by Sainnhe Park, One Dark by the makers of Atom,
//! Kanagawa by Tommaso Laurenzi, Tokyo Night by enkia, Night Owl by Sarah Drasner, and Ayu by Ike Ku.

use super::check::read_on;
use super::letters;
use super::modes::{of, repainted, sides_of, whole_of, with_scene};
use super::theme::{Palette, SIGNS, Theme, palette_of};
use std::sync::LazyLock;

/// One of them.
#[derive(Debug, Clone, PartialEq)]
pub struct Famous {
    /// What people know it as.
    pub name: &'static str,
    /// Its colors for the light.
    pub light: Palette,
    /// Its colors for the dark.
    pub dark: Palette,
}

/// What the first colors of a side are for. Those after them are for [`SIGNS`].
const WINDOW: [&str; 8] = ["window", "sheet", "panel", "line", "text", "quiet", "accent", "folder"];

fn side(window: &str, signs: &str) -> Palette {
    let colors = window.split(' ').chain(signs.split(' '));
    WINDOW
        .into_iter()
        .chain(SIGNS)
        .zip(colors)
        .map(|(key, color)| (key, color.to_owned()))
        .collect()
}

/// All of them.
pub static FAMOUS: LazyLock<Vec<Famous>> = LazyLock::new(|| {
    vec![
        Famous {
            name: "Nord",
            light: side(
                "#e5e9f0 #eceff4 #eceff4 #d8dee9 #2e3440 #4c566a #5e81ac #81a1c1",
                "#bf616a #d08770 #ebcb8b #a3be8c #8fbcbb #5e81ac #b48ead #b48ead",
            ),
            dark: side(
                "#3b4252 #2e3440 #3b4252 #4c566a #eceff4 #d8dee9 #88c0d0 #81a1c1",
                "#bf616a #d08770 #ebcb8b #a3be8c #8fbcbb #81a1c1 #b48ead #b48ead",
            ),
        },
        Famous {
            name: "Dracula",
            light: side(
                "#ece9df #fffbeb #fffbeb #dedccf #1f1f1f #6c664b #a3144d #644ac9",
                "#cb3a2a #a34d14 #846e15 #14710a #036a96 #036a96 #644ac9 #a3144d",
            ),
            dark: side(
                "#21222c #282a36 #343746 #44475a #f8f8f2 #6272a4 #ff79c6 #bd93f9",
                "#ff5555 #ffb86c #f1fa8c #50fa7b #8be9fd #6272a4 #bd93f9 #ff79c6",
            ),
        },
        Famous {
            name: "Catppuccin",
            light: side(
                "#e6e9ef #eff1f5 #eff1f5 #ccd0da #4c4f69 #5c5f77 #8839ef #1e66f5",
                "#d20f39 #fe640b #df8e1d #40a02b #179299 #1e66f5 #8839ef #ea76cb",
            ),
            dark: side(
                "#181825 #1e1e2e #313244 #45475a #cdd6f4 #a6adc8 #cba6f7 #89b4fa",
                "#f38ba8 #fab387 #f9e2af #a6e3a1 #94e2d5 #89b4fa #cba6f7 #f5c2e7",
            ),
        },
        Famous {
            name: "Gruvbox",
            light: side(
                "#f2e5bc #fbf1c7 #f9f5d7 #d5c4a1 #3c3836 #665c54 #af3a03 #d79921",
                "#9d0006 #af3a03 #b57614 #79740e #427b58 #076678 #8f3f71 #8f3f71",
            ),
            dark: side(
                "#1d2021 #282828 #3c3836 #504945 #ebdbb2 #a89984 #fe8019 #fabd2f",
                "#fb4934 #fe8019 #fabd2f #b8bb26 #8ec07c #83a598 #d3869b #d3869b",
            ),
        },
        Famous {
            name: "Tokyo Night",
            light: side(
                "#d6d8df #e6e7ed #e6e7ed #c1c2c7 #343b58 #6c6e75 #7b43ba #2959aa",
                "#8c4351 #965027 #8f5e15 #385f0d #33635c #2959aa #7b43ba #8c4351",
            ),
            dark: side(
                "#16161e #1a1b26 #24283b #24283b #c0caf5 #787c99 #bb9af7 #7aa2f7",
                "#f7768e #ff9e64 #e0af68 #9ece6a #73daca #7aa2f7 #bb9af7 #f7768e",
            ),
        },
        Famous {
            name: "Solarized",
            light: side(
                "#eee8d5 #fdf6e3 #fdf6e3 #eee8d5 #073642 #586e75 #268bd2 #b58900",
                "#dc322f #cb4b16 #b58900 #859900 #2aa198 #268bd2 #6c71c4 #d33682",
            ),
            dark: side(
                "#073642 #002b36 #073642 #073642 #eee8d5 #93a1a1 #268bd2 #b58900",
                "#dc322f #cb4b16 #b58900 #859900 #2aa198 #268bd2 #6c71c4 #d33682",
            ),
        },
        Famous {
            name: "Rosé Pine",
            light: side(
                "#faf4ed #fffaf3 #f2e9e1 #dfdad9 #464261 #797593 #d7827e #907aa9",
                "#b4637a #ea9d34 #ea9d34 #286983 #56949f #56949f #907aa9 #d7827e",
            ),
            dark: side(
                "#191724 #1f1d2e #26233a #403d52 #e0def4 #908caa #ebbcba #c4a7e7",
                "#eb6f92 #f6c177 #f6c177 #31748f #9ccfd8 #9ccfd8 #c4a7e7 #ebbcba",
            ),
        },
        Famous {
            name: "Everforest",
            light: side(
                "#efebd4 #fdf6e3 #f4f0d9 #e0dcc7 #5c6a72 #829181 #8da101 #35a77c",
                "#f85552 #f57d26 #dfa000 #8da101 #35a77c #3a94c5 #df69ba #df69ba",
            ),
            dark: side(
                "#232a2e #2d353b #343f44 #475258 #d3c6aa #9da9a0 #a7c080 #83c092",
                "#e67e80 #e69875 #dbbc7f #a7c080 #83c092 #7fbbb3 #d699b6 #d699b6",
            ),
        },
        Famous {
            name: "One Dark",
            light: side(
                "#eaeaeb #fafafa #fafafa #dbdbdc #383a42 #696c77 #4078f2 #c18401",
                "#e45649 #986801 #c18401 #50a14f #0184bc #4078f2 #a626a4 #ca1243",
            ),
            dark: side(
                "#21252b #282c34 #2c313a #3e4451 #d7dae0 #abb2bf #61afef #e5c07b",
                "#e06c75 #d19a66 #e5c07b #98c379 #56b6c2 #61afef #c678dd #e06c75",
            ),
        },
        Famous {
            name: "Kanagawa",
            light: side(
                "#e5ddb0 #f2ecbc #f2ecbc #d5cea3 #545464 #716e61 #4d699b #de9800",
                "#c84053 #cc6d00 #de9800 #6f894e #4e8ca2 #4d699b #624c83 #b35b79",
            ),
            dark: side(
                "#16161d #1f1f28 #2a2a37 #363646 #dcd7ba #c8c093 #7e9cd8 #e6c384",
                "#e46876 #ffa066 #e6c384 #98bb6c #7aa89f #7e9cd8 #957fb8 #d27e99",
            ),
        },
        Famous {
            name: "Night Owl",
            light: side(
                "#f0f0f0 #fbfbfb #fbfbfb #d9d9d9 #403f53 #5f7e97 #2aa298 #4876d6",
                "#de3d3b #c96765 #e0af02 #08916a #0c969b #4876d6 #994cc3 #d6438a",
            ),
            dark: side(
                "#01111d #011627 #0b2942 #122d42 #d6deeb #89a4bb #7fdbca #82aaff",
                "#ef5350 #f78c6c #ecc48d #c5e478 #7fdbca #82aaff #c792ea #ff5874",
            ),
        },
        Famous {
            name: "Ayu",
            light: side(
                "#f8f9fa #fcfcfc #fcfcfc #e7eaed #5c6166 #828e9f #f29718 #55b4d4",
                "#f07171 #fa8532 #eba400 #86b300 #4cbf99 #22a4e6 #a37acc #f2a191",
            ),
            dark: side(
                "#0d1017 #10141c #161a24 #1b1f29 #bfbdb6 #5a6673 #e6b450 #59c2ff",
                "#f07178 #ff8f40 #ffb454 #aad94c #95e6cb #59c2ff #d2a6ff #f29668",
            ),
        },
    ]
});

/// `theme` in the colors of a palette, for the light and the dark. What can't be read on the grounds that the
/// theme's files lie on gets as much lighter or darker as it takes.
#[must_use]
pub fn in_famous(theme: &Theme, colors: &Famous) -> Theme {
    let mut made = theme.clone();
    made.shift_remove("mode");
    for is_dark in [false, true] {
        let side = if is_dark { &colors.dark } else { &colors.light };
        made = read_on(&repainted(&made, is_dark, side), is_dark);
    }
    // One that was for one side alone may have a picture that was drawn for that.
    match sides_of(theme) {
        &[good] => {
            let whole = whole_of(&palette_of(theme, good), good);
            with_scene(&made, !good, good, of(&whole, "window"))
        }
        _ => made,
    }
}

/// `text` as names are compared: small letters without marks, and one space round each word.
fn folded(text: &str) -> String {
    let small = letters::unmarked(text).to_lowercase();
    let mut words = vec![String::new()];
    let mut is_between = false;
    for letter in small.chars() {
        if letters::is_letter(letter) || letters::is_number(letter) {
            if is_between {
                words.push(String::new());
            }
            if let Some(word) = words.last_mut() {
                word.push(letter);
            }
            is_between = false;
        } else {
            is_between = true;
        }
    }
    if is_between {
        words.push(String::new());
    }
    format!(" {} ", words.join(" "))
}

/// The palette that `words` name: "a harbor in Tokyo Night".
#[must_use]
pub fn famous_in(words: &str) -> Option<&'static Famous> {
    let said = folded(words);
    FAMOUS.iter().find(|famous| said.contains(&folded(famous.name)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::chance::hash_of;
    use crate::making::check::faults;
    use crate::making::color::distance;
    use crate::making::js;
    use crate::making::modes::plainly;
    use crate::making::theme::plain;
    use serde_json::{Value as Json, json};

    #[test]
    fn its_grounds_and_its_words_are_the_ones_that_people_know_and_all_of_it_can_be_read() {
        for colors in FAMOUS.iter() {
            let theme = in_famous(&plain(""), colors);
            for is_dark in [false, true] {
                let had = if is_dark { &colors.dark } else { &colors.light };
                let has = palette_of(&theme, is_dark);
                for key in ["window", "sheet", "panel", "text"] {
                    assert_eq!(has.get(key), had.get(key), "{key} of {}", colors.name);
                }
                for (key, color) in had.iter() {
                    let now = of(&has, key);
                    assert!(
                        distance(now, color) < 0.12,
                        "{key} of {}: {color} is {now}",
                        colors.name
                    );
                }
                assert!(faults(&whole_of(&has, is_dark), "sheet").is_empty(), "{}", colors.name);
            }
        }
    }

    #[test]
    fn words_name_a_palette_only_by_its_whole_name() {
        let nord = FAMOUS.iter().find(|one| one.name == "Nord");
        assert!(nord.is_some());
        assert_eq!(famous_in("a harbor in nord"), nord);
        assert_eq!(
            famous_in("Rose-Pine, with rain").map(|famous| famous.name),
            Some("Rosé Pine")
        );
        assert_eq!(famous_in("Nordsee"), None);
        assert_eq!(famous_in(""), None);
    }

    #[test]
    fn a_theme_gets_the_colors_that_one_knows_as_the_script_gives_them() {
        let gold = include_str!("gold/basex_famous.txt").replace("\r\n", "\n");
        let (mut theme, mut count) = (Theme::new(), 0);
        for (nth, line) in gold.trim_end_matches('\n').split('\n').enumerate() {
            let parts: Vec<&str> = line.split('\t').collect();
            let (tag, gold) = (parts[0], parts[parts.len() - 1]);
            let (what, asked) = tag.split_once(' ').unwrap_or((tag, ""));
            let at = format!("line {}: {tag}", nth + 1);
            let colors = || &FAMOUS[asked.parse::<usize>().expect("a place")];
            match what {
                "famous" => {
                    let Famous { name, light, dark } = colors();
                    let made = json!({ "name": name, "light": light.to_json(), "dark": dark.to_json() });
                    assert_eq!(plainly(&js::stringify(&made)), gold, "{at}");
                    count += 1;
                }
                "theme" => theme = serde_json::from_str(gold).expect("a theme"),
                "in" | "print" => {
                    let made = js::stringify(&Json::Object(in_famous(&theme, colors())));
                    let print = format!("{} {}", hash_of(&made), js::length(&made));
                    assert_eq!(if what == "in" { plainly(&made) } else { print }, gold, "{at}");
                }
                "words" => {
                    let asked: Vec<String> = serde_json::from_str(parts[1]).expect("words");
                    let named = famous_in(&asked[0]).map(|famous| famous.name);
                    assert_eq!(plainly(&js::stringify(&json!([named]))), gold, "{at}: {}", parts[1]);
                }
                other => panic!("no such line: {other}"),
            }
        }
        assert_eq!(count, FAMOUS.len());
    }
}
