//! The tab "Garden": looks are bred. The window has the look of one of the children, that one gets children of its own,
//! and each generation stays there to go back to.

use super::alone::alone;
use super::background::calm::after;
use super::mixing::{Look, mixing, second, window_of};
use super::names::named;
use super::parts::name_of_part;
use super::studio::{Side, Studio, Tab};
use super::work::{How, Known, name_of};
use crate::does;
use crate::making::chance::new_seed;
use crate::making::garden::{How as Grows, children};
use crate::making::theme::{PARTS, Part, Theme, palette_of};
use crate::sdk::fault::{Done, Stop};
use crate::sdk::now;
use crate::sdk::page::{Block, ListOf, Pick, ui};
use crate::sdk::talk::Going;
use crate::t;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// How many children there are at once, and how many parents have room in one line.
const MANY: usize = 6;
const IN_LINE: usize = 5;

/// How long the slider rests before there are children for where it is, in milliseconds.
const RESTS: f64 = 300.0;

/// One look or two, and their children.
#[derive(Clone)]
struct Nest {
    parents: Vec<Look>,
    /// Another one gives other children.
    seed: f64,
    children: Vec<Rc<Theme>>,
}

/// All nests from the first on.
#[derive(Clone)]
struct Line {
    nests: Vec<Rc<Nest>>,
    /// The number of the one that is seen.
    at: usize,
    /// The parent or the child that the window looks like.
    on: Rc<Theme>,
}

impl Line {
    fn nest(&self) -> Option<&Rc<Nest>> {
        self.nests.get(self.at)
    }

    fn is_on(&self, theme: &Rc<Theme>) -> bool {
        Rc::ptr_eq(&self.on, theme)
    }

    /// Whether the window has a parent of the nest that is seen, and so none of its children.
    fn is_parent_on(&self) -> bool {
        self.nest()
            .is_some_and(|nest| nest.parents.iter().any(|parent| self.is_on(&parent.theme)))
    }

    /// The parents of all nests, each with the number of its own.
    fn parents(&self) -> impl DoubleEndedIterator<Item = Parent> {
        let nests = self.nests.iter().enumerate();
        nests.flat_map(|(at, nest)| {
            nest.parents.iter().map(move |parent| Parent {
                theme: Rc::clone(&parent.theme),
                at,
            })
        })
    }

    /// As many of them as there is room for around the nest that is seen.
    fn parents_in_line(&self) -> Vec<Parent> {
        let all: Vec<Parent> = self.parents().collect();
        let here = all.iter().rposition(|parent| parent.at == self.at).unwrap_or(0);
        let first = here.saturating_sub(2).min(all.len().saturating_sub(IN_LINE));
        all.into_iter().skip(first).take(IN_LINE).collect()
    }
}

/// A parent, and the number of its nest.
#[derive(Clone)]
struct Parent {
    theme: Rc<Theme>,
    at: usize,
}

/// The tab.
struct Garden {
    studio: Studio,
    wild: Cell<f64>,
    locked: RefCell<Vec<Part>>,
    /// Nothing before the tab is opened.
    line: RefCell<Option<Line>>,
    /// What there was in the garden for each look that the window had here. So "Undo" brings back the children too.
    known: Known<Line>,
    /// What waits for the slider to rest.
    rests: RefCell<Option<Stop>>,
}

/// The tab "Garden".
#[must_use]
pub fn garden(studio: &Studio) -> Rc<dyn Side> {
    Rc::new(Garden {
        studio: studio.clone(),
        wild: Cell::new(60.0),
        locked: RefCell::default(),
        line: RefCell::default(),
        known: Known::default(),
        rests: RefCell::default(),
    })
}

impl Garden {
    fn line(&self) -> Option<Line> {
        self.line.borrow().clone()
    }

    fn has(&self, line: Line) {
        self.known.set(self.studio.work(), line.clone());
        *self.line.borrow_mut() = Some(line);
    }

    /// The look that the garden goes on from.
    fn here(&self) -> Look {
        let mut here = Look::here(self.studio.work());
        if let Some(line) = &*self.line.borrow() {
            here.theme = Rc::clone(&line.on);
        }
        here
    }

