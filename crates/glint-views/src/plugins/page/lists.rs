//! The lists on a plugin's page: its tables and its tiles. One that leaves the page is kept for a while, and is as the
//! person left it once most of what was in it is shown again: scrolled, sorted and ticked, with the keyboard where that
//! was. So whoever opens a row and goes back is where they were.
//!
//! The lists are told apart by what is in them, as many plugins show one after another without a name of its own.

use super::table::Rows;
use super::{Part, PluginPage, buttons_of, page_buttons};
use crate::kit::prelude::*;
use glint_model::plugins::page::{self, Block, Share, What};

/// How many are kept.
const MOST: usize = 8;

/// Why a page is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Came {
    /// The code shows it by itself, or because a field was changed or rows were ticked.
    #[default]
    ByItself,
    /// The person pressed something.
    OfAPress,
    /// They opened a row or a tile.
    OfARow,
}

impl Came {
    /// Whether a list is still the one from before, with this `share` of that in it.
    fn is_same(self, share: Share) -> bool {
        match self {
            Self::ByItself => true,
            Self::OfAPress => share != Share::Nothing,
            Self::OfARow => matches!(share, Share::Folds | Share::Most),
        }
    }
}

/// The lists that aren't on the page any more, with the ids of their blocks. The one that left last is the last.
#[derive(Default)]
pub(super) struct Away {
    lists: Vec<(String, Part)>,
    /// The keyboard of the one that has come back to the page that is shown now.
    back: Option<FocusHandle>,
}

impl Away {
    /// None is kept any more.
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    /// The part that `block` goes on with: the one that was `here` under its id until now, or a list that comes back. None
    /// where it needs a new one. A list that isn't to be seen any more is kept.
    fn goes_on(&mut self, block: &Block, here: Option<Part>, came: Came, cx: &mut App) -> Option<Part> {
        let is_list = matches!(block.what, What::Table(_) | What::Tiles(_));
        if !is_list && !here.as_ref().is_some_and(Part::is_list) {
            return here;
        }
        let is_known = self.lists.iter().any(|(id, _)| *id == block.id);
        if came == Came::ByItself && !is_known && here.as_ref().is_some_and(|part| part.can_take(block, cx)) {
            return here;
        }
        let share = here.as_ref().and_then(|part| part.share(block, cx));
        if share == Some(Share::Most) {
            return here;
        }
        let is_it = |(id, part): &(String, Part)| *id == block.id && part.is_most_of(block, cx);
        let back = self.lists.iter().rposition(is_it).map(|at| self.lists.remove(at).1);
        if back.is_none() && share.is_some_and(|share| came.is_same(share)) {
            return here;
        }
        if let Some(here) = here {
            self.keep(&block.id, here, cx);
        }
        self.back = self.back.take().or_else(|| back.as_ref()?.keyboard(cx));
        back
    }

    /// Keeps `part`, which was on the page as the block `id`, if it is a list.
    fn keep(&mut self, id: &str, part: Part, cx: &mut App) {
        if !part.is_list() {
            return;
        }
        if let Part::Tiles(tiles, _) = &part {
            tiles.update(cx, |tiles, _| tiles.leaves());
        }
        self.lists.push((id.to_owned(), part));
        if self.lists.len() > MOST {
            self.lists.remove(0);
        }
    }

    /// The table that left the block `id` last, if it had the columns of `table`.
    pub(super) fn like(&self, id: &str, table: &page::Table, cx: &App) -> Option<Entity<Rows>> {
        let mut parts = self.lists.iter().rev().filter(|(known, _)| known == id);
        parts.find_map(|(_, part)| match part {
            Part::Table(rows, _) if rows.read(cx).table(cx).has_columns_of(table) => Some(rows.clone()),
            _ => None,
        })
    }
}

impl Part {
    fn is_list(&self) -> bool {
        matches!(self, Self::Table(..) | Self::Tiles(..))
    }

    /// Whether it can be the list in `block`, whatever is in that.
    fn can_take(&self, block: &Block, cx: &App) -> bool {
        match (self, &block.what) {
            (Self::Table(rows, _), What::Table(table)) => rows.read(cx).table(cx).has_columns_of(table),
            (Self::Tiles(..), What::Tiles(_)) => true,
            _ => false,
        }
    }

