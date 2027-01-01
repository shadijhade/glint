//! Opens the files that the person chose.

use super::{reason_of, says};
use crate::data::blocks::Reading;
use crate::data::names::{short_name, unique};
use crate::data::table::Source;
use crate::readers::open::{open_as, open_source};
use crate::readers::text::json::Search;
use crate::sql::ask::Asked;
use crate::sql::plan::Watch;
use glint_num::nearest_f64;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::page::{Block, Cell, ui};
use glint_plugin::say;
use glint_plugin::serve::Stay;
use glint_plugin::threads::{Home, Says};
use std::rc::Rc;
use std::sync::Arc;

/// A file with what is in it.
#[derive(Clone)]
pub struct Opened {
    /// The file.
    pub item: Item,
    /// What it is called in a question. No other one of those that were opened with it has the same name.
    pub name: String,
    /// What is in it.
    pub source: Arc<Source>,
}

impl Opened {
    /// The file for a work on another thread, which gets to Glint through its `home`.
    #[must_use]
    pub fn asked(&self, home: &Home) -> Rc<Asked> {
        self.with(Reading::new(&self.item, home))
    }

    /// The same for a work that has read some of the `file` already.
    #[must_use]
    pub fn with(&self, file: Reading) -> Rc<Asked> {
        Rc::new(Asked {
            name: self.name.clone(),
            source: Arc::clone(&self.source),
            file,
        })
    }
}

/// Files or tables that can't be read, each with what is wrong with it.
pub type Failures = Vec<(String, String)>;

/// The files that can be read, each also as it is asked for its rows, and why the others can't.
pub type Files = (Vec<Opened>, Vec<Rc<Asked>>, Failures);

/// Opens all files. Those that can't be read are among the failures, unless there are no others.
pub fn open_files(items: &[Item], home: &Home) -> Done<Files> {
    let names: Vec<String> = items.iter().map(|item| short_name(item.stem())).collect();
    let (mut files, mut asked, mut failures) = (Vec::new(), Vec::new(), Vec::new());
    for (at, (item, name)) in items.iter().zip(unique(&names)).enumerate() {
        let watch = |_| home.says(nearest_f64(at), nearest_f64(items.len()));
        watch(0)?;
        let file = Reading::new(item, home);
        let search = Search {
            most: usize::MAX,
            watch: &watch,
        };
        match open_as(&file, search, &name) {
            Ok(source) => {
                let opened = Opened {
                    item: item.clone(),
                    name,
                    source: Arc::new(source),
                };
                asked.push(opened.with(file));
                files.push(opened);
            }
            Err(fault) => failures.push((item.name.clone(), reason_of(fault)?)),
        }
    }
    match failures.first() {
        Some((_, reason)) if files.is_empty() => Err(Fault::said(reason)),
        _ => Ok((files, asked, failures)),
    }
}

/// Opens a file, of which only so many rows are looked at for columns.
pub fn open_one(item: &Item, most: usize, home: &Home) -> Done<(Opened, Rc<Asked>)> {
    let file = Reading::new(item, home);
    let watch = |_| home.says(0.0, 0.0);
    let source = open_source(&file, Search { most, watch: &watch })?;
    let opened = Opened {
        item: item.clone(),
        name: short_name(item.stem()),
        source: Arc::new(source),
    };
    let asked = opened.with(file);
    Ok((opened, asked))
}

/// Tells the person that rows are read.
#[must_use]
pub fn says_reading(stay: &Stay) -> Says {
    says(stay, |_, _| say!("Reading the rows"))
}

/// A watch that says so for a work on another thread.
#[must_use]
pub fn watch_from(home: &Home) -> Watch {
    let home = home.clone();
    Rc::new(move |_| home.says(0.0, 0.0))
}

/// Tells the person which of the files is opened now.
#[must_use]
pub fn says_opening(stay: &Stay) -> Says {
    let stay = stay.clone();
    Rc::new(move |at, all| {
        let stay = stay.clone();
        Box::pin(async move {
            let item = stay.items.get(glint_num::saturating_usize(at));
            stay.progress(Some((at, all)), item.map(|item| &*item.name)).await
        })
    })
}

/// What the person should know of the files, and why some of them can't be read.
#[must_use]
pub fn notes_of(files: &[Opened], failures: &[(String, String)]) -> Block {
    let notes = files.iter().flat_map(|file| {
        file.source
            .notes
            .iter()
            .map(|note| (file.item.name.clone(), note.clone()))
    });
    if files.len() + failures.len() == 1 {
        return notes.map(|(_, note)| ui::note(note)).collect::<Vec<Block>>().into();
    }
    let all: Failures = failures.iter().cloned().chain(notes).collect();
    if all.is_empty() {
        return Block::Nothing;
    }
    in_a_table(say!("File"), say!("What to know"), all)
}

/// Files or tables and what there is to say of each, in a table with these titles.
#[must_use]
pub fn in_a_table(what: String, says: String, all: Failures) -> Block {
    let table = ui::table(all);
    table
        .column(what, |(name, _)| Cell::from(name))
        .column(says, |(_, said)| Cell::from(said))
        .into()
}
