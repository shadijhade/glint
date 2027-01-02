//! Walks through the pages of a plugin that was a script once: what the person did, what its programs said, and what came of
//! that with the script. A test goes each way again and compares.

#![expect(clippy::must_use_candidate, reason = "a test that asks for something looks at it")]

use super::files::File;
use super::window::{Page, Window};
use crate::js;
use crate::run;
use crate::serve::Plugin;
use crate::unpack::{MOST, Wrapped, unpack};
use crate::wire::Failure;
use serde_json::{Map, Value as Json, json};
use std::collections::BTreeMap;

/// A text that was written down, by itself or as the "text" of something, or bytes in base64.
pub fn bytes_of(written: &Json) -> Vec<u8> {
    match written["base64"].as_str() {
        Some(packed) => js::from_base64(packed).expect("bytes in base64"),
        None => written["text"]
            .as_str()
            .or_else(|| written.as_str())
            .unwrap_or_default()
            .as_bytes()
            .to_vec(),
    }
}

/// What a page is, with numbers in the place of the names that only the plugin knows, and with how long the bytes of its
/// pictures are in the place of where they stand.
pub fn tidied(page: &Json) -> Json {
    tidy(page, &mut BTreeMap::new())
}

fn tidy(value: &Json, names: &mut BTreeMap<String, usize>) -> Json {
    const NAMED: [&str; 7] = ["press", "change", "changed", "drag", "pan", "zoom", "order"];
    match value {
        Json::Array(list) => list.iter().map(|one| tidy(one, names)).collect(),
        Json::Object(pairs) => {
            let mut keys: Vec<&String> = pairs.keys().collect();
            keys.sort();
            let kept = keys.into_iter().filter(|key| {
                let nothing = match key.as_str() {
                    "off" => json!(false),
                    "without" => json!([]),
                    "alt" => json!(""),
                    _ => return true,
                };
                pairs[*key] != nothing
            });
            let mut tidied = Map::new();
            for key in kept {
                let one = match &pairs[key] {
                    Json::String(name) if NAMED.contains(&&**key) => {
                        let next = names.len();
                        json!(format!("#{}", names.entry(name.clone()).or_insert(next)))
                    }
                    Json::Array(place) if key == "bytes" && place.len() == 2 => place[1].clone(),
                    other => tidy(other, names),
                };
                tidied.insert(key.clone(), one);
            }
            Json::Object(tidied)
        }
        other => other.clone(),
    }
}

/// Where two values differ, and how.
pub fn difference(own: &Json, gold: &Json, at: &str) -> Option<String> {
    match (own, gold) {
        (Json::Array(one), Json::Array(other)) if one.len() == other.len() => {
            let mut pairs = one.iter().zip(other).enumerate();
            pairs.find_map(|(number, (one, other))| difference(one, other, &format!("{at}[{number}]")))
        }
        (Json::Object(one), Json::Object(other)) if one.keys().eq(other.keys()) => {
            let mut pairs = one.iter().zip(other.values());
            pairs.find_map(|((key, one), other)| difference(one, other, &format!("{at}.{key}")))
        }
        (one, other) => (one != other).then(|| format!("{at}: {one}\nand the script had {other}")),
    }
}

/// What the script has asked its programs in a step and nobody has asked here yet, and what was asked here that it hasn't.
#[derive(Debug, Default)]
pub struct Calls {
    left: Vec<Json>,
    strange: Vec<String>,
}

impl Calls {
    /// Those of a step.
    pub fn of(step: &Json) -> Self {
        Self {
            left: step["calls"].as_array().cloned().unwrap_or_default(),
            strange: Vec::new(),
        }
    }

    /// What was answered when all was as in `asked`. Without an "input" there is none.
    pub fn answer(&mut self, asked: &Json) -> Option<Json> {
        let asked_for = asked.as_object().expect("what was asked");
        let text = |value: &Json| value.as_str().unwrap_or_default().to_owned();
        let is_asked = |call: &Json| {
            asked_for.iter().all(|(key, value)| match &**key {
                "input" => text(&call[key]) == text(value),
                _ => call[key] == *value,
            })
        };
        let at = self.left.iter().position(is_asked);
        if at.is_none() {
            self.strange.push(asked.to_string());
        }
        at.map(|at| self.left.remove(at))
    }

