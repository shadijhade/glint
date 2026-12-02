//! Searching a tree by name or mark, in parallel, and ranking what was found.

use super::{FIRST_USER_RECORD, LINK_USED, MAX_DEPTH, NONE, REACHED_KEPT, ROOT, Rank, Search, Tree};
use crate::growth::RecordHasher;
use crate::proto::{HIT_BY_COMMENT, HIT_BY_TAG};
use crate::query::{fold, is_hidden};
use rayon::prelude::*;
use std::collections::HashMap;
use std::hash::BuildHasherDefault;

/// Windows' own folders and caches, by the folders a match is in (from the drive down, case ignored):
/// what a search for your files rarely means.
fn in_system_folder(folders: &[&[u8]]) -> bool {
    const WINDOWS: [&[u8]; 9] = [
        b"winsxs",
        b"servicing",
        b"assembly",
        b"installer",
        b"system32",
        b"syswow64",
        b"softwaredistribution",
        b"systemapps",
        b"immersivecontrolpanel",
    ];
    let is = |folder: Option<&&[u8]>, names: &[&[u8]]| {
        folder.is_some_and(|f| names.iter().any(|n| f.eq_ignore_ascii_case(n)))
    };
    (0..folders.len()).any(|i| {
        is(
            folders.get(i),
            &[b"programdata", b"$recycle.bin", b"node_modules", b".git"],
        ) || (is(folders.get(i), &[b"windows"]) && is(folders.get(i + 1), &WINDOWS))
            || (is(folders.get(i), &[b"appdata"])
                && is(folders.get(i + 1), &[b"local"])
                && is(folders.get(i + 2), &[b"temp", b"packages", b"microsoft"]))
    })
}

impl Tree {
    /// Every name below `search.scope` that matches, in index order; close matches (a matcher with
    /// typos allowed) the closest first.
    pub fn search(&self, search: &Search) -> Vec<u32> {
        self.search_until(search, &|| false)
    }

    /// [`Tree::search`], given up once `gone` says no one waits for the answer any more (the app asked again,
    /// a newer key press): each chunk of names asks first, so a scan of millions of names ends within a chunk's
    /// time. What's found then is incomplete and goes unused.
    pub fn search_until(&self, search: &Search, gone: &(dyn Fn() -> bool + Sync)) -> Vec<u32> {
        self.search_until_edits(search, gone)
            .into_iter()
            .map(|(id, _)| id)
            .collect()
    }

