//! What a look draws itself, made by hand on Glint's own pad: for the light and the dark, or for one of the two.

use super::added::added;
use super::studio::{Side, Studio};
use super::work::How;
use crate::does;
use crate::making::buttons::name_on;
use crate::making::drawn::dressed::{SIDES, Side as Mode};
use crate::making::drawn::maker::Use;
use crate::making::shown::without_shown;
use crate::making::theme::{Theme, drawings_of};
use crate::sdk::looks;
use crate::sdk::page::{Block, ui};
use crate::sdk::words::say;
use crate::t;
use glint_model::style::ModeFilter;
use std::cell::Cell;
use std::rc::Rc;

/// What the page is called.
#[must_use]
pub fn title() -> String {
    // For translators: a button that opens a pad to draw on with the mouse or a pen.
    t!("Draw it yourself")
}

/// What a drawing is taken away with: the look without the one of this name.
pub type Away = Rc<dyn Fn(&Theme, &str) -> Theme>;

/// The part of a page that is drawn on.
pub struct ByHand {
    studio: Studio,
    /// The one that is drawn for alone, if it is one.
    mode: Cell<Option<Mode>>,
}

impl ByHand {
    /// One that draws for the light and the dark.
    #[must_use]
    pub fn new(studio: &Studio) -> Self {
        Self {
            studio: studio.clone(),
            mode: Cell::new(None),
        }
    }

    /// The studio that it is in.
    #[must_use]
    pub const fn studio(&self) -> &Studio {
        &self.studio
    }

    /// What is drawn for alone, if it is for one of the two.
    #[must_use]
    pub const fn mode(&self) -> Option<Mode> {
        self.mode.get()
    }

    /// What the drawing `base` is called for what is drawn for.
    #[must_use]
    pub fn name(&self, base: &str) -> String {
        name_on(base, self.mode.get())
    }

    /// Whether the look has a drawing of its own for one of `bases` where this draws.
    #[must_use]
    pub fn has_one(&self, bases: &[&str]) -> bool {
        let theme = self.studio.work().theme();
        bases
            .iter()
            .any(|base| drawings_of(&theme).contains_key(&self.name(base)))
    }

    /// Whether nothing can be chosen for `bases`: not for the light or the dark alone while there is something for both,
    /// which is seen there too.
    #[must_use]
    pub fn can_have_none(&self, bases: &[&str]) -> bool {
        let theme = self.studio.work().theme();
        self.mode.get().is_none() || !bases.iter().any(|base| drawings_of(&theme).contains_key(*base))
    }

    /// The choice between the light, the dark and both.
    pub fn modes(self: &Rc<Self>) -> Block {
        let me = self;
        let said = |mode: Option<Mode>| mode.map_or("both", Mode::name).to_owned();
        let label = |mode: Option<Mode>| {
            let filter = match mode {
                None => ModeFilter::Both,
                Some(Mode::Light) => ModeFilter::Light,
                Some(Mode::Dark) => ModeFilter::Dark,
            };
            say(filter.name())
        };
        let [first, second] = SIDES.map(Some);
        let all = [None, first, second].map(|mode| (said(mode), label(mode)));
        // For translators: a title over choices: whether a drawing is there in the light, in the dark or in both.
        ui::choice(t!("When it is there"), &said(self.mode.get()), all.to_vec())
            .id("by-hand-mode")
            .on_text(does!([me] |value: String| {
                me.mode.set(SIDES.into_iter().find(|mode| mode.name() == value));
                Ok(())
            }))
            .into()
    }

    /// The pad for the drawing `base`, and the button that has it go again with `away`.
    pub fn pad(self: &Rc<Self>, base: &str, away: &Away) -> Vec<Block> {
        let (me, name) = (self, self.name(base));
        let is_there = drawings_of(&self.studio.work().theme()).contains_key(&name);
        let press = does!(
            [me, name, away] || {
                let make = |theme: &Theme| away(theme, &name);
                me.studio.work().change(t!("Drawing"), make, How::default()).await
            }
        );
        vec![
            looks::pad(&name),
            ui::button(t!("Take it away"), press)
                .icon("trash-2")
                .off(!is_there)
                .into(),
        ]
    }
}

/// The page of one drawing alone.
struct Alone {
    hand: Rc<ByHand>,
    base: String,
}

/// The page where the drawing `base` is made by hand.
#[must_use]
pub fn by_hand(studio: &Studio, base: &str) -> Rc<dyn Side> {
    on(&Rc::new(ByHand::new(studio)), base)
}

/// The same, for what `hand` draws for.
#[must_use]
pub fn on(hand: &Rc<ByHand>, base: &str) -> Rc<dyn Side> {
    Rc::new(Alone {
        hand: hand.clone(),
        base: base.to_owned(),
    })
}

impl Side for Alone {
    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let away: Away = Rc::new(without_shown);
        vec![self.hand.modes(), self.hand.pad(&self.base, &away).into()]
    }
}

/// The page where the scene is drawn.
#[must_use]
pub fn of_scene(studio: &Studio) -> Rc<dyn Side> {
    by_hand(studio, Use::Scene.name())
}

/// The button that opens the page that `makes` gives.
#[must_use]
pub fn opener(studio: &Studio, makes: impl Fn(&Studio) -> Rc<dyn Side> + 'static) -> Block {
    added(|| {
        let makes = Rc::new(makes);
        let press = does!([studio, makes] || { studio.over(title(), makes(&studio)).await });
        vec![ui::button(title(), press).icon("pen-line").into()]
    })
}
