//! What the parts of the engine tell one another: how a query is made ready, and what its expressions can refer to.

use super::ask::Asked;
use super::gathers::Gathers;
use super::mistake::Understood;
use super::numbers::is_true;
use super::syntax::Expression;
use crate::data::piece::Rows;
use crate::data::table::{Affinity, Collation, Column};
use crate::data::values::{Cell as Value, Row};
use glint_plugin::fault::Done;
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// Hears that so many more rows were read, or of a pause without any. It fails to stop the question.
pub type Watch = Rc<dyn Fn(usize) -> Done>;

/// What all queries of one question share.
pub struct Question {
    /// The files whose tables it can ask for.
    pub files: Vec<Rc<Asked>>,
    /// Whether whole numbers in the files can be longer than those of SQL. Then so can those in the question.
    pub has_long_numbers: bool,
    /// Lets the person stop the question. It is asked wherever something can take long.
    pub watch: Watch,
}

impl Question {
    /// Ends here if nobody waits for the answer any more.
    pub fn pause(&self) -> Done {
        (self.watch)(0)
    }
}

/// What a query has around it.
#[derive(Clone)]
pub struct Around {
    /// The question.
    pub question: Rc<Question>,
    /// The queries that WITH has given a name, by that name in small letters.
    pub named: Rc<HashMap<String, Plan>>,
    /// The expression that the query stands in, if it does.
    pub outer: Option<Rc<Context>>,
}

/// What gives the rows of an answer, as often as it is called.
pub type Answers = Rc<dyn Fn() -> Done<Rows>>;

/// Makes the answer of a query ready to give these columns.
pub type Prepares = Rc<dyn Fn(&[usize]) -> Understood<Answers>>;

/// A query that is understood.
#[derive(Clone)]
pub struct Plan {
    /// The columns of its answer.
    pub columns: Rc<[Told]>,
    /// Whether the rows have a number. It is the column behind the last one.
    pub has_rowid: bool,
    /// What it takes from the rows of queries around it. If that is nothing, its answer never changes.
    pub borrowed: Rc<[Borrowed]>,
    /// Makes it ready to give these columns.
    pub prepare: Prepares,
}

/// A column of an answer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Told {
    /// The column.
    pub column: Column,
    /// Whether COLLATE stands behind it, or in it. That goes before the collations of columns.
    pub is_collated: bool,
}

/// Something that is another one each time a query is answered: a value in the row that a query around it is at.
#[derive(Clone)]
pub struct Borrowed {
    /// What it is now.
    pub value: Rc<dyn Fn() -> Done<Value>>,
    /// The query around it.
    pub from: Option<Rc<Scope>>,
}

impl Borrowed {
    /// Whether it comes from this query.
    #[must_use]
    pub fn is_from(&self, scope: &Rc<Scope>) -> bool {
        self.from.as_ref().is_some_and(|from| Rc::ptr_eq(from, scope))
    }
}

/// A table in FROM.
pub struct Place {
    /// What it is called here.
    pub name: String,
    /// What it is.
    pub plan: Plan,
    /// The columns that the query reads.
    needed: RefCell<Needed>,
    /// Columns that a table before this one has, too, and that USING has made one of.
    pub doubles: RefCell<HashSet<usize>>,
    /// Columns that are found only with the table's name, as the name alone means the one that USING has made.
    pub hidden: RefCell<HashSet<usize>>,
    /// Columns that show the value of a later table where they have none, as an outer join with USING has made them.
    pub eithers: RefCell<HashMap<usize, Reads>>,
}

/// Columns in the order in which a query has asked for them, each with where its values stand in the rows.
#[derive(Default)]
struct Needed {
    columns: Vec<(usize, usize)>,
    slots: HashMap<usize, usize>,
}

impl Place {
    /// A table of which nothing is read yet.
    #[must_use]
    pub fn new(name: &str, plan: Plan) -> Rc<Self> {
        Rc::new(Self {
            name: name.to_owned(),
            plan,
            needed: RefCell::default(),
            doubles: RefCell::default(),
            hidden: RefCell::default(),
            eithers: RefCell::default(),
        })
    }

