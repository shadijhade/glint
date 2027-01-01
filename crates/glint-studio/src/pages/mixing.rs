//! "Mixing": two looks and what lies between them. The colors go as far from the one to the other as the slider says,
//! and each other part comes from either of them. Where a second look is chosen, here and in the garden, is in this file
//! too.

use super::of_theme::side_for;
use super::parts::name_of_part;
use super::studio::{Side, Studio};
use super::work::{How, Known, Work, name_of, sides_of};
use crate::does;
use crate::making::chance::new_seed;
use crate::making::mix::{Mix, Which, blended};
use crate::making::signs::joined;
use crate::making::theme::{Part, Sides, Theme, differs};
use crate::sdk::fault::Done;
use crate::sdk::looks::{self, Ideas, Shows};
use crate::sdk::page::{Block, Pick, ui};
use crate::sdk::picture::Seen;
use crate::sdk::run::both;
use crate::sdk::talk::Going;
use crate::t;
use serde_json::Value as Json;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

/// A look with all colors that are seen of it.
#[derive(Clone)]
pub struct Look {
    /// The look.
    pub theme: Rc<Theme>,
    /// Its colors.
    pub sides: Rc<Sides>,
}

impl Look {
    /// The look that the window has.
    #[must_use]
    pub fn here(work: &Work) -> Self {
        Self {
            theme: work.theme(),
            sides: work.sides(),
        }
    }
}

/// `theme` as a small window, in the light or in the dark if it is only for that.
#[must_use]
pub fn window_of(theme: &Theme, work: &Work) -> Seen {
    looks::picture(theme, side_for(theme, work), Shows::default())
}

/// How many looks are thought up at once.
const MANY: usize = 8;

/// The groups of looks to choose a second one from.
const NEAR: &str = "near";
const OWN: &str = "own";
const SHARED: &str = "shared";
const NEW: &str = "new";

/// Looks of one kind to choose a second one from.
#[derive(Clone)]
struct Kind {
    name: &'static str,
    label: String,
    icon: &'static str,
    themes: Vec<Rc<Theme>>,
}

/// What gets the look that is chosen.
type Takes = Rc<dyn Fn(Look) -> Going<Done>>;

/// The page where a second look is chosen.
pub struct Second {
    work: Work,
    near: Vec<Rc<Theme>>,
    takes: Takes,
    kinds: RefCell<Vec<Kind>>,
    open: Cell<&'static str>,
}

thread_local! {
    /// How often one was chosen. The tiles are others then: Glint would show them as they were left, with the tick.
    static TIMES: Cell<usize> = const { Cell::new(0) };
}

/// Looks to choose a second one from: those `near`, the person's own, those of others and new ones. `takes` gets it.
#[must_use]
pub fn second(work: &Work, near: Vec<Rc<Theme>>, takes: impl Fn(Look) -> Going<Done> + 'static) -> Rc<Second> {
    Rc::new(Second {
        work: work.clone(),
        near,
        takes: Rc::new(takes),
        kinds: RefCell::default(),
        open: Cell::new(""),
    })
}

fn held(themes: Vec<Theme>) -> Vec<Rc<Theme>> {
    themes.into_iter().map(Rc::new).collect()
}

async fn thinks() -> Done<Vec<Theme>> {
    let ideas = Ideas {
        count: MANY,
        seed: new_seed(),
        ..Ideas::default()
    };
    looks::ideas(ideas).await
}

impl Second {
    async fn reads(&self) -> Done {
        let ((own, shared), ideas) = both(both(looks::saved(), looks::shared()), thinks()).await;
        let kind = |name, label, icon, themes| Kind {
            name,
            label,
            icon,
            themes,
        };
        let mut kinds = vec![
            kind(NEAR, t!("From here"), "sprout", self.near.clone()),
            kind(OWN, t!("Yours"), "bookmark", held(own?)),
            kind(SHARED, t!("From others"), "users", held(shared?)),
            kind(NEW, t!("New ones"), "sparkles", held(ideas?)),
        ];
        kinds.retain(|kind| !kind.themes.is_empty());
        if !kinds.iter().any(|kind| kind.name == self.open.get()) {
            self.open.set(kinds.first().map_or(NEW, |kind| kind.name));
        }
        *self.kinds.borrow_mut() = kinds;
        Ok(())
    }

    async fn has_others(&self) -> Done {
        let themes = held(thinks().await?);
        for kind in self.kinds.borrow_mut().iter_mut().filter(|kind| kind.name == NEW) {
            kind.themes.clone_from(&themes);
        }
        Ok(())
    }
}

