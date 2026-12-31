//! The tool with which an agent draws: it looks at the drawing as Glint does, puts it into the theme with what shows it,
//! and gives pictures of it.

use super::changing::too_many;
use super::schema::{flag, number, one_of, step, takes, text};
use crate::does;
use crate::making::agent::bench::{Bench, Sight};
use crate::making::agent::changes::{NAMED, UNDRAWN, with_drawing};
use crate::making::agent::drawing::{Checked, MOST_IN_ALL, checked, is_fixed, size_of};
use crate::making::agent::names::{GROUNDS, HALVES, Named, Use, is_name, named_by, names};
use crate::making::agent::said::{listed, together};
use crate::making::agent::stickers::{LAYERS, SPOTS, moves, numbers_of, sticker_in};
use crate::making::agent::values::{OWN, nearest};
use crate::making::agent::window::View;
use crate::making::drawn::dressed::Side;
use crate::making::js;
use crate::making::options::is_before;
use crate::making::record::Record;
use crate::making::shown::with_shown;
use crate::making::theme::{Theme, drawings_of, most_stickers, style_of, with_style};
use crate::sdk::agents::{Caller, Tool};
use glint_model::num::{nearest_f64, saturating_i64};
use glint_model::style::{Drawing, Drawings, ModeFilter, Parallax};
use serde_json::{Map, Value as Json, json};
use std::rc::Rc;

/// What a drawing with a name of its own can be for.
const FOR: [&str; 4] = ["sticker", "emblem", "folder_sign", "later"];

fn numeric(key: &str, description: &str) -> Json {
    let [least, most, usual] = numbers_of(key).unwrap_or_default();
    let description = format!("{description} Without it, {}.", js::text(usual));
    number(&description, saturating_i64(least), saturating_i64(most))
}

/// How each way to move goes, for who can't see it.
const MOVES: &str = "How it moves, slowly: \"still\" (without it), \"floats\" up and down, \"drifts\" to one side and back, \
     \"glows\": it turns pale and comes back, \"passes\" all the way across and in again at the other side";
/// The same of the others.
const MORE_MOVES: &str = ", \"swings\" to and fro round its `pivot` as a lantern, \"breathes\": it grows a little and comes back, \
     \"orbits\" round and round as a moon, \"bobs\" up and down and tilts as a boat";

/// What a sticker can say of how it moves, of the drawings that it shows one after another, and of the side that it is
/// there on.
fn motion() -> Vec<(&'static str, Json)> {
    let pivot = "For \"swings\": the point of it that stays where it is. \"top\" (without it) for what hangs, \"bottom\" \
         for grass and flags.";
    let parallax = "How far it goes with the pointer and with the files as they are scrolled, each from -100 to 100. \
         What is near goes farther (20 to 40) than what is far (5 to 10), and so a few layers have depth.";
    let frames = "More drawings, up to 8, that are shown after its own one by one: [\"own:cat-2\", \"own:cat-3\"]. All in \
         the same viewBox.";
    let far = Parallax::FIELDS
        .iter()
        .map(|key| (*key, number("Hundredths of the way.", -100, 100)));
    let mut parallax_of = takes(far, &[]);
    parallax_of["description"] = parallax.into();
    vec![
        ("speed", number("How fast it moves. Without it, 50.", 0, 100)),
        ("reach", number("How far it moves. Without it, 50.", 0, 100)),
        ("pivot", one_of(pivot, &SPOTS)),
        ("parallax", parallax_of),
        (
            "frames",
            json!({ "type": "array", "description": frames, "items": { "type": "string" }, "maxItems": 8 }),
        ),
        (
            "fps",
            number(
                "How many of its `frames` are shown in a second. Without it, none: it stays the first.",
                0,
                24,
            ),
        ),
        (
            "pingPong",
            flag("Whether it goes back through its `frames` from the last, and not on from the first again."),
        ),
        (
            "mode",
            one_of(
                "Whether it is there on both sides (without it), or on one alone.",
                &ModeFilter::ALL.iter().map(|mode| mode.slot()).collect::<Vec<_>>(),
            ),
        ),
    ]
}