    /// How much of what is in it is in `block`. None where it can't be the list in that.
    fn share(&self, block: &Block, cx: &App) -> Option<Share> {
        match (self, &block.what) {
            (Self::Table(rows, _), What::Table(table)) => rows.read(cx).table(cx).share(table),
            (Self::Tiles(tiles, _), What::Tiles(each)) => Some(tiles.read(cx).tiles().share(each)),
            _ => None,
        }
    }

    /// Whether the list in `block` is the same one, with a few changes at most.
    fn is_most_of(&self, block: &Block, cx: &App) -> bool {
        match (self, &block.what) {
            (Self::Table(rows, _), What::Table(table)) => rows.read(cx).table(cx).is_most_of(table),
            (Self::Tiles(tiles, _), What::Tiles(each)) => tiles.read(cx).tiles().is_most_of(each),
            _ => false,
        }
    }

    /// The keyboard of a list, where there is something to do with it.
    fn keyboard(&self, cx: &App) -> Option<FocusHandle> {
        match self {
            Self::Table(rows, _) => Some(rows.focus_handle(cx)),
            Self::Tiles(tiles, _) if tiles.read(cx).can_be_used() => Some(tiles.focus_handle(cx)),
            _ => None,
        }
    }
}

impl PluginPage {
    /// Has the parts of `page` for those of the page before.
    pub(super) fn take_parts(&mut self, page: &page::Page, window: &mut Window, cx: &mut Context<Self>) {
        // What is said about a field that was changed since is too old, until the plugin has heard of that.
        let is_waited = self.meanwhile.changed.is_some();
        let came = self.running.as_mut().map(|running| std::mem::take(&mut running.came));
        let mut before = std::mem::take(&mut self.parts);
        let mut keyboards = before.values().filter_map(|part| part.keyboard(cx));
        let keyboard = keyboards.find(|keyboard| keyboard.is_focused(window));
        let is_free = self.body.is_focused(window) || self.loses_button(page, window);
        self.away.back = None;
        for block in page.each_block() {
            let here = before.remove(&block.id);
            let part = self.away.goes_on(block, here, came.unwrap_or_default(), cx);
            if let Some(part) = self.part_of(block, part, is_waited, window, cx) {
                self.parts.insert(block.id.clone(), part);
            }
        }
        for (id, part) in before {
            self.away.keep(&id, part, cx);
        }
        // From a list that is gone the keyboard goes to the one that is there now, and from nothing to one that is back.
        let lists = page
            .each_block()
            .filter_map(|block| self.parts.get(&block.id)?.keyboard(cx));
        let lists: Vec<FocusHandle> = lists.collect();
        let back = self.away.back.clone();
        let next = match keyboard {
            Some(keyboard) if lists.contains(&keyboard) => None,
            Some(_) => back.or_else(|| lists.into_iter().next()),
            None => back.filter(|_| is_free),
        };
        if let Some(next) = next {
            next.focus(window, cx);
        }
    }

    /// Whether the keyboard is on a button that isn't on `page` any more. Another one can be in its place.
    fn loses_button(&self, page: &page::Page, window: &Window) -> bool {
        let is_focused = |(block, number, _): &(&Block, usize, _)| {
            let keyboard = self.keys.get(&(block.id.clone(), *number));
            keyboard.is_some_and(|keyboard| keyboard.is_focused(window))
        };
        self.page.as_ref().is_some_and(|before| {
            let at = page_buttons(before).position(|button| is_focused(&button));
            let button = at.and_then(|at| buttons_of(before).nth(at));
            button.is_some_and(|button| !buttons_of(page).any(|other| other == button))
        })
    }

    /// What had the keyboard is gone. The list that has come back has it then, or else the page, and on one with another
    /// title than the one before it what a person begins with.
    pub(super) fn takes_lost_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.page.as_ref().and_then(|page| page.title.clone());
        let is_another = title != self.began_on;
        self.began_on = title;
        match self.away.back.take() {
            Some(back) => back.focus(window, cx),
            None if is_another => self.takes_keyboard(window, cx),
            None => self.body.focus(window, cx),
        }
    }
}
