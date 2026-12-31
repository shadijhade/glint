//! How well the look reads: what doesn't, each in its own colors, and one press that mends all of it.

use super::added::added;
use super::said::{MadeFor, Said};
use super::studio::{Side, Studio};
use super::work::{How, Work, sides_of};
use crate::does;
use crate::making::check::{Pair, faults, mended};
use crate::making::modes::under_files;
use crate::making::samples::{self, sample_of};
use crate::making::theme::{Sides, Theme};
use crate::sdk::fault::Done;
use crate::sdk::looks::{self, Shows};
use crate::sdk::now;
use crate::sdk::page::{Block, ui};
use crate::sdk::picture::Picture;
use crate::sdk::talk::Going;
use crate::sdk::words::{plural_sentence, say};
use crate::t;
use serde_json::Value as Json;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// How many of the things that can't be read well are shown of each side.
const MOST: usize = 6;

/// The colors that Glint itself makes stronger in the window where they can't be read.
const HELPED: [&str; 3] = ["text", "quiet", "accent"];

/// What can't be read well on a side of a look.
#[derive(Debug, Clone, PartialEq)]
pub struct Faults {
    /// Whether that is its dark side.
    pub is_dark: bool,
    /// Each of them.
    pub all: Vec<Pair>,
}

/// What can't be read well in the look that there is, on each side that it is made for: first the one that is seen.
#[must_use]
pub fn faults_of(work: &Work, made_for: MadeFor) -> Vec<Faults> {
    let sides = match made_for {
        MadeFor::Both => vec![work.is_dark(), !work.is_dark()],
        one => vec![one == MadeFor::Dark],
    };
    let theme = work.theme();
    let under = under_files(&theme).first().copied().unwrap_or("sheet");
    let of_side = |is_dark: bool| Faults {
        is_dark,
        all: faults(work.sides().of(is_dark), under),
    };
    sides.into_iter().map(of_side).collect()
}

/// How many things that are.
#[must_use]
pub fn count_of(faults: &[Faults]) -> usize {
    faults.iter().map(|side| side.all.len()).sum()
}

/// How many things can't be read well, in words.
#[must_use]
pub fn hard_to_read(count: usize) -> String {
    plural_sentence(count, "One thing is hard to read", "{n} things are hard to read", &[])
}

/// The page.
struct Check {
    studio: Studio,
    said: Rc<Said>,
    /// The look before it was mended, once it is.
    before: RefCell<Option<Rc<Theme>>>,
    /// The side of it that was hard to read: the one that is seen, if that was.
    was_dark: Cell<bool>,
    /// The colors that the look would have.
    better: RefCell<Rc<Sides>>,
}

/// The page of what is hard to read in the look that `said` speaks of.
#[must_use]
pub fn check(studio: &Studio, said: &Rc<Said>) -> Rc<dyn Side> {
    let work = studio.work();
    Rc::new(Check {
        studio: studio.clone(),
        said: Rc::clone(said),
        before: RefCell::default(),
        was_dark: Cell::new(work.is_dark()),
        better: RefCell::new(work.sides()),
    })
}

impl Check {
    fn faults(&self) -> Vec<Faults> {
        faults_of(self.studio.work(), self.said.words().side)
    }

    /// The look with colors that can be read.
    fn readable(&self) -> Theme {
        let work = self.studio.work();
        let sides = work.sides();
        let mend = |theme: Theme, side: &Faults| mended(&theme, side.is_dark, sides.of(side.is_dark));
        self.faults().iter().fold((*work.theme()).clone(), mend)
    }

    async fn mends(&self) -> Done {
        let work = self.studio.work();
        let (was, theme) = (work.theme(), self.readable());
        let hard = self.faults().into_iter().find(|side| !side.all.is_empty());
        self.was_dark
            .set(hard.map_or_else(|| work.is_dark(), |side| side.is_dark));
        work.change(t!("Readable"), |_| theme, How::default()).await?;
        *self.before.borrow_mut() = Some(was);
        Ok(())
    }

    fn shown(&self, Faults { is_dark, all }: &Faults) -> Vec<Block> {
        let work = self.studio.work();
        let (theme, sides, better) = (work.theme(), work.sides(), Rc::clone(&self.better.borrow()));
        let colors = [sides.of(*is_dark), better.of(*is_dark)];
        let samples = all.iter().take(MOST).map(|pair| {
            let label = say(pair.label);
            let words = samples::Words {
                text: &label,
                font: theme.get("font").and_then(Json::as_str),
                is_from_right: now::app().is_right_to_left,
            };
            let sample = sample_of(pair, &theme, colors, words);
            ui::picture(Picture::of_bytes(sample.into_bytes()), label).into()
        });
        let side = if *is_dark {
            t!("In the dark")
        } else {
            t!("In the light")
        };
        let more = all.len().saturating_sub(MOST);
        vec![
            ui::text(side),
            samples.collect::<Vec<Block>>().into(),
            (more > 0)
                .then(|| ui::text(plural_sentence(more, "1 more", "{n} more", &[])))
                .into(),
        ]
    }
}

impl Side for Check {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Box::pin(async move {
            *self.before.borrow_mut() = None;
            let better = sides_of(&self.readable()).await?;
            *self.better.borrow_mut() = Rc::new(better);
            Ok(())
        })
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let me = &self;
        let faults = self.faults();
        let count = count_of(&faults);
        if count > 0 {
            let is_helped = |pair: &Pair| HELPED.contains(&pair.text);
            let helps = || {
                ui::text(t!(
                    "These are the theme's own colors. In the window, Glint makes weak text stronger itself."
                ))
            };
            let hard = faults.iter().filter(|side| !side.all.is_empty());
            return vec![
                ui::note_in(hard_to_read(count), "warn"),
                ui::button(t!("Make it readable"), does!([me] || { me.mends().await }))
                    .main()
                    .icon("wand-sparkles")
                    .into(),
                faults
                    .iter()
                    .any(|side| side.all.iter().any(is_helped))
                    .then(helps)
                    .into(),
                hard.flat_map(|side| self.shown(side)).collect::<Vec<Block>>().into(),
                added(|| vec![looks::readings()]),
            ];
        }
        let is_dark = self.was_dark.get();
        let seen = |theme: &Theme| looks::picture(theme, is_dark, Shows::default());
        let before = self.before.borrow().clone();
        let compared = before.map(|before| {
            let after = seen(&self.studio.work().theme());
            ui::compare(seen(&before), after, t!("Before and after"))
        });
        vec![
            ui::note_in(t!("Everything is easy to read"), "good"),
            compared.into(),
            added(|| vec![looks::readings()]),
        ]
    }
}

#[cfg(test)]
mod tests;
