//! The tool with which an agent draws: it looks at the drawing as Glint does, puts it into the theme with what shows it,
//! and gives pictures of it.

use super::changing::too_many;
use super::schema::{flag, number, one_of, step, takes, text};
use crate::does;
use crate::making::agent::bench::{Bench, Sight};
use crate::making::agent::changes::{NAMED, UNDRAWN, with_drawing};
use crate::making::agent::drawing::{Checked, MOST_IN_ALL, checked, is_fixed, size_of};
use crate::making::agent::names::{GROUNDS, NAMES, Named, Use, is_name, named_by};
use crate::making::agent::said::{listed, together};
use crate::making::agent::stickers::{LAYERS, MOST_STICKERS, MOVES, NUMBERS, SPOTS, sticker_in};
use crate::making::agent::values::{OWN, nearest};
use crate::making::agent::window::View;
use crate::making::drawn::dressed::{Side, dressed};
use crate::making::drawn::maker::Use as Ground;
use crate::making::js;
use crate::making::record::Record;
use crate::making::theme::{Theme, drawings_of, style_of, with_style};
use crate::sdk::agents::{Caller, Tool};
use glint_model::num::{nearest_f64, saturating_i64};
use serde_json::{Map, Value as Json};
use std::rc::Rc;

/// What a drawing with a name of its own can be for.
const FOR: [&str; 4] = ["sticker", "emblem", "folder_sign", "later"];

/// The least, the most and the usual of a sticker's number.
fn numbers_of(key: &str) -> [f64; 3] {
    let found = NUMBERS.iter().find(|(name, _)| *name == key);
    found.map_or([0.0; 3], |(_, numbers)| *numbers)
}

fn numeric(key: &str, description: &str) -> Json {
    let [least, most, usual] = numbers_of(key);
    let description = format!("{description} Without it, {}.", js::text(usual));
    number(&description, saturating_i64(least), saturating_i64(most))
}

/// Where a sticker is, as an agent can say it.
fn place() -> Json {
    let on = "How far to the front: \"window\" is behind everything, \"files\" on the sheet under the files (without it), \
         \"head\" on the header behind its words, \"breakout\" on it too and, where it is higher than that, out over its \
         top, \"sidebar\" on the sidebar behind its words, \"top\" over everything.";
    let moves = "How it moves, slowly: \"still\" (without it), \"floats\" up and down, \"drifts\" to one side and back, \
         \"glows\": it turns pale and comes back, \"passes\" all the way across and in again at the other side.";
    let color = "What the drawing calls @color: \"#rrggbb\" or a name such as \"accent\" (without it), \"second\", \
         \"quiet\".";
    let at = "The corner, side or middle that it keeps to when the window gets another size.";
    let mirrors = "false for what has letters in it, so that it isn't turned round where one reads from the right.";
    let clear = "On the sidebar, at its top or its foot: true, and nothing is written over it.";
    let room = "How wide the part of the window that it is on has to be for it to be there at all.";
    let mut place = takes(
        [
            ("at", one_of(at, &SPOTS)),
            ("on", one_of(on, &LAYERS)),
            (
                "x",
                numeric("x", "Pixels from there into the window. Less than 0 is over the edge."),
            ),
            ("y", numeric("y", "Pixels from there into the window.")),
            ("size", numeric("size", "Pixels that it is high.")),
            ("turn", numeric("turn", "Degrees round the clock.")),
            ("flip", flag("Whether it looks the other way.")),
            ("color", text(color)),
            ("strength", numeric("strength", "How plain it is.")),
            ("moves", one_of(moves, &MOVES)),
            ("mirrors", flag(mirrors)),
            ("room", numeric("room", room)),
            ("keepsClear", flag(clear)),
        ],
        &[],
    );
    place["description"] = "Where a sticker is. Without it, a new one is 120 high in the lower right corner.".into();
    place
}

const DRAW: &str = "Puts one drawing of yours into the theme and shows it: an SVG that you write. Its name says what it \
     is for. \"scene\" is behind the whole window (viewBox 0 0 1600 1000), \"head\" behind the header (0 0 2000 100, what \
     counts in its right half), \"pattern\" a tile that repeats without a seam. \"folder\", \"file\" and \"place\" \
     (0 0 48 48) take the place of all icons of that kind, and \"folder-music\", \"file-image\", \"place-home\" and so on \
     of one kind alone. Any other name, such as \"moon\", is a sticker or a sign. \"-light\" or \"-dark\" behind any name \
     is for that side alone. The options that show it are set for you, and the same name again takes its place. Read \
     `read_guide` \"drawing\" before your first one, and \"icons\" before folders and files. Only shapes are taken: no \
     text, image, filter, pattern element or style sheet. Colors are #rrggbb or, better, @ and the name of one of the \
     theme's (@accent, @accent-40, @window, @folder …), so that it goes with both sides. The answer has pictures: the \
     drawing alone on both sides, and the window with it. For many small ones at once, give them to `change_theme` as \
     `drawings` and look at them with `see` \"icons\".";

