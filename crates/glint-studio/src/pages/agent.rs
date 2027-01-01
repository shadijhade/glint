//! "Your agent": the person says what Glint should look like, and their own agent makes it. The window changes with each
//! of its steps while they watch, and any of them can be taken back.

pub mod connect;
pub mod examples;
pub mod left;
pub mod session;
pub mod sight;
pub mod talk;

#[cfg(test)]
mod tests;

use self::connect::connect;
use self::examples::examples;
use self::session::{Question, Session, Time};
use self::talk::{PARTS, Part, Talk};
use super::of_picture::PICTURES;
use super::of_theme::{Choice, windows_for};
use super::steps::steps;
use super::studio::{Side, Studio, Tab};
use crate::does;
use crate::making::agent::desk::Shown;
use crate::making::letters::{in_one_line, trimmed};
use crate::making::theme::Theme;
use crate::sdk::fault::Done;
use crate::sdk::files::{self, Item};
use crate::sdk::looks::{self, Shows};
use crate::sdk::page::{Block, Pick, ui};
use crate::sdk::picture::Picture;
use crate::sdk::talk::Going;
use crate::t;
use glint_model::i18n;
use serde_json::Value as Json;
use std::rc::Rc;

/// Where one gets an agent.
const AGENTS: [(&str, &str); 4] = [
    ("Claude Code", "https://code.claude.com/docs/en/quickstart"),
    ("Gemini CLI", "https://geminicli.com/docs/"),
    ("opencode", "https://opencode.ai/docs/"),
    ("Codex", "https://learn.chatgpt.com/docs/codex/cli"),
];

/// `text` in one line of Markdown, as it is, whatever signs are in it.
fn as_is(text: &str) -> String {
    ui::as_is(&in_one_line(text))
}

/// What was done, line by line, in a quieter voice than what was said.
fn quietly(deeds: &[String]) -> Block {
    let lines: Vec<String> = deeds.iter().map(|deed| format!("> {}", as_is(deed))).collect();
    ui::text(lines.join("  \n"))
}

/// What was said, and what was done after it.
fn partly(part: &Part) -> Block {
    let is_there = |words: &Option<String>| words.clone().filter(|words| !words.is_empty());
    vec![
        is_there(&part.wish)
            .map(|wish| ui::plain(&t!("“{words}”", words = wish)))
            .into(),
        is_there(&part.says).map(ui::text).into(),
        (!part.deeds.is_empty()).then(|| quietly(&part.deeds)).into(),
    ]
    .into()
}

/// The last that was said and done.
fn latest(talk: &Talk) -> Block {
    talk.parts.borrow().last().map(partly).into()
}

/// All before that, from the newest to the oldest.
fn earlier(talk: &Talk) -> Block {
    let parts = talk.parts.borrow();
    let before = parts.iter().rev().take(PARTS).skip(1);
    Block::Many(before.map(partly).collect())
}

/// Buttons that are apart from those that come after them.
fn apart(buttons: Vec<Block>) -> Block {
    ui::columns(vec![buttons])
}

/// The page of it.
struct Agents {
    studio: Studio,
    session: Rc<Session>,
}

/// The page where the person's own agent makes a look.
#[must_use]
pub fn agent(studio: &Studio) -> Rc<dyn Side> {
    Rc::new(Agents {
        studio: studio.clone(),
        session: studio.session(),
    })
}

impl Agents {
    fn field(&self, label: String, placeholder: String, lines: u8) -> Block {
        let session = &self.session;
        ui::input(label, session.wish.borrow().clone())
            .more("placeholder", placeholder)
            .more("lines", lines)
            .on_text(does!([session] |words: String| {
                *session.wish.borrow_mut() = words;
                Ok(())
            }))
            .into()
    }

    /// The pictures that go with the words, and the ways to bring one.
    fn pictures(&self) -> Block {
        let session = &self.session;
        let brought = session.brought.borrow().clone();
        let picked = session.picked.borrow().clone();
        let shown = |shown: Vec<Rc<Shown>>| {
            ui::tiles(shown)
                .id("shown")
                .size("small")
                .pick(Pick::Many)
                .picked(|shown| picked.iter().any(|own| Rc::ptr_eq(own, shown)))
                .picture(|shown| Picture::of_bytes(shown.data.as_slice()).into())
                .title(|shown| shown.name.clone())
                .on_change(does!([session] |picked: Vec<Rc<Shown>>| {
                    *session.picked.borrow_mut() = picked;
                    Ok(())
                }))
        };
        let pick = does!(
            [session] || {
                let item = files::pick(&t!("A picture"), &PICTURES).await?;
                session.takes(item.as_slice()).await
            }
        );
        vec![
            ui::dropped(
                t!("Show it to your agent"),
                does!([session] |items: Vec<Json>| {
                    let items: Vec<Item> = items.iter().map(Item::read).collect();
                    session.takes(&items).await
                }),
            )
            .types(&PICTURES)
            .into(),
            (!brought.is_empty()).then(|| shown(brought)).into(),
            session
                .has_room()
                .then(|| {
                    apart(vec![
                        ui::button(t!("Show it a picture…"), pick).icon("image-plus").into(),
                    ])
                })
                .into(),
        ]
        .into()
    }

