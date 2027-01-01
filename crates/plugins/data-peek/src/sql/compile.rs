//! Makes functions of a question's expressions. Each gives the value of its expression for a row.

use super::calls::compile_call;
use super::index::Once;
use super::mistake::Understood;
use super::names::column_named;
use super::numbers::{Comparing, Number, affinity_of, cast, integer_of, number_of, shared_affinity, text_of};
use super::operators::calculation_of;
use super::patterns::Pattern;
use super::plan::{Compiled, Context, Run};
use super::subqueries::{Among, among_of, answer_to, plan_inside};
use super::syntax::{Expression, Kind, Likeness, Operator, Query, Sign};
use crate::data::long::whole_from_wide;
use crate::data::memory::Memory;
use crate::data::table::{Affinity, Collation};
use crate::data::values::{Cell, compare};
use glint_plugin::fault::Done;
use std::borrow::Cow;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

/// Makes one of an expression.
pub fn compile(expression: &Expression, context: &Context) -> Understood<Compiled> {
    Ok(match &expression.kind {
        Kind::Value { value, long } => {
            let long = long.as_ref().filter(|_| context.around.question.has_long_numbers);
            Compiled::new(Run::Always(Rc::new(long.unwrap_or(value).clone())), [])
        }
        Kind::Column(column) => column_named(expression.at, column, context)?,
        Kind::Signed(sign, of) => compile_signed(*sign, &compile(of, context)?),
        Kind::Binary(operator, left, right) => compile_binary(*operator, left, right, context)?,
        Kind::Truth(of, is) => {
            let (of, is) = (compile(of, context)?, *is);
            let run = of.run.clone();
            Compiled::testing(move |row| Ok(Some(run.is_true(row)? == Some(is))), [&of])
        }
        Kind::Between(parts) => compile_between(parts, context)?,
        Kind::Like(how, parts, escape) => compile_like(*how, parts, escape.as_deref(), context)?,
        Kind::In(of, list) => compile_in(of, list, context)?,
        Kind::InQuery(of, query) => compile_in_query(of, query, context)?,
        Kind::Exists(query) => {
            let plan = plan_inside(query, context, None)?;
            let answer = answer_to(plan, Vec::new(), context, |mut rows, _| {
                while let Some(piece) = rows.next()? {
                    if !piece.is_empty() {
                        return Ok(true);
                    }
                }
                Ok(false)
            });
            Compiled::testing(move |_| answer().map(Some), [])
        }
        Kind::Query(query) => compile_query(query, context)?,
        Kind::Case { of, cases, otherwise } => compile_case(of.as_deref(), cases, otherwise.as_deref(), context)?,
        Kind::Cast(of, to) => {
            let (of, affinity) = (compile(of, context)?, affinity_of(to));
            let run = of.run.clone();
            Compiled {
                run: Run::Work(Rc::new(move |row| cast(&*run.at(row)?, affinity))),
                affinity,
                name: None,
                type_name: "".into(),
                ..of
            }
        }
        Kind::Collate(of, collation) => Compiled {
            collation: Some(*collation),
            is_collated: true,
            ..compile(of, context)?
        },
        Kind::Call(call) => compile_call(expression.at, call, context)?,
    })
}

fn compile_signed(sign: Sign, of: &Compiled) -> Compiled {
    let run = of.run.clone();
    match sign {
        Sign::Not => Compiled::testing(move |row| Ok(run.is_true(row)?.map(|is| !is)), [of]),
        // It changes nothing but that the column is an expression now.
        Sign::Plus => Compiled {
            affinity: Affinity::None,
            ..of.clone()
        },
        Sign::Minus => Compiled::working(
            move |row| {
                let value = run.at(row)?;
                if value.is_nothing() {
                    return Ok(Cell::Nothing);
                }
                Ok(match number_of(&value)? {
                    Number::Real(number) => Cell::Real(-number),
                    Number::Whole(number) => {
                        i64::try_from(-number).map_or_else(|_| Cell::Real(-Number::Whole(number).real()), Cell::Whole)
                    }
                })
            },
            [of],
        ),
        Sign::Bits => Compiled::working(
            move |row| {
                let value = run.at(row)?;
                if value.is_nothing() {
                    Ok(Cell::Nothing)
                } else {
                    Ok(whole_from_wide(!integer_of(&value)?))
                }
            },
            [of],
        ),
    }
}