    /// What was asked otherwise than by the script, if anything was.
    pub fn wrong(&self) -> Option<String> {
        let strange = self.strange.first();
        let strange = strange.map(|asked| format!("the script hasn't asked {asked}"));
        strange.or_else(|| {
            self.left
                .first()
                .map(|left| format!("nobody has asked {}", left["args"]))
        })
    }
}

/// Does what the person did on the `page`, and gives the number of the call: `["press", "Cut"]`, `["fill", "to", 20]`,
/// `["tick", [0, 2]]`, which is in the first list that can be ticked unless another one is named behind that.
///
/// # Panics
///
/// When nobody can do that there.
pub fn goes(window: &Window, page: &Page, does: &Json) -> u64 {
    let text = |at: usize| does[at].as_str().unwrap_or_default();
    let row = |at: usize| usize::try_from(does[at].as_u64().unwrap_or(0)).unwrap_or(0);
    let rows = || -> Vec<usize> { serde_json::from_value(does[1].clone()).unwrap_or_default() };
    // The first list with which the person can do this, or the one that is named, and what it says of that.
    let list = |can: &str| {
        let blocks = page.blocks();
        let named = does[2].as_str().filter(|_| can == "pick");
        let found = blocks
            .iter()
            .filter(|block| named.is_none_or(|id| block["id"] == id))
            .find_map(|block| {
                let kinds = ["table", "tiles"].map(|kind| &block[kind][can]);
                let way = kinds.into_iter().find(|way| !way.is_null())?;
                Some((block["id"].as_str().unwrap_or_default().to_owned(), way.clone()))
            });
        found.unwrap_or_else(|| panic!("there is nothing to {can} on the page"))
    };
    match text(0) {
        "press" => page.starts(text(1)),
        "fill" => page.fills(text(1), does[2].clone()),
        "open" => page.list(&list("open").0).opening(row(1)),
        "choose" => page.list(&list("menu").0).choosing(text(1), row(2)),
        "order" => page.list(&list("order").0).ordering(&rows()),
        what @ ("tick" | "untick") => {
            let (id, pick) = list("pick");
            let (rows, ticked) = (rows(), page.list(&id).ticked());
            let mut numbers: Vec<usize> = match (what, pick == "one") {
                ("tick", true) => rows.last().copied().into_iter().collect(),
                ("tick", false) => [rows, ticked].concat(),
                _ => ticked.into_iter().filter(|number| !rows.contains(number)).collect(),
            };
            numbers.sort_unstable();
            numbers.dedup();
            window.glint.tick(page.number, &id, &numbers)
        }
        other => panic!("nobody does this: {other}"),
    }
}

/// Where what has come of a `call` on the `page` isn't what it was with the script: why it failed, whether the page is open,
/// what stands there and what the person was told.
///
/// # Panics
///
/// When the call goes on still.
pub fn compares(window: &Window, page: &Page, call: u64, step: &Json) -> Option<String> {
    let answered = window.glint.answered.borrow().get(&call).cloned();
    let failed = match answered.expect("it has ended") {
        Ok(_) => Json::Null,
        Err(_) => json!(page.failed(call).split('\n').next()),
    };
    let told = window.glint.told.borrow();
    let is_closed = told
        .iter()
        .any(|(method, params)| method == "close" && params["page"] == page.number);
    let is_shown = window.glint.shown.borrow().contains_key(&page.number);
    let shown = || difference(&tidied(&page.shown()), &tidied(&step["page"]), "page");
    difference(&failed, &step["failed"], "the failure")
        .or_else(|| difference(&json!(is_shown && !is_closed), &step["isOpen"], "whether it is open"))
        .or_else(|| if step["isOpen"] == true { shown() } else { None })
        .or_else(|| difference(&json!(page.notices()), &step["notices"], "the notices"))
}

/// What a button does with the page, which Glint does by itself: whether that is all that it does, and whether the page closes
/// once the plugin has done its part.
fn closes(window: &Window, page: &Page, label: &str) -> (bool, bool) {
    let buttons = window.glint.buttons(page.number);
    let button = buttons.iter().find(|button| button["label"] == label);
    button.map_or((false, false), |button| {
        (button["press"].is_null(), button["closes"] == true)
    })
}

