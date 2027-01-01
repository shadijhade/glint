//! The tab "Background": drawings that the studio makes for behind the window, for the files' sheet and for the head,
//! and the light behind all that.

pub mod calm;
pub mod light;
pub mod made;
pub mod near;
pub mod near_buttons;
pub mod near_files;
pub mod near_frame;
pub mod near_rows;
pub mod near_title;
pub mod near_toolbar;
pub mod near_window;
pub mod small;
pub mod views;
pub mod words;

use self::calm::Calm;
use self::light::lights;
use self::made::{Easel, Made};
use self::small::bare;
use super::added::added;
use super::by_hand::{by_hand, opener};
use super::drawn::drawn;
use super::studio::{Side, Studio};
use super::ways::{Ways, ways};
use super::work::How;
use crate::does;
use crate::making::chance::new_seed;
use crate::making::drawn::maker::{Maker, Use};
use crate::making::drawn::{MAKERS, usual};
use crate::sdk::fault::Done;
use crate::sdk::looks::{self, Shows};
use crate::sdk::page::{Block, Pick, ui};
use crate::sdk::picture::Seen as Picture;
use crate::sdk::talk::Going;
use crate::sdk::words::say;
use crate::t;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// How many kinds of drawings are seen before the person asks for all of them.
const FEW: usize = 6;

/// What each tab of the page has drawings for. The last one has the light, which nobody draws.
const TABS: [Option<Use>; 4] = [Some(Use::Scene), Some(Use::Pattern), Some(Use::Head), None];

/// What Glint itself has for each of what a drawing can be for.
fn own_for(what: Use) -> Block {
    match what {
        Use::Scene => looks::section("scene"),
        Use::Pattern => looks::section("pattern"),
        Use::Head => looks::rows(&["head-cover", "head-size"]),
    }
}

/// A drawing as it is seen in the look that is on.
#[derive(Clone)]
struct Hung {
    made: Made,
    picture: Picture,
}

/// The tab.
struct Background {
    studio: Studio,
    easel: Rc<Easel>,
    lights: Rc<Ways>,
    /// What the open tab has drawings for, or nothing for the light.
    open: Cell<Option<Use>>,
    seed: Cell<f64>,
    has_all: Cell<bool>,
    wall: RefCell<Vec<Hung>>,
    /// How often one of the wall was put on. The wall is another one then: Glint would show it as it was left, with the
    /// tick.
    times: Cell<u32>,
    calm: Calm,
}

/// The tab "Background".
#[must_use]
pub fn background(studio: &Studio) -> Rc<dyn Side> {
    Rc::new(Background {
        easel: Rc::default(),
        lights: ways(studio, lights()),
        open: Cell::new(Some(Use::Scene)),
        seed: Cell::new(new_seed()),
        has_all: Cell::new(false),
        wall: RefCell::default(),
        times: Cell::new(0),
        calm: Calm::new(studio.given()),
        studio: studio.clone(),
    })
}

impl Background {
    /// Shows the sliders of a drawing.
    async fn sliders(&self, made: Made) -> Done {
        let title = say(made.maker.label);
        self.studio.over(title, drawn(&self.studio, &self.easel, made)).await
    }

    async fn puts(&self, next: Made) -> Done {
        self.times.set(self.times.get() + 1);
        let make = |theme: &_| self.easel.put(theme, &next);
        let work = self.studio.work();
        work.change(say(next.maker.label), make, How::default()).await?;
        self.sliders(next).await
    }

    /// What the drawing for `what` was made with that the look has, if the studio has made it.
    fn on_for(&self, what: Use) -> Option<Made> {
        let work = self.studio.work();
        self.easel.found(&work.theme(), what, work.is_dark())
    }

    /// A drawing of each kind that there is for `what`. Of the kind that is on it is that very drawing.
    fn drawn_for(&self, what: Use) -> Vec<Hung> {
        let (theme, is_dark) = (self.studio.work().theme(), self.studio.work().is_dark());
        let on = self.on_for(what);
        let most = if self.has_all.get() { MAKERS.len() } else { FEW };
        let makers = MAKERS.iter().filter(|maker| maker.uses.contains(&what));
        let hung = makers.take(most).map(|maker| {
            let on = on.clone().filter(|on| on.is_by(maker));
            let made = on.unwrap_or_else(|| self.usual_of(maker, what));
            let look = bare(&self.easel.put(&theme, &made), what);
            Hung {
                made,
                picture: looks::picture(&look, is_dark, Shows::Cover),
            }
        });
        hung.collect()
    }