fn compile_binary(
    operator: Operator,
    left: &Expression,
    right: &Expression,
    context: &Context,
) -> Understood<Compiled> {
    let first = compile(left, context)?;
    // A number that is too long for SQL is a real one where it divides, so that what comes of it has its decimals.
    let second = match &right.kind {
        Kind::Value { value, .. } if operator == Operator::Divide => {
            Compiled::new(Run::Always(Rc::new(value.clone())), [])
        }
        _ => compile(right, context)?,
    };
    let (one, other) = (first.run.clone(), second.run.clone());
    let parts = [&first, &second];
    Ok(match operator {
        Operator::And => Compiled::testing(
            move |row| {
                let first = one.is_true(row)?;
                if first == Some(false) {
                    return Ok(first);
                }
                let second = other.is_true(row)?;
                Ok(if second == Some(false) {
                    second
                } else {
                    first.and(second)
                })
            },
            parts,
        ),
        Operator::Or => Compiled::testing(
            move |row| {
                let first = one.is_true(row)?;
                if first == Some(true) {
                    return Ok(first);
                }
                let second = other.is_true(row)?;
                Ok(if second == Some(true) {
                    second
                } else {
                    first.and(second)
                })
            },
            parts,
        ),
        Operator::Equal => comparison(&first, &second, Ordering::is_eq),
        Operator::Less => comparison(&first, &second, Ordering::is_lt),
        Operator::LessOrEqual => comparison(&first, &second, Ordering::is_le),
        Operator::Greater => comparison(&first, &second, Ordering::is_gt),
        Operator::GreaterOrEqual => comparison(&first, &second, Ordering::is_ge),
        Operator::Is => {
            let comparing = comparing_of(&first, &second);
            Compiled::testing(
                move |row| {
                    let (one, other) = (one.at(row)?, other.at(row)?);
                    Ok(Some(
                        compare(&*comparing.convert(&one)?, &*comparing.convert(&other)?).is_eq(),
                    ))
                },
                parts,
            )
        }
        _ => {
            let calculate = calculation_of(operator);
            Compiled::working(
                move |row| {
                    let (one, other) = (one.at(row)?, other.at(row)?);
                    if one.is_nothing() || other.is_nothing() {
                        return Ok(Cell::Nothing);
                    }
                    calculate.map_or(Ok(Cell::Nothing), |calculate| calculate(&one, &other))
                },
                parts,
            )
        }
    })
}

/// How two expressions are compared. What COLLATE says goes first, and then what the left side says.
#[must_use]
pub fn comparing_of(left: &Compiled, right: &Compiled) -> Comparing {
    let sides = [left, right];
    let named = sides
        .into_iter()
        .find(|side| side.is_collated)
        .or_else(|| sides.into_iter().find(|side| side.collation.is_some()));
    Comparing {
        affinity: shared_affinity(left.affinity, right.affinity),
        collation: named.and_then(|side| side.collation).unwrap_or_default(),
    }
}

fn comparison(left: &Compiled, right: &Compiled, holds: fn(Ordering) -> bool) -> Compiled {
    let comparing = comparing_of(left, right);
    let (one, other) = (left.run.clone(), right.run.clone());
    Compiled::testing(
        move |row| Ok(comparing.order(&*one.at(row)?, &*other.at(row)?)?.map(holds)),
        [left, right],
    )
}

fn compile_between(parts: &[Expression; 3], context: &Context) -> Understood<Compiled> {
    let [value, least, most] = [
        compile(&parts[0], context)?,
        compile(&parts[1], context)?,
        compile(&parts[2], context)?,
    ];
    let (to_least, to_most) = (comparing_of(&value, &least), comparing_of(&value, &most));
    let runs = [value.run.clone(), least.run.clone(), most.run.clone()];
    Ok(Compiled::testing(
        move |row| {
            let found = runs[0].at(row)?;
            let above = to_least.order(&found, &*runs[1].at(row)?)?;
            let below = to_most.order(&found, &*runs[2].at(row)?)?;
            if above == Some(Ordering::Less) || below == Some(Ordering::Greater) {
                return Ok(Some(false));
            }
            Ok((above.is_some() && below.is_some()).then_some(true))
        },
        [&value, &least, &most],
    ))
}

/// A pattern that was read, and what it was read of.
type Known = (Cell, Option<Cell>, Pattern);

fn compile_like(
    how: Likeness,
    parts: &[Expression; 2],
    escape: Option<&Expression>,
    context: &Context,
) -> Understood<Compiled> {
    let [text, like] = [compile(&parts[0], context)?, compile(&parts[1], context)?];
    let escaping = escape
        .map(|escape| compile(escape, context))
        .transpose()?
        .map(|escape| escape.run);
    let (text_run, like_run) = (text.run.clone(), like.run.clone());
    // The pattern is the same for all rows as a rule, and is read once then.
    let known: RefCell<Option<Known>> = RefCell::new(None);
    Ok(Compiled::testing(
        move |row| {
            let (value, wanted) = (text_run.at(row)?, like_run.at(row)?);
            let sign = escaping.as_ref().map(|escape| escape.at(row)).transpose()?;
            if value.is_nothing() || wanted.is_nothing() || sign.as_deref().is_some_and(Cell::is_nothing) {
                return Ok(None);
            }
            let mut known = known.borrow_mut();
            let is_known = known
                .as_ref()
                .is_some_and(|(own, own_sign, _)| own == &*wanted && own_sign.as_ref() == sign.as_deref());
            if !is_known {
                let character = sign.as_deref().map(text_of).transpose()?;
                let pattern = match how {
                    Likeness::Glob => Pattern::glob(&text_of(&wanted)?),
                    Likeness::Like => Pattern::like(&text_of(&wanted)?, character.as_deref())?,
                };
                *known = Some((wanted.into_owned(), sign.map(Cow::into_owned), pattern));
            }
            let text = text_of(&value)?;
            Ok(known.as_ref().map(|(.., pattern)| pattern.fits(&text)))
        },
        [&like, &text],
    ))
}

