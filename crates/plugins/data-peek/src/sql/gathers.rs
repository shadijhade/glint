//! The aggregate functions of a query, and GROUP BY: one row of all rows that have the same values.

use super::aggregates::{Aggregate, Gatherer, InOrder, OnlyOnce};
use super::held::Heap;
use super::index::Once;
use super::order::{Sorting, Term, value_in};
use super::plan::{Compiled, Context, Question, later};
use crate::data::memory::Memory;
use crate::data::piece::{PIECE, Piece, Rows};
use crate::data::table::Collation;
use crate::data::values::{Cell, Row, weight_of};
use glint_plugin::fault::Done;
use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;

/// The aggregate functions of a query. What they give stands behind the values of a row, in their order.
pub struct Gathers {
    /// For what the functions are given: this is worked out for each row, before the rows come into groups.
    pub context: Context,
    /// The functions.
    pub calls: RefCell<Vec<Rc<Gathering>>>,
}

/// An aggregate function with what it is given.
pub struct Gathering {
    /// The function as it stands in the question.
    pub text: String,
    /// What gives its value for a group, wherever it stands.
    pub result: Compiled,
    /// What it is given, and behind that what these values are ordered by.
    pub values: Vec<Compiled>,
    /// How many values it is given.
    pub count: usize,
    /// Which rows it takes, if not all.
    pub only: Option<Compiled>,
    /// The function.
    pub aggregate: &'static Aggregate,
    /// How its values compare.
    pub collation: Collation,
    /// Their order, if the question says one.
    pub sorting: Option<Sorting>,
    /// Whether it takes each value only once.
    pub is_distinct: bool,
}

impl Gathering {
    /// Whether the other values of a group come from the row that this one is found in: `SELECT name, max(age)`.
    #[must_use]
    pub fn is_leading(&self) -> bool {
        matches!(self.aggregate.name, "min" | "max")
    }

    fn begin(&self) -> Box<dyn Gatherer> {
        let mut gatherer = (self.aggregate.gather)(self.collation);
        if let Some(sorting) = &self.sorting {
            gatherer = Box::new(InOrder {
                inner: gatherer,
                count: self.count,
                sorting: sorting.clone(),
                groups: Vec::new(),
            });
        }
        if self.is_distinct {
            let values = self.values.iter().take(self.count);
            gatherer = Box::new(OnlyOnce {
                inner: gatherer,
                collations: values.map(|value| value.collation.unwrap_or_default()).collect(),
                seen: Once::default(),
            });
        }
        gatherer
    }
}

/// About how many bytes a function takes for each group: a sum, what it has lost, and how many numbers there were.
const SUMMED: usize = 64;

/// The rows of the groups, in the order of the values that they have in common. Each is a row of its group, and behind it
/// stands what the aggregate functions give. Without `keys`, all rows are one group, even if there are none.
#[must_use]
pub fn grouped(rows: Rows, keys: Vec<Compiled>, gathers: &Rc<Gathers>, question: &Rc<Question>) -> Rows {
    let (gathers, question) = (Rc::clone(gathers), Rc::clone(question));
    later(move || {
        gathers.context.noted.ready()?;
        let calls = gathers.calls.borrow().clone();
        let mut groups = Groups {
            gatherers: calls.iter().map(|call| call.begin()).collect(),
            width: gathers.context.scope.width.get(),
            collations: keys.iter().map(|key| key.collation.unwrap_or_default()).collect(),
            keys,
            calls,
            places: Once::default(),
            heads: Vec::new(),
            commons: Vec::new(),
            memory: Memory::new(),
        };
        groups.gather(rows, &gathers.context)?;
        groups.into_rows(&question)
    })
}

/// The groups as they come together.
struct Groups {
    keys: Vec<Compiled>,
    collations: Vec<Collation>,
    calls: Vec<Rc<Gathering>>,
    gatherers: Vec<Box<dyn Gatherer>>,
    /// How many values a row has.
    width: usize,
    /// Finds the number of a group by what its rows have in common, as that is compared.
    places: Once,
    /// For each group the values of a row that stands for it, and then those that its rows have in common.
    heads: Vec<Cell>,
    commons: Vec<Cell>,
    memory: Memory,
}

