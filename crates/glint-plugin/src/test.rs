//! Glint, for the tests: it starts the plugin on this thread, says what a person would do on its pages, and answers
//! what the plugin asks for as a test says. Every page that the plugin shows is read as Glint reads it.

mod agents;
mod around;
mod files;
mod held;
pub mod walks;
mod window;
pub mod words;

pub use agents::{Agents, At, STOPPED, Uses, Wished};
pub use around::{Answers as Talks, Asked, Others, Played, Programs, Replied, Started};
pub use files::{Draws, Encodes, File, Files, Paints, Pixels};
pub use window::{Around, List, Looks, Page, Plain, Window, keeps};

use super::fault::Fault;
use super::run;
use super::serve::{Plugin, Served, Times};
use super::talk::Talk;
use super::threads;
use super::wire::{Failure, Message, Said};
use agents::Next;
use glint_model::plugins::page::Page as Read;
use held::Held;
use serde_json::{Map, Value as Json, json};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// What a test says to something that the plugin asks for: the answer with its bytes, or why not. `None` leaves it
/// without an answer for now.
pub type Answers = Box<dyn FnMut(&str, &Json, &[u8]) -> Option<Result<(Json, Vec<u8>), Failure>>>;

/// How long a test waits for what the plugin does on other threads.
const LONGEST: Duration = Duration::from_secs(120);

/// What the plugin gets no answer to for now.
struct Holds {
    method: String,
    /// How often it still gets one.
    left: usize,
    /// What it has asked since: the number, the rest of it, and the bytes that came with it.
    held: Vec<(u64, Json, Arc<[u8]>)>,
}

/// Glint, as the plugin sees it.
pub struct Glint {
    talk: Rc<Talk>,
    _served: Rc<Served>,
    /// What the plugin has sent and nobody has looked at yet.
    sent: Rc<RefCell<VecDeque<Message>>>,
    last: Cell<u64>,
    answers: RefCell<Answers>,
    /// What the plugin answered to each call, by the calls' numbers.
    pub answered: RefCell<HashMap<u64, Result<Json, Failure>>>,
    /// The last state of each page: its version, and what is on it.
    pub shown: RefCell<HashMap<u64, (u64, Json)>>,
    /// How often each page was drawn.
    pub draws: RefCell<HashMap<u64, usize>>,
    /// The bytes that came with the last answer.
    pub bytes: RefCell<Arc<[u8]>>,
    /// The bytes of the pictures on each page.
    pub pictures: RefCell<HashMap<u64, Arc<[u8]>>>,
    /// What else the plugin told: "notify", "progress", "close".
    pub told: RefCell<Vec<(String, Json)>>,
    /// All that the plugin asked for, in order.
    pub asked: RefCell<Vec<(String, Json)>>,
    /// The calls that have no answer yet, by their numbers.
    pub open: RefCell<Vec<(u64, String, Json)>>,
    /// What the plugin keeps.
    pub store: RefCell<Map<String, Json>>,
    /// What went wrong, as the log has it.
    pub logged: Rc<RefCell<Vec<Fault>>>,
    /// The person's own agents.
    pub agents: Rc<Agents>,
    /// What the person has in front of them on each page beside what the plugin says.
    held: RefCell<HashMap<u64, Held>>,
    /// How much has to be done for the person to stop it. See [`Glint::stops_at`].
    stops_at: Cell<Option<f64>>,
    /// See [`Glint::holds_back`].
    holds: RefCell<Option<Holds>>,
    /// Is told when another thread has done something for the plugin.
    rung: mpsc::Receiver<()>,
}

impl Glint {
    /// Starts `plugin`, in English, at a clock that stands still.
    #[must_use]
    pub fn start(plugin: Plugin) -> Rc<Self> {
        Self::start_with(plugin, Times::default(), json!({}))
    }

