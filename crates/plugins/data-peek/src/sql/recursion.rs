//! WITH RECURSIVE: a query that reads its own answer, such as all folders below a folder.

use super::held::Heap;
use super::index::Once;
use super::likeness::is_same;
use super::mistake::{Mistake, Understood};
use super::order::{ended, is_first, plan_limits};
use super::plan::{Answers, Around, Borrowed, Plan, Question, later};
use super::query::{check_width, plan_query, renamed, with_names};
use super::select::plan_select;
use super::syntax::{Limit, Order, Origin, Query, Reads, Select, Union, With};
use crate::data::memory::Memory;
use crate::data::piece::{Piece, Rows};
use crate::data::table::Collation;
use crate::data::values::Cell;
use glint_plugin::say;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Whether one of the query's SELECTs reads the table that is called so.
#[must_use]
pub fn refers_to(query: &Query, name: &str) -> bool {
    std::iter::once(&query.first)
        .chain(query.more.iter().map(|(_, select)| select))
        .any(|select| reads(select.from.as_ref(), name))
}

fn reads(from: Option<&Origin>, name: &str) -> bool {
    match from.map(|from| &from.kind) {
        Some(Reads::Join(join)) => reads(Some(&join.left), name) || reads(Some(&join.right), name),
        Some(Reads::Table {
            file: None, name: own, ..
        }) => is_same(own, name),
        _ => false,
    }
}

/// The rows that came last, and how many steps there were. All that is worked out of them is new with each step.
#[derive(Default)]
struct Step {
    last: RefCell<Rc<[Piece]>>,
    number: std::cell::Cell<i64>,
}

/// Understands such a query. It begins with the SELECTs that don't read its answer. Then the others get the rows that came last,
/// and give the next ones, until there are none.
pub fn plan_recursive(named: &With, outside: &Around) -> Understood<Plan> {
    let around = with_names(&named.query, outside)?;
    let (begin, again, is_once) = parts_of(named)?;
    let start = plan_query(&begin, &around)?;
    let columns = renamed(&start.columns, named.at, &named.name, named.columns.as_deref())?;

    let step = Rc::new(Step::default());
    let own = Rc::clone(&step);
    let of_step = Borrowed {
        value: Rc::new(move || Ok(Cell::Whole(own.number.get()))),
        from: None,
    };
    let own = Rc::clone(&step);
    let itself = Plan {
        columns: Rc::clone(&columns),
        has_rowid: false,
        borrowed: Rc::from([of_step.clone()]),
        prepare: Rc::new(move |needed| {
            let (own, needed) = (Rc::clone(&own), needed.to_vec());
            Ok(Rc::new(move || {
                let (last, needed) = (Rc::clone(&own.last.borrow()), needed.clone());
                let mut next = 0;
                Ok(Box::new(move || {
                    let piece = last.get(next).cloned();
                    next += 1;
                    Ok(piece.map(|piece| piece.with_only(&needed)))
                }))
            }))
        }),
    };
    let mut all_named = HashMap::clone(&around.named);
    all_named.insert(named.name.to_lowercase(), itself);
    let inside = Around {
        named: Rc::new(all_named),
        ..around.clone()
    };
    let none: Rc<[Order]> = [].into();
    let mut plans = vec![start];
    for select in again {
        let plan = plan_select(&select, &none, &Limit::default(), &inside)?;
        check_width(select.at, &plan, columns.len())?;
        plans.push(plan);
    }
    let limits = plan_limits(&named.query.limit, &around)?;
    let borrowed = plans
        .iter()
        .flat_map(|plan| plan.borrowed.iter())
        .chain(&limits.borrowed);
    let borrowed = borrowed
        .filter(|one| !Rc::ptr_eq(&one.value, &of_step.value))
        .cloned()
        .collect();
    let collations: Option<Vec<Collation>> = is_once.then(|| {
        columns
            .iter()
            .map(|told| told.column.collation.unwrap_or_default())
            .collect()
    });
    let question = Rc::clone(&around.question);
    Ok(Plan {
        columns: Rc::clone(&columns),
        has_rowid: false,
        borrowed,
        prepare: Rc::new(move |needed| {
            let all: Vec<usize> = (0..columns.len()).collect();
            let answers = plans
                .iter()
                .map(|plan| (plan.prepare)(&all))
                .collect::<Understood<Rc<[Answers]>>>()?;
            let (step, collations, limits) = (Rc::clone(&step), collations.clone(), limits.clone());
            let (needed, question) = (needed.to_vec(), Rc::clone(&question));
            Ok(Rc::new(move || {
                let rows = steps(
                    Rc::clone(&answers),
                    Rc::clone(&step),
                    collations.clone(),
                    Rc::clone(&question),
                );
                Ok(ended(rows, None, &limits, needed.clone(), &question))
            }))
        }),
    })
}

