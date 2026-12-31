//! The tools with which an agent looks at what there is: the window, the theme as its file has it, and one drawing.

use super::schema::{VIEWS, one_of, takes, text};
use crate::does;
use crate::making::agent::bench::{Bench, Sight, head_on};
use crate::making::agent::drawing::{shapes_in, size_of};
use crate::making::agent::said::troubles;
use crate::making::agent::window::View;
use crate::making::drawn::dressed::{SIDES, Side};
use crate::making::js;
use crate::making::theme::{Theme, drawings_of, style_of};
use crate::sdk::agents::{Caller, Told, Tool};
use glint_model::num::nearest_f64;
use serde_json::{Map, Value as Json};
use std::rc::Rc;

/// A drawing in a few words, as it is too long to be read each time.
fn short_of(svg: &str) -> String {
    let [wide, high] = size_of(svg).map(js::text);
    let size = js::fixed(nearest_f64(svg.len()) / 1024.0, 1);
    format!("SVG of {wide} by {high}, {} shapes, {size} KB", shapes_in(svg))
}

/// A theme as an agent reads it: each drawing in a few words.
#[must_use]
pub fn shortened(theme: &Theme) -> Theme {
    let mut style = style_of(theme).clone();
    let Some(Json::Object(drawings)) = style.shift_remove("drawings") else {
        return theme.clone();
    };
    let short = |(name, svg): (String, Json)| (name, Json::from(short_of(svg.as_str().unwrap_or_default())));
    let drawings: Map<String, Json> = drawings.into_iter().map(short).collect();
    style.insert("drawings".into(), Json::Object(drawings));
    let mut theme = theme.clone();
    theme.insert("style".into(), Json::Object(style));
    theme
}

/// The view that an agent calls so.
pub(super) fn view_by(name: &str) -> View {
    match name {
        "tiles" => View::Tiles,
        "head" => View::Head,
        "icons" => View::Icons,
        _ => View::Window,
    }
}

const SEE_THEME: &str = "Gives pictures of Glint's window in the theme as it is now, true to what the person sees, with \
     made-up files. Look after each larger step, at the light and at the dark, before you go on: a theme that nobody \
     looked at is never good. Be strict: what is muddy, too loud, empty, cut off or hard to read? The text beside the \
     picture says what Glint shows otherwise than you wrote it, and what is hard to read.";

/// `see_theme`.
#[must_use]
pub fn seeing(bench: &Rc<Bench>) -> Tool {
    let sides = one_of(
        "The side to look at. Without it, the one that the person sees now.",
        &["light", "dark", "both"],
    );
    let what = one_of(
        "\"window\" is the whole window with a list of files (this is what you get without it). \"tiles\" is the same \
         with large tiles. \"head\" is the header over the files, larger, in a small window and with a preview beside \
         the files, where it is 480 pixels wide. \"icons\" are all folders, files and places on one sheet, large and in \
         the small sizes that they mostly have.",
        &VIEWS,
    );
    let takes = takes([("side", sides), ("what", what)], &[]);
    let does = does!([bench] |given: Json, _caller: Caller| {
        let text_in = |key: &str| given.get(key).and_then(Json::as_str);
        let seen = bench.side();
        let side = text_in("side").unwrap_or_else(|| seen.name());
        let sides: Vec<Side> = SIDES.into_iter().filter(|one| side == "both" || side == one.name()).collect();
        let which = match sides.as_slice() {
            [one] => format!("The {} side.", one.name()),
            _ => "First the light side, then the dark one.".to_owned(),
        };
        let view = view_by(text_in("what").unwrap_or_default());
        let sights: Vec<Sight> = sides
            .into_iter()
            .flat_map(|side| match view {
                View::Head => head_on(side).to_vec(),
                view => vec![Sight::Window(side, view)],
            })
            .collect();
        let work = bench.work();
        let troubles = troubles(&work.theme(), &work.sides());
        let text = format!("{which} The person sees the {} side now.\n\n{troubles}", seen.name());
        Ok(bench.shows(&text, &sights).await)
    });
    Tool::new("see_theme", SEE_THEME, Some(takes), does).reads()
}

