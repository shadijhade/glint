//! The tab "Effects": filters for the whole window, as a photo has them. Each is seen first as a small window of the
//! look with that effect on it, and those that are on have a slider each.

use super::added::added;
use super::studio::{Side, Studio};
use super::work::{How, Known, sides_of};
use crate::does;
use crate::making::effects::{Chosen, EFFECTS, Effect, GROUPS, Group, applied};
use crate::making::theme::{Sides, Theme};
use crate::sdk::fault::Done;
use crate::sdk::looks::{self, Shows};
use crate::sdk::page::{Block, Pick, ui};
use crate::sdk::talk::Going;
use crate::sdk::words::say;
use crate::t;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// An effect that is on, and how much of it there is.
#[derive(Clone, Copy)]
struct On {
    effect: &'static Effect,
    strength: f64,
}

/// What a look is made of: one without effects, and those that are on it, in the order in which they were put on.
#[derive(Clone)]
struct Layers {
    base: Rc<Theme>,
    sides: Rc<Sides>,
    on: Vec<On>,
    /// The base with each effect alone, for those that were in sight.
    alone: Rc<RefCell<HashMap<&'static str, Rc<Theme>>>>,
}

/// How much of an effect there is once it is put on.
const FULL: f64 = 100.0;

/// The sign of a group. With them all have room in one line.
const fn icon_of(group: Group) -> &'static str {
    match group {
        Group::Light => "sun",
        Group::Mood => "heart",
        Group::Print => "newspaper",
        Group::Screen => "monitor",
        Group::Time => "calendar",
        Group::Life => "bird",
    }
}

/// `theme` with the words of `now`. A look that was saved with its effects goes on as that theme.
fn with_words(mut theme: Theme, now: &Theme) -> Theme {
    for key in ["name", "author", "about", "tags"] {
        match now.get(key) {
            Some(said) => drop(theme.insert(key.to_owned(), said.clone())),
            None => drop(theme.shift_remove(key)),
        }
    }
    theme
}

fn has(all: &[&Effect], effect: &Effect) -> bool {
    all.iter().any(|one| one.id == effect.id)
}

/// The tab.
struct Effects {
    studio: Studio,
    group: Cell<Group>,
    /// What each look is made of that the window had here. So "Undo" brings back the sliders too.
    known: Known<Layers>,
}

/// The tab "Effects".
#[must_use]
pub fn effects(studio: &Studio) -> Rc<dyn Side> {
    let [(first, _), ..] = GROUPS;
    Rc::new(Effects {
        studio: studio.clone(),
        group: Cell::new(first),
        known: Known::default(),
    })
}

impl Effects {
    /// The look that there is as a new one, with no effects on it.
    fn keeps(&self) -> Layers {
        let work = self.studio.work();
        let layers = Layers {
            base: work.theme(),
            sides: work.sides(),
            on: Vec::new(),
            alone: Rc::default(),
        };
        self.known.set(work, layers.clone());
        layers
    }

    fn layers(&self) -> Layers {
        let known = self.known.get(self.studio.work());
        known.map_or_else(|| self.keeps(), |layers| (*layers).clone())
    }

    async fn puts(&self, on: Vec<On>, label: String, joins: Option<String>) -> Done {
        let layers = self.layers();
        let each: Vec<Chosen<'_>> = on
            .iter()
            .map(|On { effect, strength }| Chosen {
                id: effect.id,
                strength: *strength,
            })
            .collect();
        let applied = applied(&layers.base, &each, async |theme: &Theme| {
            if std::ptr::eq(theme, &raw const *layers.base) {
                Ok((*layers.sides).clone())
            } else {
                sides_of(theme).await
            }
        });
        let made = applied.await?;
        let has_any = !on.is_empty();
        // Without any it is again what it was before them.
        let change = |now: &Theme| if has_any { with_words(made, now) } else { made };
        let work = self.studio.work();
        work.change(label, change, How { is_dark: None, joins }).await?;
        self.known.set(work, Layers { on, ..layers });
        Ok(())
    }

    async fn tunes(&self, effect: &'static Effect, strength: f64) -> Done {
        let mut on = self.layers().on;
        for one in on.iter_mut().filter(|one| one.effect.id == effect.id) {
            one.strength = strength;
        }
        self.puts(on, say(effect.label), Some(format!("effect {}", effect.id)))
            .await
    }