impl Side for Second {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Box::pin(async move { self.reads().await })
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let (me, open) = (&self, self.open.get());
        let kinds = self.kinds.borrow().clone();
        let at = kinds.iter().position(|kind| kind.name == open).unwrap_or(0);
        let Some(Kind { themes, .. }) = kinds.get(at).cloned() else {
            return Vec::new();
        };
        let labels = kinds
            .iter()
            .map(|kind| (kind.label.clone(), Some(kind.icon.to_owned())));
        let others = || ui::button(t!("Others"), does!([me] || { me.has_others().await })).icon("dices");
        let opens = does!([me] |at: usize| {
            if let Some(kind) = me.kinds.borrow().get(at) {
                me.open.set(kind.name);
            }
            Ok(())
        });
        let chosen = does!([me] |picked: Vec<Rc<Theme>>| {
            let Some(theme) = picked.into_iter().next() else {
                return Ok(());
            };
            TIMES.set(TIMES.get() + 1);
            let sides = Rc::new(sides_of(&theme).await?);
            (me.takes)(Look { theme, sides }).await
        });
        vec![
            ui::tabs(at, labels.collect(), opens),
            (open == NEW).then(others).into(),
            ui::tiles(themes)
                .id(format!("second {open} {}", TIMES.get()))
                .size("medium")
                .pick(Pick::One)
                .picture(|theme| window_of(theme, &self.work))
                .title(|theme| name_of(theme).to_owned())
                .on_change(chosen)
                .into(),
        ]
    }
}

/// Two looks, and what there is of each in the one that is on.
#[derive(Clone)]
struct Mixed {
    one: Look,
    other: Look,
    /// How far the colors are on their way to the second look, from 0 to 100.
    colors: f64,
    /// What the second look gives beside them.
    given: Vec<Part>,
    /// The first look with each of the parts that the second one has otherwise.
    parts: Rc<Vec<(Part, Rc<Theme>)>>,
}

/// The first look with nothing yet of the second one.
fn beside(one: Look, other: Look) -> Mixed {
    let parts = differs(&one.theme, &other.theme).into_iter();
    let parts = parts.filter(|part| *part != Part::Colors);
    let parts = parts.map(|part| (part, Rc::new(joined(&one.theme, &other.theme, &[part]))));
    Mixed {
        parts: Rc::new(parts.collect()),
        one,
        other,
        colors: 0.0,
        given: Vec::new(),
    }
}

/// One of the two looks as a whole.
#[derive(Clone)]
struct End {
    look: Look,
    title: String,
    colors: f64,
    given: Vec<Part>,
}

/// The page.
struct Mixing {
    studio: Studio,
    mixed: RefCell<Option<Mixed>>,
    /// What the looks were mixed of that the window had on this page.
    known: Known<Mixed>,
    /// The side that was seen before a look for one side alone was on.
    side: Cell<Option<bool>>,
    /// Where the second look is chosen. For as long as there is none it stands here, and after that over this page.
    choice: Rc<Second>,
}

/// The page where the look that is on is mixed with another one, which can be one of those `near`.
#[must_use]
pub fn mixing(studio: &Studio, near: Vec<Rc<Theme>>) -> Rc<dyn Side> {
    Rc::new_cyclic(|me: &Weak<Mixing>| {
        let me = Weak::clone(me);
        let takes = move |other: Look| -> Going<Done> {
            let me = me.upgrade();
            Box::pin(async move {
                match me {
                    Some(me) => me.begins(other).await,
                    None => Ok(()),
                }
            })
        };
        Mixing {
            studio: studio.clone(),
            mixed: RefCell::default(),
            known: Known::default(),
            side: Cell::new(None),
            choice: second(studio.work(), near, takes),
        }
    })
}

impl Mixing {
    /// Mixes the first look with this one.
    async fn begins(&self, other: Look) -> Done {
        let before = self.mixed.borrow().clone();
        let is_over = before.is_some();
        let one = before.map_or_else(|| Look::here(self.studio.work()), |mixed| mixed.one);
        let mixed = beside(one, other);
        *self.mixed.borrow_mut() = Some(mixed.clone());
        self.mixes(Mixed { colors: 50.0, ..mixed }, t!("A mixture"), None)
            .await?;
        if is_over {
            self.studio.back().await?;
        }
        Ok(())
    }

