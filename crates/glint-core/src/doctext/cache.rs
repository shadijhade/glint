//! The texts of documents read this session, kept in memory so that searching them again reads none.

use super::Lines;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

const CACHE_BUDGET: usize = 256 << 20;

type Key = (OsString, u64, Option<SystemTime>);

/// Texts read this session, by path, size and date, the least recently used dropped past the budget.
struct Cache {
    texts: HashMap<Key, (Arc<Lines>, u64)>,
    bytes: usize,
    clock: u64,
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

pub(super) fn cached(key: &Key) -> Option<Arc<Lines>> {
    let mut guard = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    let cache = guard.as_mut()?;
    cache.clock += 1;
    let clock = cache.clock;
    cache.texts.get_mut(key).map(|(lines, used)| {
        *used = clock;
        lines.clone()
    })
}

pub(super) fn remember(key: Key, lines: Arc<Lines>) {
    let mut guard = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    let cache = guard.get_or_insert_with(|| Cache {
        texts: HashMap::new(),
        bytes: 0,
        clock: 0,
    });
    cache.clock += 1;
    cache.bytes += weight(&lines);
    if let Some((old, _)) = cache.texts.insert(key, (lines, cache.clock)) {
        cache.bytes = cache.bytes.saturating_sub(weight(&old));
    }
    while cache.bytes > CACHE_BUDGET && cache.texts.len() > 1 {
        let Some(oldest) = cache
            .texts
            .iter()
            .min_by_key(|(_, (_, used))| *used)
            .map(|(k, _)| k.clone())
        else {
            break;
        };
        if let Some((lines, _)) = cache.texts.remove(&oldest) {
            cache.bytes = cache.bytes.saturating_sub(weight(&lines));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Eviction is by weight, so a document with no lines must weigh something too.
    #[test]
    fn an_entry_with_no_text_still_weighs() {
        assert!(weight(&Lines::new()) >= ENTRY);
    }
}
