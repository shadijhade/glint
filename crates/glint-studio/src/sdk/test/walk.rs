//! A walk through the studio that its script has gone before. A list says what the person did at each step, and what
//! stands for all that there was then: here the same is done again.

#![expect(clippy::must_use_candidate, reason = "a test that asks for something looks at it")]

use super::{At, File, List, Look, Page, STOPPED, Uses, Window, keeps};
use crate::making::agent::tests::calls::{filled, spotted};
use crate::making::chance::tests::seeds_from;
use crate::making::js;
use crate::making::poster::tests::{THEMES, print_of};
use crate::making::theme::Theme;
use crate::sdk::run;
use crate::sdk::wire::Failure;
use serde_json::{Map, Value as Json, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

/// What a function on the page is called by. Those names are the kit's own.
const CALLS: [&str; 11] = [
    "press", "change", "open", "order", "changed", "drag", "pan", "zoom", "move", "draw", "relight",
];

/// Where the studio may put its files.
const FOLDER: &str = "C:\\Out";

/// What there is on the PC of all walks.
#[derive(Default)]
pub struct World {
    files: BTreeMap<String, File>,
    options: Vec<Json>,
}

impl World {
    /// Takes what a line with this `tag` says. Whether it is one about the PC.
    pub fn takes(&mut self, tag: &str, what: &Json, about: &Json) -> bool {
        let path = || what.as_str().expect("a path").to_owned();
        let along = |at: usize| u32::try_from(about[at].as_u64().expect("a number")).expect("a number");
        match tag {
            "text" => {
                self.files.insert(path(), File::from(about.as_str().expect("a text")));
            }
            "picture" => {
                let pixels = match about[0].as_str() {
                    Some("dusk") => dusk,
                    Some("flag") => flag,
                    _ => spots,
                };
                self.files.insert(path(), File::picture(along(1), along(2), pixels));
            }
            "size" => {
                self.files.get_mut(&path()).expect("a file").size = Some((along(0), along(1)));
            }
            "options" => self.options = about.as_array().expect("options").clone(),
            _ => return false,
        }
        true
    }
}

fn pixels(width: u32, height: u32, of: impl Fn(u32, u32) -> [u32; 4]) -> Vec<u8> {
    let places = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
    places
        .flat_map(|(x, y)| of(x, y))
        .map(|part| u8::try_from(part & 255).unwrap_or(0))
        .collect()
}

fn dusk(width: u32, height: u32) -> Vec<u8> {
    pixels(width, height, |x, y| {
        [
            230 * (height - y) / height,
            120 * x / width + 40,
            200 * y / height + 30,
            255,
        ]
    })
}

fn flag(width: u32, height: u32) -> Vec<u8> {
    let stripes = [[214, 40, 57, 255], [250, 250, 245, 255], [24, 74, 160, 255]];
    pixels(width, height, |_, y| stripes[(3 * y / height) as usize])
}

fn spots(width: u32, height: u32) -> Vec<u8> {
    pixels(width, height, |x, y| {
        let at = (x + 1).wrapping_mul(374_761_393) ^ (y + 1).wrapping_mul(668_265_263);
        [at, at >> 8, at >> 16, if at % 7 == 0 { 0 } else { 255 }]
    })
}

/// What the tools have said to agents, in the order in which those have used them. Of one that isn't done there is its
/// name.
type Told = Rc<RefCell<Vec<Json>>>;

/// Why something has failed, in the words of both studios.
fn failure(why: &str) -> &str {
    let is_picture = why.contains("It is no picture") || why.contains("it is no picture");
    if is_picture { "It is no picture" } else { why }
}

/// What a `tool` has said, as the list has it.
fn told_by(tool: &str, said: Result<String, String>) -> Json {
    match said {
        Ok(text) if js::length(&text) < 200 => json!([tool, text]),
        Ok(text) => json!([tool, print_of(&js::stringify(&json!(text)))]),
        Err(why) => json!([tool, { "fails": failure(&why) }]),
    }
}

/// Does what an agent did that was asked for something: all parts of its `plan`.
async fn follows(plan: Json, told: Told, at: At) -> Result<String, String> {
    for part in plan.as_array().into_iter().flatten() {
        let text = |at: usize| part[at].as_str().unwrap_or_default();
        match text(0) {
            "says" => at.says(text(1)),
            "rests" => run::sleep(part[1].as_f64().expect("a time")).await,
            "uses" => {
                let nth = told.borrow().len();
                told.borrow_mut().push(json!([text(1)]));
                let said = at.call(text(1), filled(&part[2])).await;
                if said.as_ref().is_err_and(|why| why == STOPPED) {
                    return said;
                }
                let said = told_by(text(1), said);
                told.borrow_mut()[nth] = said;
            }
            "ends" => return Ok(text(1).to_owned()),
            _ => return Err(text(1).to_owned()),
        }
    }
    Ok(String::new())
}

/// A walk: the window that it goes through, and the page in it.
pub struct Walk {
    /// The window.
    pub window: Window,
    /// The page.
    pub page: Page,
    /// The files that were there before.
    paths: Vec<String>,
    /// What went on last, if it does so still.
    goes: Option<u64>,
    /// Why the last step failed.
    said: String,
    is_over: bool,
    /// What those agents do that are asked for something next.
    plans: Rc<RefCell<VecDeque<Json>>>,
    told: Told,
    /// The tools that others use, each with its place in what was told.
    used: Vec<(usize, String, Uses)>,
}

/// All that there is after a step.
pub struct State {
    /// The look of the window.
    pub theme: Json,
    /// Whether its dark side is seen.
    pub is_dark: bool,
    /// What is on the page.
    pub page: Json,
    /// What the studio has made of what lies around it.
    pub around: Json,
    /// Why the step failed.
    pub said: String,
}

impl State {
    /// What stands for it in a list.
    pub fn print(&self) -> Json {
        let print = |of: &Json| print_of(&js::stringify(of));
        json!([
            print(&self.theme),
            self.is_dark,
            print(&self.page),
            print(&self.around),
            self.said
        ])
    }

    /// All of it.
    pub fn whole(&self) -> Json {
        json!({
            "theme": self.theme, "isDark": self.is_dark, "page": self.page, "around": self.around, "said": self.said,
        })
    }
}

fn number(json: &Json) -> usize {
    usize::try_from(json.as_u64().expect("a number")).expect("a number")
}

fn themed(json: &Json) -> Vec<Theme> {
    let numbers = json.as_array().expect("numbers").iter();
    numbers
        .enumerate()
        .map(|(nth, at)| {
            let mut theme = THEMES[number(at)].clone();
            theme.insert("name".into(), json!(format!("Theme {}", nth + 1)));
            theme
        })
        .collect()
}

impl Walk {
    /// Begins one in this `world`, as its first line says.
    pub fn new(world: &World, begins: &Json) -> Self {
        seeds_from(begins["seeds"].as_f64().expect("a seed"));
        let look = Look {
            theme: THEMES[number(&begins["first"])].clone(),
            is_dark: begins["isDark"] == true,
            is_windows_dark: begins["isDark"].as_bool(),
            saved: themed(&begins["saved"]),
            shared: themed(&begins["shared"]),
            wallpaper: vec!["#203040", "#c08040", "#e0e0e0"],
            options: world.options.clone(),
            ..Look::default()
        };
        let tab = begins["tab"].as_str().map(|tab| ("tab", json!(tab)));
        let window = Window::new(crate::plugin(), look, keeps(tab));
        {
            let mut files = window.around.files.borrow_mut();
            files.add(FOLDER, File::folder());
            for (path, file) in &world.files {
                files.add(path, file.clone());
            }
            for path in world.files.keys().map(String::as_str).chain([FOLDER]) {
                files.pick(path);
            }
        }
        window.around.files.borrow_mut().drawn =
            Some(|text, width, height| spotted(text, width as usize, height as usize).data.to_vec());
        let (plans, told) = (Rc::<RefCell<VecDeque<Json>>>::default(), Told::default());
        if begins["agents"] == true {
            for (id, name) in [("claude", "Claude Code"), ("codex", "Codex")] {
                let (plans, told) = (Rc::clone(&plans), Rc::clone(&told));
                window.glint.agents.add(id, name, move |_, at| {
                    let plan = plans.borrow_mut().pop_front().unwrap_or_default();
                    follows(plan, Rc::clone(&told), at)
                });
            }
        }
        let page = match begins["command"].as_str() {
            Some(path) => window.begin("picture", &[path]),
            None => window.begin_place("studio"),
        };
        let mut walk = Self {
            paths: world.files.keys().cloned().collect(),
            page,
            window,
            goes: None,
            said: String::new(),
            is_over: false,
            plans,
            told,
            used: Vec::new(),
        };
        walk.hears(walk.page.number);
        walk
    }

    /// Takes the step that a line with this `tag` tells of.
    pub fn takes(&mut self, tag: &str, deed: &Json) {
        self.said.clear();
        match tag {
            "stop" => {
                let call = self.goes.take().expect("something that goes on");
                self.window.glint.tell("cancel", json!({ "id": call }));
                self.window.pass(90.0);
                self.hears(call);
                assert!(self.goes.is_none(), "it never ends");
            }
            "end" => {
                // Nobody hears what a tool still says once the page is gone.
                let before = self.told.borrow().clone();
                self.used.clear();
                if !self.is_over {
                    self.page.close();
                }
                self.is_over = true;
                let is_open = |one: &Json| one.as_array().is_some_and(|one| one.len() == 1);
                let mut told = self.told.borrow_mut();
                for (own, was) in told.iter_mut().zip(before).filter(|(_, was)| is_open(was)) {
                    *own = was;
                }
            }
            "on" => self.window.pass(90.0),
            _ => {
                for call in self.does(deed) {
                    self.hears(call);
                }
                assert_eq!(self.goes.is_some(), tag == "goes", "whether it goes on: {deed}");
            }
        }
        self.asks_those();
    }

    /// Hears what the tools have said that others use.
    fn asks_those(&mut self) {
        self.used.retain(|(nth, tool, uses)| {
            let Some(said) = uses.done() else { return true };
            if !said.as_ref().is_err_and(|why| why == STOPPED) {
                self.told.borrow_mut()[*nth] = told_by(tool, said);
            }
            false
        });
    }

    /// Hears what has come of a `call`.
    fn hears(&mut self, call: u64) {
        match self.window.glint.answered.borrow().get(&call) {
            None => self.goes = Some(call),
            Some(Ok(_) | Err(Failure::Cancelled)) => {}
            Some(Err(Failure::Said(why) | Failure::Refused(why))) => failure(why).clone_into(&mut self.said),
            Some(Err(other)) => self.said = format!("broken: {other:?}"),
        }
    }

    /// Does what a `deed` says. The numbers of the calls that this is.
    fn does(&mut self, deed: &Json) -> Vec<u64> {
        if let Some(how) = deed["use"].as_array() {
            let text = |at: usize| how[at].as_str().expect("a name");
            let nth = self.told.borrow().len();
            self.told.borrow_mut().push(json!([text(1)]));
            let uses = self.window.begins(text(0), text(1), &filled(&how[2]));
            self.used.push((nth, text(1).to_owned(), uses));
        }
        let (page, window) = (&self.page, &self.window);
        {
            let plans = deed["plans"].as_array().into_iter().flatten().cloned();
            *self.plans.borrow_mut() = plans.collect();
            let picks = deed["picks"].as_array().into_iter().flatten();
            *window.around.picks.borrow_mut() = picks.map(|path| path.as_str().map(str::to_owned)).collect();
            window.around.look.borrow_mut().points = deed["points"].as_array().cloned().unwrap_or_default();
        }
        let (what, how) = deed.as_object().and_then(|deed| deed.iter().next()).expect("a deed");
        let text = |at: usize| how[at].as_str().expect("a text");
        let at = |at: usize| number(&how[at]);
        let calls = match what.as_str() {
            "pass" => {
                window.pass(how.as_f64().expect("a time"));
                Vec::new()
            }
            "wear" => {
                window.wear(&THEMES[at(0)], how[1].as_bool());
                Vec::new()
            }
            "use" => Vec::new(),
            "here" => {
                window.has(text(0), how[1] == true);
                Vec::new()
            }
            "sight" => {
                page.is_seen(how == true);
                Vec::new()
            }
            "tab" => vec![page.goes_to(how.as_str().expect("a tab"))],
            "press" => vec![page.starts(how.as_str().expect("a button"))],
            // The wheel has a slider of its own for it.
            "fill" if text(0) == "light" && !page.asks("light") => {
                vec![page.moves("relight", &json!(how[1].as_f64().expect("a number") / 100.0))]
            }
            "fill" => vec![page.fills(text(0), how[1].clone())],
            "tick" => vec![self.list(text(0)).ticking(at(1))],
            "untick" => vec![self.list(text(0)).unticking(at(1))],
            "open" => vec![self.list(text(0)).opening(at(1))],
            "choose" => vec![self.list(text(1)).choosing(text(0), at(2))],
            "order" => {
                let order: Vec<usize> = how[1].as_array().expect("an order").iter().map(number).collect();
                vec![self.list(text(0)).ordering(&order)]
            }
            "move" => {
                let by = json!({ "handle": how[0], "across": how[1], "down": how[2] });
                vec![page.moves("move", &by)]
            }
            "drag" => vec![page.moves("drag", how)],
            "draw" => {
                let parts = how.as_array().expect("lines");
                let drawn = parts.iter().enumerate().map(|(nth, line)| {
                    let by = json!({ "line": line, "begins": nth == 0, "ends": nth + 1 == parts.len() });
                    page.moves("draw", &by)
                });
                drawn.collect()
            }
            "drop" => {
                let paths: Vec<&str> = how.as_array().expect("paths").iter().filter_map(Json::as_str).collect();
                vec![page.drops(&paths)]
            }
            _ => panic!("nobody does that: {deed}"),
        };
        window.glint.settle();
        calls
    }

    /// The tiles or the table that is called `name`, which is an id without its [number](named).
    fn list(&self, name: &str) -> List {
        let ids = self.page.lists();
        let id = ids.iter().find(|id| named(id) == name);
        self.page.list(id.map_or(name, String::as_str))
    }

    /// All that there is now.
    pub fn state(&self) -> State {
        let is_open = !self.is_over && self.window.glint.shown.borrow().contains_key(&self.page.number);
        State {
            theme: worn(js::tidy(Json::Object(self.window.theme()))),
            is_dark: self.window.is_dark(),
            page: if is_open { self.on_page() } else { Json::Null },
            around: self.around(),
            said: self.said.clone(),
        }
    }

    /// What is on the page. The wheel is a surface of Glint's here, and a picture and a slider in the script.
    fn on_page(&self) -> Json {
        let (glint, shown) = (&self.window.glint, self.page.shown());
        let pictures = self.page.pictures();
        let ticked = glint.ticked(self.page.number);
        let ticked = ticked.as_object().into_iter().flatten();
        let ticked: Map<String, Json> = ticked
            .map(|(id, numbers)| (named(id).to_owned(), numbers.clone()))
            .collect();
        let all = json!({
            "title": shown["title"],
            "blocks": blocks_of(&shown["blocks"]),
            "held": glint.held(self.page.number),
            "ticked": ticked,
        });
        even(&js::tidy(all), &pictures)
    }

    /// What the studio has made of what lies around the page.
    fn around(&self) -> Json {
        let (around, glint) = (&self.window.around, &self.window.glint);
        let (look, files) = (around.look.borrow(), around.files.borrow());
        let asked = glint.agents.asked.borrow();
        let asked = asked
            .iter()
            .map(|one| json!([one.agent, one.wish, one.goes_on.as_deref().unwrap_or_default()]));
        let asked: Vec<Json> = asked.collect();
        let mut written: Vec<String> = files.paths();
        written.retain(|path| !self.paths.contains(path));
        written.sort_by(|one, other| js::order(one, other));
        let written: Vec<Json> = written
            .iter()
            .map(|path| json!([path, hash_of_bytes(&files.bytes(path))]))
            .collect();
        let all = json!({
            "saved": look.saved,
            "exported": look.exported,
            "offered": look.offered,
            "opened": *around.opened.borrow(),
            "revealed": *around.revealed.borrow(),
            "copied": *around.copied.borrow(),
            "written": written,
            "notices": self.page.notices(),
            "stored": Json::Object(glint.store.borrow().clone()),
            "asked": asked,
            "told": *self.told.borrow(),
        });
        even(&js::tidy(all), &[])
    }
}

/// The id of some tiles without the number that those have which are others each time: it counts on from page to page.
fn named(id: &str) -> &str {
    match id.rsplit_once(' ') {
        Some((name, _)) if name.starts_with("second ") => name,
        _ => id,
    }
}

fn blocks_of(blocks: &Json) -> Vec<Json> {
    let each = blocks.as_array().into_iter().flatten();
    each.map(|block| {
        if block["surface"]["kind"] == "wheel" {
            let handles = block["surface"]["handles"].as_array().into_iter().flatten();
            let handles: Vec<Json> = handles
                .map(|handle| json!([handle["across"], handle["down"], handle["label"]]))
                .collect();
            return json!({ "wheel": handles });
        }
        if let Some(columns) = block["columns"].as_array() {
            return json!({ "columns": columns.iter().map(blocks_of).collect::<Vec<_>>() });
        }
        let mut block = block.as_object().cloned().unwrap_or_default();
        let is_list = ["tiles", "table"].iter().any(|kind| block.contains_key(*kind));
        let id = block.shift_remove("id").filter(|_| is_list);
        block.extend(id.map(|id| ("id".to_owned(), json!(named(id.as_str().unwrap_or_default())))));
        Json::Object(block)
    })
    .collect()
}

/// The `theme` as Glint has it, with its parts in one order: 1.7.0 keeps the place of an author that it takes away.
fn worn(mut theme: Json) -> Json {
    if let Some(style) = theme["style"].as_object_mut()
        && style
            .get("drawings")
            .and_then(Json::as_object)
            .is_some_and(Map::is_empty)
    {
        style.shift_remove("drawings");
    }
    let parts: BTreeMap<String, Json> = theme.as_object().cloned().unwrap_or_default().into_iter().collect();
    Json::Object(parts.into_iter().collect())
}

/// The theme that a text is which is copied or shown. Glint writes one itself, in an order of its own.
fn read(text: &str) -> Option<Json> {
    let theme = text
        .starts_with('{')
        .then(|| serde_json::from_str::<Json>(text).ok())??;
    (theme["glint"] == "theme").then(|| json!({ "theme": theme }))
}

/// `value` as both studios would write it: without what isn't there, and with its keys in one order.
fn even(value: &Json, pictures: &[u8]) -> Json {
    match value {
        Json::String(text) => match read(text) {
            Some(theme) => even(&theme, pictures),
            None => json!(without_times(text)),
        },
        Json::Array(all) => all.iter().map(|one| even(one, pictures)).collect(),
        Json::Object(all) => {
            // A picture is of a list and a menu is for all rows, unless something else is said.
            // Where a sign has no drawing, 1.7.0 can keep one that is nothing.
            let is_usual = |key: &str, one: &Json| {
                let is_empty = one.as_array().is_some_and(Vec::is_empty);
                let is_drawn = one.as_object().is_none_or(|all| !all.is_empty());
                *one == "list" || (is_empty && matches!(key, "menu" | "without")) || (key == "drawings" && !is_drawn)
            };
            let there = all
                .iter()
                .filter(|(key, one)| !one.is_null() && **one != false && !is_usual(key, one));
            let mut entries: Vec<(&String, Json)> = there
                .map(|(key, one)| {
                    if one.is_string() && CALLS.contains(&key.as_str()) {
                        return (key, json!(true));
                    }
                    if key == "bytes" && one.is_array() {
                        let bytes = pictures.get(number(&one[0])..number(&one[0]) + number(&one[1]));
                        return (key, json!([one[1], hash_of_bytes(bytes.unwrap_or_default())]));
                    }
                    // Nothing of a picture says what its look is called, and 1.7.0 calls the looks otherwise that it
                    // has shown.
                    if key == "look"
                        && let Some(look) = one.as_object()
                    {
                        let is_word = |key: &str| matches!(key, "name" | "author" | "about" | "tags");
                        let look = look.iter().filter(|(key, _)| !is_word(key));
                        let look: Map<String, Json> = look.map(|(key, one)| (key.clone(), one.clone())).collect();
                        return (key, even(&Json::Object(look), pictures));
                    }
                    (key, even(one, pictures))
                })
                .collect();
            entries.sort_by(|(one, _), (other, _)| js::order(one, other));
            let entries = entries.into_iter().map(|(key, one)| (key.clone(), one));
            Json::Object(entries.collect::<Map<String, Json>>())
        }
        other => other.clone(),
    }
}

/// The number of these bytes.
fn hash_of_bytes(bytes: &[u8]) -> u32 {
    let next = |hash: u32, byte: &u8| (hash ^ u32::from(*byte)).wrapping_mul(0x0100_0193);
    bytes.iter().fold(0x811c_9dc5, next)
}

/// `text` with one sign for each time of the day in it: they are written as the person's Windows writes them. Lists of
/// things have one form too.
fn without_times(text: &str) -> String {
    let signs: Vec<char> = text.chars().collect();
    let is_digit = |at: usize| signs.get(at).is_some_and(char::is_ascii_digit);
    // Where the time ends that begins here.
    let time_at = |at: usize| {
        let colon = [at + 2, at + 1]
            .into_iter()
            .find(|colon| (at..*colon).all(is_digit) && signs.get(*colon) == Some(&':'))?;
        let end = colon + 3;
        (colon + 1..end).all(is_digit).then(|| {
            let half = signs.get(end..end + 3).unwrap_or_default();
            let is_half = matches!(half, [' ' | '\u{a0}' | '\u{202f}', 'A' | 'P', 'M']);
            if is_half { end + 3 } else { end }
        })
    };
    let (mut all, mut at) = (String::with_capacity(text.len()), 0);
    while at < signs.len() {
        if let Some(end) = time_at(at) {
            all.push_str("#time");
            at = end;
        } else {
            all.push(signs[at]);
            at += 1;
        }
    }
    all.replace(", and ", " and ")
}
