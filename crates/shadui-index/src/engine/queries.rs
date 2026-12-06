//! The answers to the app's requests: searches, sizes, listings, disk usage, history and marks.

use super::{
    BATCH, ERROR_BROKEN_PIPE, Engine, FolderError, MAX_HISTORY, MAX_HITS, MAX_TARGETS, MAX_USAGE_DEPTH,
    MAX_USAGE_ITEMS, MapAnswer, Slot, merged, ms, now_ms,
};
use crate::history;
use crate::proto::{
    self, FRAME_GROWTH, FRAME_HITS, FRAME_USAGE, GrowthSummary, HistoryAnswer, HistoryEvent, HistoryRequest, Message,
    NEW, NO_PARENT, SearchRequest, Sizes, Status, UsageNode, UsageRequest, UsageSummary, WRITTEN, unix_ms,
};
use crate::query::{self, Excludes, Filters, NameMatcher};
use crate::tree::{self, Marked, NONE, ROOT, Rank, Rec, Search, Tree};
use rayon::prelude::*;
use std::collections::HashMap;
use std::io::{self, Write};
use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError};
use std::time::Instant;

impl Engine {
    fn ready_slot(&self, letter: char) -> Option<Arc<Slot>> {
        self.slots
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|s| s.letter == letter && s.ready.load(Ordering::SeqCst))
            .cloned()
    }

    /// Every tag on the ready drives, with how many items have it, most used first.
    pub fn tags(&self) -> Vec<(String, u64)> {
        let _req = self.begin_request();
        merged(
            self.ready_slots()
                .iter()
                .flat_map(|s| s.tree.read().unwrap_or_else(PoisonError::into_inner).tag_counts()),
        )
    }

    fn ready_slots(&self) -> Vec<Arc<Slot>> {
        let slots = self.slots.read().unwrap_or_else(PoisonError::into_inner);
        slots
            .iter()
            .filter(|s| s.ready.load(Ordering::SeqCst))
            .cloned()
            .collect()
    }

    /// Every label and tag on the ready drives with how many items have it, most used first, and how many items
    /// have a comment.
    pub fn marks(&self) -> crate::proto::MarkCounts {
        let _req = self.begin_request();
        let slots = self.ready_slots();
        let trees: Vec<_> = slots
            .iter()
            .map(|s| s.tree.read().unwrap_or_else(PoisonError::into_inner))
            .collect();
        crate::proto::MarkCounts {
            labels: merged(trees.iter().flat_map(|t| t.label_counts())),
            tags: merged(trees.iter().flat_map(|t| t.tag_counts())),
            comments: trees.iter().map(|t| t.comments()).sum(),
        }
    }

    /// The marked items right inside `path`, never with a comment's text.
    ///
    /// # Errors
    ///
    /// `NotLocal` when `path` isn't on a drive letter, `DriveNotIndexed` when its drive isn't ready, `NotThere` when
    /// it doesn't exist, `NotAFolder` when it isn't a folder, and `MarksPending` when some marks are still being
    /// read.
    pub fn marks_in(&self, path: &str) -> Result<Vec<crate::proto::MarkedChild>, FolderError> {
        let _req = self.begin_request();
        let (letter, rest) = split_drive(path).ok_or(FolderError::NotLocal)?;
        let slot = self.ready_slot(letter).ok_or(FolderError::DriveNotIndexed)?;
        let guard = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
        let tree: &Tree = &guard;
        let dir = tree.resolve(rest).ok_or(FolderError::NotThere)?;
        tree.rec(dir).filter(|r| r.dir()).ok_or(FolderError::NotAFolder)?;
        // Asked on every folder opened: the marked records (and those still to be read) are a few hundred, the
        // drive's names millions, so it goes through those records' names rather than listing the folder.
        let inside = |rec: u32| {
            tree.links_of(rec).filter(move |&id| {
                let link = tree.link(id);
                link.flags & tree::LINK_USED != 0 && link.parent == dir && link.rec >= tree::FIRST_USER_RECORD
            })
        };
        // An item whose marks are still to be read (far.rs) would answer as unmarked: the app reads the files.
        if tree.far.iter().any(|&rec| inside(rec).next().is_some()) {
            return Err(FolderError::MarksPending);
        }
        let mut children: Vec<(u32, &Marked)> = tree
            .marks
            .iter()
            .flat_map(|(&rec, marked)| inside(rec).map(move |id| (id, marked)))
            .collect();
        // In the folder's own order (by name record), not the map's.
        children.sort_unstable_by_key(|&(id, _)| id);
        Ok(children
            .into_iter()
            .map(|(id, marked)| crate::proto::MarkedChild {
                name: tree.name(id).to_string(),
                label: marked.label.to_string(),
                tags: marked.tags.lines().map(str::to_string).collect(),
                comment: !marked.comment.is_empty(),
            })
            .collect())
    }

    pub fn status(&self) -> Status {
        let slots = self.slots.read().unwrap_or_else(PoisonError::into_inner).clone();
        let volumes = slots
            .iter()
            .map(|slot| {
                let mut status = slot.status.lock().unwrap_or_else(PoisonError::into_inner).clone();
                if slot.ready.load(Ordering::SeqCst) {
                    let counts = slot.counts();
                    (status.files, status.folders, status.memory) = (counts.files, counts.folders, counts.memory);
                }
                status
            })
            .collect();
        Status {
            version: crate::VERSION.into(),
            volumes,
        }
    }

    /// Answers a name search: a plan, result frames, then a summary. Ended as soon as `gone` says the client has
    /// gone: an app typing fast closes the connection of the search a newer key press replaced, and that scan (all
    /// of every drive's names, then the ranking, under the tree's read lock) would otherwise run to its end, and
    /// its pipe be found closed only at the first write. Ends with a broken-pipe error, as such a write would.
    ///
    /// # Errors
    ///
    /// When writing to `out` fails, or with a broken-pipe error once `gone` says the client has gone.
    pub fn search_until(
        &self,
        request: &SearchRequest,
        out: &mut dyn Write,
        gone: &(dyn Fn() -> bool + Sync),
    ) -> io::Result<()> {
        let _req = self.begin_request();
        let started = Instant::now();
        let (names, filters) = match query::parse(&request.query) {
            Ok(parsed) => parsed,
            Err(why) => return proto::write_message(out, &Message::error(&why)),
        };
        if names.is_empty() && filters.is_empty() {
            return proto::write_message(out, &Message::error("Type part of a file name to search for"));
        }
        let matcher = NameMatcher::from_terms(names.clone());
        let excludes = Excludes::new(&request.exclude);
        let targets = self.plan_search(request, &matcher, out)?;

        let word = ranking_word(&names);
        // Plain words only: a wildcard or a path looks at names alone.
        let words: Option<Vec<String>> = (request.answer.marks
            && !names.is_empty()
            && names.iter().all(|t| !t.contains(['*', '?', '\\', '/', ':'])))
        .then(|| names.iter().map(|t| query::fold(t)).collect());
        let run = SearchRun {
            targets: &targets,
            request,
            now: now_ms() * 10_000 + 116_444_736_000_000_000,
            excludes: &excludes,
            word: word.as_bytes(),
            max: request.max_results.filter(|&m| m > 0).unwrap_or(MAX_HITS).min(MAX_HITS),
            gone,
        };
        let (mut count, mut limited) = run.send(&matcher, &filters, words.as_deref(), out)?;
        // Nothing as typed: a tag or label that nothing has gives way to the nearest that something has.
        let mut nearer = None;
        if count == 0
            && request.matching.fuzzy
            && !filters.marks.is_empty()
            && let Some(marks) = nearest_marks(&targets, &filters)
        {
            run.check()?;
            let swapped = Filters {
                marks,
                ..filters.clone()
            };
            (count, limited) = run.send(&matcher, &swapped, words.as_deref(), out)?;
            nearer = Some(swapped);
        }
        let fuzzy_marks = count > 0 && nearer.is_some();
        // Still nothing: close matches of the names, when asked for and a word is long enough to have typos.
        let near = if count == 0 && request.matching.fuzzy {
            NameMatcher::near(names)
        } else {
            None
        };
        if let Some(near) = &near {
            run.check()?;
            (count, limited) = run.send(near, nearer.as_ref().unwrap_or(&filters), None, out)?;
        }
        proto::write_message(
            out,
            &Message::Done {
                count: count as u64,
                limited,
                elapsed: ms(started),
                fuzzy: near.is_some() || fuzzy_marks,
            },
        )
    }

    /// Sends the plan of a search: which of its folders the index covers, and which it doesn't. Returns
    /// the drives and folders to search, the ones the matcher can match on: each once, and at most
    /// `MAX_TARGETS` of them (the rest are in the plan as not covered).
    ///
    /// # Errors
    ///
    /// Any error from writing the plan to `out`.
    fn plan_search(
        &self,
        request: &SearchRequest,
        matcher: &NameMatcher,
        out: &mut dyn Write,
    ) -> io::Result<Vec<(Arc<Slot>, u32)>> {
        let mut targets: Vec<(Arc<Slot>, u32)> = Vec::new();
        let (mut indexed, mut skipped) = (Vec::new(), Vec::new());
        for root in &request.roots {
            let target = split_drive(root).and_then(|(letter, rest)| {
                let slot = self.ready_slot(letter)?;
                let scope = slot.tree.read().unwrap_or_else(PoisonError::into_inner).resolve(rest)?;
                Some((slot, scope))
            });
            match target {
                // Named again: scanned once, or its matches would be sent twice.
                Some((slot, scope)) if targets.iter().any(|(s, at)| s.letter == slot.letter && *at == scope) => {
                    indexed.push(root.clone());
                }
                Some(target) if targets.len() < MAX_TARGETS => {
                    targets.push(target);
                    indexed.push(root.clone());
                }
                _ => skipped.push(root.clone()),
            }
        }
        proto::write_message(out, &Message::Plan { indexed, skipped })?;
        targets.retain(|(slot, _)| matcher.wants_drive(slot.letter));
        Ok(targets)
    }

    /// Folder sizes: the folder's total and the total of each folder in it; with `count`, how many files
    /// and folders are below it too (O(1) lookup).
    ///
    /// # Errors
    ///
    /// `NotLocal` when `path` isn't on a drive letter, `DriveNotIndexed` when its drive isn't ready, `NotThere` when
    /// it doesn't exist, and `NotAFolder` when it isn't a folder.
    pub fn sizes(&self, path: &str, count: bool) -> Result<Sizes, FolderError> {
        let _req = self.begin_request();
        let started = Instant::now();
        let (letter, rest) = split_drive(path).ok_or(FolderError::NotLocal)?;
        let slot = self.ready_slot(letter).ok_or(FolderError::DriveNotIndexed)?;
        let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
        let dir = tree.resolve(rest).ok_or(FolderError::NotThere)?;
        let total = tree.rec(dir).filter(|r| r.dir()).ok_or(FolderError::NotAFolder)?.size();
        let (files, folders) = if count { tree.count_below(dir) } else { (0, 0) };
        let counted = |n| count.then_some(n);
        Ok(Sizes {
            path: path.to_string(),
            total,
            sizes: tree.child_dirs(dir),
            elapsed: ms(started),
            files: counted(files),
            folders: counted(folders),
        })
    }

    /// Answers what's right inside a folder: result frames, as for a search, then a summary.
    ///
    /// # Errors
    ///
    /// Any error from writing to `out`.
    pub fn list(&self, path: &str, out: &mut dyn Write) -> io::Result<()> {
        let _req = self.begin_request();
        let started = Instant::now();
        let listed = (|| -> Result<(Vec<Vec<u8>>, usize), FolderError> {
            let (letter, rest) = split_drive(path).ok_or(FolderError::NotLocal)?;
            let slot = self.ready_slot(letter).ok_or(FolderError::DriveNotIndexed)?;
            // Encoded under the lock: names are only valid until the next change.
            let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
            let dir = tree.resolve(rest).ok_or(FolderError::NotThere)?;
            let ids = tree.list(dir);
            let drive = format!("{letter}:\\");
            Ok((
                ids.par_chunks(BATCH)
                    .map(|ids| encode_hits(&tree, ids.iter().map(|&id| (id, 0)), &drive, true))
                    .collect(),
                ids.len(),
            ))
        })();
        match listed {
            Ok((mut frames, count)) => {
                for frame in &mut frames {
                    proto::write_frame_with_head(out, FRAME_HITS, frame)?;
                }
                proto::write_message(
                    out,
                    &Message::Done {
                        count: count as u64,
                        limited: false,
                        elapsed: ms(started),
                        fuzzy: false,
                    },
                )
            }
            Err(why) => proto::write_message(out, &Message::error(&why)),
        }
    }

    /// Answers a disk-usage map: one frame with the map, one with what its items held at the mark
    /// closest to `since` when that's asked for, then a summary.
    ///
    /// # Errors
    ///
    /// Any error from writing to `out`.
    pub fn usage(&self, request: &UsageRequest, out: &mut dyn Write) -> io::Result<()> {
        let _req = self.begin_request();
        match self.map(request) {
            Ok((payload, earlier, summary)) => {
                proto::write_frame(out, FRAME_USAGE, &payload)?;
                if let Some(earlier) = earlier {
                    proto::write_frame(out, FRAME_GROWTH, &earlier)?;
                }
                proto::write_message(out, &Message::Usage(summary))
            }
            Err(why) => proto::write_message(out, &Message::error(&why)),
        }
    }

    /// The disk-usage map a request asks for: its frame, what its items held at the mark closest to `since`, and a
    /// summary.
    ///
    /// # Errors
    ///
    /// `NotLocal` when the path isn't on a drive letter, `DriveNotIndexed` when its drive isn't ready, and `NotThere`
    /// when it doesn't exist.
    pub(super) fn map(&self, request: &UsageRequest) -> Result<MapAnswer, FolderError> {
        let started = Instant::now();
        let (letter, rest) = split_drive(&request.path).ok_or(FolderError::NotLocal)?;
        let slot = self.ready_slot(letter).ok_or(FolderError::DriveNotIndexed)?;
        // Encoded under the lock: names are only valid until the next change.
        let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
        let dir = tree.resolve(rest).ok_or(FolderError::NotThere)?;
        let depth = request.depth.clamp(1, MAX_USAGE_DEPTH);
        let (items, limited) = tree.usage(dir, depth, (request.max_items as usize).min(MAX_USAGE_ITEMS));
        let mark = request.since.and_then(|since| tree.growth.closest(since));
        let mut payload = Vec::with_capacity(items.len() * 48);
        let mut previous = Vec::with_capacity(if mark.is_some() { items.len() } else { 0 });
        for item in &items {
            let (rec, name, parent) = if item.link == NONE {
                let name = tree.rec(dir).map_or(NONE, |r| r.first_link);
                (
                    dir,
                    if dir == ROOT || name == NONE {
                        ""
                    } else {
                        tree.name(name)
                    },
                    NO_PARENT,
                )
            } else {
                (tree.link(item.link).rec, tree.name(item.link), item.parent)
            };
            let Some(r) = tree.rec(rec) else { continue };
            let node = UsageNode {
                parent,
                name: name.to_string(),
                dir: item.dir,
                size: item.size,
                modified: unix_ms(r.modified),
                attrs: r.attrs(),
            };
            proto::encode_usage_node(&mut payload, &node);
            if let Some(mark) = mark {
                // Files: whether they were written since (what they held isn't kept).
                previous.push(if item.dir {
                    tree.growth.then(rec, r.seq(), mark.epoch, item.size).unwrap_or(NEW)
                } else if node.modified >= mark.at {
                    WRITTEN
                } else {
                    item.size
                });
            }
        }
        let total = items.first().ok_or(FolderError::NotAFolder)?.size;
        let growth = mark.map(|m| GrowthSummary {
            since: m.at,
            oldest: tree.growth.oldest().map_or(m.at, |o| o.at),
            drive_then: m.total,
            drive_now: tree.rec(ROOT).map_or(0, Rec::size),
        });
        let summary = UsageSummary {
            path: request.path.clone(),
            total,
            items: items.len() as u64,
            limited,
            elapsed: ms(started),
            growth,
        };
        Ok((payload, mark.map(|_| proto::encode_growth(&previous)), summary))
    }

    /// What was renamed, moved and deleted on every indexed drive, newest first, with where each
    /// thing that's still there is now.
    pub fn history(&self, request: &HistoryRequest) -> HistoryAnswer {
        let _req = self.begin_request();
        let started = Instant::now();
        let max = (request.max as usize).clamp(1, MAX_HISTORY);
        let slots = self.slots.read().unwrap_or_else(PoisonError::into_inner).clone();
        let (mut events, mut limited, mut oldest) = (Vec::new(), false, 0);
        for slot in slots {
            let history = slot.history.lock().unwrap_or_else(PoisonError::into_inner);
            let (found, more) = history.find(&request.query, request.since, max);
            limited |= more;
            if let Some(first) = history.oldest() {
                oldest = if oldest == 0 { first } else { oldest.min(first) };
            }
            let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
            let ready = slot.ready.load(Ordering::SeqCst);
            let mut dirs = HashMap::new();
            for e in found {
                let now = if ready && !e.burst && e.kind != history::Kind::Deleted && e.kind != history::Kind::Emptied {
                    now_at(&tree, e.file, slot.letter, &mut dirs)
                } else {
                    None
                };
                events.push(HistoryEvent {
                    time: e.time,
                    kind: e.kind,
                    dir: e.dir,
                    path: e.path.clone(),
                    to: e.to.clone(),
                    was: e.was.clone(),
                    now,
                    items: e.items,
                    burst: e.burst,
                });
            }
        }
        events.sort_by_key(|e| std::cmp::Reverse(e.time));
        if events.len() > max {
            events.truncate(max);
            limited = true;
        }
        HistoryAnswer {
            events,
            limited,
            oldest,
            elapsed: ms(started),
        }
    }
}