    /// The same with other `times`, and with what Glint says `about` itself: its `language`, its `region`.
    #[must_use]
    pub fn start_with(plugin: Plugin, times: Times, about: Json) -> Rc<Self> {
        run::stand_still(1_700_000_000_000.0);
        let (rings, rung) = mpsc::channel();
        run::ring(move || {
            // Nobody has to hear it once the test is over.
            let _ = rings.send(());
        });
        let sent = Rc::new(RefCell::new(VecDeque::new()));
        let goes = Rc::clone(&sent);
        let talk = Talk::new(move |message| goes.borrow_mut().push_back(message));
        let logged = Rc::new(RefCell::new(Vec::new()));
        let logs = Rc::clone(&logged);
        let served = Served::new(&talk, plugin, times, move |fault| {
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
            bytes: RefCell::new(Arc::from([])),
            pictures: RefCell::default(),
            told: RefCell::default(),
            asked: RefCell::default(),
            open: RefCell::default(),
            store: RefCell::default(),
            logged,
            agents: Rc::default(),
            held: RefCell::default(),
            stops_at: Cell::new(None),
            holds: RefCell::default(),
            rung,
        });
        let mut start = json!({
            "protocol": 1, "glint": "1.3.0", "language": "en", "isRightToLeft": false, "region": "en-US",
            "decimal": ".", "group": ",",
        });
        if let (Json::Object(start), Json::Object(about)) = (&mut start, about) {
            start.extend(about);
        }
        glint.call("start", start);
        glint
    }

    /// From now on `answers` says what the plugin gets for what it asks. What the plugin keeps is answered without it.
    pub fn answers(
        &self,
        answers: impl FnMut(&str, &Json, &[u8]) -> Option<Result<(Json, Vec<u8>), Failure>> + 'static,
    ) {
        *self.answers.borrow_mut() = Box::new(answers);
        self.settle();
    }

    /// Calls the plugin, and lets it do what it can. The number of the call.
    pub fn call(&self, method: &str, params: Json) -> u64 {
        let id = self.next();
        self.call_as(id, method, params);
        id
    }

    /// Calls the plugin, and nothing has gone on yet: [`Self::settle`] lets it. The number of the call.
    pub fn begin(&self, method: &str, params: Json) -> u64 {
        let id = self.next();
        self.calls(id, method, params);
        id
    }

    /// The number of the call that comes next.
    fn next(&self) -> u64 {
        let id = self.last.get() + 1;
        self.last.set(id);
        id
    }

    fn call_as(&self, id: u64, method: &str, params: Json) {
        self.calls(id, method, params);
        self.settle();
    }

    fn calls(&self, id: u64, method: &str, params: Json) {
        self.talk.hear(Message::new(Said::Call {
            id,
            method: method.into(),
            params,
        }));
    }