/// `draw`.
#[must_use]
pub fn drawing(bench: &Rc<Bench>) -> Tool {
    let written = "The whole drawing, from <svg viewBox='…'> to </svg>, up to 64 KB. Write its attributes with ' and not \
         \".";
    let used = "Only for a name of its own: \"sticker\" (without it), \"emblem\" for the small sign in the title bar, \
         \"folder_sign\" for the sign on every folder, \"later\" to use it yourself in `change_theme`.";
    let takes = takes(
        [
            (
                "name",
                text("What it is for, or a name of its own: small letters, digits and \"-\"."),
            ),
            ("svg", text(written)),
            ("step", step()),
            ("for", one_of(used, &FOR)),
            ("place", place()),
        ],
        &["name", "svg", "step"],
    );
    let does = does!([bench] |given: Json, _caller: Caller| {
        let word = |key: &str| given.get(key).and_then(Json::as_str);
        let name = word("name").unwrap_or_default();
        let Checked { svg, wrong, notes } = checked(word("svg").unwrap_or_default());
        let why = [wrong_in(name), wrong].concat();
        if !why.is_empty() {
            let title = format!("“{name}” isn't drawn, and the theme is as it was. Mend this:");
            return Ok(listed(&title, &why).into());
        }
        let read = bench.drawn(&Record::new().with(name, svg)).await;
        let Some(read) = read.get(name).filter(|read| !read.is_empty()) else {
            return Ok(format!("“{name}” isn't drawn, and the theme is as it was: {UNDRAWN}.").into());
        };
        let named = named_by(name);
        let used = word("for");
        let theme = bench.work().theme();
        let put = if named.used == Use::Sticker {
            let place = given.get("place").and_then(Json::as_object);
            stuck(&theme, name, &named.base, read, used, place)
        } else {
            Put {
                refused: None,
                is: "in the theme and seen".to_owned(),
                into: shown_as(name, &named, read),
            }
        };
        if let Some(many) = too_many(&(put.into)(&theme)).or(put.refused) {
            return Ok(many.into());
        }
        let is_other = bench.change(word("step").unwrap_or_default(), Box::new(put.into), None).await?;
        let side = named.side.and_then(Side::of).unwrap_or_else(|| bench.side());
        let is_head = named.used == Use::Head;
        let is_later = named.used == Use::Sticker && used == Some("later");
        let window = (!is_later).then(|| Sight::Window(side, view_of(&named)));
        let narrow = is_head.then_some(Sight::Window(side, View::Narrow));
        let sights: Vec<Sight> = window.into_iter().chain(narrow).collect();
        let is_so = if is_other {
            format!("“{name}” is {}.", put.is)
        } else {
            "That drawing was there already.".to_owned()
        };
        let known = [notes, hints(&bench.work().theme(), name, &named, read)].concat();
        let sees = format!(
            "The first picture is the drawing alone, on the {} side{}{}",
            named.side.unwrap_or("light and on the dark"),
            if sights.is_empty() { "." } else { ", and the next one the window with it." },
            if is_head { NARROW } else { "" }
        );
        let text = together(&[&is_so, &listed("Good to know:", &known), &sees]);
        let all: Vec<Sight> = std::iter::once(Sight::Drawing(name.to_owned())).chain(sights).collect();
        Ok(bench.shows(&text, &all).await)
    });
    Tool::new("draw", DRAW, Some(takes), does)
}

/// What to look for in the last picture of a header.
const NARROW: &str = " The last one is the header with a preview beside the files, where it is only 480 pixels wide and the \
     words stand right beside what counts. Can they still be read at once, with no line or bright spot running through \
     them?";

/// What is wrong with a name.
fn wrong_in(name: &str) -> Vec<String> {
    if !is_name(name) {
        return vec![NAMED.to_owned()];
    }
    let base = named_by(name).base;
    let first = base.split('-').next().unwrap_or_default();
    let is_use = GROUNDS.contains(&first) || ["folder", "file", "place"].contains(&first);
    if !is_use || NAMES.contains(&base) {
        return Vec::new();
    }
    let of: Vec<&str> = NAMES
        .iter()
        .map(String::as_str)
        .filter(|one| one.starts_with(first))
        .collect();
    let near = nearest(&base, &of).unwrap_or(first);
    vec![format!(
        "there is no kind \"{base}\", the nearest is \"{near}\". There are {}",
        of.join(", ")
    )]
}

/// What makes a theme of another one, as often as one likes.
type Into = Box<dyn Fn(&Theme) -> Theme>;

/// What becomes of a drawing: where it is, or why it can't be there.
struct Put {
    into: Into,
    is: String,
    refused: Option<String>,
}

/// Puts a drawing that has a use by its name into a theme, with what shows it.
fn shown_as(name: &str, named: &Named, svg: &str) -> Into {
    let (name, svg) = (name.to_owned(), svg.to_owned());
    let side = named.side.and_then(Side::of);
    match Ground::of(named.used.name()) {
        Some(ground) => Box::new(move |theme| dressed(theme, ground, &svg, side)),
        None => Box::new(move |theme| with_drawing(theme, &name, Some(&svg))),
    }
}

