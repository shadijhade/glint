//! Questions in the person's own words, for which one of their agents finds the SQL.

use super::ask::Ask;
use super::cells::shortened;
use super::tools::ABOUT;
use glint_plugin::fault::Done;
use glint_plugin::letters::trimmed;
use glint_plugin::page::{Block, ui};
use glint_plugin::talk::Going;
use glint_plugin::{agents, does, say};
use serde_json::Value as Json;
use std::cell::RefCell;
use std::rc::Rc;

/// The most letters that are shown of what an agent says.
const MOST: usize = 3000;

/// One of the person's agents.
#[derive(Debug, Clone)]
struct Agent {
    id: Json,
    name: String,
}

/// What the person wants to know, and what an agent has said to that.
#[derive(Default)]
pub struct InWords {
    /// The agents on the PC. The one that was asked last comes first.
    found: Vec<Agent>,
    words: RefCell<String>,
    /// What an agent has answered last, and with which words.
    asked: RefCell<String>,
    said: RefCell<String>,
    /// The agent of the last answer, and the id of what was said there, for a question that goes on from there.
    last: RefCell<Option<(Json, Json)>>,
}

impl InWords {
    /// The part of the page for them. Where there is no agent, it has nothing in it.
    pub async fn find() -> Done<Self> {
        let found = agents::found().await?;
        let found = found.as_array().into_iter().flatten().map(|agent| Agent {
            id: agent.get("id").cloned().unwrap_or_default(),
            name: agent.get("name").and_then(Json::as_str).unwrap_or_default().to_owned(),
        });
        Ok(Self {
            found: found.collect(),
            ..Self::default()
        })
    }

    /// Whether the person has written something that no agent has answered yet.
    #[must_use]
    pub fn is_new(&self) -> bool {
        self.has_any() && *self.words.borrow() != *self.asked.borrow()
    }

    fn has_any(&self) -> bool {
        !trimmed(&self.words.borrow()).is_empty()
    }

    /// Takes away what was said, as the page has another answer now.
    pub fn clear(&self) {
        self.said.borrow_mut().clear();
    }
}

impl Ask {
    /// Asks the agent that was asked last.
    pub async fn ask_agent(self: &Rc<Self>) -> Done {
        match self.words.found.first() {
            Some(agent) => self.ask_this(agent).await,
            None => Ok(()),
        }
    }

    async fn ask_this(self: &Rc<Self>, agent: &Agent) -> Done {
        let words = &self.words;
        let wish = words.words.borrow().clone();
        words.clear();
        let looks = say!("{agent} looks at the tables", agent = &agent.name);
        self.stay.progress(None, Some(&looks)).await?;
        agents::offer(ABOUT, self.tools_for(&agent.name), None::<fn(Json) -> Going<Done>>).await?;
        let goes_on = words
            .last
            .borrow()
            .clone()
            .filter(|(last, _)| *last == agent.id)
            .map(|(_, id)| id);
        let end = agents::asked(&agent.id, &wish, goes_on.as_ref()).end().await?;
        let id = end.get("id").cloned().unwrap_or_default();
        words.last.replace(Some((agent.id.clone(), id)));
        words.asked.replace(wish);
        let text = end.get("text").and_then(Json::as_str).unwrap_or_default();
        words.said.replace(shortened(trimmed(text), MOST).into_owned());
        Ok(())
    }

    /// The part of the page for questions in the person's own words.
    pub fn in_words(self: &Rc<Self>) -> Block {
        let (me, words) = (Rc::clone(self), &self.words);
        if words.found.is_empty() {
            return Block::Nothing;
        }
        let field = ui::input(say!("In your own words"), &*words.words.borrow())
            .id("words")
            .more("placeholder", say!("What do you want to know?"))
            .more(
                "hint",
                say!("Your agent sees the tables and their rows, and uses your own account"),
            )
            .on_text(does!([me] | to: String | {
                me.words.words.replace(to);
                Ok(())
            }));
        let buttons = words.found.iter().enumerate().map(|(at, agent)| {
            let agent = agent.clone();
            let label = if at == 0 {
                say!("Ask {agent}", agent = &agent.name)
            } else {
                agent.name.clone()
            };
            let button = ui::button(label, does!([me, agent] || { me.ask_this(&agent).await })).off(!words.has_any());
            if at == 0 { button.icon("sparkles") } else { button }.into()
        });
        let said = words.said.borrow();
        let said = (!said.is_empty()).then(|| ui::text(&*said));
        vec![field.into(), buttons.collect::<Vec<Block>>().into(), said.into()].into()
    }
}