/// The rows of one step after another.
fn steps(answers: Rc<[Answers]>, step: Rc<Step>, collations: Option<Vec<Collation>>, question: Rc<Question>) -> Rows {
    later(move || {
        let of_all = Memory::new();
        let mut seen = Once::default();
        let (mut is_begun, mut next) = (false, 0);
        // What counts the rows that came last, until others have come.
        let mut held = None;
        Ok(Box::new(move || {
            loop {
                let piece = step.last.borrow().get(next).cloned();
                if let Some(piece) = piece.filter(|_| is_begun) {
                    next += 1;
                    return Ok(Some(piece));
                }
                question.pause()?;
                let some = if is_begun { answers.get(1..) } else { answers.get(..1) };
                let mut found = Vec::new();
                let mut heap = Heap::default();
                for answer in some.unwrap_or_default() {
                    let mut rows = answer()?;
                    while let Some(mut piece) = rows.next()? {
                        if let Some(collations) = &collations {
                            piece.keep(|row| is_first(&mut seen, row, collations, &of_all))?;
                        }
                        if !piece.is_empty() {
                            heap.add(piece.clone())?;
                            found.push(piece);
                        }
                    }
                }
                if found.is_empty() {
                    return Ok(None);
                }
                drop(held.replace(heap));
                *step.last.borrow_mut() = found.into();
                step.number.set(step.number.get() + 1);
                (is_begun, next) = (true, 0);
            }
        }))
    })
}

/// The SELECTs that a query begins with, those that read its own answer, and whether it leaves out what it had before.
fn parts_of(named: &With) -> Result<(Query, Vec<Rc<Select>>, bool), Mistake> {
    let query = &named.query;
    let is_again = |select: &Rc<Select>| reads(select.from.as_ref(), &named.name);
    let start = query
        .more
        .iter()
        .position(|(_, select)| is_again(select))
        .unwrap_or(query.more.len());
    let (before, again) = query.more.split_at(start);
    let goes_on = again
        .iter()
        .all(|(how, select)| matches!(how, Union::Once | Union::All) && is_again(select));
    if is_again(&query.first) || !goes_on {
        return Err(Mistake::new(
            named.at,
            say!(
                "“{name}” reads itself. It has to be a SELECT that begins, UNION ALL, and one that goes on",
                name = named.name.clone()
            ),
        ));
    }
    if let Some(order) = query.order.first() {
        return Err(Mistake::new(
            order.value.at,
            say!("A query that reads itself has no ORDER BY. Put it at the end of the question"),
        ));
    }
    let begin = Query {
        at: named.at,
        with: Vec::new(),
        first: Rc::clone(&query.first),
        more: before.to_vec(),
        order: [].into(),
        limit: Limit::default(),
    };
    let is_once = again.iter().any(|(how, _)| *how == Union::Once);
    Ok((
        begin,
        again.iter().map(|(_, select)| Rc::clone(select)).collect(),
        is_once,
    ))
}