    /// The columns that the query reads.
    #[must_use]
    pub fn wanted(&self) -> Vec<usize> {
        self.needed.borrow().columns.iter().map(|(column, _)| *column).collect()
    }

    /// Where their values stand.
    #[must_use]
    pub fn slots(&self) -> Vec<usize> {
        self.needed.borrow().columns.iter().map(|(_, slot)| *slot).collect()
    }

    /// Where the values of a column stand. From here on, the query reads it: if it is a new one, that is the place `next`, which
    /// goes one on.
    pub fn slot_of(&self, column: usize, next: &Cell<usize>) -> usize {
        let Needed { columns, slots } = &mut *self.needed.borrow_mut();
        *slots.entry(column).or_insert_with(|| {
            let slot = next.replace(next.get() + 1);
            columns.push((column, slot));
            slot
        })
    }
}

/// Where each of these columns stands first among them.
#[must_use]
pub fn places_in(columns: &[usize]) -> HashMap<usize, usize> {
    let mut places = HashMap::with_capacity(columns.len());
    for (place, column) in columns.iter().enumerate() {
        places.entry(*column).or_insert(place);
    }
    places
}

/// Whether a table is among others.
#[must_use]
pub fn is_among(place: &Rc<Place>, places: &[Rc<Place>]) -> bool {
    places.iter().any(|other| Rc::ptr_eq(place, other))
}

/// What the rows of a query are made of.
#[derive(Default)]
pub struct Scope {
    /// Its tables.
    pub places: RefCell<Vec<Rc<Place>>>,
    /// Columns that the file has only formulas for, by their names in small letters.
    pub formulas: RefCell<HashMap<String, Reads>>,
    /// How many values a row has. It grows while the expressions find their columns.
    pub width: Cell<usize>,
    /// The row that the query is at, for the queries inside it.
    row: RefCell<Vec<Value>>,
}

impl Scope {
    /// From now on the query is at this row.
    pub fn goes_to(&self, row: &Row) {
        let mut own = self.row.borrow_mut();
        own.clear();
        own.extend_from_slice(row);
    }

    /// What `read` finds in the row that the query is at.
    pub fn at<Found>(&self, read: impl FnOnce(&Row) -> Found) -> Found {
        read(&self.row.borrow())
    }
}

/// What gives a column to an expression that names it.
pub type Reads = Rc<dyn Fn(&Context) -> Understood<Compiled>>;

/// What an expression can refer to, and what it has referred to.
#[derive(Clone)]
pub struct Context {
    /// What is around the query.
    pub around: Around,
    /// What its rows are made of.
    pub scope: Rc<Scope>,
    /// The names of the answer's columns, for the parts of a query that can use them.
    pub results: Option<Rc<HashMap<String, Rc<Expression>>>>,
    /// Where aggregate functions are gathered, for the parts of a query in which they can stand.
    pub gathers: Option<Rc<Gathers>>,
    /// What the expression has referred to.
    pub noted: Rc<Noted>,
}

/// Something that is done once.
pub type First = Box<dyn FnOnce() -> Done>;

/// Something that is done for each row.
pub type Before = Rc<dyn Fn(&Row) -> Done>;

/// What an expression has referred to.
#[derive(Default)]
pub struct Noted {
    /// The tables that it reads.
    pub uses: RefCell<Vec<Rc<Place>>>,
    /// What it takes from elsewhere.
    pub borrowed: RefCell<Vec<Borrowed>>,
    /// Answers the queries in it whose answers never change.
    pub first: RefCell<Vec<First>>,
    /// Answers those that depend on the row, before the expression is worked out for it.
    pub before: RefCell<Vec<Before>>,
}

impl Noted {
    /// Answers the queries in the expression whose answers never change, if that isn't done yet.
    pub fn ready(&self) -> Done {
        let first = self.first.take();
        first.into_iter().try_for_each(|answer| answer())
    }

    /// Answers those that depend on the row.
    pub fn answer(&self, row: &Row) -> Done {
        self.before.borrow().iter().try_for_each(|answer| answer(row))
    }
}

impl Context {
    /// A context for one more expression of the same query.
    #[must_use]
    pub fn new(around: &Around, scope: &Rc<Scope>) -> Self {
        Self {
            around: around.clone(),
            scope: Rc::clone(scope),
            results: None,
            gathers: None,
            noted: Rc::default(),
        }
    }
}

