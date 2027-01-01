//! What the person and an agent have said to each other, and what the agent has done to the look: all that a page shows
//! of its work.

use crate::making::agent::desk::Shown;
use crate::making::js;
use crate::making::letters::trimmed;
use serde_json::Value as Json;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

/// The longest that is shown of something that an agent says at once.
const LONGEST: usize = 3_000;

/// How much there is to see at most of what was said and done.
pub const PARTS: usize = 40;

/// What one of them has said, and what was done after that.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Part {
    /// The person's words.
    pub wish: Option<String>,
    /// The agent's, in Markdown.
    pub says: Option<String>,
    /// What was done.
    pub deeds: Vec<String>,
}

/// What is kept of a talk until the studio is opened the next time: all but the pictures, which the agent has seen.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Kept {
    /// See [`Talk`].
    pub name: String,
    /// See [`Talk`].
    pub agent: Option<String>,
    /// See [`Talk`].
    pub before: u64,
    /// See [`Talk`].
    pub after: Option<u64>,
    /// See [`Talk`].
    pub parts: Vec<Part>,
    /// See [`Talk`].
    pub id: Option<String>,
    /// See [`Talk`].
    pub is_done: bool,
    /// Whether the agent was at work then.
    pub is_cut: bool,
}

fn text_in(value: &Json, key: &str) -> Option<String> {
    value.get(key).and_then(Json::as_str).map(str::to_owned)
}

impl Part {
    fn to_json(&self) -> Json {
        Json::Object(js::object([
            ("wish", self.wish.as_deref().map(Json::from)),
            ("says", self.says.as_deref().map(Json::from)),
            ("deeds", Some(Json::from(self.deeds.clone()))),
        ]))
    }

    fn of_json(value: &Json) -> Self {
        let deeds = value.get("deeds").and_then(Json::as_array).into_iter().flatten();
        Self {
            wish: text_in(value, "wish"),
            says: text_in(value, "says"),
            deeds: deeds.filter_map(Json::as_str).map(str::to_owned).collect(),
        }
    }
}

impl Kept {
    /// What is written of it.
    #[must_use]
    pub fn to_json(&self) -> Json {
        Json::Object(js::object([
            ("name", Some(Json::from(self.name.as_str()))),
            ("agent", self.agent.as_deref().map(Json::from)),
            ("before", Some(Json::from(self.before))),
            ("after", self.after.map(Json::from)),
            ("parts", Some(self.parts.iter().map(Part::to_json).collect())),
            ("id", self.id.as_deref().map(Json::from)),
            ("isDone", Some(Json::from(self.is_done))),
            ("isCut", Some(Json::from(self.is_cut))),
        ]))
    }

    /// The one that was written as `value`, if it is one.
    #[must_use]
    pub fn of_json(value: &Json) -> Option<Self> {
        let parts = value.get("parts").and_then(Json::as_array).into_iter().flatten();
        let is = |key: &str| value.get(key).and_then(Json::as_bool).unwrap_or(false);
        Some(Self {
            name: text_in(value, "name")?,
            agent: text_in(value, "agent"),
            before: value.get("before")?.as_u64()?,
            after: value.get("after").and_then(Json::as_u64),
            parts: parts.map(Part::of_json).collect(),
            id: text_in(value, "id"),
            is_done: is("isDone"),
            is_cut: is("isCut"),
        })
    }
}

/// All that there is of an agent's work.
#[derive(Default)]
pub struct Talk {
    /// What the agent is called.
    pub name: String,
    /// What Glint knows it by, if Glint has started it.
    pub agent: Option<String>,
    /// The moment of the history with the look that there was before.
    pub before: u64,
    /// The moment that the person left as they took all of it back.
    pub after: Cell<Option<u64>>,
    /// From the oldest to the newest.
    pub parts: RefCell<Vec<Part>>,
    /// What the person has shown it.
    pub pictures: RefCell<Vec<Rc<Shown>>>,
    /// What it does just now.
    pub now: RefCell<Option<String>>,
    /// What it has looked at last: a drawing of its own, or the window.
    pub sees: RefCell<Option<Arc<[u8]>>>,
    /// Whether it is at work.
    pub is_at_work: Cell<bool>,
    /// Whether nothing more comes of it until the person asks for something.
    pub is_over: Cell<bool>,
    /// Whether the look is as the agent wants to have it, and has its name.
    pub is_done: Cell<bool>,
    /// The id of the conversation, by which it goes on with that.
    pub id: RefCell<Option<String>>,
}