/// Where the file `file` (a file reference) is now, if its record still holds it.
fn now_at(tree: &Tree, file: u64, letter: char, dirs: &mut HashMap<u32, String>) -> Option<String> {
    let (number, seq) = tree::split_ref(file);
    let rec = tree
        .rec(u32::try_from(number).ok()?)
        .filter(|r| r.used() && r.seq() == seq && r.first_link != NONE)?;
    Some(format!("{letter}:\\{}", tree.path(rec.first_link, dirs)?))
}

/// What a ranked search compares names with: the first word typed (or the last segment of a path), folded,
/// without wildcards.
fn ranking_word(names: &[String]) -> String {
    names
        .first()
        .map(|w| {
            let seg = w.rsplit(['\\', '/', ':']).find(|s| !s.is_empty()).unwrap_or(w);
            query::fold(seg).replace(['*', '?', '"'], "")
        })
        .unwrap_or_default()
}

/// The labels and tags that exist on the drives nearest to the ones `filters` asks for, if any are near.
fn nearest_marks(targets: &[(Arc<Slot>, u32)], filters: &Filters) -> Option<query::MarksFilter> {
    let (mut labels, mut tags) = (Vec::new(), Vec::new());
    for (slot, _) in targets {
        let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
        labels.extend(tree.label_counts().into_iter().map(|(n, _)| n));
        tags.extend(tree.tag_counts().into_iter().map(|(n, _)| n));
    }
    let (labels, tags): (Vec<&str>, Vec<&str>) = (
        labels.iter().map(String::as_str).collect(),
        tags.iter().map(String::as_str).collect(),
    );
    filters.marks.nearest(&labels, &tags)
}

