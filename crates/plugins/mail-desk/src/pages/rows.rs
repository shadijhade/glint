//! A table of what is in a file, with a box to search in it once there is more than one sees at a glance.

use crate::text::search::Finder;
use glint_plugin::does;
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, ListOf, ui};
use glint_plugin::say;
use glint_plugin::talk::Going;
use std::cell::RefCell;
use std::rc::Rc;

/// The most rows that a page has.
pub const MOST_ROWS: usize = 5_000;

/// With more rows than this there is a box to search in them.
pub const FEW: usize = 10;

/// How the rows of a table are shown and searched.
pub struct Searched<Row: Clone + 'static> {
    /// Adds the columns.
    pub columns: Box<dyn Fn(ListOf<Row>) -> ListOf<Row>>,
    /// The texts of a row that are searched.
    pub texts_of: fn(&Row) -> Vec<&str>,
    /// Opens one.
    pub open: Rc<dyn Fn(Row) -> Going<Done>>,
}

/// The rows of a file in a table that can be searched.
pub fn searched_rows<Row: Clone + 'static>(rows: Vec<Row>, searched: Searched<Row>) -> impl Fn() -> Vec<Block> {
    let (rows, words) = (Rc::new(rows), Rc::new(RefCell::new(String::new())));
    let Searched {
        columns,
        texts_of,
        open,
    } = searched;
    move || {
        let finder = Finder::of(&words.borrow());
        let found: Vec<Row> = rows.iter().filter(|row| finder.finds(texts_of(row))).cloned().collect();
        let total = found.len();
        let box_for_words = (rows.len() > FEW).then(|| {
            let field = ui::input(say!("Search"), words.borrow().as_str()).id("words");
            field.on_text(does!([words] | typed: String | {
                *words.borrow_mut() = typed;
                Ok(())
            }))
        });
        let open = Rc::clone(&open);
        let table = columns(ui::table(found))
            .id("rows")
            .total(total)
            .on_open(move |row| open(row));
        vec![box_for_words.into(), table.into()]
    }
}