impl Groups {
    fn gather(&mut self, mut rows: Rows, context: &Context) -> Done {
        // Beside min() or max(), the other values are those of the row that it was found in. The last of several decides.
        let leader = self.calls.iter().rposition(|call| call.is_leading());
        let mut values = Vec::new();
        while let Some(piece) = rows.next()? {
            for row in piece.rows() {
                context.noted.answer(row)?;
                let group = self.group_of(row)?;
                for (index, (call, gatherer)) in self.calls.iter().zip(&mut self.gatherers).enumerate() {
                    if call
                        .only
                        .as_ref()
                        .map_or(Ok(Some(true)), |only| only.run.is_true(row))?
                        != Some(true)
                    {
                        continue;
                    }
                    values.clear();
                    for value in &call.values {
                        values.push(value.run.value(row)?);
                    }
                    if gatherer.add(group, &values, &self.memory)? && leader == Some(index) {
                        let head = self.heads.get_mut(group * self.width..).unwrap_or_default();
                        head.iter_mut().zip(row).for_each(|(to, from)| to.clone_from(from));
                    }
                }
            }
        }
        Ok(())
    }

    /// The number of the group that a row belongs to.
    fn group_of(&mut self, row: &Row) -> Done<usize> {
        let common = self
            .keys
            .iter()
            .map(|key| key.run.at(row))
            .collect::<Done<Vec<Cow<'_, Cell>>>>()?;
        let collations = &self.collations;
        let value = |place: usize| {
            let cell = common.get(place).map_or(&Cell::Nothing, |cell| &**cell);
            super::numbers::Comparing::by(collations.get(place).copied().unwrap_or_default(), cell)
        };
        let (group, is_new) = self.places.place(common.len(), value, &self.memory)?;
        if is_new {
            self.heads.extend(row.iter().take(self.width).cloned());
            self.heads.resize((group + 1) * self.width, Cell::Nothing);
            let weight = weight_of(row)
                + common
                    .iter()
                    .map(|cell| weight_of(std::slice::from_ref(&**cell)))
                    .sum::<usize>();
            self.commons.extend(common.into_iter().map(Cow::into_owned));
            self.memory.grow(weight + SUMMED * self.calls.len())?;
        }
        Ok(group)
    }

    /// The row of a group with what the functions give.
    fn push_row(&mut self, group: usize, to: &mut Vec<Cell>) -> Done {
        for place in group * self.width..(group + 1) * self.width {
            to.push(self.heads.get_mut(place).map(std::mem::take).unwrap_or_default());
        }
        for gatherer in &mut self.gatherers {
            to.push(gatherer.result(group, &self.memory)?);
        }
        Ok(())
    }

    fn into_rows(mut self, question: &Question) -> Done<Rows> {
        let width = self.width + self.gatherers.len();
        if self.keys.is_empty() {
            let mut row = Vec::with_capacity(width);
            self.push_row(0, &mut row)?;
            let mut piece = Some(Piece::of(width, 1, row));
            return Ok(Box::new(move || Ok(piece.take())));
        }
        // The numbers of the groups stand behind what they have in common, by which they are sorted.
        let (count, own) = (self.places.len(), self.keys.len());
        let mut heap = Heap::default();
        let mut commons = std::mem::take(&mut self.commons).into_iter();
        for from in (0..count).step_by(PIECE) {
            let mut piece = Piece::with_room(own + 1, PIECE.min(count - from));
            for group in from..count.min(from + PIECE) {
                let number = Cell::Whole(i64::try_from(group).unwrap_or(0));
                piece.push(commons.by_ref().take(own).chain([number]));
            }
            heap.add(piece)?;
        }
        let terms = self.collations.iter().enumerate().map(|(place, collation)| Term {
            place,
            collation: *collation,
            is_descending: false,
            nothing_first: None,
        });
        heap.sort(&Sorting(terms.collect()), question)?;
        let mut sorted = heap.into_rows();
        Ok(Box::new(move || {
            let Some(piece) = sorted.next()? else { return Ok(None) };
            let mut cells = Vec::with_capacity(piece.len() * width);
            for row in piece.rows() {
                let group = if let Some(Cell::Whole(group)) = row.last() {
                    usize::try_from(*group).unwrap_or(0)
                } else {
                    0
                };
                self.push_row(group, &mut cells)?;
            }
            Ok(Some(Piece::of(width, piece.len(), cells)))
        }))
    }
}

/// Whether a list has these values, as they are compared.
#[must_use]
pub fn has_values(seen: &Once, row: &Row, collations: &[Collation]) -> bool {
    seen.find(collations.len(), |place| value_in(row, place, collations))
        .is_some()
}
