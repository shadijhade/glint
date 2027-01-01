//! The person's agents in the studio: who is here, what one of them was asked for, and what becomes of it. All of that
//! goes on for as long as the studio is open, whichever of its pages is seen.

use super::left::{Left, leave, left};
use super::sight::Sight;
use super::talk::Talk;
use crate::making::agent::about::{ABOUT, Around, wish_of};
use crate::making::agent::deeds::deed_of;
use crate::making::agent::desk::{Desk, Hands, Look, Reply, Shown, Wanted};
use crate::making::agent::programs::Way;
use crate::making::agent::tools_for;
use crate::making::drawn::dressed::Side;
use crate::making::history::comes_from;
use crate::making::letters::trimmed;
use crate::making::photo::{MOST, main_colors};
use crate::making::theme::{Sides, Theme, style_of};
use crate::pages::background::calm::after;
use crate::pages::of_theme::Choice;
use crate::pages::studio::Studio;
use crate::pages::work::{How, sides_of};
use crate::sdk::agents::{self, Asked, Caller, Told, Tool};
use crate::sdk::fault::{Done, Fault, Stop};
use crate::sdk::files::Item;
use crate::sdk::looks::{self, Ideas};
use crate::sdk::now;
use crate::sdk::picture::{Picture, Pixels};
use crate::sdk::run::{self, Later};
use crate::sdk::talk::Going;
use crate::sdk::words::say;
use crate::t;
use serde_json::Value as Json;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// After how long without a call an agent seems to have ended that the person has connected, in milliseconds.
const QUIET: f64 = 5.0 * 60_000.0;

/// How many pictures one can show with a wish, and how many an agent gets at once.
const FEW: usize = 4;

/// How large a picture is for an agent, and for its colors.
const LARGE: f64 = 1200.0;
const SMALL: f64 = 160.0;

/// How good a picture is written for an agent.
const GOOD: f64 = 85.0;

/// The tool with which an agent has the person choose.
const ASKS: &str = "let_them_choose";

/// What an agent hears that goes on though the person has stopped it.
const HELD: &str = "The person has pressed Stop, and nothing is changed. Use no more tools now. A button on the page of \
     the Theme Studio in Glint lets you go on: say so to them, and wait.";

/// An agent on this PC that Glint can start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    /// What Glint knows it by.
    pub id: String,
    /// What it is called.
    pub name: String,
}

/// How long an agent may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Time {
    /// A few minutes.
    #[default]
    Few,
    /// All the time that it needs.
    All,
}

impl Time {
    /// What it is known by.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Few => "few",
            Self::All => "all",
        }
    }

    /// The one that is known by this `name`.
    #[must_use]
    pub fn of(name: &str) -> Self {
        if name == Self::All.name() { Self::All } else { Self::Few }
    }
}

/// What an agent has the person choose from.
pub struct Question {
    /// What it asks.
    pub text: String,
    /// The looks.
    pub choices: Vec<Choice>,
    /// What the person writes about it.
    pub words: RefCell<String>,
    reply: Later<Done<Reply>>,
}

/// The one of each studio that is open.
pub struct Session {
    studio: Studio,
    /// How the page of the agents gets in front of the person.
    pub sight: Sight,
    offered: RefCell<Option<Later<Done>>>,
    /// The agents on this PC that Glint can start, the one that was asked last first.
    pub found: RefCell<Vec<Agent>>,
    /// How any other gets here. It is known once the studio is open for agents.
    pub way: RefCell<Option<Way>>,
    /// What they are called that are here now.
    pub here: RefCell<Vec<String>>,
    /// What the person is writing, and whom they have chosen for it.
    pub wish: RefCell<String>,
    /// See `wish`.
    pub chosen: RefCell<Option<String>>,
    /// How long it may take.
    pub time: Cell<Time>,
    /// The pictures that they have brought for it, and those that go with it.
    pub brought: RefCell<Vec<Rc<Shown>>>,
    /// See `brought`.
    pub picked: RefCell<Vec<Rc<Shown>>>,
    talk: RefCell<Option<Rc<Talk>>>,
    question: RefCell<Option<Rc<Question>>>,
    trouble: RefCell<Option<String>>,
    /// The one at work that Glint has started.
    asked: RefCell<Option<Asked>>,
    /// What those are called that the person has stopped.
    held: RefCell<Vec<String>>,
    quiet: RefCell<Option<Stop>>,
}

