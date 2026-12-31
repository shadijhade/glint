//! The person's own agents in a test: a function stands in for each of those on the PC, and the test itself for those
//! that the person has connected. All of them have the tools of a page, and nothing else.

use crate::sdk::fault::Stop;
use crate::sdk::run::{self, Later};
use crate::sdk::talk::Going;
use glint_model::plugins::wire::Failure;
use serde_json::{Value as Json, json};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

/// How many are at work at once.
const MOST_AT_WORK: usize = 4;

/// What becomes of what one does that was stopped.
pub(super) const STOPPED: &str = "The agent was stopped";

/// What an agent ends with: its last words, where nothing stands for the last that it has said, or why it fails.
type Ends = Result<String, String>;

/// The function that stands in for an agent.
type Stands = Rc<dyn Fn(String, At) -> Going<Ends>>;

/// What comes of the call of a tool, once the studio has answered.
type Comes = Later<Result<Json, Failure>>;

/// What the studio has asked an agent for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wished {
    /// The id of the agent.
    pub agent: String,
    /// What it is to do.
    pub wish: String,
    /// The id of the conversation that it goes on with, if it does.
    pub goes_on: Option<String>,
}

/// What Glint does next for the agents.
pub(super) enum Next {
    /// It answers a call of the studio's.
    Answer(u64, Result<Json, Failure>),
    /// It calls the studio.
    Call(Called),
    /// It tells the studio that nobody waits for a call any more.
    Cancel(u64),
}

/// A call of the studio's for an agent.
pub(super) struct Called {
    pub(super) method: &'static str,
    pub(super) params: Json,
    /// Who waits for what comes of it, and the agent at work whose call it is.
    comes: Option<Comes>,
    work: Option<Rc<Work>>,
}

/// One that is on the PC.
struct Own {
    id: String,
    name: String,
    does: Stands,
}

/// What a page offers.
struct Offer {
    page: u64,
    /// Who is here, as far as the page knows.
    here: Vec<String>,
}

/// All agents.
#[derive(Default)]
pub struct Agents {
    /// What the studio has asked them for.
    pub asked: RefCell<Vec<Wished>>,
    /// Whether Glint has to do with any. Without that a test answers itself what the studio asks for about them.
    are_there: Cell<bool>,
    /// Those on the PC, the one that was asked last first.
    own: RefCell<Vec<Own>>,
    /// The names of those that the person has connected.
    connected: RefCell<Vec<String>>,
    /// What the pages offer. The last one has the tools for those that the person has connected.
    offers: RefCell<Vec<Offer>>,
    /// Those at work, by their numbers.
    works: RefCell<BTreeMap<u64, Rc<Work>>>,
    last: Cell<u64>,
    next: RefCell<VecDeque<Next>>,
    /// Who waits for the end of a call, by its number.
    waits: RefCell<HashMap<u64, Called>>,
}

/// An agent at work, and what it says and does until the studio hears it.
struct Work {
    number: u64,
    page: u64,
    /// The call of the press that has asked it.
    press: u64,
    name: String,
    is_over: Cell<bool>,
    said: RefCell<Vec<Json>>,
    /// What it says when it has said all, if it says no more.
    lastly: RefCell<String>,
    end: RefCell<Option<Result<Json, Failure>>>,
    /// The studio's call that waits for news.
    waits: Cell<Option<u64>>,
    /// Whom to tell when the studio has heard all that was said.
    heard: Later<()>,
    stopped: Stop,
}

/// What an agent has around it.
#[derive(Clone)]
pub struct At {
    /// The id of the conversation that it goes on with, if it does.
    pub goes_on: Option<String>,
    agents: Rc<Agents>,
    work: Rc<Work>,
}

impl At {
    /// It says something.
    pub fn says(&self, text: &str) {
        text.clone_into(&mut self.work.lastly.borrow_mut());
        let _ = self.tells(json!({ "says": text }));
    }

    /// It uses a tool. What that says to it, or why it does nothing.
    pub async fn call(&self, tool: &str, input: Json) -> Result<String, String> {
        self.tells(json!({ "does": tool, "input": input }))?;
        self.is_heard().await;
        let (page, name) = (self.work.page, &self.work.name);
        let comes = self.agents.uses(page, tool, &input, name, Some(&self.work));
        said_by(comes.await)
    }