    /// Like [`Tree::search_until`], returning `(link_id, edits)` so ranked search does not re-run fuzzy distance.
    pub fn search_until_edits(&self, search: &Search, gone: &(dyn Fn() -> bool + Sync)) -> Vec<(u32, u32)> {
        const CHUNK: usize = 1 << 14;
        let has_paths = search.matcher.has_paths();
        let has_filters = !search.filters.is_empty();
        // label:, tag:, comment: and has: are asked of each record's own marks. Most records have none, and
        // what the filter says of those is the same for all of them: worked out once.
        let marks = &search.filters.marks;
        let has_marks = !marks.is_empty();
        let unmarked = marks.accepts("", "", "");

        // Fast path: when a marks filter rejects unmarked records, only records in `self.marks` can match.
        if has_marks && !unmarked {
            let mut found = Vec::new();
            let mut chain = Vec::with_capacity(if has_paths { MAX_DEPTH } else { 0 });
            let mut path_buf = Vec::with_capacity(if has_paths { 256 } else { 0 });
            let mut last_parent = NONE;
            let mut last_dir_len = 0;
            let (mut reach_parent, mut reach_known) = (NONE, false);
            let mut reached: HashMap<u32, bool, BuildHasherDefault<RecordHasher>> = HashMap::default();
            for (seen, (&n, marked)) in self.marks.iter().enumerate() {
                if seen.trailing_zeros() >= 10 && gone() {
                    return Vec::new();
                }
                if n < FIRST_USER_RECORD
                    || !self.in_use(n)
                    || !marks.accepts(&marked.label, &marked.tags, &marked.comment)
                {
                    continue;
                }
                let rec = &self.recs[n as usize];
                for id in self.links_of(n) {
                    let Some(link) = self.links.get(id as usize).filter(|l| l.flags & LINK_USED != 0) else {
                        continue;
                    };
                    let name = &self.names[link.name as usize..link.name as usize + link.len as usize];
                    let folded = Tree::folded_in(&self.names, link);
                    let Some(edits) = search.matcher.distance(name, folded) else {
                        continue;
                    };
                    if has_filters
                        && !search.filters.accepts(
                            name,
                            folded,
                            rec.dir(),
                            rec.size(),
                            (search.now - rec.modified) / 10_000_000,
                        )
                    {
                        continue;
                    }
                    if !search.hidden && is_hidden(rec.attrs(), name) {
                        continue;
                    }
                    if search.excludes.name(name, folded) {
                        continue;
                    }
                    if link.parent != reach_parent {
                        reach_known = match reached.get(&link.parent) {
                            Some(&known) => known,
                            None => {
                                let known = self.reachable(link.parent, search);
                                if reached.len() >= REACHED_KEPT {
                                    reached.clear();
                                }
                                reached.insert(link.parent, known);
                                known
                            }
                        };
                        reach_parent = link.parent;
                    }
                    if !reach_known {
                        continue;
                    }
                    if has_paths {
                        if link.parent != last_parent {
                            path_buf.clear();
                            chain.clear();
                            let mut at = link.parent;
                            while at != ROOT {
                                let Some(up_rec) = self.recs.get(at as usize) else {
                                    break;
                                };
                                if !up_rec.used() || up_rec.first_link == NONE || chain.len() >= MAX_DEPTH {
                                    break;
                                }
                                chain.push(up_rec.first_link);
                                at = self.links[up_rec.first_link as usize].parent;
                            }
                            for &up_id in chain.iter().rev() {
                                let up = &self.links[up_id as usize];
                                let up_name = &self.names[up.name as usize..up.name as usize + up.len as usize];
                                path_buf.extend_from_slice(Tree::folded_in(&self.names, up).unwrap_or(up_name));
                                path_buf.push(b'\\');
                            }
                            last_parent = link.parent;
                            last_dir_len = path_buf.len();
                        } else {
                            path_buf.truncate(last_dir_len);
                        }
                        path_buf.extend_from_slice(folded.unwrap_or(name));
                        if !search.matcher.matches_path(&path_buf) {
                            continue;
                        }
                    }
                    if search.excludes.has_paths() && self.excluded_path(id, search) {
                        continue;
                    }
                    found.push((id, edits));
                }
            }
            if search.matcher.is_near() {
                found.sort_unstable_by_key(|&(id, edits)| (edits, id));
            } else {
                found.sort_unstable_by_key(|&(id, _)| id);
            }
            return found;
        }

        let found: Vec<Vec<(u32, u32)>> = self
            .links
            .par_chunks(CHUNK)
            .enumerate()
            .map(|(chunk, links)| {
                let mut found = Vec::new();
                if gone() {
                    return found;
                }
                let mut chain = Vec::with_capacity(if has_paths { MAX_DEPTH } else { 0 });
                let mut path_buf = Vec::with_capacity(if has_paths { 256 } else { 0 });
                let mut last_parent = NONE;
                let mut last_dir_len = 0;
                // Whether each folder matches were found in is reachable (`reachable`: a walk up to the scope,
                // checking every folder on the way against hidden and the exclusions): siblings ask once.
                let (mut reach_parent, mut reach_known) = (NONE, false);
                let mut reached: HashMap<u32, bool, BuildHasherDefault<RecordHasher>> = HashMap::default();
                for (i, link) in links.iter().enumerate() {
                    if link.flags & LINK_USED == 0 || link.rec < FIRST_USER_RECORD {
                        continue;
                    }
                    let name = &self.names[link.name as usize..link.name as usize + link.len as usize];
                    let folded = Tree::folded_in(&self.names, link);
                    let Some(edits) = search.matcher.distance(name, folded) else {
                        continue;
                    };
                    if has_filters {
                        let rec = &self.recs[link.rec as usize];
                        if !search.filters.accepts(
                            name,
                            folded,
                            rec.dir(),
                            rec.size(),
                            (search.now - rec.modified) / 10_000_000,
                        ) {
                            continue;
                        }
                        if has_marks
                            && !self
                                .marks
                                .get(&link.rec)
                                .map_or(unmarked, |m| marks.accepts(&m.label, &m.tags, &m.comment))
                        {
                            continue;
                        }
                    }
                    let id = (chunk * CHUNK + i) as u32;
                    if !search.hidden && is_hidden(self.recs[link.rec as usize].attrs(), name) {
                        continue;
                    }
                    if search.excludes.name(name, folded) {
                        continue;
                    }
                    if link.parent != reach_parent {
                        reach_known = match reached.get(&link.parent) {
                            Some(&known) => known,
                            None => {
                                let known = self.reachable(link.parent, search);
                                if reached.len() >= REACHED_KEPT {
                                    reached.clear();
                                }
                                reached.insert(link.parent, known);
                                known
                            }
                        };
                        reach_parent = link.parent;
                    }
                    if !reach_known {
                        continue;
                    }
                    if has_paths {
                        if link.parent != last_parent {
                            path_buf.clear();
                            chain.clear();
                            let mut at = link.parent;
                            while at != ROOT {
                                let Some(rec) = self.recs.get(at as usize) else { break };
                                if !rec.used() || rec.first_link == NONE || chain.len() >= MAX_DEPTH {
                                    break;
                                }
                                chain.push(rec.first_link);
                                at = self.links[rec.first_link as usize].parent;
                            }
                            for &up_id in chain.iter().rev() {
                                let up = &self.links[up_id as usize];
                                let up_name = &self.names[up.name as usize..up.name as usize + up.len as usize];
                                path_buf.extend_from_slice(Tree::folded_in(&self.names, up).unwrap_or(up_name));
                                path_buf.push(b'\\');
                            }
                            last_parent = link.parent;
                            last_dir_len = path_buf.len();
                        } else {
                            path_buf.truncate(last_dir_len);
                        }
                        path_buf.extend_from_slice(folded.unwrap_or(name));
                        if !search.matcher.matches_path(&path_buf) {
                            continue;
                        }
                    }
                    if search.excludes.has_paths() && self.excluded_path(id, search) {
                        continue;
                    }
                    found.push((id, edits));
                }
                found
            })
            .collect();
        let mut found = found.concat();
        if search.matcher.is_near() {
            // Stable: index order among names as close.
            found.sort_by_key(|&(_, edits)| edits);
        }
        found
    }

