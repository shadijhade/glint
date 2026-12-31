//! Glint, for the tests: it starts the studio on this thread, says what a person would do on its pages, and answers
//! what the studio asks for as a test says. Every page that the studio shows is read as Glint reads it.

use super::fault::Fault;
use super::run;
use super::serve::{Plugin, Served, Times};
use super::talk::Talk;
use glint_model::plugins::page::Page;
use glint_model::plugins::wire::{Failure, Message, Said};
use serde_json::{Map, Value as Json, json};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;

/// What a test says to something that the studio asks for: the answer with its bytes, or why not. `None` leaves it
/// without an answer for now.
pub type Answers = Box<dyn FnMut(&str, &Json, &[u8]) -> Option<Result<(Json, Vec<u8>), Failure>>>;

/// Glint, as the studio sees it.
pub struct Glint {
    talk: Rc<Talk>,
    _served: Rc<Served>,
    /// What the studio has sent and nobody has looked at yet.
    sent: Rc<RefCell<VecDeque<Message>>>,
    last: Cell<u64>,
    answers: RefCell<Answers>,
    /// What the studio answered to each call, by the calls' numbers.
    pub answered: RefCell<HashMap<u64, Result<Json, Failure>>>,
    /// The last state of each page: its version, and what is on it.
    pub shown: RefCell<HashMap<u64, (u64, Json)>>,
    /// How often each page was drawn.
    pub draws: RefCell<HashMap<u64, usize>>,
    /// What else the studio told: "notify", "progress", "close".
    pub told: RefCell<Vec<(String, Json)>>,
    /// All that the studio asked for, in order.
    pub asked: RefCell<Vec<(String, Json)>>,
    /// The calls that have no answer yet, by their numbers.
    pub open: RefCell<Vec<(u64, String, Json)>>,
    /// What the studio keeps.
    pub store: RefCell<Map<String, Json>>,
    /// What went wrong, as the log has it.
    pub logged: Rc<RefCell<Vec<Fault>>>,
}

impl Glint {
    /// Starts `plugin`, in English, at a clock that stands still.
    #[must_use]
    pub fn start(plugin: Plugin) -> Rc<Self> {
        run::stand_still(1_700_000_000_000.0);
        let sent = Rc::new(RefCell::new(VecDeque::new()));
        let goes = Rc::clone(&sent);
        let talk = Talk::new(move |message| goes.borrow_mut().push_back(message));
        let logged = Rc::new(RefCell::new(Vec::new()));
        let logs = Rc::clone(&logged);
        let served = Served::new(&talk, plugin, Times::default(), move |fault| {
            logs.borrow_mut().push(fault.clone());
        });
        let glint = Rc::new(Self {
            talk,
            _served: served,
            sent,
            last: Cell::new(0),
            answers: RefCell::new(Box::new(|_, _, _| None)),
            answered: RefCell::default(),
            shown: RefCell::default(),
            draws: RefCell::default(),
            told: RefCell::default(),
            asked: RefCell::default(),
            open: RefCell::default(),
            store: RefCell::default(),
            logged,
        });
        let start = json!({
            "protocol": 1, "glint": "1.3.0", "language": "en", "isRightToLeft": false, "region": "en-US",
            "decimal": ".", "group": ",",
        });
        glint.call("start", start);
        glint
    }

    /// From now on `answers` says what the studio gets for what it asks. What the studio keeps is answered without it.
    pub fn answers(
        &self,
        answers: impl FnMut(&str, &Json, &[u8]) -> Option<Result<(Json, Vec<u8>), Failure>> + 'static,
    ) {
        *self.answers.borrow_mut() = Box::new(answers);
        self.settle();
    }

    /// Calls the studio, and lets it do what it can. The number of the call.
    pub fn call(&self, method: &str, params: Json) -> u64 {
        let id = self.last.get() + 1;
        self.last.set(id);
        self.talk.hear(Message::new(Said::Call {
            id,
            method: method.into(),
            params,
        }));
        self.settle();
        id
    }