impl Session {
    /// The one of this `studio`.
    #[must_use]
    pub fn new(studio: &Studio) -> Rc<Self> {
        let session = Rc::new(Self {
            studio: studio.clone(),
            sight: Sight::new(studio.given()),
            offered: RefCell::default(),
            found: RefCell::default(),
            way: RefCell::default(),
            here: RefCell::default(),
            wish: RefCell::default(),
            chosen: RefCell::default(),
            time: Cell::default(),
            brought: RefCell::default(),
            picked: RefCell::default(),
            talk: RefCell::default(),
            question: RefCell::default(),
            trouble: RefCell::default(),
            asked: RefCell::default(),
            held: RefCell::default(),
            quiet: RefCell::default(),
        });
        studio.given().signal.on_stop({
            let session = Rc::clone(&session);
            move || {
                session.waits_no_more();
                session.keeps();
            }
        });
        session
    }

    /// All that there is of the one that was at work last.
    pub fn talk(&self) -> Option<Rc<Talk>> {
        self.talk.borrow().clone()
    }

    /// What the person is asked just now.
    pub fn question(&self) -> Option<Rc<Question>> {
        self.question.borrow().clone()
    }

    /// Why nothing has come of a wish.
    pub fn trouble(&self) -> Option<String> {
        self.trouble.borrow().clone()
    }

    /// The agent that gets the next wish.
    pub fn agent(&self) -> Option<Agent> {
        let (found, chosen) = (self.found.borrow(), self.chosen.borrow());
        let is_chosen = |agent: &&Agent| chosen.as_ref() == Some(&agent.id);
        found.iter().find(is_chosen).or_else(|| found.first()).cloned()
    }

    /// Whether the last one was stopped, and only the person can let it go on.
    pub fn is_held(&self) -> bool {
        let talk = self.talk();
        talk.is_some_and(|talk| talk.agent.is_none() && self.held.borrow().contains(&talk.name))
    }

    /// Whether the look is the one that there was before the last agent.
    pub fn is_back(&self) -> bool {
        let here = self.studio.work().history().here;
        self.talk().is_some_and(|talk| talk.before == here)
    }

    /// Whether there is something to ask an agent for.
    pub fn has_wish(&self) -> bool {
        !trimmed(&self.wish.borrow()).is_empty() || !self.picked.borrow().is_empty()
    }

    /// Whether one more picture can go with it.
    pub fn has_room(&self) -> bool {
        self.brought.borrow().len() < FEW
    }

    /// Takes these pictures along, as far as there is room.
    pub async fn takes(&self, items: &[Item]) -> Done {
        let room = FEW.saturating_sub(self.brought.borrow().len());
        let reads = items.iter().take(room).map(|item| {
            let (name, picture) = (item.name.clone(), item.picture());
            Box::pin(async move {
                let pixels = picture.fit(SMALL, SMALL).pixels().await?;
                Ok(Rc::new(Shown {
                    name,
                    data: picture.fit(LARGE, LARGE).encode("jpeg", GOOD).await?,
                    colors: main_colors(&pixels, MOST),
                }))
            }) as Going<Done<Rc<Shown>>>
        });
        let all: Vec<Rc<Shown>> = run::all(reads.collect()).await.into_iter().collect::<Done<_>>()?;
        self.brought.borrow_mut().extend(all.iter().cloned());
        self.picked.borrow_mut().extend(all);
        Ok(())
    }

    /// Lets agents come, for as long as the studio is open.
    pub async fn offer(self: &Rc<Self>) -> Done {
        let offered = self.offered.borrow().clone();
        let offered = offered.unwrap_or_else(|| {
            let (session, offered) = (Rc::clone(self), Later::new());
            *self.offered.borrow_mut() = Some(offered.clone());
            let given = offered.clone();
            // It goes on also when nobody waits for it.
            now::goes_on(async move {
                given.give(session.offers().await);
                Ok(())
            });
            offered
        });
        offered.seen().await
    }

