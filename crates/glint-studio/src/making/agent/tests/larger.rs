//! What an agent can say and draw of what the studio's script couldn't: frames, the window's buttons, icons by ending,
//! folders that stand open, and options that are more than one choice.

use super::{Agent, Table};
use crate::making::agent::desk::Hands;
use crate::making::agent::tools_for;
use crate::making::agent::window::{View, shown_in};
use crate::making::js::stringify;
use crate::making::theme::plain;
use crate::sdk::schema::{check_schema, wrong_in};
use serde_json::{Value as Json, json};
use std::rc::Rc;

const FRAME: &str = "<svg viewBox='0 0 96 96'><rect id='slice' x='32' y='32' width='32' height='32'/>\
                     <path d='M4 4h88v88H4z' fill='none' stroke='@accent' stroke-width='3'/></svg>";
const LEAF: &str = "<svg viewBox='0 0 48 48'><circle cx='24' cy='24' r='20' fill='@accent'/></svg>";

fn begins() -> Agent {
    Agent::at(Table::new(&plain(""), false))
}

impl Agent {
    /// What the tool says of a drawing.
    fn draws(&self, name: &str, svg: &str) -> String {
        self.says("draw", json!({ "name": name, "svg": svg, "step": "Drawn" }))
    }

    /// An option of the look as it is now.
    fn option(&self, key: &str) -> Json {
        self.table.work.style(key)
    }

    /// Changes the look, and gives what the tool says of that.
    fn tries(&self, changes: &Json) -> String {
        self.says("change_theme", json!({ "changes": changes, "step": "Tried" }))
    }
}

#[test]
fn a_frame_is_seen_where_its_name_says_and_the_agent_hears_what_it_lacks() {
    let agent = begins();
    let said = agent.draws("frame-card", FRAME);
    assert!(said.contains("“frame-card” is in the theme and seen"), "{said}");
    assert!(!said.contains("Good to know"), "{said}");
    assert_eq!(agent.option("tiles"), "card");
    let whole = FRAME.replace("<rect id='slice' x='32' y='32' width='32' height='32'/>", "");
    let said = agent.draws("frame-selected", &whole);
    assert_eq!(agent.option("marks"), "frame");
    assert!(
        said.contains("<rect id='slice' x='32' y='32' width='32' height='32'/>"),
        "{said}"
    );
    // One that goes round what isn't there says what would show it.
    agent.tries(&json!({ "head": "small", "sheet": "open", "barShape": "flat" }));
    for name in ["head", "sheet"] {
        let said = agent.draws(&format!("frame-{name}"), FRAME);
        assert!(said.contains(&format!("`{name}`")), "{name}: {said}");
    }
    // A toolbar that is flat floats from then on, as one without an edge has no place for a frame.
    let said = agent.draws("frame-bar", FRAME);
    assert!(!said.contains("Good to know"), "{said}");
    assert_eq!(agent.option("barShape"), json!(null));
    assert!(agent.draws("frame-panel", FRAME).contains("menus, dialogs"));
    let wrong = agent.draws("frame-tile", FRAME);
    assert!(wrong.contains("there is no kind \"frame-tile\""), "{wrong}");
    assert!(wrong.contains("frame-selected"), "{wrong}");
}

