//! FROM: which tables a query reads, and how they are joined.

use super::compile::compile;
use super::conditions::{Condition, conditions_of, equality, filter, passing, ready};
use super::join::{JoinSide, join};
use super::likeness::is_same;
use super::mistake::{Mistake, Understood};
use super::names::{Found, column_in, reading, several_columns};
use super::plan::{Answers, Around, Compiled, Context, Place, Plan, Question, Reads, Run, Scope, later};
use super::query::plan_query;
use super::syntax::{Expression, Given, Joins, Origin, Reads as Kind};
use crate::data::piece::{Piece, in_pieces};
use crate::data::values::Cell;
use glint_plugin::fault::Done;
use glint_plugin::say;
use std::rc::Rc;

/// The tables of FROM as they are joined, before a query says which of their columns it reads.
pub enum Tree {
    /// A table.
    Table {
        /// What it is called here.
        name: String,
        /// What it is.
        plan: Plan,
    },
    /// Two that are joined.
    Join {
        /// Where the join stands in the question.
        at: usize,
        /// Which rows it keeps that have no other.
        how: Joins,
        /// The two sides.
        sides: Box<[Self; 2]>,
        /// What stands behind ON.
        on: Option<Expression>,
        /// What stands behind USING.
        using: Vec<String>,
        /// Whether NATURAL stands before it.
        is_natural: bool,
    },
}

/// Understands the tables of FROM.
pub fn plan_from(from: &Origin, around: &Around) -> Understood<Tree> {
    Ok(match &from.kind {
        Kind::Query(query, alias) => Tree::Table {
            name: alias.clone().unwrap_or_default(),
            plan: plan_query(query, around)?,
        },
        Kind::Join(join) => Tree::Join {
            at: from.at,
            how: join.how,
            sides: Box::new([plan_from(&join.left, around)?, plan_from(&join.right, around)?]),
            on: join.on.clone(),
            using: join.using.clone(),
            is_natural: join.is_natural,
        },
        Kind::Table { file, name, alias } => {
            let named = if file.is_none() {
                around.named.get(&name.to_lowercase()).cloned()
            } else {
                None
            };
            Tree::Table {
                name: alias.as_ref().unwrap_or(name).clone(),
                plan: match named {
                    Some(named) => named,
                    None => around.question.plan_of(from.at, name, file.as_deref())?,
                },
            }
        }
        Kind::Values(rows) => Tree::Table {
            name: String::new(),
            plan: plan_values(rows, around)?,
        },
    })
}

/// Understands the rows of VALUES.
fn plan_values(rows: &[Given], around: &Around) -> Understood<Plan> {
    let context = Context::new(around, &Rc::new(Scope::default()));
    let width = rows.first().map_or(0, |row| row.values.len());
    let mut compiled: Vec<Vec<Compiled>> = Vec::with_capacity(rows.len());
    for row in rows {
        if row.values.len() != width {
            return Err(Mistake::new(
                row.at,
                say!(
                    "There are {n} values here, and {first} in the first brackets",
                    n = row.values.len(),
                    first = width
                ),
            )
            .into());
        }
        compiled.push(
            row.values
                .iter()
                .map(|value| compile(value, &context))
                .collect::<Understood<_>>()?,
        );
    }
    let first = compiled.first().into_iter().flatten().enumerate();
    let columns = first
        .map(|(place, value)| value.told(format!("column{}", place + 1)))
        .collect();
    let runs: Rc<[Vec<Run>]> = compiled
        .iter()
        .map(|row| row.iter().map(|value| value.run.clone()).collect())
        .collect();
    let borrowed = context.noted.borrowed.borrow().clone().into();
    Ok(Plan {
        columns,
        has_rowid: false,
        borrowed,
        prepare: Rc::new(move |needed| {
            let (runs, needed, noted) = (Rc::clone(&runs), needed.to_vec(), Rc::clone(&context.noted));
            Ok(Rc::new(move || {
                let (runs, needed, noted) = (Rc::clone(&runs), needed.clone(), Rc::clone(&noted));
                Ok(later(move || {
                    noted.ready()?;
                    noted.answer(&[])?;
                    let mut piece = Piece::new(needed.len());
                    for row in runs.iter() {
                        piece.try_push(
                            needed
                                .iter()
                                .map(|column| row.get(*column).map_or(Ok(Cell::Nothing), |run| run.value(&[]))),
                        )?;
                    }
                    Ok(in_pieces(piece))
                }))
            }))
        }),
    })
}

