//! A theme's own drawings on a poster: only the shapes in them, in the theme's colors, drawn once and used in any size.

use super::look::{Look, Room, lined, n};
use super::words::parted;
use crate::making::color::{fill_of, middle, mixed};
use crate::making::js;
use crate::making::letters::{is_space, is_word, trimmed};
use glint_model::cut::Cut;
use serde_json::Value as Json;
use std::fmt::Write as _;

/// What there is in a drawing that is drawn, and what is said about it. All else is left out.
const SHAPES: [&str; 16] = [
    "g",
    "path",
    "rect",
    "circle",
    "ellipse",
    "line",
    "polyline",
    "polygon",
    "defs",
    "use",
    "symbol",
    "clipPath",
    "mask",
    "linearGradient",
    "radialGradient",
    "stop",
];
const SAID: [&str; 49] = [
    "id",
    "x",
    "y",
    "width",
    "height",
    "rx",
    "ry",
    "cx",
    "cy",
    "r",
    "x1",
    "y1",
    "x2",
    "y2",
    "fx",
    "fy",
    "fr",
    "offset",
    "opacity",
    "fill-opacity",
    "stroke-opacity",
    "stop-opacity",
    "stroke-width",
    "stroke-miterlimit",
    "stroke-dashoffset",
    "stroke-dasharray",
    "points",
    "d",
    "transform",
    "gradientTransform",
    "fill-rule",
    "clip-rule",
    "stroke-linecap",
    "stroke-linejoin",
    "gradientUnits",
    "clipPathUnits",
    "maskUnits",
    "maskContentUnits",
    "spreadMethod",
    "mask-type",
    "viewBox",
    "preserveAspectRatio",
    "fill",
    "stroke",
    "stop-color",
    "clip-path",
    "mask",
    "href",
    "shape-rendering",
];

/// The drawing that a theme has for `name`, on the side of it that is drawn.
#[must_use]
pub fn drawing_for<'look>(look: &'look Look, name: &str) -> Option<&'look str> {
    let all = look.style.get("drawings").and_then(Json::as_object)?;
    let side = if look.is_dark { "dark" } else { "light" };
    let named = |name: &str| all.get(name).and_then(Json::as_str);
    named(&format!("{name}-{side}")).or_else(|| named(name))
}

/// How wide and how high a drawing is.
#[must_use]
pub fn box_of(drawing: &str) -> (f64, f64) {
    let parts = parted(view_box_of(drawing), |sign| sign == ',' || is_space(sign));
    let number = |nth: usize| parts.get(nth).map_or(48.0, |part| js::number(part));
    (number(2), number(3))
}

/// What a drawing says of its box: the first of all that are numbers in quotes.
fn view_box_of(drawing: &str) -> &str {
    let is_in_box = |sign: char| sign.is_ascii_digit() || matches!(sign, '-' | '.' | ',') || is_space(sign);
    let name = "viewBox=";
    let found = drawing.match_indices(name).find_map(|(at, _)| {
        let inside = drawing.cut(at + name.len()..).strip_prefix(['\'', '"'])?;
        let (inside, _) = inside.split_once(['\'', '"'])?;
        (!inside.is_empty() && inside.chars().all(is_in_box)).then_some(inside)
    });
    found.map_or("0 0 48 48", trimmed)
}

/// How a drawing is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Use<'names> {
    /// What it is used for.
    pub name: &'names str,
    /// What the drawing calls its own color.
    pub color: &'names str,
    /// The strokes of a sign on a ground of 24 by 24, for the place that the drawing has for one. It can be empty.
    pub sign: &'names str,
    /// How it fits into a room of another shape, as SVG says that. It can be empty.
    pub fit: &'names str,
}

/// `drawing` in a room, in the colors of the theme. One that fits by being larger than the room goes over its edges,
/// and any other ends where its own ground does, as Glint draws it.
#[must_use]
pub fn placed(look: &Look, drawing: &str, room: Room, used: Use) -> String {
    let Room { x, y, wide, high } = room;
    let color = used.color.get(1..).unwrap_or_default();
    let named = format!("{}-{color}", used.name);
    let id: String = named.chars().filter(|sign| is_word(*sign) || *sign == '-').collect();
    if !look.defs.has(&id) {
        look.defs.set(id.as_str(), symbol_of(look, drawing, &id, used));
    }
    format!(
        r##"<use href="#{id}" x="{}" y="{}" width="{}" height="{}"/>"##,
        n(x),
        n(y),
        n(wide),
        n(high)
    )
}