    /// Tells the plugin something, and lets it do what it can.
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
        flat(&self.page(page)["blocks"])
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
        let press = self.next();
        self.press_as(press, page, name, more);
        press
    }

    fn press_as(&self, press: u64, page: u64, name: &str, more: Json) {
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
        let is_changed = |block: &Json| block["changed"] == name;
        let is_in_passing = name == "change"
            || ["by", "order"].iter().any(|key| params.contains_key(*key))
            || self.blocks(page).iter().any(is_changed);
        if let Some(held) = self.held.borrow_mut().get_mut(&page) {
            held.presses.push((press, is_in_passing));
        }
        self.call_as(press, "press", Json::Object(params));
    }

    /// Whether the plugin has such a call and hasn't answered it, or the page that it has shown for it is open.
    fn is_under_way(&self, call: u64) -> bool {
        let is_call = (1..=self.last.get()).contains(&call);
        is_call && (!self.answered.borrow().contains_key(&call) || self.shown.borrow().contains_key(&call))
    }

    /// Whether a function runs for the page: what shows it, or what was pressed there.
    fn is_running(&self, page: u64) -> bool {
        !self.answered.borrow().contains_key(&page) || !self.running(page).is_empty()
    }

    /// The calls for what the person has done on the page that still go on, and whether each is for something that they
    /// did in passing: they have filled in something, moved it, or another look is there.
    fn running(&self, page: u64) -> Vec<(u64, bool)> {
        let answered = self.answered.borrow();
        let held = self.held.borrow();
        let presses = held.get(&page).into_iter().flat_map(|held| held.presses.iter());
        presses
            .filter(|(press, _)| !answered.contains_key(press))
            .copied()
            .collect()
    }

    /// The person stops the next thing on a page that says how far it is, once so much of it is `done`. One that only has
    /// words for that has done nothing yet, so that 0 stops it too.
    pub fn stops_at(&self, done: f64) {
        self.stops_at.set(Some(done));
    }

    /// From the `from`th time on that the plugin asks for `method`, it gets no answer until [`Self::lets_go`]: so a test sees
    /// what there is halfway.
    pub fn holds_back(&self, method: &str, from: usize) {
        *self.holds.borrow_mut() = Some(Holds {
            method: method.to_owned(),
            left: from.saturating_sub(1),
            held: Vec::new(),
        });
    }

    /// Gives the plugin the answers that were held back.
    pub fn lets_go(&self) {
        let holds = self.holds.take();
        if let Some(Holds { method, held, .. }) = holds {
            for (id, params, bytes) in held {
                self.answers_to(id, &method, params, &bytes);
            }
        }
        self.settle();
    }

    /// So much is `done` of what goes on on a page.
    fn goes(&self, page: u64, done: f64) {
        if self.stops_at.get().is_none_or(|stops| done < stops) {
            return;
        }
        self.stops_at.set(None);
        // It is what they pressed last, or else what shows the page.
        let running = self.running(page);
        let pressed = running.iter().rev().find(|(_, is_passing)| !is_passing);
        let id = pressed.or_else(|| running.last()).map_or(page, |(press, _)| *press);
        self.talk.hear(Message::new(Said::Tell {
            method: "cancel".into(),
            params: json!({ "id": id }),
        }));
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
        let fields = self.held(page);
        assert!(fields.get(id).is_some(), "no field \"{id}\" on the page: {fields}");
        self.changes(page, id, |held| held.fill(id, value))
    }

    /// Ticks the rows with these numbers in the list with this id, and no others there.
    pub fn tick(&self, page: u64, id: &str, numbers: &[usize]) -> u64 {
        self.changes(page, id, |held| held.tick(id, numbers))
    }

    /// The person changes something in the field or the list `id`, and the plugin is told of it.
    fn changes(&self, page: u64, id: &str, does: impl FnOnce(&mut Held)) -> u64 {
        let press = self.next();
        {
            let mut held = self.held.borrow_mut();
            let held = held.get_mut(&page).expect("the page is shown");
            does(held);
            held.changes(id, press);
        }
        self.press_as(press, page, "change", json!({}));
        press
    }

    /// The person puts the tiles of the list `id` in this `order`.
    fn orders(&self, page: u64, id: &str, order: &[usize]) {
        if let Some(held) = self.held.borrow_mut().get_mut(&page) {
            held.order(id, order);
        }
    }

    /// What is in the fields of a page, by their ids.
    pub fn held(&self, page: u64) -> Json {
        self.of_held(page, |held| Json::Object(held.fields()))
    }

    /// What is ticked in the lists of a page, by their ids.
    pub fn ticked(&self, page: u64) -> Json {
        self.of_held(page, |held| Json::Object(held.ticked()))
    }

    /// The ids of the tiles and tables of a page.
    pub fn lists(&self, page: u64) -> Vec<String> {
        self.of_held(page, Held::lists)
    }

    fn of_held<Of: Default>(&self, page: u64, of: impl FnOnce(&Held) -> Of) -> Of {
        self.held.borrow().get(&page).map(of).unwrap_or_default()
    }

    /// Lets `milliseconds` pass. What waits for a time goes on when it is due, and gets its answers then.
    pub fn pass(&self, milliseconds: f64) {
        self.settle();
        let end = run::now() + milliseconds;
        while run::wake_next(end) {
            self.settle();
        }
        run::pass(end - run::now());
        self.settle();
    }

    /// Answers the oldest call of the plugin's that has none yet and asks for `method`.
    pub fn answer(&self, method: &str, answer: Result<Json, Failure>) {
        let at = self.open.borrow().iter().position(|(_, asked, _)| asked == method);
        let at = at.unwrap_or_else(|| panic!("the plugin waits for no \"{method}\": {:?}", self.open.borrow()));
        let (id, ..) = self.open.borrow_mut().remove(at);
        self.talk.hear(Message::new(Said::Answer { id, answer }));
        self.settle();
    }

    /// Lets the plugin do all that it can, and takes what it has sent.
    pub fn settle(&self) {
        let late = Instant::now() + LONGEST;
        loop {
            // Asked before: what another thread does can end in something to do here.
            let is_busy = threads::is_busy();
            let mut is_done = true;
            while self.step() {
                is_done = false;
            }
            if !is_done {
                continue;
            }
            // What other threads do for the plugin isn't done yet.
            if !is_busy {
                return;
            }
            assert!(Instant::now() < late, "another thread of the plugin's takes too long");
            let _ = self.rung.recv_timeout(Duration::from_millis(50));
        }
    }

    /// Lets the plugin do the next thing that it can, or takes the next that it has sent. Whether there was anything.
    pub fn step(&self) -> bool {
        if run::step() {
            return true;
        }
        let message = self.sent.borrow_mut().pop_front();
        if let Some(message) = message {
            self.takes(message);
            return true;
        }
        let Some(next) = self.agents.next() else {
            return false;
        };
        let said = match next {
            Next::Answer(id, answer) => Said::Answer { id, answer },
            Next::Cancel(id) => Said::Tell {
                method: "cancel".into(),
                params: json!({ "id": id }),
            },
            Next::Call(called) => {
                let (id, method, params) = (self.next(), called.method.into(), called.params.clone());
                self.agents.called(id, called);
                Said::Call { id, method, params }
            }
        };
        self.talk.hear(Message::new(said));
        true
    }

    fn takes(&self, Message { said, bytes, .. }: Message) {
        match said.read() {
            Said::Call { id, method, params } => self.asked_for(id, &method, params, bytes),
            Said::Tell { method, params } if method == "show" => self.shows(&params, bytes),
            Said::Tell { method, params } => {
                let goes =
                    (method == "progress").then(|| (params["page"].as_u64(), params["done"].as_f64().unwrap_or(0.0)));
                self.told.borrow_mut().push((method, params));
                if let Some((Some(page), done)) = goes {
                    self.goes(page, done);
                }
            }
            Said::Written { .. } => {}
            Said::Answer { id, answer } => {
                self.agents.ends(id, &answer);
                *self.bytes.borrow_mut() = bytes;
                self.answered.borrow_mut().insert(id, answer);
            }
        }
    }

    fn asked_for(&self, id: u64, method: &str, params: Json, bytes: Arc<[u8]>) {
        // Glint has to understand it, whatever a test says to it.
        if let Err(why) = glint_model::plugins::ask::Ask::read(method, params.clone()) {
            panic!("Glint can't read what is asked for with `{method}`: {why}\n{params}");
        }
        self.asked.borrow_mut().push((method.to_owned(), params.clone()));
        if let Some(holds) = self.holds.borrow_mut().as_mut().filter(|holds| holds.method == method) {
            if holds.left == 0 {
                return holds.held.push((id, params, bytes));
            }
            holds.left -= 1;
        }
        self.answers_to(id, method, params, &bytes);
    }

    fn answers_to(&self, id: u64, method: &str, params: Json, bytes: &[u8]) {
        // What is for a call ends with that, and isn't begun for one that is over.
        if params["for"].as_u64().is_some_and(|call| !self.is_under_way(call)) {
            let answer = Err(Failure::Cancelled);
            return self.talk.hear(Message::new(Said::Answer { id, answer }));
        }
        if let Some(what) = method.strip_prefix("agents.").filter(|_| self.agents.are_there()) {
            let running = self.running(params["page"].as_u64().unwrap_or(0));
            let press = running.iter().rfind(|(_, is_in_passing)| !is_in_passing);
            return self.agents.asked_for(id, what, &params, press.map(|(press, _)| *press));
        }
        let key = || params["key"].as_str().unwrap_or_default().to_owned();
        let answer = match method {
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
            _ => (self.answers.borrow_mut())(method, &params, bytes),
        };
        let run = params["run"].clone();
        self.says(id, method, params, answer);
        // A program that hears something can have an answer for who waits for one, and one that is stopped never has.
        if matches!(method, "run.write" | "run.end" | "run.stop") {
            self.reads_again((method == "run.stop").then_some(&run));
        }
    }

    /// Has each program that the plugin waits for say something, if it can now. The one with the number `stopped` never can.
    fn reads_again(&self, stopped: Option<&Json>) {
        let waits = |(_, method, _): &(u64, String, Json)| method == "run.read";
        let waiting: Vec<_> = self.open.borrow_mut().extract_if(.., |open| waits(open)).collect();
        for (id, read, params) in waiting {
            let answer = if Some(&params["run"]) == stopped {
                Some(Err(Failure::Cancelled))
            } else {
                (self.answers.borrow_mut())(&read, &params, &[])
            };
            self.says(id, &read, params, answer);
        }
    }

    /// Gives the plugin the `answer` to what it has asked for, or keeps what that was where there is none yet.
    fn says(&self, id: u64, method: &str, params: Json, answer: Option<Result<(Json, Vec<u8>), Failure>>) {
        match answer {
            Some(Ok((answer, bytes))) => self.talk.hear(Message::with_bytes(
                Said::Answer { id, answer: Ok(answer) },
                Arc::from(bytes),
            )),
            Some(Err(failure)) => self.talk.hear(Message::new(Said::Answer {
                id,
                answer: Err(failure),
            })),
            None => self.open.borrow_mut().push((id, method.to_owned(), params)),
        }
    }

    /// Takes a state of a page, which has to be one that Glint can read.
    fn shows(&self, params: &Json, bytes: Arc<[u8]>) {
        let page = params["page"]
            .as_u64()
            .unwrap_or_else(|| panic!("a page without a number: {params}"));
        let version = params["version"].as_u64().unwrap_or(0);
        let shown = params["shown"].clone();
        match Read::read(shown.clone(), Arc::clone(&bytes)) {
            Ok(read) => {
                let mut held = self.held.borrow_mut();
                let answered = self.answered.borrow();
                let is_over = |press: u64| answered.contains_key(&press);
                held.entry(page).or_default().takes(&shown, &read, is_over);
            }
            Err(wrong) => {
                let written: String = shown.to_string().chars().take(1_500).collect();
                panic!("Glint can't read the page: {wrong:?}\n{written}");
            }
        }
        self.shown.borrow_mut().insert(page, (version, shown));
        self.pictures.borrow_mut().insert(page, bytes);
        *self.draws.borrow_mut().entry(page).or_default() += 1;
    }
}

/// These `blocks` with those in their columns.
fn flat(blocks: &Json) -> Vec<Json> {
    let each = blocks.as_array().into_iter().flatten();
    let with_columns = each.flat_map(|block| {
        let columns = block.get("columns").and_then(Json::as_array).into_iter().flatten();
        std::iter::once(block.clone()).chain(columns.flat_map(flat))
    });
    with_columns.collect()
}