impl Talk {
    /// One with the agent of this `name`, which is at work. See the fields for the others.
    #[must_use]
    pub fn new(name: &str, before: u64, agent: Option<&str>) -> Rc<Self> {
        Rc::new(Self {
            name: name.to_owned(),
            agent: agent.map(str::to_owned),
            before,
            is_at_work: Cell::new(true),
            ..Self::default()
        })
    }

    /// One that was kept. Its agent does nothing more by itself.
    #[must_use]
    pub fn again(kept: Kept) -> Rc<Self> {
        Rc::new(Self {
            name: kept.name,
            agent: kept.agent,
            before: kept.before,
            after: Cell::new(kept.after),
            parts: RefCell::new(kept.parts),
            is_over: Cell::new(true),
            is_done: Cell::new(kept.is_done),
            id: RefCell::new(kept.id),
            ..Self::default()
        })
    }

    /// What is kept of it.
    #[must_use]
    pub fn kept(&self) -> Kept {
        let parts = self.parts.borrow();
        let last = parts.len().saturating_sub(PARTS);
        Kept {
            name: self.name.clone(),
            agent: self.agent.clone(),
            before: self.before,
            after: self.after.get(),
            parts: parts.iter().skip(last).cloned().collect(),
            id: self.id.borrow().clone(),
            is_done: self.is_done.get(),
            is_cut: self.is_at_work.get(),
        }
    }

    /// What the person has written to it so far.
    #[must_use]
    pub fn wishes(&self) -> Vec<String> {
        let parts = self.parts.borrow();
        parts.iter().filter_map(|part| part.wish.clone()).collect()
    }

    /// It gets to work.
    pub fn begin(&self) {
        self.is_at_work.set(true);
        self.is_over.set(false);
        self.is_done.set(false);
    }

    /// It does nothing more.
    pub fn end(&self) {
        self.is_at_work.set(false);
        self.is_over.set(true);
        self.now.take();
        self.sees.take();
    }

    /// The person says something to it, and can show it something with that.
    pub fn hears(&self, wish: impl Into<String>, pictures: &[Rc<Shown>]) {
        self.parts.borrow_mut().push(Part {
            wish: Some(wish.into()),
            ..Part::default()
        });
        self.pictures.borrow_mut().extend_from_slice(pictures);
    }

    /// It says something. What it ends with is mostly what it said last to that wish, and stands here once.
    pub fn says(&self, text: &str) {
        let says = js::first(trimmed(text), LONGEST);
        let is_there = |words: &Option<String>| words.as_ref().is_some_and(|words| !words.is_empty());
        let mut parts = self.parts.borrow_mut();
        let last = parts
            .iter()
            .rfind(|part| is_there(&part.says) || is_there(&part.wish))
            .and_then(|part| part.says.as_deref());
        if !says.is_empty() && Some(says) != last {
            let says = Some(says.to_owned());
            parts.push(Part {
                says,
                ..Part::default()
            });
        }
    }

    /// Something was done. The same twice in a row stands here once.
    pub fn does(&self, deed: impl Into<String>) {
        let deed = deed.into();
        let mut parts = self.parts.borrow_mut();
        if parts.is_empty() {
            parts.push(Part::default());
        }
        let last = parts.last_mut().filter(|part| part.deeds.last() != Some(&deed));
        if let Some(last) = last {
            last.deeds.push(deed);
        }
    }
}