fn symbol_of(look: &Look, drawing: &str, id: &str, used: Use) -> String {
    let mut all = attributes_of(look, root_of(drawing), id, used.color);
    all.retain(|(key, _)| ["fill", "stroke", "opacity"].iter().any(|first| key.starts_with(first)));
    let inside = tags_of(drawing).into_iter().map(|tag| {
        let Tag {
            is_end,
            name,
            says,
            is_alone,
        } = tag;
        if !SHAPES.contains(&name) {
            return String::new();
        }
        if is_end {
            return format!("</{name}>");
        }
        let said = attributes_of(look, says, id, used.color);
        if is_mark(&said, id) {
            return mark_in(&said, used.sign);
        }
        if is_slice(&said, id) {
            return String::new();
        }
        format!("<{name}{}{}>", written(&said), if is_alone { "/" } else { "" })
    });
    let inside: String = inside.collect();
    let fits = if used.fit.is_empty() {
        String::new()
    } else {
        format!(r#" preserveAspectRatio="{}" overflow="visible""#, used.fit)
    };
    format!(
        r#"<symbol id="{id}" viewBox="{}"{fits}><g{}>{inside}</g></symbol>"#,
        view_box_of(drawing),
        written(&all)
    )
}

/// What is said of a tag: each name with its value.
type Said<'drawing> = Vec<(&'drawing str, String)>;

fn written(said: &Said) -> String {
    let mut all = String::new();
    for (key, value) in said {
        let _ = write!(all, r#" {key}="{value}""#);
    }
    all
}

/// Whether this is the place for a sign, which itself is never seen.
fn is_mark(said: &Said, id: &str) -> bool {
    said.iter()
        .any(|(key, value)| *key == "id" && value.strip_prefix(id) == Some("-mark"))
}

/// Whether this says where the middle of a frame is.
fn is_slice(said: &Said, id: &str) -> bool {
    said.iter()
        .any(|(key, value)| *key == "id" && value.strip_prefix(id) == Some("-slice"))
}

fn mark_in(said: &Said, sign: &str) -> String {
    if sign.is_empty() {
        return String::new();
    }
    let of = |name: &str, usual: &'static str| {
        let last = said.iter().rfind(|(key, _)| *key == name);
        last.map_or(usual, |(_, value)| value.as_str())
    };
    format!(
        concat!(
            r#"<path d="{}" transform="translate({} {}) scale({})" {} "#,
            r#"stroke-linecap="round" stroke-linejoin="round"/>"#
        ),
        sign,
        of("x", "0"),
        of("y", "0"),
        js::text(js::number(of("width", "24")) / 24.0),
        lined(of("fill", "#ffffff"), 2.2, 1.0)
    )
}

/// What a tag says, as far as it is known, with names that no other drawing has and with the theme's colors.
fn attributes_of<'drawing>(look: &Look, says: &'drawing str, id: &str, own: &str) -> Said<'drawing> {
    let mut all = Vec::new();
    let mut rest = says.trim_start_matches(|sign| !is_in_name(sign));
    while !rest.is_empty() {
        if let Some((name, value, after)) = said_at(rest) {
            let key = if name == "xlink:href" { "href" } else { name };
            if let Some(value) = value_of(look, key, value, id, own) {
                all.push((key, value));
            }
            rest = after;
        } else {
            rest = rest.trim_start_matches(is_in_name);
        }
        rest = rest.trim_start_matches(|sign| !is_in_name(sign));
    }
    all
}

/// The `value` that is said as `key`, as it is on a poster, if that is known and nothing in it comes from elsewhere.
fn value_of(look: &Look, key: &str, value: &str, id: &str, own: &str) -> Option<String> {
    if !SAID.contains(&key) || value.contains(['"', '<', '>', '&']) {
        return None;
    }
    if key == "id" {
        return Some(format!("{id}-{value}"));
    }
    if key == "href" {
        return value.strip_prefix('#').map(|name| format!("#{id}-{name}"));
    }
    if value.contains("url(") {
        let name = value.strip_prefix("url(#")?.strip_suffix(')')?;
        let is_name = !name.is_empty() && name.chars().all(|sign| is_word(sign) || sign == '-');
        return is_name.then(|| format!("url(#{id}-{name})"));
    }
    Some(match value.strip_prefix('@') {
        Some(name) => color_in(look, name, own),
        None => value.to_owned(),
    })
}

