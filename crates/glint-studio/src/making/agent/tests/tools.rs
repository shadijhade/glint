//! What the tools say, and what becomes of the look.

use super::{Agent, Hands, Held, Table, black, now};
use crate::making::agent::about::{Around, wish_of};
use crate::making::agent::deeds::deed_of;
use crate::making::agent::desk::{Reply, Shown};
use crate::making::agent::guide::railway::RAILWAY;
use crate::making::agent::guide::station::STATION;
use crate::making::agent::programs::{PROGRAMS, Way};
use crate::making::agent::window::layout::RAIL;
use crate::making::agent::window::{Unsaid, View, shown_in, unsaid_in};
use crate::making::drawn::MAKERS;
use crate::making::drawn::dressed::Side;
use crate::making::history::here_in;
use crate::making::photo::Main;
use crate::making::poster::look::Room;
use crate::making::seen::seen_of;
use crate::making::theme::{Theme, drawings_of, is_same, palette_of, plain, with_colors, with_style};
use crate::sdk::fault::{Fault, Stop};
use glint_model::num::saturating_usize;
use serde_json::{Map, Value as Json, json};
use std::collections::BTreeSet;

const MOON: &str = "<svg viewBox='0 0 48 48'><circle cx='24' cy='24' r='20' fill='@accent'/></svg>";

fn begins() -> Agent {
    Agent::at(Table::new(&plain(""), false))
}

/// `parts` have to stand in `text`, one after the other.
#[track_caller]
fn has(text: &str, parts: &[&str]) {
    let mut rest = text;
    for part in parts {
        let found = rest.split_once(part);
        let (_, after) = found.unwrap_or_else(|| panic!("“{part}” isn't in: {text}"));
        rest = after;
    }
}

/// None of `parts` may stand in `text`.
#[track_caller]
fn has_none(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(!text.contains(part), "“{part}” is in: {text}");
    }
}

impl Agent {
    /// The colors of a side of the look.
    fn color(&self, is_dark: bool, key: &str) -> Option<String> {
        palette_of(&self.table.work.theme(), is_dark).get(key).cloned()
    }

    fn style(&self, key: &str) -> Json {
        self.table.work.style(key)
    }

    fn labels(&self) -> Vec<String> {
        self.table.work.labels()
    }

    /// The window on one side, without its words.
    fn unsaid(&self, is_dark: bool) -> Unsaid {
        let work = &self.table.work;
        unsaid_in(&work.theme(), is_dark, work.sides().of(is_dark), false)
    }

    /// Changes the look, which has to be taken as it is.
    #[track_caller]
    fn changes(&self, changes: &Json, step: &str) {
        let said = self.says("change_theme", json!({ "changes": changes, "step": step }));
        has_none(&said, &["refuses"]);
    }
}

/// The rooms of the words of one part of a window.
fn rooms_in(unsaid: &Unsaid, part: &str) -> Vec<Room> {
    let inside = unsaid.words.iter().filter(|said| said.written.part == part);
    inside.map(|said| said.written.room).collect()
}

#[test]
fn the_guides_examples_are_made_just_as_they_stand_there_and_everything_in_them_can_be_read() {
    for steps in [&RAILWAY, &STATION] {
        let agent = begins();
        for step in steps.iter() {
            let text = agent.says(step.tool, step.input.clone());
            has_none(&text, &["refuses", "isn't", "otherwise", "Hard to read", "no room"]);
        }
        let theme = agent.table.work.theme();
        assert!(agent.table.is_done.get());
        assert!(
            ["name", "about"]
                .iter()
                .all(|key| theme[*key].as_str().is_some_and(|text| !text.is_empty()))
        );
        for name in ["scene", "head", "folder"] {
            assert!(drawings_of(&theme).contains_key(name), "{name}");
        }
        assert!(
            [false, true]
                .iter()
                .all(|is_dark| agent.color(*is_dark, "window").is_some())
        );
        let count = steps.iter().filter(|step| step.input.get("step").is_some()).count();
        assert_eq!(agent.labels().len(), count + 1);
        let said = agent.says("check_theme", json!({}));
        has(&said, &["can be seen well, in the light and in the dark"]);
    }
}