    /// The names of marked records whose **marks** hold every one of `words` (folded, plain: no wildcard, no path),
    /// and which `search` would let through but for their names: each with how it was found (`HIT_BY_COMMENT`,
    /// `HIT_BY_TAG`, or both). A name `search.matcher` itself matches is left out: `search_until` found it.
    /// In index order (by link id). `gone` is asked now and then; what is found then is incomplete.
    pub fn search_marks(&self, search: &Search, words: &[String], gone: &(dyn Fn() -> bool + Sync)) -> Vec<(u32, u8)> {
        let mut found = Vec::new();
        if words.is_empty() {
            return found;
        }
        let marks = &search.filters.marks;
        let has_filters = !search.filters.is_empty();
        for (seen, (&n, marked)) in self.marks.iter().enumerate() {
            if seen % 1024 == 0 && gone() {
                break;
            }
            if !self.in_use(n) {
                continue;
            }
            let comment = fold(&marked.comment);
            let tags: Vec<String> = marked.label.lines().chain(marked.tags.lines()).map(fold).collect();
            let mut by = 0;
            let all = words.iter().all(|word| {
                let (in_comment, in_tag) = (
                    comment.contains(word.as_str()),
                    tags.iter().any(|t| t.contains(word.as_str())),
                );
                by |= if in_comment { HIT_BY_COMMENT } else { 0 } | if in_tag { HIT_BY_TAG } else { 0 };
                in_comment || in_tag
            });
            if !all {
                continue;
            }
            for id in self.links_of(n) {
                let Some(link) = self.links.get(id as usize).filter(|l| l.flags & LINK_USED != 0) else {
                    continue;
                };
                let name = &self.names[link.name as usize..link.name as usize + link.len as usize];
                let folded = Tree::folded_in(&self.names, link);
                if search.matcher.distance(name, folded).is_some() {
                    continue;
                }
                if has_filters {
                    let rec = &self.recs[link.rec as usize];
                    if !search.filters.accepts(
                        name,
                        folded,
                        rec.dir(),
                        rec.size(),
                        (search.now - rec.modified) / 10_000_000,
                    ) || !marks.accepts(&marked.label, &marked.tags, &marked.comment)
                    {
                        continue;
                    }
                }
                if (!search.hidden && is_hidden(self.recs[link.rec as usize].attrs(), name))
                    || search.excludes.name(name, folded)
                    || !self.reachable(link.parent, search)
                    || (search.excludes.has_paths() && self.excluded_path(id, search))
                {
                    continue;
                }
                found.push((id, by));
            }
        }
        found.sort_unstable_by_key(|&(id, _)| id);
        found
    }