/// Puts a drawing with a name of its own into `theme`, for what it is `used`.
fn stuck(
    theme: &Theme,
    name: &str,
    base: &str,
    svg: &str,
    used: Option<&str>,
    place: Option<&Map<String, Json>>,
) -> Put {
    let draw = format!("{OWN}{base}");
    let style = style_of(theme);
    let word = |key: &str| style.get(key).and_then(Json::as_str);
    let mut stickers = match style.get("stickers") {
        Some(Json::Array(stickers)) => stickers.clone(),
        _ => Vec::new(),
    };
    let is_drawn = |sticker: &Json| sticker.get("draw").and_then(Json::as_str) == Some(&draw);
    let marks = [word("emblem"), word("folderSign")];
    let is_shown = marks.contains(&Some(&draw)) || stickers.iter().any(is_drawn);
    let drawn = {
        let (name, svg) = (name.to_owned(), svg.to_owned());
        move |theme: &Theme| with_drawing(theme, &name, Some(&svg))
    };
    // The drawing with one option of the style that shows it.
    let with = |key: &'static str, value: Json, is: &str| Put {
        into: {
            let drawn = drawn.clone();
            Box::new(move |theme| with_style(&drawn(theme), [(key, Some(value.clone()))]))
        },
        is: is.to_owned(),
        refused: None,
    };
    match used {
        Some("emblem") => return with("emblem", Json::from(draw), "in the title bar"),
        Some("folder_sign") => return with("folderSign", Json::from(draw), "on every folder"),
        _ => {}
    }
    if used == Some("later") || (is_shown && used.is_none() && place.is_none()) {
        return Put {
            into: Box::new(drawn),
            is: if is_shown {
                "changed, where it was before".to_owned()
            } else {
                format!("there, to be used as \"{draw}\"")
            },
            refused: None,
        };
    }
    let mut given = place.cloned().unwrap_or_default();
    given.insert("draw".into(), Json::from(draw.as_str()));
    let (sticker, refused) = sticker_in(&given, &[base.to_owned()]);
    let sticker = sticker.unwrap_or_default();
    let on = sticker.get("on").and_then(Json::as_str);
    let head = word("head");
    let size = sticker.get("size").and_then(Json::as_f64);
    let [.., usual] = numbers_of("size");
    let is = format!("a sticker on the window, {} high", js::text(size.unwrap_or(usual)));
    let is_hidden = matches!(on, Some("head" | "breakout")) && matches!(head, Some("small" | "hidden"));
    match stickers.iter_mut().find(|one| is_drawn(one)) {
        Some(Json::Object(one)) => one.extend(sticker),
        _ => stickers.push(Json::Object(sticker)),
    }
    let why = if !refused.is_empty() {
        Some(listed("The place isn't one:", &refused))
    } else if stickers.len() > MOST_STICKERS {
        Some(format!(
            "There can be {MOST_STICKERS} stickers, and there are so many already."
        ))
    } else {
        let hides = "The header is a line, and has no room for it: set `head` to \"regular\" or larger first.";
        is_hidden.then(|| hides.to_owned())
    };
    Put {
        refused: why,
        ..with("stickers", Json::Array(stickers), &is)
    }
}

/// What to look at: large folders and files are seen as tiles, and all else in a window as it is mostly.
const fn view_of(named: &Named) -> View {
    match named.used {
        Use::Folder | Use::File => View::Tiles,
        _ => View::Window,
    }
}

/// How many times as wide as high a drawing is to be, from which to which, and how to write that.
const fn shape_of(used: Use) -> Option<(f64, f64, &'static str)> {
    match used {
        Use::Scene => Some((1.3, 2.0, "0 0 1600 1000")),
        Use::Head => Some((14.0, 30.0, "0 0 2000 100")),
        Use::Folder | Use::File | Use::Place => Some((0.9, 1.1, "0 0 48 48")),
        Use::Pattern | Use::Sticker => None,
    }
}

fn hints(theme: &Theme, name: &str, named: &Named, svg: &str) -> Vec<String> {
    let [wide, high] = size_of(svg);
    let shape = shape_of(named.used).filter(|(least, most, _)| wide / high < *least || wide / high > *most);
    let shape = shape.map(|(_, _, box_of)| {
        format!(
            "it is {} by {}, and a {} is best with viewBox '{box_of}': else much of it is cut off or empty",
            js::text(wide),
            js::text(high),
            named.used.name()
        )
    });
    let is_own = named.used != Use::Sticker && named.side.is_none() && is_fixed(svg);
    let own = is_own.then(|| {
        format!(
            "all its colors are its own, so it looks the same in the light and in the dark. Name colors of the theme in \
             it, such as @accent or @window, or draw \"{name}-dark\" too"
        )
    });
    let bytes: usize = drawings_of(theme).values().filter_map(Json::as_str).map(str::len).sum();
    let large = (bytes > MOST_IN_ALL).then(|| {
        format!(
            "all drawings are {} KB together, and a theme can't have more than 512 KB: simplify the largest",
            js::text(js::round(nearest_f64(bytes) / 1024.0))
        )
    });
    [shape, own, large].into_iter().flatten().collect()
}
