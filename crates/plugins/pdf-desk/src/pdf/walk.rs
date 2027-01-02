//! Goes through all that a document leads to.

use super::draft::Draft;
use super::value::{Key, Ref, Value};
use glint_plugin::fault::Done;
use std::collections::HashSet;

/// Gives `each` of the objects that `from` leads to, each of them once, and never before one that leads to it.
pub fn each_object(draft: &Draft, from: &Value, mut each: impl FnMut(&Ref, &Value) -> Done) -> Done {
    let mut found = Found::default();
    found.look(draft, from);
    // There get to be more of them on the way.
    let mut next = 0;
    while let Some(reference) = found.all.get(next).cloned() {
        next += 1;
        let value = draft.value_of(&reference)?;
        each(&reference, &value)?;
        found.look(draft, &value);
    }
    Ok(())
}

/// The same for all that the document has.
pub fn each_of(draft: &Draft, each: impl FnMut(&Ref, &Value) -> Done) -> Done {
    each_object(draft, &Value::Dict(draft.trailer.clone()), each)
}

#[derive(Default)]
struct Found {
    seen: HashSet<Key>,
    all: Vec<Ref>,
}

impl Found {
    fn look(&mut self, draft: &Draft, value: &Value) {
        match value {
            Value::Ref(reference) => {
                if let Some(place) = draft.place_of(reference)
                    && self.seen.insert(place.key())
                {
                    self.all.push(place);
                }
            }
            Value::Stream(stream) => stream.dict.iter().for_each(|(_, value)| self.look(draft, value)),
            Value::Dict(dict) => dict.iter().for_each(|(_, value)| self.look(draft, value)),
            Value::List(list) => list.iter().for_each(|value| self.look(draft, value)),
            _ => {}
        }
    }
}