#[test]
fn an_agent_looks_at_an_hour_or_a_place_and_hears_what_is_hard_to_read_then() {
    let agent = begins();
    agent.tries(&json!({
        "light": { "sheet": "#ffffff", "text": "#101820", "accent": "#0066cc" },
        "cycle": [{ "hour": "6:30" }, { "hour": 18, "light": { "accent": "#ffee88" } }],
        "moods": { "music": { "accent": "#ffff66" } },
    }));
    let said = agent.says("see_theme", json!({ "side": "light", "at": "18:00" }));
    assert!(
        said.contains("the theme at 18:00") && said.contains("The accent on the files"),
        "{said}"
    );
    let said = agent.says("see_theme", json!({ "side": "light", "at": "6:30" }));
    assert!(!said.contains("Hard to read then"), "{said}");
    let said = agent.says("see_theme", json!({ "side": "both", "place": "music" }));
    assert!(said.contains("music, light: The accent on the files"), "{said}");
    let said = agent.says("check_theme", json!({}));
    assert!(said.contains("18:00, light") && said.contains("music, light"), "{said}");
    let said = agent.says("check_theme", json!({ "mend": true }));
    assert!(said.contains("Mended"), "{said}");
    assert_eq!(agent.option("light")["accent"], json!("#0066cc"));
    assert_ne!(agent.option("moods")["music"]["accent"], json!("#ffff66"));
    let wrong = agent.table.work.style("cycle");
    assert_ne!(wrong["stops"][1]["light"]["accent"], json!("#ffee88"));
}

#[test]
fn buttons_endings_and_halves_of_a_folder_are_in_the_theme_with_what_shows_them() {
    let agent = begins();
    agent.draws(
        "btn-close",
        "<svg viewBox='0 0 14 14'><path d='M3 3l8 8' stroke='@accent'/></svg>",
    );
    assert_eq!(agent.option("buttons"), "own");
    let wide = agent.draws("btn-min", LEAF.replace("0 0 48 48", "0 0 96 48").as_str());
    assert!(
        wide.contains("a button of the window is best with viewBox '0 0 14 14'"),
        "{wide}"
    );
    let said = agent.draws("ext-rs", LEAF);
    assert!(said.contains("“ext-rs” is in the theme and seen"), "{said}");
    let wrong = agent.draws("ext-this-is-no-ending", LEAF);
    assert!(wrong.contains("such as \"ext-rs\""), "{wrong}");
    let one = agent.draws("folder-back", LEAF);
    assert!(one.contains("draw \"folder-front\" too"), "{one}");
    let both = agent.draws("folder-front", LEAF);
    assert!(!both.contains("both halves"), "{both}");
    let one = agent.draws("folder-music-front-dark", LEAF);
    assert!(one.contains("draw \"folder-music-back\" too"), "{one}");
}

#[test]
fn a_sticker_says_how_it_moves_and_what_it_shows_one_after_another() {
    let agent = begins();
    agent.says(
        "draw",
        json!({ "name": "cat-2", "svg": LEAF, "step": "It blinks", "for": "later" }),
    );
    let place = json!({
        "at": "bottom-end", "moves": "swings", "pivot": "bottom", "speed": 20, "reach": 70, "mode": "dark",
        "parallax": { "pointerX": 12, "scrollY": -8 }, "frames": ["own:cat-2"], "fps": 3, "pingPong": true,
    });
    let cat = json!({ "name": "cat", "svg": LEAF, "step": "A cat", "place": place });
    let said = agent.says("draw", cat);
    assert!(said.contains("a sticker on the window"), "{said}");
    let mut stuck = place;
    stuck["draw"] = json!("own:cat");
    assert_eq!(agent.option("stickers"), json!([stuck]));
    let said = agent.says("check_theme", json!({}));
    assert!(!said.contains("nothing shows"), "{said}");
}

#[test]
fn what_falls_and_what_a_kind_of_place_has_behind_its_head_is_shown() {
    let agent = begins();
    for name in ["leaf", "stage", "hall-dark", "idle"] {
        agent.says(
            "draw",
            json!({ "name": name, "svg": LEAF, "step": "Drawn", "for": "later" }),
        );
    }
    let said = agent.tries(&json!({
        "emitters": [{ "draw": "own:leaf", "amount": 20 }],
        "moods": { "music": { "headDrawing": "own:stage" }, "videos": { "headDrawing": "own:hall" } },
    }));
    assert!(said.starts_with("Changed: emitters, moods."), "{said}");
    // One that is drawn for the dark alone is called by its name without that.
    assert_eq!(agent.option("moods")["videos"]["headDrawing"], "own:hall");
    let said = agent.says("check_theme", json!({}));
    assert!(said.contains("nothing shows idle: use them"), "{said}");
}

