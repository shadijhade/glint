//! The person's own agents, such as Claude Code, at work on the pages of a plugin. A page says what there is for them to do
//! there, and they can do nothing else.
//!
//! An agent runs `Glint.exe agent <the plugin's id>` as its MCP server (`worker`, `mcp`). That finds its way to Glint over
//! a pipe (`pipe`, `door`), which is there as long as a page has something for agents, and what the agent uses goes on to
//! the code of the plugin from here. While no page is open, it says what the last one had (`kept`).
//!
//! The person connects their agents to that by hand. Or they press a button on the page, and its code has Glint start one
//! (`work`) of those that Glint knows how to shut in (`table`). That one has a pipe of its own.

mod claude;
mod door;
mod gemini;
mod kept;
mod lines;
mod mcp;
mod opencode;
mod opencode2;
mod pipe;
mod table;
mod work;
mod worker;

pub(super) use table::{AGENTS, Agent};
pub use worker::serves_an_agent;
pub(crate) use worker::worker;

use self::kept::Kept;
pub(super) use self::pipe::base64;
use self::pipe::{Answered, ToAgent, line_of};
use self::work::{Asked, Step, Work, works};
use super::begun::Begun;
use super::talk::{Answer, NoAnswer, Talk};
use crate::fsx::tidy;
use crate::host::async_runtime::{Sender, Wanted, channel, spawn, spawn_while_wanted};
use crate::verbs::launch_exe;
use glint_model::paths::into_text;
use glint_model::plugins::agents::{Door, End, Heard, Known, Offer, Told};
use glint_model::plugins::wire::Failure;
use glint_model::plugins::{Grant, Permission};
use glint_win::pipes::HeldName;
use serde_json::{Map, Value as Json, json};
use std::hash::{BuildHasher as _, RandomState};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio::time::timeout;

/// How many can be at work for a plugin at once. Each costs the person something.
const MOST_AT_WORK: usize = 4;

/// How much there is that one at work has said and the code hasn't heard, before the agent waits for that.
const MOST_UNHEARD: usize = 16;

/// How long a tool of a page may take.
const FOR_A_TOOL: Duration = Duration::from_mins(10);

/// How long a page may take to hear who is here.
const FOR_HERE: Duration = Duration::from_secs(10);

/// The most bytes of the text that a tool gives an agent. Each of the agents would cut a much longer one, and point to a
/// file with the rest that it can't read.
const MOST_TEXT: usize = 60_000;

/// The most bytes of the pictures that a tool shows an agent. In base64 and with the text they fit into one line.
const MOST_PICTURES: usize = 5 << 20;

/// The most characters of the id of a conversation.
const LONGEST_ID: usize = 100;

/// What there is of a plugin for its agents.
#[derive(Debug, Clone)]
pub(super) struct About {
    /// What it is called.
    pub(super) name: String,
    /// The file with what the last of its pages had for them.
    pub(super) kept: PathBuf,
    /// The folder for the files of those that Glint starts.
    pub(super) folder: PathBuf,
    /// Those that Glint can start.
    pub(super) known: &'static [Agent],
}

/// The agents of one plugin.
#[derive(Debug)]
pub(super) struct Agents {
    /// Whether the plugin may have to do with any.
    is_allowed: bool,
    /// The plugin's id.
    id: String,
    about: About,
    talk: Arc<Talk>,
    now: Mutex<Now>,
    /// What the file has that is kept for them, once that was read.
    kept: Mutex<Option<Kept>>,
    /// Those that Glint has started.
    begun: Begun<Work>,
}

/// How things stand.
#[derive(Debug, Default)]
struct Now {
    /// What pages have for them. That of the last is for those that the person has connected.
    offers: Vec<Offered>,
    /// Those that have come over a pipe.
    here: Vec<Here>,
    /// Where those work that Glint has started, with a number for each.
    places: Vec<(u64, Place)>,
    /// Lets in those that the person has connected.
    door: Option<Wanted<()>>,
    /// The last number that something here got.
    last: u64,
    /// What a page had last, open or not.
    newest: Option<Arc<Offer>>,
}

/// What a page has for agents.
#[derive(Debug)]
struct Offered {
    page: u64,
    offer: Arc<Offer>,
    /// That as an agent's program hears of it.
    line: Arc<[u8]>,
    /// What those are called that work with it, as far as the page knows.
    here: Vec<String>,
}