#[test]
fn what_glint_doesnt_know_is_refused_with_what_is_nearest_to_it_and_all_else_is_done() {
    let agent = begins();
    let changes = json!({
        "corners": "rounded",
        "colour": "#102030",
        "glowStrength": 140,
        "window": "#102030",
        "dark": { "window": "rgb(16, 32, 48)", "acent": "#ffaa00", "sheet": "midnight" },
        "stickers": [{ "draw": "own:moon" }],
    });
    let text = agent.says("change_theme", json!({ "changes": changes, "step": "Deep water" }));
    let palette = palette_of(&agent.table.work.theme(), true);
    assert_eq!(json!(palette.to_json()), json!({ "window": "#102030" }));
    assert_eq!(agent.style("glowStrength").as_f64(), Some(100.0));
    assert_eq!(agent.style("stickers"), Json::Null);
    has(
        &text,
        &["corners: \"rounded\" isn't one of ", "The nearest is \"round\""],
    );
    has(&text, &["window: a color belongs to a side"]);
    has(&text, &["dark.acent: ", "The nearest is \"accent\""]);
    has(&text, &["dark.sheet: \"midnight\" is no color"]);
    has(&text, &["there is no drawing \"moon\" yet"]);
    assert_eq!(agent.labels(), ["As it was", "Deep water"]);
    let spiky = json!({ "changes": { "corners": "spiky" }, "step": "Spikes" });
    assert!(agent.says("change_theme", spiky).starts_with("Nothing is changed"));
    assert_eq!(agent.labels().len(), 2);
}

#[test]
fn a_drawing_is_seen_where_its_name_says_and_one_that_glint_cant_draw_changes_nothing() {
    let agent = begins();
    let told = agent.uses("draw", json!({ "name": "scene", "svg": MOON, "step": "A moon" }));
    has(&told.text, &["“scene” is in the theme and seen"]);
    has(&told.text, &["best with viewBox '0 0 1600 1000'"]);
    assert_eq!(told.pictures.len(), 2);
    assert_eq!(agent.style("scene"), "own");
    let place = json!({ "at": "top-end", "size": 90 });
    agent.says(
        "draw",
        json!({ "name": "moon", "svg": MOON, "step": "It rises", "place": place }),
    );
    agent.says(
        "draw",
        json!({ "name": "lamp", "svg": MOON, "step": "A lamp", "for": "emblem" }),
    );
    let stickers = json!([{ "at": "top-end", "size": 90, "draw": "own:moon" }]);
    assert_eq!(agent.style("stickers"), stickers);
    assert_eq!(agent.style("emblem"), "own:lamp");
    let before = agent.table.work.theme();
    let names: Vec<&String> = drawings_of(&before).keys().collect();
    assert_eq!(names, ["scene", "moon", "lamp"]);
    let letters = MOON
        .replace("<circle", "<text>Hi</text><circle")
        .replace("@accent", "@acent");
    let wrong = agent.says(
        "draw",
        json!({ "name": "folder-musik", "svg": letters, "step": "Letters" }),
    );
    has(&wrong, &["there can be no text in it"]);
    has(&wrong, &["the nearest is \"@accent\""]);
    has(&wrong, &["the nearest is \"folder-music\""]);
    assert_eq!(agent.table.work.theme(), before);
    assert_eq!(agent.says("get_drawing", json!({ "name": "moon" })), MOON);
}

#[test]
fn a_sticker_moves_as_it_says_and_is_seen_only_where_there_is_room_for_it() {
    let agent = begins();
    let place = json!({ "moves": "float", "mirrors": "no", "room": 4000 });
    let moon = json!({ "name": "moon", "svg": MOON, "step": "It rises", "place": place });
    let wrong = agent.says("draw", moon);
    has(
        &wrong,
        &["moves: it is one of still, floats", "The nearest is \"floats\""],
    );
    has(&wrong, &["mirrors: it is true or false"]);
    let later = json!({ "name": "moon", "svg": MOON, "step": "A moon", "for": "later" });
    agent.says("draw", later);
    let stuck =
        |room: u32| json!([{ "draw": "own:moon", "on": "window", "moves": "glows", "mirrors": false, "room": room }]);
    let is_seen = || {
        let work = &agent.table.work;
        let shown = shown_in(&work.theme(), false, &work.sides().light, View::Window);
        shown.svg.contains("on-window")
    };
    agent.changes(&json!({ "stickers": stuck(4000) }), "Far");
    assert_eq!(agent.style("stickers"), stuck(4000));
    assert!(!is_seen());
    agent.changes(&json!({ "stickers": stuck(300) }), "Near");
    assert!(is_seen());
}

