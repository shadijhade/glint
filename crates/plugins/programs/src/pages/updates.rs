//! The list "Updates": what there is a newer version of.

use super::alike::{Row, source_of};
use super::desk::Desk;
use super::look::look;
use super::menu::{installs, with_menu};
use crate::program::Manager;
use crate::work::{is_glint, renewing, updating};
use glint_plugin::page::{Block, Pick, ui};
use glint_plugin::words::say;
use glint_plugin::{does, now, say, sentence};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// Why some aren't ticked until the person does it, in the order in which they stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Newer,
    Unknown,
    Itself,
    Skipped,
}

impl Group {
    const fn title(self) -> &'static str {
        match self {
            Self::Newer => sentence!("Newer versions"),
            Self::Unknown => sentence!("The version on this PC isn't known"),
            Self::Itself => sentence!("These update themselves"),
            Self::Skipped => sentence!("Skipped"),
        }
    }
}

/// The list.
pub struct Updates {
    desk: Rc<Desk>,
    /// What the person ticked, or took the tick from, in the group where it stood then.
    chosen: RefCell<BTreeMap<String, bool>>,
}

impl Updates {
    /// Nothing is chosen yet.
    #[must_use]
    pub fn of(desk: &Rc<Desk>) -> Rc<Self> {
        Rc::new(Self {
            desk: Rc::clone(desk),
            chosen: RefCell::default(),
        })
    }

    fn group_of(&self, program: &Row) -> Group {
        if self.desk.is_skipped(program) {
            Group::Skipped
        } else if program.updates_itself || is_glint(program) {
            Group::Itself
        } else if program.version.is_empty() {
            Group::Unknown
        } else {
            Group::Newer
        }
    }

    /// What tells a row from all others. A program can be here twice: in two versions, or as x64 and as x86.
    fn place_of(&self, program: &Row) -> String {
        let group = self.group_of(program).title();
        [group, &program.key(), &program.version, &program.name].join("\n")
    }

    fn is_ticked(&self, program: &Row) -> bool {
        let chosen = self.chosen.borrow().get(&self.place_of(program)).copied();
        chosen.unwrap_or_else(|| self.group_of(program) == Group::Newer)
    }

    /// What it shows.
    #[must_use]
    pub fn blocks(self: &Rc<Self>) -> Vec<Block> {
        let (desk, stock) = (&self.desk, &self.desk.stock);
        let is_asked = stock.is_asked();
        let mut newer = stock.programs();
        newer.retain(|program| program.newer.is_some());
        newer.sort_by_key(|program| self.group_of(program));
        let ticked: Vec<Row> = newer
            .iter()
            .filter(|program| self.is_ticked(program))
            .cloned()
            .collect();
        let mut blocks = Vec::new();
        if is_asked {
            blocks.push(ui::progress(say!("Looking for newer versions")));
        }
        let doubt = stock.of(Manager::Winget).doubt.clone();
        if !doubt.is_empty() {
            blocks.push(ui::note_in(doubt, "warn"));
        }
        let doubt = stock.of(Manager::Scoop).doubt.clone();
        if !doubt.is_empty() {
            blocks.push(ui::note_in(doubt, "warn"));
            let renews = does!(
                [desk] || {
                    desk.start(vec![renewing()]);
                    Ok(())
                }
            );
            blocks.push(ui::button(say!("Get new lists"), renews).icon("refresh-cw").into());
        }
        if !newer.is_empty() {
            blocks.push(self.table(&newer, &ticked));
            blocks.push(ui::text(say!("Open one to see what is new in it, or to skip it.")));
        } else if stock.is_known() {
            blocks.push(ui::note_in(say!("Everything is up to date"), "good"));
        }
        let looks = does!(
            [desk] || {
                now::goes_on_at_once(async move { desk.stock.look().await });
                Ok(())
            }
        );
        let button = ui::button(say!("Look again"), looks).off(is_asked);
        blocks.push(button.icon("refresh-cw").into());
        if !newer.is_empty() {
            blocks.push(self.update_button(ticked));
        }
        blocks
    }

    fn table(self: &Rc<Self>, newer: &[Row], ticked: &[Row]) -> Block {
        let (this, desk) = (self, &self.desk);
        let all = newer.to_vec();
        let ticks = does!(
            [this, all] | picked: Vec<Row> | {
                let places = all.iter().map(|program| {
                    let is_picked = picked.iter().any(|other| Rc::ptr_eq(other, program));
                    (this.place_of(program), is_picked)
                });
                let places: Vec<(String, bool)> = places.collect();
                this.chosen.borrow_mut().extend(places);
                Ok(())
            }
        );
        let list = ui::table(newer.to_vec())
            .column(say!("Program"), |program: &Row| program.name.clone())
            .column(say!("On this PC"), |program| program.version.clone())
            .column(say!("Newest"), |program| program.newer.clone())
            .column(say!("From"), source_of)
            .pick(Pick::Many)
            .picked(|program| ticked.iter().any(|other| Rc::ptr_eq(other, program)))
            .on_change(ticks)
            .on_open(does!([desk] | program: Row | { look(&desk, &program).await }))
            .group(|program| say(self.group_of(program).title()));
        // The programs that are ticked have a button. An entry is for the one alone.
        with_menu(list, desk, &installs(desk)).into()
    }

    fn update_button(&self, ticked: Vec<Row>) -> Block {
        let desk = &self.desk;
        // What is asked anew can be updated by now.
        let is_off = ticked.is_empty() || ticked.iter().any(|program| desk.stock.of(program.manager).is_asked);
        let label = if ticked.is_empty() {
            say!("Update")
        } else {
            say!("Update {n} programs", n = ticked.len())
        };
        let desk = Rc::clone(desk);
        let button = ui::button(label, move || {
            desk.start(updating(&ticked));
            async { Ok(()) }
        });
        button.main().off(is_off).icon("download").into()
    }
}