    /// Gets ready what there is to know about agents. While one is at work, nobody looks for another.
    pub async fn open(self: &Rc<Self>) -> Done {
        if self.talk().is_some_and(|talk| talk.is_at_work.get()) {
            return Ok(());
        }
        self.offer().await?;
        let found = agents::found().await?;
        let found = found.as_array().into_iter().flatten().filter_map(|agent| {
            Some(Agent {
                id: agent["id"].as_str()?.to_owned(),
                name: agent["name"].as_str()?.to_owned(),
            })
        });
        *self.found.borrow_mut() = found.collect();
        Ok(())
    }

    async fn offers(self: &Rc<Self>) -> Done {
        self.recalls().await?;
        let tools = tools_for(Rc::new(Table(Rc::clone(self)))).into_iter().map(|tool| {
            let session = Rc::clone(self);
            tool.instead(move |tool| {
                move |input, caller| {
                    let (session, tool) = (Rc::clone(&session), tool.clone());
                    async move { session.uses(&tool, input, caller).await }
                }
            })
        });
        let session = Rc::clone(self);
        let changes = move |here: Json| {
            session.meets(names_in(&here));
            async { Ok(()) }
        };
        let answer = agents::offer(ABOUT, tools.collect(), Some(changes)).await?;
        *self.here.borrow_mut() = names_in(&answer["here"]);
        *self.way.borrow_mut() = Some(Way {
            command: answer["command"].as_str().unwrap_or_default().to_owned(),
            args: names_in(&answer["args"]),
        });
        Ok(())
    }

    /// Has it all be there the next time that the studio is opened.
    fn keeps(&self) {
        leave(&Left {
            wish: self.wish.borrow().clone(),
            talk: self.talk().map(|talk| talk.kept()),
        });
    }

    /// Goes on where the person was the last time, unless the window has a look by now that has nothing to do with it.
    async fn recalls(&self) -> Done {
        let Some(last) = left().await? else {
            return Ok(());
        };
        *self.wish.borrow_mut() = last.wish;
        let history = self.studio.work().history();
        let Some(kept) = last.talk.filter(|kept| comes_from(&history, kept.before)) else {
            return Ok(());
        };
        let is_cut = kept.is_cut;
        let talk = Talk::again(kept);
        *self.talk.borrow_mut() = Some(Rc::clone(&talk));
        if !is_cut {
            return Ok(());
        }
        // Where nothing had become of it yet, the person has their words back.
        if !self.is_back() || talk.id.borrow().is_some() {
            let trouble = t!("{agent} was stopped as the studio closed", agent = talk.name.as_str());
            *self.trouble.borrow_mut() = Some(trouble);
        } else {
            self.clear();
            self.wishes_if_none(|| talk.wishes().pop().unwrap_or_default());
        }
        Ok(())
    }

    /// Has the field say this, if there is nothing in it.
    fn wishes_if_none(&self, words: impl FnOnce() -> String) {
        let mut wish = self.wish.borrow_mut();
        if wish.is_empty() {
            *wish = words();
        }
    }

    fn meets(&self, here: Vec<String>) {
        self.held.borrow_mut().retain(|name| here.contains(name));
        // One that Glint has started says itself how it ends.
        if let Some(talk) = self.talk()
            && talk.agent.is_none()
            && !here.contains(&talk.name)
        {
            talk.end();
        }
        *self.here.borrow_mut() = here;
    }

    /// Has an agent use a tool, and shows the person what it does.
    async fn uses(self: &Rc<Self>, tool: &Tool, input: Json, caller: Caller) -> Done<Told> {
        let agent = caller.agent.as_str().unwrap_or_default().to_owned();
        if self.held.borrow().contains(&agent) {
            return Ok(HELD.to_owned().into());
        }
        let work = self.studio.work();
        let history = work.history();
        let talk = self.talk_with(&agent);
        let deed = say(deed_of(&tool.name, &input, Side::of_dark(work.is_dark())));
        *talk.now.borrow_mut() = Some(deed.clone());
        self.sight.show();
        let step = input.get("step").and_then(Json::as_str).map(str::to_owned);
        let done = Doing {
            session: self,
            talk: &talk,
        };
        let end = tool.call(input, caller).await;
        if let Ok(told) = &end {
            // A step has a name of its own, and isn't told if nothing has come of it. A question was told as it was
            // asked.
            let is_told = if step.is_none() {
                tool.name != ASKS
            } else {
                work.history().here != history.here
            };
            if is_told {
                talk.does(step.unwrap_or(deed));
            }
            if let Some(picture) = told.pictures.first() {
                *talk.sees.borrow_mut() = Some(picture.as_slice().into());
            }
        }
        drop(done);
        if !Rc::ptr_eq(&work.history(), &history) {
            self.studio.renew().await?;
        }
        end
    }

