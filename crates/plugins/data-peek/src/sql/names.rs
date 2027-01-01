//! Finds out what the names in a question mean.

use super::compile::compile;
use super::likeness::{is_same, names_like};
use super::mistake::{Mistake, Understood};
use super::numbers::is_numeric;
use super::plan::{Borrowed, Compiled, Context, Place, Reads, Run, Scope, Told, is_among};
use super::syntax::Named;
use crate::data::table::{Affinity, Collation, Column};
use crate::data::values::Cell;
use glint_plugin::fault::Done;
use glint_plugin::say;
use std::rc::Rc;

/// What the number is called that `SQLite` gives each row of a table. It is a column that only its name finds.
const ROWID_NAMES: [&str; 3] = ["rowid", "oid", "_rowid_"];

/// The column that a name means: in this query, or in one around it.
pub fn column_named(at: usize, column: &Named, context: &Context) -> Understood<Compiled> {
    if let Some(found) = column_here(at, column, context)? {
        return Ok(found);
    }
    let mut level = context.around.outer.as_ref();
    while let Some(around) = level {
        if let Some(found) = column_here(at, column, around)? {
            return Ok(borrow(&found, around, context));
        }
        level = around.around.outer.as_ref();
    }
    Err(unknown_column(at, column, &context.scope).into())
}

/// Takes something of the row that a query around this one is at.
#[must_use]
pub fn borrow(found: &Compiled, level: &Context, context: &Context) -> Compiled {
    let (scope, run) = (Rc::clone(&level.scope), found.run.clone());
    let value: Rc<dyn Fn() -> Done<Cell>> = Rc::new(move || scope.at(|row| run.value(row)));
    context.noted.borrowed.borrow_mut().push(Borrowed {
        value: Rc::clone(&value),
        from: Some(Rc::clone(&level.scope)),
    });
    Compiled {
        run: Run::Work(Rc::new(move |_| value())),
        ..found.clone()
    }
}

/// The column in the tables of one query, or in its answer if this part of the query can use that.
fn column_here(at: usize, column: &Named, context: &Context) -> Understood<Option<Compiled>> {
    let name = if column.table.is_none() {
        column.name.to_lowercase()
    } else {
        String::new()
    };
    let formula = context.scope.formulas.borrow().get(&name).cloned();
    if let Some(formula) = formula {
        return formula(context).map(Some);
    }
    let found = find_in(&context.scope, column);
    match &found[..] {
        [] => {}
        [found] if column.table.is_none() => return reading(found)(context).map(Some),
        [found] => return Ok(Some(column_at(&found.place, found.column, context))),
        [found, ..] => return Err(several_columns(at, &column.name, &found.place).into()),
    }
    let result = context.results.as_ref().and_then(|results| results.get(&name)).cloned();
    let Some(result) = result else { return Ok(None) };
    let without = Context {
        results: None,
        ..context.clone()
    };
    compile(&result, &without).map(Some)
}

/// A column of one of the query's tables. From here on, the query reads it.
#[must_use]
pub fn column_at(place: &Rc<Place>, column: usize, context: &Context) -> Compiled {
    let Context {
        scope, noted, around, ..
    } = context;
    if !is_among(place, &noted.uses.borrow()) {
        noted.uses.borrow_mut().push(Rc::clone(place));
    }
    let slot = place.slot_of(column, &scope.width);
    let rowid = || Told {
        column: Column {
            name: "rowid".into(),
            type_name: "integer".into(),
            affinity: Affinity::Integer,
            collation: None,
        },
        is_collated: false,
    };
    let Told { column, .. } = place.plan.columns.get(column).cloned().unwrap_or_else(rowid);
    let is_long =
        around.question.has_long_numbers && is_numeric(column.affinity) && column.affinity != Affinity::Boolean;
    Compiled {
        run: Run::Slot(slot),
        affinity: if is_long { Affinity::Long } else { column.affinity },
        collation: Some(column.collation.unwrap_or(Collation::Binary)),
        is_collated: false,
        name: Some(column.name.into()),
        type_name: column.type_name.into(),
    }
}

/// A column of a table.
#[derive(Clone)]
pub struct Found {
    /// The table.
    pub place: Rc<Place>,
    /// The number of the column.
    pub column: usize,
}

/// What reads a column that is named without its table, or that stands for *.
#[must_use]
pub fn reading(found: &Found) -> Reads {
    let either = found.place.eithers.borrow().get(&found.column).cloned();
    let Found { place, column } = found.clone();
    either.unwrap_or_else(|| Rc::new(move |context| Ok(column_at(&place, column, context))))
}

/// The columns that a name can mean.
#[must_use]
pub fn find_in(scope: &Scope, named: &Named) -> Vec<Found> {
    let places = scope.places.borrow();
    let wanted = places
        .iter()
        .filter(|place| named.table.as_ref().is_none_or(|table| is_same(&place.name, table)));
    let found = wanted.filter_map(|place| {
        let column = column_in(place, &named.name)?;
        let is_seen = named.table.is_some() || !place.hidden.borrow().contains(&column);
        is_seen.then(|| Found {
            place: Rc::clone(place),
            column,
        })
    });
    found.collect()
}

/// The number of the column with this name. One that is written exactly like it goes first.
#[must_use]
pub fn column_in(place: &Place, name: &str) -> Option<usize> {
    let columns = &place.plan.columns;
    let exact = columns.iter().position(|told| told.column.name == name);
    let found = exact.or_else(|| columns.iter().position(|told| is_same(&told.column.name, name)));
    let is_rowid = || place.plan.has_rowid && ROWID_NAMES.iter().any(|own| is_same(own, name));
    found.or_else(|| is_rowid().then_some(columns.len()))
}

/// The mistake that a name can mean more than one column.
#[must_use]
pub fn several_columns(at: usize, name: &str, place: &Place) -> Mistake {
    Mistake::new(
        at,
        say!(
            "More than one table has “{name}”. Say which one is meant, as in {example}",
            name = name,
            example = format!("{}.{name}", place.name)
        ),
    )
}

fn unknown_column(at: usize, column: &Named, scope: &Scope) -> Mistake {
    let Named { table, name, is_quoted } = column;
    let places = scope.places.borrow();
    if places.is_empty() {
        return Mistake::new(
            at,
            say!(
                "There is no column “{name}”, as FROM names no table",
                name = name.clone()
            ),
        );
    }
    let in_table: Vec<&Rc<Place>> = places
        .iter()
        .filter(|place| table.as_ref().is_none_or(|table| is_same(&place.name, table)))
        .collect();
    if let Some(table) = table.as_ref().filter(|_| in_table.is_empty()) {
        let names: Vec<&str> = places.iter().map(|place| &*place.name).collect();
        return Mistake::new(
            at,
            say!(
                "FROM names no “{table}”, but {names}",
                table = table.clone(),
                names = names_like(table, &names)
            ),
        );
    }
    if *is_quoted {
        return Mistake::new(
            at,
            say!(
                "There is no column “{name}”. A text stands between single quotes: '{name}'",
                name = name.clone()
            ),
        );
    }
    let columns: Vec<&str> = in_table
        .iter()
        .flat_map(|place| place.plan.columns.iter().map(|told| &*told.column.name))
        .collect();
    Mistake::new(
        at,
        say!(
            "There is no column “{name}”. There are {names}",
            n = columns.len(),
            name = name.clone(),
            names = names_like(name, &columns)
        ),
    )
}