/// The value of an attribute of the first tag in `text`.
fn value_of(text: &str, key: &str) -> f64 {
    let (_, from) = text.split_once(&format!(" {key}=\"")).expect("an attribute");
    let (value, _) = from.split_once('"').expect("its end");
    value.parse().expect("a number")
}

#[test]
fn what_is_stuck_on_a_header_turns_paler_under_its_two_lines_alone_and_what_goes_by_stays_as_it_is() {
    let agent = begins();
    let later = json!({ "name": "moon", "svg": MOON, "step": "A moon", "for": "later" });
    agent.says("draw", later);
    let veils = |moves: &str| {
        let moon = json!({
            "draw": "own:moon", "on": "head", "at": "top-start", "x": 0, "y": 0, "size": 100, "moves": moves,
        });
        agent.changes(&json!({ "head": "huge", "stickers": [moon] }), "There");
        let unsaid = agent.unsaid(true);
        let veil = |filter: &str| {
            let (id, inside) = filter.split_once('"')?;
            let is_veil = id.starts_with("line-") && id.ends_with("-veil");
            let (_, flood) = inside.split_once("<feFlood").filter(|_| is_veil)?;
            Some([value_of(flood, "y"), value_of(flood, "height")])
        };
        let rooms: Vec<[f64; 2]> = unsaid.svg.split("<filter id=\"").filter_map(veil).collect();
        (rooms, rooms_in(&unsaid, "the header"))
    };
    let (rooms, words) = veils("drifts");
    assert_eq!(rooms.len(), 2);
    // Each of them is over the letters of its line, and no higher than it takes to end softly.
    for ([y, high], word) in rooms.iter().zip(&words) {
        assert!(*y <= word.y + 6.0 && y + high >= word.y + word.high - 6.0);
        assert!(*high <= word.high + 24.0);
    }
    let (passes, _) = veils("passes");
    assert_eq!(passes, Vec::<[f64; 2]>::new());
}

#[test]
fn the_sidebars_rows_end_over_a_sticker_that_nothing_is_to_lie_over_or_begin_under_it() {
    let agent = begins();
    let later = json!({ "name": "moon", "svg": MOON, "step": "A moon", "for": "later" });
    agent.says("draw", later);
    // Where the first and the last words of the sidebar are, with a moon there that is so high, and whether it is there.
    let rows = |at: &str, size: f64, is_clear: bool| {
        let moon = json!({
            "draw": "own:moon", "on": "sidebar", "at": at, "x": 0, "y": 0, "size": size, "keepsClear": is_clear,
        });
        agent.changes(&json!({ "stickers": [moon] }), "There");
        let unsaid = agent.unsaid(false);
        let inside = rooms_in(&unsaid, "the sidebar");
        let last = inside.iter().map(|room| room.y + room.high).fold(0.0, f64::max);
        (inside[0].y, last, unsaid.svg.contains("on-sidebar"))
    };
    let usual = rows("bottom", 200.0, false);
    let foot = rows("bottom", 200.0, true);
    let top = rows("top-start", 100.0, true);
    assert!(usual.1 > 460.0 && foot.1 <= 460.0 && usual.2 && foot.2);
    assert_eq!(foot.0, usual.0);
    assert_eq!(top.0, usual.0 + 100.0);
    // Where it would need more than a third of the sidebar, it isn't there, and the rows are where they always are.
    assert_eq!(rows("bottom", 300.0, true), (usual.0, usual.1, false));
    let wrong = json!({ "stickers": [{ "draw": "own:moon", "on": "sidebar", "keepsClear": "yes" }] });
    let said = agent.says("change_theme", json!({ "changes": wrong, "step": "No" }));
    has(&said, &["keepsClear: it is true or false"]);
}

