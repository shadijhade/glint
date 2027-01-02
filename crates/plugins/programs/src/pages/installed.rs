//! The list "Installed": all programs on this PC.

use super::alike::{Row, source_of};
use super::desk::Desk;
use super::look::{confirm_removal, look};
use super::menu::{installs, with_menu};
use glint_plugin::letters::is_space;
use glint_plugin::page::{Block, Pick, ui};
use glint_plugin::{does, say};
use std::cell::RefCell;
use std::rc::Rc;

/// The list.
pub struct Installed {
    desk: Rc<Desk>,
    filter: RefCell<String>,
    chosen: RefCell<Option<Row>>,
}

impl Installed {
    /// All of them are shown, and none is chosen.
    #[must_use]
    pub fn of(desk: &Rc<Desk>) -> Rc<Self> {
        Rc::new(Self {
            desk: Rc::clone(desk),
            filter: RefCell::default(),
            chosen: RefCell::default(),
        })
    }

    /// What it shows.
    #[must_use]
    pub fn blocks(self: &Rc<Self>) -> Vec<Block> {
        let (this, desk) = (self, &self.desk);
        let all = desk.stock.programs();
        let filter = self.filter.borrow().to_lowercase();
        let has_all_words = |program: &&Row| {
            let text = format!("{} {}", program.name, program.id).to_lowercase();
            filter.split(is_space).all(|word| text.contains(word))
        };
        let shown: Vec<Row> = all.iter().filter(has_all_words).cloned().collect();
        let count = shown.len();
        let chosen = self.chosen.borrow().clone();
        let program = chosen.filter(|chosen| shown.iter().any(|program| Rc::ptr_eq(program, chosen)));
        let mut blocks = Vec::new();
        if desk.stock.is_asked() {
            blocks.push(ui::progress(say!("Asking what is installed")));
        }
        let input =
            ui::input(say!("Find"), self.filter.borrow().as_str()).more("placeholder", say!("A part of the name"));
        blocks.push(
            input
                .on_text(does!(
                    [this] | text | {
                        *this.filter.borrow_mut() = text;
                        Ok(())
                    }
                ))
                .into(),
        );
        let list = ui::table(shown)
            .column(say!("Program"), |program: &Row| program.name.clone())
            .column(say!("Version"), |program| program.version.clone())
            .column(say!("From"), source_of)
            .pick(Pick::One)
            .picked(|row| program.as_ref().is_some_and(|program| Rc::ptr_eq(program, row)))
            .on_change(does!(
                [this] | picked: Vec<Row> | {
                    *this.chosen.borrow_mut() = picked.into_iter().next();
                    Ok(())
                }
            ))
            .on_open(does!([desk] | program: Row | { look(&desk, &program).await }));
        blocks.push(with_menu(list, desk, &installs(desk)).into());
        blocks.push(ui::text(say!("{n} of {all} programs", n = count, all = all.len())));
        let looks = does!(
            [desk, program] || {
                match program {
                    Some(program) => look(&desk, &program).await,
                    None => Ok(()),
                }
            }
        );
        let removes = does!(
            [desk, program] || {
                match program {
                    Some(program) => confirm_removal(&desk, &program).await,
                    None => Ok(()),
                }
            }
        );
        let is_none = program.is_none();
        blocks.push(ui::button(say!("Show more"), looks).off(is_none).icon("info").into());
        blocks.push(ui::button(say!("Remove…"), removes).off(is_none).icon("trash").into());
        blocks
    }
}