/// The color that a drawing calls `name`: "accent", "color" for its own, or "line-40" for 40 % of it on the window.
fn color_in(look: &Look, name: &str, own: &str) -> String {
    let mut parts = name.split('-');
    let (key, much) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    let color = match key {
        "accent" => look.accent(),
        "second" => {
            let second = ["accent", "glow"].iter().find_map(|key| fill_of(look.color(key)).to);
            second.unwrap_or_else(|| look.color("folder").to_owned())
        }
        "color" => own.to_owned(),
        "light" => mixed(own, "#ffffff", 0.35),
        "dark" => mixed(own, "#000000", 0.35),
        _ => middle(look.seen.get(key).map_or(own, String::as_str)),
    };
    if much.is_empty() {
        color
    } else {
        mixed(&middle(look.color("window")), &color, js::number(much) / 100.0)
    }
}

// ---------------------------------------------------------------------------------------------- What is in a drawing

/// A tag of a drawing: `<path d='M0 0h4'/>`.
struct Tag<'drawing> {
    /// Whether it is the end of one: `</g>`.
    is_end: bool,
    name: &'drawing str,
    /// All that is said in it.
    says: &'drawing str,
    /// Whether nothing is in it, and it has no end of its own.
    is_alone: bool,
}

/// Whether what a tag says can have this `sign` in its name.
fn is_in_name(sign: char) -> bool {
    is_word(sign) || matches!(sign, ':' | '-')
}

/// All tags of a drawing that are as they should be.
fn tags_of(drawing: &str) -> Vec<Tag<'_>> {
    let mut all = Vec::new();
    let mut rest = drawing;
    while let Some((_, begun)) = rest.split_once('<') {
        rest = begun;
        if let Some((tag, after)) = tag_at(begun) {
            all.push(tag);
            rest = after;
        }
    }
    all
}

/// The tag that has begun just before `begun`, and what comes after it.
fn tag_at(begun: &str) -> Option<(Tag<'_>, &str)> {
    let named = begun.strip_prefix('/').unwrap_or(begun);
    let mut rest = named.trim_start_matches(|sign: char| sign.is_ascii_alphabetic());
    let name = named.cut(..named.len() - rest.len());
    if name.is_empty() {
        return None;
    }
    let says = rest;
    while let Some((_, _, after)) = rest
        .strip_prefix(is_space)
        .and_then(|blank| said_at(blank.trim_start_matches(is_space)))
    {
        rest = after;
    }
    let says = says.cut(..says.len() - rest.len());
    let rest = rest.trim_start_matches(is_space);
    let closed = rest.strip_prefix('/');
    let after = closed.unwrap_or(rest).strip_prefix('>')?;
    let tag = Tag {
        is_end: named.len() < begun.len(),
        name,
        says,
        is_alone: closed.is_some(),
    };
    Some((tag, after))
}

/// What is said at the beginning of `text`: its name, its value, and what comes after it.
fn said_at(text: &str) -> Option<(&str, &str, &str)> {
    let rest = text.trim_start_matches(is_in_name);
    let name = text.cut(..text.len() - rest.len());
    if name.is_empty() {
        return None;
    }
    let rest = rest.trim_start_matches(is_space).strip_prefix('=')?;
    let rest = rest.trim_start_matches(is_space);
    let quote = rest.chars().next().filter(|sign| matches!(sign, '\'' | '"'))?;
    let (value, after) = rest.strip_prefix(quote)?.split_once(quote)?;
    Some((name, value, after))
}

/// All that a drawing says of itself in its first tag.
fn root_of(drawing: &str) -> &str {
    let first = drawing.split_once('<').and_then(|(_, begun)| begun.strip_prefix("svg"));
    let root = first
        .filter(|says| !says.starts_with(is_word))
        .and_then(|says| says.split_once('>'));
    root.map_or("", |(says, _)| says)
}

#[cfg(test)]
mod tests {
    use super::super::look::{Defs, look_of};
    use super::super::tests::{compare, print_of, said_in, theme_in, thrown, words_of};
    use super::*;
    use crate::making::chance::dice;
    use crate::making::seen::seen_of;
    use crate::making::theme::Theme;
    use serde_json::json;

    const GOLD: &str = include_str!("../gold/poster_drawings.txt");

    /// The looks that all drawings are placed in, of which the last is dark.
    fn looks() -> Vec<Look> {
        let lines = GOLD.lines().filter_map(|line| line.strip_prefix("look\t"));
        let themes = lines.map(|line| line.split_once('\t').expect("a look").1);
        let look = |(at, text): (usize, &str)| {
            let theme: Theme = serde_json::from_str(text).expect("a theme");
            look_of(&theme, &seen_of(&theme, at == 2))
        };
        themes.enumerate().map(look).collect()
    }