    /// The talk that an agent goes on with. The first call of one that the person has connected begins another.
    fn talk_with(&self, name: &str) -> Rc<Talk> {
        self.waits_no_more();
        if let Some(talk) = self.talk() {
            if talk.is_at_work.get() {
                return talk;
            }
            if talk.name == name && !talk.is_over.get() {
                talk.begin();
                return talk;
            }
        }
        self.clear();
        let talk = Talk::new(name, self.studio.work().history().here, None);
        *self.talk.borrow_mut() = Some(Rc::clone(&talk));
        self.sight.tell(t!(
            "{agent} begins to change the look. You can watch it under “Your agent”.",
            agent = name
        ));
        talk
    }

    /// Takes it that an agent has ended, once it has done nothing for a while. Nobody says when one of those has.
    fn waits(self: &Rc<Self>, talk: &Rc<Talk>) {
        self.waits_no_more();
        if self.studio.given().signal.is_stopped() {
            return;
        }
        let dropped = Stop::new();
        *self.quiet.borrow_mut() = Some(dropped.clone());
        let (session, talk) = (Rc::clone(self), Rc::clone(talk));
        now::goes_on(async move {
            if after(QUIET, &dropped).await {
                talk.end();
                session.sight.show();
            }
            Ok(())
        });
    }

    fn waits_no_more(&self) {
        if let Some(quiet) = self.quiet.take() {
            quiet.stop();
        }
    }

    /// The look has its name. One that Glint has started has a word to say after that, and ends then.
    fn finishes(&self) {
        let Some(talk) = self.talk() else { return };
        talk.is_done.set(true);
        if talk.agent.is_some() {
            return;
        }
        talk.is_at_work.set(false);
        self.sight.tell(t!("{agent} is done", agent = talk.name.as_str()));
    }

    /// Has the chosen agent do what the person has written. It goes on while they press whatever they like.
    pub async fn begin(self: &Rc<Self>) -> Done {
        let work = self.studio.work();
        let picked = self.picked.borrow().clone();
        let is_at_work = || self.talk().is_some_and(|talk| talk.is_at_work.get());
        let Some(agent) = self.agent().filter(|_| self.has_wish() && !is_at_work()) else {
            return Ok(());
        };
        let words = match trimmed(&self.wish.borrow()) {
            "" => t!("Make it look like what I show you"),
            words => words.to_owned(),
        };
        work.catch_up().await?;
        let theme = work.theme();
        let goes_on = self.talk().filter(|talk| talk.agent.as_ref() == Some(&agent.id));
        let talk = goes_on.unwrap_or_else(|| Talk::new(&agent.name, work.history().here, Some(&agent.id)));
        let id = talk.id.borrow().clone();
        let wish = wish_of(
            &words,
            &Around {
                language: now::app().language.clone(),
                is_dark: work.is_dark(),
                goes_on: id.is_some(),
                has_look: !style_of(&theme).is_empty(),
                name: theme.get("name").and_then(Json::as_str).unwrap_or_default().to_owned(),
                before: talk.wishes(),
                has_pictures: !picked.is_empty(),
                is_long: self.time.get() == Time::All,
            },
        );
        let asked = agents::asked(&Json::from(agent.id), &wish, id.map(Json::from).as_ref());
        self.clear();
        self.wish.take();
        self.brings(&[]);
        *self.talk.borrow_mut() = Some(Rc::clone(&talk));
        self.release();
        talk.begin();
        talk.hears(words.clone(), &picked);
        self.keeps();
        *self.asked.borrow_mut() = Some(asked.clone());
        let session = Rc::clone(self);
        now::goes_on(async move {
            let end = follow(&session, &asked, &talk).await;
            session.ends(&asked, &talk, end, words, &picked);
            Ok(())
        });
        Ok(())
    }

