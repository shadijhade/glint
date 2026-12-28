//! The keys that a person gives Glint's commands, in the place of those that Glint gives them.
//!
//! [`Shortcuts`] is what is saved: the commands whose keys were changed, each with all that it has now. [`Own`] is Glint's
//! own table, and [`Own::in_use`] lays the one over the other. Keys that a person gives to a command do nothing else where
//! it is heard. A command that had them from Glint gives way without a word in the settings, and has them again when they
//! are free. What can't be given at all is a [`Refusal`].

use crate::keys::Keys;
use rules::refused;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

pub use rules::{Refusal, is_for_text};

mod rules;
#[cfg(test)]
mod tests;

/// The most keys that a command has.
pub const MOST_KEYS: usize = 6;

/// Where a key is heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Area {
    /// Anywhere in the window.
    Window,
    /// In the files, however they are shown.
    Files,
    /// In the search box.
    SearchBox,
    /// In Quick Look.
    QuickLook,
    /// In a preview, beside the files or in Quick Look.
    Preview,
    /// Where two files are compared.
    Comparison,
}

impl Area {
    /// The same for the window and the files, which are in it: there a key does one thing. The other areas have keys of
    /// their own, which go before the window's.
    fn shared(self) -> Self {
        if self == Self::Window { Self::Files } else { self }
    }
}

/// The commands whose keys a person changed, by their names, with all the keys that each has. One without any has an empty
/// list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Shortcuts(BTreeMap<String, Vec<Keys>>);

impl Shortcuts {
    /// Whether every command has Glint's own keys.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Lays `others` over these: a command that is in both has the keys that it has there.
    pub fn lay_over(&mut self, others: &Self) {
        let others = others.0.iter().map(|(name, keys)| (name.clone(), keys.clone()));
        self.0.extend(others);
    }
}

/// A file can be written by hand: what can't be read as keys is left out, and a command with nothing else keeps Glint's
/// own. One that this version doesn't know stays in the file.
impl<'de> Deserialize<'de> for Shortcuts {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let Value::Object(saved) = Value::deserialize(deserializer)? else {
            return Err(D::Error::custom("the shortcuts are no list of commands"));
        };
        let mut read = BTreeMap::new();
        for (name, keys) in saved {
            let written = match keys {
                Value::Array(several) => several,
                one => vec![one],
            };
            let had_none = written.is_empty();
            let keys: Vec<Keys> = written
                .into_iter()
                .filter_map(|keys| serde_json::from_value(keys).ok())
                .take(MOST_KEYS)
                .collect();
            if had_none || !keys.is_empty() {
                read.insert(name, keys);
            }
        }
        Ok(Self(read))
    }
}

/// Keys that Glint gives a command.
#[derive(Clone, Debug)]
pub struct OwnKeys {
    /// The command's name.
    pub command: &'static str,
    /// Where they are heard.
    pub area: Area,
    /// The keys.
    pub keys: Keys,
}

/// Keys that do something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InUse {
    /// The command's name.
    pub command: &'static str,
    /// Where they are heard.
    pub area: Area,
    /// The keys.
    pub keys: Keys,
    /// Where they are in Glint's own table. None when only a person gave them to the command.
    pub own: Option<usize>,
}

/// What a command has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assigned {
    /// The command's name.
    pub command: &'static str,
    /// Its keys, each once.
    pub keys: Vec<Keys>,
    /// Whether Glint gives it others.
    pub is_changed: bool,
}

/// Glint's own table.
pub struct Own {
    commands: Vec<&'static str>,
    keys: Vec<OwnKeys>,
    sent: Box<dyn Fn(&Keys) -> Keys>,
}

impl Own {
    /// The table of `keys`, and the `commands` that a person can change, in the order in which two that were given the
    /// same keys come first. A command of `keys` that isn't among them has always those.
    ///
    /// `sent` says what the keyboard sends for keys, as two that are written differently can be one press: a French one
    /// needs Shift for its digits.
    pub fn new(commands: Vec<&'static str>, keys: Vec<OwnKeys>, sent: impl Fn(&Keys) -> Keys + 'static) -> Self {
        Self {
            commands,
            keys,
            sent: Box::new(sent),
        }
    }