/// A text as Glint shows it where there is room for so many signs: with a sign in the place of what is left out.
fn shortened(text: &str, most: usize) -> String {
    let signs: Vec<char> = text.chars().collect();
    if signs.len() <= most {
        return text.to_owned();
    }
    let end = (most - 1) * 2 / 5;
    let begins: String = signs[..most - 1 - end].iter().collect();
    let ends: String = signs[signs.len() - end..].iter().collect();
    format!("{}…{}", begins.trim_end(), ends.trim_start())
}

/// A number that stands for some bytes.
pub fn sum_of(bytes: &[u8]) -> u32 {
    let one = |sum: u32, byte: &u8| (sum ^ u32::from(*byte)).wrapping_mul(16_777_619);
    bytes.iter().fold(2_166_136_261, one)
}

/// The same without the numbers of the temporary folders, which are others than with the script.
fn unnumbered(text: &str) -> String {
    const FOLDER: &str = "\\Temp\\glint-";
    let mut pieces = text.split(FOLDER);
    let mut all = pieces.next().unwrap_or_default().to_owned();
    for piece in pieces {
        all.push_str(FOLDER);
        all.push_str(piece.trim_start_matches(|digit: char| digit.is_ascii_digit()));
    }
    all
}

/// Paths and texts with them, as both sides have them. In which order the `paths` were written down says nothing.
fn plainly(key: &str, value: &Json) -> Json {
    match value {
        Json::String(text) => unnumbered(text).into(),
        Json::Array(list) => {
            let mut list: Vec<Json> = list.iter().map(|one| plainly("", one)).collect();
            if matches!(key, "paths" | "downloads") {
                list.sort_by(|one, other| {
                    js::order(one.as_str().unwrap_or_default(), other.as_str().unwrap_or_default())
                });
            }
            Json::Array(list)
        }
        Json::Object(pairs) => {
            let pairs = pairs.iter().map(|(key, value)| (unnumbered(key), plainly("", value)));
            Json::Object(pairs.collect())
        }
        other => other.clone(),
    }
}

/// Somebody who goes through the pages of a plugin as they once went through those of its script.
pub struct Walk {
    /// The window that they are in front of.
    pub window: Window,
    page: Option<Page>,
    /// The number of the last search.
    search: u64,
    /// The numbers of the steps that they agree to, for each plan that they are shown.
    agreed: Vec<Vec<usize>>,
}

impl Walk {
    /// At the beginning of a `walk`, in a window of its "language" on a PC with its "files". Each of these was written down as
    /// something that `bytes` can read, and folders as nothing or with "isFolder". One that is the "sameAs" another is a second
    /// name of that. The plugin has "stored" something before, and the person has "picked" folders for it and will pick others
    /// in "picks". If there is a "now", it is always that moment.
    pub fn begin(plugin: Plugin, may: &Json, walk: &Json, bytes: impl Fn(&Json) -> Vec<u8>) -> Self {
        let language = walk["language"].as_str().unwrap_or("en");
        let about = json!({ "language": language, "isRightToLeft": matches!(language, "ar" | "he") });
        let window = Window::open(plugin, may, about);
        for (path, about) in walk["files"].as_object().into_iter().flatten() {
            let path = path.trim_end_matches('\\');
            if let Some(other) = about["sameAs"].as_str() {
                window.around.files.borrow_mut().link(other, path);
                continue;
            }
            let mut file = if about.is_null() || about["isFolder"] == true {
                File::folder()
            } else {
                File::of_bytes(bytes(about))
            };
            file.modified = about["modified"].as_u64();
            file.is_online = about["isOnline"] == true;
            file.is_hidden = about["isHidden"] == true;
            file.is_link = about["isLink"] == true;
            let side = |key: &str| about[key].as_u64().and_then(|side| u32::try_from(side).ok());
            file.size = side("width").zip(side("height"));
            file.pages = side("pages");
            file.length = about["size"].as_u64();
            file.fails = about["fails"].as_str().map(str::to_owned);
            window.around.files.borrow_mut().add(path, file);
        }
        let paths = |key: &str| walk[key].as_array().into_iter().flatten();
        for path in paths("picked").filter_map(Json::as_str) {
            window.around.files.borrow_mut().pick(path);
        }
        let picks = paths("picks").map(|path| path.as_str().map(str::to_owned));
        window.around.picks.borrow_mut().extend(picks);
        let stored = walk["stored"].as_object().cloned().unwrap_or_default();
        window.glint.store.borrow_mut().extend(stored);
        if let Some(now) = walk["now"].as_f64() {
            run::stand_still(now);
        }
        Self {
            window,
            page: None,
            search: 0,
            agreed: serde_json::from_value(walk["agreed"].clone()).unwrap_or_default(),
        }
    }

