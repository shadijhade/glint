//! The tables and views of a file, for the person to choose from.

use super::files::Opened;
use super::reason_of;
use crate::data::piece::Rows;
use crate::data::table::{Column, Source, Table};
use crate::sql::ask::{Asked, Viewed};
use crate::sql::plan::Watch;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::page::{Block, ui};
use glint_plugin::run;
use glint_plugin::say;
use glint_plugin::serve::Stay;
use glint_plugin::threads::{Says, apart};
use std::cell::Cell;
use std::future::Future;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

/// The most choices that a field can have.
const MOST: usize = 1000;

/// For how many milliseconds a page stays as it is while rows are counted.
const PAUSE: f64 = 200.0;

/// A table or a view of a file. All threads can have it.
#[derive(Debug)]
pub struct Choice {
    /// What it is called.
    pub name: String,
    /// Whether its rows are worked out from those of other tables, which can take a while.
    pub is_view: bool,
    /// How many rows it has, once somebody knows.
    pub count: OnceLock<u64>,
    /// The number of its file among those that were opened together.
    pub file: usize,
    place: Place,
}

/// Where it is among those of its file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Table(usize),
    View(usize),
}

/// A table or a view that is ready to be read.
pub struct Ready {
    /// Its columns.
    pub columns: Vec<Column>,
    /// How many rows the file says that it has.
    pub count: Option<u64>,
    /// Whether some columns after the others are read as fast as all at once.
    pub is_by_columns: bool,
    held: Held,
}

enum Held {
    Table(Table, Rc<Asked>),
    View(Viewed),
}

impl Choice {
    /// Gets it ready to be read from its `file`. Only then a view can turn out to be faulty. `watch` hears of the rows that
    /// are read for a view.
    pub fn open(&self, file: &Rc<Asked>, watch: &Watch) -> Done<Ready> {
        let missing = || Fault::broken("There is no such table");
        match self.place {
            Place::Table(at) => {
                let table = file.source.tables.get(at).ok_or_else(missing)?.clone();
                Ok(Ready {
                    columns: table.columns.clone(),
                    count: table.count,
                    is_by_columns: table.is_by_columns,
                    held: Held::Table(table, Rc::clone(file)),
                })
            }
            Place::View(at) => {
                let view = file.source.views.get(at).ok_or_else(missing)?;
                let viewed = Viewed::new(view, file, watch)?;
                Ok(Ready {
                    columns: viewed.columns.clone(),
                    count: None,
                    is_by_columns: false,
                    held: Held::View(viewed),
                })
            }
        }
    }

    fn label(&self) -> String {
        let name = &self.name;
        match self.count.get() {
            Some(count) => say!("{name} ({n} rows)", name = name, n = *count),
            None if self.is_view => say!("{name} (view)", name = name),
            None => name.clone(),
        }
    }
}

impl Ready {
    /// Its rows, each with the values of these columns.
    pub fn rows(&self, columns: &[usize]) -> Done<Rows> {
        match &self.held {
            Held::Table(table, file) => table.held.rows(&file.file, columns),
            Held::View(viewed) => viewed.rows(columns),
        }
    }
}

/// A watch for what nobody waits for long.
#[must_use]
pub fn unwatched() -> Watch {
    Rc::new(|_| Ok(()))
}

/// The tables of a file and then its views. The file has this number among those that were opened together.
#[must_use]
pub fn choices_of(source: &Source, file: usize) -> Vec<Arc<Choice>> {
    let tables = source.tables.iter().enumerate().map(|(at, table)| Choice {
        name: table.name.clone(),
        is_view: false,
        count: table.count.map_or_else(OnceLock::new, OnceLock::from),
        file,
        place: Place::Table(at),
    });
    let views = source.views.iter().enumerate().map(|(at, view)| Choice {
        name: view.name().to_owned(),
        is_view: matches!(view, crate::data::table::View::Asked { .. }),
        count: OnceLock::new(),
        file,
        place: Place::View(at),
    });
    tables.chain(views).map(Arc::new).collect()
}

