//! Remembers what was asked for last.

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;

/// A memory for so many things. What was asked for longest ago is forgotten first.
pub struct Kept<K, V> {
    most: usize,
    all: HashMap<K, (u64, V)>,
    /// The keys by when they were asked for.
    order: BTreeMap<u64, K>,
    last: u64,
}

impl<K: Hash + Eq + Clone, V: Clone> Kept<K, V> {
    /// An empty one for `most` things.
    #[must_use]
    pub fn new(most: usize) -> Self {
        Self {
            most,
            all: HashMap::new(),
            order: BTreeMap::new(),
            last: 0,
        }
    }

    /// What it has by this key.
    pub fn get(&mut self, key: &K) -> Option<V> {
        let (when, value) = self.all.get_mut(key)?;
        self.last += 1;
        self.order.remove(when);
        self.order.insert(self.last, key.clone());
        *when = self.last;
        Some(value.clone())
    }

    /// Keeps something by this key.
    pub fn put(&mut self, key: K, value: V) {
        self.last += 1;
        if let Some((when, _)) = self.all.insert(key.clone(), (self.last, value)) {
            self.order.remove(&when);
        }
        self.order.insert(self.last, key);
        while self.all.len() > self.most
            && let Some((_, oldest)) = self.order.pop_first()
        {
            self.all.remove(&oldest);
        }
    }
}
