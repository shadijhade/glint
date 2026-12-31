//! The tools with which an agent changes what a theme says, and takes back what it has changed.

use super::looking::view_by;
use super::schema::{VIEWS, flag, loosely, number, one_of, step, takes};
use crate::does;
use crate::making::agent::bench::{Bench, Sight};
use crate::making::agent::changes::Taken;
use crate::making::agent::said::{listed, quoted_all, together, troubles};
use crate::making::agent::stickers::{LAYERS, SPOTS, moves};
use crate::making::agent::told::all_options;
use crate::making::agent::values::COLORS;
use crate::making::drawn::dressed::{SIDES, Side};
use crate::making::options::{is_before, wholes};
use crate::making::theme::{Theme, drawings_of, most_drawings};
use crate::making::wholes::{Object, Takes, color, what};
use crate::sdk::agents::{Caller, Told, Tool};
use glint_model::num::saturating_usize;
use serde_json::{Map, Value as Json, json};
use std::rc::Rc;

/// The names that an object has.
fn names_of(object: &Object) -> String {
    let all: Vec<&str> = object.fields.iter().map(|(name, _)| *name).collect();
    all.join(", ")
}

/// How deep in each other the parts are told of what a theme says as `key`.
fn depth_of(key: &str) -> usize {
    match key {
        "postFx" | "cycle" => 2,
        _ => 1,
    }
}

/// One of the things in a theme that are more than one choice, as an agent can say it.
fn larger(key: &str, takes: &Takes) -> Json {
    // Two of these say the same for each of many: that would be all of the schema.
    match (key, takes) {
        ("materials", Takes::Object(parts)) => json!({
            "type": ["object", "null"],
            "description": format!("The same as `material`, for one part alone: {}.", names_of(parts)),
        }),
        ("moods", Takes::Object(places)) => {
            let mood = match places.fields.first() {
                Some((_, Takes::Object(mood))) => names_of(mood),
                _ => String::new(),
            };
            let said = format!(
                "What is otherwise in one kind of place: {}. Each is an object with some of {mood}.",
                names_of(places)
            );
            json!({ "type": ["object", "null"], "description": said })
        }
        _ => loosely(takes, depth_of(key)),
    }
}

/// How a sticker is written, by all that it can say.
fn sticker() -> String {
    let more = if is_before() {
        ""
    } else {
        ", \"speed\": 50, \"reach\": 50, \"pivot\": \"top\", \"parallax\": { \"pointerX\": 0, \"pointerY\": 0, \
         \"scrollX\": 0, \"scrollY\": 0 }, \"frames\": [], \"fps\": 0, \"pingPong\": false, \"mode\": \"both|dark|light\""
    };
    format!(
        "{{ \"draw\": \"own:moon\", \"on\": \"{}\", \"at\": \"{}\", \"x\": 24, \"y\": 24, \"size\": 120, \"turn\": 0, \
         \"flip\": false, \"color\": \"accent\", \"strength\": 100, \"moves\": \"{}\", \"mirrors\": true, \"room\": 0, \
         \"keepsClear\": false{more} }}",
        LAYERS.join("|"),
        SPOTS.join("|"),
        moves().join("|"),
    )
}

/// What an agent wants to have otherwise, as a schema that takes everything: what is wrong in it is said by the tool.
#[must_use]
pub fn changes() -> Json {
    let description = format!(
        "Only the options that are to be other than they are now. All others stay. null takes one away, and it is as \
         Glint comes. The colors of each side stand in `light` and `dark`, all else beside them. In brackets is what \
         Glint has by itself.\n{}.\nstickers: a list that takes the place of all that there are, each {}.\ndrawings: \
         {{ \"name\": \"<svg …>\" }}, for many small ones at once.{}",
        all_options(),
        sticker(),
        if is_before() { "" } else { LARGER },
    );
    let mut changes = changes_as(&description);
    let all = wholes().iter().filter_map(|(key, ..)| Some((*key, what(key)?)));
    let all = all.map(|(key, takes)| (key.to_owned(), larger(key, takes)));
    let (of_sides, of_both): (Vec<_>, Vec<_>) = all.partition(|(key, _)| color(key).is_some());
    if let Some(properties) = changes["properties"].as_object_mut() {
        if !of_sides.is_empty() {
            for (_, side) in properties.iter_mut() {
                side["properties"] = Json::Object(of_sides.iter().cloned().collect());
            }
        }
        properties.extend(of_both);
    }
    changes
}

/// What to say of what is more than one choice.
const LARGER: &str = "\nmaterial, materials, backdropFx, postFx, emitters, moods, cycle: what is more than one choice. The \
     topic \"living\" of `read_guide` says what each does, with examples.";

/// What to say of the ways that colors go over into each other.
const BLENDS: &str = " sheet too, and all of them through several colors, out of a point, round one or as a mesh: the topic \
     \"colors\" has how.";