/// The one to begin with: the first table with something in it, as an empty one shows little.
pub fn first_of(choices: &[Arc<Choice>], files: &[Rc<Asked>], watch: &Watch) -> Done<Arc<Choice>> {
    let mut tables = choices.iter().filter(|choice| !choice.is_view);
    if tables.clone().count() > 1 {
        for table in tables.by_ref() {
            if has_rows(table, files, watch)? {
                return Ok(Arc::clone(table));
            }
        }
    }
    choices
        .first()
        .cloned()
        .ok_or_else(|| Fault::broken("There is nothing to choose from"))
}

fn has_rows(choice: &Choice, files: &[Rc<Asked>], watch: &Watch) -> Done<bool> {
    if let Some(count) = choice.count.get() {
        return Ok(*count > 0);
    }
    let looks = || {
        let mut rows = open_in(files, choice, watch)?.rows(&[])?;
        while let Some(piece) = rows.next()? {
            if !piece.is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    };
    looks().or_else(|fault| reason_of(fault).map(|_| false))
}

/// Gets one ready to be read out of these files.
pub fn open_in(files: &[Rc<Asked>], choice: &Choice, watch: &Watch) -> Done<Ready> {
    let file = files
        .get(choice.file)
        .ok_or_else(|| Fault::broken("There is no such file"))?;
    choice.open(file, watch)
}

/// The field to choose a table in, if there are several.
pub fn choice_field<F>(
    choices: &[Arc<Choice>],
    chosen: &Arc<Choice>,
    change: impl Fn(Arc<Choice>) -> F + 'static,
) -> Block
where
    F: Future<Output = Done> + 'static,
{
    if choices.len() < 2 {
        return Block::Nothing;
    }
    let at = choices
        .iter()
        .position(|choice| Arc::ptr_eq(choice, chosen))
        .unwrap_or(0);
    let of = choices
        .iter()
        .take(MOST)
        .enumerate()
        .map(|(at, choice)| (at, choice.label()));
    let (all, change) = (choices.to_vec(), Rc::new(change));
    let field = ui::choices(say!("Table"), &at, of);
    let chosen = move |at: usize| {
        let (choice, change) = (all.get(at).cloned(), Rc::clone(&change));
        async move {
            match choice {
                Some(choice) => change(choice).await,
                None => Ok(()),
            }
        }
    };
    field.on_change(chosen).into()
}

/// Counts the rows of tables whose file doesn't say how many there are. The page is drawn anew as more are known.
pub async fn count_rows(stay: &Stay, files: &[Opened], choices: impl IntoIterator<Item = Arc<Choice>>) -> Done {
    let unknown: Vec<Arc<Choice>> = choices
        .into_iter()
        .filter(|choice| choice.count.get().is_none())
        .collect();
    if !unknown.is_empty() {
        let (files, all) = (files.to_vec(), unknown.clone());
        let says = says_counting(stay, unknown);
        apart(&says, move |home| {
            let files: Vec<Rc<Asked>> = files.iter().map(|file| file.asked(home)).collect();
            for (at, choice) in all.iter().enumerate() {
                let count = || {
                    let mut count = 0;
                    let mut rows = open_in(&files, choice, &unwatched())?.rows(&[])?;
                    while let Some(piece) = rows.next()? {
                        count += piece.len() as u64;
                        home.says(glint_num::nearest_f64(at), 0.0)?;
                    }
                    Ok(count)
                };
                match count() {
                    Ok(count) => drop(choice.count.set(count)),
                    // What is wrong with it is said once the person looks at it.
                    Err(fault) => drop(reason_of(fault)?),
                }
            }
            Ok(())
        })
        .await?;
    }
    stay.renew()
}

/// Names the table whose rows are counted, and shows now and then what is known of those before it.
fn says_counting(stay: &Stay, choices: Vec<Arc<Choice>>) -> Says {
    let (stay, choices, shown) = (stay.clone(), Rc::new(choices), Rc::new(Cell::new((run::now(), 0.0))));
    Rc::new(move |at, _| {
        let (stay, choices, shown) = (stay.clone(), Rc::clone(&choices), Rc::clone(&shown));
        Box::pin(async move {
            let (drawn, last) = shown.get();
            if at > last && run::now() - drawn >= PAUSE {
                shown.set((run::now(), at));
                stay.renew()?;
            }
            let name = choices
                .get(glint_num::saturating_usize(at))
                .map_or("", |choice| &*choice.name);
            stay.progress(None, Some(&say!("Counting the rows of “{name}”", name = name)))
                .await
        })
    })
}