    async fn bred(&self, parents: Vec<Look>, seed: f64) -> Done<Rc<Nest>> {
        let themes: Vec<Theme> = parents.iter().map(|parent| (*parent.theme).clone()).collect();
        let colors_of = |theme: &Theme, is_dark: bool| {
            let at = themes.iter().position(|one| std::ptr::eq(one, theme)).unwrap_or(0);
            let sides = parents.get(at).map(|parent| parent.sides.of(is_dark).clone());
            sides.unwrap_or_default()
        };
        let made = children(
            &themes,
            &Grows {
                count: MANY,
                seed,
                wild: self.wild.get(),
                locked: &self.locked.borrow(),
                seen: &colors_of,
            },
        );
        let children = named(&made, self.studio.work().is_dark(), seed).await?;
        Ok(Rc::new(Nest {
            children: children.into_iter().map(Rc::new).collect(),
            parents,
            seed,
        }))
    }

    /// The children of `parents` are the next generation, or replace this one while the window has its parent.
    async fn breeds(&self, parents: Vec<Look>) -> Done {
        let Some(on) = parents.first().map(|first| Rc::clone(&first.theme)) else {
            return Ok(());
        };
        let mut nests = self.line().map_or_else(Vec::new, |mut line| {
            let stays = if line.is_parent_on() { line.at } else { line.at + 1 };
            line.nests.truncate(stays);
            line.nests
        });
        let at = nests.len();
        nests.push(self.bred(parents, new_seed()).await?);
        self.has(Line { nests, at, on });
        Ok(())
    }

    /// Breeds the nest that is seen anew. Its own seed gives the same children, but as wild as they are to be now.
    async fn breeds_again(&self, is_same: bool) -> Done {
        let Some(nest) = self.line().and_then(|line| line.nest().cloned()) else {
            return Ok(());
        };
        let seed = if is_same { nest.seed } else { new_seed() };
        let other = self.bred(nest.parents.clone(), seed).await?;
        let Some(mut line) = self.line() else {
            return Ok(());
        };
        if let Some(nest) = line.nests.get_mut(line.at) {
            *nest = other;
        }
        self.has(line);
        Ok(())
    }

    async fn goes_on(&self) -> Done {
        if self.line().is_some_and(|line| line.is_parent_on()) {
            self.breeds_again(false).await
        } else {
            self.breeds(vec![self.here()]).await
        }
    }

    fn tames(self: &Rc<Self>, wild: f64) {
        self.wild.set(wild);
        let dropped = Stop::new();
        if let Some(before) = self.rests.replace(Some(dropped.clone())) {
            before.stop();
        }
        let me = Rc::clone(self);
        now::goes_on(async move {
            if !after(RESTS, &dropped).await {
                return Ok(());
            }
            me.breeds_again(true).await?;
            me.studio.given().renew()
        });
    }

    async fn wears(&self, theme: Rc<Theme>, at: usize, generation: usize) -> Done {
        let Some(line) = self.line() else { return Ok(()) };
        // A look that has colors for one side only is seen on that one, also after a child that is for the other.
        let has_colors = |is_dark: &bool| !palette_of(&theme, *is_dark).is_empty();
        let sides: Vec<bool> = [false, true].into_iter().filter(has_colors).collect();
        let how = match sides.as_slice() {
            [is_dark] => How::on(*is_dark),
            _ => How::default(),
        };
        if !line.is_on(&theme) {
            let label = t!("Generation {n}", n = generation);
            let work = self.studio.work();
            work.change(label, |_| (*theme).clone(), how).await?;
        }
        self.has(Line { at, on: theme, ..line });
        Ok(())
    }

    /// What there is to cross the look with that is on, or to mix it with.
    fn near(&self) -> Vec<Rc<Theme>> {
        let Some(line) = self.line() else {
            return Vec::new();
        };
        let children = line.nest().map_or_else(Vec::new, |nest| nest.children.clone());
        let parents = line.parents().rev().map(|parent| parent.theme);
        let mut near: Vec<Rc<Theme>> = Vec::new();
        for theme in children.into_iter().chain(parents) {
            if !line.is_on(&theme) && !near.iter().any(|one| Rc::ptr_eq(one, &theme)) {
                near.push(theme);
            }
        }
        near
    }