    /// Whom the wish is for, where there are several.
    fn whom(&self) -> Block {
        let session = &self.session;
        let found = session.found.borrow();
        let Some(agent) = session.agent().filter(|_| found.len() > 1) else {
            return Block::Nothing;
        };
        let each = found.iter().map(|agent| (agent.id.clone(), agent.name.clone()));
        ui::choice(t!("Your agent"), &agent.id, each.collect())
            .on_text(does!([session] |id: String| {
                *session.chosen.borrow_mut() = Some(id);
                Ok(())
            }))
            .into()
    }

    /// How long it may be at work, and what the longer way is good for.
    fn time(&self) -> Block {
        let session = &self.session;
        let times = [(Time::Few, t!("A few minutes")), (Time::All, t!("As long as it needs"))];
        let times = times.map(|(time, label)| (time.name().to_owned(), label));
        let costs = || {
            ui::text(t!(
                "It paints light and dark by hand. That can take half an hour, and uses more of your account."
            ))
        };
        vec![
            ui::choice(t!("How long may it take?"), session.time.get().name(), times.to_vec())
                .on_text(does!([session] |time: String| {
                    session.time.set(Time::of(&time));
                    Ok(())
                }))
                .into(),
            (session.time.get() == Time::All).then(costs).into(),
        ]
        .into()
    }

    fn connecting(&self) -> Block {
        let studio = &self.studio;
        let label = t!("Connect another agent");
        let press = does!([studio] || { studio.over(t!("Connect another agent"), connect(&studio)).await });
        ui::button(label, press).icon("plug").into()
    }

    fn connected(&self) -> Block {
        let here = self.session.here.borrow();
        if here.is_empty() {
            return Block::Nothing;
        }
        let text = t!(
            "Connected: {names}. Say there what Glint should look like, and watch it here.",
            names = i18n::list(&here)
        );
        ui::note_in(text, "good")
    }

    /// There is no agent on this PC that Glint could start.
    fn alone(&self) -> Vec<Block> {
        let (studio, session) = (&self.studio, &self.session);
        let ways = AGENTS.map(|(name, address)| {
            let press = does!([studio] || { studio.given().open(address).await });
            ui::button(name, press).icon("external-link").into()
        });
        let look = does!(
            [studio, session] || {
                session.open().await?;
                if session.found.borrow().is_empty() {
                    studio.given().notify(&t!("Glint finds no agent on this PC yet"));
                }
                Ok(())
            }
        );
        let has_some = !session.here.borrow().is_empty();
        vec![
            self.connected(),
            has_some.then(|| self.pictures()).into(),
            ui::text(t!(
                "Say what Glint should look like, and your own AI agent makes it while you watch"
            )),
            ui::text(t!(
                "For that you need an agent on this PC, and an account with its maker:"
            )),
            apart(ways.to_vec()),
            ui::text(t!(
                "Glint finds Claude Code, Gemini CLI and opencode by itself. Others you connect once."
            )),
            apart(vec![
                ui::button(t!("Search again"), look).icon("refresh-cw").into(),
                self.connecting(),
            ]),
        ]
    }

    /// What an agent gets to know.
    fn sees(&self) -> Block {
        let agent = self.session.agent().map(|agent| agent.name).unwrap_or_default();
        ui::text(t!(
            "{agent} uses your own account. It sees this look, your words and what you show it, and no other files.",
            agent = agent
        ))
    }

    fn troubled(&self) -> Block {
        self.session.trouble().map(|trouble| ui::note_in(trouble, "bad")).into()
    }

    fn beginning(&self) -> Vec<Block> {
        let session = &self.session;
        let examples = examples().map(|example| {
            let wish = example.wish;
            let press = does!(
                [session, wish] || {
                    *session.wish.borrow_mut() = wish;
                    Ok(())
                }
            );
            ui::button(example.name, press).into()
        });
        vec![
            self.troubled(),
            self.connected(),
            self.field(
                t!("What should it look like?"),
                t!("A place, an hour, something you love…"),
                5,
            ),
            apart(examples.to_vec()),
            self.pictures(),
            self.whom(),
            self.time(),
            ui::button(t!("Make it"), does!([session] || { session.begin().await }))
                .main()
                .icon("sparkles")
                .off(!session.has_wish())
                .into(),
            self.connecting(),
            self.sees(),
        ]
    }

    fn choosing(&self, question: &Rc<Question>) -> Block {
        let session = &self.session;
        let words = question.words.borrow().clone();
        let (label, icon) = if trimmed(&words).is_empty() {
            (t!("None of these"), "x")
        } else {
            (t!("Say it"), "send")
        };
        let takes = does!([session] |choice: Choice| { session.answer(Some(choice)).await });
        vec![
            ui::text(format!("### {}", as_is(&question.text))),
            windows_for(self.studio.work(), "choices", question.choices.clone(), takes).into(),
            ui::input(t!("Or say what you would rather have"), words)
                .on_text(does!([question] |words: String| {
                    *question.words.borrow_mut() = words;
                    Ok(())
                }))
                .into(),
            ui::button(label, does!([session] || { session.answer(None).await }))
                .icon(icon)
                .into(),
        ]
        .into()
    }