const SEE_PICTURE: &str = "Gives the pictures that the person shows you with their wish, and the colors that most of each \
     has. Look at them before you choose anything. Take what makes one what it is: its two or three colors, its light, \
     its shapes and its feeling. Then draw something of your own from that, as simple as a poster: a theme can't hold \
     the picture itself, and nobody's face, logo or words belong in one.";

/// `see_picture`.
#[must_use]
pub fn picturing(bench: &Rc<Bench>) -> Tool {
    let does = does!([bench] |_given: Json, _caller: Caller| {
        let all = bench.desk.pictures();
        if all.is_empty() {
            return Ok("The person shows you no picture.".to_owned().into());
        }
        let said = all.iter().zip(1..).map(|(shown, nth)| {
            let most = shown.colors.iter().map(|main| {
                format!("{} ({} %)", main.color, js::text(js::round(main.share * 100.0)))
            });
            let most = most.collect::<Vec<_>>().join(", ");
            let most = if most.is_empty() { most } else { format!(", most of it in {most}") };
            format!("{nth}. “{}”{most}", shown.name)
        });
        let said = said.collect::<Vec<_>>().join("\n");
        Ok(Told {
            text: format!("What the person shows you, in the order of the pictures:\n{said}"),
            pictures: all.into_iter().map(|shown| shown.data).collect(),
        })
    });
    Tool::new("see_picture", SEE_PICTURE, Some(takes([], &[])), does).reads()
}

const GET_THEME: &str = "Gives the whole theme as it is now, as a theme's file has it, with each drawing in a few words \
     (`get_drawing` gives one whole). What isn't in it is as Glint comes. Behind it are all colors of both sides as they \
     are seen, also those that the theme doesn't name and Glint works out. Read it before you change a theme that you \
     haven't made yourself in this conversation.";

/// `get_theme`.
#[must_use]
pub fn reading(bench: &Rc<Bench>) -> Tool {
    let does = does!([bench] |_given: Json, _caller: Caller| {
        let work = bench.work();
        let sides = work.sides();
        let colors = SIDES.map(|side| {
            let all = sides.of(side.is_dark()).iter().map(|(name, color)| format!("{name} {color}"));
            let all = all.collect::<Vec<_>>().join(", ");
            format!("All colors as they are seen in the {}: {all}", side.name())
        });
        let theme = js::stringify_pretty(&Json::Object(shortened(&work.theme())), 1);
        let sees = format!("The person sees the {} side.", bench.side().name());
        let parts: Vec<String> = std::iter::once(theme).chain(colors).chain([sees]).collect();
        Ok(parts.join("\n\n").into())
    });
    Tool::new("get_theme", GET_THEME, Some(takes([], &[])), does).reads()
}

const GET_DRAWING: &str = "Gives one drawing of the theme as SVG, to be changed and given back with `draw`. `get_theme` \
     says which there are.";

/// `get_drawing`.
#[must_use]
pub fn drawing_of(bench: &Rc<Bench>) -> Tool {
    let name = text("Its name in the theme, such as \"scene\", \"folder\" or one of your own.");
    let does = does!([bench] |given: Json, _caller: Caller| {
        let name = given.get("name").and_then(Json::as_str).unwrap_or_default();
        let theme = bench.work().theme();
        let all = drawings_of(&theme);
        if let Some(svg) = all.get(name).and_then(Json::as_str) {
            return Ok(svg.to_owned().into());
        }
        let names = all.keys().map(String::as_str).collect::<Vec<_>>().join(", ");
        let none = if names.is_empty() {
            "The theme has no drawings of its own yet".to_owned()
        } else {
            format!("The theme has these drawings: {names}")
        };
        Ok(format!("There is no \"{name}\". {none}.").into())
    });
    Tool::new(
        "get_drawing",
        GET_DRAWING,
        Some(takes([("name", name)], &["name"])),
        does,
    )
    .reads()
}
