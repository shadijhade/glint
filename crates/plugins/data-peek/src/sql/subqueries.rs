//! The queries that stand in an expression: `price > (SELECT avg(price) FROM orders)`.

use super::index::{Once, hash_of};
use super::mistake::{Mistake, Understood};
use super::numbers::Comparing;
use super::plan::{Around, Borrowed, Context, Plan};
use super::query::plan_query;
use super::syntax::Query;
use crate::data::memory::Memory;
use crate::data::piece::Rows;
use crate::data::values::{Cell, Row};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::say;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// How many answers of a query are remembered, and how many bytes they may take.
const MOST_ANSWERS: usize = 10_000;
const MOST_BYTES: usize = 1 << 24;

/// Understands a query in an expression. Some places want one that has only so many `columns`.
pub fn plan_inside(query: &Query, context: &Context, columns: Option<usize>) -> Understood<Plan> {
    let around = Around {
        outer: Some(Rc::new(context.clone())),
        ..context.around.clone()
    };
    let plan = plan_query(query, &around)?;
    let others = plan
        .borrowed
        .iter()
        .filter(|borrowed| !borrowed.is_from(&context.scope));
    context.noted.borrowed.borrow_mut().extend(others.cloned());
    let count = plan.columns.len();
    if columns.is_some_and(|columns| columns != count) {
        return Err(Mistake::new(
            query.at,
            say!("This SELECT stands for one value, and it has {n} columns", n = count),
        )
        .into());
    }
    Ok(plan)
}

/// The answers of a query by what it takes from the rows around it.
struct Known<Answer> {
    /// For each number that such values have, those with it and their answers.
    answers: HashMap<u64, Vec<(Vec<Cell>, Answer)>>,
    count: usize,
    /// The answer for the row that the query around it is at.
    last: Option<Answer>,
}

/// Has a query answered before the expression is worked out that it stands in: once if its answer is always the same, and else
/// for each row that gives it other values than those before. What comes of this gives the answer for the row.
pub fn answer_to<Answer: Clone + 'static>(
    plan: Plan,
    columns: Vec<usize>,
    context: &Context,
    read: impl Fn(Rows, &Memory) -> Done<Answer> + 'static,
) -> impl Fn() -> Done<Answer> + 'static {
    let known = Rc::new(RefCell::new(Known::<Answer> {
        answers: HashMap::new(),
        count: 0,
        last: None,
    }));
    let memory = Memory::new();
    let scope = Rc::clone(&context.scope);
    let answers = RefCell::new(None);
    let of_known = Rc::clone(&known);
    let borrowed: Rc<[Borrowed]> = Rc::clone(&plan.borrowed);
    let is_always = borrowed.is_empty();
    let find = move |row: &Row| -> Done {
        scope.goes_to(row);
        let values = borrowed
            .iter()
            .map(|borrowed| (borrowed.value)())
            .collect::<Done<Vec<_>>>()?;
        let hash = hash_of(&values);
        {
            let mut known = of_known.borrow_mut();
            // 1 and 1.0 are the same elsewhere, but not in all that a query can ask.
            let own = known
                .answers
                .get(&hash)
                .and_then(|all| all.iter().find(|(own, _)| *own == values));
            if let Some(answer) = own.map(|(_, answer)| answer.clone()) {
                known.last = Some(answer);
                return Ok(());
            }
        }
        // Not before, as the query around it is understood more than once, and then not each of them is answered.
        let ready = answers.borrow().clone();
        let ready = match ready {
            Some(ready) => ready,
            None => (plan.prepare)(&columns).map_err(Fault::from)?,
        };
        *answers.borrow_mut() = Some(Rc::clone(&ready));
        let found = read(ready()?, &memory)?;
        let mut known = of_known.borrow_mut();
        if known.count == MOST_ANSWERS || (known.count > 0 && memory.size() > MOST_BYTES) {
            known.answers.clear();
            known.count = 0;
            memory.clear();
        }
        known.answers.entry(hash).or_default().push((values, found.clone()));
        known.count += 1;
        known.last = Some(found);
        Ok(())
    };
    if is_always {
        context.noted.first.borrow_mut().push(Box::new(move || find(&[])));
    } else {
        context.noted.before.borrow_mut().push(Rc::new(find));
    }
    move || {
        let last = known.borrow().last.clone();
        last.ok_or_else(|| Fault::broken("A query in an expression wasn't answered before it"))
    }
}

/// The values that IN looks among.
pub struct Among {
    /// The values.
    pub keys: Once,
    /// Whether one is missing, so that nobody knows whether another one is there.
    pub has_nothing: bool,
}

impl Among {
    /// Whether a value is among them, as it is compared.
    #[must_use]
    pub fn has(&self, value: &Cell) -> Option<bool> {
        if self.keys.is_empty() {
            return Some(false);
        }
        if value.is_nothing() {
            return None;
        }
        if self.keys.find(1, |_| Cow::Borrowed(value)).is_some() {
            return Some(true);
        }
        (!self.has_nothing).then_some(false)
    }
}

/// The values in the only column of rows.
pub fn among_of(mut rows: Rows, comparing: Comparing, memory: &Memory) -> Done<Among> {
    let mut among = Among {
        keys: Once::default(),
        has_nothing: false,
    };
    while let Some(piece) = rows.next()? {
        for row in piece.rows() {
            let value = comparing.convert(row.first().unwrap_or(&Cell::Nothing))?;
            among.has_nothing |= value.is_nothing();
            among.keys.place(1, |_| Cow::Borrowed(&*value), memory)?;
        }
    }
    Ok(among)
}
