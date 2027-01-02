//! A window of Glint with the plugin in it, and the person in front of it: what they press, fill in and tick, and what
//! comes of that in the look, in the files and in what the plugin keeps.

#![expect(clippy::must_use_candidate, reason = "a test that asks for something looks at it")]

use super::around::{Others, Programs};
use super::files::{Answer, Files};
use super::{Glint, Uses, flat};
use crate::serve::{Plugin, Times};
use crate::wire::Failure;
use glint_model::plugins::page::Drops;
use serde_json::{Map, Value as Json, json};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;

/// How often one function can open something, copy it or ask the person.
const MOST_ACTS: usize = 10;

/// What none of the person's presses is: they have filled in something, moved it, or another look is there.
const IN_PASSING: [&str; 9] = [
    "change", "move", "relight", "order", "look", "draw", "drag", "pan", "zoom",
];

/// What the window looks like, for a plugin that has to do with that.
pub trait Looks: Default + 'static {
    /// What Glint says to `look.<what>`.
    ///
    /// # Errors
    ///
    /// Why it says nothing.
    fn says(&mut self, what: &str, params: &Json) -> Result<Json, Failure>;

    /// The theme that the window has.
    fn theme(&self) -> Map<String, Json>;

    /// Whether the dark side of it is seen.
    fn is_dark(&self) -> bool;

    /// The window has this `theme` from now on, on its dark side if `is_dark` says so, or else on the one that is seen.
    fn wears(&mut self, theme: &Map<String, Json>, is_dark: Option<bool>);
}

/// The look of a window in which no plugin has to do with it.
#[derive(Debug, Default, Clone, Copy)]
pub struct Plain;

impl Looks for Plain {
    fn says(&mut self, what: &str, _: &Json) -> Result<Json, Failure> {
        Err(Failure::Refused(format!(
            "look.{what}: nothing in \"may\" lets the plugin see the look"
        )))
    }

    fn theme(&self) -> Map<String, Json> {
        Map::new()
    }

    fn is_dark(&self) -> bool {
        false
    }

    fn wears(&mut self, _: &Map<String, Json>, _: Option<bool>) {}
}

/// What there is in the window beside the pages.
#[derive(Default)]
pub struct Around<L = Plain> {
    /// The look, and the themes.
    pub look: RefCell<L>,
    /// The files on the PC.
    pub files: RefCell<Files>,
    /// The programs on it.
    pub programs: RefCell<Programs>,
    /// The other computers that there are.
    pub others: RefCell<Others>,
    /// The passwords and keys that Windows keeps for the plugin.
    pub secrets: RefCell<BTreeMap<String, String>>,
    /// The plans that the person was shown: the title and the steps of each.
    pub plans: RefCell<Vec<(String, Vec<Json>)>>,
    /// Which steps of a plan they agree to, by their numbers. All, if nothing is said.
    pub agrees: RefCell<Option<Vec<usize>>>,
    /// How often the thumbnails were to be drawn anew.
    pub renewals: Cell<usize>,
    /// The paths of what the person picks next, when the plugin asks for a file or a folder. They can pick nothing.
    pub picks: RefCell<VecDeque<Option<String>>>,
    /// What the plugin has opened, shown and copied for them.
    pub opened: RefCell<Vec<String>>,
    /// See `opened`.
    pub revealed: RefCell<Vec<String>>,
    /// See `opened`.
    pub copied: RefCell<Vec<String>>,
    /// How often the plugin has done something in the window since the last press.
    acts: Cell<usize>,
}

/// A window of Glint with the plugin in it.
pub struct Window<L = Plain> {
    /// Glint, as the plugin sees it.
    pub glint: Rc<Glint>,
    /// All else that is in the window.
    pub around: Rc<Around<L>>,
}

impl<L> Clone for Window<L> {
    fn clone(&self) -> Self {
        Self {
            glint: Rc::clone(&self.glint),
            around: Rc::clone(&self.around),
        }
    }
}

impl Window {
    /// A window in which Glint has just started the `plugin`, which `may` do what its `plugin.json` says of that. Glint says
    /// this `about` itself: its `language`, its `region`.
    pub fn open(plugin: Plugin, may: &Json, about: Json) -> Self {
        let around = Around {
            files: RefCell::new(Files::with(may)),
            ..Around::default()
        };
        Self::with(plugin, around, about)
    }
}

impl<L: Looks> Window<L> {
    /// A window with this `look`, in which Glint has just started the `plugin`. The plugin `keeps` this from before.
    pub fn new(plugin: Plugin, look: L, keeps: Json) -> Self {
        let around = Around {
            look: RefCell::new(look),
            ..Around::default()
        };
        let window = Self::with(plugin, around, json!({}));
        if let Json::Object(keeps) = keeps {
            window.glint.store.borrow_mut().extend(keeps);
        }
        window
    }

