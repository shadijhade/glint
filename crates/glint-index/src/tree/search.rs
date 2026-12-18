//! Searching a tree by name or mark, in parallel, and ranking what was found.

use super::{FIRST_USER_RECORD, LINK_USED, Link, MAX_DEPTH, NONE, REACHED_KEPT, ROOT, Rank, Rec, Search, Tree};
use crate::growth::RecordHasher;
use crate::num;
use crate::proto::{HIT_BY_COMMENT, HIT_BY_TAG};
use crate::query::{contains_folded, is_hidden};
use glint_query::{Item, Kind, TimeUnit, age_secs};
use rayon::prelude::*;
use std::collections::HashMap;
use std::hash::BuildHasherDefault;
use std::sync::atomic::{AtomicUsize, Ordering};

/// How many names one task of a search looks at.
const CHUNK: usize = 1 << 14;
/// How many names a scan looks at between asking whether anyone still waits for it: one name can be slow to
/// match, and a chunk is 16,384 of them.
const GONE_EVERY: usize = 256;

/// Whether the search's marks filter rejects unmarked records, so only records in `Tree::marks` can match.
fn only_marked(search: &Search) -> bool {
    let marks = search.filters.marks();
    !marks.is_empty() && !marks.accepts_tags("", "".lines(), "")
}

/// A record under one of its names, as the filters test it. `now` is a FILETIME (100 ns ticks).
fn item<'n>(rec: &Rec, name: &'n [u8], folded: Option<&'n [u8]>, now: i64) -> Item<'n> {
    Item {
        name,
        folded,
        kind: Kind::of_dir(rec.dir()),
        size: Some(rec.size()),
        age_secs: age_secs(now, rec.modified, TimeUnit::Ticks),
    }
}

/// Whether the folders a match is in (from the drive down, case ignored) are Windows' own folders or caches,
/// which a search for the user's files rarely wants.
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

/// How well a lowercase name matches the typed `word`. 0 is the word as the whole name or stem, 1 a name
/// starting with it, 2 a name with a part starting with it, 3 a name containing it, and 4 plus `edits()` a
/// close match that doesn't contain it.
fn name_class(lower: &[u8], word: &[u8], edits: impl FnOnce() -> u32) -> u32 {
    let is = |part: &[u8]| part.eq_ignore_ascii_case(word);
    if word.is_empty()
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
        4 + edits()
    }
}

/// State a name scan carries from one name to the next, so siblings share their folder's work: whether the
/// folder is reachable, and its path.
struct FolderScan {
    has_paths: bool,
    chain: Vec<u32>,
    path_buf: Vec<u8>,
    last_parent: u32,
    last_dir_len: usize,
    // Whether each folder holding matches is reachable (`Tree::reachable` walks up to a scope and checks
    // every folder on the way against hidden and the exclusions). Siblings share one lookup.
    reach_parent: u32,
    reach_known: bool,
    reached: HashMap<u32, bool, BuildHasherDefault<RecordHasher>>,
}

impl FolderScan {
    fn new(has_paths: bool) -> FolderScan {
        FolderScan {
            has_paths,
            chain: Vec::with_capacity(if has_paths { MAX_DEPTH } else { 0 }),
            path_buf: Vec::with_capacity(if has_paths { 256 } else { 0 }),
            last_parent: NONE,
            last_dir_len: 0,
            reach_parent: NONE,
            reach_known: false,
            reached: HashMap::default(),
        }
    }

    /// Whether the folder `parent` is in the search (`Tree::reachable`).
    fn reachable(&mut self, tree: &Tree, parent: u32, search: &Search) -> bool {
        if parent != self.reach_parent {
            self.reach_known = if let Some(&known) = self.reached.get(&parent) {
                known
            } else {
                let known = tree.reachable(parent, search);
                if self.reached.len() >= REACHED_KEPT {
                    self.reached.clear();
                }
                self.reached.insert(parent, known);
                known
            };
            self.reach_parent = parent;
        }
        self.reach_known
    }

