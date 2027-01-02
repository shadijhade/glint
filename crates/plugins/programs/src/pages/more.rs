//! The list "Get more": what a search finds, and before one a few programs worth having.

use super::alike::{Row, install_button, mark_of, source_of};
use super::desk::Desk;
use super::look::look;
use super::menu::{installs, with_menu};
use crate::picks::{PICKS, Pick as Worth};
use crate::program::{Manager, Program};
use crate::winget::MOST_FOUND;
use crate::work::installing;
use glint_plugin::fault::Done;
use glint_plugin::letters::trimmed;
use glint_plugin::page::{Block, ListOf, Pick, ui};
use glint_plugin::words::say;
use glint_plugin::{does, now, say};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// What was found for some words.
struct Found {
    words: String,
    programs: RefCell<Vec<Row>>,
    /// Whether Scoop has looked, too, which takes it a while.
    is_whole: Cell<bool>,
    /// Why winget or Scoop couldn't look.
    troubles: RefCell<Vec<String>>,
}

impl Found {
    /// Has `manager` look, too. One that fails doesn't stop the other.
    async fn search_in(&self, manager: Manager) -> Done {
        match manager.find(&self.words).await {
            Ok(programs) => self.programs.borrow_mut().extend(programs.into_iter().map(Rc::new)),
            Err(wrong) => self.troubles.borrow_mut().push(wrong.for_person()?),
        }
        Ok(())
    }
}

/// The list.
pub struct More {
    desk: Rc<Desk>,
    words: RefCell<String>,
    found: RefCell<Option<Rc<Found>>>,
    ticked: RefCell<Vec<Row>>,
    /// The programs worth having.
    picks: Vec<Row>,
}

impl More {
    /// Nothing is looked for yet.
    #[must_use]
    pub fn of(desk: &Rc<Desk>) -> Rc<Self> {
        let picks = PICKS.iter().flat_map(|(_, picks)| picks.iter());
        let program = |pick: &Worth| Rc::new(Program::new(Manager::Winget, pick.id, pick.name, "", "winget"));
        Rc::new(Self {
            desk: Rc::clone(desk),
            words: RefCell::default(),
            found: RefCell::default(),
            ticked: RefCell::default(),
            picks: picks.map(program).collect(),
        })
    }

    async fn search(self: &Rc<Self>) -> Done {
        let words = trimmed(&self.words.borrow()).to_owned();
        self.ticked.take();
        self.found.take();
        if words.is_empty() {
            return Ok(());
        }
        let desk = &self.desk;
        desk.progress(&say!("Looking for “{words}”", words = &words)).await?;
        let is_missing = |manager| desk.stock.of(manager).is_missing;
        let found = Rc::new(Found {
            words,
            programs: RefCell::default(),
            is_whole: Cell::new(is_missing(Manager::Scoop)),
            troubles: RefCell::default(),
        });
        if !is_missing(Manager::Winget) {
            found.search_in(Manager::Winget).await?;
        }
        *self.found.borrow_mut() = Some(Rc::clone(&found));
        if !found.is_whole.get() {
            let desk = Rc::clone(desk);
            now::goes_on_at_once(async move {
                found.search_in(Manager::Scoop).await?;
                found.is_whole.set(true);
                desk.stay.renew()
            });
        }
        Ok(())
    }

    fn clear(&self) {
        self.words.take();
        self.ticked.take();
        self.found.take();
    }

    /// What it shows.
    #[must_use]
    pub fn blocks(self: &Rc<Self>) -> Vec<Block> {
        let (this, desk) = (self, &self.desk);
        let input = ui::input(say!("Look for"), self.words.borrow().as_str());
        let input = input
            .more("placeholder", say!("A name, or what it is for"))
            .on_text(does!(
                [this] | text | {
                    *this.words.borrow_mut() = text;
                    Ok(())
                }
            ));
        let search = ui::button(say!("Search"), does!([this] || { this.search().await }));
        let mut blocks = vec![input.into(), search.main().icon("search").into()];
        let found = self.found.borrow().clone();
        if let Some(found) = found {
            let clears = does!(
                [this] || {
                    this.clear();
                    Ok(())
                }
            );
            blocks.push(ui::button(say!("Clear"), clears).icon("x").into());
            self.add_results(&mut blocks, &found);
        } else {
            self.add_worth_having(&mut blocks);
        }
        let ticked = self.ticked.borrow();
        let wanted: Vec<Row> = ticked
            .iter()
            .filter(|program| desk.stock.here(program).is_none())
            .cloned()
            .collect();
        let count = wanted.len();
        let install = does!(
            [desk, wanted] || {
                desk.start(wanted.iter().map(|program| installing(program)).collect());
                Ok(())
            }
        );
        blocks.push(install_button(count, install));
        blocks
    }

    fn add_results(self: &Rc<Self>, blocks: &mut Vec<Block>, found: &Found) {
        let (programs, troubles) = (found.programs.borrow(), found.troubles.borrow());
        let is_whole = found.is_whole.get();
        if !is_whole {
            blocks.push(ui::progress(say!("Scoop is still looking")));
        }
        blocks.extend(troubles.iter().map(|trouble| ui::note_in(trouble, "bad")));
        if is_whole && programs.is_empty() && troubles.is_empty() {
            blocks.push(ui::note(say!("Nothing was found for “{words}”", words = &found.words)));
        }
        let of_winget = programs.iter().filter(|program| program.manager == Manager::Winget);
        if of_winget.count() >= MOST_FOUND {
            blocks.push(ui::text(say!("There are more than these. Another word finds fewer.")));
        }
        if programs.is_empty() {
            return;
        }
        let list = ui::table(programs.clone())
            .id("found")
            .column(say!("Program"), |program: &Row| program.name.clone())
            .column(say!("Version"), |program| program.version.clone())
            .column(say!("From"), source_of)
            .column("", |program| mark_of(&self.desk, program));
        blocks.push(self.with_picks(list).into());
    }

    fn add_worth_having(self: &Rc<Self>, blocks: &mut Vec<Block>) {
        blocks.push(ui::text(say!(
            "Programs worth having. They are free, and so is their code."
        )));
        let worth = |program: &Row| {
            let mut all = PICKS
                .iter()
                .flat_map(|(kind, picks)| picks.iter().map(move |pick| (*kind, pick)));
            all.find(|(_, pick)| pick.id == program.id)
        };
        let list = ui::table(self.picks.clone())
            .id("picks")
            .column(say!("Program"), |program: &Row| program.name.clone())
            .column(say!("What it is for"), |program| {
                worth(program).map(|(_, pick)| say(pick.used_for))
            })
            .column("", |program| mark_of(&self.desk, program))
            .group(|program| worth(program).map(|(kind, _)| say(kind)).unwrap_or_default());
        blocks.push(self.with_picks(list).into());
    }

    /// Lets the person tick and open the programs of a list, and gives it its menu.
    fn with_picks(self: &Rc<Self>, list: ListOf<Row>) -> ListOf<Row> {
        let (this, desk) = (self, &self.desk);
        let ticked = self.ticked.borrow();
        let list = list
            .pick(Pick::Many)
            .picked(|program| ticked.iter().any(|other| Rc::ptr_eq(other, program)))
            .on_change(does!(
                [this] | picked: Vec<Row> | {
                    *this.ticked.borrow_mut() = picked;
                    Ok(())
                }
            ))
            .on_open(does!([desk] | program: Row | { look(&desk, &program).await }));
        with_menu(list, desk, &installs(desk))
    }
}