    fn with(plugin: Plugin, around: Around<L>, about: Json) -> Self {
        let glint = Glint::start_with(plugin, Times::at_once(), about);
        let around = Rc::new(around);
        let (held, there) = (Rc::downgrade(&glint), Rc::clone(&around));
        glint.answers(move |method, params, bytes| there.answers(&held, method, params, bytes));
        glint.agents.begin();
        Self { glint, around }
    }

    /// An agent that the person has connected uses a `tool`. What that says to it, or why it does nothing.
    pub fn uses(&self, agent: &str, tool: &str, input: &Json) -> Result<String, String> {
        let uses = self.begins(agent, tool, input);
        self.glint.settle();
        uses.said()
    }

    /// The same, and nothing has gone on yet.
    pub fn begins(&self, agent: &str, tool: &str, input: &Json) -> Uses {
        self.glint.agents.begins(agent, tool, input)
    }

    /// An agent that the person has connected is here from now on, or is gone.
    pub fn has(&self, agent: &str, is_here: bool) {
        if is_here {
            self.glint.agents.comes(agent);
        } else {
            self.glint.agents.goes(agent);
        }
        self.glint.settle();
    }

    /// The page of the plugin's place that is called `name`, once that is open.
    pub fn place(&self, name: &str) -> Page<L> {
        self.opens("place", name, &[])
    }

    /// Lets so many `parts` come of what the program says that was begun with this `command`, when [all of them are
    /// held](super::Programs::are_held). Its end is the last part. Whether such a program waits: nobody may want it any more.
    pub fn lets(&self, command: &str, parts: usize) -> bool {
        self.lets_in(None, command, parts)
    }

    /// The same for the one that runs in this `folder`: several can have been begun with the same command.
    pub fn lets_in(&self, folder: Option<&str>, command: &str, parts: usize) -> bool {
        let is_there = self.around.programs.borrow_mut().let_come(command, folder, parts);
        self.glint.reads_again(None);
        self.glint.settle();
        is_there
    }

    /// The page of the command that is called `name`, on what is at `paths`.
    pub fn run(&self, name: &str, paths: &[&str]) -> Page<L> {
        let page = self.begin(name, paths);
        page.checks(page.number);
        page
    }

    /// The same, whether or not something came of it.
    pub fn begin(&self, name: &str, paths: &[&str]) -> Page<L> {
        self.begins_page("command", name, paths)
    }

    /// The page of the plugin's place that is called `name`, whether or not something came of it.
    pub fn begin_place(&self, name: &str) -> Page<L> {
        self.begins_page("place", name, &[])
    }

    /// The page of the preview that is called `name`, of the file at `path`.
    pub fn preview(&self, name: &str, path: &str) -> Page<L> {
        self.opens("preview", name, &[path])
    }

    /// The same, whether or not something came of it.
    pub fn begin_preview(&self, name: &str, path: &str) -> Page<L> {
        self.begins_page("preview", name, &[path])
    }

    fn opens(&self, kind: &str, name: &str, paths: &[&str]) -> Page<L> {
        let page = self.begins_page(kind, name, paths);
        page.checks(page.number);
        page
    }

    fn begins_page(&self, kind: &str, name: &str, paths: &[&str]) -> Page<L> {
        let number = self.glint.next();
        let items = self.around.files.borrow_mut().give(number, paths);
        self.glint
            .call_as(number, kind, json!({ "name": name, "items": items }));
        self.page_at(number)
    }

    /// What the plugin answers to `method` about what is at `paths`, which somebody sees in a folder that is open.
    fn shown(&self, method: &str, paths: &[&str], params: impl FnOnce(Vec<Json>) -> Json) -> Result<Json, Failure> {
        let number = self.glint.next();
        let items = self.around.files.borrow_mut().show(number, paths);
        self.glint.call_as(number, method, params(items));
        let answer = self.glint.answered.borrow().get(&number).cloned();
        self.around.files.borrow_mut().takes_back(number);
        answer.unwrap_or_else(|| panic!("it goes on: {:?}", self.glint.open.borrow()))
    }

    /// What the columns with these `names` have for the files at `paths`: a list for each.
    pub fn columns(&self, names: &[&str], paths: &[&str]) -> Vec<Vec<Json>> {
        let answer = self.shown("columns", paths, |items| json!({ "names": names, "items": items }));
        serde_json::from_value(answer.expect("a column never fails")).expect("a list for each file")
    }

    /// The marks of what is in the folder at `path`, by the names there, each as the plugin has written it, for a Glint that
    /// doesn't ask for the rest.
    ///
    /// # Errors
    ///
    /// Why there are none.
    pub fn marks(&self, name: &str, path: &str) -> Result<Map<String, Json>, Failure> {
        let answer = self.shown("marks", &[path], |items| json!({ "name": name, "folder": items[0] }))?;
        Ok(answer.as_object().cloned().unwrap_or_default())
    }