/// The tables of FROM in the scope of a query, with what joins them.
pub struct Joined {
    /// All of them.
    pub places: Vec<Rc<Place>>,
    /// How they are joined, unless it is a single table.
    join: Option<Box<Pair>>,
}

/// The two sides of a join, and what stands behind ON.
struct Pair {
    how: Joins,
    both: [Joined; 2],
    on: Vec<Condition>,
}

/// Puts the tables into a scope, so that expressions find their columns.
pub fn enter(tree: &Tree, around: &Around, scope: &Rc<Scope>) -> Understood<Joined> {
    let (at, how, sides, on, using, is_natural) = match tree {
        Tree::Table { name, plan } => {
            let place = Place::new(name, plan.clone());
            scope.places.borrow_mut().push(Rc::clone(&place));
            return Ok(Joined {
                places: vec![place],
                join: None,
            });
        }
        Tree::Join {
            at,
            how,
            sides,
            on,
            using,
            is_natural,
        } => (*at, *how, sides, on, using, *is_natural),
    };
    // What stands in brackets doesn't know the tables before them.
    let before = scope.places.take();
    let left = enter(&sides[0], around, scope)?;
    let right = enter(&sides[1], around, scope)?;
    let places: Vec<Rc<Place>> = left.places.iter().chain(&right.places).cloned().collect();
    let mut conditions = conditions_of(on.as_ref(), around, scope, None)?;
    if !conditions.iter().all(|condition| condition.is_within(&places)) {
        return Err(Mistake::new(at, say!("ON can use only the tables that it joins")).into());
    }
    let common = if is_natural {
        common_names(&left, &right, at)?
    } else {
        using.clone()
    };
    for name in &common {
        // A row that only the right side has shows the value of that side.
        let is_either = matches!(how, Joins::Right | Joins::Full);
        let (one, other) = (column_on(&left, name, at)?, column_on(&right, name, at)?);
        let [one, other] = make_one(&one, &other, is_either).map(|read| -> Understood<_> {
            let context = Context::new(around, scope);
            let compiled = read(&context)?;
            Ok((context, compiled))
        });
        conditions.push(equality(&one?, &other?));
        // Several tables in brackets can have a column with this name.
        for place in &right.places {
            if let Some(column) = column_in(place, name) {
                place.hidden.borrow_mut().insert(column);
            }
        }
    }
    let inside = scope.places.replace(before);
    scope.places.borrow_mut().extend(inside);
    Ok(Joined {
        places,
        join: Some(Box::new(Pair {
            how,
            both: [left, right],
            on: conditions,
        })),
    })
}

/// The names of columns that both sides have. One that a side has twice counts once, but not both can have it twice.
fn common_names(left: &Joined, right: &Joined, at: usize) -> Understood<Vec<String>> {
    // The names that a side has, each with how often it does.
    let names_of = |side: &Joined| {
        let mut names: Vec<(String, usize)> = Vec::new();
        for place in &side.places {
            let doubles = place.doubles.borrow();
            for (_, told) in place
                .plan
                .columns
                .iter()
                .enumerate()
                .filter(|(column, _)| !doubles.contains(column))
            {
                match names.iter_mut().find(|(name, _)| is_same(name, &told.column.name)) {
                    Some((_, times)) => *times += 1,
                    None => names.push((told.column.name.clone(), 1)),
                }
            }
        }
        names
    };
    let others = names_of(right);
    let mut common = Vec::new();
    for (name, times) in names_of(left) {
        let Some((_, other_times)) = others.iter().find(|(other, _)| is_same(other, &name)) else {
            continue;
        };
        if times > 1 && *other_times > 1 {
            return Err(several_columns(at, &name, &column_on(left, &name, at)?.place).into());
        }
        common.push(name);
    }
    Ok(common)
}

/// Makes one of two columns with the same name, and gives what reads each of them.
fn make_one(one: &Found, other: &Found, is_either: bool) -> [Reads; 2] {
    // Each of them can stand for two already, in a join before this one or in brackets.
    let (first, second) = (reading(one), reading(other));
    other.place.doubles.borrow_mut().insert(other.column);
    if is_either {
        let (first, second) = (Rc::clone(&first), Rc::clone(&second));
        let either: Reads = Rc::new(move |context| {
            let (a, b) = (first(context)?, second(context)?);
            let (one, other) = (a.run.clone(), b.run);
            let run = move |row: &[Cell]| {
                let value = one.value(row)?;
                if value.is_nothing() {
                    other.value(row)
                } else {
                    Ok(value)
                }
            };
            Ok(Compiled {
                run: Run::Work(Rc::new(run)),
                ..a
            })
        });
        one.place.eithers.borrow_mut().insert(one.column, either);
    }
    [first, second]
}