#[test]
fn settings_are_at_the_foot_of_the_sidebar_over_what_keeps_its_place_clear_and_only_where_there_is_room() {
    let agent = begins();
    let later = json!({ "name": "moon", "svg": MOON, "step": "A moon", "for": "later" });
    agent.says("draw", later);
    // How far down Settings are, with a moon at the foot that is so high.
    let settings = |size: f64, tabs: &str| {
        let moon = json!({
            "draw": "own:moon", "on": "sidebar", "at": "bottom", "x": 0, "y": 0, "size": size, "keepsClear": true,
        });
        agent.changes(&json!({ "stickers": [moon], "tabs": tabs }), "There");
        let words = agent.unsaid(false).words;
        let settings = words.iter().find(|said| said.written.text == "Settings");
        settings.map(|said| said.written.room.y)
    };
    let [low, high] = [settings(20.0, "top"), settings(60.0, "top")].map(|y| y.expect("Settings"));
    assert_eq!(low - high, 40.0);
    // Tabs take up the room that it would need over so large a moon.
    assert_eq!(settings(200.0, "sidebar"), None);
}

#[test]
fn the_check_tells_of_words_that_are_lost_in_what_is_drawn_behind_them_and_where_that_is() {
    let agent = begins();
    let head = "<svg viewBox='0 0 2000 100'><circle cx='900' cy='70' r='30' fill='@accent'/></svg>";
    let dark = json!({ "window": "#101820", "sheet": "#101820", "text": "#f4f4f4" });
    agent.changes(&json!({ "dark": dark, "head": "large" }), "Night");
    agent.says("draw", json!({ "name": "head", "svg": head, "step": "A header" }));
    has_none(&agent.says("check_theme", json!({})), &["drawn behind it"]);
    let unsaid = agent.unsaid(true);
    let mut written = unsaid.words.iter().map(|said| &said.written);
    let name = written.find(|written| written.part == "the header" && written.text == "Studio");
    let room = name.expect("a name").room;
    assert!(!unsaid.svg.contains("Studio"));
    let [x, y, high] = [room.x, room.y, room.high].map(|size| saturating_usize(size.round()));
    let white = [x + 40, y - 2, 30, high + 4];
    *agent.table.pixels.borrow_mut() = Box::new(move |_| black(Some(white)));
    let said = agent.says("check_theme", json!({}));
    let parts = [
        "dark, the header: “Studio”: 1.",
        ", and needs 3, at x ",
        " to ",
        " of the drawing “head”",
    ];
    has(&said, &parts);
    has_none(&said, &["can be seen well"]);
}

#[test]
fn what_the_person_does_meanwhile_is_told_and_only_the_agents_own_steps_are_taken_back() {
    let agent = begins();
    let work = &agent.table.work;
    agent.changes(&json!({ "corners": "round" }), "Round");
    let folders = |theme: &Theme| with_colors(theme, false, [("folder", Some("#aa3355".to_owned()))]);
    drop(work.change("My folders", Box::new(folders), None));
    let told = "The person has changed the look themselves meanwhile: “My folders”";
    has(&agent.says("get_theme", json!({})), &[told]);
    has(&agent.says("undo", json!({})), &["Nothing is taken back"]);
    agent.changes(&json!({ "lines": "bold" }), "Lines");
    agent.changes(&json!({ "depth": "hard" }), "Shadows");
    let undone = agent.says("undo", json!({ "steps": 5 }));
    has(&undone, &["“Shadows”, “Lines”. The step before those isn't yours"]);
    assert_eq!(here_in(&work.history()).expect("a moment").label, "My folders");
    assert_eq!(agent.color(false, "folder").as_deref(), Some("#aa3355"));
    assert_eq!(agent.style("corners"), "round");
    assert_eq!(agent.labels().len(), 5);
    let first = work.history().moments[0].id;
    drop(work.go_to(first));
    let told = "The person has gone back to “As it was” meanwhile";
    has(&agent.says("see_theme", json!({})), &[told]);
}