/// An agent that has come over a pipe.
#[derive(Debug)]
struct Here {
    number: u64,
    name: String,
    /// The page that it works for, if one has asked it.
    page: Option<u64>,
    /// Hears what there is for it.
    tell: Sender<Arc<[u8]>>,
    /// What it has heard of that last.
    knows: Arc<[u8]>,
    /// Is closed when it has to go.
    over: Arc<Semaphore>,
}

/// Where an agent works that Glint has started.
#[derive(Debug, Clone, Copy)]
struct Place {
    page: u64,
    /// What the agent is called.
    name: &'static str,
}

/// An agent that is here, for whoever has its pipe. It is gone when this is.
#[derive(Debug)]
struct Guest {
    host: Arc<Agents>,
    number: u64,
    name: String,
    page: Option<u64>,
}

/// The place of an agent at work. Nobody is there any more when this is gone.
#[derive(Debug)]
struct Taken {
    host: Arc<Agents>,
    number: u64,
}

impl Agents {
    /// None yet for the plugin with this `id`, which `may` do this. Its code hears of them over `talk`.
    pub(super) fn new(id: &str, may: &[Permission], about: About, talk: Arc<Talk>) -> Arc<Self> {
        Arc::new(Self {
            is_allowed: may.iter().any(|entry| entry.grants.contains(&Grant::Agents)),
            id: id.to_owned(),
            about,
            talk,
            now: Mutex::default(),
            kept: Mutex::default(),
            begun: Begun::new("working agent", MOST_AT_WORK),
        })
    }

    /// Checks that the plugin may have to do with them.
    ///
    /// # Errors
    ///
    /// When it may not.
    pub(super) fn allows(&self) -> Result<(), Failure> {
        let why = "nothing in \"may\" lets the plugin have to do with the `agents` of the person";
        let is_allowed = self.is_allowed.then_some(());
        is_allowed.ok_or_else(|| Failure::Refused(why.into()))
    }

    /// The page `page` has this `offer` for them from now on. Gives what those are called that work with it already.
    ///
    /// # Errors
    ///
    /// When no agent could work with that.
    pub(super) fn offers(self: &Arc<Self>, page: u64, offer: Offer) -> Result<Vec<String>, Failure> {
        offer.check()?;
        let plugin = self.about.name.clone();
        let line = line_of(&ToAgent::Offer {
            plugin,
            offer: offer.clone(),
        });
        let mut now = self.now();
        let here = now.offers(page, Arc::new(offer), line.into());
        if now.door.is_none() {
            // Without a pipe, only those can work that Glint starts.
            let pipe = pipe::name(&self.id, None);
            now.door = pipe.map(|pipe| spawn_while_wanted(door::open(self.clone(), pipe)));
        }
        self.tells(&mut now);
        Ok(here)
    }

    /// How an agent is connected by hand, for the page `page`, and which work with that now. What there is for agents is
    /// written down for one that comes while no page is open.
    ///
    /// # Errors
    ///
    /// When nobody knows where Glint is.
    pub(super) fn door(&self, page: u64) -> Result<Door, Failure> {
        let glint = launch_exe().ok_or_else(|| Failure::Broken("nobody knows where Glint is".into()))?;
        let newest = self.now().newest.clone();
        self.keep(|kept| {
            kept.name.clone_from(&self.about.name);
            kept.offer = newest.as_deref().cloned().unwrap_or_default();
        });
        Ok(Door {
            command: into_text(glint),
            args: vec!["agent".into(), self.id.clone()],
            // One can have come while this was written, and the page has heard of that already.
            here: self.now().here_for(page),
        })
    }

    /// Those on this PC that Glint can start, the one that was asked last first.
    pub(super) fn found(&self) -> Vec<Known> {
        let mut last = None;
        self.keep(|kept| last.clone_from(&kept.asked));
        let known = self.about.known.iter();
        let mut found: Vec<Known> = known
            .filter(|agent| (agent.finds)().is_some())
            .map(|agent| agent.known)
            .collect();
        found.sort_by_key(|known| last.as_deref() != Some(known.id));
        found
    }

    /// Checks that the page `page` has something for them.
    ///
    /// # Errors
    ///
    /// When it has nothing.
    pub(super) fn has_offer(&self, page: u64) -> Result<(), Failure> {
        let has_one = self.now().offer_for(Some(page)).map(|_| ());
        has_one.ok_or_else(|| Failure::Broken("a page has to offer something before it asks an agent".into()))
    }