    /// Does one step, and says where that isn't as it was with the script: `["run", "convert", "C:\\a.eml"]`, or what [`goes`]
    /// does with a page, where a list that is opened stands by its name.
    pub fn goes(&mut self, step: &Json) -> Option<String> {
        let does = step["does"].as_array().expect("a step");
        let text = |at: usize| does.get(at).and_then(Json::as_str).unwrap_or_default();
        let number = |at: usize| usize::try_from(does[at].as_u64().unwrap_or(0)).unwrap_or(0);
        let texts: Vec<&str> = does.iter().filter_map(Json::as_str).collect();
        let plans = self.window.around.plans.borrow().len();
        *self.window.around.agrees.borrow_mut() = self.agreed.get(plans).cloned();
        // Only one page is open at a time.
        let is_first = matches!(
            text(0),
            "run" | "preview" | "place" | "columns" | "marks" | "search" | "found"
        );
        if is_first && let Some(page) = self.page.take() {
            page.close();
        }
        let mut ends = false;
        let call = match text(0) {
            "columns" => return self.columns(text(1), &step["came"]),
            "marks" => return self.marks(text(1), text(2), &step["came"]),
            "search" => return self.searches(text(1), text(2), &step["came"]),
            "tool" => return self.uses(text(1), &does[2], step),
            "found" => self.shows(self.window.choose(self.search, number(1))),
            "run" => self.shows(self.window.begin(text(1), &texts[2..])),
            "preview" => self.shows(self.window.begin_preview(text(1), text(2))),
            "place" => self.shows(self.window.begin_place(text(1))),
            what => {
                let page = self.page.as_ref().expect("a page is open");
                if what == "press" {
                    let is_all;
                    (is_all, ends) = closes(&self.window, page, text(1));
                    if is_all {
                        page.close();
                        return None;
                    }
                }
                match what {
                    "tab" => page.goes_to(text(1)),
                    "drop" => page.drops(&texts[1..]),
                    "open" => page.list(text(1)).opening(number(2)),
                    "choose" => page.list(text(1)).choosing(text(2), number(3)),
                    _ => goes(&self.window, page, &step["does"]),
                }
            }
        };
        let is_done = matches!(self.window.glint.answered.borrow().get(&call), Some(Ok(_)));
        if let Some(page) = self.page.as_ref().filter(|_| ends && is_done) {
            page.close();
        }
        self.differs(call, step, is_first)
    }

    fn shows(&mut self, page: Page) -> u64 {
        let number = page.number;
        self.page = Some(page);
        number
    }

    fn columns(&self, path: &str, came: &Json) -> Option<String> {
        let gold = came.as_object().cloned().unwrap_or_default();
        let names: Vec<&str> = gold.keys().map(String::as_str).collect();
        let values = self.window.columns(&names, &[path]).swap_remove(0);
        let own: Map<String, Json> = names.iter().map(|name| (*name).to_owned()).zip(values).collect();
        difference(&Json::Object(own), came, "the columns")
    }

    fn marks(&self, name: &str, path: &str, came: &Json) -> Option<String> {
        let mut marks = self.window.marks(name, path).expect("the marks");
        for (name, mark) in &mut marks {
            let most = if name == "." { 40 } else { 12 };
            mark["text"] = shortened(mark["text"].as_str().unwrap_or_default(), most).into();
        }
        difference(&Json::Object(marks), came, "the marks")
    }

    fn searches(&mut self, name: &str, text: &str, came: &Json) -> Option<String> {
        let (search, found) = self.window.search(name, text).expect("what was found");
        self.search = search;
        difference(&Json::Array(found), came, "what was found")
    }