    /// The same for one that does.
    ///
    /// # Errors
    ///
    /// Why there are none.
    pub fn marks_so_far(&self, name: &str, path: &str) -> Result<Map<String, Json>, Failure> {
        let params = |items: Vec<Json>| json!({ "name": name, "folder": items[0], "asksAgain": true });
        let answer = self.shown("marks", &[path], params)?;
        Ok(answer.as_object().cloned().unwrap_or_default())
    }

    /// The thumbnail of the file at `path`: the picture as the plugin has written it, and its bytes.
    ///
    /// # Errors
    ///
    /// Why there is none.
    pub fn thumbnail(&self, name: &str, path: &str) -> Result<Option<(Json, Vec<u8>)>, Failure> {
        let params = |items: Vec<Json>| json!({ "name": name, "item": items[0], "size": 256 });
        let answer = self.shown("thumbnail", &[path], params)?;
        let bytes = self.glint.bytes.borrow().clone();
        Ok((!answer.is_null()).then(|| (answer, bytes.to_vec())))
    }

    /// What the plugin finds for a `text` in Ctrl+K, as it has written it, and the number of the search.
    ///
    /// # Errors
    ///
    /// Why it finds nothing.
    pub fn search(&self, name: &str, text: &str) -> Result<(u64, Vec<Json>), Failure> {
        let number = self.glint.next();
        self.around.files.borrow_mut().give(number, &[]);
        self.glint
            .call_as(number, "search", json!({ "name": name, "text": text }));
        let answer = self.glint.answered.borrow().get(&number).cloned();
        self.around.files.borrow_mut().takes_back(number);
        let found = answer.unwrap_or_else(|| panic!("it goes on: {:?}", self.glint.open.borrow()))?;
        Ok((number, found.as_array().cloned().unwrap_or_default()))
    }

    /// The page that the person gets when they choose what is in the place `at` among what this `search` has found.
    pub fn choose(&self, search: u64, at: usize) -> Page<L> {
        let number = self.glint.next();
        self.around.files.borrow_mut().give(number, &[]);
        self.glint
            .call_as(number, "found", json!({ "search": search, "at": at }));
        let page = self.page_at(number);
        page.checks(number);
        page
    }

    fn page_at(&self, number: u64) -> Page<L> {
        Page {
            window: self.clone(),
            number,
        }
    }

    /// The look of the window: a theme.
    pub fn theme(&self) -> Map<String, Json> {
        self.around.look.borrow().theme()
    }

    /// Whether the dark side of it is seen.
    pub fn is_dark(&self) -> bool {
        self.around.look.borrow().is_dark()
    }

    /// What the theme of the window says at `place`: "/style/corners", "/style/stickers/0/draw".
    pub fn at(&self, place: &str) -> Json {
        let theme = self.theme();
        let mut at = place.split('/').skip(1);
        let first = at.next().and_then(|key| theme.get(key));
        let found = at.fold(first, |found, key| match found? {
            Json::Array(list) => list.get(key.parse::<usize>().ok()?),
            found => found.get(key),
        });
        found.cloned().unwrap_or(Json::Null)
    }

    /// The look of the window becomes `theme`, on its dark side if `is_dark` says so, or else on the one that is seen.
    /// The pages hear of it.
    pub fn wear(&self, theme: &Map<String, Json>, is_dark: Option<bool>) {
        self.around.look.borrow_mut().wears(theme, is_dark);
        let pages: Vec<u64> = self.glint.shown.borrow().keys().copied().collect();
        for page in pages {
            let page = self.page_at(page);
            let blocks = page.blocks().into_iter();
            for changed in blocks.filter_map(|block| block["changed"].as_str().map(str::to_owned)) {
                page.presses("look", &changed, json!({}));
            }
        }
    }

    /// Lets `milliseconds` pass.
    pub fn pass(&self, milliseconds: f64) {
        self.glint.pass(milliseconds);
    }

    /// What the plugin keeps as `key`.
    pub fn kept(&self, key: &str) -> Json {
        self.glint.store.borrow().get(key).cloned().unwrap_or(Json::Null)
    }
}