    /// Waits until the studio has heard what it has said: that comes before what a tool does.
    async fn is_heard(&self) {
        let work = &self.work;
        std::future::poll_fn(|context| {
            if work.said.borrow().is_empty() || work.is_over.get() {
                return Poll::Ready(());
            }
            work.heard.poll_taken(context)
        })
        .await;
    }

    fn tells(&self, said: Json) -> Result<(), String> {
        // It was stopped, whatever its function goes on to do.
        if self.work.is_over.get() {
            return Err(STOPPED.into());
        }
        self.work.said.borrow_mut().push(said);
        self.agents.hears(&self.work);
        Ok(())
    }
}

/// What a tool says to an agent, by what the studio has answered.
fn said_by(answer: Result<Json, Failure>) -> Result<String, String> {
    match answer {
        Ok(answer) => {
            let text = answer["text"].as_str().unwrap_or_default().to_owned();
            if answer["fails"] == true { Err(text) } else { Ok(text) }
        }
        Err(Failure::Said(why) | Failure::Refused(why) | Failure::Broken(why)) => Err(why),
        Err(Failure::Cancelled) => Err(STOPPED.into()),
        Err(other) => Err(format!("{other:?}")),
    }
}

/// The call of a tool that a test has begun for an agent.
pub struct Uses(Comes);

impl Uses {
    /// What the tool has said, or why it did nothing. The studio has to be done with it.
    pub fn said(&self) -> Result<String, String> {
        self.done().expect("the tool isn't done")
    }

    /// The same, or nothing while the studio isn't done with it. It is said once.
    pub(super) fn done(&self) -> Option<Result<String, String>> {
        let mut context = Context::from_waker(Waker::noop());
        match self.0.poll_taken(&mut context) {
            Poll::Ready(answer) => Some(said_by(answer)),
            Poll::Pending => None,
        }
    }
}

impl Agents {
    /// From now on Glint has to do with agents.
    pub(super) fn begin(&self) {
        self.are_there.set(true);
    }

    pub(super) fn are_there(&self) -> bool {
        self.are_there.get()
    }