    /// Has the one with the id `agent` do what `wish` says with what the page `page` has, in the conversation that it
    /// `goes_on` with, if there is one. That is for the function that began with the `press`. Gives a number for it.
    ///
    /// # Errors
    ///
    /// When there is no such agent, or enough of them are at work.
    pub(super) fn asks(
        self: &Arc<Self>,
        (page, press): (u64, u64),
        agent: &str,
        wish: String,
        goes_on: Option<String>,
    ) -> Result<u64, Failure> {
        let known = self.about.known.iter().find(|one| one.known.id == agent);
        let agent = known.ok_or_else(|| Failure::Broken(format!("no agent on this PC has the id \"{agent}\"")))?;
        let goes_on = goes_on.filter(|id| !id.is_empty());
        if goes_on.as_ref().is_some_and(|id| !is_id(id)) {
            return Err(Failure::Broken("that is the id of no conversation".into()));
        }
        self.begun.takes_more()?;
        let name = agent.known.name;
        let mut now = self.now();
        let offer = now.offer_for(Some(page)).map(|offered| offered.offer.clone());
        let offer = offer.ok_or(Failure::Cancelled)?;
        let place = Place { page, name };
        now.last += 1;
        let taken = Taken {
            host: self.clone(),
            number: now.last,
        };
        now.places.push((taken.number, place));
        self.tells(&mut now);
        drop(now);
        let (tells, news) = channel(MOST_UNHEARD);
        let asked = Asked {
            agent,
            plugin: self.about.name.clone(),
            id: self.id.clone(),
            offer,
            wish,
            goes_on,
            ticket: ticket(),
            folder: self.about.folder.clone(),
        };
        let task = spawn_while_wanted(async move {
            let end = taken.host.has_work(asked, place, &tells).await;
            drop(taken);
            let _ = tells.send(Step::Ended(end)).await;
        });
        self.begun.add(Some(page), Work::new(press, news, task))
    }

    /// Has an agent do what it is `asked` for at its `place`, to which only that one gets, and `tells` what it says.
    ///
    /// # Errors
    ///
    /// Why it couldn't.
    async fn has_work(self: &Arc<Self>, asked: Asked, place: Place, tells: &Sender<Step>) -> Result<End, Failure> {
        let pipe = pipe::name(&asked.id, Some(&asked.ticket));
        let held = pipe.and_then(|pipe| HeldName::take(&pipe).ok().map(|name| (pipe, name)));
        let (pipe, name) = held.ok_or_else(|| Failure::Broken("Windows gives Glint no pipe for the agent".into()))?;
        let _door = spawn_while_wanted(door::receive(self.clone(), pipe, name, Some(place)));
        works(asked, tells).await
    }

    /// Remembers which one the person asked last: the one with the id `agent`.
    pub(super) fn has_asked(&self, agent: String) {
        self.keep(|kept| kept.asked = Some(agent));
    }

    /// What the one at `work` has said and done since this was last asked, once there is something.
    ///
    /// # Errors
    ///
    /// When it failed, or was stopped.
    pub(super) async fn heard(&self, work: u64) -> Result<Heard, Failure> {
        // One whose end the code hasn't heard is gone because it was stopped.
        let one = self.begun.get(work).map_err(|_| Failure::Cancelled)?;
        let heard = one.until_over(one.it.next()).await?;
        if !matches!(heard, Ok(Heard { end: None, .. })) {
            self.begun.end(work);
        }
        heard
    }

    /// Ends the one at `work`.
    pub(super) fn stops(&self, work: u64) {
        self.begun.end(work);
    }

    /// Nobody waits any more for the function that began with the `press`, so those end that it has asked.
    pub(super) fn is_over(&self, press: u64) {
        self.begun.end_if(|work| work.is_for(press));
    }

