//! What each reader gives of a file: tables with columns, and their rows in pieces.

use super::blocks::Reading;
use super::piece::Rows;
use super::values::Cell;
use glint_plugin::fault::Done;
use std::sync::Arc;

/// What the type of a column does to the values that are compared with it in SQL.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Affinity {
    /// That of an expression: nothing.
    #[default]
    None,
    /// Nothing either, for a column.
    Blob,
    /// Numbers become texts.
    Text,
    /// Texts become numbers.
    Numeric,
    /// The same.
    Integer,
    /// The same, and whole numbers become real ones.
    Real,
    /// Texts such as "true" are yes or no.
    Boolean,
    /// A text is a number with all of its digits, however many there are.
    Long,
}

/// How texts compare.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Collation {
    /// As they are.
    #[default]
    Binary,
    /// Capitals are the same as small letters.
    NoCase,
    /// Spaces at the end don't count.
    RTrim,
}

/// A column of a table.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Column {
    /// What it is called.
    pub name: String,
    /// Its type in the words of the file. It is empty where the file says none.
    pub type_name: String,
    /// What the type does to comparisons.
    pub affinity: Affinity,
    /// How its texts compare, if the file says so.
    pub collation: Option<Collation>,
}

/// What can give the rows of a table.
pub trait Holds: Send + Sync {
    /// The rows in the order of the file. Each has the values of the columns that are asked for, in that order. Nothing else
    /// is read, as far as the format allows that.
    ///
    /// # Errors
    ///
    /// When the file is broken at its beginning.
    fn rows(&self, file: &Reading, columns: &[usize]) -> Done<Rows>;
}

/// A table of a file.
#[derive(Clone)]
pub struct Table {
    /// It is empty where the file has no name for its only table. Then the table is called as the file is.
    pub name: String,
    /// Its columns.
    pub columns: Vec<Column>,
    /// How many rows there are, if the file says that without being read as a whole.
    pub count: Option<u64>,
    /// Whether its rows have a number that SQL finds as `rowid`. It is the column behind the last one.
    pub has_rowid: bool,
    /// Whether its whole numbers have 64 bits at most, as those of SQL do. In other files there can be longer ones.
    pub has_sql_numbers: bool,
    /// Whether the file has each column by itself, so that some after the others are read as fast as all at once.
    pub is_by_columns: bool,
    /// What gives its rows.
    pub held: Arc<dyn Holds>,
}

impl Table {
    /// A table of which nothing more is known than this.
    pub fn new(name: impl Into<String>, columns: Vec<Column>, held: impl Holds + 'static) -> Self {
        Self {
            name: name.into(),
            columns,
            count: None,
            has_rowid: false,
            has_sql_numbers: false,
            is_by_columns: false,
            held: Arc::new(held),
        }
    }
}

/// What a table or a view is called, and what it is worked out of where the file doesn't hold it as it is.
#[derive(Clone)]
pub enum View {
    /// A table that is worked out from others by a question in the file.
    Asked {
        /// What it is called.
        name: String,
        /// The question.
        question: String,
        /// The names of its columns, where they aren't those of the question.
        columns: Option<Vec<String>>,
    },
    /// A table of which the file holds only some columns, and formulas for the others.
    Formulated {
        /// What it is called.
        name: String,
        /// Its columns, each with the formula that it is worked out of, if it is.
        columns: Vec<(Column, Option<String>)>,
        /// The table with the columns that the file holds.
        held: Table,
    },
}

impl View {
    /// What it is called.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Asked { name, .. } | Self::Formulated { name, .. } => name,
        }
    }
}

/// What is in a file.
#[derive(Clone)]
pub struct Source {
    /// What kind of file it is, such as "`SQLite` 3" or "Parquet".
    pub kind: String,
    /// Its tables.
    pub tables: Vec<Table>,
    /// What SQL has to work out from the tables.
    pub views: Vec<View>,
    /// What else the file says of itself: names, and what stands for them. An empty text isn't shown.
    pub facts: Vec<(String, Cell)>,
    /// What the person should know before trusting what is shown.
    pub notes: Vec<String>,
}