    /// Has these pictures go with what the person writes next.
    fn brings(&self, pictures: &[Rc<Shown>]) {
        *self.brought.borrow_mut() = pictures.to_vec();
        *self.picked.borrow_mut() = pictures.to_vec();
    }

    /// An agent has ended, or was stopped.
    fn ends(&self, asked: &Asked, talk: &Rc<Talk>, end: Done, words: String, pictures: &[Rc<Shown>]) {
        // Something else can be under way since the person has stopped it. As the studio closes, it is kept as it was
        // then.
        let is_asked = self.asked.borrow().as_ref().is_some_and(|last| last.is(asked));
        let is_seen = self.talk().is_some_and(|own| Rc::ptr_eq(&own, talk));
        if !is_asked || !is_seen || self.studio.given().signal.is_stopped() {
            return;
        }
        self.asked.take();
        self.release();
        talk.end();
        match end {
            Ok(()) => self.sight.tell(t!("{agent} is done", agent = talk.name.as_str())),
            Err(fault) => self.fails(&fault, talk, words, pictures),
        }
        self.keeps();
    }

    /// An agent has ended with this `fault`, or was stopped, before it was done with what the person's `words` say.
    fn fails(&self, fault: &Fault, talk: &Talk, words: String, pictures: &[Rc<Shown>]) {
        let is_stop = *fault == Fault::Stopped;
        // Where nothing has become of it, there is nothing to go on with, and the person can say it otherwise.
        if self.is_back() && talk.id.borrow().is_none() {
            self.clear();
        }
        if self.talk().is_none() || !is_stop {
            self.wishes_if_none(|| words);
            if self.brought.borrow().is_empty() {
                self.brings(pictures);
            }
        }
        if is_stop {
            return self.sight.show();
        }
        let trouble = fault.to_string();
        *self.trouble.borrow_mut() = Some(trouble.clone());
        self.sight.tell(trouble);
    }

    /// Has the agent at work do nothing more. What it has made stays.
    pub fn stop(&self) {
        let Some(talk) = self.talk() else { return };
        talk.is_at_work.set(false);
        self.question.take();
        // One that the person has connected Glint can't end. That hears of it with its next call.
        self.held.borrow_mut().push(talk.name.clone());
        let asked = self.asked.borrow().clone();
        if let Some(asked) = asked {
            asked.stop();
        }
    }

    /// Lets the one go on that was stopped.
    pub fn release(&self) {
        if let Some(talk) = self.talk() {
            self.held.borrow_mut().retain(|name| *name != talk.name);
        }
    }

    /// Has the person choose, and says what they did whenever they do something.
    fn asks(&self, text: &str, looks: Vec<Look>) -> Going<Done<Reply>> {
        let seen = self.studio.work().is_dark();
        let choices = looks
            .into_iter()
            .map(|look| Choice::new(Rc::new(look.theme), look.is_dark.unwrap_or(seen), look.name));
        let reply = Later::new();
        *self.question.borrow_mut() = Some(Rc::new(Question {
            text: text.to_owned(),
            choices: choices.collect(),
            words: RefCell::default(),
            reply: reply.clone(),
        }));
        let talk = self.talk();
        if let Some(talk) = &talk {
            talk.does(t!("Asks you: {question}", question = text));
        }
        let name = talk.map(|talk| talk.name.clone()).unwrap_or_default();
        self.sight
            .tell(t!("{agent} asks you: {question}", agent = name, question = text));
        Box::pin(reply)
    }

    /// What the person says to the question: the look that they take, if it is one of them, and what they have written.
    pub async fn answer(self: &Rc<Self>, choice: Option<Choice>) -> Done {
        let (Some(question), Some(talk)) = (self.question(), self.talk()) else {
            return Ok(());
        };
        if let Some(choice) = &choice {
            let how = How::on(choice.is_dark);
            let put = |_: &Theme| (*choice.theme).clone();
            self.studio.work().change(choice.title.as_str(), put, how).await?;
        }
        let words = trimmed(&question.words.borrow()).to_owned();
        self.question.take();
        question.reply.give(Ok(Reply {
            look: choice.as_ref().map(|choice| choice.title.clone()),
            words: Some(words.clone()).filter(|words| !words.is_empty()),
        }));
        let has_said = !words.is_empty();
        let said = match &choice {
            _ if has_said => words,
            Some(choice) => t!("I take {name}", name = choice.title.as_str()),
            None => t!("None of these"),
        };
        if talk.agent.is_none() || !talk.is_over.get() {
            talk.hears(said, &[]);
            return Ok(());
        }
        if choice.is_none() && !has_said {
            return Ok(());
        }
        // It has ended meanwhile, and goes on with what they say. That costs them something, and they press a button
        // for it: a tile isn't one.
        *self.wish.borrow_mut() = said;
        if choice.is_none() {
            self.begin().await?;
        }
        Ok(())
    }