/// Where a sticker is, as an agent can say it.
fn place() -> Json {
    let on = "How far to the front: \"window\" is behind everything, \"files\" on the sheet under the files (without it), \
         \"head\" on the header behind its words, \"breakout\" on it too and, where it is higher than that, out over its \
         top, \"sidebar\" on the sidebar behind its words, \"top\" over everything.";
    let ways = [MOVES, if is_before() { "" } else { MORE_MOVES }, "."].concat();
    let color = "What the drawing calls @color: \"#rrggbb\" or a name such as \"accent\" (without it), \"second\", \
         \"quiet\".";
    let at = "The corner, side or middle that it keeps to when the window gets another size.";
    let mirrors = "false for what has letters in it, so that it isn't turned round where one reads from the right.";
    let clear = "On the sidebar, at its top or its foot: true, and nothing is written over it.";
    let room = "How wide the part of the window that it is on has to be for it to be there at all.";
    let mut place = takes(
        vec![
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
            ("moves", one_of(&ways, &moves())),
            ("mirrors", flag(mirrors)),
            ("room", numeric("room", room)),
            ("keepsClear", flag(clear)),
        ]
        .into_iter()
        .chain(if is_before() { Vec::new() } else { motion() }),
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

/// The other names that a drawing has a use by.
const MORE_NAMES: &str = " Four more kinds of names have a use: \"folder-back\" and \"folder-front\" are the halves of a folder \
     that stands open in large tiles, \"ext-rs\" is the files whose names end in .rs, \"btn-min\", \"btn-max\" and \
     \"btn-close\" (0 0 14 14) are the window's own buttons, and a \"frame-card\", \"frame-selected\", \"frame-sheet\" and so \
     on (0 0 96 96) goes round that part of the window: the topic \"frames\" has how.";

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
                into: shown_as(name, read),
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
    let more = if is_before() { "" } else { MORE_NAMES };
    Tool::new("draw", [DRAW, more].concat(), Some(takes), does)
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
    let Named { base, used, .. } = named_by(name);
    let first = base.split('-').next().unwrap_or_default();
    let is_later = !is_before() && ["frame", "btn", "ext"].contains(&first) && base.contains('-');
    let is_use = GROUNDS.contains(&first) || ["folder", "file", "place"].contains(&first) || is_later;
    if !is_use || used != Use::Sticker {
        return Vec::new();
    }
    if first == Use::Ending.name() {
        let ending = "a drawing for the files of one ending is called \"ext-\" and that ending, such as \"ext-rs\": up to 16 \
             small letters and digits";
        return vec![ending.to_owned()];
    }
    let all = names();
    let of: Vec<&str> = all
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
fn shown_as(name: &str, svg: &str) -> Into {
    let (name, svg) = (name.to_owned(), svg.to_owned());
    Box::new(move |theme| with_shown(theme, &name, &svg))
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
    let others = drawings_of(theme).keys().map(|name| named_by(name).base);
    let names: Vec<String> = std::iter::once(base.to_owned()).chain(others).collect();
    let (sticker, refused) = sticker_in(&given, &names);
    let sticker = sticker.unwrap_or_default();
    let on = sticker.get("on").and_then(Json::as_str);
    let head = word("head");
    let size = sticker.get("size").and_then(Json::as_f64);
    let [.., usual] = numbers_of("size").unwrap_or_default();
    let is = format!("a sticker on the window, {} high", js::text(size.unwrap_or(usual)));
    let is_hidden = matches!(on, Some("head" | "breakout")) && matches!(head, Some("small" | "hidden"));
    match stickers.iter_mut().find(|one| is_drawn(one)) {
        Some(Json::Object(one)) => one.extend(sticker),
        _ => stickers.push(Json::Object(sticker)),
    }
    let why = if !refused.is_empty() {
        Some(listed("The place isn't one:", &refused))
    } else if stickers.len() > most_stickers() {
        Some(format!(
            "There can be {} stickers, and there are so many already.",
            most_stickers()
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
fn view_of(named: &Named) -> View {
    match named.used {
        Use::Folder | Use::File | Use::Ending => View::Tiles,
        Use::Frame if named.kind.as_deref() == Some("card") => View::Tiles,
        _ => View::Window,
    }
}

/// How many times as wide as high a drawing is to be, from which to which, and how to write that.
const fn shape_of(used: Use) -> Option<(f64, f64, &'static str)> {
    match used {
        Use::Scene => Some((1.3, 2.0, "0 0 1600 1000")),
        Use::Head => Some((14.0, 30.0, "0 0 2000 100")),
        Use::Folder | Use::File | Use::Ending | Use::Place => Some((0.9, 1.1, "0 0 48 48")),
        Use::Button => Some((0.9, 1.1, "0 0 14 14")),
        Use::Pattern | Use::Frame | Use::Sticker => None,
    }
}

/// What a drawing is called in a sentence.
const fn called(used: Use) -> &'static str {
    match used {
        Use::Ending => "file",
        Use::Button => "button of the window",
        _ => used.name(),
    }
}

/// What a frame needs before it is one: the place of its middle.
fn slice_of(svg: &str) -> Option<String> {
    let drawing = Drawing::read(svg).ok()?;
    drawing.slice().is_none().then(|| {
        let (wide, high) = drawing.sides();
        let third = |long: u16| long / 3;
        format!(
            "it says nothing of its middle, so all of it is drawn out over the part, corners too. Put <rect id='slice' \
             x='{}' y='{}' width='{}' height='{}'/> into it, which isn't drawn: what is outside of that at the corners \
             keeps its size, and only the edges between them are drawn out",
            third(wide),
            third(high),
            wide - 2 * third(wide),
            high - 2 * third(high)
        )
    })
}

/// The other half of the open folder that a drawing is a half of, where the theme hasn't got that.
fn other_half(theme: &Theme, base: &str) -> Option<String> {
    let [back, front] = HALVES.map(|(half, _)| half);
    let of = |one: &str, other: &str| Some([base.strip_suffix(one)?, other].concat());
    let other = of(back, front).or_else(|| of(front, back))?;
    let is_drawn = drawings_of(theme).keys().any(|name| Drawings::of_both(name) == other);
    (!is_drawn).then(|| format!("a folder stands open only once it has both halves: draw \"{other}\" too"))
}

/// Why a frame isn't seen in the window as the theme has that, and what shows it.
fn unseen(theme: &Theme, part: &str) -> Option<&'static str> {
    let style = style_of(theme);
    let is = |key: &str, words: &[&str]| {
        let said = style.get(key).and_then(Json::as_str);
        said.is_some_and(|said| words.contains(&said))
    };
    match part {
        "panel" | "button" => Some(
            "it goes round menus, dialogs and what is in them. The picture of the window has none of these open, so \
             judge it by the first picture",
        ),
        "sheet" if is("sheet", &["open"]) => Some(
            "the files lie right on the window, so there is no sheet that it could go round: `sheet` \"card\" has one",
        ),
        "head" if is("head", &["small", "hidden"]) => {
            Some("the header is a line, which has no frame: `head` \"regular\" or larger has room for one")
        }
        "bar" if is("barShape", &["flat"]) => {
            Some("a flat toolbar has no edge that it could go round: `barShape` \"floating\" or \"strip\" has one")
        }
        "field" if is("address", &["line", "plain"]) => {
            Some("the address is no box, so that has no frame: `address` \"box\" or \"pill\" has one")
        }
        _ => None,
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
            called(named.used)
        )
    });
    let part = named.kind.as_deref().filter(|_| named.used == Use::Frame);
    let slice = part.and_then(|_| slice_of(svg));
    let hidden = part.and_then(|part| unseen(theme, part)).map(str::to_owned);
    let half = (named.used == Use::Folder)
        .then(|| other_half(theme, &named.base))
        .flatten();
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
    [shape, slice, half, hidden, own, large].into_iter().flatten().collect()
}