/// What works something out of a row.
pub type Works<Found> = Rc<dyn Fn(&Row) -> Done<Found>>;

/// What works out a value for a row.
#[derive(Clone)]
pub enum Run {
    /// It stands there already.
    Slot(usize),
    /// It is always the same.
    Always(Rc<Value>),
    /// Something says whether it is yes, no, or nobody knows.
    Test(Works<Option<bool>>),
    /// Anything else.
    Work(Works<Value>),
}

/// What is missing in a row.
static NOTHING: Value = Value::Nothing;

/// What SQL says of something that holds, that doesn't, or that nobody knows.
#[must_use]
pub fn truth(is: Option<bool>) -> Value {
    is.map_or(Value::Nothing, |is| Value::Whole(i64::from(is)))
}

impl Run {
    /// The value for a row.
    pub fn at<'r>(&'r self, row: &'r Row) -> Done<Cow<'r, Value>> {
        match self {
            Self::Slot(slot) => Ok(Cow::Borrowed(row.get(*slot).unwrap_or(&NOTHING))),
            Self::Always(value) => Ok(Cow::Borrowed(value)),
            Self::Test(test) => test(row).map(|is| Cow::Owned(truth(is))),
            Self::Work(work) => work(row).map(Cow::Owned),
        }
    }

    /// The same as a value of its own.
    pub fn value(&self, row: &Row) -> Done<Value> {
        self.at(row).map(Cow::into_owned)
    }

    /// Whether the value is yes or no. Where nobody knows, there is no answer.
    pub fn is_true(&self, row: &Row) -> Done<Option<bool>> {
        if let Self::Test(test) = self {
            test(row)
        } else {
            is_true(&*self.at(row)?)
        }
    }
}

/// An expression that is ready to be worked out for rows.
#[derive(Clone)]
pub struct Compiled {
    /// What works it out.
    pub run: Run,
    /// What it says of comparisons with it, as a column does.
    pub affinity: Affinity,
    /// How its texts compare.
    pub collation: Option<Collation>,
    /// Whether COLLATE stands behind it, or in it. That goes before the collations of columns.
    pub is_collated: bool,
    /// The name, if it is a column of a table.
    pub name: Option<Rc<str>>,
    /// The type, if it is a column of a table. Else it is empty.
    pub type_name: Rc<str>,
}

impl Compiled {
    /// An expression whose value has no type of its own. A COLLATE in one of its `parts` goes for all of it.
    pub fn new<'p>(run: Run, parts: impl IntoIterator<Item = &'p Self>) -> Self {
        let collation = parts
            .into_iter()
            .find(|part| part.is_collated)
            .and_then(|part| part.collation);
        Self {
            run,
            affinity: Affinity::None,
            collation,
            is_collated: collation.is_some(),
            name: None,
            type_name: "".into(),
        }
    }

    /// One that works something out of a row.
    pub fn working<'p>(
        work: impl Fn(&Row) -> Done<Value> + 'static,
        parts: impl IntoIterator<Item = &'p Self>,
    ) -> Self {
        Self::new(Run::Work(Rc::new(work)), parts)
    }

    /// One that says yes or no.
    pub fn testing<'p>(
        test: impl Fn(&Row) -> Done<Option<bool>> + 'static,
        parts: impl IntoIterator<Item = &'p Self>,
    ) -> Self {
        Self::new(Run::Test(Rc::new(test)), parts)
    }

    /// The column of an answer that it makes.
    #[must_use]
    pub fn told(&self, name: String) -> Told {
        Told {
            column: Column {
                name,
                type_name: self.type_name.to_string(),
                affinity: self.affinity,
                collation: self.collation,
            },
            is_collated: self.is_collated,
        }
    }
}

/// Rows of which nothing is worked out before somebody wants the first of them.
pub fn later(begin: impl FnOnce() -> Done<Rows> + 'static) -> Rows {
    let mut begin = Some(begin);
    let mut rows: Option<Rows> = None;
    Box::new(move || {
        if let Some(begin) = begin.take() {
            rows = Some(begin()?);
        }
        rows.as_mut().map_or(Ok(None), |rows| rows.next())
    })
}
