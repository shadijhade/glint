//! The names that the tables of the chosen files have in a question.

use super::choices::{Choice, choices_of, open_in, unwatched};
use super::files::Opened;
use super::reason_of;
use crate::sql::ask::Asked;
use crate::sql::cursor::as_written;
use glint_plugin::fault::Done;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// A table as it is written in a question.
#[derive(Clone)]
pub struct Named {
    /// How it is written.
    pub name: String,
    /// The table.
    pub choice: Arc<Choice>,
}

/// The tables of all files. Where two files have one of the same name, the name of the file stands before it.
#[must_use]
pub fn names_in(files: &[Opened]) -> Vec<Named> {
    let all: Vec<Arc<Choice>> = files
        .iter()
        .enumerate()
        .flat_map(|(at, file)| choices_of(&file.source, at))
        .collect();
    let mut alike: HashMap<String, usize> = HashMap::new();
    for choice in &all {
        *alike.entry(choice.name.to_lowercase()).or_default() += 1;
    }
    let in_question = |choice: Arc<Choice>| {
        let table = as_written(&choice.name);
        let is_alone = alike.get(&choice.name.to_lowercase()) == Some(&1);
        let name = match files.get(choice.file).filter(|_| !is_alone) {
            Some(file) => format!("{}.{table}", as_written(&file.name)),
            None => table,
        };
        Named { name, choice }
    };
    all.into_iter().map(in_question).collect()
}

/// The names of a table's columns, or what is wrong with a view.
pub fn columns_of(table: &Named, files: &[Rc<Asked>]) -> Done<String> {
    match open_in(files, &table.choice, &unwatched()) {
        Ok(ready) => {
            let names: Vec<String> = ready.columns.iter().map(|column| as_written(&column.name)).collect();
            Ok(names.join(", "))
        }
        Err(fault) => reason_of(fault),
    }
}
