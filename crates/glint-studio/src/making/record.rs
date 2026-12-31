//! Things by their names, in the order in which they came: what an object is in a script. A name that gets another
//! thing keeps its place, and a new one comes last.

use serde_json::{Map, Value as Json};

/// Things by their names, in the order in which they came.
#[derive(Debug, Clone, PartialEq)]
pub struct Record<Of> {
    entries: Vec<(String, Of)>,
}

impl<Of> Default for Record<Of> {
    fn default() -> Self {
        Self { entries: Vec::new() }
    }
}

impl<Of> Record<Of> {
    /// One with nothing in it.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// What `key` names.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Of> {
        self.entries
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    /// The same, to change it.
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Of> {
        self.entries
            .iter_mut()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    /// Whether `key` names something.
    #[must_use]
    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// From now on `key` names `value`. A key that named something keeps its place.
    pub fn set(&mut self, key: impl Into<String>, value: Of) {
        let key = key.into();
        match self.get_mut(&key) {
            Some(there) => *there = value,
            None => self.entries.push((key, value)),
        }
    }

    /// The same, and gives the record back.
    #[must_use]
    pub fn with(mut self, key: impl Into<String>, value: Of) -> Self {
        self.set(key, value);
        self
    }

    /// From now on `key` names nothing. The others keep their order.
    pub fn remove(&mut self, key: &str) -> Option<Of> {
        let at = self.entries.iter().position(|(name, _)| name == key)?;
        Some(self.entries.remove(at).1)
    }

    /// The names, in their order.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(key, _)| key.as_str())
    }

    /// What they name, in their order.
    pub fn values(&self) -> impl Iterator<Item = &Of> {
        self.entries.iter().map(|(_, value)| value)
    }

    /// Each name with what it names, in their order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Of)> {
        self.entries.iter().map(|(key, value)| (key.as_str(), value))
    }

    /// How many names there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether there is none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Only those for which `keeps` says so.
    pub fn retain(&mut self, mut keeps: impl FnMut(&str, &Of) -> bool) {
        self.entries.retain(|(key, value)| keeps(key, value));
    }
}

impl<Of: Clone> Record<Of> {
    /// This with all of `other` in it too, as `{ ...this, ...other }` is in a script.
    #[must_use]
    pub fn merged(&self, other: &Self) -> Self {
        let mut all = self.clone();
        for (key, value) in other.iter() {
            all.set(key, value.clone());
        }
        all
    }
}

impl<Key: Into<String>, Of> FromIterator<(Key, Of)> for Record<Of> {
    fn from_iter<All: IntoIterator<Item = (Key, Of)>>(all: All) -> Self {
        let mut record = Self::new();
        for (key, value) in all {
            record.set(key, value);
        }
        record
    }
}

impl<Of> IntoIterator for Record<Of> {
    type Item = (String, Of);
    type IntoIter = std::vec::IntoIter<(String, Of)>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.into_iter()
    }
}

impl Record<String> {
    /// The texts of an object of JSON. What is no text there is left out.
    #[must_use]
    pub fn of_texts(map: &Map<String, Json>) -> Self {
        map.iter()
            .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
            .collect()
    }

    /// As an object of JSON.
    #[must_use]
    pub fn to_json(&self) -> Map<String, Json> {
        self.iter()
            .map(|(key, value)| (key.to_owned(), Json::from(value.as_str())))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_keeps_its_place_and_a_new_one_comes_last() {
        let mut record: Record<i32> = [("b", 1), ("a", 2)].into_iter().collect();
        record.set("b", 3);
        record.set("c", 4);
        assert_eq!(record.iter().collect::<Vec<_>>(), [("b", &3), ("a", &2), ("c", &4)]);
        assert_eq!(
            (record.remove("a"), record.remove("a"), record.len()),
            (Some(2), None, 2)
        );
        let merged = record.merged(&[("d", 5), ("b", 6)].into_iter().collect());
        assert_eq!(merged.keys().collect::<Vec<_>>(), ["b", "c", "d"]);
        assert_eq!(
            (merged.get("b"), merged.has("x"), Record::<i32>::new().is_empty()),
            (Some(&6), false, true)
        );
    }
}