    /// Whether the path of `link` (its folders, folded, then its own name) matches the pattern's path
    /// part. Always, for a pattern without one.
    fn path_matches(&mut self, tree: &Tree, link: &Link, name: &[u8], folded: Option<&[u8]>, search: &Search) -> bool {
        if !self.has_paths {
            return true;
        }
        if link.parent == self.last_parent {
            self.path_buf.truncate(self.last_dir_len);
        } else {
            self.path_buf.clear();
            self.chain.clear();
            let mut at = link.parent;
            while at != ROOT {
                let Some(up_rec) = tree.recs.get(at as usize) else {
                    break;
                };
                if !up_rec.used() || up_rec.first_link == NONE || self.chain.len() >= MAX_DEPTH {
                    break;
                }
                self.chain.push(up_rec.first_link);
                at = tree.links[up_rec.first_link as usize].parent;
            }
            for &up_id in self.chain.iter().rev() {
                let up = &tree.links[up_id as usize];
                let up_name = &tree.names[up.name as usize..up.name as usize + up.len as usize];
                self.path_buf
                    .extend_from_slice(Tree::folded_in(&tree.names, up).unwrap_or(up_name));
                self.path_buf.push(b'\\');
            }
            self.last_parent = link.parent;
            self.last_dir_len = self.path_buf.len();
        }
        self.path_buf.extend_from_slice(folded.unwrap_or(name));
        search.matcher.matches_path(&self.path_buf)
    }
}

/// A name the scan let through.
struct Match<'t> {
    /// The name's link id.
    id: u32,
    link: &'t Link,
    name: &'t [u8],
    /// Its lowercase copy, when it isn't ASCII.
    folded: Option<&'t [u8]>,
    /// How many edits it is from what was typed, 0 for a name matched as typed.
    edits: u32,
}

/// The best matches one task of a ranked search has come to, in no order, and how many matches it came to.
struct Ranking<'t> {
    tree: &'t Tree,
    /// The text names are compared with, folded.
    word: &'t [u8],
    /// How many matches to keep.
    max: usize,
    best: Vec<Rank>,
    found: usize,
    /// `Tree::folder_info` of the folders the matches are in, so siblings share the walk up.
    folders: HashMap<u32, (u32, bool), BuildHasherDefault<RecordHasher>>,
    /// The last match's folder, with its `folder_info`.
    last_folder: (u32, (u32, bool)),
    /// `folder_info`'s scratch space.
    parts: Vec<&'t [u8]>,
}

impl<'t> Ranking<'t> {
    fn new(tree: &'t Tree, word: &'t [u8], max: usize) -> Ranking<'t> {
        Ranking {
            tree,
            word,
            max,
            best: Vec::new(),
            found: 0,
            folders: HashMap::default(),
            last_folder: (NONE, (0, false)),
            parts: Vec::new(),
        }
    }

    /// Counts a match, and keeps it while it may be among the best.
    fn add(&mut self, found: &Match<'t>) {
        let lower = found.folded.unwrap_or(found.name);
        // A close match that doesn't contain the typed text ranks behind every name that does.
        let class = name_class(lower, self.word, || found.edits);
        let (dir_len, is_system) = self.folder(found.link.parent);
        let hidden = is_hidden(self.tree.recs[found.link.rec as usize].attrs(), found.name);
        self.best.push(Rank {
            score: class * 4 + if is_system { 2 } else { 0 } + u32::from(hidden),
            len: u32::from(found.link.len) + 3 + dir_len,
            id: found.id,
        });
        self.found += 1;
        // Cut at twice as many as wanted, so one cut's work is spread over all the matches it drops.
        if self.best.len() >= self.max.saturating_mul(2).max(1 << 10) {
            self.cut();
        }
    }

    /// `Tree::folder_info` of `folder`.
    fn folder(&mut self, folder: u32) -> (u32, bool) {
        if folder != self.last_folder.0 {
            let info = if let Some(&info) = self.folders.get(&folder) {
                info
            } else {
                let info = self.tree.folder_info(folder, &mut self.parts);
                if self.folders.len() >= REACHED_KEPT {
                    self.folders.clear();
                }
                self.folders.insert(folder, info);
                info
            };
            self.last_folder = (folder, info);
        }
        self.last_folder.1
    }

    /// Drops all but the best `max`.
    fn cut(&mut self) {
        if self.best.len() > self.max {
            self.best.select_nth_unstable(self.max);
            self.best.truncate(self.max);
        }
    }

    /// The best of both.
    fn merge(mut self, other: Ranking<'t>) -> Ranking<'t> {
        self.best.extend(other.best);
        self.found += other.found;
        self.cut();
        self
    }
}

impl Tree {
    /// Every matching name below `search.scopes`, in index order. With a typo-tolerant matcher, close matches
    /// come closest first.
    #[must_use]
    pub fn search(&self, search: &Search) -> Vec<u32> {
        self.search_until(search, usize::MAX, &|| false)
    }

