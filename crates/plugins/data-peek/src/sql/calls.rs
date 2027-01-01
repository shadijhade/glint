//! Functions in expressions: those that give a value for others, and those that say something about all rows of a group.

use super::aggregates::aggregate_by;
use super::compile::compile;
use super::functions::{function_like, scalar_by};
use super::gathers::Gathering;
use super::mistake::{Mistake, Understood};
use super::names::borrow;
use super::order::{Sorting, Term};
use super::plan::{Compiled, Context};
use super::scalar::ANY;
use super::syntax::{Call, Expression};
use crate::data::table::Collation;
use crate::data::values::Cell;
use glint_plugin::fault::Done;
use glint_plugin::say;
use std::rc::Rc;

/// Makes a function of one in the question.
pub fn compile_call(at: usize, call: &Call, context: &Context) -> Understood<Compiled> {
    let scalar = scalar_by(&call.name);
    // With several values, min() and max() compare these.
    if aggregate_by(&call.name).is_some() && (call.values.len() < 2 || scalar.is_none()) {
        return Ok(match owner_of(call, context)? {
            None => compile_aggregate(at, call, context)?,
            Some(owner) => borrow(&compile_aggregate(at, call, &owner)?, &owner, context),
        });
    }
    let Some(scalar) = scalar else {
        return Err(unknown_function(at, &call.name).into());
    };
    if call.is_star || call.is_distinct || !call.order.is_empty() || call.only.is_some() {
        return Err(Mistake::new(
            at,
            say!(
                "*, DISTINCT, ORDER BY and FILTER stand only in functions such as {example}",
                example = "count()"
            ),
        )
        .into());
    }
    check_number(at, call, scalar.least, scalar.most)?;
    let compiled = all_of(&call.values, context)?;
    let collation = collation_of(&compiled);
    let runs: Vec<_> = compiled.iter().map(|value| value.run.clone()).collect();
    Ok(Compiled::working(
        move |row| {
            let values = runs.iter().map(|run| run.value(row)).collect::<Done<Vec<Cell>>>()?;
            scalar.run(&values, collation)
        },
        &compiled,
    ))
}

fn all_of(values: &[Expression], context: &Context) -> Understood<Vec<Compiled>> {
    values.iter().map(|value| compile(value, context)).collect()
}

fn unknown_function(at: usize, name: &str) -> Mistake {
    let words = match function_like(name) {
        Some(like) => say!(
            "There is no function “{name}”. Is “{like}” meant?",
            name = name,
            like = like
        ),
        None => say!("There is no function “{name}”", name = name),
    };
    Mistake::new(at, words)
}

/// The order of values is the one that the first column among them has.
fn collation_of(compiled: &[Compiled]) -> Collation {
    compiled.iter().find_map(|value| value.collation).unwrap_or_default()
}

fn check_number(at: usize, call: &Call, least: usize, most: usize) -> Understood {
    let count = call.values.len();
    if (least..=most).contains(&count) {
        return Ok(());
    }
    let name = format!("{}()", call.name);
    let words = if least == most {
        say!("{name} takes {n} values", name = name, n = least)
    } else if most == ANY {
        say!("{name} takes {n} values or more", name = name, n = least)
    } else {
        say!(
            "{name} takes {least} to {most} values",
            name = name,
            least = least,
            most = most
        )
    };
    Err(Mistake::new(at, words).into())
}

/// The query around this one whose rows an aggregate function gathers, if it isn't this one. In
/// `SELECT (SELECT max(o.total)) FROM orders o` that is the outer one: the function reads nothing else.
fn owner_of(call: &Call, context: &Context) -> Understood<Option<Rc<Context>>> {
    let Some(outer) = &context.around.outer else {
        return Ok(None);
    };
    let reading = Context::new(&context.around, &context.scope);
    for value in call.parts() {
        compile(value, &reading)?;
    }
    let borrowed = reading.noted.borrowed.borrow();
    if !reading.noted.uses.borrow().is_empty() || borrowed.is_empty() {
        return Ok(None);
    }
    let mut owner = Rc::clone(outer);
    while let Some(around) = owner
        .around
        .outer
        .clone()
        .filter(|_| !borrowed.iter().any(|one| one.is_from(&owner.scope)))
    {
        owner = around;
    }
    Ok(Some(owner).filter(|owner| owner.gathers.is_some()))
}

/// A function of all rows of a group. What it gives stands behind the values of the group's row.
fn compile_aggregate(at: usize, call: &Call, context: &Context) -> Understood<Compiled> {
    let name = &call.name;
    let (Some(gathers), Some(aggregate)) = (&context.gathers, aggregate_by(name)) else {
        return Err(Mistake::new(
            at,
            say!(
                "{name} can't stand here. It is known only in SELECT, HAVING and ORDER BY",
                name = format!("{name}()")
            ),
        )
        .into());
    };
    if call.is_star && aggregate.name != "count" {
        return Err(Mistake::new(at, say!("Only {name} takes a *", name = "count()")).into());
    }
    if !call.is_star {
        check_number(at, call, aggregate.least, aggregate.most)?;
    }
    let known = gathers
        .calls
        .borrow()
        .iter()
        .find(|other| other.text == call.text)
        .map(|other| other.result.clone());
    if let Some(known) = known {
        return Ok(known);
    }
    let mut values = all_of(&call.values, &gathers.context)?;
    let count = values.len();
    let collation = collation_of(&values);
    let mut terms = Vec::new();
    for order in &call.order {
        let value = compile(&order.value, &gathers.context)?;
        terms.push(Term::new(order, values.len(), value.collation));
        values.push(value);
    }
    let only = call
        .only
        .as_ref()
        .map(|only| compile(only, &gathers.context))
        .transpose()?;
    let index = gathers.calls.borrow().len();
    let scope = Rc::clone(&context.scope);
    let parts = values.get(..count).unwrap_or_default();
    let result = Compiled::working(
        move |row| Ok(row.get(scope.width.get() + index).cloned().unwrap_or_default()),
        parts,
    );
    gathers.calls.borrow_mut().push(Rc::new(Gathering {
        text: call.text.clone(),
        result: result.clone(),
        values,
        count,
        only,
        aggregate,
        collation,
        sorting: (!terms.is_empty()).then(|| Sorting(terms.into())),
        is_distinct: call.is_distinct,
    }));
    Ok(result)
}