    /// All keys that do something, in the table's order. The first of a command is the one to show for it. Those that a
    /// person gave are where the command's own are, and after them all for a command without any.
    #[must_use]
    pub fn in_use(&self, chosen: &Shortcuts) -> Vec<InUse> {
        let mut given: BTreeMap<&str, Vec<InUse>> = BTreeMap::new();
        let mut taken = HashSet::new();
        for &command in &self.commands {
            let Some(choice) = self.choice(chosen, command) else {
                continue;
            };
            let had = given.entry(command).or_default();
            for keys in choice {
                for area in self.areas(command, keys) {
                    if taken.insert((area.shared(), (self.sent)(keys))) {
                        had.push(InUse {
                            command,
                            area,
                            keys: keys.clone(),
                            own: self.place(command, area, keys),
                        });
                    }
                }
            }
        }
        let mut all = Vec::with_capacity(self.keys.len());
        let mut placed = HashSet::new();
        for (at, own) in self.keys.iter().enumerate() {
            if let Some(given) = given.get(own.command) {
                if placed.insert(own.command) {
                    all.extend_from_slice(given);
                }
            } else if !taken.contains(&(own.area.shared(), (self.sent)(&own.keys))) {
                all.push(InUse {
                    command: own.command,
                    area: own.area,
                    keys: own.keys.clone(),
                    own: Some(at),
                });
            }
        }
        let without_own = self.commands.iter().filter(|command| !placed.contains(*command));
        all.extend(without_own.filter_map(|command| given.get(command)).flatten().cloned());
        all
    }

    /// What every command has, in the order of the commands.
    #[must_use]
    pub fn assigned(&self, chosen: &Shortcuts) -> Vec<Assigned> {
        let mut all: HashMap<&str, Vec<Keys>> = HashMap::new();
        for in_use in self.in_use(chosen) {
            let had = all.entry(in_use.command).or_default();
            if !self.has(had, &in_use.keys) {
                had.push(in_use.keys);
            }
        }
        let assigned = self.commands.iter().map(|&command| {
            let keys = all.remove(command).unwrap_or_default();
            Assigned {
                command,
                is_changed: !self.are_same(&keys, &self.own_keys(command)),
                keys,
            }
        });
        assigned.collect()
    }

    /// The keys that `command` has, each once.
    fn keys_of(&self, chosen: &Shortcuts, command: &str) -> Vec<Keys> {
        let all = self.in_use(chosen).into_iter();
        self.once(all.filter(|in_use| in_use.command == command).map(|in_use| in_use.keys))
    }

    /// Why a person can't give `keys` to `command`. What Glint gives it, it can have.
    #[must_use]
    pub fn refusal(&self, command: &str, keys: &Keys) -> Option<Refusal> {
        if self.has(&self.own_keys(command), keys) {
            return None;
        }
        let is_for_a_part = || !self.homes(command).iter().any(|home| home.shared() == Area::Files);
        refused(keys).or_else(|| (is_for_text(keys) && is_for_a_part()).then_some(Refusal::Edits))
    }