impl<L: Looks> Around<L> {
    /// What the plugin gets for what it asks.
    fn answers(&self, glint: &Weak<Glint>, method: &str, params: &Json, bytes: &[u8]) -> Option<Answer> {
        let plainly = |answer: Json| Ok((answer, Vec::new()));
        let text = |key: &str| params[key].as_str().unwrap_or_default().to_owned();
        let (part, what) = method.split_once('.').unwrap_or((method, method));
        let is_act = matches!(part, "open" | "reveal" | "visit" | "copy" | "plan" | "renew")
            || matches!(
                method,
                "files.pick" | "folders.pick" | "servers.add" | "look.export" | "look.share" | "look.point"
            );
        if is_act && let Err(refused) = self.acts(glint, params) {
            return Some(Err(refused));
        }
        if method == "run.read" && self.programs.borrow().is_silent(params) {
            return None;
        }
        Some(match part {
            "look" => self.look.borrow_mut().says(what, params).and_then(plainly),
            "fs" => self.files.borrow_mut().says(what, params, bytes),
            "find" => self.files.borrow_mut().finds(what, params),
            "picture" => self.files.borrow().draws(what, params, bytes),
            "files" | "folders" => match what {
                "pick" => plainly(self.picks(part == "folders")),
                "all" => plainly(self.files.borrow().picked(part == "folders").into()),
                _ => {
                    self.files.borrow_mut().unpick(&text("path"));
                    plainly(Json::Null)
                }
            },
            "run" => self.programs.borrow_mut().says(what, params, bytes, &self.files),
            "net" | "servers" => self
                .others
                .borrow_mut()
                .says(part, what, params, bytes, &self.files.borrow()),
            "secret" => {
                let (key, mut secrets) = (text("key"), self.secrets.borrow_mut());
                let held = match (what, params["value"].as_str()) {
                    ("get", _) => secrets.get(&key).cloned(),
                    (_, Some(value)) => {
                        secrets.insert(key, value.to_owned());
                        None
                    }
                    (_, None) => {
                        secrets.remove(&key);
                        None
                    }
                };
                plainly(json!(held))
            }
            "plan" => self.plans(params),
            "renew" => {
                self.renewals.set(self.renewals.get() + 1);
                plainly(Json::Null)
            }
            "open" => self.files.borrow().to_open(&text("path")).and_then(|path| {
                self.opened.borrow_mut().push(path);
                plainly(Json::Null)
            }),
            "visit" => {
                self.opened.borrow_mut().push(text("address"));
                plainly(Json::Null)
            }
            "reveal" => self.files.borrow().to_show(&text("path")).and_then(|path| {
                self.revealed.borrow_mut().push(path);
                plainly(Json::Null)
            }),
            "copy" => {
                self.copied.borrow_mut().push(text("text"));
                plainly(Json::Null)
            }
            _ => return None,
        })
    }

    /// The plugin does something in the window, or asks the person. It is let only for what somebody waits for.
    fn acts(&self, glint: &Weak<Glint>, params: &Json) -> Result<(), Failure> {
        let glint = glint.upgrade().expect("the window is there");
        let page = params["page"].as_u64().unwrap_or(0);
        self.acts.set(self.acts.get() + 1);
        if glint.is_running(page) && self.acts.get() <= MOST_ACTS {
            return Ok(());
        }
        Err(Failure::Refused(format!(
            "that is for a function that somebody waits for, as after a press on a button, and {MOST_ACTS} times at \
             most"
        )))
    }

    /// The person is shown a plan, and what they agree to is done.
    fn plans(&self, params: &Json) -> Answer {
        let title = params["title"].as_str().unwrap_or_default().to_owned();
        let steps = params["steps"].as_array().cloned().unwrap_or_default();
        let mut files = self.files.borrow_mut();
        if !files.may_have("plan") {
            return Err(Failure::Refused(format!(
                "{title}: nothing in \"may\" lets the plugin have a plan"
            )));
        }
        files.checks_plan(&steps)?;
        let agreed = self.agrees.borrow().clone();
        let numbers = agreed.unwrap_or_else(|| (0..steps.len()).collect());
        files.does_plan(&steps, &numbers);
        self.plans.borrow_mut().push((title, steps));
        Ok((json!(numbers), Vec::new()))
    }

    /// What the person picks now.
    fn picks(&self, is_folder: bool) -> Json {
        let next = self.picks.borrow_mut().pop_front();
        let what = if is_folder { "folder" } else { "file" };
        let path = next.unwrap_or_else(|| panic!("the plugin asks for a {what}"));
        let item = path.map(|path| self.files.borrow_mut().pick(&path));
        if let Some(item) = &item {
            assert_eq!(item["isFolder"], is_folder, "the plugin asks for a {what}");
        }
        item.unwrap_or(Json::Null)
    }
}

/// A page of the plugin, and what the person does on it.
pub struct Page<L = Plain> {
    /// The window that it is in.
    pub window: Window<L>,
    /// Its number.
    pub number: u64,
}

impl<L> Clone for Page<L> {
    fn clone(&self) -> Self {
        Self {
            window: self.window.clone(),
            number: self.number,
        }
    }
}

impl<L: Looks> Page<L> {
    /// What is on it now: its title and its blocks.
    pub fn shown(&self) -> Json {
        self.window.glint.page(self.number)
    }