/// What the passes of one name search share.
struct SearchRun<'a> {
    targets: &'a [(Arc<Slot>, u32)],
    request: &'a SearchRequest,
    /// The time ages count from (a FILETIME).
    now: i64,
    excludes: &'a Excludes,
    /// What a ranked search compares names with.
    word: &'a [u8],
    max: usize,
    gone: &'a (dyn Fn() -> bool + Sync),
}

impl SearchRun<'_> {
    /// A broken-pipe error once the client has gone.
    ///
    /// # Errors
    ///
    /// A broken-pipe error once the client has gone.
    fn check(&self) -> io::Result<()> {
        if (self.gone)() {
            Err(io::Error::from_raw_os_error(ERROR_BROKEN_PIPE))
        } else {
            Ok(())
        }
    }

    /// The search of one target's folder.
    fn search<'s>(&'s self, matcher: &'s NameMatcher, filters: &'s Filters, scope: u32) -> Search<'s> {
        Search {
            matcher,
            filters,
            now: self.now,
            scope,
            hidden: self.request.hidden,
            excludes: self.excludes,
        }
    }

    /// Sends the matches of one pass: with `words`, those whose tags, labels or comments hold them follow
    /// the ones whose names match. Returns how many were sent, and whether there were more.
    ///
    /// # Errors
    ///
    /// Any error from writing to `out`, and a broken-pipe error once the client has gone.
    fn send(
        &self,
        matcher: &NameMatcher,
        filters: &Filters,
        words: Option<&[String]>,
        out: &mut dyn Write,
    ) -> io::Result<(usize, bool)> {
        // A count needs no order, so it is never ranked.
        let (mut count, mut limited) = if self.request.matching.rank && !self.request.answer.count_only {
            self.send_ranked(matcher, filters, out)?
        } else {
            self.send_unranked(matcher, filters, out)?
        };
        if let Some(words) = words {
            self.send_marks(matcher, filters, words, (&mut count, &mut limited), out)?;
        }
        Ok((count, limited))
    }

    /// Sends the names that match, drive by drive, as they come.
    ///
    /// # Errors
    ///
    /// Any error from writing to `out`, and a broken-pipe error once the client has gone.
    fn send_unranked(
        &self,
        matcher: &NameMatcher,
        filters: &Filters,
        out: &mut dyn Write,
    ) -> io::Result<(usize, bool)> {
        let (mut count, mut limited) = (0, false);
        for (slot, scope) in self.targets {
            if count >= self.max {
                limited = true;
                break;
            }
            self.check()?;
            // Results are encoded under the lock (ids are only valid until the next change), then sent.
            let (mut frames, found) = {
                let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
                let search = self.search(matcher, filters, *scope);
                if self.request.answer.count_only {
                    // Counted, and no path put together or sent for any of them.
                    (Vec::new(), tree.search_until(&search, self.gone).len())
                } else {
                    collect_hits_framed(&tree, slot.letter, &search, self.max - count, self.gone)
                }
            };
            self.check()?;
            self.send_frames(&mut frames, found, (&mut count, &mut limited), out)?;
        }
        Ok((count, limited))
    }

    /// Sends the items whose tags, labels or comments hold `words`, after the ones whose names match.
    /// `sent` is how many have been sent so far, and whether there were more.
    ///
    /// # Errors
    ///
    /// Any error from writing to `out`, and a broken-pipe error once the client has gone.
    fn send_marks(
        &self,
        matcher: &NameMatcher,
        filters: &Filters,
        words: &[String],
        sent: (&mut usize, &mut bool),
        out: &mut dyn Write,
    ) -> io::Result<()> {
        let (count, limited) = sent;
        for (slot, scope) in self.targets {
            self.check()?;
            let (mut frames, found) = {
                let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
                let search = self.search(matcher, filters, *scope);
                let found = tree.search_marks(&search, words, self.gone);
                let taken = &found[..found.len().min(self.max - *count)];
                let drive = format!("{}:\\", slot.letter);
                let taken = if self.request.answer.count_only { &[][..] } else { taken };
                let frames: Vec<Vec<u8>> = taken
                    .chunks(BATCH)
                    .map(|c| encode_hits(&tree, c.iter().copied(), &drive, true))
                    .collect();
                (frames, found.len())
            };
            self.check()?;
            self.send_frames(&mut frames, found, (&mut *count, &mut *limited), out)?;
        }
        Ok(())
    }

    /// Counts the `found` matches of one drive towards the limit, and sends its frames.
    ///
    /// # Errors
    ///
    /// Any error from writing to `out`.
    fn send_frames(
        &self,
        frames: &mut [Vec<u8>],
        found: usize,
        sent: (&mut usize, &mut bool),
        out: &mut dyn Write,
    ) -> io::Result<()> {
        let (count, limited) = sent;
        let taken = found.min(self.max - *count);
        *limited |= taken < found;
        *count += taken;
        for frame in frames {
            proto::write_frame_with_head(out, FRAME_HITS, frame)?;
        }
        Ok(())
    }

    /// A ranked search's answer: every drive's matches ranked, and the best of them all sent, best first.
    /// How many were sent, and whether there were more.
    /// Gives up (a broken-pipe error) once the client has gone, between drives and before ranking.
    ///
    /// # Errors
    ///
    /// Any error from writing to `out`, and a broken-pipe error once the client has gone.
    fn send_ranked(&self, matcher: &NameMatcher, filters: &Filters, out: &mut dyn Write) -> io::Result<(usize, bool)> {
        let (targets, max, gone) = (self.targets, self.max, self.gone);
        // Single-drive fast path: `rank_edits_until` already returns the best `max` in rank order,
        // so encode each batch straight into ready-to-send frames without re-sorting or double-copying.
        if let [(slot, scope)] = targets {
            self.check()?;
            let drive = format!("{}:\\", slot.letter);
            let (mut frames, sent, total) = {
                let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
                let search = self.search(matcher, filters, *scope);
                let found = tree.search_until_edits(&search, gone);
                self.check()?;
                let total = found.len();
                let ranked = tree.rank_edits_until(&found, self.word, max, gone);
                self.check()?;
                let (frames, sent) = encode_ranked_frames(&tree, &ranked, &drive, gone);
                (frames, sent, total)
            };
            self.check()?;
            for frame in &mut frames {
                proto::write_frame_with_head(out, FRAME_HITS, frame)?;
            }
            return Ok((sent, total > sent));
        }
        let mut total = 0;
        // Only the best `max` so far is kept, so memory holds one `max`'s worth of hits, not one per target.
        let mut best = Encoded::default();
        for (slot, scope) in targets {
            self.check()?;
            // Ranked and encoded under the lock: ids are only valid until the next change. The merge needs only
            // the encoded hits, so changes may go on meanwhile.
            let encoded = {
                let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
                let search = self.search(matcher, filters, *scope);
                let found = tree.search_until_edits(&search, gone);
                self.check()?;
                total += found.len();
                let ranked = tree.rank_edits_until(&found, self.word, max, gone);
                self.check()?;
                encode_ranked(&tree, &ranked, &format!("{}:\\", slot.letter), gone)
            };
            // A target's own best are at most `max` already: the first that has any is kept as it is.
            best = if best.1.is_empty() {
                encoded
            } else {
                merge_ranked(&best, &encoded, max)
            };
        }
        let sent = best.1.len();
        for chunk in best.1.chunks(BATCH) {
            let mut frame = Vec::with_capacity(5 + chunk.len() * 96);
            frame.extend_from_slice(&[0u8; 5]);
            for (_, at) in chunk {
                frame.extend_from_slice(&best.0[at.clone()]);
            }
            proto::write_frame_with_head(out, FRAME_HITS, &mut frame)?;
        }
        Ok((sent, total > sent))
    }
}

