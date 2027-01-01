//! The columns of an answer: those that SELECT says, and what GROUP BY and ORDER BY mean by their names and numbers.

use super::compile::compile;
use super::likeness::is_same;
use super::mistake::{Mistake, Read, Understood};
use super::names::{Found, column_at, find_in, reading};
use super::order::{Sorting, Term};
use super::plan::{Compiled, Context, Scope};
use super::syntax::{Expression, Kind, Order, Result};
use crate::data::values::Cell;
use glint_plugin::say;
use std::rc::Rc;

/// A column of an answer.
pub struct Output {
    /// Its name, if that isn't the one of the column that it is.
    pub name: Option<String>,
    /// What it is worked out of, if it has a name that other parts of the query can use.
    pub named: Option<Rc<Expression>>,
    /// The name of the column of a table, if * stands for it.
    column: Option<String>,
    of: Of,
}

/// What it is worked out of.
enum Of {
    Expression(Rc<Expression>),
    /// A column by its name alone, which can stand for two.
    Column(Found),
    /// A column of just this table.
    Own(Found),
}

impl Output {
    /// Makes it ready.
    pub fn compile(&self, context: &Context) -> Understood<Compiled> {
        match &self.of {
            Of::Expression(value) => compile(value, context),
            Of::Column(found) => reading(found)(context),
            Of::Own(found) => Ok(column_at(&found.place, found.column, context)),
        }
    }
}

/// The columns that SELECT says.
pub fn outputs_of(results: &[Result], scope: &Scope) -> Read<Vec<Output>> {
    let mut outputs = Vec::new();
    for result in results {
        match result {
            Result::All { at, table } => add_columns(*at, table.as_deref(), scope, &mut outputs)?,
            Result::One { value, name, is_named } => outputs.push(Output {
                name: (*is_named || !matches!(value.kind, Kind::Column(_))).then(|| name.clone()),
                named: is_named.then(|| Rc::clone(value)),
                column: None,
                of: Of::Expression(Rc::clone(value)),
            }),
        }
    }
    Ok(outputs)
}

/// The columns that * stands for, or `orders.*`.
fn add_columns(at: usize, table: Option<&str>, scope: &Scope, outputs: &mut Vec<Output>) -> Read {
    let places = scope.places.borrow();
    let mut is_there = false;
    for place in places
        .iter()
        .filter(|place| table.is_none_or(|table| is_same(&place.name, table)))
    {
        is_there = true;
        for (column, told) in place.plan.columns.iter().enumerate() {
            let found = Found {
                place: Rc::clone(place),
                column,
            };
            if table.is_none() && place.doubles.borrow().contains(&column) {
                continue;
            }
            outputs.push(Output {
                name: None,
                named: None,
                column: Some(told.column.name.clone()),
                of: if table.is_some() {
                    Of::Own(found)
                } else {
                    Of::Column(found)
                },
            });
        }
    }
    if is_there {
        return Ok(());
    }
    let words = table.map_or_else(
        || say!("* stands for the columns of a table, and FROM names none"),
        |table| say!("FROM names no “{table}”", table = table),
    );
    Err(Mistake::new(at, words))
}

/// What a part of GROUP BY groups by. A number means the column that has it.
pub fn compile_key(key: &Expression, outputs: &[Output], context: &Context) -> Understood<Compiled> {
    match place_of(key, outputs.len())?.and_then(|place| outputs.get(place)) {
        Some(output) => output.compile(context),
        None => compile(key, context),
    }
}

/// The column that a number means: 1 is the first.
pub fn place_of(expression: &Expression, count: usize) -> Read<Option<usize>> {
    let Kind::Value {
        value: Cell::Whole(number),
        ..
    } = &expression.kind
    else {
        return Ok(None);
    };
    let place = usize::try_from(*number)
        .ok()
        .and_then(|number| number.checked_sub(1))
        .filter(|place| *place < count);
    place.map(Some).ok_or_else(|| {
        Mistake::new(
            expression.at,
            say!(
                "{number} means the column with this number, and there are {n}",
                number = number.to_string(),
                n = count
            ),
        )
    })
}

/// What a query makes of each row: the columns that are wanted, and behind them what its order needs besides. The order is that
/// of such rows.
pub fn values_of(
    outputs: &[Output],
    wanted: &[usize],
    orders: &[Order],
    context: &Context,
) -> Understood<(Vec<Compiled>, Option<Sorting>)> {
    let mut places = wanted.to_vec();
    let made = wanted
        .iter()
        .filter_map(|output| outputs.get(*output))
        .map(|output| output.compile(context));
    let mut values = made.collect::<Understood<Vec<_>>>()?;
    // Those that aren't columns stand behind all that are, however many of these come here still.
    let mut extras = Vec::new();
    let mut terms: Vec<(Term, bool)> = Vec::new();
    for order in orders {
        let (value, collation) = match &order.value.kind {
            Kind::Collate(of, collation) => (&**of, Some(*collation)),
            _ => (&order.value, None),
        };
        let Some(output) = output_meant(value, outputs, &context.scope)? else {
            let compiled = compile(&order.value, context)?;
            terms.push((Term::new(order, extras.len(), collation.or(compiled.collation)), true));
            extras.push(compiled);
            continue;
        };
        let known = places.iter().position(|place| *place == output);
        let place = match (known, outputs.get(output)) {
            (Some(place), _) => place,
            (None, Some(output_of)) => {
                places.push(output);
                values.push(output_of.compile(context)?);
                values.len() - 1
            }
            (None, None) => continue,
        };
        let own = values.get(place).and_then(|value| value.collation);
        terms.push((Term::new(order, place, collation.or(own)), false));
    }
    let count = values.len();
    values.append(&mut extras);
    let terms = terms.into_iter().map(|(term, is_extra)| Term {
        place: term.place + if is_extra { count } else { 0 },
        ..term
    });
    let sorting = (!orders.is_empty()).then(|| Sorting(terms.collect()));
    Ok((values, sorting))
}

/// The column that ORDER BY means by a number or a name, if it isn't simply one of a table.
fn output_meant(value: &Expression, outputs: &[Output], scope: &Scope) -> Read<Option<usize>> {
    let place = place_of(value, outputs.len())?;
    let Kind::Column(column) = &value.kind else {
        return Ok(place);
    };
    if column.table.is_some() {
        return Ok(None);
    }
    let is_called = |name: &Option<String>| name.as_ref().is_some_and(|name| is_same(name, &column.name));
    let named = outputs
        .iter()
        .position(|output| output.named.is_some() && is_called(&output.name));
    // Of several tables' columns with this name, it is the first that * stands for.
    if named.is_some() || find_in(scope, column).len() < 2 {
        return Ok(named);
    }
    Ok(outputs.iter().position(|output| is_called(&output.column)))
}