/// The same where something else is said of it.
pub(super) fn changes_as(description: &str) -> Json {
    let sides = SIDES.map(|side| {
        let colors = format!(
            "Colors of the {} side as \"#rrggbb\": {}. window, title, sidebar, head, toolbar, preview, accent, \
             selection and glow can go from one to another: \"#1b2430 to #402040 at 90\".{}",
            side.name(),
            COLORS.join(", "),
            if is_before() { "" } else { BLENDS }
        );
        let side_of = json!({ "type": "object", "description": colors, "additionalProperties": true });
        (side.name().to_owned(), side_of)
    });
    let sides: Map<String, Json> = sides.into_iter().collect();
    json!({
        "type": "object",
        "description": description,
        "properties": sides,
        "additionalProperties": true,
    })
}

/// What was done of what an agent wanted, and what wasn't.
#[must_use]
pub fn outcome(Taken { refused, notes, .. }: &Taken) -> String {
    together(&[
        &listed("Glint refuses this, and it is as it was:", refused),
        &listed("This is a little otherwise than you wrote it:", notes),
    ])
}

/// What there is to say where a theme would have more drawings than it can.
#[must_use]
pub fn too_many(theme: &Theme) -> Option<String> {
    let (many, most) = (drawings_of(theme).len(), most_drawings());
    (many > most).then(|| {
        format!(
            "A theme can have {most} drawings, and these would be {many}. Take some away first: \
             {{ \"drawings\": {{ \"name\": null }} }}."
        )
    })
}

/// Whether a look begins from nothing.
#[must_use]
pub fn anew() -> Json {
    flag(
        "Takes off everything that the theme says before this, as if there were none: for a new look where another one \
         is on. Without it, only what is in `changes` is other than before.",
    )
}

/// Whether `given` says yes to `key`.
pub(super) fn says_yes(given: &Json, key: &str) -> bool {
    given.get(key).and_then(Json::as_bool) == Some(true)
}

/// The side that `given` names as `key`.
pub(super) fn side_in(given: &Json, key: &str) -> Option<Side> {
    given.get(key).and_then(Json::as_str).and_then(Side::of)
}

const CHANGE_THEME: &str = "Changes the theme, and the person's window at the same moment: colors, shapes, fonts, the \
     header, the toolbar, what is behind the window, stickers. Give one larger step at a time, such as all colors of \
     both sides, or the header with its font: the person watches, reads the name of the step and can take it back. The \
     answer says what Glint refused with the nearest that it takes, which colors it shows otherwise since nothing could \
     be read there, and what is hard to read now. With `see` it has a picture too, which saves you a call.";

/// `change_theme`.
#[must_use]
pub fn changing(bench: &Rc<Bench>) -> Tool {
    let show = one_of(
        "Has the person see this side from now on, such as the dark one for a theme of the night.",
        &SIDES.map(Side::name),
    );
    let see = one_of(
        "What you want a picture of afterwards, on the side that is seen: as in `see_theme`.",
        &VIEWS,
    );
    let takes = takes(
        [
            ("changes", changes()),
            ("step", step()),
            ("anew", anew()),
            ("show", show),
            ("see", see),
        ],
        &["changes", "step"],
    );
    let does = does!([bench] |given: Json, _caller: Caller| {
        let work = bench.work();
        let none = Map::new();
        let changes = given.get("changes").and_then(Json::as_object).unwrap_or(&none);
        let wanted = bench.takes(changes, says_yes(&given, "anew")).await;
        if let Some(many) = too_many(&wanted.on(&work.theme())) {
            return Ok(many.into());
        }
        let outcome = outcome(&wanted.taken);
        if wanted.taken.done.is_empty() {
            return Ok(together(&["Nothing is changed.", &outcome]).into());
        }
        let done = format!("Changed: {}.", wanted.taken.done.join(", "));
        let step = given.get("step").and_then(Json::as_str).unwrap_or_default();
        let shows = side_in(&given, "show").map(Side::is_dark);
        let is_other = bench.change(step, Box::new(move |theme| wanted.on(theme)), shows).await?;
        let is_so = if is_other {
            done.as_str()
        } else {
            "All of that was so already, so nothing is changed."
        };
        let text = together(&[is_so, &outcome, &troubles(&work.theme(), &work.sides())]);
        match given.get("see").and_then(Json::as_str) {
            Some(see) => Ok(bench.shows(&text, &[Sight::Window(bench.side(), view_by(see))]).await),
            None => Ok(Told::from(text)),
        }
    });
    Tool::new("change_theme", CHANGE_THEME, Some(takes), does)
}

const UNDO: &str = "Takes back your own last steps, one or more, when they made it worse. Steps of the person stay: only \
     they take those back.";

/// `undo`.
#[must_use]
pub fn undoing(bench: &Rc<Bench>) -> Tool {
    let takes = takes([("steps", number("How many steps. Without it, one.", 1, 50))], &[]);
    let does = does!([bench] |given: Json, _caller: Caller| {
        let steps = given.get("steps").and_then(Json::as_f64).map_or(1, saturating_usize);
        let undone = bench.undo(steps).await?;
        if undone.is_empty() {
            let none = "Nothing is taken back: the last step isn't yours, or there is none of yours left.";
            return Ok(none.to_owned().into());
        }
        let less = if undone.len() < steps {
            " The step before those isn't yours, so it stays."
        } else {
            ""
        };
        Ok(format!("Taken back: {}.{less}", quoted_all(&undone)).into())
    });
    Tool::new("undo", UNDO, Some(takes), does)
}