    /// [`Tree::search`], ended once more than `enough` names match. The answer is then the start of the whole one, and
    /// longer than `enough`.
    ///
    /// Abandoned once `gone` reports that nobody waits for the answer, for example after a newer key press. A chunk of
    /// names asks `gone` every few hundred of them, so a scan of millions of names ends within one name's time of a few
    /// hundred. The partial result is incomplete and must be discarded.
    pub fn search_until(&self, search: &Search, enough: usize, gone: &(dyn Fn() -> bool + Sync)) -> Vec<u32> {
        if search.matcher.is_near() {
            // The closest may be the last the scan comes to. Equally close names stay in index order.
            let mut found = self.matches(search, usize::MAX, gone, |m| (m.edits, m.id));
            found.sort_unstable();
            return found.into_iter().map(|(_, id)| id).collect();
        }
        self.matches(search, enough, gone, |m| m.id)
    }

    /// What `of` makes of each match, in index order. The scan ends once there are more than `enough`.
    fn matches<T: Ord + Send>(
        &self,
        search: &Search,
        enough: usize,
        gone: &(dyn Fn() -> bool + Sync),
        of: impl Fn(&Match) -> T + Sync,
    ) -> Vec<T> {
        if only_marked(search) {
            let mut found = Vec::new();
            self.scan_marked(search, gone, |m| found.push(of(m)));
            found.sort_unstable();
            return found;
        }
        let matched = AtomicUsize::new(0);
        // `par_bridge` takes the chunks in index order, so the ones it never took come after all the others.
        let mut chunks: Vec<(usize, Vec<T>)> = self
            .links
            .chunks(CHUNK)
            .enumerate()
            .take_while(|_| matched.load(Ordering::Relaxed) <= enough)
            .par_bridge()
            .map_init(
                || FolderScan::new(search.matcher.has_paths()),
                |folders, (chunk, links)| {
                    let mut found = Vec::new();
                    self.scan_chunk(search, gone, chunk * CHUNK, links, folders, |m| found.push(of(m)));
                    matched.fetch_add(found.len(), Ordering::Relaxed);
                    (chunk, found)
                },
            )
            .collect();
        chunks.sort_unstable_by_key(|&(chunk, _)| chunk);
        let mut all = Vec::with_capacity(matched.into_inner());
        for (_, found) in chunks {
            all.extend(found);
        }
        all
    }

    /// The best `max` of the names that match, best first, and how many match. They are ranked as quick search ranks
    /// them: a name that is the first word typed (`word`, folded) or whose stem is, then one that starts with it, then
    /// one with a word that does, then any other, then close matches by their typos; each a little behind when it's in
    /// Windows' own folders or a cache, and when it's hidden; then the shorter path, then index order. Abandoned once
    /// `gone`, as [`Tree::search_until`] is.
    pub fn search_ranked(
        &self,
        search: &Search,
        word: &[u8],
        max: usize,
        gone: &(dyn Fn() -> bool + Sync),
    ) -> (Vec<Rank>, usize) {
        let none = || Ranking::new(self, word, max);
        let mut ranking = if only_marked(search) {
            let mut ranking = none();
            self.scan_marked(search, gone, |m| ranking.add(m));
            ranking
        } else {
            self.links
                .par_chunks(CHUNK)
                .enumerate()
                .fold(
                    || (FolderScan::new(search.matcher.has_paths()), none()),
                    |(mut folders, mut ranking), (chunk, links)| {
                        self.scan_chunk(search, gone, chunk * CHUNK, links, &mut folders, |m| ranking.add(m));
                        (folders, ranking)
                    },
                )
                .map(|(_, ranking)| ranking)
                .reduce_with(Ranking::merge)
                .unwrap_or_else(none)
        };
        ranking.cut();
        ranking.best.par_sort_unstable();
        (ranking.best, ranking.found)
    }

