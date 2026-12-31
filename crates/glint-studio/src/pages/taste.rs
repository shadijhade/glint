//! "This or that?": two looks stand side by side, and the person takes the one that they like better. After a few of
//! these the studio knows their taste, also the next time, and makes looks for it.

use super::of_theme::{Choice, windows, windows_for};
use super::studio::{Side, Studio};
use super::work::{How, name_of, seen_of};
use crate::does;
use crate::making::chance::new_seed;
use crate::making::fits::TAGS;
use crate::making::taste::{Taste, Traits, answered, best_of, refused, tags_of, traits_of, two_of, usual_of};
use crate::sdk::fault::Done;
use crate::sdk::looks::{self, Ideas};
use crate::sdk::page::{Block, ui};
use crate::sdk::run::{self, both};
use crate::sdk::store;
use crate::sdk::talk::Going;
use crate::sdk::words::say;
use crate::t;
use glint_model::i18n;
use serde_json::Value as Json;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// How many times somebody chooses, and after how many of these there can be looks for them already.
const ROUNDS: usize = 8;
const ENOUGH: usize = 3;

/// How many answers there have to be before the taste is said in words.
const SAYS: usize = 2;

/// How many looks are thought up for a question, and how many are shown in the end.
const MANY: usize = 24;
const BEST: usize = 6;

/// The key under which the taste is kept.
const KEPT: &str = "taste";

/// A look with what it is like.
#[derive(Clone)]
struct Look {
    choice: Choice,
    traits: Rc<Traits>,
}

impl Look {
    /// Whether this is the very same one.
    fn is(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.traits, &other.traits)
    }
}

impl AsRef<Choice> for Look {
    fn as_ref(&self) -> &Choice {
        &self.choice
    }
}

/// All of `looks` but those that are among `these`.
fn without(looks: Vec<Look>, these: &[Look]) -> Vec<Look> {
    let is_other = |look: &Look| !these.iter().any(|one| one.is(look));
    looks.into_iter().filter(is_other).collect()
}

fn traits_in(looks: &[Look]) -> Vec<Traits> {
    looks.iter().map(|look| (*look.traits).clone()).collect()
}

/// The looks with these numbers.
fn these(looks: &[Look], numbers: impl IntoIterator<Item = usize>) -> Vec<Look> {
    numbers.into_iter().filter_map(|at| looks.get(at).cloned()).collect()
}

async fn thinks_up(words: String) -> Done<Vec<Look>> {
    let themes = looks::ideas(Ideas {
        count: MANY,
        seed: new_seed(),
        words: Some(words.clone()).filter(|words| !words.is_empty()),
        ..Ideas::default()
    });
    // One of them is called just what it was asked for.
    let themes = themes
        .await?
        .into_iter()
        .filter(|theme| name_of(theme).to_lowercase() != words);
    let made = themes.enumerate().map(|(nth, theme)| {
        let mode = theme.get("mode").and_then(Json::as_str);
        let is_dark = mode.map_or(nth % 2 == 1, |mode| mode == "dark");
        Box::pin(async move {
            let traits = traits_of(&theme, is_dark, &seen_of(&theme, is_dark).await?);
            let title = name_of(&theme).to_owned();
            Ok(Look {
                choice: Choice::new(theme, is_dark, title),
                traits: Rc::new(traits),
            })
        }) as Going<Done<Look>>
    });
    run::all(made.collect()).await.into_iter().collect()
}

/// The page.
struct TasteOf {
    studio: Studio,
    taste: RefCell<Taste>,
    round: Cell<usize>,
    is_asking: Cell<bool>,
    /// The looks that weren't asked about.
    others: RefCell<Vec<Look>>,
    /// Those that were taken.
    liked: RefCell<Vec<Look>>,
    /// The two to choose from.
    two: RefCell<Vec<Look>>,
    /// The best ones in the end.
    best: RefCell<Vec<Look>>,
}

/// The page where somebody chooses.
pub async fn taste(studio: &Studio) -> Done<Rc<dyn Side>> {
    let taste = Taste::of_json(&store::get(KEPT).await?);
    Ok(Rc::new(TasteOf {
        studio: studio.clone(),
        round: Cell::new(0),
        is_asking: Cell::new(taste.answers == 0),
        taste: RefCell::new(taste),
        others: RefCell::default(),
        liked: RefCell::default(),
        two: RefCell::default(),
        best: RefCell::default(),
    }))
}

impl TasteOf {
    async fn asks(&self) -> Done {
        let new = thinks_up(String::new()).await?;
        let all = [self.others.take(), new].concat();
        let numbers: [usize; 2] = two_of(&self.taste.borrow(), &traits_in(&all)).into();
        let two = these(&all, numbers);
        *self.others.borrow_mut() = without(all, &two);
        *self.two.borrow_mut() = two;
        Ok(())
    }

