//! The menu of a program in the lists. What it does, the program's own page and the buttons below a list do, too.

use super::alike::Row;
use super::desk::Desk;
use super::look::{confirm_removal, look};
use crate::program::Program;
use crate::work::{installing, updating};
use glint_plugin::fault::Done;
use glint_plugin::page::ListOf;
use glint_plugin::talk::Going;
use glint_plugin::{does, say};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// What installs a program.
pub type Installs = Rc<dyn Fn(Row) -> Going<Done>>;

/// What has winget or Scoop install a program, and nothing else.
#[must_use]
pub fn installs(desk: &Rc<Desk>) -> Installs {
    let desk = Rc::clone(desk);
    Rc::new(move |program| {
        desk.start(vec![installing(&program)]);
        Box::pin(async { Ok(()) })
    })
}

/// Gives a list the menu of what can be done with each program. To `install` one can take more than winget or Scoop do for it.
#[must_use]
pub fn with_menu(list: ListOf<Row>, desk: &Rc<Desk>, install: &Installs) -> ListOf<Row> {
    let stock = &desk.stock;
    // Lists can have hundreds of them, and each row asks.
    let all = stock.programs();
    let own: BTreeSet<*const Program> = all.iter().map(Rc::as_ptr).collect();
    let by_key: BTreeMap<String, &Row> = all.iter().map(|program| (program.key(), program)).collect();
    // The program as it is on this PC.
    let here = |program: &Row| {
        if own.contains(&Rc::as_ptr(program)) {
            return Some(Rc::clone(program));
        }
        by_key.get(&program.key()).map(|program| Rc::clone(program))
    };
    let is_newer = |program: &Row| here(program).is_some_and(|program| program.newer.is_some());
    let can_ask = |program: &Row| !stock.of(program.manager).is_missing;
    let installs = Rc::clone(install);
    // What is on this PC takes the place of what a search found.
    list.entry(
        say!("Show more"),
        Some("info"),
        can_ask,
        does!([desk] | program: Row | { look(&desk, &program).await }),
    )
    .entry(
        say!("Install"),
        Some("download"),
        |program| here(program).is_none() && can_ask(program),
        move |program| installs(program),
    )
    .entry(
        say!("Update"),
        Some("download"),
        // What is asked anew can be updated by now.
        |program| is_newer(program) && !stock.of(program.manager).is_asked,
        does!(
            [desk] | program: Row | {
                let program = desk.stock.here(&program).unwrap_or(program);
                desk.start(updating(&[program]));
                Ok(())
            }
        ),
    )
    .entry(
        say!("Skip this one"),
        Some("bell-off"),
        |program| is_newer(program) && !desk.is_skipped(program),
        does!([desk] | program: Row | { desk.skip(&program).await }),
    )
    .entry(
        say!("Don't skip it any more"),
        Some("bell"),
        |program| is_newer(program) && desk.is_skipped(program),
        does!([desk] | program: Row | { desk.skip(&program).await }),
    )
    .entry(
        say!("Remove…"),
        Some("trash"),
        |program| here(program).is_some(),
        does!(
            [desk] | program: Row | {
                let program = desk.stock.here(&program).unwrap_or(program);
                confirm_removal(&desk, &program).await
            }
        ),
    )
    .danger()
}
