//! A poster is whole whatever a theme is called and has drawn, and what is written on it can be read. And each is what
//! the script made of the same theme.

use super::look::{Room, look_of, name_fill};
use super::tunes::{Stage, shapes_of};
use super::words::wide_of;
use super::{Credits, Shape, drawn_window, poster};
use crate::making::chance::{Dice, dice, hash_of};
use crate::making::color::{Lch, color_of, colors_of, contrast, is_color};
use crate::making::js;
use crate::making::modes::plainly;
use crate::making::seen::seen_of;
use crate::making::theme::{Theme, plain, with_colors, with_style};
use glint_model::cut::Cut;
use glint_model::num::saturating_usize;
use serde_json::{Map, Value as Json, json};
use std::collections::HashSet;
use std::sync::LazyLock;

/// The themes that the script was asked with: some that each have something odd, some that people made, and many that
/// chance made of all that can be chosen.
pub(crate) static THEMES: LazyLock<Vec<Theme>> = LazyLock::new(|| {
    let lines = include_str!("../gold/poster_themes.txt").lines();
    lines.map(|line| serde_json::from_str(line).expect("a theme")).collect()
});

/// The theme and the side of it that a line of a list is about.
pub(crate) fn theme_in(asked: &Json) -> (&'static Theme, bool) {
    let at = usize::try_from(asked[0].as_u64().expect("a place")).expect("a place");
    (&THEMES[at], asked[1].as_bool().expect("a side"))
}

/// What stands for a long text: how long it is, and its number.
pub(crate) fn print_of(text: &str) -> Json {
    json!([js::length(text), hash_of(text)])
}

/// What a list says on the only line of it that has this tag.
pub(crate) fn said_in(gold: &str, tag: &str) -> Json {
    let mut lines = gold
        .lines()
        .filter_map(|line| line.strip_prefix(tag)?.strip_prefix('\t'));
    let (_, said) = lines.next().and_then(|line| line.split_once('\t')).expect(tag);
    serde_json::from_str(said).expect("JSON")
}

/// The words of a list, which [`said_in`] has found.
pub(crate) fn words_of(said: &Json) -> Vec<&str> {
    let words = said.as_array().expect("a list").iter();
    words.map(|word| word.as_str().expect("a word")).collect()
}

/// A text that chance puts together of `bits`: so many as it throws.
pub(crate) fn thrown(throws: &mut Dice, bits: &[&str], most: f64) -> String {
    let count = saturating_usize(throws.whole(1.0, most));
    (0..count).filter_map(|_| throws.one_of(bits)).copied().collect()
}

/// Goes through a list that the script wrote. On each line are a tag, what was asked for, and what came of it. All of
/// that has to be what `make` makes of the tag and of what was asked for.
pub(crate) fn compare(gold: &str, make: impl Fn(&str, &Json) -> Json) {
    let mut differing = Vec::new();
    let mut count = 0;
    for line in gold.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(tag), Some(asked), Some(script)) = (parts.next(), parts.next(), parts.next()) else {
            panic!("no line of a list: {line}");
        };
        let value = make(tag, &serde_json::from_str(asked).expect("JSON"));
        let here = plainly(&js::stringify(&js::tidy(value)));
        count += 1;
        if here != script {
            let both = here.bytes().zip(script.bytes());
            let at = both.take_while(|(one, other)| one == other).count();
            let near = |text: &str| -> String {
                let rest = text.get(at.saturating_sub(80)..).unwrap_or_default();
                rest.chars().take(240).collect()
            };
            let [here, script] = [here.as_str(), script].map(near);
            differing.push(format!(
                "{tag} {asked}, from {at} on:\n  {here}\n  {script} (the script)"
            ));
        }
    }
    assert!(count > 0, "nothing to compare with");
    let shown: Vec<&str> = differing.iter().take(12).map(String::as_str).collect();
    let far = differing.len();
    assert!(far == 0, "{far} of {count} lines differ\n{}", shown.join("\n"));
}

/// The words that are on the posters here beside the theme's own.
const WORDS: Credits = Credits {
    by: "by Ada",
    made: "Made in Glint",
};
const SHAPES: [Shape; 2] = [Shape::Wide, Shape::Tall];