    /// The best `max` of `found` (what `search` matched), best first, as quick search ranks them: a name
    /// that is the first word typed (`word`, folded) or whose stem is, then one that starts with it, then
    /// one with a word that does, then any other, then close matches by their typos; each a little
    /// behind when it's in Windows' own folders or a cache, and when it's hidden; then the shorter path.
    pub fn rank(&self, found: &[u32], search: &Search, word: &[u8], max: usize) -> Vec<Rank> {
        self.rank_impl(found.len(), |i| (found[i], None), Some(search), word, max, &|| false)
    }

    /// Like [`Tree::rank`], reusing precomputed fuzzy edit distances from [`Tree::search_until_edits`]
    /// and aborting early when `gone()` becomes true.
    pub fn rank_edits_until(
        &self,
        found: &[(u32, u32)],
        word: &[u8],
        max: usize,
        gone: &(dyn Fn() -> bool + Sync),
    ) -> Vec<Rank> {
        self.rank_impl(found.len(), |i| (found[i].0, Some(found[i].1)), None, word, max, gone)
    }

    fn rank_impl<F>(
        &self,
        len: usize,
        item: F,
        search: Option<&Search>,
        word: &[u8],
        max: usize,
        gone: &(dyn Fn() -> bool + Sync),
    ) -> Vec<Rank>
    where
        F: Fn(usize) -> (u32, Option<u32>) + Sync,
    {
        if max == 0 || len == 0 {
            return Vec::new();
        }
        const CHUNK: usize = 1 << 12;
        let is = |part: &[u8]| part.eq_ignore_ascii_case(word);
        let chunks: Vec<Vec<Rank>> = (0..len.div_ceil(CHUNK))
            .into_par_iter()
            .map(|c| {
                if gone() {
                    return Vec::new();
                }
                let start = c * CHUNK;
                let end = (start + CHUNK).min(len);
                let mut parent_cache: HashMap<u32, (u32, bool), BuildHasherDefault<RecordHasher>> = HashMap::default();
                let mut folders: Vec<&[u8]> = Vec::with_capacity(16);
                let (mut last_parent, mut last_info) = (NONE, (0u32, false));
                let mut out = Vec::with_capacity(end - start);
                for i in start..end {
                    let (id, known_edits) = item(i);
                    let link = &self.links[id as usize];
                    let name = &self.names[link.name as usize..link.name as usize + link.len as usize];
                    // Only names that fold differently have a folded copy: an ASCII name is compared ignoring case.
                    let folded = Tree::folded_in(&self.names, link);
                    let lower = folded.unwrap_or(name);
                    let class = if word.is_empty()
                        || is(lower)
                        || lower
                            .iter()
                            .rposition(|&b| b == b'.')
                            .is_some_and(|dot| is(&lower[..dot]))
                    {
                        0
                    } else if lower.get(..word.len()).is_some_and(is) {
                        1
                    } else if lower
                        .windows(word.len() + 1)
                        .any(|w| matches!(w[0], b' ' | b'.' | b'_' | b'-') && is(&w[1..]))
                    {
                        2
                    } else if lower.windows(word.len()).any(is) {
                        3
                    } else {
                        // A close match, not containing what was typed: behind every name that does.
                        4 + known_edits
                            .unwrap_or_else(|| search.and_then(|s| s.matcher.distance(name, folded)).unwrap_or(3))
                    };
                    // Cache (dir_path_len, in_system_folder) per parent folder: siblings share the exact same ancestor walk.
                    let (dir_len, is_system) = if link.parent == last_parent {
                        last_info
                    } else {
                        let info = match parent_cache.get(&link.parent) {
                            Some(&info) => info,
                            None => {
                                folders.clear();
                                let mut dlen = 0u32;
                                let mut dir = link.parent;
                                for _ in 0..MAX_DEPTH {
                                    let Some(rec) = self
                                        .recs
                                        .get(dir as usize)
                                        .filter(|r| dir != ROOT && r.first_link != NONE)
                                    else {
                                        break;
                                    };
                                    let up = &self.links[rec.first_link as usize];
                                    let up_name = &self.names[up.name as usize..up.name as usize + up.len as usize];
                                    folders.push(Tree::folded_in(&self.names, up).unwrap_or(up_name));
                                    dlen += u32::from(up.len) + 1;
                                    dir = up.parent;
                                }
                                folders.reverse();
                                let info = (dlen, in_system_folder(&folders));
                                if parent_cache.len() >= REACHED_KEPT {
                                    parent_cache.clear();
                                }
                                parent_cache.insert(link.parent, info);
                                info
                            }
                        };
                        last_parent = link.parent;
                        last_info = info;
                        info
                    };
                    let hidden = is_hidden(self.recs[link.rec as usize].attrs(), name);
                    out.push(Rank {
                        score: class * 4 + if is_system { 2 } else { 0 } + u32::from(hidden),
                        len: u32::from(link.len) + 3 + dir_len,
                        id,
                    });
                }
                if out.len() > max {
                    out.select_nth_unstable(max);
                    out.truncate(max);
                }
                out
            })
            .collect();
        if gone() {
            return Vec::new();
        }
        let mut ranked = chunks.concat();
        if ranked.len() > max {
            ranked.select_nth_unstable(max);
            ranked.truncate(max);
        }
        ranked.sort_unstable();
        ranked
    }

