//! One SELECT: what it reads, which of its rows it wants, and what it makes of them.

use super::compile::compile;
use super::conditions::{Condition, Side, conditions_of, filter, passing, ready};
use super::from::{Joined, Tree, enter, plan_from};
use super::gathers::{Gathers, grouped};
use super::held::{Chains, Heap};
use super::mistake::{Mistake, Understood};
use super::order::{Sorting, distinct, ended, plan_limits};
use super::outputs::{compile_key, outputs_of, values_of};
use super::plan::{Answers, Around, Borrowed, Compiled, Context, Noted, Plan, Question, Scope, Told, later, places_in};
use super::syntax::{Limit, Order, Select};
use crate::data::piece::{PIECE, Piece, Rows, in_pieces};
use crate::data::values::Cell;
use glint_plugin::fault::Done;
use glint_plugin::say;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Understands a SELECT with the order and the limit of its query.
pub fn plan_select(select: &Rc<Select>, orders: &Rc<[Order]>, limit: &Limit, around: &Around) -> Understood<Plan> {
    let tree = select
        .from
        .as_ref()
        .map(|from| plan_from(from, around))
        .transpose()?
        .map(Rc::new);
    let whole = Parts::of(select, orders, tree.as_deref(), around, None)?;
    let limits = plan_limits(limit, around)?;
    let borrowed: Rc<[Borrowed]> = whole.borrowed.iter().chain(&limits.borrowed).cloned().collect();
    let columns = Rc::clone(&whole.columns);
    let is_repeated = !borrowed.is_empty();
    let has_leader = whole.gathers.calls.borrow().iter().any(|call| call.is_leading());
    let is_grouped = whole.is_grouped;
    let (select, orders, around) = (Rc::clone(select), Rc::clone(orders), around.clone());
    Ok(Plan {
        columns: Rc::clone(&columns),
        has_rowid: false,
        borrowed,
        prepare: Rc::new(move |needed| {
            // What nobody needs isn't read or worked out. DISTINCT needs all columns, and so do min() and max().
            let is_whole = select.is_distinct || has_leader;
            let wanted: Vec<usize> = if is_whole {
                (0..columns.len()).collect()
            } else {
                needed.to_vec()
            };
            let parts = Parts::of(&select, &orders, tree.as_deref(), &around, Some(&wanted))?;
            let source = source_of(&parts, is_repeated, &around.question)?;
            let known = places_in(&wanted);
            let places: Vec<usize> = needed.iter().filter_map(|column| known.get(column).copied()).collect();
            let collations: Option<Vec<_>> = select.is_distinct.then(|| {
                columns
                    .iter()
                    .map(|told| told.column.collation.unwrap_or_default())
                    .collect()
            });
            let (limits, question) = (limits.clone(), Rc::clone(&around.question));
            Ok(Rc::new(move || {
                // Whether it makes groups doesn't depend on which of its columns are needed.
                let mut rows = source()?;
                if is_grouped {
                    rows = grouped(rows, parts.keys.clone(), &parts.gathers, &question);
                }
                let mut made = worked(
                    rows,
                    Rc::clone(&parts.after.noted),
                    parts.having.clone(),
                    Rc::clone(&parts.values),
                );
                if let Some(collations) = &collations {
                    made = distinct(made, collations.clone());
                }
                Ok(ended(made, parts.sorting.clone(), &limits, places.clone(), &question))
            }))
        }),
    })
}

/// A SELECT whose expressions are ready.
struct Parts {
    columns: Rc<[Told]>,
    borrowed: Vec<Borrowed>,
    is_grouped: bool,
    scope: Rc<Scope>,
    joined: Option<Joined>,
    only: Vec<Condition>,
    keys: Vec<Compiled>,
    gathers: Rc<Gathers>,
    /// What HAVING and the values refer to: a row, or one that stands for a group.
    after: Context,
    having: Option<Compiled>,
    values: Rc<[Compiled]>,
    sorting: Option<Sorting>,
}