    /// A drawing by `maker` whose sliders are as they come.
    fn usual_of(&self, maker: &'static Maker, what: Use) -> Made {
        Made {
            maker,
            what,
            seed: self.seed.get(),
            values: usual(maker),
        }
    }

    /// Has all that is seen here be of the look that is on now.
    async fn hangs(self: Rc<Self>) -> Done {
        match self.open.get() {
            Some(what) => {
                let wall = self.drawn_for(what);
                *self.wall.borrow_mut() = wall;
                Ok(())
            }
            None => Rc::clone(&self.lights).opens().await,
        }
    }

    /// The sliders of a drawing that is on, and any other goes on.
    async fn opens_one(self: Rc<Self>, made: Made) -> Done {
        match self.on_for(made.what).filter(|on| on.is_by(made.maker)) {
            Some(on) => self.sliders(on).await,
            None => self.puts(made).await,
        }
    }

    fn drawings(self: Rc<Self>, what: Use) -> Vec<Block> {
        let me = &self;
        let on = self.on_for(what);
        let adjust = on.clone().map(|on| {
            ui::button(t!("Adjust the drawing"), does!([me, on] || { me.sliders(on).await })).icon("sliders-horizontal")
        });
        let all = if self.has_all.get() {
            (t!("Show fewer"), "chevron-up")
        } else {
            (t!("Show all"), "chevron-down")
        };
        let more = does!(
            [me] || {
                me.has_all.set(!me.has_all.get());
                me.hangs().await
            }
        );
        let anew = does!(
            [me] || {
                me.seed.set(new_seed());
                me.hangs().await
            }
        );
        vec![
            adjust.into(),
            ui::tiles(self.wall.borrow().clone())
                .id(format!("makers-{} {}", what.name(), self.times.get()))
                .size("medium")
                .pick(Pick::One)
                .picked(|one| on.as_ref().is_some_and(|on| on.is_by(one.made.maker)))
                .picture(|one| one.picture.clone())
                .title(|one| say(one.made.maker.label))
                .on_change(does!([me] |ticked: Vec<Hung>| {
                    match ticked.into_iter().next() {
                        Some(one) => me.puts(one.made).await,
                        None => Ok(()),
                    }
                }))
                .on_open(does!([me] |one: Hung| { me.opens_one(one.made).await }))
                .into(),
            ui::button(all.0, more).icon(all.1).into(),
            ui::button(t!("Draw them again"), anew).icon("dices").into(),
            opener(&self.studio, move |studio| by_hand(studio, what.name())),
            own_for(what),
        ]
    }
}

impl Side for Background {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Box::pin(async move {
            let hangs = Rc::clone(&self).hangs();
            self.calm.does(hangs).await
        })
    }

    fn shows(self: Rc<Self>, id: String) -> Going<Done> {
        Box::pin(async move {
            let Some(maker) = MAKERS.iter().find(|maker| maker.id == id) else {
                return Ok(());
            };
            let what = maker.uses.first().copied().unwrap_or(Use::Scene);
            self.open.set(Some(what));
            self.puts(self.usual_of(maker, what)).await
        })
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let (me, open) = (&self, self.open.get());
        let labels = [t!("Window"), t!("Pattern"), t!("Header"), t!("Lighting")];
        let tabs = ui::tabs(
            TABS.iter().position(|one| *one == open).unwrap_or(0),
            labels.map(|label| (label, None)).to_vec(),
            does!([me] |to: usize| {
                me.open.set(TABS.get(to).copied().flatten());
                me.hangs().await
            }),
        );
        let shown = open.map_or_else(
            || {
                vec![
                    Rc::clone(&self.lights).blocks().into(),
                    added(|| vec![looks::handles_of("light")]),
                    looks::section("glow"),
                    looks::section("weather"),
                ]
            },
            |what| Rc::clone(&self).drawings(what),
        );
        vec![tabs, shown.into()]
    }
}

#[cfg(test)]
mod tests;