    /// Finds the looks that are most to the taste, among all that there were and new ones that are asked for by it.
    async fn finds_best(&self) -> Done {
        let words = tags_of(&self.taste.borrow(), &TAGS).join(" ");
        let (some, more) = both(thinks_up(String::new()), thinks_up(words)).await;
        let all = [self.others.take(), self.liked.borrow().clone(), some?, more?].concat();
        let best = these(&all, best_of(&self.taste.borrow(), &traits_in(&all), BEST));
        *self.others.borrow_mut() = without(all, &best);
        *self.best.borrow_mut() = best;
        Ok(())
    }

    async fn wears(&self, look: &Look) -> Done {
        let Choice {
            theme, is_dark, title, ..
        } = look.choice.clone();
        let work = self.studio.work();
        work.change(title, |_| (*theme).clone(), How::on(is_dark)).await
    }

    async fn finishes(&self) -> Done {
        self.finds_best().await?;
        self.is_asking.set(false);
        let first = self.best.borrow().first().cloned();
        match first {
            Some(first) => self.wears(&first).await,
            None => Ok(()),
        }
    }

    async fn goes_on(&self, taste: Taste) -> Done {
        let kept = taste.to_json();
        *self.taste.borrow_mut() = taste;
        self.round.set(self.round.get() + 1);
        store::set(KEPT, &kept).await?;
        if self.round.get() < ROUNDS {
            self.asks().await
        } else {
            self.finishes().await
        }
    }

    async fn takes(&self, look: Look) -> Done {
        let other = self.two.borrow().iter().find(|one| !one.is(&look)).cloned();
        let other = other.unwrap_or_else(|| look.clone());
        self.liked.borrow_mut().push(look.clone());
        if self.round.get() + 1 < ROUNDS {
            self.wears(&look).await?;
        }
        let taste = answered(&self.taste.borrow(), &look.traits, &other.traits);
        self.goes_on(taste).await
    }

    async fn takes_neither(&self) -> Done {
        let two = self.two.borrow().clone();
        let all = [self.others.borrow().clone(), two.clone()].concat();
        let taste = refused(&self.taste.borrow(), &traits_in(&two), &usual_of(&traits_in(&all)));
        self.goes_on(taste).await
    }

    async fn chooses(&self) -> Done {
        self.round.set(0);
        self.is_asking.set(true);
        self.asks().await
    }

    async fn forgets(&self) -> Done {
        *self.taste.borrow_mut() = Taste::default();
        self.others.borrow_mut().clear();
        self.liked.borrow_mut().clear();
        store::set(KEPT, &Json::Null).await?;
        self.chooses().await
    }

    fn known(&self) -> Block {
        let taste = self.taste.borrow();
        let words: Vec<String> = if taste.answers < SAYS {
            Vec::new()
        } else {
            tags_of(&taste, &TAGS).into_iter().map(say).collect()
        };
        let says = || ui::text(t!("Your taste: {words}", words = i18n::list(&words)));
        (!words.is_empty()).then(says).into()
    }

    fn asking(self: &Rc<Self>) -> Vec<Block> {
        let (me, round) = (self, self.round.get());
        let two = self.two.borrow().clone();
        let enough = || ui::button(t!("That's enough"), does!([me] || { me.finishes().await })).icon("check");
        let takes = does!([me] |look: Look| { me.takes(look).await });
        vec![
            ui::text(t!("Take the one that you like better")),
            windows_for(self.studio.work(), "two", two, takes).size("large").into(),
            ui::button(t!("Neither of them"), does!([me] || { me.takes_neither().await }))
                .icon("x")
                .into(),
            (round >= ENOUGH).then(enough).into(),
            ui::text(t!("{n} of {count}", n = round + 1, count = ROUNDS)),
            self.known(),
        ]
    }

    fn found(self: &Rc<Self>) -> Vec<Block> {
        let me = self;
        let best = self.best.borrow().clone();
        vec![
            self.known(),
            ui::button(t!("Six others"), does!([me] || { me.finds_best().await }))
                .icon("refresh-cw")
                .main()
                .into(),
            ui::button(t!("Go on choosing"), does!([me] || { me.chooses().await }))
                .icon("scale")
                .into(),
            ui::button(t!("Forget my taste"), does!([me] || { me.forgets().await }))
                .icon("eraser")
                .small()
                .into(),
            windows(self.studio.work(), "best", best).into(),
        ]
    }
}

impl Side for TasteOf {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Box::pin(async move {
            if self.is_asking.get() && self.two.borrow().is_empty() {
                self.asks().await?;
            }
            if !self.is_asking.get() && self.best.borrow().is_empty() {
                self.finds_best().await?;
            }
            Ok(())
        })
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        if self.is_asking.get() {
            self.asking()
        } else {
            self.found()
        }
    }
}

#[cfg(test)]
mod tests;