/// Encoded hits, one after another, with each one's rank and where it is, in rank order.
type Encoded = (Vec<u8>, Vec<(Rank, std::ops::Range<usize>)>);

/// The best `max` of two rank-ordered lists, in rank order, in a new buffer (so what is dropped is freed).
/// Among equal ranks the hits of `kept` come first, so earlier targets win ties.
fn merge_ranked(kept: &Encoded, new: &Encoded, max: usize) -> Encoded {
    let (mut i, mut j) = (0, 0);
    let mut hits = Vec::with_capacity(max.min(kept.1.len() + new.1.len()));
    let mut bytes = Vec::new();
    while hits.len() < max {
        let (rank, at, src) = match (kept.1.get(i), new.1.get(j)) {
            (Some((a, _)), Some((b, at))) if (b.score, b.len) < (a.score, a.len) => {
                j += 1;
                (b, at, &new.0)
            }
            (Some((a, at)), _) => {
                i += 1;
                (a, at, &kept.0)
            }
            (None, Some((b, at))) => {
                j += 1;
                (b, at, &new.0)
            }
            (None, None) => break,
        };
        let start = bytes.len();
        bytes.extend_from_slice(&src[at.clone()]);
        hits.push((*rank, start..bytes.len()));
    }
    (bytes, hits)
}