fn column_on(side: &Joined, name: &str, at: usize) -> Understood<Found> {
    let found = side.places.iter().find_map(|place| {
        let column = column_in(place, name).filter(|column| !place.doubles.borrow().contains(column))?;
        Some(Found {
            place: Rc::clone(place),
            column,
        })
    });
    found.ok_or_else(|| Mistake::new(at, say!("USING wants a column “{name}” on both sides", name = name)).into())
}

impl Joined {
    /// Whether it gives the same rows whenever the query is answered.
    #[must_use]
    pub fn is_steady(&self) -> bool {
        match &self.join {
            None => self.places.iter().all(|place| place.plan.borrowed.is_empty()),
            Some(join) => join.both.iter().all(Self::is_steady) && join.on.iter().all(Condition::is_steady),
        }
    }

    /// The conditions of all joins in it.
    pub fn each_condition(&self, take: &mut dyn FnMut(&Condition)) {
        if let Some(join) = &self.join {
            join.both.iter().for_each(|side| side.each_condition(take));
            join.on.iter().for_each(take);
        }
    }

    /// What gives the rows of the joined tables for which the conditions hold.
    pub fn rows(&self, only: Vec<Condition>, scope: &Rc<Scope>, question: &Rc<Question>) -> Understood<Answers> {
        let Some(joined) = &self.join else {
            return match self.places.first() {
                Some(place) => scan(place, only, scope),
                None => Ok(Rc::new(|| Ok(Box::new(|| Ok(None))))),
            };
        };
        let Pair {
            how,
            both: [left, right],
            on,
        } = &**joined;
        let shared = share_out(*how, left, right, on, only);
        let side = |side: &Self, only: Vec<Condition>| -> Understood<JoinSide> {
            Ok(JoinSide {
                places: side.places.clone(),
                rows: side.rows(only, scope, question)?,
            })
        };
        let rows = join(
            *how,
            side(left, shared.to_left)?,
            side(right, shared.to_right)?,
            &shared.between,
            scope.width.get(),
            question,
        );
        if shared.after.is_empty() {
            return Ok(rows);
        }
        Ok(Rc::new(move || Ok(passing(rows()?, shared.after.clone()))))
    }
}

/// Conditions by where they can be looked at first: on a side of a join, in it, or only after it.
#[derive(Default)]
struct Shared {
    to_left: Vec<Condition>,
    to_right: Vec<Condition>,
    between: Vec<Condition>,
    after: Vec<Condition>,
}

fn share_out(how: Joins, left: &Joined, right: &Joined, on: &[Condition], only: Vec<Condition>) -> Shared {
    let mut shared = Shared::default();
    let keeps = |side: Joins| how == Joins::Inner || how == side;
    // What an outer join lacks on one side it fills with nothing, and WHERE looks at that too.
    for condition in only {
        let list = if keeps(Joins::Left) && condition.is_within(&left.places) {
            &mut shared.to_left
        } else if keeps(Joins::Right) && condition.is_within(&right.places) {
            &mut shared.to_right
        } else if how == Joins::Inner {
            &mut shared.between
        } else {
            &mut shared.after
        };
        list.push(condition);
    }
    // A row that ON has nothing for still stays on the side that keeps all.
    for condition in on {
        let list = if keeps(Joins::Right) && condition.is_within(&left.places) {
            &mut shared.to_left
        } else if keeps(Joins::Left) && condition.is_within(&right.places) {
            &mut shared.to_right
        } else {
            &mut shared.between
        };
        list.push(condition.clone());
    }
    shared
}

/// Reads a table, and leaves out at once what the conditions don't want.
fn scan(place: &Rc<Place>, only: Vec<Condition>, scope: &Rc<Scope>) -> Understood<Answers> {
    let rows = (place.plan.prepare)(&place.wanted())?;
    let (slots, scope): (Rc<[usize]>, _) = (place.slots().into(), Rc::clone(scope));
    Ok(Rc::new(move || {
        let (mut rows, slots, only, width) = (rows()?, Rc::clone(&slots), only.clone(), scope.width.get());
        let mut is_ready = false;
        Ok(Box::new(move || -> Done<Option<Piece>> {
            if !std::mem::replace(&mut is_ready, true) {
                ready(&only)?;
            }
            while let Some(piece) = rows.next()? {
                // The values of a table that stands alone are in their places already.
                let mut piece = piece.spread(&slots, width);
                filter(&mut piece, &only)?;
                if !piece.is_empty() {
                    return Ok(Some(piece));
                }
            }
            Ok(None)
        }))
    }))
}