    /// Tells the studio something, and lets it do what it can.
    pub fn tell(&self, method: &str, params: Json) {
        self.talk.hear(Message::new(Said::Tell {
            method: method.into(),
            params,
        }));
        self.settle();
    }

    /// Opens a place of the plugin's. The number of its page.
    pub fn place(&self, name: &str) -> u64 {
        self.call("place", json!({ "name": name }))
    }

    /// What is on a page now.
    pub fn page(&self, page: u64) -> Json {
        self.shown
            .borrow()
            .get(&page)
            .map_or(Json::Null, |(_, shown)| shown.clone())
    }

    /// The blocks of a page, with those in its columns.
    pub fn blocks(&self, page: u64) -> Vec<Json> {
        fn all(blocks: &Json, flat: &mut Vec<Json>) {
            for block in blocks.as_array().into_iter().flatten() {
                flat.push(block.clone());
                for column in block.get("columns").and_then(Json::as_array).into_iter().flatten() {
                    all(column, flat);
                }
            }
        }
        let mut flat = Vec::new();
        all(&self.page(page)["blocks"], &mut flat);
        flat
    }

    /// The texts and notes on a page, one after another.
    pub fn texts(&self, page: u64) -> Vec<String> {
        let texts = self.blocks(page).into_iter().filter_map(|block| {
            let text = block.get("text").or_else(|| block.get("note"))?;
            Some(text.as_str()?.to_owned())
        });
        texts.collect()
    }

    /// The buttons on a page, as they are written.
    pub fn buttons(&self, page: u64) -> Vec<Json> {
        let buttons = self
            .blocks(page)
            .into_iter()
            .filter_map(|block| block.get("buttons")?.as_array().cloned());
        buttons.flatten().collect()
    }

    /// The fields on a page, as they are written.
    pub fn fields(&self, page: u64) -> Vec<Json> {
        let fields = self
            .blocks(page)
            .into_iter()
            .filter_map(|block| block.get("form")?.as_array().cloned());
        fields.flatten().collect()
    }

    /// The block of a page that has this id.
    pub fn block(&self, page: u64, id: &str) -> Json {
        let block = self.blocks(page).into_iter().find(|block| block["id"] == id);
        block.unwrap_or_else(|| panic!("no block \"{id}\" on the page: {}", self.page(page)))
    }

    /// Presses what the page calls by this name, as on the state of the page that is shown. The number of the call.
    pub fn press(&self, page: u64, name: &str, more: Json) -> u64 {
        let version = self.shown.borrow().get(&page).map_or(0, |(version, _)| *version);
        let mut params = Map::new();
        params.insert("page".into(), json!(page));
        params.insert("press".into(), json!(name));
        params.insert("version".into(), json!(version));
        params.insert("fields".into(), self.held(page));
        params.insert("picked".into(), self.ticked(page));
        if let Json::Object(more) = more {
            params.extend(more);
        }
        self.call("press", Json::Object(params))
    }

    /// Presses the button with this label.
    pub fn press_button(&self, page: u64, label: &str) -> u64 {
        let button = self.buttons(page).into_iter().find(|button| button["label"] == label);
        let button = button.unwrap_or_else(|| panic!("no button \"{label}\" on the page: {:?}", self.buttons(page)));
        let name = button["press"]
            .as_str()
            .unwrap_or_else(|| panic!("the button \"{label}\" does nothing"));
        assert_ne!(button.get("off"), Some(&json!(true)), "the button \"{label}\" is off");
        self.press(page, name, json!({}))
    }

    /// Has the field with this id hold `value`, as if the person had put it there.
    pub fn fill(&self, page: u64, id: &str, value: Json) -> u64 {
        let mut fields = self.held(page);
        assert!(fields.get(id).is_some(), "no field \"{id}\" on the page: {fields}");
        fields[id] = value;
        self.press(page, "change", json!({ "fields": fields }))
    }

    /// Ticks the rows with these numbers in the list with this id, and no others there.
    pub fn tick(&self, page: u64, id: &str, numbers: &[usize]) -> u64 {
        let mut ticked = self.ticked(page);
        ticked[id] = json!(numbers);
        self.press(page, "change", json!({ "picked": ticked }))
    }