    /// There is an agent on the PC that Glint knows by this `id` and calls by this `name`. `does` stands in for it: it
    /// gets what the person wishes for.
    pub fn add<F>(&self, id: &str, name: &str, does: impl Fn(String, At) -> F + 'static)
    where
        F: Future<Output = Ends> + 'static,
    {
        self.own.borrow_mut().push(Own {
            id: id.to_owned(),
            name: name.to_owned(),
            does: Rc::new(move |wish, at| Box::pin(does(wish, at))),
        });
    }

    /// An agent that the person has connected begins to use a `tool` of the page that offered some last.
    #[must_use]
    pub(super) fn begins(&self, agent: &str, tool: &str, input: &Json) -> Uses {
        let page = self.offers.borrow().last().map(|offer| offer.page);
        let page = page.expect("a page that is open offers something to agents");
        // It comes first, and doesn't wait for what the page does about that.
        self.comes(agent);
        Uses(self.uses(page, tool, input, agent, None))
    }

    /// An agent that the person has connected is here from now on.
    pub(super) fn comes(&self, agent: &str) {
        let mut connected = self.connected.borrow_mut();
        if !connected.iter().any(|name| name == agent) {
            connected.push(agent.to_owned());
        }
        drop(connected);
        self.tells();
    }

    /// It is gone.
    pub(super) fn goes(&self, agent: &str) {
        self.connected.borrow_mut().retain(|name| name != agent);
        self.tells();
    }

    /// Glint is asked for something about agents by the call `id`. `press` is the call of what the person has pressed on
    /// the page, if that still goes on.
    pub(super) fn asked_for(self: &Rc<Self>, id: u64, what: &str, params: &Json, press: Option<u64>) {
        let page = params["page"].as_u64().unwrap_or(0);
        let number = params["work"].as_u64().unwrap_or(0);
        let answer = match what {
            "offer" => Ok(self.offers(page)),
            "found" => {
                let own = self.own.borrow();
                let found = own.iter().map(|own| json!({ "id": own.id, "name": own.name }));
                Ok(found.collect())
            }
            "ask" => self.asks(page, params, press),
            "read" => {
                let work = self.works.borrow().get(&number).cloned();
                let Some(work) = work else {
                    return self.answers(id, Err(Failure::Cancelled));
                };
                work.waits.set(Some(id));
                return self.hears(&work);
            }
            "stop" => {
                self.stops(number);
                Ok(Json::Null)
            }
            _ => panic!("there is no `agents.{what}`"),
        };
        self.answers(id, answer);
    }

    fn answers(&self, id: u64, answer: Result<Json, Failure>) {
        self.next.borrow_mut().push_back(Next::Answer(id, answer));
    }

    fn offers(&self, page: u64) -> Json {
        {
            let mut offers = self.offers.borrow_mut();
            // It is the last one now, wherever it was before.
            offers.retain(|offer| offer.page != page);
            offers.push(Offer { page, here: Vec::new() });
        }
        let here = self.here_for(page);
        if let Some(offer) = self.offers.borrow_mut().last_mut() {
            offer.here.clone_from(&here);
        }
        self.tells();
        json!({ "command": r"C:\Program Files\Glint\Glint.exe", "args": ["agent", "theme-studio"], "here": here })
    }

    fn asks(self: &Rc<Self>, page: u64, params: &Json, press: Option<u64>) -> Result<Json, Failure> {
        let has_offered = self.offers.borrow().iter().any(|offer| offer.page == page);
        assert!(has_offered, "a page has to offer something before it asks an agent");
        let press = press.ok_or_else(|| Failure::Refused("that is for a function after a press on a button".into()))?;
        assert!(self.works.borrow().len() < MOST_AT_WORK, "too many of these at once");
        let text = |key: &str| params[key].as_str().map(str::to_owned);
        let (agent, wish) = (text("agent").unwrap_or_default(), text("wish").unwrap_or_default());
        let goes_on = text("goesOn");
        let (name, does) = {
            let mut own = self.own.borrow_mut();
            let at = own.iter().position(|own| own.id == agent);
            let asked = own.remove(at.unwrap_or_else(|| panic!("no agent on this PC has the id \"{agent}\"")));
            let about = (asked.name.clone(), Rc::clone(&asked.does));
            own.insert(0, asked);
            about
        };
        self.asked.borrow_mut().push(Wished {
            agent,
            wish: wish.clone(),
            goes_on: goes_on.clone(),
        });
        let number = self.last.get() + 1;
        self.last.set(number);
        let work = Rc::new(Work {
            number,
            page,
            press,
            name,
            is_over: Cell::new(false),
            said: RefCell::default(),
            lastly: RefCell::default(),
            end: RefCell::new(None),
            waits: Cell::new(None),
            heard: Later::new(),
            stopped: Stop::new(),
        });
        self.works.borrow_mut().insert(number, Rc::clone(&work));
        self.tells();
        let id = goes_on.clone().unwrap_or_else(|| format!("conversation-{number}"));
        let at = At {
            goes_on,
            agents: Rc::clone(self),
            work,
        };
        run::spawn(async move { at.clone().runs(does(wish, at), id).await });
        Ok(json!(number))
    }

    /// The studio hears what is new of an agent at work, if it waits for that. The end comes with the last of what it
    /// says, and why it failed after that.
    fn hears(&self, work: &Work) {
        let Some(call) = work.waits.get() else { return };
        let end = work.end.borrow().clone();
        if work.said.borrow().is_empty() && end.is_none() {
            return;
        }
        let said = work.said.take();
        let answer = match end {
            Some(Err(why)) if said.is_empty() => Err(why),
            Some(Ok(end)) => Ok(json!({ "said": said, "end": end })),
            _ => Ok(json!({ "said": said, "end": null })),
        };
        work.waits.set(None);
        work.heard.wake();
        if answer.as_ref().map_or(true, |answer| !answer["end"].is_null()) {
            self.works.borrow_mut().remove(&work.number);
        }
        self.answers(call, answer);
    }

    fn stops(&self, number: u64) {
        let work = self.works.borrow_mut().remove(&number);
        let Some(work) = work else { return };
        work.is_over.set(true);
        work.heard.wake();
        work.stopped.stop();
        let waits = self.waits.borrow();
        let own = waits.iter().filter(|(_, called)| {
            let of = called.work.as_ref();
            of.is_some_and(|of| Rc::ptr_eq(of, &work))
        });
        let calls: Vec<u64> = own.map(|(id, _)| *id).collect();
        self.next.borrow_mut().extend(calls.into_iter().map(Next::Cancel));
    }

    fn stops_those(&self, is: impl Fn(&Work) -> bool) {
        let works = self.works.borrow();
        let those: Vec<u64> = works.values().filter(|work| is(work)).map(|work| work.number).collect();
        drop(works);
        for number in those {
            self.stops(number);
        }
    }

    /// The studio has answered the call `id`. If that was for something that the person has pressed and has failed, those
    /// end that it has asked.
    pub(super) fn ends(&self, id: u64, answer: &Result<Json, Failure>) {
        if answer.is_err() {
            self.stops_those(|work| work.press == id);
        }
        let called = self.waits.borrow_mut().remove(&id);
        if let Some(comes) = called.and_then(|called| called.comes) {
            comes.give(answer.clone());
        }
    }

    /// The `page` is closed, and all that goes on for it ends.
    pub(super) fn closes(&self, page: u64) {
        self.stops_those(|work| work.page == page);
        self.offers.borrow_mut().retain(|offer| offer.page != page);
        self.tells();
    }

    /// What Glint does next for them, if there is anything to do.
    pub(super) fn next(&self) -> Option<Next> {
        self.next.borrow_mut().pop_front()
    }

    /// A call has got its number, and the studio is about to hear of it.
    pub(super) fn called(&self, id: u64, called: Called) {
        self.waits.borrow_mut().insert(id, called);
    }

    /// Has a tool of the `page` do something for the `agent`, which is at this `work` if the studio has asked it.
    fn uses(&self, page: u64, tool: &str, input: &Json, agent: &str, work: Option<&Rc<Work>>) -> Comes {
        let comes = Comes::new();
        self.next.borrow_mut().push_back(Next::Call(Called {
            method: "tool",
            params: json!({ "page": page, "name": tool, "input": input, "agent": agent }),
            comes: Some(comes.clone()),
            work: work.cloned(),
        }));
        comes
    }

    /// The names of those that work with what the `page` offers.
    fn here_for(&self, page: u64) -> Vec<String> {
        let is_last = self.offers.borrow().last().is_some_and(|offer| offer.page == page);
        let mut here = if is_last {
            self.connected.borrow().clone()
        } else {
            Vec::new()
        };
        let works = self.works.borrow();
        for work in works.values().filter(|work| work.page == page && !work.is_over.get()) {
            if !here.contains(&work.name) {
                here.push(work.name.clone());
            }
        }
        here
    }

    /// Tells the pages who is here, where that has changed.
    fn tells(&self) {
        let pages: Vec<u64> = self.offers.borrow().iter().map(|offer| offer.page).collect();
        for page in pages {
            let here = self.here_for(page);
            let mut offers = self.offers.borrow_mut();
            let offer = offers.iter_mut().find(|offer| offer.page == page);
            let Some(offer) = offer.filter(|offer| offer.here != here) else {
                continue;
            };
            offer.here.clone_from(&here);
            self.next.borrow_mut().push_back(Next::Call(Called {
                method: "agents",
                params: json!({ "page": page, "here": here }),
                comes: None,
                work: None,
            }));
        }
    }
}

impl At {
    /// Has the function run that stands in for the agent, in the conversation with this `id`.
    async fn runs(self, does: Going<Ends>, id: String) {
        let Self { agents, work, .. } = self;
        let stopped = async {
            work.stopped.stopped().await;
            None
        };
        let end = match run::first_of(async { Some(does.await) }, stopped).await {
            Some(Ok(text)) => {
                let text = if text.is_empty() {
                    work.lastly.borrow().clone()
                } else {
                    text
                };
                Ok(json!({ "id": id, "text": text }))
            }
            Some(Err(why)) => Err(Failure::Said(why)),
            None => Err(Failure::Cancelled),
        };
        *work.end.borrow_mut() = Some(end);
        work.is_over.set(true);
        agents.hears(&work);
        agents.tells();
    }
}