    /// Brings back the look that there was before the agent, or from there the one that it has made.
    pub async fn swap(&self) -> Done {
        let work = self.studio.work();
        let Some(talk) = self.talk() else {
            return Ok(());
        };
        if self.is_back() {
            return work.go_to(talk.after.get()).await;
        }
        talk.after.set(Some(work.history().here));
        work.go_to(Some(talk.before)).await
    }

    /// Begins with something else. The look stays as it is, and so does what the person is writing.
    pub fn clear(&self) {
        self.talk.take();
        self.question.take();
        self.trouble.take();
    }
}

/// An agent uses a tool. Once it doesn't any more, all is put in order for that, also where nobody waits for the tool
/// and it is given up halfway.
struct Doing<'a> {
    session: &'a Rc<Session>,
    talk: &'a Rc<Talk>,
}

impl Drop for Doing<'_> {
    fn drop(&mut self) {
        self.talk.now.take();
        if self.talk.agent.is_none() {
            self.session.waits(self.talk);
        }
        self.session.keeps();
    }
}

/// Hears what an agent says, until it ends.
async fn follow(session: &Session, asked: &Asked, talk: &Talk) -> Done {
    let mut at = 0;
    while let Some(said) = asked.said(at).await {
        at += 1;
        if let Some(says) = said.get("says").and_then(Json::as_str) {
            talk.says(says);
            session.sight.show();
        }
    }
    let end = asked.end().await?;
    *talk.id.borrow_mut() = end["id"].as_str().map(str::to_owned);
    talk.says(end["text"].as_str().unwrap_or_default());
    Ok(())
}

fn names_in(list: &Json) -> Vec<String> {
    let names = list.as_array().into_iter().flatten();
    names.filter_map(Json::as_str).map(str::to_owned).collect()
}

/// What the tools of the agents have before them.
struct Table(Rc<Session>);

impl Desk for Table {
    fn work(&self) -> Rc<dyn Hands> {
        Rc::new(self.0.studio.work().clone())
    }

    fn pictures(&self) -> Vec<Shown> {
        let talk = self.0.talk();
        let mut all = talk.map(|talk| talk.pictures.borrow().clone()).unwrap_or_default();
        all.extend(self.0.picked.borrow().iter().cloned());
        let last = all.len().saturating_sub(FEW);
        all.iter().skip(last).map(|shown| (**shown).clone()).collect()
    }

    fn sides_of(&self, theme: &Theme) -> Going<Done<Sides>> {
        let theme = theme.clone();
        Box::pin(async move { sides_of(&theme).await })
    }

    fn read(&self, text: &str) -> Going<Done<Theme>> {
        let text = text.to_owned();
        Box::pin(async move { looks::read(&text, None).await })
    }

    fn ideas(&self, wanted: Wanted) -> Going<Done<Vec<Theme>>> {
        Box::pin(looks::ideas(Ideas {
            count: wanted.count,
            seed: wanted.seed,
            words: wanted.words,
            colors: wanted.colors,
            is_dark: Some(wanted.is_dark),
        }))
    }

    fn png(&self, svg: &str) -> Going<Done<Vec<u8>>> {
        let picture = Picture::of_bytes(svg.as_bytes());
        Box::pin(async move { picture.encode("png", GOOD).await })
    }

    fn pixels(&self, svg: &str) -> Going<Done<Pixels>> {
        let picture = Picture::of_bytes(svg.as_bytes());
        Box::pin(async move { picture.pixels().await })
    }

    fn asks(&self, question: &str, looks: Vec<Look>) -> Going<Done<Reply>> {
        self.0.asks(question, looks)
    }

    fn done(&self) {
        self.0.finishes();
    }

    fn say(&self, text: &str) -> String {
        say(text)
    }
}