fn compile_in_query(of: &Expression, query: &Query, context: &Context) -> Understood<Compiled> {
    let value = compile(of, context)?;
    let plan = plan_inside(query, context, Some(1))?;
    let column = plan.columns.first().cloned().unwrap_or_default();
    let other = Compiled {
        affinity: column.column.affinity,
        collation: column.column.collation,
        is_collated: column.is_collated,
        ..Compiled::new(Run::Always(Rc::default()), [])
    };
    let comparing = comparing_of(&value, &other);
    let answer = answer_to(plan, vec![0], context, move |rows, memory| {
        among_of(rows, comparing, memory).map(Rc::new)
    });
    let run = value.run.clone();
    Ok(Compiled::testing(
        move |row| {
            let value = run.at(row)?;
            Ok(answer()?.has(&*comparing.convert(&value)?))
        },
        [&value],
    ))
}

fn compile_in(of: &Expression, list: &[Expression], context: &Context) -> Understood<Compiled> {
    let value = compile(of, context)?;
    let comparing = Comparing {
        affinity: value.affinity,
        collation: value.collation.unwrap_or(Collation::Binary),
    };
    let compiled = list
        .iter()
        .map(|one| compile(one, context))
        .collect::<Understood<Vec<_>>>()?;
    let runs: Vec<Run> = compiled.iter().map(|one| one.run.clone()).collect();
    let run = value.run.clone();
    let memory = Memory::new();
    let among = move |row: &[Cell]| -> Done<Among> {
        let mut keys = Once::default();
        let mut has_nothing = false;
        for one in &runs {
            let found = one.at(row)?;
            let converted = comparing.convert(&found)?;
            has_nothing |= converted.is_nothing();
            // A long number is also found by the real one that it is for SQL.
            if let Cell::Long(_) = *converted {
                keys.add(&[converted.clone().into_owned().in_sql()], &memory)?;
            }
            keys.add(&[converted.into_owned()], &memory)?;
        }
        Ok(Among { keys, has_nothing })
    };
    // A list of plain values, which can be long, is the same for all rows.
    let is_always = list.iter().all(|one| matches!(one.kind, Kind::Value { .. }));
    let always = if is_always { Some(among(&[])?) } else { None };
    Ok(Compiled::testing(
        move |row| {
            let value = run.at(row)?;
            let value = comparing.convert(&value)?;
            match &always {
                Some(always) => Ok(always.has(&value)),
                None => Ok(among(row)?.has(&value)),
            }
        },
        std::iter::once(&value).chain(&compiled),
    ))
}

/// A query that stands for a value: the first one of its first row.
fn compile_query(query: &Query, context: &Context) -> Understood<Compiled> {
    let plan = plan_inside(query, context, Some(1))?;
    // Such a value compares by no collation, even if its column has one.
    let column = plan.columns.first().map(|told| told.column.clone()).unwrap_or_default();
    let answer = answer_to(plan, vec![0], context, |mut rows, _| {
        while let Some(piece) = rows.next()? {
            if !piece.is_empty() {
                return Ok(piece.row(0).first().cloned().unwrap_or_default());
            }
        }
        Ok(Cell::Nothing)
    });
    Ok(Compiled {
        affinity: column.affinity,
        type_name: column.type_name.into(),
        ..Compiled::working(move |_| answer(), [])
    })
}

fn compile_case(
    of: Option<&Expression>,
    cases: &[[Expression; 2]],
    otherwise: Option<&Expression>,
    context: &Context,
) -> Understood<Compiled> {
    let value = of.map(|of| compile(of, context)).transpose()?;
    let mut parts: Vec<Compiled> = value.iter().cloned().collect();
    let mut compiled = Vec::with_capacity(cases.len());
    for [when, then] in cases {
        let (condition, then) = (compile(when, context)?, compile(then, context)?);
        let holds = value.as_ref().map_or_else(
            || condition.run.clone(),
            |value| comparison(value, &condition, Ordering::is_eq).run,
        );
        compiled.push((holds, then.run.clone()));
        parts.extend([condition, then]);
    }
    let last = otherwise.map(|last| compile(last, context)).transpose()?;
    parts.extend(last.clone());
    let last = last.map(|last| last.run);
    Ok(Compiled::working(
        move |row| {
            for (holds, then) in &compiled {
                if holds.is_true(row)? == Some(true) {
                    return then.value(row);
                }
            }
            last.as_ref().map_or(Ok(Cell::Nothing), |last| last.value(row))
        },
        &parts,
    ))
}