/// Encodes already-ranked single-drive hits directly into framed batches (each prefixed with a
/// 5-byte frame header placeholder for `write_frame_with_head`).
fn encode_ranked_frames(
    tree: &Tree,
    ranked: &[Rank],
    drive: &str,
    gone: &(dyn Fn() -> bool + Sync),
) -> (Vec<Vec<u8>>, usize) {
    let mut dirs: HashMap<u32, String, std::hash::BuildHasherDefault<crate::growth::RecordHasher>> = HashMap::default();
    let mut path_buf = String::with_capacity(256);
    let mut frames = Vec::with_capacity(ranked.len().div_ceil(BATCH));
    let mut sent = 0usize;
    for chunk in ranked.chunks(BATCH) {
        if gone() {
            break;
        }
        let mut frame = Vec::with_capacity(5 + chunk.len() * 96);
        frame.extend_from_slice(&[0u8; 5]);
        let mut in_frame = 0usize;
        for (i, &rank) in chunk.iter().enumerate() {
            if i.trailing_zeros() >= 10 && gone() {
                return (frames, sent);
            }
            if !tree.write_path_into(rank.id, drive, &mut dirs, &mut path_buf) {
                continue;
            }
            let Some(rec) = tree.rec(tree.link(rank.id).rec) else {
                continue;
            };
            proto::encode_hit_raw(
                &mut frame,
                &path_buf,
                rec.dir(),
                rec.attrs(),
                rec.size(),
                unix_ms(rec.modified),
                0,
            );
            in_frame += 1;
        }
        if in_frame > 0 {
            sent += in_frame;
            frames.push(frame);
        }
    }
    (frames, sent)
}