#[test]
fn each_tool_asks_for_what_glint_can_look_at_and_a_slip_in_a_larger_option_gets_to_the_tool() {
    let tools = tools_for(Rc::new(Table::new(&plain(""), false)));
    for tool in &tools {
        if let Some(takes) = &tool.takes {
            check_schema(takes, &tool.name).expect("a schema that is looked at");
            let long = stringify(takes).len();
            assert!(long < 40_000, "{}: {long}", tool.name);
        }
    }
    let changing = tools.iter().find(|tool| tool.name == "change_theme").expect("a tool");
    let takes = changing.takes.as_ref().expect("a schema");
    let wrong = |changes: Json| wrong_in(takes, &json!({ "changes": changes, "step": "Tried" }));
    // All of this is mended or refused by the tool itself, which says what would be right.
    let slips = [
        json!({ "material": { "blur": "18", "finish": "frosted", "bevel": 3 }, "postFx": { "crt": true, "grain": null } }),
        json!({ "backdropFx": "auroras", "emitters": { "draw": "disk" }, "cycle": [{ "hour": "6:30" }] }),
        json!({ "backdropFx": { "kind": "custom", "ops": [["set", "r0", "@accent"]] }, "moods": null }),
        json!({ "materials": { "sidebar": { "blur": 4 } }, "syntax": { "keyword": "#102030" } }),
        json!({ "dark": { "syntax": { "keywords": "#102030" }, "treemap": "neon", "material": { "blur": 2 } } }),
    ];
    for changes in slips {
        assert_eq!(wrong(changes.clone()), "", "{changes}");
    }
    // Only what is of another kind altogether is turned away before that.
    assert!(wrong(json!({ "material": 7 })).contains("material"));
    let properties = &takes["properties"]["changes"]["properties"];
    for key in [
        "material",
        "materials",
        "backdropFx",
        "postFx",
        "emitters",
        "moods",
        "cycle",
    ] {
        assert!(properties[key].is_object(), "{key}");
    }
    assert!(properties["material"]["properties"]["blur"].is_object());
    assert!(properties["postFx"]["properties"]["crt"]["properties"]["scanlines"].is_object());
    assert!(properties["emitters"]["items"]["properties"]["velocity"].is_object());
    assert!(properties["dark"]["properties"]["syntax"]["properties"]["keyword"].is_object());
}

#[test]
fn the_window_in_a_picture_has_the_frames_the_buttons_and_the_open_folder_of_the_theme() {
    let agent = begins();
    let shown = |view: View| {
        let work = &agent.table.work;
        shown_in(&work.theme(), false, &work.sides().light, view).svg
    };
    // Each has something in it that nothing else in the window has.
    let named = |name: &str| format!("<path d='M1 2h{}' stroke='@accent'/>", name.len());
    let own = |name: &str, side: u32, more: &str| {
        let mark = named(name);
        format!("<svg viewBox='0 0 {side} {side}'>{more}{mark}</svg>")
    };
    let slice = "<rect id='slice' x='32' y='32' width='32' height='32'/>";
    let plain = shown(View::Tiles);
    let frames = ["frame-sheet", "frame-card", "frame-head", "frame-bar", "frame-selected"];
    for name in frames {
        agent.draws(name, &own(name, 96, slice));
    }
    for name in ["btn-close", "ext-rs", "folder-back", "folder-front"] {
        agent.draws(name, &own(name, 48, ""));
    }
    agent.tries(&json!({ "head": "large", "sheet": "card", "barShape": "floating" }));
    let tiles = shown(View::Tiles);
    assert_ne!(plain, tiles);
    // Those that are nine parts of a drawing are that as pictures of their own size within the picture.
    assert!(
        tiles.matches("preserveAspectRatio=\"none\"").count() >= 9 * 4,
        "{tiles}"
    );
}