impl Parts {
    fn of(
        select: &Select,
        orders: &[Order],
        tree: Option<&Tree>,
        around: &Around,
        wanted: Option<&[usize]>,
    ) -> Understood<Self> {
        let scope = Rc::new(Scope::default());
        let joined = tree.map(|tree| enter(tree, around, &scope)).transpose()?;
        let outputs = outputs_of(&select.results, &scope)?;
        let named = outputs
            .iter()
            .filter_map(|output| Some((output.name.as_ref()?.to_lowercase(), Rc::clone(output.named.as_ref()?))));
        let results = Rc::new(named.filter(|(name, _)| !name.is_empty()).collect::<HashMap<_, _>>());

        let only = conditions_of(select.only.as_ref(), around, &scope, Some(&results))?;
        let gathers = Rc::new(Gathers {
            context: Context::new(around, &scope),
            calls: RefCell::default(),
        });
        let of_keys = Context {
            results: Some(Rc::clone(&results)),
            ..gathers.context.clone()
        };
        let keys = select
            .group
            .iter()
            .map(|key| compile_key(key, &outputs, &of_keys))
            .collect::<Understood<Vec<_>>>()?;
        let after = Context {
            results: Some(results),
            gathers: Some(Rc::clone(&gathers)),
            ..Context::new(around, &scope)
        };
        let all: Vec<usize> = (0..outputs.len()).collect();
        let (values, sorting) = values_of(&outputs, wanted.unwrap_or(&all), orders, &after)?;
        // Of all min() and max(), those in here are the last ones.
        let having = select
            .having
            .as_ref()
            .map(|having| compile(having, &after))
            .transpose()?;
        let is_grouped = !keys.is_empty() || !gathers.calls.borrow().is_empty();
        if let Some(having) = select.having.as_ref().filter(|_| !is_grouped) {
            return Err(Mistake::new(
                having.at,
                say!(
                    "HAVING needs a GROUP BY or a function such as {example}",
                    example = "count()"
                ),
            )
            .into());
        }
        let columns = values.iter().zip(&outputs).map(|(value, output)| {
            let name = output
                .name
                .clone()
                .or_else(|| value.name.as_ref().map(ToString::to_string));
            value.told(name.unwrap_or_default())
        });
        let mut borrowed = Vec::new();
        let noted = only
            .iter()
            .map(|condition| &condition.noted)
            .chain([&gathers.context.noted, &after.noted]);
        noted.for_each(|noted| borrowed.extend(noted.borrowed.borrow().iter().cloned()));
        if let Some(joined) = &joined {
            joined
                .places
                .iter()
                .for_each(|place| borrowed.extend(place.plan.borrowed.iter().cloned()));
            joined.each_condition(&mut |condition| borrowed.extend(condition.noted.borrowed.borrow().iter().cloned()));
        }
        Ok(Self {
            columns: columns.collect(),
            borrowed,
            is_grouped,
            scope,
            joined,
            only,
            keys,
            gathers,
            after,
            having,
            values: values.into(),
            sorting,
        })
    }
}

/// What gives the rows of FROM for which WHERE holds. Without FROM, that is one row with nothing in it.
fn source_of(parts: &Parts, is_repeated: bool, question: &Rc<Question>) -> Understood<Answers> {
    let only = parts.only.clone();
    let Some(joined) = &parts.joined else {
        return Ok(Rc::new(move || {
            Ok(passing(in_pieces(Piece::of(0, 1, Vec::new())), only.clone()))
        }));
    };
    if !is_repeated || !joined.is_steady() {
        return joined.rows(only, &parts.scope, question);
    }
    let (steady, others): (Vec<_>, Vec<_>) = only.into_iter().partition(Condition::is_steady);
    let rows = joined.rows(steady, &parts.scope, question)?;
    Ok(keeping(rows, others, question))
}

