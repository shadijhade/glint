//! The texts of documents read this session, kept in memory so that searching them again reads none. A text that no
//! search asked for goes after a while ([`REST`]), so the texts of a folder that was searched are not held for as
//! long as Glint runs.

use super::Lines;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

const CACHE_BUDGET: usize = 256 << 20;
/// What is left once room was made past the budget: the least recently used go many at a time, in one pass over
/// the texts, not in a pass for each.
const AFTER_ROOM: usize = CACHE_BUDGET / 8 * 7;
/// How often the texts that no search asked for since the time before are let go of ([`Cache::let_go_unused`]): a
/// text stays for one to two of these after its last use. Long, because reading the documents is what a Documents
/// search takes its time for: one worded again after a look at what it found still reads none.
const REST: Duration = Duration::from_mins(15);

type Key = (OsString, u64, Option<SystemTime>);

/// Texts read this session, by path, size and date, the least recently used dropped past the budget.
#[derive(Default)]
struct Cache {
    texts: HashMap<Key, (Arc<Lines>, u64)>,
    bytes: usize,
    clock: u64,
    /// `clock` as it was when [`Cache::let_go_unused`] last ran.
    rested: u64,
    /// The rounds of [`Cache::let_go_unused`] are under way.
    resting: bool,
}

impl Cache {
    /// Keeps `lines` as the text of `key`, used now.
    fn put(&mut self, key: Key, lines: Arc<Lines>) {
        self.clock += 1;
        self.bytes += weight(&lines);
        if let Some((old, _)) = self.texts.insert(key, (lines, self.clock)) {
            self.bytes = self.bytes.saturating_sub(weight(&old));
        }
    }

    /// Past `budget`, takes out the least recently used texts until `left` is left, and never the newest.
    fn make_room(&mut self, budget: usize, left: usize) -> Vec<Arc<Lines>> {
        if self.bytes <= budget {
            return Vec::new();
        }
        let mut oldest_first: Vec<(u64, Key)> =
            self.texts.iter().map(|(key, (_, used))| (*used, key.clone())).collect();
        oldest_first.sort_unstable_by_key(|(used, _)| *used);
        oldest_first.pop();
        let mut gone = Vec::new();
        for (_, key) in oldest_first {
            if self.bytes <= left {
                break;
            }
            if let Some((lines, _)) = self.texts.remove(&key) {
                self.bytes = self.bytes.saturating_sub(weight(&lines));
                gone.push(lines);
            }
        }
        gone
    }

    /// Takes out the texts that were neither kept nor read since the call before this one.
    fn let_go_unused(&mut self) -> Vec<Arc<Lines>> {
        let before = std::mem::replace(&mut self.rested, self.clock);
        let mut gone = Vec::new();
        let mut freed = 0;
        self.texts.retain(|_, (lines, used)| {
            let stays = *used > before;
            if !stays {
                freed += weight(lines);
                gone.push(lines.clone());
            }
            stays
        });
        self.bytes = self.bytes.saturating_sub(freed);
        gone
    }
}

/// Shared by every Documents search in the session, whichever tab starts it.
static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

pub(super) fn key_of(path: &Path) -> Option<Key> {
    let meta = std::fs::metadata(path).ok()?;
    Some((
        crate::fsx::lowercase(path.as_os_str()),
        meta.len(),
        meta.modified().ok(),
    ))
}

/// What an entry costs besides its text: the key, the `Arc` and the map's slot.
const ENTRY: usize = 128;

fn weight(lines: &Lines) -> usize {
    // An entry of no lines still holds the document's place in the map, so it weighs something.
    ENTRY + lines.iter().map(|(l, t)| l.len() + t.len() + 48).sum::<usize>()
}

fn cache() -> MutexGuard<'static, Option<Cache>> {
    CACHE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn cached(key: &Key) -> Option<Arc<Lines>> {
    let mut guard = cache();
    let cache = guard.as_mut()?;
    cache.clock += 1;
    let clock = cache.clock;
    cache.texts.get_mut(key).map(|(lines, used)| {
        *used = clock;
        lines.clone()
    })
}

pub(super) fn remember(key: Key, lines: Arc<Lines>) {
    let (gone, rests) = {
        let mut guard = cache();
        let cache = guard.get_or_insert_with(Cache::default);
        cache.put(key, lines);
        let gone = cache.make_room(CACHE_BUDGET, AFTER_ROOM);
        (gone, std::mem::replace(&mut cache.resting, true))
    };
    // Freed once the lock is let go of.
    drop(gone);
    if !rests {
        crate::host::async_runtime::rounds(REST, rest);
    }
}

/// A round of the cache's rest. Whether texts are still kept, for another round.
fn rest() -> bool {
    let (gone, more) = {
        let mut guard = cache();
        let Some(cache) = guard.as_mut() else {
            return false;
        };
        let gone = cache.let_go_unused();
        cache.resting = !cache.texts.is_empty();
        (gone, cache.resting)
    };
    drop(gone);
    more
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Eviction is by weight, so a document with no lines must weigh something too.
    #[test]
    fn an_entry_with_no_text_still_weighs() {
        assert!(weight(&Lines::new()) >= ENTRY);
    }

    fn key(name: &str) -> Key {
        (name.into(), 0, None)
    }

    /// A text of one line of `len` letters.
    fn text(len: usize) -> Arc<Lines> {
        Arc::new(vec![(String::new(), "a".repeat(len))])
    }

    fn kept(cache: &Cache) -> Vec<String> {
        let mut names: Vec<String> = cache
            .texts
            .keys()
            .map(|(name, ..)| name.to_str().expect("text").to_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn past_the_budget_the_least_recently_used_go_until_room_is_left() {
        let mut cache = Cache::default();
        for name in ["a", "b", "c", "d"] {
            cache.put(key(name), text(1000));
        }
        let each = weight(&text(1000));
        assert!(
            cache.make_room(4 * each, each).is_empty(),
            "within the budget nothing goes"
        );
        // Read again, so "a" is the most recently used but one.
        cache.clock += 1;
        cache.texts.get_mut(&key("a")).expect("kept").1 = cache.clock;
        cache.put(key("e"), text(1000));
        let gone = cache.make_room(4 * each, 2 * each);
        assert_eq!(gone.len(), 3);
        assert_eq!(kept(&cache), ["a", "e"]);
        assert_eq!(cache.bytes, 2 * each);
    }

    #[test]
    fn the_newest_text_stays_whatever_it_weighs() {
        let mut cache = Cache::default();
        cache.put(key("small"), text(10));
        cache.put(key("big"), text(100_000));
        let gone = cache.make_room(1000, 500);
        assert_eq!(gone.len(), 1);
        assert_eq!(kept(&cache), ["big"]);
    }

    #[test]
    fn a_text_goes_once_nothing_asked_for_it_between_two_rounds() {
        let mut cache = Cache::default();
        cache.put(key("a"), text(10));
        cache.put(key("b"), text(10));
        assert!(cache.let_go_unused().is_empty(), "kept since the round before");
        // "b" is read between the rounds.
        cache.clock += 1;
        cache.texts.get_mut(&key("b")).expect("kept").1 = cache.clock;
        assert_eq!(cache.let_go_unused().len(), 1);
        assert_eq!(kept(&cache), ["b"]);
        assert_eq!(cache.bytes, weight(&text(10)));
        assert_eq!(cache.let_go_unused().len(), 1);
        assert_eq!((cache.texts.len(), cache.bytes), (0, 0));
    }
}