    /// Its title.
    pub fn title(&self) -> String {
        self.shown()["title"].as_str().unwrap_or_default().to_owned()
    }

    /// Its blocks, with those in its columns.
    pub fn blocks(&self) -> Vec<Json> {
        flat(&self.shown()["blocks"])
    }

    /// The texts and notes on it, one after another.
    pub fn texts(&self) -> Vec<String> {
        self.window.glint.texts(self.number)
    }

    /// What its facts say of `name`, as the plugin has written it.
    pub fn fact(&self, name: &str) -> Json {
        let blocks = self.blocks();
        let facts = blocks.iter().filter_map(|block| block["facts"].as_array()).flatten();
        let fact = facts.into_iter().find(|fact| fact[0] == name);
        fact.map_or(Json::Null, |fact| fact[1].clone())
    }

    /// Whether this is one of its texts.
    pub fn says(&self, text: &str) -> bool {
        self.texts().iter().any(|said| said == text)
    }

    /// The bytes of all pictures on it.
    pub fn pictures(&self) -> Arc<[u8]> {
        let pictures = self.window.glint.pictures.borrow();
        pictures.get(&self.number).cloned().unwrap_or_default()
    }

    /// The first field on it: its id, and the number in it.
    pub fn first_number(&self) -> (String, f64) {
        let fields = self.window.glint.fields(self.number);
        let mut ids = fields.iter().filter_map(|field| field["id"].as_str());
        let first = ids.find_map(|id| Some((id.to_owned(), self.held(id).as_f64()?)));
        first.expect("a field with a number")
    }

