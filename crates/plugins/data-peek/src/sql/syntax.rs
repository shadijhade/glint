//! What a question is made of, once it is read.

use super::cursor::too_deep;
use super::mistake::Read;
use crate::data::table::Collation;
use crate::data::values::Cell;
use std::rc::Rc;

/// What stands between two values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    missing_docs,
    reason = "each is called as what it does, and stands in SQL as its sign"
)]
pub enum Operator {
    Or,
    And,
    Equal,
    Is,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    BitAnd,
    BitOr,
    ShiftLeft,
    ShiftRight,
    Plus,
    Minus,
    Times,
    Divide,
    Remainder,
    Join,
    Json,
    JsonValue,
}

/// What stands before a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    /// NOT.
    Not,
    /// -.
    Minus,
    /// +, which makes an expression of a column.
    Plus,
    /// ~, which turns each bit about.
    Bits,
}

/// How a text is compared with a pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Likeness {
    /// With % and _.
    Like,
    /// With *, ? and [].
    Glob,
}

/// Something that has a value for each row.
#[derive(Debug, Clone, PartialEq)]
pub struct Expression {
    /// Where it stands in the question.
    pub at: usize,
    /// How many others stand in one another in it.
    pub height: usize,
    /// What it is.
    pub kind: Kind,
}

/// What an expression is.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// A value.
    Value {
        /// As SQL has it: a whole number of more than 64 bits is a real one.
        value: Cell,
        /// The same with all of its digits, as some files have such numbers.
        long: Option<Cell>,
    },
    /// A column.
    Column(Named),
    /// A value with something before it.
    Signed(Sign, Box<Expression>),
    /// Two values with something between them.
    Binary(Operator, Box<Expression>, Box<Expression>),
    /// `IS TRUE` or `IS FALSE`.
    Truth(Box<Expression>, bool),
    /// BETWEEN the second one and the third.
    Between(Box<[Expression; 3]>),
    /// LIKE or GLOB, with the pattern and what stands behind ESCAPE.
    Like(Likeness, Box<[Expression; 2]>, Option<Box<Expression>>),
    /// IN with a list.
    In(Box<Expression>, Vec<Expression>),
    /// IN with a query.
    InQuery(Box<Expression>, Rc<Query>),
    /// Whether a query has an answer.
    Exists(Rc<Query>),
    /// A query that stands for a value.
    Query(Rc<Query>),
    /// CASE.
    Case {
        /// What is compared with the values behind WHEN.
        of: Option<Box<Expression>>,
        /// What stands behind each WHEN and THEN.
        cases: Vec<[Expression; 2]>,
        /// What stands behind ELSE.
        otherwise: Option<Box<Expression>>,
    },
    /// CAST to a type.
    Cast(Box<Expression>, String),
    /// COLLATE.
    Collate(Box<Expression>, Collation),
    /// A function.
    Call(Box<Call>),
}

/// The name of a column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    /// That of its table, if it stands before it.
    pub table: Option<String>,
    /// Its own.
    pub name: String,
    /// Whether it stands between double quotes.
    pub is_quoted: bool,
}

/// How deep expressions can stand in one another. In `SQLite` it is half as many.
const HIGHEST: usize = 2000;

impl Expression {
    /// An expression at a place in the question.
    pub fn new(at: usize, kind: Kind) -> Read<Self> {
        let inside = kind.parts().map(|part| part.height).max().unwrap_or(0);
        if inside >= HIGHEST {
            return Err(too_deep(at, HIGHEST));
        }
        Ok(Self {
            at,
            height: inside + 1,
            kind,
        })
    }

    /// A value.
    #[must_use]
    pub const fn value(at: usize, value: Cell) -> Self {
        Self {
            at,
            height: 1,
            kind: Kind::Value { value, long: None },
        }
    }
}

impl Kind {
    /// The expressions in it. Those of queries aren't among them.
    fn parts(&self) -> Box<dyn Iterator<Item = &Expression> + '_> {
        match self {
            Self::Value { .. } | Self::Column(_) | Self::Exists(_) | Self::Query(_) => Box::new(std::iter::empty()),
            Self::Signed(_, of)
            | Self::Truth(of, _)
            | Self::InQuery(of, _)
            | Self::Cast(of, _)
            | Self::Collate(of, _) => Box::new(std::iter::once(&**of)),
            Self::Binary(_, left, right) => Box::new([&**left, &**right].into_iter()),
            Self::Between(parts) => Box::new(parts.iter()),
            Self::Like(_, parts, escape) => Box::new(parts.iter().chain(escape.as_deref())),
            Self::In(of, list) => Box::new(std::iter::once(&**of).chain(list)),
            Self::Case { of, cases, otherwise } => Box::new(
                of.as_deref()
                    .into_iter()
                    .chain(cases.iter().flatten())
                    .chain(otherwise.as_deref()),
            ),
            Self::Call(call) => Box::new(call.parts()),
        }
    }
}

/// A function with what it is given. An aggregate function can have more: `count(DISTINCT a) FILTER (WHERE b)`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Call {
    /// As it stands in the question. What stands there twice is worked out once.
    pub text: String,
    /// What it is called, in small letters.
    pub name: String,
    /// What it is given.
    pub values: Vec<Expression>,
    /// Whether that is a *.
    pub is_star: bool,
    /// Whether DISTINCT stands before the values.
    pub is_distinct: bool,
    /// What stands behind ORDER BY.
    pub order: Vec<Order>,
    /// What stands behind FILTER.
    pub only: Option<Expression>,
}