fn drawn(theme: &Theme, shape: Shape, is_dark: bool) -> String {
    poster(theme, &seen_of(theme, is_dark), shape, WORDS)
}

/// A theme with these options.
fn styled<const COUNT: usize>(theme: &Theme, style: [(&str, Json); COUNT]) -> Theme {
    with_style(theme, style.map(|(key, value)| (key, Some(value))))
}

/// Every text on a poster: how large it is and what it says.
fn texts_of(svg: &str) -> Vec<(f64, &str)> {
    let texts = svg.split("<text ").skip(1);
    texts
        .map(|text| {
            let (says, rest) = text.split_once('>').expect("the end of a tag");
            let (_, size) = says.split_once(" font-size=\"").expect("a size");
            let (size, _) = size.split_once('"').expect("a size");
            let (said, _) = rest.split_once("</text>").expect("the end of a text");
            (size.parse().expect("a number"), said)
        })
        .collect()
}

/// The first `count` signs of `text`, if these are all what a color is written with.
fn color_at(text: &str) -> Option<&str> {
    text.get(..7).filter(|color| is_color(color))
}

/// Goes through all tags: each ends where it should, each name is there once, and each that is called is there.
fn check(svg: &str) {
    for odd in ["NaN", "undefined", "Infinity"] {
        assert!(!svg.contains(odd), "{odd}");
    }
    let mut open: Vec<&str> = Vec::new();
    let mut names = HashSet::new();
    let mut deepest = 0;
    for tag in svg.split('<').skip(1) {
        let (tag, _) = tag.split_once('>').expect("the end of a tag");
        if let Some(name) = tag.strip_prefix('/') {
            let last = open.pop().expect("a tag that is open");
            assert_eq!(last.split(' ').next(), Some(name));
        } else if !tag.ends_with('/') {
            open.push(tag);
        }
        if let Some((_, id)) = tag.split_once(" id=\"") {
            let (id, _) = id.split_once('"').expect("a name");
            assert!(names.insert(id), "{id} is there twice");
        }
        deepest = deepest.max(open.iter().filter(|one| one.contains("clip-path=")).count());
    }
    assert_eq!(open, Vec::<&str>::new());
    for begins in ["url(#", "href=\"#"] {
        for called in svg.split(begins).skip(1) {
            let name = called.split([')', '"']).next().expect("a name");
            assert!(names.contains(name), "{name}");
        }
    }
    // Some programs lose a part of what is within three.
    assert!(deepest <= 2);
}