#[test]
fn the_person_chooses_between_looks_in_time_or_later_and_the_agent_hears_of_it() {
    let agent = begins();
    let asked = &agent.table.asked;
    let dawn = json!({ "name": "Dawn", "changes": { "light": { "window": "#ffd9c0" } } });
    let dusk = json!({ "name": "Dusk", "changes": { "dark": { "window": "#201830" } }, "show": "dark" });
    let looks = |question: &str| json!({ "question": question, "looks": [dawn, dusk] });
    let answers = |nth: usize, look: Option<&str>, words: Option<&str>| {
        let reply = Reply {
            look: look.map(str::to_owned),
            words: words.map(str::to_owned),
        };
        asked.borrow()[nth].answer.give(Ok(reply));
    };
    let answer = agent.calls("let_them_choose", looks("Early or late?"), &Stop::new());
    assert!(!answer.is_there());
    let windows: Vec<(String, Option<String>)> = asked.borrow()[0]
        .looks
        .iter()
        .map(|look| {
            let palette = palette_of(&look.theme, look.is_dark.unwrap_or_default());
            (look.name.clone(), palette.get("window").cloned())
        })
        .collect();
    let window = |name: &str, color: &str| (name.to_owned(), Some(color.to_owned()));
    assert_eq!(windows, [window("Dawn", "#ffd9c0"), window("Dusk", "#201830")]);
    answers(0, None, Some("Later, and with rain"));
    has(&now(answer).text, &["They took none of them", "“Later, and with rain”"]);

    let stops = Stop::new();
    let late = agent.calls("let_them_choose", looks("And now?"), &stops);
    assert!(!late.is_there());
    stops.stop();
    has(&now(late).text, &["hasn't answered yet"]);
    answers(1, Some("Dusk"), None);
    let told = "The person has answered “And now?”. They took “Dusk”";
    has(&agent.says("get_theme", json!({})), &[told]);

    let noon = json!({ "name": "Noon", "changes": { "corners": "spiky" } });
    let wrong = agent.says("let_them_choose", json!({ "question": "Or?", "looks": [noon, dawn] }));
    has(&wrong, &["hasn't seen them yet", "“Noon”"]);
    assert_eq!(asked.borrow().len(), 2);
    assert!(is_same(&agent.table.work.theme(), &plain("")));
}

#[test]
fn the_studios_own_makers_give_a_look_a_drawing_of_each_kind_an_effect_and_the_other_side() {
    let colors = [("window", "#10201a"), ("accent", "#7fd08a")];
    let colors = colors.map(|(key, color)| (key, Some(color.to_owned())));
    let moss = with_colors(&plain("Moss"), true, colors);
    let mut table = Table::new(&plain(""), false);
    table.ideas = Box::new(move |_| vec![moss.clone()]);
    let agent = Agent::at(table);
    let work = &agent.table.work;
    let ideas = agent.says("begin_with", json!({ "words": "moss" }));
    has(&ideas, &["1 “Moss”", "Nothing is changed yet"]);
    assert!(is_same(&work.theme(), &plain("")));
    agent.says("begin_with", json!({ "take": 1, "step": "Moss to begin with" }));
    assert_eq!(agent.color(true, "window").as_deref(), Some("#10201a"));
    for maker in MAKERS {
        let used = maker.uses[0].name();
        let input = json!({ "maker": maker.id, "what": used, "seed": 7, "step": maker.id });
        let text = agent.says("make_drawing", input);
        has(&text, &[&format!("The {used} is drawn, with seed 7")]);
    }
    let input = json!({ "from": "dark", "step": "By day", "show": true });
    agent.says("make_other_side", input);
    assert!(!work.is_dark());
    assert!(agent.color(false, "window").is_some());
    let text = agent.says("add_effect", json!({ "effect": "sepia", "step": "Old paper" }));
    assert!(text.starts_with("The effect is on"));
}

#[test]
fn what_cant_be_read_is_mended_only_if_the_agent_wants_that() {
    let agent = begins();
    let pale = json!({ "light": { "folder": "#fdfdfd", "red": "#ffdddd" } });
    agent.says("change_theme", json!({ "changes": pale, "step": "Pale" }));
    has(&agent.says("check_theme", json!({})), &["Hard to read:"]);
    assert_eq!(agent.labels().len(), 2);
    let mended = agent.says("check_theme", json!({ "mend": true }));
    assert!(mended.starts_with("Mended: "), "{mended}");
    assert_ne!(agent.color(false, "folder").as_deref(), Some("#fdfdfd"));
    assert_eq!(agent.labels(), ["As it was", "Pale", "Readable"]);
}