    /// Whether folder `dir` is the scope or below it, with nothing hidden (unless wanted) or excluded
    /// on the way; the scope itself is never filtered out, as fd searches any folder it's given.
    fn reachable(&self, mut dir: u32, search: &Search) -> bool {
        for _ in 0..MAX_DEPTH {
            if dir == search.scope {
                return true;
            }
            let Some(rec) = self.recs.get(dir as usize) else {
                return false;
            };
            if dir == ROOT || !rec.used() || rec.first_link == NONE {
                return false;
            }
            let link = &self.links[rec.first_link as usize];
            let name = &self.names[link.name as usize..link.name as usize + link.len as usize];
            if (!search.hidden && is_hidden(rec.attrs(), name))
                || search.excludes.name(name, Tree::folded_in(&self.names, link))
            {
                return false;
            }
            dir = link.parent;
        }
        false
    }

    /// Whether a path exclusion (one with a separator) covers the name or a folder it's in.
    fn excluded_path(&self, id: u32, search: &Search) -> bool {
        let mut parts = vec![id];
        let mut dir = self.links[id as usize].parent;
        while dir != search.scope && dir != NONE && parts.len() < MAX_DEPTH {
            let Some(rec) = self.recs.get(dir as usize).filter(|r| r.first_link != NONE) else {
                return false;
            };
            parts.push(rec.first_link);
            dir = self.links[rec.first_link as usize].parent;
        }
        let mut relative = String::new();
        parts.iter().rev().any(|&part| {
            if !relative.is_empty() {
                relative.push('\\');
            }
            relative.push_str(self.name(part));
            search.excludes.path(&relative)
        })
    }
}
