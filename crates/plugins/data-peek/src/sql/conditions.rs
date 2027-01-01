//! The conditions of WHERE and ON, each part between two ANDs for itself, so that rows are left out as early as can be.

use super::compile::{comparing_of, compile};
use super::mistake::Understood;
use super::numbers::Comparing;
use super::plan::{Around, Compiled, Context, Noted, Place, Run, Scope, is_among};
use super::syntax::{Expression, Kind, Operator};
use crate::data::piece::{Piece, Rows};
use crate::data::values::{Cell, Row};
use glint_plugin::fault::Done;
use std::collections::HashMap;
use std::rc::Rc;

/// A condition, or a part of one.
#[derive(Clone)]
pub struct Condition {
    /// What it has referred to, and the queries in it.
    pub noted: Rc<Noted>,
    /// What works it out.
    pub holds: Run,
    /// The two sides if it says that they are equal. Rows can be found by that.
    pub sides: Option<[Side; 2]>,
}

/// One side of an equality.
#[derive(Clone)]
pub struct Side {
    /// What it has referred to.
    pub noted: Rc<Noted>,
    run: Run,
    comparing: Comparing,
}

impl Side {
    /// Its value in the way that both sides are compared.
    pub fn value(&self, row: &Row) -> Done<Cell> {
        let value = self.run.at(row)?;
        Ok(self.comparing.convert(&value)?.into_owned())
    }

    /// Whether all that it reads is in these tables.
    #[must_use]
    pub fn is_within(&self, places: &[Rc<Place>]) -> bool {
        self.noted.uses.borrow().iter().all(|place| is_among(place, places))
    }
}

/// The names of an answer's columns, and what they are worked out of.
pub type Results = Rc<HashMap<String, Rc<Expression>>>;

/// The parts of a condition.
pub fn conditions_of(
    expression: Option<&Expression>,
    around: &Around,
    scope: &Rc<Scope>,
    results: Option<&Results>,
) -> Understood<Vec<Condition>> {
    let mut parts = Vec::new();
    let mut open: Vec<&Expression> = expression.into_iter().collect();
    while let Some(part) = open.pop() {
        if let Kind::Binary(Operator::And, left, right) = &part.kind {
            open.push(right);
            open.push(left);
        } else {
            parts.push(part);
        }
    }
    let half = |expression: &Expression| -> Understood<(Context, Compiled)> {
        let mut context = Context::new(around, scope);
        context.results = results.cloned();
        let compiled = compile(expression, &context)?;
        Ok((context, compiled))
    };
    let conditions = parts.into_iter().map(|part| {
        if let Kind::Binary(Operator::Equal, left, right) = &part.kind {
            return Ok(equality(&half(left)?, &half(right)?));
        }
        let (context, compiled) = half(part)?;
        Ok(Condition {
            noted: context.noted,
            holds: compiled.run,
            sides: None,
        })
    });
    conditions.collect()
}

/// The condition that two expressions are equal.
#[must_use]
pub fn equality(left: &(Context, Compiled), right: &(Context, Compiled)) -> Condition {
    let comparing = comparing_of(&left.1, &right.1);
    let noted = Noted::default();
    for (context, _) in [left, right] {
        let own = &context.noted;
        for place in own.uses.borrow().iter() {
            if !is_among(place, &noted.uses.borrow()) {
                noted.uses.borrow_mut().push(Rc::clone(place));
            }
        }
        noted
            .borrowed
            .borrow_mut()
            .extend(own.borrowed.borrow().iter().cloned());
        noted.first.borrow_mut().append(&mut own.first.borrow_mut());
        noted.before.borrow_mut().extend(own.before.borrow().iter().cloned());
    }
    let has_queries = !noted.first.borrow().is_empty() || !noted.before.borrow().is_empty();
    let (one, other) = (left.1.run.clone(), right.1.run.clone());
    let holds = Run::Test(Rc::new(move |row| {
        Ok(comparing
            .order(&*one.at(row)?, &*other.at(row)?)?
            .map(std::cmp::Ordering::is_eq))
    }));
    let side = |(context, compiled): &(Context, Compiled)| Side {
        noted: Rc::clone(&context.noted),
        run: compiled.run.clone(),
        comparing,
    };
    Condition {
        noted: Rc::new(noted),
        holds,
        sides: (!has_queries).then(|| [side(left), side(right)]),
    }
}

impl Condition {
    /// Whether all that it reads is in these tables.
    #[must_use]
    pub fn is_within(&self, places: &[Rc<Place>]) -> bool {
        self.noted.uses.borrow().iter().all(|place| is_among(place, places))
    }

    /// Whether there is no query in it that has to be answered for each row.
    #[must_use]
    pub fn is_quick(&self) -> bool {
        self.noted.before.borrow().is_empty()
    }

    /// Whether it says the same of a row whenever the query is answered.
    #[must_use]
    pub fn is_steady(&self) -> bool {
        self.noted.borrowed.borrow().is_empty()
    }

    /// Whether it holds for a row.
    pub fn is_true(&self, row: &Row) -> Done<bool> {
        self.noted.answer(row)?;
        Ok(self.holds.is_true(row)? == Some(true))
    }
}

/// Answers the queries in conditions whose answers never change.
pub fn ready(conditions: &[Condition]) -> Done {
    conditions.iter().try_for_each(|condition| condition.noted.ready())
}

/// Keeps only the rows for which all conditions hold.
pub fn filter(piece: &mut Piece, conditions: &[Condition]) -> Done {
    for condition in conditions {
        piece.keep(|row| condition.is_true(row))?;
    }
    Ok(())
}

/// Passes on the rows for which all conditions hold.
#[must_use]
pub fn passing(mut rows: Rows, conditions: Vec<Condition>) -> Rows {
    let mut is_ready = false;
    Box::new(move || {
        if !std::mem::replace(&mut is_ready, true) {
            ready(&conditions)?;
        }
        while let Some(mut piece) = rows.next()? {
            filter(&mut piece, &conditions)?;
            if !piece.is_empty() {
                return Ok(Some(piece));
            }
        }
        Ok(None)
    })
}
