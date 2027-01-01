//! The trees in which a `SQLite` database keeps its tables. Each page of one leads to those below it, or has the rows.

use super::pages::Database;
use crate::data::blocks::{Part, Reading};
use crate::data::broken::broken;
use glint_plugin::fault::Done;

/// Cells that follow one another on a page. Each has a row, and begins at one of the `places`.
#[derive(Debug, Clone)]
pub struct Cells {
    /// The page.
    pub page: Part,
    /// Where they begin on it.
    pub places: Vec<usize>,
}

/// What kinds of pages there are. A table without a rowid is kept in the tree of an index.
const INNER_INDEX: u8 = 2;
const INNER_TABLE: u8 = 5;
const LEAF_INDEX: u8 = 10;
const LEAF_TABLE: u8 = 13;

/// How many pages can stand above one another. `SQLite` has this limit too.
const DEEPEST: usize = 20;

/// How many pages are read first. It is twice as many each time after that, as many people want only the first rows.
const FIRST: usize = 8;

/// A page to go to, with the cell of the page above that stands behind everything on it and below it.
struct Step {
    number: u64,
    behind: Option<Cells>,
}

/// The pages below one page.
struct Level {
    /// Those that weren't read yet, and those that were and that nobody has looked at, both with the next one last.
    steps: Vec<Step>,
    read: Vec<(Part, Step)>,
    /// What comes once all of them are through.
    behind: Option<Cells>,
}

/// Goes through all cells of a tree in their order.
pub struct Tree {
    file: Reading,
    database: Database,
    levels: Vec<Level>,
    /// The cell that comes behind those that were given last.
    behind: Option<Cells>,
    seen: u64,
    most: usize,
}

/// What a page is: cells with rows, or ways to other pages.
enum Content {
    Leaf(Cells),
    Inner(Vec<Step>),
}

impl Tree {
    /// Begins with the page that has all others below it.
    #[must_use]
    pub fn new(file: &Reading, database: Database, root: u64) -> Self {
        let root = Step {
            number: root,
            behind: None,
        };
        Self {
            file: file.clone(),
            database,
            levels: vec![Level {
                steps: vec![root],
                read: Vec::new(),
                behind: None,
            }],
            behind: None,
            seen: 0,
            most: FIRST.min(database.portion),
        }
    }

    /// The next cells, until there are none.
    pub fn cells(&mut self) -> Done<Option<Cells>> {
        loop {
            if let Some(cells) = self.behind.take() {
                return Ok(Some(cells));
            }
            let depth = self.levels.len();
            let Some(level) = self.levels.last_mut() else {
                return Ok(None);
            };
            if let Some((page, Step { number, behind })) = level.read.pop() {
                match content_of(page, number)? {
                    Content::Leaf(cells) => {
                        self.behind = behind;
                        return Ok(Some(cells));
                    }
                    Content::Inner(steps) => self.levels.push(Level {
                        steps,
                        read: Vec::new(),
                        behind,
                    }),
                }
            } else if level.steps.is_empty() {
                self.behind = self.levels.pop().and_then(|level| level.behind);
            } else {
                let some = level.steps.split_off(level.steps.len().saturating_sub(self.most));
                self.seen += some.len() as u64;
                self.most = (self.most * 2).min(self.database.portion);
                // A broken tree can lead back to where it came from.
                if depth > DEEPEST || self.seen > self.database.count {
                    return Err(broken());
                }
                let numbers: Vec<u64> = some.iter().map(|step| step.number).collect();
                let pages = self.database.read(&self.file, &numbers)?;
                level.read = pages.into_iter().zip(some).collect();
            }
        }
    }
}

fn content_of(page: Part, number: u64) -> Done<Content> {
    // On the first page, the head of the file comes before all else.
    let head = if number == 1 { 100 } else { 0 };
    let short = |at: usize| -> Done<usize> {
        let bytes = page.get(at..).and_then(<[u8]>::first_chunk).ok_or_else(broken)?;
        Ok(usize::from(u16::from_be_bytes(*bytes)))
    };
    let whole = |at: usize| -> Done<u64> {
        let bytes = page.get(at..).and_then(<[u8]>::first_chunk).ok_or_else(broken)?;
        Ok(u64::from(u32::from_be_bytes(*bytes)))
    };
    let kind = *page.get(head).ok_or_else(broken)?;
    let is_leaf = matches!(kind, LEAF_TABLE | LEAF_INDEX);
    if !is_leaf && !matches!(kind, INNER_TABLE | INNER_INDEX) {
        return Err(broken());
    }
    let first = head + if is_leaf { 8 } else { 12 };
    let count = short(head + 3)?;
    let places = (0..count)
        .map(|index| short(first + index * 2))
        .collect::<Done<Vec<_>>>()?;
    if is_leaf {
        return Ok(Content::Leaf(Cells { page, places }));
    }
    // The next step stands last.
    let mut steps = vec![Step {
        number: whole(head + 8)?,
        behind: None,
    }];
    for place in places.iter().rev() {
        steps.push(Step {
            number: whole(*place)?,
            // What the inner pages of a table have besides that are only numbers of rows.
            behind: (kind == INNER_INDEX).then(|| Cells {
                page: page.clone(),
                places: vec![place + 4],
            }),
        });
    }
    Ok(Content::Inner(steps))
}