impl Call {
    /// The expressions in it.
    pub fn parts(&self) -> impl Iterator<Item = &Expression> {
        self.values
            .iter()
            .chain(self.order.iter().map(|order| &order.value))
            .chain(&self.only)
    }
}

/// What rows are ordered by.
#[derive(Debug, Clone, PartialEq)]
pub struct Order {
    /// Its value.
    pub value: Expression,
    /// Whether the greatest comes first.
    pub is_descending: bool,
    /// Where nothing comes, if the question says so: first, or last.
    pub nothing_first: Option<bool>,
}

/// One SELECT, or several that UNION and the like put together.
#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    /// Where it stands in the question.
    pub at: usize,
    /// The queries that it gives a name.
    pub with: Vec<Rc<With>>,
    /// The first SELECT.
    pub first: Rc<Select>,
    /// The others.
    pub more: Vec<(Union, Rc<Select>)>,
    /// What stands behind ORDER BY.
    pub order: Rc<[Order]>,
    /// How many rows are wanted, and how many are left out before them.
    pub limit: Limit,
}

/// How many rows are wanted, and how many are left out before them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Limit {
    /// How many.
    pub most: Option<Expression>,
    /// How many before them.
    pub before: Option<Expression>,
}

/// What puts two SELECTs together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Union {
    /// UNION, which leaves out what is there twice.
    Once,
    /// UNION ALL.
    All,
    /// INTERSECT.
    Both,
    /// EXCEPT.
    Without,
}

/// A query that has a name for the ones behind it: `WITH name (columns) AS (query)`.
#[derive(Debug, Clone, PartialEq)]
pub struct With {
    /// Where it stands in the question.
    pub at: usize,
    /// Its name.
    pub name: String,
    /// The names of its columns, if they stand there.
    pub columns: Option<Vec<String>>,
    /// The query.
    pub query: Query,
}

/// One SELECT.
#[derive(Debug, Clone, PartialEq)]
pub struct Select {
    /// Where it stands in the question.
    pub at: usize,
    /// Whether DISTINCT stands behind it.
    pub is_distinct: bool,
    /// What it gives.
    pub results: Vec<Result>,
    /// What it reads.
    pub from: Option<Origin>,
    /// What stands behind WHERE.
    pub only: Option<Expression>,
    /// What stands behind GROUP BY.
    pub group: Vec<Expression>,
    /// What stands behind HAVING.
    pub having: Option<Expression>,
}

/// A column of the answer, or all columns that a table has.
#[derive(Debug, Clone, PartialEq)]
pub enum Result {
    /// A column.
    One {
        /// Its value.
        value: Rc<Expression>,
        /// What it is called.
        name: String,
        /// Whether the question gives it that name.
        is_named: bool,
    },
    /// A *.
    All {
        /// Where it stands in the question.
        at: usize,
        /// The table whose columns are meant, if it says so.
        table: Option<String>,
    },
}

/// A row of VALUES.
#[derive(Debug, Clone, PartialEq)]
pub struct Given {
    /// Where it stands in the question.
    pub at: usize,
    /// The values.
    pub values: Vec<Expression>,
}

/// Which rows a join keeps that have no other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Joins {
    /// None.
    Inner,
    /// Those of the left side.
    Left,
    /// Those of the right side.
    Right,
    /// Those of both.
    Full,
}

/// Where rows come from.
#[derive(Debug, Clone, PartialEq)]
pub struct Origin {
    /// Where it stands in the question.
    pub at: usize,
    /// How many joins stand in one another in it.
    pub height: usize,
    /// What it is.
    pub kind: Reads,
}

/// What rows come from.
#[derive(Debug, Clone, PartialEq)]
pub enum Reads {
    /// A table.
    Table {
        /// The name of its file, if it stands before it.
        file: Option<String>,
        /// What it is called.
        name: String,
        /// Another name for it.
        alias: Option<String>,
    },
    /// A query.
    Query(Box<Query>, Option<String>),
    /// The rows of VALUES. They are a table that stands in the question itself.
    Values(Vec<Given>),
    /// Two that are joined.
    Join(Box<Join>),
}

/// Two tables that are joined.
#[derive(Debug, Clone, PartialEq)]
pub struct Join {
    /// Which rows it keeps that have no other.
    pub how: Joins,
    /// The one before JOIN.
    pub left: Origin,
    /// The one behind it.
    pub right: Origin,
    /// What stands behind ON.
    pub on: Option<Expression>,
    /// What stands behind USING.
    pub using: Vec<String>,
    /// Whether NATURAL stands before it.
    pub is_natural: bool,
}

impl Origin {
    /// Something at a place in the question.
    pub fn new(at: usize, kind: Reads) -> Read<Self> {
        let inside = if let Reads::Join(join) = &kind {
            join.left.height.max(join.right.height)
        } else {
            0
        };
        if inside >= HIGHEST {
            return Err(too_deep(at, HIGHEST));
        }
        Ok(Self {
            at,
            height: inside + 1,
            kind,
        })
    }
}