    async fn takes_off(&self, gone: &[&'static Effect]) -> Done {
        let mut on = self.layers().on;
        on.retain(|one| !has(gone, one.effect));
        let first = gone.first().map_or("", |effect| effect.label);
        self.puts(on, t!("{effect} taken off", effect = say(first)), None).await
    }

    fn is_on(&self, effect: &Effect) -> bool {
        self.layers().on.iter().any(|one| one.effect.id == effect.id)
    }

    /// Puts on those of `shown` that are `picked`, and takes off the others.
    async fn chooses(&self, shown: &[&'static Effect], picked: &[&'static Effect]) -> Done {
        let gone = shown.iter().filter(|effect| self.is_on(effect) && !has(picked, effect));
        let gone: Vec<&'static Effect> = gone.copied().collect();
        if !gone.is_empty() {
            self.takes_off(&gone).await?;
        }
        let more = picked.iter().filter(|effect| !self.is_on(effect));
        let more: Vec<On> = more.map(|effect| On { effect, strength: FULL }).collect();
        let Some(first) = more.first().map(|one| one.effect.label) else {
            return Ok(());
        };
        let on = [self.layers().on, more].concat();
        self.puts(on, say(first), None).await
    }

    /// The look that is seen on the small window of `effect`.
    fn alone(&self, effect: &'static Effect) -> Rc<Theme> {
        let Layers { base, sides, alone, .. } = self.layers();
        let made = alone.borrow().get(effect.id).cloned();
        let made = made.unwrap_or_else(|| Rc::new(effect.make(&base, FULL, &sides)));
        alone.borrow_mut().insert(effect.id, Rc::clone(&made));
        made
    }

    /// What stands above the small windows: as high with no effect as with one, so that they stay in place.
    fn controls(self: &Rc<Self>, on: &[On]) -> Vec<Block> {
        let me = self;
        let hint = || t!("Several effects go together");
        if on.is_empty() {
            let slider = ui::slider(t!("Strength"), 0.0).more("unit", "%").more("off", true);
            let none = ui::button(t!("No effects"), || async { Ok(()) }).off(true);
            return vec![slider.more("hint", hint()).into(), none.into()];
        }
        let sliders = on.iter().map(|On { effect, strength }| {
            let effect = *effect;
            let slider = ui::slider(say(effect.label), *strength).id(effect.id).more("unit", "%");
            let slider = if on.len() < 2 {
                slider.more("hint", hint())
            } else {
                slider
            };
            slider
                .on_number(does!([me] |strength: f64| { me.tunes(effect, strength).await }))
                .into()
        });
        let gone = on.iter().map(|On { effect, .. }| {
            let effect = *effect;
            let press = does!([me] || { me.takes_off(&[effect]).await });
            ui::button(say(effect.label), press).icon("x").into()
        });
        let none = does!([me] || { me.puts(Vec::new(), t!("No effects"), None).await });
        let all_off = || ui::button(t!("Take all off"), none).icon("eraser").small();
        let keep = does!(
            [me] || {
                me.keeps();
                Ok(())
            }
        );
        vec![
            sliders.collect::<Vec<Block>>().into(),
            gone.collect::<Vec<Block>>().into(),
            (on.len() > 1).then(all_off).into(),
            ui::button(t!("Keep it like this"), keep).icon("check").small().into(),
        ]
    }
}

impl Side for Effects {
    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let (me, group, is_dark) = (&self, self.group.get(), self.studio.work().is_dark());
        let shown: Vec<&'static Effect> = EFFECTS.iter().filter(|effect| effect.group == group).collect();
        let on = self.layers().on;
        let open = GROUPS.iter().position(|(one, _)| *one == group).unwrap_or(0);
        let groups = GROUPS.map(|(group, label)| (say(label), Some(icon_of(group).to_owned())));
        let chooses = {
            let shown = shown.clone();
            does!([me, shown] |picked: Vec<&'static Effect>| { me.chooses(&shown, &picked).await })
        };
        let last = on.last().map(|on| ui::text(say(on.effect.detail)));
        vec![
            self.controls(&on).into(),
            ui::tabs(
                open,
                groups.to_vec(),
                does!([me] |at: usize| {
                    if let Some((group, _)) = GROUPS.get(at) {
                        me.group.set(*group);
                    }
                    Ok(())
                }),
            ),
            ui::tiles(shown)
                .id("effects")
                .size("medium")
                .pick(Pick::Many)
                .picked(|effect| self.is_on(effect))
                .picture(|effect| looks::picture(&self.alone(effect), is_dark, Shows::default()))
                .title(|effect| say(effect.label))
                .on_change(chooses)
                .into(),
            last.into(),
            added(|| vec![looks::section("effects")]),
        ]
    }

    fn shows(self: Rc<Self>, id: String) -> Going<Done> {
        Box::pin(async move {
            let Some(effect) = EFFECTS.iter().find(|one| one.id == id) else {
                return Ok(());
            };
            self.group.set(effect.group);
            self.chooses(&[effect], &[effect]).await
        })
    }
}

#[cfg(test)]
mod tests;