    /// What the agent is called that Glint has started for the page `page` and that is at work there still: the last one, if
    /// there are more.
    pub(super) fn at_work(&self, page: u64) -> Option<&'static str> {
        let now = self.now();
        let last = now.places.iter().rev().find(|(_, place)| place.page == page);
        last.map(|(_, place)| place.name)
    }

    /// The page `page` has nothing for them any more, and those end that it has asked.
    pub(super) fn closes(&self, page: u64) {
        self.begun.over(page, false);
        let mut now = self.now();
        now.closes(page);
        let door = if now.offers.is_empty() { now.door.take() } else { None };
        self.tells(&mut now);
        drop(now);
        // Whoever is there goes with it.
        drop(door);
    }

    /// The code has ended, and with it all that there was for them.
    pub(super) fn end_all(&self) {
        self.begun.end_all();
        let gone = std::mem::take(&mut *self.now());
        for one in &gone.here {
            one.over.close();
        }
    }

    /// The agent is here that the person knows as `name`, at its `place` if Glint has started it. It hears through `tell`
    /// what there is for it, and has to go when `over` is closed. `None` when there is nothing for it.
    fn comes(
        self: &Arc<Self>,
        name: String,
        place: Option<Place>,
        tell: Sender<Arc<[u8]>>,
        over: Arc<Semaphore>,
    ) -> Option<Guest> {
        let page = place.map(|place| place.page);
        let name = place.map_or(name, |place| place.name.to_owned());
        let mut now = self.now();
        let knows = now.offer_for(page)?.line.clone();
        tell.try_send(knows.clone()).ok()?;
        now.last += 1;
        let number = now.last;
        now.here.push(Here {
            number,
            name: name.clone(),
            page,
            tell,
            knows,
            over,
        });
        self.tells(&mut now);
        drop(now);
        Some(Guest {
            host: self.clone(),
            number,
            name,
            page,
        })
    }

    /// Something here is gone that had this `number`.
    fn goes(&self, number: u64) {
        let mut now = self.now();
        now.here.retain(|here| here.number != number);
        now.places.retain(|(one, _)| *one != number);
        self.tells(&mut now);
    }

    /// Tells the pages which agents work with them, where that is news. This goes out before anything that comes after it.
    fn tells(&self, now: &mut Now) {
        for (page, here) in now.news() {
            let params = json!({ "page": page, "here": here });
            let told = self.talk.call(self.talk.number(), "agents", params);
            drop(spawn(async move {
                let _ = timeout(FOR_HERE, told).await;
            }));
        }
    }

    /// Changes what is kept for the time that no page is open. When that can't be written, an agent hears less of it.
    fn keep(&self, change: impl FnOnce(&mut Kept)) {
        let mut last = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let last = last.get_or_insert_with(|| Kept::read(&self.about.kept));
        let mut kept = last.clone();
        change(&mut kept);
        if kept != *last {
            tidy(kept.write(&self.about.kept));
            *last = kept;
        }
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Now {
    /// The page `page` has this `offer` from now on, which an agent hears of as `line`. It is the last one then.
    fn offers(&mut self, page: u64, offer: Arc<Offer>, line: Arc<[u8]>) -> Vec<String> {
        self.newest = Some(offer.clone());
        self.offers.retain(|one| one.page != page);
        self.offers.push(Offered {
            page,
            offer,
            line,
            here: Vec::new(),
        });
        self.settle();
        let here = self.here_for(page);
        if let Some(last) = self.offers.last_mut() {
            last.here.clone_from(&here);
        }
        here
    }

    /// The page `page` has nothing for them any more.
    fn closes(&mut self, page: u64) {
        self.offers.retain(|one| one.page != page);
        self.settle();
    }

    /// Tells each of them what there is for it, where it knows something else. One goes for which there is nothing.
    fn settle(&mut self) {
        let Self { offers, here, .. } = self;
        for one in here {
            let line = offer_in(offers, one.page).map(|offered| &offered.line);
            let is_told = line.is_some_and(|line| {
                let knows = Arc::ptr_eq(line, &one.knows);
                one.knows = line.clone();
                // One that has read nothing for so long won't read this either.
                knows || one.tell.try_send(line.clone()).is_ok()
            });
            if !is_told {
                one.over.close();
            }
        }
    }

    /// What there is for one that works for the page `page`, or for those that the person has connected.
    fn offer_for(&self, page: Option<u64>) -> Option<&Offered> {
        offer_in(&self.offers, page)
    }

    /// What those are called that work with the page `page`, each name once.
    fn here_for(&self, page: u64) -> Vec<String> {
        let is_last = self.offers.last().is_some_and(|last| last.page == page);
        let connected = self.here.iter().filter(|one| is_last && one.page.is_none());
        let at_work = self.places.iter().filter(|(_, place)| place.page == page);
        let mut names: Vec<String> = Vec::new();
        for name in connected
            .map(|one| one.name.as_str())
            .chain(at_work.map(|(_, place)| place.name))
        {
            if !names.iter().any(|one| one == name) {
                names.push(name.to_owned());
            }
        }
        names
    }

    /// The pages with which others work than they know, and who that is.
    fn news(&mut self) -> Vec<(u64, Vec<String>)> {
        let now: Vec<_> = self.offers.iter().map(|one| self.here_for(one.page)).collect();
        let offers = self.offers.iter_mut().zip(now);
        let others = offers.filter(|(one, here)| one.here != *here);
        others
            .map(|(one, here)| {
                one.here.clone_from(&here);
                (one.page, here)
            })
            .collect()
    }
}

/// What there is among the `offers` for one that works for the page `page`, or for those that the person has connected.
fn offer_in(offers: &[Offered], page: Option<u64>) -> Option<&Offered> {
    match page {
        Some(page) => offers.iter().find(|one| one.page == page),
        None => offers.last(),
    }
}

impl Guest {
    /// What the tool called `tool` tells the agent, which gives it this `input`. It stops when nobody waits for this.
    fn uses(&self, tool: &str, input: &Map<String, Json>) -> impl Future<Output = Answered> + Send + 'static + use<> {
        let Self { host, name, page, .. } = self;
        let now = host.now();
        let offered = now.offer_for(*page).ok_or_else(|| "The page is closed".to_owned());
        let called = offered.and_then(|Offered { page, offer, .. }| {
            if !offer.tools.iter().any(|one| one.name == tool) {
                return Err(format!("There is no tool \"{tool}\" now"));
            }
            let params = json!({ "page": page, "name": tool, "input": input, "agent": name });
            Ok(host.talk.call(host.talk.number(), "tool", params))
        });
        drop(now);
        async move {
            match called {
                Ok(called) => match timeout(FOR_A_TOOL, called).await {
                    Ok(answer) => answered(answer),
                    Err(_) => Answered::failed(format!("The tool gave no answer within {FOR_A_TOOL:?}")),
                },
                Err(why) => Answered::failed(why),
            }
        }
    }
}

