//! Answers questions about the tables of files. This is the way into the engine.

use super::formulas::plan_formulas;
use super::likeness::{is_same, names_like};
use super::mistake::{Mistake, Understood, Wrong};
use super::plan::{Around, Plan, Question, Told, Watch};
use super::queries::read_question;
use super::query::{plan_query, renamed};
use crate::data::blocks::Reading;
use crate::data::piece::{Piece, Rows};
use crate::data::table::{Column, Source, Table, View};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::say;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// A file with a name for questions, as in `shop.orders`. It is needed where two files have a table of the same name.
pub struct Asked {
    /// The name.
    pub name: String,
    /// The tables and the views that it has.
    pub source: Arc<Source>,
    /// The file.
    pub file: Reading,
}

/// An answer. The files are read when its rows are.
pub struct Answer {
    /// Its columns.
    pub columns: Vec<Column>,
    /// Its rows.
    pub rows: Rows,
}

/// Understands a question.
pub fn answer_to(question: &str, files: &[Rc<Asked>], watch: &Watch) -> Understood<Answer> {
    let Plan { columns, prepare, .. } = plan_text(question, files.to_vec(), watch)?;
    let all: Vec<usize> = (0..columns.len()).collect();
    Ok(Answer {
        rows: prepare(&all)?()?,
        columns: columns_of(&columns),
    })
}

fn columns_of(columns: &[Told]) -> Vec<Column> {
    columns.iter().map(|told| told.column.clone()).collect()
}

/// A view of a file as if it were a table. Its question is answered whenever its rows are read.
pub struct Viewed {
    /// Its columns.
    pub columns: Vec<Column>,
    plan: Plan,
}

impl Viewed {
    /// Understands a view.
    pub fn new(view: &View, file: &Rc<Asked>, watch: &Watch) -> Done<Self> {
        let plan = plan_view(view, file, watch).map_err(Fault::from)?;
        Ok(Self {
            columns: columns_of(&plan.columns),
            plan,
        })
    }

    /// Its rows, each with the values of these columns.
    pub fn rows(&self, columns: &[usize]) -> Done<Rows> {
        (self.plan.prepare)(columns).map_err(Fault::from)?()
    }
}

fn plan_text(text: &str, files: Vec<Rc<Asked>>, watch: &Watch) -> Understood<Plan> {
    let around = Around {
        question: question_of(files, watch),
        named: Rc::new(HashMap::new()),
        outer: None,
    };
    plan_query(&read_question(text)?, &around)
}

fn question_of(files: Vec<Rc<Asked>>, watch: &Watch) -> Rc<Question> {
    Rc::new(Question {
        has_long_numbers: files
            .iter()
            .any(|file| file.source.tables.iter().any(|table| !table.has_sql_numbers)),
        files,
        watch: Rc::clone(watch),
    })
}

/// A table or a view of a file.
#[derive(Clone, Copy)]
enum Named<'a> {
    Table(&'a Table),
    View(&'a View),
}

impl Named<'_> {
    fn name(&self) -> &str {
        match self {
            Self::Table(table) => &table.name,
            Self::View(view) => view.name(),
        }
    }
}

impl Question {
    /// The table or the view with this name.
    pub fn plan_of(&self, at: usize, name: &str, file: Option<&str>) -> Understood<Plan> {
        let is_alone = self.files.len() == 1;
        let wanted = self
            .files
            .iter()
            .filter(|from| file.is_none_or(|file| is_same(&from.name, file) || (is_alone && is_same(file, "main"))));
        let all: Vec<(&Rc<Asked>, Named<'_>)> = wanted
            .flat_map(|from| {
                let tables = from.source.tables.iter().map(Named::Table);
                tables
                    .chain(from.source.views.iter().map(Named::View))
                    .map(move |one| (from, one))
            })
            .collect();
        let mut found: Vec<_> = all.iter().filter(|(_, one)| one.name() == name).collect();
        if found.is_empty() {
            found = all.iter().filter(|(_, one)| is_same(one.name(), name)).collect();
        }
        match found[..] {
            [(from, Named::Table(table))] => return Ok(plan_table(table, from, &self.watch)),
            [(from, Named::View(view))] => return plan_view(view, from, &self.watch),
            [] => {}
            [(from, _), ..] => {
                return Err(Mistake::new(
                    at,
                    say!(
                        "More than one file has “{name}”. Say which one is meant, as in {example}",
                        name = name,
                        example = format!("{}.{name}", from.name)
                    ),
                )
                .into());
            }
        }
        let words = if !all.is_empty() {
            let names: Vec<&str> = all.iter().map(|(_, one)| one.name()).collect();
            say!(
                "There is no table “{name}”. There are {names}",
                n = names.len(),
                name = name,
                names = names_like(name, &names)
            )
        } else if let Some(file) = file {
            let names: Vec<&str> = self.files.iter().map(|from| &*from.name).collect();
            say!(
                "There is no file “{file}” here. There are {names}",
                n = names.len(),
                file = file,
                names = names.join(", ")
            )
        } else {
            say!("There is no table “{name}”, as the file has none", name = name)
        };
        Err(Mistake::new(at, words).into())
    }
}

fn plan_table(table: &Table, file: &Rc<Asked>, watch: &Watch) -> Plan {
    let columns = table.columns.iter().map(|column| Told {
        column: column.clone(),
        is_collated: false,
    });
    let (held, file, watch) = (Arc::clone(&table.held), Rc::clone(file), Rc::clone(watch));
    Plan {
        columns: columns.collect(),
        has_rowid: table.has_rowid,
        borrowed: [].into(),
        prepare: Rc::new(move |needed| {
            let (held, file, watch, needed) = (Arc::clone(&held), Rc::clone(&file), Rc::clone(&watch), needed.to_vec());
            Ok(Rc::new(move || {
                let (mut rows, watch) = (held.rows(&file.file, &needed)?, Rc::clone(&watch));
                Ok(Box::new(move || {
                    let piece = rows.next()?;
                    watch(piece.as_ref().map_or(0, Piece::len))?;
                    Ok(piece)
                }))
            }))
        }),
    }
}

/// Has a view answered by the question that the file has for it, and a table by its formulas.
fn plan_view(view: &View, file: &Rc<Asked>, watch: &Watch) -> Understood<Plan> {
    let plan = match view {
        View::Formulated { name, columns, held } => plan_formulas(
            name,
            columns,
            plan_table(held, file, watch),
            &question_of(Vec::new(), watch),
        ),
        View::Asked {
            name,
            question,
            columns,
        } => {
            // It can't ask itself.
            let others = file
                .source
                .views
                .iter()
                .filter(|other| other.name() != name)
                .cloned()
                .collect();
            let others = Asked {
                name: file.name.clone(),
                source: Arc::new(Source {
                    views: others,
                    ..Source::clone(&file.source)
                }),
                file: file.file.clone(),
            };
            plan_text(question, vec![Rc::new(others)], watch).and_then(|plan| {
                Ok(Plan {
                    columns: renamed(&plan.columns, 0, name, columns.as_deref())?,
                    ..plan
                })
            })
        }
    };
    plan.map_err(|wrong| match wrong {
        Wrong::Mistake(mistake) => Fault::said(say!(
            "The view “{name}” can't be read. {reason}",
            name = view.name(),
            reason = mistake.words
        ))
        .into(),
        fault @ Wrong::Fault(_) => fault,
    })
}