    /// How a drawing is used in each of these looks.
    const USES: [Use; 3] = [
        Use {
            name: "file-image",
            color: "#12ab9f",
            sign: "M1 1h9",
            fit: "",
        },
        Use {
            name: "a b\u{e4}_c.d",
            color: "#FF00FF",
            sign: "",
            fit: "xMidYMid slice",
        },
        Use {
            name: "x",
            color: "",
            sign: "M0 0",
            fit: "",
        },
    ];

    /// What a drawing is where it is placed, then once more in another room, then in another color, and what each is
    /// called by.
    fn placed_in(look: &Look, drawing: &str, used: Use) -> Json {
        let look = Look {
            defs: Defs::default(),
            ..look.clone()
        };
        let room = Room {
            x: 1.005,
            y: -2.0,
            wide: 30.126,
            high: 7.0,
        };
        let small = Room {
            x: 0.0,
            y: 0.0,
            wide: 1.0,
            high: 1.0,
        };
        let bare = Use {
            name: used.name,
            color: used.color,
            ..Use::default()
        };
        let other = Use {
            color: "#010203",
            ..bare
        };
        let mut all = vec![
            json!(placed(&look, drawing, room, used)),
            json!(placed(&look, "<svg><g/></svg>", small, bare)),
            json!(placed(&look, "<svg><path/></svg>", room, other)),
        ];
        all.extend(look.defs.each().map(|(id, drawn)| json!([id, drawn])));
        json!(all)
    }

    /// Which of a theme's drawings it has for each of these names.
    fn known_in(theme: &Theme, is_dark: bool) -> Json {
        const NAMES: [&str; 10] = [
            "scene",
            "pattern",
            "folder",
            "file",
            "file-image",
            "place",
            "head",
            "cat",
            "nobody",
            "",
        ];
        let look = look_of(theme, &seen_of(theme, is_dark));
        let all = theme["style"]["drawings"].as_object().expect("drawings");
        json!(NAMES.map(|name| {
            let one = drawing_for(&look, name)?;
            all.values().position(|drawing| drawing == one)
        }))
    }

    /// Drawings that chance puts together of what tags are made of: all that is made of them.
    fn thrown_in(looks: &[Look], bits: &[&str], seed: f64) -> String {
        let mut throws = dice(seed);
        let room = Room {
            x: 0.0,
            y: 0.0,
            wide: 9.0,
            high: 9.0,
        };
        let all = (0..40).map(|at| {
            let start = throws.one(&["", "<svg", "<svg viewBox='0 0 9 9' ", "<svg><g>"]);
            let drawing = [start, &thrown(&mut throws, bits, 40.0)].concat();
            let look = Look {
                defs: Defs::default(),
                ..looks[at % 3].clone()
            };
            let used = Use {
                fit: "",
                ..USES[at % 3]
            };
            let drawn = placed(&look, &drawing, room, used);
            let (wide, high) = box_of(&drawing);
            let mut parts = vec![js::text(wide), js::text(high), drawn];
            parts.extend(look.defs.each().map(|(_, drawn)| drawn));
            parts.join("|")
        });
        all.collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn a_drawing_is_placed_with_the_same_shapes_colors_and_names_as_in_the_script() {
        let (looks, bits) = (looks(), said_in(GOLD, "bits"));
        compare(GOLD, |tag, asked| match tag {
            "look" => Json::Object(
                looks[usize::try_from(asked.as_u64().expect("a place")).expect("a place")]
                    .theme
                    .as_ref()
                    .clone(),
            ),
            "size" => {
                let (wide, high) = box_of(asked.as_str().expect("a drawing"));
                json!([js::text(wide), js::text(high)])
            }
            "placed" => {
                let at = usize::try_from(asked[1].as_u64().expect("a place")).expect("a place");
                placed_in(&looks[at], asked[0].as_str().expect("a drawing"), USES[at])
            }
            "for" => {
                let (theme, is_dark) = theme_in(asked);
                known_in(theme, is_dark)
            }
            "bits" => bits.clone(),
            "any" => {
                let seed = asked.as_f64().expect("a seed");
                print_of(&thrown_in(&looks, &words_of(&bits), seed))
            }
            _ => panic!("nothing is known of {tag}"),
        });
    }
}
