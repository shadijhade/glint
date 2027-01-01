//! The dictionaries of an Arrow file. They have values that stand in the columns only by their numbers.

use super::cells::cells_of;
use super::flat::Flat;
use super::schema::Field;
use super::vectors::{Vector, vectors_of};
use crate::data::blocks::Reading;
use crate::data::broken::{broken, too_large};
use crate::data::memory::Memory;
use crate::data::values::{Cell, weight_of};
use glint_plugin::fault::Done;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// How many values can come at once. All of them stay in memory.
const MOST: u64 = 1 << 22;

/// The dictionaries so far, by their numbers.
pub struct Dictionaries {
    fields: Vec<Arc<Field>>,
    all: RefCell<HashMap<i64, Dictionary>>,
}

/// The values so far, and those that nobody has read yet.
#[derive(Default)]
struct Dictionary {
    values: Rc<Vec<Cell>>,
    unread: Vec<Vector>,
    memory: Memory,
}

impl Dictionaries {
    /// Keeps those of these fields as they come.
    #[must_use]
    pub fn new(fields: Vec<Arc<Field>>) -> Self {
        Self {
            fields,
            all: RefCell::default(),
        }
    }

    /// The values of the dictionary with this number. They are read once somebody needs them.
    pub fn read(&self, id: i64) -> Done<Rc<Vec<Cell>>> {
        let unread = match self.all.borrow_mut().get_mut(&id) {
            // Where all values are nothing, the file doesn't need to have one.
            None => return Ok(Rc::default()),
            Some(dictionary) => std::mem::take(&mut dictionary.unread),
        };
        let mut more = Vec::new();
        for vector in unread {
            more.extend(cells_of(&vector, 0, vector.length, self)?);
        }
        let mut all = self.all.borrow_mut();
        let dictionary = all.entry(id).or_default();
        if !more.is_empty() {
            dictionary.memory.grow(weight_of(&more))?;
            Rc::make_mut(&mut dictionary.values).extend(more);
        }
        Ok(Rc::clone(&dictionary.values))
    }

    /// Takes the message of a dictionary. It can have all values, or more of them.
    pub fn add(&self, content: &Flat, file: &Reading, body: u64) -> Done {
        let id = content.number_in(0, 8, 0)?;
        let batch = content.table_in(1)?.ok_or_else(broken)?;
        let field = values_of(&self.fields, id).ok_or_else(broken)?;
        let vector = vectors_of(&[field], &batch, file, body)?.pop().ok_or_else(broken)?;
        if vector.length > MOST {
            return Err(too_large());
        }
        let is_more = content.number_in(2, 1, 0)? != 0;
        let mut all = self.all.borrow_mut();
        let dictionary = all.entry(id).or_default();
        if !is_more {
            *dictionary = Dictionary::default();
        }
        dictionary.unread.push(vector);
        Ok(())
    }
}

/// The field for the values of a dictionary, wherever it is used.
fn values_of(fields: &[Arc<Field>], id: i64) -> Option<Arc<Field>> {
    fields.iter().find_map(|field| match &field.dictionary {
        Some((own, _)) if *own == id => Some(Arc::new(Field {
            dictionary: None,
            ..Field::clone(field)
        })),
        _ => values_of(&field.fields, id),
    })
}
