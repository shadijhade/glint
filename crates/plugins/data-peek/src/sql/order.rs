//! What a query does with its rows at the end: puts them in order, leaves out doubles, and takes only some.

use super::compile::compile;
use super::held::Heap;
use super::index::Once;
use super::mistake::Understood;
use super::numbers::Comparing;
use super::plan::{Around, Borrowed, Context, Question, Scope, later};
use super::syntax::{Limit, Order};
use crate::data::memory::Memory;
use crate::data::piece::{PIECE, Rows};
use crate::data::table::{Affinity, Collation};
use crate::data::values::{Cell, Row, compare};
use glint_num::saturating_usize;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::say;
use std::cmp::Ordering;
use std::rc::Rc;

/// How many bytes of rows can come before those are left out that aren't among the first ones.
const LEAST_ROOM: usize = 1 << 24;

/// One of the values that rows are ordered by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Term {
    /// Where it stands in them.
    pub place: usize,
    /// How its texts compare.
    pub collation: Collation,
    /// Whether the greatest comes first.
    pub is_descending: bool,
    /// Where nothing comes, if the question says so: first, or last.
    pub nothing_first: Option<bool>,
}

impl Term {
    /// The value at a place, as ORDER BY says it.
    #[must_use]
    pub fn new(order: &Order, place: usize, collation: Option<Collation>) -> Self {
        Self {
            place,
            collation: collation.unwrap_or_default(),
            is_descending: order.is_descending,
            nothing_first: order.nothing_first,
        }
    }

    fn compare(self, a: &Row, b: &Row) -> Ordering {
        let [a, b] = [a, b].map(|row| row.get(self.place).unwrap_or(&Cell::Nothing));
        let order = if self.collation == Collation::Binary {
            compare(a, b)
        } else {
            compare(&Comparing::by(self.collation, a), &Comparing::by(self.collation, b))
        };
        let is_turned = match self.nothing_first {
            // Without another word, what is missing counts as less than all else.
            Some(is_first) if a.is_nothing() || b.is_nothing() => !is_first,
            _ => self.is_descending,
        };
        if is_turned { order.reverse() } else { order }
    }
}

/// The order of rows by some of their values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sorting(pub Rc<[Term]>);

impl Sorting {
    /// The order of two rows.
    #[must_use]
    pub fn compare(&self, a: &Row, b: &Row) -> Ordering {
        self.0
            .iter()
            .map(|term| term.compare(a, b))
            .find(|order| order.is_ne())
            .unwrap_or(Ordering::Equal)
    }
}

/// Puts rows in order. When only the first ones are wanted, `most` says how many, and it keeps few others on the way.
fn sorted(mut rows: Rows, sorting: Sorting, most: Option<usize>, question: Rc<Question>) -> Rows {
    later(move || {
        let mut heap = Heap::default();
        let mut room = LEAST_ROOM;
        while let Some(piece) = rows.next()? {
            heap.add(piece)?;
            let Some(most) = most else { continue };
            let is_little = heap.len() <= most.saturating_mul(2).saturating_add(PIECE) && heap.size() <= room;
            if is_little || heap.len() <= most {
                continue;
            }
            heap.sort(&sorting, &question)?;
            heap.cut(most)?;
            room = 2 * heap.size() + LEAST_ROOM;
        }
        heap.sort(&sorting, &question)?;
        if let Some(most) = most {
            heap.cut(most)?;
        }
        Ok(heap.into_rows())
    })
}

/// Passes on only the first of rows that are equal, by what the columns take for equal.
#[must_use]
pub fn distinct(mut rows: Rows, collations: Vec<Collation>) -> Rows {
    let memory = Memory::new();
    let mut seen = Once::default();
    Box::new(move || {
        while let Some(mut piece) = rows.next()? {
            piece.keep(|row| is_first(&mut seen, row, &collations, &memory))?;
            if !piece.is_empty() {
                return Ok(Some(piece));
            }
        }
        Ok(None)
    })
}