    /// An agent uses a tool of the page, which changes that.
    fn uses(&self, tool: &str, input: &Json, step: &Json) -> Option<String> {
        let said = match self.window.uses("An agent", tool, input) {
            Ok(text) => json!({ "text": text }),
            Err(why) => json!({ "text": why, "fails": true }),
        };
        let page = self.page.as_ref().expect("a page is open");
        let shown = || {
            let gold = step.get("page")?;
            difference(&tidied(&page.shown()), &tidied(gold), "the page")
        };
        difference(&said, &step["came"], "the answer").or_else(shown)
    }

    /// Where something isn't as it was after the same step with the script. Only what had changed there was written down. No page
    /// is open if its `first` call has failed.
    fn differs(&self, call: u64, step: &Json, is_first: bool) -> Option<String> {
        let (glint, around) = (&self.window.glint, &self.window.around);
        let page = self.page.as_ref().expect("a page is open");
        let failed = match glint.answered.borrow().get(&call).expect("it has ended") {
            Err(failure) if *failure != Failure::Cancelled => json!(page.failed(call).split('\n').next()),
            _ => Json::Null,
        };
        let told = glint.told.borrow();
        let of_page = |method: &str| {
            let own = told
                .iter()
                .filter(|(own, params)| own == method && params["page"] == page.number);
            own.map(|(_, params)| params.clone()).collect::<Vec<Json>>()
        };
        let has_begun = !is_first || failed.is_null();
        let is_shown = glint.shown.borrow().contains_key(&page.number);
        let is_open = has_begun && is_shown && of_page("close").is_empty();
        let far = of_page("progress").into_iter().map(|mut far| {
            far.as_object_mut().and_then(|far| far.remove("page"));
            js::tidy(far)
        });
        let plans = around.plans.borrow();
        let plans = plans
            .iter()
            .map(|(title, steps)| json!({ "title": title, "steps": steps }));
        let files = around.files.borrow();
        let (paths, mut own) = (files.paths(), Map::new());
        let written = step["files"].as_object().into_iter().flatten().map(|(path, _)| {
            let path = unnumbered(path);
            let own = paths.iter().find(|own| unnumbered(own) == path);
            let sum = own
                .map(|own| files.bytes(own))
                .map(|bytes| (bytes.len(), sum_of(&bytes)));
            (path, json!(sum))
        });
        own.insert("files".into(), Json::Object(written.collect()));
        own.insert("notices".into(), json!(page.notices()));
        own.insert("progress".into(), far.collect());
        own.insert("copied".into(), json!(*around.copied.borrow()));
        own.insert("opened".into(), json!(*around.opened.borrow()));
        own.insert("revealed".into(), json!(*around.revealed.borrow()));
        own.insert("downloads".into(), json!(files.downloads()));
        own.insert("plans".into(), plans.collect());
        own.insert("paths".into(), json!(paths));
        own.insert("stored".into(), json!(*glint.store.borrow()));
        if is_open {
            own.insert("page".into(), tidied(&page.shown()));
        }
        difference(&plainly("", &failed), &plainly("", &step["failed"]), "the failure")
            .or_else(|| difference(&json!(is_open), &step["isOpen"], "whether it is open"))
            .or_else(|| {
                own.iter().find_map(|(key, own)| {
                    let gold = step.get(key)?;
                    let gold = if key == "page" { &tidied(gold) } else { gold };
                    difference(&plainly(key, own), &plainly(key, gold), key)
                })
            })
    }
}

/// Goes each of the walks that are `packed` with zlib, as `begin` begins it, and says of those that went otherwise than with the
/// script how they did.
pub fn wrong(packed: &[u8], begin: impl Fn(&Json) -> Walk) -> Vec<String> {
    let unpacked = unpack(packed, Wrapped::Zlib, MOST);
    let walks: Vec<Json> = serde_json::from_slice(&unpacked.bytes).expect("the walks");
    assert!(walks.len() > 20, "{} walks", walks.len());
    let wrong = walks.iter().filter_map(|walk| {
        let mut own = begin(walk);
        let mut steps = walk["steps"].as_array().into_iter().flatten().enumerate();
        steps.find_map(|(number, step)| {
            let how = own.goes(step)?;
            Some(format!("walk {}, step {number} {}: {how}", walk["seed"], step["does"]))
        })
    });
    wrong.collect()
}
