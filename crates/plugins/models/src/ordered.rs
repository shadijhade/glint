//! A map that gives what is in it in the order in which that came.

use std::collections::HashMap;
use std::hash::Hash;

/// Values by their keys, in the order of these.
#[derive(Debug, Clone)]
pub struct Ordered<Key, Value> {
    places: HashMap<Key, usize>,
    entries: Vec<(Key, Value)>,
}

impl<Key, Value> Default for Ordered<Key, Value> {
    fn default() -> Self {
        Self {
            places: HashMap::new(),
            entries: Vec::new(),
        }
    }
}

impl<Key: Clone + Eq + Hash, Value> Ordered<Key, Value> {
    /// Puts a `value` at its `key`. What was there before gives its place to it.
    pub fn insert(&mut self, key: Key, value: Value) {
        if let Some(place) = self.places.get(&key) {
            self.entries[*place].1 = value;
        } else {
            self.places.insert(key.clone(), self.entries.len());
            self.entries.push((key, value));
        }
    }

    /// What is at a `key`.
    #[must_use]
    pub fn get(&self, key: &Key) -> Option<&Value> {
        Some(&self.entries[*self.places.get(key)?].1)
    }

    /// The same, to be changed.
    pub fn get_mut(&mut self, key: &Key) -> Option<&mut Value> {
        Some(&mut self.entries[*self.places.get(key)?].1)
    }

    /// Whether there is something at a `key`.
    #[must_use]
    pub fn has(&self, key: &Key) -> bool {
        self.places.contains_key(key)
    }

    /// All of it.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &(Key, Value)> {
        self.entries.iter()
    }

    /// All values, to be changed.
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut Value> {
        self.entries.iter_mut().map(|(_, value)| value)
    }

    /// How many there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether there is nothing in it.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