    /// What is in the fields of a page, by their ids.
    fn held(&self, page: u64) -> Json {
        let held = self.fields(page).into_iter().filter_map(|field| {
            Some((
                field.get("id")?.as_str()?.to_owned(),
                field.get("value").cloned().unwrap_or(Json::Null),
            ))
        });
        Json::Object(held.collect())
    }

    /// What is ticked among the tiles of a page, by their ids.
    fn ticked(&self, page: u64) -> Json {
        let ticked = self.blocks(page).into_iter().filter_map(|block| {
            let tiles = block.get("tiles")?;
            tiles.get("pick")?;
            Some((
                block.get("id")?.as_str()?.to_owned(),
                tiles.get("picked").cloned().unwrap_or(json!([])),
            ))
        });
        Json::Object(ticked.collect())
    }

    /// Lets `milliseconds` pass.
    pub fn pass(&self, milliseconds: f64) {
        self.settle();
        run::pass(milliseconds);
        self.settle();
    }

    /// Answers the oldest call of the studio's that has none yet and asks for `method`.
    pub fn answer(&self, method: &str, answer: Result<Json, Failure>) {
        let at = self.open.borrow().iter().position(|(_, asked, _)| asked == method);
        let at = at.unwrap_or_else(|| panic!("the studio waits for no \"{method}\": {:?}", self.open.borrow()));
        let (id, ..) = self.open.borrow_mut().remove(at);
        self.talk.hear(Message::new(Said::Answer { id, answer }));
        self.settle();
    }

    /// Lets the studio do all that it can, and takes what it has sent.
    pub fn settle(&self) {
        loop {
            run::until_idle();
            let Some(message) = self.sent.borrow_mut().pop_front() else {
                break;
            };
            let Message { said, bytes } = message;
            match said {
                Said::Call { id, method, params } => self.asked_for(id, method, params, &bytes),
                Said::Tell { method, params } if method == "show" => self.shows(&params, bytes),
                Said::Tell { method, params } => self.told.borrow_mut().push((method, params)),
                Said::Answer { id, answer } => {
                    self.answered.borrow_mut().insert(id, answer);
                }
            }
        }
    }

    fn asked_for(&self, id: u64, method: String, params: Json, bytes: &[u8]) {
        self.asked.borrow_mut().push((method.clone(), params.clone()));
        let key = || params["key"].as_str().unwrap_or_default().to_owned();
        let answer = match method.as_str() {
            "store.get" => Some(Ok((
                self.store.borrow().get(&key()).cloned().unwrap_or(Json::Null),
                Vec::new(),
            ))),
            "store.set" => {
                if params["value"].is_null() {
                    self.store.borrow_mut().remove(&key());
                } else {
                    self.store.borrow_mut().insert(key(), params["value"].clone());
                }
                Some(Ok((Json::Null, Vec::new())))
            }
            _ => (self.answers.borrow_mut())(&method, &params, bytes),
        };
        match answer {
            Some(Ok((answer, bytes))) => self.talk.hear(Message::with_bytes(
                Said::Answer { id, answer: Ok(answer) },
                Arc::from(bytes),
            )),
            Some(Err(failure)) => self.talk.hear(Message::new(Said::Answer {
                id,
                answer: Err(failure),
            })),
            None => self.open.borrow_mut().push((id, method, params)),
        }
    }

    /// Takes a state of a page, which has to be one that Glint can read.
    fn shows(&self, params: &Json, bytes: Arc<[u8]>) {
        let page = params["page"]
            .as_u64()
            .unwrap_or_else(|| panic!("a page without a number: {params}"));
        let version = params["version"].as_u64().unwrap_or(0);
        let shown = params["shown"].clone();
        if let Err(wrong) = Page::read(shown.clone(), bytes) {
            let written: String = shown.to_string().chars().take(1_500).collect();
            panic!("Glint can't read the page: {wrong:?}\n{written}");
        }
        self.shown.borrow_mut().insert(page, (version, shown));
        *self.draws.borrow_mut().entry(page).or_default() += 1;
    }
}