    async fn mixes(&self, next: Mixed, label: String, joins: Option<&str>) -> Done {
        let Mixed {
            one,
            other,
            colors,
            given,
            ..
        } = &next;
        let mix = Mix {
            colors: *colors,
            parts: given.iter().map(|part| (*part, Which::Other)).collect(),
        };
        let colors_of = |theme: &Theme, is_dark: bool| {
            let is_other = std::ptr::eq(theme, &raw const *other.theme);
            let from = if is_other { other } else { one };
            from.sides.of(is_dark).clone()
        };
        let blend = blended(&one.theme, &other.theme, &mix, &colors_of);
        let work = self.studio.work();
        let mode = blend.get("mode").and_then(Json::as_str);
        let only = mode
            .filter(|mode| ["light", "dark"].contains(mode))
            .map(|mode| mode == "dark");
        if only.is_some() && self.side.get().is_none() {
            self.side.set(Some(work.is_dark()));
        }
        let how = How {
            is_dark: only.or_else(|| self.side.get()),
            joins: joins.map(str::to_owned),
        };
        work.change(label, |_| blend, how).await?;
        if only.is_none() {
            self.side.set(None);
        }
        self.known.set(work, next.clone());
        *self.mixed.borrow_mut() = Some(next);
        Ok(())
    }

    /// The same two looks, mixed otherwise.
    async fn mixes_so(&self, change: impl FnOnce(&mut Mixed), label: String, joins: Option<&str>) -> Done {
        let Some(mut next) = self.mixed.borrow().clone() else {
            return Ok(());
        };
        change(&mut next);
        self.mixes(next, label, joins).await
    }

    async fn gets_ready(self: Rc<Self>) -> Done {
        let work = self.studio.work();
        let other = self.mixed.borrow().as_ref().map(|mixed| mixed.other.clone());
        let mixed = match self.known.get(work) {
            Some(known) => Some((*known).clone()),
            None => other.map(|other| beside(Look::here(work), other)),
        };
        let has_none = mixed.is_none();
        *self.mixed.borrow_mut() = mixed;
        if has_none {
            Rc::clone(&self.choice).opens().await?;
        }
        Ok(())
    }

    fn both(self: &Rc<Self>, mixed: &Mixed) -> Block {
        let (me, work) = (self, self.studio.work());
        let named = |look: &Look, name: String| {
            let own = name_of(&look.theme);
            if own.is_empty() { name } else { own.to_owned() }
        };
        let whole = vec![
            End {
                title: named(&mixed.one, t!("This one")),
                look: mixed.one.clone(),
                colors: 0.0,
                given: Vec::new(),
            },
            End {
                title: named(&mixed.other, t!("The other one")),
                look: mixed.other.clone(),
                colors: 100.0,
                given: mixed.parts.iter().map(|(part, _)| *part).collect(),
            },
        ];
        let is_at = |end: &End| end.colors.total_cmp(&mixed.colors).is_eq() && end.given.len() == mixed.given.len();
        ui::tiles(whole)
            .id("both")
            .size("medium")
            .pick(Pick::One)
            .picked(is_at)
            .picture(|end| window_of(&end.look.theme, work))
            .title(|end| end.title.clone())
            .on_change(does!([me] |picked: Vec<End>| {
                let Some(End { title, colors, given, .. }) = picked.into_iter().next() else {
                    return Ok(());
                };
                let change = |mixed: &mut Mixed| (mixed.colors, mixed.given) = (colors, given);
                me.mixes_so(change, title, None).await
            }))
            .into()
    }

    fn parts(self: &Rc<Self>, mixed: &Mixed) -> Block {
        let (me, work) = (self, self.studio.work());
        ui::tiles((*mixed.parts).clone())
            .id("parts")
            .size("medium")
            .pick(Pick::Many)
            .picked(|(part, _)| mixed.given.contains(part))
            .picture(|(_, theme)| window_of(theme, work))
            .title(|(part, _)| name_of_part(*part))
            .on_change(does!([me] |picked: Vec<(Part, Rc<Theme>)>| {
                let given = picked.into_iter().map(|(part, _)| part).collect();
                me.mixes_so(|mixed| mixed.given = given, t!("A mixture"), None).await
            }))
            .into()
    }
}

impl Side for Mixing {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Box::pin(self.gets_ready())
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let me = &self;
        let mixed = self.mixed.borrow().clone();
        let Some(mixed) = mixed else {
            return Rc::clone(&self.choice).blocks();
        };
        let chooses = does!(
            [me] || {
                let choice = Rc::clone(&me.choice);
                me.studio.over(t!("Mix with another look"), choice).await
            }
        );
        vec![
            self.both(&mixed),
            ui::slider(t!("Colors"), mixed.colors)
                .more("unit", "%")
                .on_number(does!([me] |colors: f64| {
                    me.mixes_so(|mixed| mixed.colors = colors, t!("A mixture"), Some("mixed")).await
                }))
                .into(),
            ui::button(t!("Mix with another look"), chooses).icon("images").into(),
            ui::text(format!("### {}", t!("From the second look"))),
            self.parts(&mixed),
        ]
    }
}

#[cfg(test)]
mod tests;