    async fn crosses(self: Rc<Self>) -> Done {
        let me = Rc::clone(&self);
        let takes = move |other: Look| -> Going<Done> {
            let me = Rc::clone(&me);
            Box::pin(async move {
                me.breeds(vec![me.here(), other]).await?;
                me.studio.go(Tab::Garden, None).await
            })
        };
        let side = second(self.studio.work(), self.near(), takes);
        self.studio.over(t!("A second parent"), side).await
    }

    async fn mixes(&self) -> Done {
        let side = mixing(&self.studio, self.near());
        self.studio.over(t!("Mix with another look"), side).await
    }

    /// `tiles` with what a right click offers. The look that it makes belongs to nobody here, and can have children of its
    /// own.
    fn parts<Of: Clone + 'static>(
        self: &Rc<Self>,
        tiles: ListOf<Of>,
        look_of: impl Fn(&Of) -> &Theme + Clone + 'static,
    ) -> ListOf<Of> {
        let me = Rc::clone(self);
        let after = move || {
            if let Some(line) = me.line() {
                let on = me.studio.work().theme();
                me.has(Line { on, ..line });
            }
        };
        alone(tiles, self.studio.work(), look_of, after)
    }

    fn parents(self: &Rc<Self>, line: &Line) -> Block {
        let (me, work) = (self, self.studio.work());
        let tiles = ui::tiles(line.parents_in_line())
            .id("parents")
            .size("small")
            .pick(Pick::One)
            .picked(|parent| parent.at == line.at && line.is_on(&parent.theme))
            .picture(|parent| window_of(&parent.theme, work))
            .title(|parent| t!("Generation {n}", n = parent.at + 1))
            .on_change(does!([me] |picked: Vec<Parent>| {
                match picked.into_iter().next() {
                    Some(Parent { theme, at }) => me.wears(theme, at, at + 1).await,
                    None => Ok(()),
                }
            }));
        self.parts(tiles, |parent| &parent.theme).into()
    }

    fn children(self: &Rc<Self>, line: &Line) -> Block {
        let (me, work, at) = (self, self.studio.work(), line.at);
        let children = line.nest().map_or_else(Vec::new, |nest| nest.children.clone());
        let tiles = ui::tiles(children)
            .id("children")
            .size("medium")
            .pick(Pick::One)
            .picked(|theme| line.is_on(theme))
            .picture(|theme| window_of(theme, work))
            .title(|theme| name_of(theme).to_owned())
            .on_change(does!([me] |picked: Vec<Rc<Theme>>| {
                match picked.into_iter().next() {
                    Some(child) => me.wears(child, at, at + 2).await,
                    None => me.goes_on().await,
                }
            }));
        self.parts(tiles, |theme| &**theme).into()
    }
}

impl Side for Garden {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Box::pin(async move {
            let work = self.studio.work();
            if let Some(before) = self.known.get(work) {
                *self.line.borrow_mut() = Some((*before).clone());
                return Ok(());
            }
            self.breeds(vec![Look::here(work)]).await
        })
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let me = &self;
        let Some(line) = self.line() else {
            return Vec::new();
        };
        let (label, icon) = if line.is_parent_on() {
            (t!("Other children"), "dices")
        } else {
            (t!("Breed this one"), "sprout")
        };
        let locked = self.locked.borrow().clone();
        vec![
            self.parents(&line),
            ui::button(label, does!([me] || { me.goes_on().await }))
                .icon(icon)
                .main()
                .into(),
            ui::button(t!("A second parent"), does!([me] || { me.crosses().await })).into(),
            ui::button(t!("Mix with another look"), does!([me] || { me.mixes().await }))
                .icon("blend")
                .small()
                .into(),
            self.children(&line),
            ui::slider(t!("How wild they are"), self.wild.get())
                .more("unit", "%")
                .on_number(does!([me] |wild: f64| {
                    me.tames(wild);
                    Ok(())
                }))
                .into(),
            ui::table(PARTS.to_vec())
                .column(t!("What stays as it is"), |part| name_of_part(*part))
                .id("locked")
                .pick(Pick::Many)
                .picked(|part| locked.contains(part))
                .on_change(does!([me] |picked: Vec<Part>| {
                    *me.locked.borrow_mut() = picked;
                    me.breeds_again(true).await
                }))
                .into(),
        ]
    }
}

#[cfg(test)]
mod tests;
