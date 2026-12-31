//! The coat of arms of a house, for a name that somebody types, and the windows that belong to it.

use super::of_theme::{Choice, windows_for};
use super::studio::{Side, Studio};
use super::work::{How, Known};
use crate::does;
use crate::making::arms::{arms_of, banner_of, name_of, theme_of};
use crate::making::letters::{is_space, trimmed};
use crate::sdk::fault::Done;
use crate::sdk::page::{Block, ui};
use crate::sdk::picture::Picture;
use crate::sdk::talk::Going;
use crate::sdk::words::say;
use crate::t;
use serde_json::Value as Json;
use std::cell::RefCell;
use std::rc::Rc;

/// How many houses there are at once.
const MANY: usize = 6;

/// How many letters of a name are in that of the theme, which others only get with 40 at the most.
const LONGEST: usize = 30;

/// A coat of arms and its window.
#[derive(Clone)]
struct House {
    choice: Choice,
    /// What the theme is called once it is on. As a small window it has the name alone, for which there is room.
    called: String,
    /// The arms, as a picture.
    banner: Rc<str>,
}

impl AsRef<Choice> for House {
    fn as_ref(&self) -> &Choice {
        &self.choice
    }
}

/// What there is to see: the houses for what was typed, after so many turns, and the one that is seen large.
#[derive(Clone)]
struct Shown {
    typed: String,
    turn: usize,
    houses: Vec<House>,
    large: Option<House>,
}

/// The house with the coat of arms number `nth` of a name. Without a `title` it is called by its charge.
fn house_of(name: &str, nth: usize, title: Option<&str>) -> House {
    let arms = arms_of(name, nth);
    let short: String = name.chars().take(LONGEST).collect();
    let short = trimmed(&short);
    let title = title.map_or_else(|| say(name_of(&arms)), str::to_owned);
    House {
        choice: Choice::new(theme_of(&arms, short), false, title),
        called: t!("House of {name}", name = short),
        banner: banner_of(&arms).into(),
    }
}

/// The houses for what somebody `typed`, other ones at each `turn`. As long as that is nothing, each house has a name of
/// its own.
fn houses_for(typed: String, turn: usize) -> Shown {
    let name = trimmed(&typed);
    let houses: Vec<House> = if name.is_empty() {
        // For translators: first names, with a space between any two of them.
        let names = t!("Olive Milo Zoe Otto Lily Theo");
        let names = names.split(is_space).filter(|one| !one.is_empty());
        names.map(|one| house_of(one, turn, Some(one))).collect()
    } else {
        (0..MANY).map(|nth| house_of(name, turn * MANY + nth, None)).collect()
    };
    Shown {
        large: houses.first().cloned(),
        typed,
        turn,
        houses,
    }
}

/// The page.
struct ArmsOf {
    studio: Studio,
    /// What the page showed for each look that the window had from here. So "Undo" brings that back too.
    known: Known<Shown>,
    shown: RefCell<Shown>,
}

/// Coats of arms for a name. A press on one has the window of that house.
#[must_use]
pub fn arms(studio: &Studio) -> Rc<dyn Side> {
    Rc::new(ArmsOf {
        studio: studio.clone(),
        known: Known::default(),
        shown: RefCell::new(houses_for(String::new(), 0)),
    })
}

impl ArmsOf {
    async fn wears(&self, house: House) -> Done {
        let work = self.studio.work();
        let mut theme = (*house.choice.theme).clone();
        theme.insert("name".into(), Json::from(house.called.as_str()));
        work.change(house.called.clone(), |_| theme, How::default()).await?;
        self.shown.borrow_mut().large = Some(house);
        self.known.set(work, self.shown.borrow().clone());
        Ok(())
    }
}

impl Side for ArmsOf {
    fn opens(self: Rc<Self>) -> Going<Done> {
        if let Some(shown) = self.known.get(self.studio.work()) {
            *self.shown.borrow_mut() = (*shown).clone();
        }
        Box::pin(async { Ok(()) })
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let (me, work) = (&self, self.studio.work());
        let Shown {
            typed, houses, large, ..
        } = self.shown.borrow().clone();
        let banner = large.map(|House { called, banner, .. }| {
            let picture = Picture::of_bytes(banner.as_bytes());
            ui::picture(picture, called).id("arms")
        });
        let houses = houses.into_iter().map(|house| House {
            choice: house.choice.on(work.is_dark()),
            ..house
        });
        let others = does!(
            [me] || {
                let Shown { typed, turn, .. } = me.shown.borrow().clone();
                *me.shown.borrow_mut() = houses_for(typed, turn + 1);
                Ok(())
            }
        );
        let wears = does!([me] |house: House| { me.wears(house).await });
        vec![
            ui::input(t!("A name"), typed)
                .more("placeholder", t!("Yours, or that of your team"))
                .on_text(does!([me] |typed: String| {
                    *me.shown.borrow_mut() = houses_for(typed, 0);
                    Ok(())
                }))
                .into(),
            banner.into(),
            ui::button(t!("Six others"), others).icon("refresh-cw").into(),
            windows_for(work, "houses", houses.collect(), wears).into(),
        ]
    }
}

#[cfg(test)]
mod tests;