    fn working(&self, talk: &Rc<Talk>, question: Option<&Rc<Question>>) -> Vec<Block> {
        let session = &self.session;
        let name = talk.name.as_str();
        let now = || {
            let now = talk.now.borrow().clone();
            ui::progress(now.unwrap_or_else(|| t!("{agent} is at work", agent = name)))
        };
        let sees = talk.sees.borrow().clone().filter(|_| question.is_none());
        let stop = does!(
            [session] || {
                session.stop();
                Ok(())
            }
        );
        let is_new = talk.agent.is_some() && talk.parts.borrow().len() == 1;
        let first = question.map_or_else(now, |question| self.choosing(question));
        vec![
            first,
            apart(vec![ui::button(t!("Stop"), stop).icon("square").into()]),
            latest(talk),
            is_new
                .then(|| {
                    ui::text(t!(
                        "You can look at other tabs meanwhile, or close the studio: it goes on."
                    ))
                })
                .into(),
            sees.map(|sees| ui::picture(Picture::of_bytes(sees), t!("What {agent} looks at", agent = name)))
                .into(),
            earlier(talk),
        ]
    }

    /// What the agent has made, beside what there was before, and where one goes from here.
    fn made(&self, talk: &Talk) -> Block {
        let (studio, session) = (&self.studio, &self.session);
        let (work, is_back) = (studio.work(), session.is_back());
        if is_back && talk.after.get().is_none() {
            return Block::Nothing;
        }
        let seen = |theme: &Theme| looks::picture(theme, work.is_dark(), Shows::default());
        let history = work.history();
        let before = history.moments.iter().find(|moment| moment.id == talk.before);
        let (label, icon) = if is_back {
            (t!("Bring it back"), "redo-2")
        } else {
            (t!("Take it all back"), "undo-2")
        };
        vec![
            before
                .filter(|_| !is_back)
                .map(|before| ui::compare(seen(&before.theme), seen(&work.theme()), t!("Before and after")))
                .into(),
            ui::button(t!("Save…"), does!([studio] || { studio.go(Tab::Finish, None).await }))
                .main()
                .icon("save")
                .into(),
            before
                .map(|_| ui::button(label, does!([session] || { session.swap().await })).icon(icon))
                .into(),
            ui::button(
                t!("All steps"),
                does!([studio] || { studio.over(t!("All steps"), steps(&studio)).await }),
            )
            .icon("clock-arrow-left")
            .into(),
        ]
        .into()
    }

    /// How the person has it go on. One that Glint hasn't started hears that in its own window.
    fn going_on(&self, talk: &Talk) -> Block {
        let session = &self.session;
        let (name, is_own) = (talk.name.as_str(), talk.agent.is_some());
        let again = does!([session] || { session.begin().await });
        let release = does!(
            [session] || {
                session.release();
                Ok(())
            }
        );
        let anew = does!(
            [session] || {
                session.clear();
                Ok(())
            }
        );
        vec![
            if is_own {
                self.field(t!("What should be different?"), t!("A little warmer, and no rain"), 3)
            } else {
                ui::text(t!(
                    "What should be different? Say it to {agent} in its own window.",
                    agent = name
                ))
            },
            self.pictures(),
            is_own.then(|| self.whom()).into(),
            apart(vec![
                is_own
                    .then(|| ui::button(t!("Go on"), again).icon("send").off(!session.has_wish()))
                    .into(),
                session
                    .is_held()
                    .then(|| ui::button(t!("Let {agent} go on", agent = name), release).icon("play"))
                    .into(),
                ui::button(t!("Something new"), anew).icon("sparkles").into(),
            ]),
        ]
        .into()
    }

    /// What the look is called now, and its line.
    fn named(&self) -> Block {
        let theme = self.studio.work().theme();
        let said = |key: &str| {
            let said = theme.get(key).and_then(Json::as_str);
            said.filter(|said| !said.is_empty())
        };
        vec![
            said("name").map(|name| ui::text(format!("### {}", as_is(name)))).into(),
            said("about").map(ui::plain).into(),
        ]
        .into()
    }

    fn ended(&self, talk: &Rc<Talk>, question: Option<&Rc<Question>>) -> Vec<Block> {
        let is_named = talk.is_done.get() && !self.session.is_back();
        vec![
            self.troubled(),
            question.map(|question| self.choosing(question)).into(),
            is_named.then(|| self.named()).into(),
            latest(talk),
            self.made(talk),
            self.going_on(talk),
            earlier(talk),
        ]
    }
}

impl Side for Agents {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Box::pin(async move { self.session.open().await })
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let session = &self.session;
        session.sight.sees();
        let question = session.question();
        match session.talk() {
            Some(talk) if talk.is_at_work.get() => self.working(&talk, question.as_ref()),
            Some(talk) => self.ended(&talk, question.as_ref()),
            None if session.found.borrow().is_empty() => self.alone(),
            None => self.beginning(),
        }
    }
}