#[test]
fn a_theme_has_its_name_once_it_is_finished_and_nobody_elses() {
    let agent = begins();
    let work = &agent.table.work;
    let theirs = |_: &Theme| {
        let mut theme = with_style(&plain("Harbor"), [("corners", Some(json!("round")))]);
        theme.insert("author".into(), json!("Somebody"));
        theme
    };
    drop(work.change("Theirs", Box::new(theirs), None));
    let input = json!({ "name": "x".repeat(50), "about": "At www.example.com" });
    has(&agent.says("finish", input), &["more than 40 letters"]);
    assert!(!agent.table.is_done.get() && work.theme()["name"] == "Harbor");
    let input = json!({ "name": " Low Tide ", "about": "Wet sand and a gray sky.", "tags": ["Calm"] });
    has(&agent.says("finish", input), &["It began as “Harbor” by Somebody"]);
    let theme = work.theme();
    let words = ["name", "author", "about", "tags"].map(|key| theme.get(key).cloned());
    let about = Some(json!("Wet sand and a gray sky."));
    assert_eq!(words, [Some(json!("Low Tide")), None, about, Some(json!(["calm"]))]);
    assert!(agent.table.is_done.get());
}

fn styled(theme: &Theme, style: &Json) -> Theme {
    let style: &Map<String, Json> = style.as_object().expect("a style");
    let options: Vec<(&str, Option<Json>)> = style.iter().map(|(key, value)| (&**key, Some(value.clone()))).collect();
    options
        .into_iter()
        .fold(theme.clone(), |theme, option| with_style(&theme, [option]))
}

#[test]
fn what_is_behind_glass_is_drawn_once_more_for_all_parts_that_are_made_of_it() {
    let water = json!({ "sheet": "islands", "tabs": "folder", "address": "pill" });
    let water = styled(&plain("Water"), &water);
    let panes_of = |glass: &str| {
        let theme = styled(&water, &json!({ "glass": glass }));
        let svg = shown_in(&theme, true, &seen_of(&water, true), View::Window).svg;
        let ways = svg.split_once("<clipPath id=\"panes\"><path d=\"");
        let ways = ways
            .and_then(|(_, from)| from.split_once('"'))
            .map_or("", |(ways, _)| ways);
        [ways.matches('M').count(), svg.matches("href=\"#behind\"").count()]
    };
    // The toolbar, then the address and the sidebar, then the files, and their tab, which can't be a part of glass.
    let seen = ["none", "floats", "panels", "all"].map(panes_of);
    assert_eq!(seen, [[0, 0], [1, 2], [3, 2], [5, 2]]);
}

#[test]
fn under_tabs_in_the_title_bar_is_the_address_and_a_toolbar_at_the_top_that_doesnt_float_is_with_it() {
    let starts_of = |style: Json| {
        let bars = json!({ "tabs": "title", "bar": "top", "barAlign": "start" });
        let theme = styled(&styled(&plain(""), &bars), &style);
        let unsaid = unsaid_in(&theme, false, &seen_of(&theme, false), false);
        ["the tabs", "the address", "New folder", "the sidebar"].map(|name| {
            let mut written = unsaid.words.iter().map(|said| &said.written);
            let found = written.find(|written| written.text == name || written.part == name);
            found.expect("words").room
        })
    };
    let [tabs, address, tools, places] = starts_of(json!({ "barShape": "strip" }));
    assert!(tabs.y < address.y && address.y < tools.y && tools.y < places.y && tools.x < RAIL);
    // It isn't in a window whose files are on glass either.
    for style in [
        json!({ "barShape": "floating" }),
        json!({ "barShape": "strip", "glass": "all" }),
    ] {
        let [tabs, address, tools, places] = starts_of(style.clone());
        assert!(tabs.y < address.y && address.y < places.y && tools.x > RAIL, "{style}");
    }
}

#[test]
fn a_picture_that_glint_cant_make_is_no_reason_to_lose_the_step() {
    let mut table = Table::new(&plain(""), false);
    table.png = Box::new(|_| Err(Fault::broken("no")));
    let agent = Agent::at(table);
    let text = agent.says("draw", json!({ "name": "head", "svg": MOON, "step": "A moon" }));
    has(
        &text,
        &["“head” is in the theme and seen", "There is no picture this time"],
    );
    assert_eq!(agent.style("headCover"), "scene");
}