    /// What its buttons say.
    pub fn buttons(&self) -> Vec<String> {
        let buttons = self.window.glint.buttons(self.number).into_iter();
        buttons
            .map(|button| button["label"].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    /// Whether there is a button that says `label`.
    pub fn has(&self, label: &str) -> bool {
        self.buttons().iter().any(|button| button == label)
    }

    /// Whether there is a button that says `label` and can be pressed now.
    pub fn can(&self, label: &str) -> bool {
        let buttons = self.window.glint.buttons(self.number);
        let button = buttons.iter().find(|button| button["label"] == label);
        button.is_some_and(|button| button["off"] != true)
    }

    /// Presses the button that says `label`, and nothing goes wrong.
    pub fn press(&self, label: &str) {
        self.checks(self.starts(label));
    }

    /// Presses the button that says `label`. The number of the call, which can go on.
    pub fn starts(&self, label: &str) -> u64 {
        assert!(self.has(label), "no button says \"{label}\": {:?}", self.buttons());
        assert!(self.can(label), "the button \"{label}\" can't be pressed now");
        let buttons = self.window.glint.buttons(self.number);
        let button = buttons.iter().find(|button| button["label"] == label);
        let name = button.and_then(|button| button["press"].as_str()).unwrap_or_default();
        self.presses("press", name, json!({}))
    }

    /// Presses the button that says `label`, which fails. What the person reads then.
    pub fn fails(&self, label: &str) -> String {
        self.failed(self.starts(label))
    }

    /// Why the call with this number failed.
    pub fn failed(&self, call: u64) -> String {
        match self.window.glint.answered.borrow().get(&call) {
            Some(Err(Failure::Said(why) | Failure::Refused(why) | Failure::Broken(why))) => why.clone(),
            other => panic!("it didn't fail: {other:?}"),
        }
    }

    /// Goes to the tab that is called `label`.
    pub fn tab(&self, label: &str) {
        self.checks(self.goes_to(label));
    }

    /// The same, whatever comes of it. The number of the call.
    pub fn goes_to(&self, label: &str) -> u64 {
        let blocks = self.blocks();
        let mut tabs = blocks.iter().filter_map(|block| {
            let each = block["tabs"]["each"].as_array()?;
            let row = each.iter().position(|tab| tab["label"] == label)?;
            Some((row, block["tabs"]["change"].as_str()?))
        });
        let (row, change) = tabs
            .next()
            .unwrap_or_else(|| panic!("no tab is called \"{label}\": {:?}", self.tabs()));
        self.presses("press", change, json!({ "row": row }))
    }

    /// What its tabs are called.
    pub fn tabs(&self) -> Vec<String> {
        let blocks = self.blocks();
        let tabs = blocks.iter().filter_map(|block| block["tabs"]["each"].as_array());
        tabs.flatten()
            .map(|tab| tab["label"].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    /// What the tab is called that is open. Nothing where there are none.
    pub fn open_tab(&self) -> String {
        let blocks = self.blocks();
        let tabs = blocks.iter().map(|block| &block["tabs"]).find(|tabs| tabs.is_object());
        let open = tabs.and_then(|tabs| {
            let at = usize::try_from(tabs["open"].as_u64()?).ok()?;
            tabs["each"][at]["label"].as_str()
        });
        open.unwrap_or_default().to_owned()
    }

    /// The field that is called `name`, or has that as its id, as the plugin has written it.
    pub fn field(&self, name: &str) -> Json {
        let fields = self.window.glint.fields(self.number);
        let field = fields
            .iter()
            .find(|field| field["label"] == name || field["id"] == name);
        field.cloned().unwrap_or_else(|| {
            let names: Vec<&Json> = fields.iter().map(|field| &field["label"]).collect();
            panic!("no field is called \"{name}\": {names:?}")
        })
    }

    /// Whether there is a field that is called `name`, or has that as its id.
    pub fn asks(&self, name: &str) -> bool {
        let fields = self.window.glint.fields(self.number);
        fields.iter().any(|field| field["label"] == name || field["id"] == name)
    }

    /// What is in the field that is called `name`, or has that as its id.
    pub fn held(&self, name: &str) -> Json {
        let id = self.field(name)["id"].as_str().unwrap_or_default().to_owned();
        self.window.glint.held(self.number)[&id].clone()
    }

    /// Puts `value` in the field that is called `name`, or has that as its id: for one of a few, what that is called or
    /// its value. Nothing goes wrong.
    pub fn fill(&self, name: &str, value: impl Into<Json>) {
        self.checks(self.fills(name, value));
    }

    /// The same, whatever comes of it. The number of the call.
    pub fn fills(&self, name: &str, value: impl Into<Json>) -> u64 {
        let (field, value) = (self.field(name), value.into());
        assert_ne!(field["off"], true, "the field \"{name}\" can't be changed now");
        let id = field["id"].as_str().unwrap_or_default().to_owned();
        let held = match (field["of"].as_array(), value.as_f64()) {
            (Some(of), _) => {
                let said = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
                let chosen = of
                    .iter()
                    .find(|choice| choice["value"] == said || choice["label"] == said);
                let chosen =
                    chosen.unwrap_or_else(|| panic!("\"{said}\" is none of the choices of \"{name}\": {of:?}"));
                chosen["value"].clone()
            }
            (None, Some(number)) => {
                let (least, most) = (field["min"].as_f64(), field["max"].as_f64());
                let least = number.max(least.unwrap_or(f64::NEG_INFINITY));
                json!(least.min(most.unwrap_or(f64::INFINITY)))
            }
            _ => value,
        };
        self.acts_anew();
        self.window.glint.fill(self.number, &id, held)
    }

    /// The tiles or the table with this `id`.
    pub fn list(&self, id: &str) -> List<L> {
        let ids = self.window.glint.lists(self.number);
        assert!(ids.iter().any(|own| own == id), "no list has the id \"{id}\": {ids:?}");
        List {
            page: self.clone(),
            id: id.to_owned(),
        }
    }

    /// The ids of all its tiles and tables.
    pub fn lists(&self) -> Vec<String> {
        self.window.glint.lists(self.number)
    }

    /// The tiles whose id begins so, or is just that. They are others after each press that has put something of them on.
    pub fn list_of(&self, begin: &str) -> List<L> {
        let ids = self.lists();
        let id = ids.iter().find(|id| {
            id.strip_prefix(begin)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
        });
        self.list(id.map_or(begin, String::as_str))
    }

    /// The first tiles on it with which the person can do this: "pick", "open", "menu" or "order".
    pub fn first(&self, what: &str) -> List<L> {
        let blocks = self.blocks();
        let block = blocks
            .iter()
            .find(|block| block["tiles"].is_object() && !block["tiles"][what].is_null());
        let block = block.unwrap_or_else(|| panic!("there is nothing to {what} on the page"));
        self.list(block["id"].as_str().unwrap_or_default())
    }

    /// What the first tiles on it are called.
    pub fn titles(&self) -> Vec<String> {
        let first = self.blocks().into_iter().find(|block| block["tiles"].is_object());
        let id = first.map(|block| block["id"].as_str().unwrap_or_default().to_owned());
        id.map(|id| self.list(&id).titles()).unwrap_or_default()
    }

    /// The person draws this `line` over the first picture that can be drawn on, from its beginning to its end.
    pub fn draw(&self, line: &[(f64, f64)]) {
        self.draw_part(line, true, true);
    }

    /// A part of a line over that picture, which begins or ends it.
    pub fn draw_part(&self, line: &[(f64, f64)], begins: bool, ends: bool) {
        let line: Vec<[f64; 2]> = line.iter().map(|(across, down)| [*across, *down]).collect();
        self.moved("draw", &json!({ "line": line, "begins": begins, "ends": ends }));
    }

    /// The person moves the handle with this number, in the first picture or on the first wheel that has any.
    pub fn move_to(&self, handle: usize, across: f64, down: f64) {
        self.moved("move", &json!({ "handle": handle, "across": across, "down": down }));
    }

    /// The person makes the handle of the wheel lighter or darker that was moved last: from 0 to 1.
    pub fn relight(&self, light: f64) {
        self.moved("relight", &json!(light));
    }

    /// The person drags the first picture that can be dragged.
    pub fn drag(&self, across: f64, down: f64) {
        self.moved("drag", &json!([across, down]));
    }

    /// The person moves the first picture aside that can be: to the right by so much of its width, and down.
    pub fn pan(&self, across: f64, down: f64) {
        self.moved("pan", &json!([across, down]));
    }

    /// The person makes what is in the first picture that can be looked at closely so many times as large. They point `at`
    /// what is so far from its left and its top.
    pub fn zoom(&self, times: f64, at: [f64; 2]) {
        let [across, down] = at;
        self.moved("zoom", &json!({ "times": times, "across": across, "down": down }));
    }

    fn moved(&self, what: &str, by: &Json) {
        self.checks(self.moves(what, by));
    }

    /// The person moves what is in the first picture or surface with which they can do this. The number of the call.
    pub fn moves(&self, what: &str, by: &Json) -> u64 {
        let blocks = self.blocks();
        let mut presses = blocks
            .iter()
            .flat_map(|block| ["picture", "surface"].map(|kind| block[kind][what].as_str()))
            .flatten();
        let press = presses
            .next()
            .unwrap_or_else(|| panic!("there is nothing to {what} on the page"));
        self.presses(what, press, json!({ "by": by }))
    }

    /// The person drops what is at `paths` on it. The number of the call.
    pub fn drops(&self, paths: &[&str]) -> u64 {
        let blocks = self.blocks();
        for dropped in blocks
            .iter()
            .map(|block| &block["dropped"])
            .filter(|dropped| dropped.is_object())
        {
            let drops: Drops = serde_json::from_value(dropped.clone()).expect("what takes files");
            let is_taken = |path: &&str| !drops.of(&[PathBuf::from(path)]).is_empty();
            let taken: Vec<&str> = paths.iter().copied().filter(is_taken).collect();
            if !taken.is_empty() {
                let items = self.window.around.files.borrow_mut().give(self.number, &taken);
                let press = dropped["press"].as_str().unwrap_or_default();
                return self.presses("press", press, json!({ "items": items }));
            }
        }
        panic!("nothing on the page takes {paths:?}");
    }

    /// The same, and nothing goes wrong.
    pub fn drop(&self, paths: &[&str]) {
        self.checks(self.drops(paths));
    }

    /// The person sees it from now on, or no longer.
    pub fn is_seen(&self, is_seen: bool) {
        let glint = &self.window.glint;
        glint.tell("sight", json!({ "page": self.number, "isInSight": is_seen }));
    }

    /// The person closes it.
    pub fn close(&self) {
        let closed = self.window.glint.call("closed", json!({ "page": self.number }));
        self.checks(closed);
        self.window.glint.agents.closes(self.number);
        self.window.glint.settle();
        self.window.glint.shown.borrow_mut().remove(&self.number);
        self.window.around.files.borrow_mut().takes_back(self.number);
    }

    /// What the plugin has told the person in a corner of the window.
    pub fn notices(&self) -> Vec<String> {
        let told = self.window.glint.told.borrow();
        let told = told
            .iter()
            .filter(|(method, params)| method == "notify" && params["page"] == self.number);
        told.map(|(_, params)| params["text"].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    /// Calls the function `name` of the page for what the person has done: `what` says what that is.
    fn presses(&self, what: &str, name: &str, more: Json) -> u64 {
        debug_assert!(what == "press" || IN_PASSING.contains(&what), "{what}");
        self.acts_anew();
        self.window.glint.press(self.number, name, more)
    }

    fn acts_anew(&self) {
        self.window.around.acts.set(0);
    }

    /// Looks whether the call with this number has ended, and well.
    pub fn checks(&self, call: u64) {
        match self.window.glint.answered.borrow().get(&call) {
            Some(Ok(_)) => {}
            Some(Err(failure)) => panic!("{failure:?}"),
            None => panic!("it goes on: {:?}", self.window.glint.open.borrow()),
        }
    }
}

/// Some tiles on a page, or the rows of a table.
#[derive(Clone)]
pub struct List<L = Plain> {
    page: Page<L>,
    id: String,
}

impl<L: Looks> List<L> {
    fn about(&self) -> Json {
        let block = self.page.window.glint.block(self.page.number, &self.id);
        let kind = if block["table"].is_object() { "table" } else { "tiles" };
        block[kind].clone()
    }

    /// The tiles, as the plugin has written them.
    pub fn tiles(&self) -> Vec<Json> {
        let about = self.about();
        let each = about["each"].as_array().or_else(|| about["rows"].as_array());
        each.cloned().unwrap_or_default()
    }

    /// What they are called.
    pub fn titles(&self) -> Vec<String> {
        let tiles = self.tiles().into_iter();
        tiles
            .map(|tile| tile["title"].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    /// The number of the one that is called `title`.
    pub fn number(&self, title: &str) -> usize {
        let titles = self.titles();
        let number = titles.iter().position(|own| own == title);
        number.unwrap_or_else(|| panic!("none is called \"{title}\": {titles:?}"))
    }

    /// The numbers of those that are ticked.
    pub fn ticked(&self) -> Vec<usize> {
        let ticked = self.page.window.glint.ticked(self.page.number);
        let ticked = ticked[&self.id].as_array().into_iter().flatten();
        ticked
            .filter_map(|number| usize::try_from(number.as_u64()?).ok())
            .collect()
    }

    /// Ticks the one with this `number`. Where several can be, the others stay so.
    pub fn tick(&self, number: usize) {
        self.page.checks(self.ticking(number));
    }

    /// The same, whatever comes of it. The number of the call.
    pub fn ticking(&self, number: usize) -> u64 {
        let is_one = self.about()["pick"] == "one";
        let mut numbers = if is_one { Vec::new() } else { self.ticked() };
        if !numbers.contains(&number) {
            numbers.push(number);
        }
        self.ticks(&numbers)
    }

    /// Takes the tick from the one with this `number`.
    pub fn untick(&self, number: usize) {
        self.page.checks(self.unticking(number));
    }

    /// The same, whatever comes of it. The number of the call.
    pub fn unticking(&self, number: usize) -> u64 {
        let mut numbers = self.ticked();
        numbers.retain(|own| *own != number);
        self.ticks(&numbers)
    }

    fn ticks(&self, numbers: &[usize]) -> u64 {
        self.has(numbers);
        self.page.acts_anew();
        self.page.window.glint.tick(self.page.number, &self.id, numbers)
    }

    /// Double-clicks the one with this `number`.
    pub fn open(&self, number: usize) {
        self.page.checks(self.opening(number));
    }

    /// The same, whatever comes of it. The number of the call.
    pub fn opening(&self, number: usize) -> u64 {
        self.has(&[number]);
        let about = self.about();
        let open = about["open"].as_str();
        let open = open.unwrap_or_else(|| panic!("nothing is opened in \"{}\"", self.id));
        self.page.presses("press", open, json!({ "row": number }))
    }

    /// What the menu of the one with this `number` has.
    pub fn menu(&self, number: usize) -> Vec<String> {
        let entries = self.entries(number).into_iter();
        entries
            .map(|entry| entry["label"].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    /// Chooses the entry that says `label` in the menu of the one with this `number`.
    pub fn choose(&self, label: &str, number: usize) {
        self.page.checks(self.choosing(label, number));
    }

    /// The same, whatever comes of it. The number of the call.
    pub fn choosing(&self, label: &str, number: usize) -> u64 {
        let entries = self.entries(number);
        let entry = entries.iter().find(|entry| entry["label"] == label);
        let entry = entry.unwrap_or_else(|| panic!("no entry says \"{label}\": {:?}", self.menu(number)));
        let press = entry["press"].as_str().unwrap_or_default();
        self.page.presses("press", press, json!({ "row": number }))
    }

    /// Puts them in this `order`: the numbers that they have now, as they are to stand.
    pub fn order(&self, order: &[usize]) {
        self.page.checks(self.ordering(order));
    }

    /// The same, whatever comes of it. The number of the call.
    pub fn ordering(&self, order: &[usize]) -> u64 {
        self.has(order);
        let about = self.about();
        let press = about["order"].as_str();
        let press = press.unwrap_or_else(|| panic!("nothing can be moved in \"{}\"", self.id));
        self.page.window.glint.orders(self.page.number, &self.id, order);
        self.page.presses("order", press, json!({ "order": order }))
    }

    fn entries(&self, number: usize) -> Vec<Json> {
        self.has(&[number]);
        let about = self.about();
        let entries = about["menu"].as_array().cloned().unwrap_or_default().into_iter();
        let is_without = |entry: &Json| {
            let without = entry["without"].as_array();
            without.is_some_and(|without| without.iter().any(|other| *other == number))
        };
        entries.filter(|entry| !is_without(entry)).collect()
    }

    fn has(&self, numbers: &[usize]) {
        let count = self.tiles().len();
        for number in numbers {
            assert!(
                *number < count,
                "there is no number {number} in \"{}\": it has {count}",
                self.id
            );
        }
    }
}

/// `pairs` as an object, for what is there before a window opens.
pub fn keeps<'a>(pairs: impl IntoIterator<Item = (&'a str, Json)>) -> Json {
    let pairs = pairs.into_iter().map(|(key, value)| (key.to_owned(), value));
    Json::Object(pairs.collect::<Map<String, Json>>())
}