#[test]
fn a_poster_has_its_size_is_the_same_each_time_and_leaves_the_theme_as_it_is() {
    let colors = [("window", "#04141f to #102a40 at 90"), ("accent", "#30c0d0")];
    let theme = with_colors(
        &plain("Tide"),
        true,
        colors.map(|(key, color)| (key, Some(color.to_owned()))),
    );
    let before = theme.clone();
    let begins = |shape: Shape, size: &str| {
        let svg = drawn(&theme, shape, true);
        let (first, _) = svg.split_once('>').expect("the end of a tag");
        assert!(first.starts_with("<svg ") && first.ends_with(size), "{first}");
        assert_eq!(svg, drawn(&theme, shape, true));
    };
    begins(Shape::Wide, r#"viewBox="0 0 1600 900" width="1600" height="900""#);
    begins(Shape::Tall, r#"viewBox="0 0 1080 1350" width="1080" height="1350""#);
    assert_eq!(theme, before);
}

/// The drawing of a moon in a color that no theme here has.
fn moon() -> Json {
    json!({ "moon": "<svg viewBox='0 0 9 9'><circle cx='4' cy='4' r='3' fill='#123456'/></svg>" })
}

#[test]
fn nothing_on_a_poster_lies_over_what_the_sidebar_keeps_clear_and_that_is_never_more_than_a_third_of_it() {
    let stuck = |size: u32, keeps_clear: bool| {
        let moon = json!([{
            "draw": "own:moon", "on": "sidebar", "at": "bottom", "x": 0, "y": 0, "size": size, "keepsClear": keeps_clear,
        }]);
        let theme = styled(&plain("Tide"), [("drawings", self::moon()), ("stickers", moon)]);
        drawn(&theme, Shape::Wide, false)
    };
    let shapes = |svg: &str| -> usize {
        let shapes = ["<path", "<rect", "<circle", "<line"];
        shapes.iter().map(|shape| svg.matches(shape).count()).sum()
    };
    assert!(shapes(&stuck(110, true)) < shapes(&stuck(110, false)));
    assert!(stuck(110, true).contains("#123456"));
    assert!(!stuck(900, true).contains("#123456"));
}

#[test]
fn settings_are_at_the_foot_of_the_sidebar_but_for_a_poster_that_has_its_folder_there() {
    let gear = "<svg viewBox='0 0 24 24'><circle cx='12' cy='12' r='9' fill='#654321'/></svg>";
    let theme = styled(
        &plain("Tide"),
        [("drawings", json!({ "place-settings": gear })), ("tabs", json!("top"))],
    );
    assert!(drawn_window(&theme, &seen_of(&theme, false)).contains("#654321"));
    assert!(drawn(&theme, Shape::Wide, false).contains("#654321"));
    assert!(!drawn(&theme, Shape::Tall, false).contains("#654321"));
}

#[test]
fn with_tabs_in_the_title_bar_the_sidebars_own_color_begins_under_the_rows_that_are_there() {
    let own = |tabs: &str| -> f64 {
        let dark = json!({ "sidebar": "#7a1040" });
        let theme = styled(&plain("Tide"), [("tabs", json!(tabs)), ("dark", dark)]);
        let svg = drawn(&theme, Shape::Wide, true);
        let (before, _) = svg.split_once(r##"" fill="#7a1040""##).expect(tabs);
        let (_, way) = before.rsplit_once(r#"<path d=""#).expect(tabs);
        let starts = way.split('M').skip(1).map(|part| {
            let (_, y) = part.split_once([' ', ',']).expect("a place");
            let y = y.split(|sign: char| !matches!(sign, '0'..='9' | '.' | '-')).next();
            y.and_then(|y| y.parse::<f64>().ok()).expect("a number")
        });
        starts.fold(f64::INFINITY, f64::min)
    };
    let (title, sidebar) = (own("title"), own("sidebar"));
    assert!(title > sidebar + 40.0, "{title} and {sidebar}");
}

#[test]
fn a_sticker_that_wants_more_room_than_there_is_isnt_on_a_poster() {
    let stuck = |room: u32| {
        let sticker = json!([{ "draw": "own:moon", "on": "window", "room": room }]);
        styled(&plain("Tide"), [("drawings", moon()), ("stickers", sticker)])
    };
    for shape in SHAPES {
        assert!(drawn(&stuck(0), shape, false).contains("#123456"));
        assert!(!drawn(&stuck(4000), shape, false).contains("#123456"));
    }
}

/// What a text on a poster says, without the signs that a drawing needs in it.
fn read(text: &str) -> String {
    let mut parts = text.split("&#");
    let mut said = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let (code, rest) = part.split_once(';').expect("the end of a sign");
        said.extend(char::from_u32(code.parse().expect("a number")));
        said.push_str(rest);
    }
    said
}

#[test]
fn any_name_is_there_from_its_first_letter_to_its_last_and_fits() {
    let names = [
        "Ink",
        "The Long Way Home Through The Snow",
        "Donaudampfschifffahrtsgesellschaft",
        "<b>&",
        "\u{642}\u{635}\u{631}",
        "\u{58a8}\u{97f5}",
        "\u{1f335} Mesa",
    ];
    for name in names {
        for (shape, wide) in SHAPES.into_iter().zip([1600.0, 1080.0]) {
            let svg = drawn(&plain(name), shape, false);
            check(&svg);
            let mut lines = texts_of(&svg);
            lines.retain(|(size, _)| *size > 40.0);
            let said: Vec<String> = lines.iter().map(|(_, text)| read(text)).collect();
            assert_eq!(said.join(" "), name);
            for line in said {
                let long = wide_of(&line, Some("Segoe UI"), 600.0) * lines[0].0;
                assert!(long <= wide - 120.0, "{name}, {shape:?}");
            }
        }
    }
}

#[test]
fn nobody_who_made_it_and_nothing_about_it_leave_no_words() {
    let theme = plain("Tide");
    let count = |by: &str| {
        let svg = poster(&theme, &seen_of(&theme, false), Shape::Wide, Credits { by, made: "" });
        texts_of(&svg).len()
    };
    assert_eq!(count("by Ada"), count("") + 1);
    assert_eq!(count(" "), count(""));
}

#[test]
fn a_themes_own_drawings_are_on_it_in_its_colors_and_only_what_is_a_shape_in_them() {
    let art = concat!(
        "<svg viewBox='0 0 48 48' onload='go()'><script>go()</script>",
        "<defs><clipPath id='a'><path d='M0 0h48v48z'/></clipPath></defs><g clip-path='url(#a)'>",
        "<rect id='mark' x='4' y='4' width='9' height='9' fill='#00ff00'/>",
        "<circle r='9' fill='@accent' style='x:url(https://a.b/c)'/><image href='https://a.b/c.png'/></g></svg>",
    );
    let names = ["scene", "pattern", "folder", "file", "place", "head", "cat"];
    let drawings: Map<String, Json> = names.iter().map(|name| ((*name).to_owned(), json!(art))).collect();
    let stickers = ["window", "head", "files", "top"].map(|on| json!({ "draw": "own:cat", "on": on, "turn": 9 }));
    let colored = with_colors(&plain("Zoo"), false, [("accent", Some("#aa1155".to_owned()))]);
    let theme = styled(
        &colored,
        [
            ("drawings", Json::Object(drawings)),
            ("stickers", json!(stickers)),
            ("emblem", json!("own:cat")),
            ("headCover", json!("scene")),
            ("pattern", json!("own")),
            ("scene", json!("own")),
        ],
    );
    for shape in SHAPES {
        let svg = drawn(&theme, shape, false);
        check(&svg);
        for other in ["<script", "<image", "onload", "style=", "a.b"] {
            assert!(!svg.contains(other), "{other}");
        }
        // The place for a sign is never seen itself.
        let mut rects = svg.split("<rect ").skip(1);
        assert!(rects.all(|rect| !rect.split('>').next().unwrap_or_default().contains("#00ff00")));
        for there in [r#" id="scene-"#, r#" id="tile-"#, r##"<circle r="9" fill="#aa1155"/>"##] {
            assert!(svg.contains(there), "{there}");
        }
    }
}

/// The colors at the foot of a poster that have their names on them: each with the color of its name.
fn chips_of(svg: &str) -> Vec<(&str, &str)> {
    let fill = |tag: &'_ str| -> Option<usize> { tag.rfind(" fill=\"#").map(|at| at + 7) };
    let pairs = svg.split("<rect ").skip(1).filter_map(|chip| {
        let (ground, text) = chip.split_once("/><text ")?;
        let (says, name) = text.split_once('>')?;
        color_at(name)?;
        let ground = color_at(ground.get(fill(ground)?..)?)?;
        Some((ground, color_at(says.get(fill(says)?..)?)?))
    });
    pairs.collect()
}

#[test]
fn the_name_and_the_names_of_the_colors_can_be_read_whatever_the_colors_are() {
    let stage = Stage {
        wide: 1600.0,
        high: 900.0,
        top: 340.0,
        foot: 812.0,
        words_right: 700.0,
        words_foot: 500.0,
        said: Room {
            x: 64.0,
            y: 380.0,
            wide: 300.0,
            high: 100.0,
        },
    };
    for seed in 1..=60_u32 {
        let mut throws = dice(f64::from(seed));
        let is_dark = seed % 2 > 0;
        let mut color = |from: f64, to: f64, most: f64| {
            let (l, c) = (throws.between(from, to), throws.between(0.0, most));
            let h = throws.between(0.0, 360.0);
            color_of(Lch { l, c, h })
        };
        let window = if is_dark {
            color(0.1, 0.3, 0.06)
        } else {
            color(0.85, 1.0, 0.06)
        };
        let accent = if seed % 3 > 0 {
            color(0.0, 1.0, 0.3)
        } else {
            format!("{} to {} at 90", color(0.0, 1.0, 0.3), color(0.0, 1.0, 0.3))
        };
        let colors = [("window", window), ("accent", accent), ("folder", color(0.0, 1.0, 0.3))];
        let colors = colors.map(|(key, color)| (key, Some(color)));
        let colored = with_colors(&plain(&format!("Any {seed}")), is_dark, colors);
        let corners = throws.one(&["square", "soft", "full"]);
        let scene = throws.one(&["none", "city", "sea"]);
        let theme = styled(&colored, [("corners", json!(corners)), ("scene", json!(scene))]);
        let svg = drawn(&theme, throws.one(&SHAPES), is_dark);
        check(&svg);
        let chips = chips_of(&svg);
        assert!(chips.len() >= 3);
        for (ground, ink) in chips {
            assert!(contrast(ground, ink) >= 4.45, "{ink} on {ground}, seed {seed}");
        }

        let look = look_of(&theme, &seen_of(&theme, is_dark));
        let shapes = shapes_of(&look, &stage);
        let inks = colors_of(&name_fill(&look));
        let all = [shapes, look.defs.all()].concat();
        let grounds: Vec<&str> = all
            .match_indices('#')
            .filter_map(|(at, _)| color_at(all.cut(at..)))
            .collect();
        assert_ne!(grounds, Vec::<&str>::new());
        for ground in grounds {
            for ink in &inks {
                assert!(contrast(ink, ground) >= 2.0, "{ink} on {ground}, seed {seed}");
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------- What the script made

/// Each part of a poster alone, in the order of the list.
mod parts {
    use super::{print_of, said_in, theme_in, words_of};
    use crate::making::js;
    use crate::making::poster::files::{bar_fill_of, files_of, toolbar_of};
    use crate::making::poster::folders::{folder, full_folder, toned};
    use crate::making::poster::ground::{ground_of, scene_of};
    use crate::making::poster::head::{Head, cased, head_of, weight_of};
    use crate::making::poster::icons::{emblem, page, place};
    use crate::making::poster::look::{Defs, Look, Room, look_of};
    use crate::making::poster::parts::{bar, mark_ink, marked, named, tab_beside, tab_in, window_round};
    use crate::making::poster::sidebar::sidebar_of;
    use crate::making::poster::signs::{Sign, THICK, sign};
    use crate::making::poster::stickers::{clear_in, out_of_head, stickers_on};
    use crate::making::poster::strip::strip_of;
    use crate::making::poster::tunes::{Stage, shapes_of};
    use crate::making::poster::window::{View, window_of};
    use crate::making::seen::seen_of;
    use crate::making::theme::{SIGNS, plain, with_style};
    use serde_json::{Value as Json, json};

    pub(super) const GOLD: &str = include_str!("../gold/poster_parts.txt");

    const fn room(x: f64, y: f64, wide: f64, high: f64) -> Room {
        Room { x, y, wide, high }
    }

    const SIDE: Room = room(0.0, 46.0, 206.0, 380.5);
    const FAR: Room = room(494.0, 142.0, 206.0, 210.0);
    const SHEET: Room = room(206.0, 79.0, 480.25, 400.0);
    const LOW: Room = room(8.0, 175.0, 420.0, 170.0);
    const WIDE: Stage = Stage {
        wide: 1600.0,
        high: 900.0,
        top: 340.5,
        foot: 812.0,
        words_right: 700.25,
        words_foot: 560.0,
        said: room(64.0, 330.0, 300.0, 100.0),
    };
    const TALL: Stage = Stage {
        wide: 1080.0,
        high: 1350.0,
        top: 600.0,
        foot: 1210.0,
        words_right: 1080.0,
        words_foot: 664.0,
        said: room(60.0, 500.0, 0.0, 0.0),
    };

    type Part = (&'static str, fn(&Look) -> String);

    fn pages(look: &Look) -> String {
        let kinds = [
            ("image", "blue", Sign::Image),
            ("code", "teal", Sign::Code),
            ("pdf", "red", Sign::Text),
            ("", "accent", Sign::Least),
        ];
        kinds
            .map(|(kind, key, mark)| page(look, 3.0, 4.0, 20.0, kind, key, mark))
            .concat()
    }

    fn places(look: &Look) -> String {
        let color = |key: &str| look.color(key);
        [
            place(look, 1.0, 2.0, 17.0, ("home", "orange", Sign::Home), color("sidebar")),
            place(look, 1.0, 2.0, 17.0, ("settings", "accent", Sign::Gear), color("sheet")),
            place(look, 1.0, 2.0, 24.0, ("", "red", Sign::Up), color("window")),
        ]
        .concat()
    }

    fn marks(look: &Look) -> String {
        let marks = ["sheet", "sidebar", "window"].map(|key| {
            let ground = look.color(key);
            [marked(look, "Rows", SHEET, ground, 6.0), mark_ink(look, ground)].concat()
        });
        marks.concat()
    }

    fn beside(look: &Look) -> String {
        let kept = [SIDE, FAR].map(|room| {
            let kept = clear_in(look, room);
            json!({ "top": js::num(kept.top), "foot": js::num(kept.foot) })
        });
        let stuck = stickers_on(look, "sidebar", SIDE, look.color("sidebar"), 1.0);
        [stuck, js::stringify(&json!(kept))].concat()
    }

    fn heads(look: &Look) -> String {
        let heads = [
            head_of(look, SHEET, [10.0, 0.0, 0.0, 0.0]),
            head_of(look, LOW, [0.0; 4]),
        ];
        heads
            .map(|Head { drawn, foot }| [drawn, js::text(foot)].concat())
            .concat()
    }

    fn windows(look: &Look, wide: f64, high: f64, free: f64, is_clear: bool) -> String {
        let view = View {
            wide,
            high,
            free,
            is_clear,
        };
        window_of(look, view)
    }

    fn ground(look: &Look) -> String {
        let scene = scene_of(look).map_or_else(|| "undefined".to_owned(), |scene| js::length(scene).to_string());
        [scene, ground_of(look, &WIDE)].concat()
    }

    const PARTS: [Part; 26] = [
        ("folder", |look| folder(look, 1.0, 2.0, 20.0)),
        ("folderLarge", |look| {
            [folder(look, 1.005, 2.0, 150.0), folder(look, 1.0, 2.0, 48.0)].concat()
        }),
        ("fullFolder", |look| full_folder(look, 14.0, 500.0, 330.0)),
        ("page", pages),
        ("place", places),
        ("emblem", |look| {
            [emblem(look, 15.0, 12.0, 22.0), emblem(look, 0.0, 0.0, 96.0)].concat()
        }),
        ("named", |look| named(look, 5.0, 6.0, "#123456")),
        ("tabs", |look| {
            let tab = tab_in(look, 8.0, 30.0, 172.0, "#123456");
            [tab, tab_beside(look, 8.0, 30.0, look.color("sidebar"))].concat()
        }),
        ("marked", marks),
        ("window", |look| {
            stickers_on(look, "window", room(0.0, 0.0, 700.0, 400.0), look.color("window"), 1.0)
        }),
        ("stuck", |look| {
            let sheet = look.color("sheet");
            [
                stickers_on(look, "files", SHEET, sheet, 1.0),
                stickers_on(look, "top", SHEET, sheet, 0.5),
            ]
            .concat()
        }),
        ("beside", beside),
        ("out", |look| {
            let head = look.color("head");
            [
                stickers_on(look, "head", LOW, head, 0.82),
                out_of_head(look, LOW, head, 0.82),
            ]
            .concat()
        }),
        ("head", heads),
        ("files", |look| files_of(look, SHEET, [10.0, 9.0, 8.0, 7.0])),
        ("few", |look| files_of(look, LOW, [0.0; 4])),
        ("toolbar", |look| {
            let bar = toolbar_of(look, Room { high: 54.0, ..SHEET }, [0.0, 0.0, 5.0, 6.0]);
            [bar_fill_of(look), &bar].concat()
        }),
        ("sidebar", |look| sidebar_of(look, SIDE, 418.5)),
        ("sidebarFar", |look| sidebar_of(look, FAR, 300.0)),
        ("glass", |look| windows(look, 1026.3, 410.0, 350.0, true)),
        ("small", |look| windows(look, 640.0, 300.0, 292.0, false)),
        ("shapes", |look| {
            [shapes_of(look, &WIDE), shapes_of(look, &TALL)].concat()
        }),
        ("ground", ground),
        ("groundTall", |look| ground_of(look, &TALL)),
        ("strip", |look| {
            strip_of(look, room(0.0, 812.0, 1600.0, 88.0), "Made in Glint")
        }),
        ("stripTall", |look| strip_of(look, room(0.0, 1210.0, 1080.0, 140.0), "")),
    ];

    fn sign_of(name: &str) -> Json {
        let mark = Sign::of(name).expect(name);
        json!([
            mark.strokes(),
            sign(mark, 10.005, 20.0, 15.0, "#123456", 1.0, THICK),
            sign(mark, 0.0, 0.0, 24.0, "#123456", 0.5, 3.0)
        ])
    }

    /// How these names are written where a theme says so of all its names.
    fn cased_as(head_case: &Json, names: &Json) -> Json {
        let theme = with_style(&plain("Tide"), [("headCase", Some(head_case.clone()))]);
        let look = look_of(&theme, &seen_of(&theme, false));
        words_of(names).iter().map(|name| cased(&look, name)).collect()
    }

    pub(super) fn made(tag: &str, asked: &Json) -> Json {
        if asked.is_array() {
            let (theme, is_dark) = theme_in(asked);
            let look = look_of(theme, &seen_of(theme, is_dark));
            if tag == "tones" {
                let mut all = vec![
                    json!(weight_of(&look)),
                    json!(cased(&look, "Zo\u{eb} Stra\u{df}e \u{1c5}")),
                    json!(window_round(&look)),
                ];
                all.extend(SIGNS.map(|key| json!(toned(&look, key))));
                return json!(all);
            }
            let prints = PARTS.iter().flat_map(|(_, part)| {
                let look = Look {
                    defs: Defs::default(),
                    ..look.clone()
                };
                let drawn = part(&look);
                let print = print_of(&[drawn, look.defs.all()].concat());
                [print[0].clone(), print[1].clone()]
            });
            return prints.collect();
        }
        match tag {
            "sign" => sign_of(asked.as_str().expect("a sign")),
            "bar" => json!([
                bar(1.0, 2.0, 3.0, "#123456", 1.0),
                bar(-1.0, 20.5, 60.0, "#123456", 0.42)
            ]),
            "names" => PARTS.iter().map(|(name, _)| *name).collect(),
            "called" => said_in(GOLD, "called"),
            "cased" => cased_as(asked, &said_in(GOLD, "called")),
            _ => panic!("nothing is known of {tag}"),
        }
    }
}

#[test]
fn each_part_of_a_poster_is_what_the_script_makes_of_the_same_theme() {
    compare(parts::GOLD, parts::made);
}

/// The words beside the theme's own that the list says for each of its lines.
fn credits(gold: &str) -> Vec<[String; 2]> {
    let lines = gold.lines().filter_map(|line| line.strip_prefix("words\t"));
    let words = lines.map(|line| line.split_once('\t').expect("words").1);
    words
        .map(|words| serde_json::from_str(words).expect("two texts"))
        .collect()
}

#[test]
fn whole_posters_and_windows_are_what_the_script_makes_of_the_same_themes() {
    let gold = include_str!("../gold/poster_whole.txt");
    let words = credits(gold);
    let credit = |at: usize| {
        let [by, made] = &words[at % words.len()];
        Credits { by, made }
    };
    compare(gold, |tag, asked| {
        if tag == "words" {
            return json!(words[usize::try_from(asked.as_u64().expect("a place")).expect("a place")]);
        }
        let (theme, is_dark) = theme_in(asked);
        let seen = seen_of(theme, is_dark);
        if tag == "shown" {
            let shape = asked[2].as_str().expect("a shape");
            return json!(match Shape::of(shape) {
                Some(shape) => poster(theme, &seen, shape, credit(0)),
                None => drawn_window(theme, &seen),
            });
        }
        let at = usize::try_from(asked[0].as_u64().expect("a place")).expect("a place");
        let words = credit(at + usize::from(is_dark));
        let drawn = [
            poster(theme, &seen, Shape::Wide, words),
            poster(theme, &seen, Shape::Tall, words),
            drawn_window(theme, &seen),
        ];
        let prints = drawn
            .iter()
            .flat_map(|svg| [json!(js::length(svg)), json!(hash_of(svg))]);
        prints.collect()
    });
}