/// The hits of `ranked`, encoded one after another, with where each one is.
fn encode_ranked(
    tree: &Tree,
    ranked: &[Rank],
    drive: &str,
    gone: &(dyn Fn() -> bool + Sync),
) -> (Vec<u8>, Vec<(Rank, std::ops::Range<usize>)>) {
    let mut dirs: HashMap<u32, String, std::hash::BuildHasherDefault<crate::growth::RecordHasher>> = HashMap::default();
    let mut path_buf = String::with_capacity(256);
    let mut out = Vec::with_capacity(ranked.len() * 96);
    let mut hits = Vec::with_capacity(ranked.len());
    for (i, &rank) in ranked.iter().enumerate() {
        if i.trailing_zeros() >= 10 && gone() {
            break;
        }
        if !tree.write_path_into(rank.id, drive, &mut dirs, &mut path_buf) {
            continue;
        }
        let Some(rec) = tree.rec(tree.link(rank.id).rec) else {
            continue;
        };
        let start = out.len();
        proto::encode_hit_raw(
            &mut out,
            &path_buf,
            rec.dir(),
            rec.attrs(),
            rec.size(),
            unix_ms(rec.modified),
            0,
        );
        hits.push((rank, start..out.len()));
    }
    (out, hits)
}

pub(crate) fn collect_hits(tree: &Tree, letter: char, search: &Search, max: usize) -> (Vec<Vec<u8>>, usize) {
    collect_hits_until(tree, letter, search, max, &|| false, false)
}