    /// The other commands that have `keys` where `command` would be heard with them.
    #[must_use]
    pub fn owners(&self, chosen: &Shortcuts, command: &str, keys: &Keys) -> Vec<&'static str> {
        let areas = self.areas(command, keys);
        let mut owners = Vec::new();
        for other in self.in_use(chosen) {
            let meets = areas.iter().any(|area| area.shared() == other.area.shared());
            if meets && other.command != command && self.is_one(&other.keys, keys) && !owners.contains(&other.command) {
                owners.push(other.command);
            }
        }
        owners
    }

    /// Gives `keys` to `command`: in the place of the `old` ones, or beside all that it has. No other command has them then.
    pub fn give(&self, chosen: &mut Shortcuts, command: &'static str, keys: &Keys, old: Option<&Keys>) {
        let mut has = self.keys_of(chosen, command);
        match old.and_then(|old| has.iter_mut().find(|had| self.is_one(had, old))) {
            Some(had) => had.clone_from(keys),
            None => has.push(keys.clone()),
        }
        self.free(chosen, command, keys);
        self.set(chosen, command, self.once(has.into_iter()));
    }

    /// Takes `keys` from `command`.
    pub fn take(&self, chosen: &mut Shortcuts, command: &'static str, keys: &Keys) {
        let mut has = self.keys_of(chosen, command);
        has.retain(|had| !self.is_one(had, keys));
        self.set(chosen, command, has);
    }

    /// Gives `command` the keys that it has from Glint again. A command that a person gave one of them to loses it.
    pub fn put_back(&self, chosen: &mut Shortcuts, command: &'static str) {
        chosen.0.remove(command);
        for keys in self.own_keys(command) {
            self.free(chosen, command, &keys);
        }
    }

    /// Takes `keys` out of the lists of the other commands, where `command` is heard with them.
    fn free(&self, chosen: &mut Shortcuts, command: &str, keys: &Keys) {
        let areas = self.areas(command, keys);
        for &other in self.commands.iter().filter(|other| **other != command) {
            let Some(choice) = self.choice(chosen, other) else {
                continue;
            };
            let there = self.areas(other, keys);
            let meet = there
                .iter()
                .any(|there| areas.iter().any(|area| area.shared() == there.shared()));
            if meet && choice.iter().any(|had| self.is_one(had, keys)) {
                let left = choice
                    .into_iter()
                    .filter(|had| !self.is_one(had, keys))
                    .cloned()
                    .collect();
                self.set(chosen, other, left);
            }
        }
    }

    /// Has `command` have these `keys`. There is nothing to save when they are Glint's.
    fn set(&self, chosen: &mut Shortcuts, command: &str, keys: Vec<Keys>) {
        if self.are_same(&keys, &self.own_keys(command)) {
            chosen.0.remove(command);
        } else {
            chosen.0.insert(command.to_owned(), keys);
        }
    }

    /// The keys that a person gave `command`, without those that it can't have. None when it has Glint's own: nothing was
    /// said about it, or nothing that can be.
    fn choice<'a>(&self, chosen: &'a Shortcuts, command: &str) -> Option<Vec<&'a Keys>> {
        let all = chosen.0.get(command)?;
        let can_be: Vec<&Keys> = all
            .iter()
            .filter(|keys| self.refusal(command, keys).is_none())
            .collect();
        (all.is_empty() || !can_be.is_empty()).then_some(can_be)
    }

    /// The areas that `command` has keys of Glint's own in. That is the window for one without any, as it is for one with
    /// some in the window and some in the files.
    fn homes(&self, command: &str) -> Vec<Area> {
        let mut homes: Vec<Area> = Vec::new();
        for area in self.of(command).map(|(_, own)| own.area) {
            match homes.iter_mut().find(|home| home.shared() == area.shared()) {
                Some(home) if area == Area::Window => *home = area,
                Some(_) => {}
                None => homes.push(area),
            }
        }
        if homes.is_empty() {
            homes.push(Area::Window);
        }
        homes
    }

    /// Where `command` is heard with `keys`. Keys that a text box needs are heard in the files alone, and in a part of the
    /// window only if Glint has them there.
    fn areas(&self, command: &str, keys: &Keys) -> Vec<Area> {
        let is_for_text = is_for_text(keys);
        let mut areas = self.homes(command);
        areas.retain(|area| !is_for_text || area.shared() == Area::Files || self.place(command, *area, keys).is_some());
        if is_for_text && let Some(area) = areas.iter_mut().find(|area| **area == Area::Window) {
            *area = Area::Files;
        }
        areas
    }

    /// Where Glint's own table has `keys` for `command` in this `area`.
    fn place(&self, command: &str, area: Area, keys: &Keys) -> Option<usize> {
        let mut own = self.of(command);
        own.find(|(_, own)| own.area == area && self.is_one(&own.keys, keys))
            .map(|(at, _)| at)
    }

    /// The rows of `command` in Glint's own table, with their places in it.
    fn of(&self, command: &str) -> impl Iterator<Item = (usize, &OwnKeys)> {
        self.keys
            .iter()
            .enumerate()
            .filter(move |(_, own)| own.command == command)
    }

    /// The keys that `command` has from Glint, each once.
    #[must_use]
    pub fn own_keys(&self, command: &str) -> Vec<Keys> {
        self.once(self.of(command).map(|(_, own)| own.keys.clone()))
    }

    fn once(&self, keys: impl Iterator<Item = Keys>) -> Vec<Keys> {
        let mut seen = HashSet::new();
        keys.filter(|keys| seen.insert((self.sent)(keys))).collect()
    }

    /// Whether two are the same press.
    #[must_use]
    pub fn is_one(&self, keys: &Keys, other: &Keys) -> bool {
        keys == other || (self.sent)(keys) == (self.sent)(other)
    }

    /// What the keyboard sends for `keys`.
    #[must_use]
    pub fn sent(&self, keys: &Keys) -> Keys {
        (self.sent)(keys)
    }

    fn has(&self, all: &[Keys], keys: &Keys) -> bool {
        all.iter().any(|had| self.is_one(had, keys))
    }

    fn are_same(&self, some: &[Keys], others: &[Keys]) -> bool {
        some.len() == others.len() && some.iter().all(|keys| self.has(others, keys))
    }
}
