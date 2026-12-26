//! The name arena (storing, folding and compacting names) and the flat per-folder lists of child links.

use super::{IdMap, LINK_FOLDED, LINK_USED, Link, NONE, Tree};
use crate::{num, wtf8};
use glint_query::{fold, fold_lower};
use std::borrow::Cow;

impl Tree {
    /// The name in WTF-8, which is what a path to it is built from.
    #[must_use]
    pub fn name_bytes(&self, id: u32) -> &[u8] {
        let link = &self.links[id as usize];
        &self.names[link.name as usize..link.name as usize + link.len as usize]
    }

    /// The name as text, with U+FFFD for each unpaired surrogate, for showing it.
    #[must_use]
    pub fn name(&self, id: u32) -> Cow<'_, str> {
        wtf8::lossy(self.name_bytes(id))
    }

    /// The name as [`fold`] gives it, kept only for names that aren't ASCII.
    #[must_use]
    pub fn folded(&self, id: u32) -> Option<&[u8]> {
        Tree::folded_in(&self.names, &self.links[id as usize])
    }

    pub(super) fn folded_in<'n>(names: &'n [u8], link: &Link) -> Option<&'n [u8]> {
        if link.flags & LINK_FOLDED == 0 {
            return None;
        }
        let at = link.name as usize + link.len as usize;
        let len = u16::from_le_bytes([names[at], names[at + 1]]) as usize;
        Some(&names[at + 2..at + 2 + len])
    }

    /// Folds anew the copies in `names`, which are in plain lowercase. Each stays where it is, as none gets longer, and
    /// one that links share is folded once.
    pub(crate) fn refold(names: &mut [u8], links: &[Link]) {
        for link in links.iter().filter(|link| link.flags & LINK_USED != 0) {
            let folded = Tree::folded_in(names, link).and_then(|lower| std::str::from_utf8(lower).ok());
            let Some(Cow::Owned(folded)) = folded.map(fold_lower) else {
                continue;
            };
            let at = link.name as usize + link.len as usize;
            names[at..at + 2].copy_from_slice(&u16::try_from(folded.len()).unwrap_or(u16::MAX).to_le_bytes());
            names[at + 2..at + 2 + folded.len()].copy_from_slice(folded.as_bytes());
        }
    }

    /// Arena bytes a link's name takes, its folded copy included.
    pub(super) fn stored_len(names: &[u8], link: &Link) -> usize {
        link.len as usize + Tree::folded_in(names, link).map_or(0, |f| 2 + f.len())
    }

    /// Stores WTF-8 `name`, with a folded copy of its text when it isn't ASCII, which matching reads.
    pub(super) fn push_name(&mut self, name: &[u8]) -> (u32, u16, u16) {
        let at = num::index_u32(self.names.len());
        // NTFS names are at most 255 UTF-16 units, so 765 bytes of WTF-8.
        let name = wtf8::truncated(name, u16::MAX as usize / 4);
        make_room(&mut self.names, 2 + 2 * name.len());
        self.names.extend_from_slice(name);
        let mut flags = LINK_USED;
        if !name.is_ascii() {
            let folded = fold(&wtf8::lossy(name));
            let (folded, _) = folded.split_at(folded.floor_char_boundary(u16::MAX as usize / 4));
            self.names
                .extend_from_slice(&u16::try_from(folded.len()).unwrap_or(u16::MAX).to_le_bytes());
            self.names.extend_from_slice(folded.as_bytes());
            flags |= LINK_FOLDED;
        }
        (at, u16::try_from(name.len()).unwrap_or(u16::MAX), flags)
    }

    /// Whether the name arena has enough dead bytes to be worth compacting.
    #[must_use]
    pub fn needs_compact(&self) -> bool {
        self.garbage >= 1 << 20 && self.garbage >= self.names.len() / 2
    }

    /// Rewrites the name arena when most of it is names that are gone.
    pub fn maybe_compact(&mut self) {
        if self.needs_compact() {
            self.compact();
        }
    }

    /// Rewrites the name arena with only the names in use, and each of them once: links with the same
    /// name share it (a system drive has about three names for every different one).
    pub fn compact(&mut self) {
        let mut names = Vec::with_capacity(self.names.len().saturating_sub(self.garbage));
        // The first link with each different name (its name in `names` already), by the name's hash:
        // open addressing, kept at most three quarters full, pre-sized from live link count.
        let live = self.links.len().saturating_sub(self.free.len());
        let est_distinct = (live / 3).max(1);
        let slots = (est_distinct * 4 / 3 + 1).next_power_of_two().max(1 << 12);
        let mut firsts = vec![NONE; slots];
        let mut different = 0;
        for id in 0..self.links.len() {
            let link = self.links[id];
            if link.flags & LINK_USED == 0 {
                continue;
            }
            let stored = &self.names[link.name as usize..link.name as usize + Tree::stored_len(&self.names, &link)];
            let mut slot = slot_of(stored, firsts.len());
            loop {
                let first = firsts[slot];
                if first == NONE {
                    firsts[slot] = num::index_u32(id);
                    self.links[id].name = num::index_u32(names.len());
                    names.extend_from_slice(stored);
                    different += 1;
                    break;
                }
                // The same name has the same folded copy after it.
                let other = self.links[first as usize];
                let len = link.len as usize;
                if other.len == link.len
                    && other.flags == link.flags
                    && names[other.name as usize..other.name as usize + len] == stored[..len]
                {
                    self.links[id].name = other.name;
                    break;
                }
                slot = (slot + 1) & (firsts.len() - 1);
            }
            if different * 4 > firsts.len() * 3 {
                let mut bigger = vec![NONE; firsts.len() * 2];
                for &first in firsts.iter().filter(|&&f| f != NONE) {
                    let other = &self.links[first as usize];
                    let mut slot = slot_of(
                        &names[other.name as usize..other.name as usize + Tree::stored_len(&names, other)],
                        bigger.len(),
                    );
                    while bigger[slot] != NONE {
                        slot = (slot + 1) & (bigger.len() - 1);
                    }
                    bigger[slot] = first;
                }
                firsts = bigger;
            }
        }
        // A little room for what changes next.
        names.shrink_to(names.len() + names.len() / 16);
        self.names = names;
        self.garbage = 0;
    }
}