/// [`collect_hits`], with a scan that `gone` can end and a reserved 5-byte frame header at the start of each chunk.
fn collect_hits_framed(
    tree: &Tree,
    letter: char,
    search: &Search,
    max: usize,
    gone: &(dyn Fn() -> bool + Sync),
) -> (Vec<Vec<u8>>, usize) {
    collect_hits_until(tree, letter, search, max, gone, true)
}

/// [`collect_hits`], with a scan that `gone` can end (see `Tree::search_until`); nothing is encoded then.
fn collect_hits_until(
    tree: &Tree,
    letter: char,
    search: &Search,
    max: usize,
    gone: &(dyn Fn() -> bool + Sync),
    with_head: bool,
) -> (Vec<Vec<u8>>, usize) {
    let found = tree.search_until(search, gone);
    if gone() {
        return (Vec::new(), 0);
    }
    let drive = format!("{letter}:\\");
    let frames = found[..found.len().min(max)]
        .par_chunks(BATCH)
        .map(|ids| encode_hits(tree, ids.iter().map(|&id| (id, 0)), &drive, with_head))
        .collect();
    (frames, found.len())
}

/// The hits of `ids`, each with how it was found (0: by its name).
fn encode_hits(tree: &Tree, ids: impl ExactSizeIterator<Item = (u32, u8)>, drive: &str, with_head: bool) -> Vec<u8> {
    let mut dirs: HashMap<u32, String, std::hash::BuildHasherDefault<crate::growth::RecordHasher>> = HashMap::default();
    let mut path_buf = String::with_capacity(256);
    let mut out = Vec::with_capacity(ids.len() * 96 + if with_head { 5 } else { 0 });
    if with_head {
        out.extend_from_slice(&[0u8; 5]);
    }
    for (id, by) in ids {
        if !tree.write_path_into(id, drive, &mut dirs, &mut path_buf) {
            continue;
        }
        let Some(rec) = tree.rec(tree.link(id).rec) else {
            continue;
        };
        proto::encode_hit_raw(
            &mut out,
            &path_buf,
            rec.dir(),
            rec.attrs(),
            rec.size(),
            unix_ms(rec.modified),
            by,
        );
    }
    out
}