/// Whether no row before was equal to this one, by as many of their values as there are collations.
pub fn is_first(seen: &mut Once, row: &Row, collations: &[Collation], memory: &Memory) -> Done<bool> {
    Ok(seen
        .place(collations.len(), |place| value_in(row, place, collations), memory)?
        .1)
}

/// What is compared of a value in a row.
#[must_use]
pub fn value_in<'r>(row: &'r Row, place: usize, collations: &[Collation]) -> std::borrow::Cow<'r, Cell> {
    let collation = collations.get(place).copied().unwrap_or_default();
    Comparing::by(collation, row.get(place).unwrap_or(&Cell::Nothing))
}

/// How many rows LIMIT and OFFSET want. That can depend on a query in them.
#[derive(Clone)]
pub struct Limits {
    /// What they take from the rows of queries around them.
    pub borrowed: Vec<Borrowed>,
    /// How many rows are left out, and how many are given then, if not all.
    get: Rc<dyn Fn() -> Done<(usize, Option<usize>)>>,
}

/// Understands them.
pub fn plan_limits(limit: &Limit, around: &Around) -> Understood<Limits> {
    let context = Context::new(around, &Rc::new(Scope::default()));
    let compiled = |expression: &Option<_>| {
        expression
            .as_ref()
            .map(|expression| compile(expression, &context))
            .transpose()
    };
    let (most, before) = (compiled(&limit.most)?, compiled(&limit.before)?);
    let borrowed = context.noted.borrowed.borrow().clone();
    Ok(Limits {
        borrowed,
        get: Rc::new(move || {
            context.noted.ready()?;
            context.noted.answer(&[])?;
            let most = most
                .as_ref()
                .map(|most| whole_number(&*most.run.at(&[])?))
                .transpose()?;
            let before = before
                .as_ref()
                .map(|before| whole_number(&*before.run.at(&[])?))
                .transpose()?;
            // Less than nothing means all, as in SQLite.
            Ok((
                saturating_usize(before.unwrap_or(0.0)),
                most.filter(|most| *most >= 0.0).map(saturating_usize),
            ))
        }),
    })
}

fn whole_number(cell: &Cell) -> Done<f64> {
    let comparing = Comparing {
        affinity: Affinity::Integer,
        ..Comparing::default()
    };
    match &*comparing.convert(cell)? {
        whole @ (Cell::Whole(_) | Cell::Long(_)) => super::numbers::real_of(whole),
        Cell::Real(number) if number.fract() == 0.0 => Ok(*number),
        _ => Err(Fault::said(say!("LIMIT and OFFSET take whole numbers"))),
    }
}

/// The end of a query: its rows in their order, as many as LIMIT wants, and of each the values at some places.
#[must_use]
pub fn ended(
    rows: Rows,
    sorting: Option<Sorting>,
    limits: &Limits,
    places: Vec<usize>,
    question: &Rc<Question>,
) -> Rows {
    let get = Rc::clone(&limits.get);
    let question = Rc::clone(question);
    later(move || {
        let (mut to_skip, mut to_give) = get()?;
        if to_give == Some(0) {
            return Ok(Box::new(|| Ok(None)));
        }
        let most = to_give.map(|most| most.saturating_add(to_skip));
        let mut rows = match sorting {
            Some(sorting) => sorted(rows, sorting, most, question),
            None => rows,
        };
        Ok(Box::new(move || {
            while to_give != Some(0) {
                let Some(piece) = rows.next()? else { break };
                let from = to_skip.min(piece.len());
                to_skip -= from;
                let part = piece.part(from, to_give.unwrap_or(usize::MAX));
                to_give = to_give.map(|left| left - part.len());
                if !part.is_empty() {
                    return Ok(Some(part.with_only(&places)));
                }
            }
            Ok(None)
        }))
    })
}