/// Rows that are held for all answers of a query, with what finds them if there is something.
type Kept = Rc<(Heap, Option<Chains>)>;

/// The rows for a query that is answered for one row after another of the query around it. They are read only once. An equality
/// with something of the row around finds them by a key.
fn keeping(rows: Answers, only: Vec<Condition>, question: &Rc<Question>) -> Answers {
    let has_none = |noted: &Rc<Noted>| (noted.uses.borrow().is_empty(), noted.borrowed.borrow().is_empty());
    let mut keys = Vec::new();
    for [one, other] in only.iter().filter_map(|condition| condition.sides.as_ref()) {
        let (own, around) = if has_none(&one.noted).0 {
            (other, one)
        } else {
            (one, other)
        };
        if has_none(&own.noted).1 && has_none(&around.noted).0 {
            keys.push((own.clone(), around.clone()));
        }
    }
    let keys = Rc::new(keys);
    let held: Rc<RefCell<Option<Kept>>> = Rc::default();
    let question = Rc::clone(question);
    Rc::new(move || {
        let (rows, keys, held, only, question) = (
            Rc::clone(&rows),
            Rc::clone(&keys),
            Rc::clone(&held),
            only.clone(),
            Rc::clone(&question),
        );
        Ok(later(move || {
            let known = held.borrow().clone();
            let known = known.map_or_else(|| hold(&rows, &keys), Ok)?;
            *held.borrow_mut() = Some(Rc::clone(&known));
            ready(&only)?;
            let around = keys
                .iter()
                .map(|(_, around)| around.value(&[]))
                .collect::<Done<Vec<_>>>()?;
            let mut next = match &known.1 {
                Some(chains) => chains.first(&around),
                None => (!known.0.is_empty()).then_some(0),
            };
            Ok(Box::new(move || {
                let (heap, chains) = &*known;
                let Some(first) = next else { return Ok(None) };
                let mut found = Piece::new(heap.row(first).len());
                while let Some(number) = next.filter(|_| found.len() < PIECE) {
                    found.push(heap.row(number).iter().cloned());
                    next = match chains {
                        Some(chains) => chains.next(number),
                        None => Some(number + 1).filter(|next| *next < heap.len()),
                    };
                }
                if next.is_some() {
                    question.pause()?;
                }
                filter(&mut found, &only)?;
                Ok(Some(found))
            }))
        }))
    })
}

/// Reads rows, and finds them by the first ones of these sides if there are any.
fn hold(rows: &Answers, keys: &[(Side, Side)]) -> Done<Kept> {
    let mut heap = Heap::default();
    let mut rows = rows()?;
    while let Some(piece) = rows.next()? {
        heap.add(piece)?;
    }
    let key_of = |number: usize, key: &mut Vec<Cell>| {
        keys.iter().try_for_each(|(own, _)| {
            key.push(own.value(heap.row(number))?);
            Ok(())
        })
    };
    let chains = if keys.is_empty() {
        None
    } else {
        Some(Chains::new(heap.len(), keys.len(), key_of)?)
    };
    Ok(Rc::new((heap, chains)))
}

/// What a query makes of each row or group.
#[must_use]
pub fn worked(mut rows: Rows, noted: Rc<Noted>, having: Option<Compiled>, values: Rc<[Compiled]>) -> Rows {
    let mut is_ready = false;
    Box::new(move || {
        if !std::mem::replace(&mut is_ready, true) {
            noted.ready()?;
        }
        while let Some(piece) = rows.next()? {
            let mut made = Piece::with_room(values.len(), piece.len());
            for row in piece.rows() {
                noted.answer(row)?;
                if having
                    .as_ref()
                    .map_or(Ok(Some(true)), |having| having.run.is_true(row))?
                    == Some(true)
                {
                    made.try_push(values.iter().map(|value| value.run.value(row)))?;
                }
            }
            if !made.is_empty() {
                return Ok(Some(made));
            }
        }
        Ok(None)
    })
}