/// The drive letter and the path below its root, for `C:\Users\me` or `\\?\C:\Users\me`.
pub(super) fn split_drive(path: &str) -> Option<(char, &str)> {
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    let (drive, rest) = path.split_once(':')?;
    let letter = drive.parse::<char>().ok().filter(char::is_ascii_alphabetic)?;
    // "C:docs" means "docs in C:'s current folder", which a service can't know.
    if !(rest.is_empty() || rest.starts_with(['\\', '/'])) {
        return None;
    }
    Some((letter.to_ascii_uppercase(), rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encoded(hits: &[(u32, u32, &str)]) -> Encoded {
        let (mut bytes, mut list) = (Vec::new(), Vec::new());
        for (id, &(score, len, text)) in (0..).zip(hits) {
            let start = bytes.len();
            bytes.extend_from_slice(text.as_bytes());
            list.push((Rank { score, len, id }, start..bytes.len()));
        }
        (bytes, list)
    }

    fn texts(e: &Encoded) -> Vec<&str> {
        e.1.iter()
            .map(|(_, at)| std::str::from_utf8(&e.0[at.clone()]).unwrap())
            .collect()
    }

    #[test]
    fn merging_keeps_the_best_max_in_order_and_the_kept_first_on_ties() {
        let kept = encoded(&[(1, 5, "k1"), (2, 4, "k2"), (2, 9, "k3"), (3, 1, "k4")]);
        let new = encoded(&[(0, 7, "n1"), (2, 4, "n2"), (2, 9, "n3"), (2, 10, "n4"), (4, 1, "n5")]);
        let all = merge_ranked(&kept, &new, 100);
        assert_eq!(texts(&all), ["n1", "k1", "k2", "n2", "k3", "n3", "n4", "k4", "n5"]);
        let best = merge_ranked(&kept, &new, 5);
        assert_eq!(texts(&best), ["n1", "k1", "k2", "n2", "k3"]);
        assert_eq!(best.0.len(), 10, "only the kept hits' bytes are copied");
        let keys: Vec<_> = best.1.iter().map(|(r, _)| (r.score, r.len)).collect();
        assert!(keys.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(texts(&merge_ranked(&Encoded::default(), &new, 2)), ["n1", "n2"]);
        assert_eq!(texts(&merge_ranked(&kept, &Encoded::default(), 2)), ["k1", "k2"]);
        assert_eq!(merge_ranked(&kept, &new, 0).1.len(), 0);
    }
}
