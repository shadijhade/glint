//! The recently used map that the thumbnail service keeps its pictures and their sizes in.

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;

/// A map that remembers how recently each entry was used.
pub(crate) struct Lru<K, V> {
    map: HashMap<K, (V, u64)>,
    order: BTreeMap<u64, K>,
    tick: u64,
}

impl<K: Hash + Eq + Clone, V> Lru<K, V> {
    pub(crate) fn new() -> Self {
        Lru {
            map: HashMap::new(),
            order: BTreeMap::new(),
            tick: 0,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.map.len()
    }

    pub(crate) fn get(&self, key: &K) -> Option<&V> {
        self.get_by(key)
    }

    /// [`Lru::get`] with any borrowed form of the key.
    pub(crate) fn get_by<Q>(&self, key: &Q) -> Option<&V>
    where
        K: std::borrow::Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.map.get(key).map(|(value, _)| value)
    }

    pub(crate) fn get_mut(&mut self, key: &K) -> Option<&mut V> {
        self.map.get_mut(key).map(|(value, _)| value)
    }

    pub(crate) fn contains(&self, key: &K) -> bool {
        self.map.contains_key(key)
    }

    /// How recent the latest use is: a number that grows with every use.
    pub(crate) fn now(&self) -> u64 {
        self.tick
    }

    /// The entries last used when [`Lru::now`] was `then` or before, the least recently used first.
    pub(crate) fn used_until(&self, then: u64) -> impl Iterator<Item = &K> {
        self.order.range(..=then).map(|(_, key)| key)
    }

    /// Makes `key` the most recently used.
    pub(crate) fn touch(&mut self, key: &K) {
        if let Some((_, tick)) = self.map.get_mut(key) {
            self.order.remove(tick);
            self.tick += 1;
            *tick = self.tick;
            self.order.insert(self.tick, key.clone());
        }
    }

    pub(crate) fn insert(&mut self, key: K, value: V) -> Option<V> {
        self.tick += 1;
        let old = self.map.insert(key.clone(), (value, self.tick));
        if let Some((_, tick)) = &old {
            self.order.remove(tick);
        }
        self.order.insert(self.tick, key);
        old.map(|(value, _)| value)
    }

    pub(crate) fn remove(&mut self, key: &K) -> Option<V> {
        let (value, tick) = self.map.remove(key)?;
        self.order.remove(&tick);
        Some(value)
    }

    /// All entries, in no order. A value can become another one there.
    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = (&K, &mut V)> {
        self.map.iter_mut().map(|(key, (value, _))| (key, value))
    }

    /// Removes the least recently used entry `keep` doesn't want kept.
    pub(crate) fn pop_oldest(&mut self, keep: impl Fn(&K, &V) -> bool) -> Option<(K, V)> {
        let victim = self
            .order
            .values()
            .find(|key| self.map.get(*key).is_some_and(|(value, _)| !keep(key, value)))
            .cloned()?;
        let value = self.remove(&victim)?;
        Some((victim, value))
    }
}