/// Each folder's child folders, as links: every list in one array (its length, its room, then its
/// links), so a folder costs no allocation of its own. A list that outgrows its room moves to the end
/// with twice the room, and what lists leave behind is given back once it's most of the array.
#[derive(Default)]
pub(super) struct Kids {
    /// Where each folder's list starts in `lists`.
    pub(super) at: IdMap,
    pub(super) lists: Vec<u32>,
    /// Slots of `lists` no list uses any more.
    pub(super) garbage: usize,
}

impl Kids {
    /// The lists from (folder, child folder's link) pairs; each list in link order.
    pub(super) fn from_pairs(mut pairs: Vec<(u32, u32)>) -> Kids {
        pairs.sort_unstable();
        let folders = pairs.chunk_by(|a, b| a.0 == b.0).count();
        let mut kids = Kids::default();
        kids.at.reserve(folders);
        kids.lists.reserve_exact(pairs.len() + 2 * folders);
        for list in pairs.chunk_by(|a, b| a.0 == b.0) {
            kids.at.insert(list[0].0, num::index_u32(kids.lists.len()));
            kids.lists.extend([num::index_u32(list.len()); 2]);
            kids.lists.extend(list.iter().map(|&(_, link)| link));
        }
        kids
    }

    pub(super) fn of(&self, dir: u32) -> &[u32] {
        self.at.get(&dir).map_or(&[], |&at| {
            let at = at as usize;
            &self.lists[at + 2..at + 2 + self.lists[at] as usize]
        })
    }

    pub(super) fn add(&mut self, dir: u32, link: u32) {
        let (mut at, len, room) = match self.at.get(&dir) {
            Some(&at) => (
                at as usize,
                self.lists[at as usize] as usize,
                self.lists[at as usize + 1] as usize,
            ),
            None => (usize::MAX, 0, 0),
        };
        if len == room {
            let room = (room * 2).max(1);
            make_room(&mut self.lists, 2 + room);
            let moved = self.lists.len();
            if at == usize::MAX {
                self.lists.extend([0, num::index_u32(room)]);
            } else {
                self.lists.extend_from_within(at..at + 2 + len);
                self.lists[moved + 1] = num::index_u32(room);
                self.garbage += 2 + len;
            }
            self.lists.resize(moved + 2 + room, NONE);
            self.at.insert(dir, num::index_u32(moved));
            at = moved;
        }
        self.lists[at + 2 + len] = link;
        self.lists[at] += 1;
        self.maybe_compact();
    }

    pub(super) fn remove(&mut self, dir: u32, link: u32) {
        let Some(&at) = self.at.get(&dir) else { return };
        let at = at as usize;
        let len = self.lists[at] as usize;
        let Some(i) = self.lists[at + 2..at + 2 + len].iter().position(|&l| l == link) else {
            return;
        };
        // The rest keep their order.
        self.lists.copy_within(at + 3 + i..at + 2 + len, at + 2 + i);
        self.lists[at] -= 1;
        if len == 1 {
            self.garbage += 2 + self.lists[at + 1] as usize;
            self.at.remove(&dir);
        }
        self.maybe_compact();
    }

    fn maybe_compact(&mut self) {
        if self.garbage >= 1 << 16 && self.garbage >= self.lists.len() / 2 {
            let mut lists = Vec::with_capacity(self.lists.len() - self.garbage);
            for at in self.at.values_mut() {
                let (start, len) = (*at as usize, self.lists[*at as usize] as usize);
                *at = num::index_u32(lists.len());
                lists.extend([num::index_u32(len); 2]);
                lists.extend_from_slice(&self.lists[start + 2..start + 2 + len]);
            }
            self.lists = lists;
            self.garbage = 0;
        }
    }

    /// Bytes they take: the table's slots and control bytes, and the array.
    pub(super) fn memory(&self) -> usize {
        self.at.capacity() * 10 + self.lists.capacity() * 4
    }
}

/// Makes room for `extra` more items, growing by an eighth instead of doubling: these arrays run to
/// hundreds of megabytes and live as long as the service, so doubling would waste most of a copy.
pub(super) fn make_room<T>(items: &mut Vec<T>, extra: usize) {
    if items.capacity() - items.len() < extra {
        items.reserve_exact(extra.max(items.len() / 8).max(4096));
    }
}

/// Where a stored name goes in a table of `slots` (a power of two): a hash of its bytes, by words.
fn slot_of(stored: &[u8], slots: usize) -> usize {
    const K: u64 = 0x9E37_79B9_7F4A_7C15;
    let (words, rest) = stored.as_chunks::<8>();
    let mut tail = [0u8; 8];
    tail[..rest.len()].copy_from_slice(rest);
    let hash = words.iter().chain([&tail]).fold(stored.len() as u64, |h, w| {
        (h.rotate_left(5) ^ u64::from_le_bytes(*w)).wrapping_mul(K)
    });
    num::usize_from_u64(hash >> (64 - slots.trailing_zeros()))
}
