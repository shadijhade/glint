//! The list "Take along": saves what is on this PC as a file, and installs what is in such a file.

use super::alike::{Row, install_button, mark_of, source_of};
use super::desk::Desk;
use super::menu::{Installs, with_menu};
use crate::lists::{Listed, none_in, read_lists, save_lists};
use crate::program::Manager;
use crate::scoop::exported;
use crate::work::{Step, adding_bucket, installing};
use glint_plugin::fault::Done;
use glint_plugin::files::pick_folder;
use glint_plugin::page::{Block, Pick, ui};
use glint_plugin::{does, say};
use std::cell::RefCell;
use std::rc::Rc;

/// The list.
pub struct Along {
    desk: Rc<Desk>,
    /// What came of the last thing that was done here.
    note: RefCell<String>,
    /// What is in the lists that were opened.
    listed: RefCell<Listed>,
    ticked: RefCell<Vec<Row>>,
}

impl Along {
    /// No list is open yet.
    #[must_use]
    pub fn of(desk: &Rc<Desk>) -> Rc<Self> {
        Rc::new(Self {
            desk: Rc::clone(desk),
            note: RefCell::default(),
            listed: RefCell::default(),
            ticked: RefCell::default(),
        })
    }

    fn is_missing(&self, manager: Manager) -> bool {
        self.desk.stock.of(manager).is_missing
    }

    async fn save(&self) -> Done {
        let Some(folder) = pick_folder(&say!("Where to save the list")).await? else {
            return Ok(());
        };
        self.desk.progress(&say!("Writing the list")).await?;
        let here = [Manager::Winget, Manager::Scoop]
            .into_iter()
            .filter(|manager| !self.is_missing(*manager));
        let saved = save_lists(&folder, &here.collect::<Vec<_>>()).await?;
        let lines = saved
            .iter()
            .map(|item| say!("“{file}” is in “{folder}”", file = &item.name, folder = &folder.name));
        *self.note.borrow_mut() = lines.collect::<Vec<_>>().join("\n");
        Ok(())
    }

    async fn open(&self) -> Done {
        let Some(folder) = pick_folder(&say!("The folder with the list")).await? else {
            return Ok(());
        };
        let listed = read_lists(&folder).await?;
        if listed.programs.is_empty() {
            return Err(none_in(&folder));
        }
        let is_wanted = |program: &&Row| self.desk.stock.here(program).is_none() && !self.is_missing(program.manager);
        *self.ticked.borrow_mut() = listed.programs.iter().filter(is_wanted).cloned().collect();
        *self.listed.borrow_mut() = listed;
        self.note.take();
        Ok(())
    }

    async fn install(&self, wanted: Vec<Row>) -> Done {
        let mut steps = self.missing_buckets(&wanted).await?;
        steps.extend(wanted.iter().map(|program| installing(program)));
        self.desk.start(steps);
        Ok(())
    }

    /// What adds the buckets of `wanted` that Scoop doesn't have here.
    async fn missing_buckets(&self, wanted: &[Row]) -> Done<Vec<Step>> {
        let mut needed: Vec<&str> = Vec::new();
        for program in wanted.iter().filter(|program| program.manager == Manager::Scoop) {
            if !needed.contains(&program.source.as_str()) {
                needed.push(&program.source);
            }
        }
        if needed.is_empty() {
            return Ok(Vec::new());
        }
        let has = match exported().await {
            Ok(has) => has,
            // The programs of a Scoop that is broken or isn't here fail by themselves. Those of winget are installed.
            Err(wrong) => return wrong.for_person().map(|_| Vec::new()),
        };
        let here = has["buckets"].as_array().into_iter().flatten();
        let here: Vec<&str> = here.filter_map(|bucket| bucket["Name"].as_str()).collect();
        let listed = self.listed.borrow();
        let missing = needed.into_iter().filter(|name| !here.contains(name));
        let steps = missing.filter_map(|name| Some(adding_bucket(name, listed.address_of(name)?)));
        Ok(steps.collect())
    }

    /// The programs that are ticked and not here yet.
    fn wanted(&self) -> Vec<Row> {
        let ticked = self.ticked.borrow();
        let wanted = ticked.iter().filter(|program| self.desk.stock.here(program).is_none());
        wanted.cloned().collect()
    }

    /// What it shows.
    #[must_use]
    pub fn blocks(self: &Rc<Self>) -> Vec<Block> {
        let this = self;
        let is_nobody_here = self.is_missing(Manager::Winget) && self.is_missing(Manager::Scoop);
        let save = ui::button(say!("Save the list…"), does!([this] || { this.save().await }));
        let open = ui::button(say!("Open a list…"), does!([this] || { this.open().await }));
        let mut blocks = vec![
            ui::text(say!(
                "Save the list of your programs, take it to another PC, and install them there from this page."
            )),
            save.off(is_nobody_here).icon("save").into(),
            open.icon("folder-open").into(),
        ];
        let note = self.note.borrow();
        if !note.is_empty() {
            blocks.push(ui::note_in(note.as_str(), "good"));
        }
        let programs = self.listed.borrow().programs.clone();
        if programs.is_empty() {
            return blocks;
        }
        if self.is_missing(Manager::Scoop) && programs.iter().any(|program| program.manager == Manager::Scoop) {
            blocks.push(ui::note_in(
                say!("Some of them are from Scoop, which isn't on this PC. Get it at scoop.sh first"),
                "warn",
            ));
        }
        blocks.push(self.table(programs));
        let install = does!([this] || { this.install(this.wanted()).await });
        blocks.push(install_button(self.wanted().len(), install));
        blocks
    }

    fn table(self: &Rc<Self>, programs: Vec<Row>) -> Block {
        let (this, desk) = (self, &self.desk);
        let ticked = self.ticked.borrow();
        let name = |program: &Row| {
            desk.stock
                .here(program)
                .map_or_else(|| program.name.clone(), |here| here.name.clone())
        };
        let list = ui::table(programs)
            .column(say!("Program"), name)
            .column(say!("From"), source_of)
            .column("", |program| mark_of(desk, program))
            .pick(Pick::Many)
            .picked(|program| ticked.iter().any(|other| Rc::ptr_eq(other, program)))
            .on_change(does!(
                [this] | picked: Vec<Row> | {
                    *this.ticked.borrow_mut() = picked;
                    Ok(())
                }
            ));
        let installs: Installs = {
            let this = Rc::clone(self);
            Rc::new(move |program| {
                let this = Rc::clone(&this);
                Box::pin(async move { this.install(vec![program]).await })
            })
        };
        with_menu(list, desk, &installs).into()
    }
}