impl Drop for Guest {
    fn drop(&mut self) {
        self.host.goes(self.number);
    }
}

impl Drop for Taken {
    fn drop(&mut self) {
        self.host.goes(self.number);
    }
}

/// What an agent hears of the code's `answer` to what a tool was used for.
fn answered(answer: Result<Answer, NoAnswer>) -> Answered {
    let (told, bytes) = match answer {
        Ok(answer) => answer,
        Err(NoAnswer::Failed(why)) => return Answered::failed(why.to_string()),
        Err(NoAnswer::Ended) => return Answered::failed("The plugin has ended"),
    };
    let Ok(Told { text, pictures, fails }) = serde_json::from_value(told) else {
        return Answered::failed("The tool gave an answer that nobody can read");
    };
    let length = text.len();
    if length > MOST_TEXT {
        return Answered::failed(format!("{length} bytes of text: there can be {MOST_TEXT}"));
    }
    let size = pictures
        .iter()
        .fold(0_usize, |sum, (.., length)| sum.saturating_add(*length));
    if size > MOST_PICTURES {
        return Answered::failed(format!("{size} bytes of pictures: there can be {MOST_PICTURES}"));
    }
    let pictures = pictures.into_iter().map(|(kind, at, length)| {
        let picture = bytes.get(at..at.checked_add(length)?)?;
        Some((kind, base64(picture)))
    });
    match pictures.collect() {
        Some(pictures) => Answered { text, pictures, fails },
        None => Answered::failed("The tool gave a picture that isn't there"),
    }
}

/// Whether `id` can be that of a conversation. It goes to a program among its arguments, so it is a plain word.
fn is_id(id: &str) -> bool {
    let of_a_word = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
    let begins = id.bytes().next().is_some_and(|first| first.is_ascii_alphanumeric());
    begins && id.len() <= LONGEST_ID && id.bytes().all(of_a_word)
}

/// A word that nobody can guess.
pub(crate) fn ticket() -> String {
    // Each of these has other keys, of which Windows made up the first.
    let part = || RandomState::new().hash_one(());
    format!("{:016x}{:016x}", part(), part())
}

#[cfg(test)]
pub(super) mod stand_in;

#[cfg(test)]
mod tests;
