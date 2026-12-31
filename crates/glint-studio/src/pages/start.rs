//! Where somebody begins who doesn't know yet what they want: whole looks by chance or by a word, and the ways to begin
//! with something of one's own.

use super::alone::takes;
use super::beginnings::BEGINNINGS;
use super::names::named;
use super::of_theme::{Choice, side_for, windows};
use super::studio::{Side, Studio};
use super::work::{How, name_of};
use crate::making::chance::new_seed;
use crate::making::famous::{famous_in, in_famous};
use crate::making::garden::{How as Grows, children};
use crate::making::letters::trimmed;
use crate::making::theme::{Part, Theme, differs};
use crate::sdk::fault::Done;
use crate::sdk::looks::{self, Ideas};
use crate::sdk::page::{Block, ui};
use crate::sdk::talk::Going;
use crate::sdk::words::say;
use crate::{does, english, t};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// How many ideas there are at once.
const MANY: usize = 6;

/// How many looks are thought up for a part of one: some have nothing else there than the look that is on.
const TRIES: usize = 4;

/// What else a press can have by chance, where the rest stays.
struct Partly {
    icon: &'static str,
    label: &'static str,
    parts: &'static [Part],
}

static SOME: [Partly; 6] = [
    Partly {
        icon: "palette",
        label: english!("Other colors"),
        parts: &[Part::Colors],
    },
    Partly {
        icon: "app-window",
        label: english!("All but the colors"),
        parts: &[
            Part::Background,
            Part::Shapes,
            Part::Files,
            Part::Bars,
            Part::Text,
            Part::Stickers,
        ],
    },
    Partly {
        icon: "mountain-snow",
        label: english!("Another background"),
        parts: &[Part::Background],
    },
    Partly {
        icon: "shapes",
        label: english!("Other shapes and letters"),
        parts: &[Part::Shapes, Part::Text],
    },
    Partly {
        icon: "folder-open",
        label: english!("Other folders and files"),
        parts: &[Part::Files],
    },
    Partly {
        icon: "panel-top",
        label: english!("Other header and bars"),
        parts: &[Part::Bars],
    },
];

/// The tab.
struct Start {
    studio: Studio,
    words: RefCell<String>,
    seed: Cell<f64>,
    ideas: RefCell<Vec<Choice>>,
}

/// The tab "Begin".
#[must_use]
pub fn start(studio: &Studio) -> Rc<dyn Side> {
    Rc::new(Start {
        studio: studio.clone(),
        words: RefCell::default(),
        seed: Cell::new(new_seed()),
        ideas: RefCell::default(),
    })
}

impl Start {
    fn choice_of(&self, theme: Theme) -> Choice {
        let (is_dark, title) = (side_for(&theme, self.studio.work()), name_of(&theme).to_owned());
        Choice::new(theme, is_dark, title)
    }

    /// Looks for the words that were typed. If those name a palette that people know, they are in its colors, for both
    /// sides: one that was meant for the night is still seen in the dark.
    async fn thinks_up(&self, count: usize, seed: f64, is_dark: Option<bool>) -> Done<Vec<Choice>> {
        let words = trimmed(&self.words.borrow()).to_owned();
        let ideas = looks::ideas(Ideas {
            count,
            seed,
            is_dark,
            words: Some(words).filter(|words| !words.is_empty()),
            colors: None,
        });
        let ideas = ideas.await?;
        let colors = famous_in(&self.words.borrow());
        let choices = ideas.into_iter().map(|idea| {
            let known = colors.map(|colors| in_famous(&idea, colors));
            let choice = self.choice_of(idea);
            match known {
                Some(theme) => Choice::new(theme, choice.is_dark, choice.title),
                None => choice,
            }
        });
        Ok(choices.collect())
    }

    async fn thinks(&self) -> Done {
        let ideas = self.thinks_up(MANY, self.seed.get(), None).await?;
        *self.ideas.borrow_mut() = ideas;
        Ok(())
    }

    async fn has_others(&self) -> Done {
        self.seed.set(new_seed());
        self.thinks().await
    }

    async fn has_alike(&self) -> Done {
        let work = self.studio.work();
        let (theme, sides) = (work.theme(), work.sides());
        let made = children(
            std::slice::from_ref(&*theme),
            &Grows {
                count: MANY,
                seed: new_seed(),
                wild: 30.0,
                locked: &[],
                seen: &|_, is_dark| sides.of(is_dark).clone(),
            },
        );
        let named = named(&made, work.is_dark(), self.seed.get()).await?;
        let ideas = named.into_iter().map(|theme| self.choice_of(theme)).collect();
        *self.ideas.borrow_mut() = ideas;
        Ok(())
    }

    async fn surprises(&self) -> Done {
        let work = self.studio.work();
        let thought = self.thinks_up(1, new_seed(), Some(work.is_dark())).await?;
        let Some(Choice { theme, title, .. }) = thought.into_iter().next() else {
            return Ok(());
        };
        work.change(title, |_| (*theme).clone(), How::default()).await
    }

    /// Has the look have these `parts` by chance.
    async fn has_other(&self, parts: &[Part], label: String) -> Done {
        let work = self.studio.work();
        let thought = looks::ideas(Ideas {
            count: TRIES,
            seed: new_seed(),
            is_dark: Some(work.is_dark()),
            ..Ideas::default()
        });
        let (thought, now) = (thought.await?, work.theme());
        let is_other = |idea: &&Theme| differs(&now, idea).iter().any(|part| parts.contains(part));
        match thought.iter().find(is_other).or_else(|| thought.first()) {
            Some(idea) => takes(work, idea, parts, label).await,
            None => Ok(()),
        }
    }
}

impl Side for Start {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Box::pin(async move {
            if self.ideas.borrow().is_empty() {
                self.thinks().await?;
            }
            Ok(())
        })
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let (me, studio) = (&self, &self.studio);
        let (words, ideas) = (self.words.borrow().clone(), self.ideas.borrow().clone());
        let some = SOME.iter().map(|Partly { icon, label, parts }| {
            let press = does!([me] || { me.has_other(parts, say(label)).await });
            ui::button(say(label), press).icon(icon).small().into()
        });
        let ways = BEGINNINGS.iter().map(|way| {
            let press = does!([studio] || { way.opens(&studio).await });
            ui::button(way.label(), press).icon(way.icon).into()
        });
        vec![
            ui::button(t!("Surprise me"), does!([me] || { me.surprises().await }))
                .icon("dices")
                .main()
                .into(),
            some.collect::<Vec<Block>>().into(),
            ui::input(t!("A word or a mood"), words)
                .more("placeholder", t!("Rainy night, candy, old maps…"))
                .on_text(does!([me] |typed: String| {
                    *me.words.borrow_mut() = typed;
                    me.thinks().await
                }))
                .into(),
            windows(studio.work(), "ideas", ideas).into(),
            ui::text(t!("Right-click a look to take only its colors, or another part of it")),
            ui::button(t!("Six others"), does!([me] || { me.has_others().await }))
                .icon("refresh-cw")
                .into(),
            ui::button(t!("More like this"), does!([me] || { me.has_alike().await }))
                .icon("copy")
                .into(),
            ui::text(format!("### {}", t!("Or begin with"))),
            ui::columns(vec![ways.collect()]),
        ]
    }
}

#[cfg(test)]
mod tests;