#[test]
fn an_agent_sees_what_the_person_shows_it_and_what_most_of_that_is_made_of() {
    let agent = begins();
    has(&agent.says("see_picture", json!({})), &["shows you no picture"]);
    let color = Main {
        color: "#264653".into(),
        share: 0.634,
    };
    let shown = |name: &str, data: u8, colors: Vec<Main>| Shown {
        name: name.into(),
        data: vec![data],
        colors,
    };
    *agent.table.pictures.borrow_mut() = vec![shown("bay.jpg", 1, vec![color]), shown("wall.png", 2, Vec::new())];
    let answer = agent.uses("see_picture", json!({}));
    let lines = "1. “bay.jpg”, most of it in #264653 (63 %)\n2. “wall.png”";
    assert!(answer.text.ends_with(lines), "{}", answer.text);
    assert_eq!(answer.pictures, [[1], [2]]);
}

#[test]
fn each_tool_has_words_of_its_own_for_the_person_who_watches() {
    let agent = begins();
    let deed = |name: &str| deed_of(name, &json!({}), Side::Light);
    let deeds: BTreeSet<&str> = agent.tools.iter().map(|tool| deed(&tool.name)).collect();
    assert_eq!(deeds.len(), agent.tools.len());
    assert!(!deeds.contains(deed("no_such_tool")));
}

#[test]
fn an_agent_hears_what_is_on_and_what_was_asked_for_before_it_was_stopped() {
    let around = || Around {
        language: "pt-BR".into(),
        is_dark: true,
        has_look: true,
        name: "Harbor".into(),
        ..Around::default()
    };
    let before = vec!["A quiet port".to_owned()];
    let wish = wish_of("  Warmer  ", &Around { before, ..around() });
    assert!(wish.starts_with("Warmer\n"));
    has(
        &wish,
        &["“A quiet port”", "“Harbor” is on", "dark side", "Brazilian Portuguese"],
    );
    let goes_on = Around {
        goes_on: true,
        ..around()
    };
    has_none(&wish_of("Warmer", &goes_on), &["Harbor", "see_picture"]);
    for goes_on in [true, false] {
        let around = Around {
            goes_on,
            has_pictures: true,
            ..around()
        };
        has(&wish_of("Like this", &around), &["call see_picture before"]);
    }
}

#[test]
fn what_a_program_is_told_leads_to_glint_in_the_way_that_each_writes_it() {
    let way = Way {
        command: r"C:\Program Files\Glint\Glint.exe".into(),
        args: vec!["agent".into(), "theme-studio".into()],
    };
    for program in &PROGRAMS {
        let text = program.write(&way);
        match program.language {
            Some("json") => {
                let read: Json = serde_json::from_str(&text).expect("JSON");
                let servers = read["mcpServers"].as_object().expect("servers");
                let server = servers.values().next().expect("a server");
                assert_eq!(server["command"], way.command, "{}", program.id);
                assert_eq!(server["args"], json!(way.args), "{}", program.id);
            }
            Some("toml") => {
                let line = r#"command = "C:\\Program Files\\Glint\\Glint.exe""#;
                assert!(text.lines().any(|one| one == line), "{}", program.id);
            }
            _ => {
                let end = r#" "C:\Program Files\Glint\Glint.exe" agent theme-studio"#;
                assert!(text.ends_with(end), "{}", program.id);
            }
        }
    }
}

#[test]
fn an_agent_that_waits_too_long_hears_that_it_is_to_decide_itself() {
    use crate::sdk::run;
    run::stand_still(0.0);
    let agent = begins();
    let look = |name: &str| json!({ "name": name, "changes": { "corners": "round" } });
    let input = json!({ "question": "Which?", "looks": [look("One"), look("Two")] });
    let answer = agent.calls("let_them_choose", input, &Stop::new());
    run::pass(9.0 * 60_000.0);
    run::until_idle();
    assert!(!answer.is_there());
    run::pass(60_000.0);
    run::until_idle();
    has(&now(answer).text, &["hasn't answered yet", "Decide yourself now"]);
}

/// What stands in for the studio's `Work` keeps what a person sees beside the look.
#[test]
fn a_look_that_is_turned_is_no_step() {
    let work = Held::new(&plain(""), false);
    work.turn(true);
    assert!(work.is_dark());
    assert_eq!(work.labels(), ["As it was"]);
}
