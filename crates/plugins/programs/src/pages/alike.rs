//! What several lists show in the same way.

use super::desk::Desk;
use crate::program::{Manager, Program};
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, Cell, ui};
use glint_plugin::say;
use std::rc::Rc;

/// A program in a list.
pub type Row = Rc<Program>;

/// Where a program is from, as a person calls it.
#[must_use]
pub fn source_of(program: &Row) -> String {
    match program.manager {
        Manager::Scoop => Manager::Scoop.title().into(),
        Manager::Winget if program.source == "msstore" => "Microsoft Store".into(),
        Manager::Winget if program.is_elsewhere() => say!("Elsewhere"),
        Manager::Winget if program.source.is_empty() => Manager::Winget.title().into(),
        Manager::Winget => program.source.clone(),
    }
}

/// What marks a program that is on this PC already.
#[must_use]
pub fn mark_of(desk: &Desk, program: &Row) -> Cell {
    let here = desk.stock.here(program);
    here.map(|_| Cell::chip(say!("installed")).tone("good"))
        .unwrap_or_default()
}

/// The button that installs as many programs as `count` says.
pub fn install_button<F>(count: usize, install: impl Fn() -> F + 'static) -> Block
where
    F: Future<Output = Done> + 'static,
{
    let label = if count == 0 {
        say!("Install")
    } else {
        say!("Install {n} programs", n = count)
    };
    ui::button(label, install).off(count == 0).icon("download").into()
}