    /// Hands `each` the matches among the marked records only, in no order.
    fn scan_marked<'t>(&'t self, search: &Search, gone: &(dyn Fn() -> bool + Sync), mut each: impl FnMut(&Match<'t>)) {
        let has_filters = !search.filters.is_empty();
        let marks = search.filters.marks();
        let mut scan = FolderScan::new(search.matcher.has_paths());
        for (seen, (&n, marked)) in self.marks.iter().enumerate() {
            if seen.trailing_zeros() >= 10 && gone() {
                return;
            }
            if n < FIRST_USER_RECORD
                || !self.in_use(n)
                || !marks.accepts_tags(&marked.label, marked.tags.lines(), &marked.comment)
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
                if has_filters && !search.filters.accepts(item(rec, name, folded, search.now)) {
                    continue;
                }
                if !search.hidden && is_hidden(rec.attrs(), name) {
                    continue;
                }
                if search.excludes.name(name, folded) {
                    continue;
                }
                if !scan.reachable(self, link.parent, search)
                    || !scan.path_matches(self, link, name, folded, search)
                    || (search.excludes.has_paths() && self.excluded_path(id, search))
                {
                    continue;
                }
                each(&Match {
                    id,
                    link,
                    name,
                    folded,
                    edits,
                });
            }
        }
    }

    /// Hands `each` the matches among `links`, which start at link id `first`, in index order. `folders` is kept
    /// from one chunk to the next.
    fn scan_chunk<'t>(
        &'t self,
        search: &Search,
        gone: &(dyn Fn() -> bool + Sync),
        first: usize,
        links: &'t [Link],
        folders: &mut FolderScan,
        mut each: impl FnMut(&Match<'t>),
    ) {
        let has_filters = !search.filters.is_empty();
        // label:, tag:, comment: and has: test each record's own marks. Most records have none, and the filter's
        // verdict for those is the same for all of them, so it is computed once.
        let marks = search.filters.marks();
        let has_marks = !marks.is_empty();
        let unmarked = marks.accepts_tags("", "".lines(), "");
        for (i, link) in links.iter().enumerate() {
            if i % GONE_EVERY == 0 && gone() {
                return;
            }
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
                if !search.filters.accepts(item(rec, name, folded, search.now)) {
                    continue;
                }
                if has_marks
                    && !self
                        .marks
                        .get(&link.rec)
                        .map_or(unmarked, |m| marks.accepts_tags(&m.label, m.tags.lines(), &m.comment))
                {
                    continue;
                }
            }
            let id = num::index_u32(first + i);
            if !search.hidden && is_hidden(self.recs[link.rec as usize].attrs(), name) {
                continue;
            }
            if search.excludes.name(name, folded) {
                continue;
            }
            if !folders.reachable(self, link.parent, search)
                || !folders.path_matches(self, link, name, folded, search)
                || (search.excludes.has_paths() && self.excluded_path(id, search))
            {
                continue;
            }
            each(&Match {
                id,
                link,
                name,
                folded,
                edits,
            });
        }
    }

    /// The names of marked records whose marks hold every one of `words` (folded, plain: no wildcard, no path),
    /// and which `search` would let through but for their names: each with how it was found (`HIT_BY_COMMENT`,
    /// `HIT_BY_TAG`, or both). A name `search.matcher` itself matches is left out: `search_until` found it.
    /// In index order (by link id). `gone` is asked now and then; what is found then is incomplete.
    pub fn search_marks(&self, search: &Search, words: &[String], gone: &(dyn Fn() -> bool + Sync)) -> Vec<(u32, u8)> {
        let mut found = Vec::new();
        if words.is_empty() {
            return found;
        }
        let marks = search.filters.marks();
        let has_filters = !search.filters.is_empty();
        for (seen, (&n, marked)) in self.marks.iter().enumerate() {
            if seen % 1024 == 0 && gone() {
                break;
            }
            if !self.in_use(n) {
                continue;
            }
            let comment = &*marked.comment;
            let tags = || marked.label.lines().chain(marked.tags.lines());
            let mut by = 0;
            let all = words.iter().all(|word| {
                let (in_comment, in_tag) = (contains_folded(comment, word), tags().any(|t| contains_folded(t, word)));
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
                    if !search.filters.accepts(item(rec, name, folded, search.now))
                        || !marks.accepts_tags(&marked.label, marked.tags.lines(), &marked.comment)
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

    /// The length of the path of the folder `parent` (a separator after each of its folders), and whether
    /// it is in Windows' own folders or a cache. `folders` is scratch space.
    fn folder_info<'t>(&'t self, parent: u32, folders: &mut Vec<&'t [u8]>) -> (u32, bool) {
        folders.clear();
        let mut length = 0u32;
        let mut dir = parent;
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
            length += u32::from(up.len) + 1;
            dir = up.parent;
        }
        folders.reverse();
        (length, in_system_folder(folders))
    }

    /// Whether folder `dir` is one of the scopes or below one, with nothing hidden (unless wanted) or excluded
    /// on the way; a scope itself is never filtered out, as fd searches any folder it's given.
    pub(super) fn reachable(&self, mut dir: u32, search: &Search) -> bool {
        for _ in 0..MAX_DEPTH {
            if search.scopes.contains(&dir) {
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

    /// Whether a path exclusion (one with a separator) covers the name or a folder it's in, its path counted from
    /// the nearest scope.
    pub(super) fn excluded_path(&self, id: u32, search: &Search) -> bool {
        let mut parts = vec![id];
        let mut dir = self.links[id as usize].parent;
        while !search.scopes.contains(&dir) && dir != NONE && parts.len() < MAX_DEPTH {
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
            relative.push_str(&self.name(part));
            search.excludes.path(&relative)
        })
    }
}
