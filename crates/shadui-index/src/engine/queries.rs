//! The answers to the app's requests: searches, sizes, listings, disk usage, history and marks.

use super::{
    BATCH, ERROR_BROKEN_PIPE, Engine, FolderError, MAX_HISTORY, MAX_HITS, MAX_USAGE_DEPTH, MAX_USAGE_ITEMS, MapAnswer,
    Slot, merged, ms, now_ms,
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
                    let stats = slot.counts();
                    (status.files, status.folders, status.memory) = (stats.files, stats.folders, stats.memory);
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
    pub fn search_until(
        &self,
        request: &SearchRequest,
        out: &mut dyn Write,
        gone: &(dyn Fn() -> bool + Sync),
    ) -> io::Result<()> {
        let _req = self.begin_request();
        let started = Instant::now();
        let check = || {
            if gone() {
                Err(io::Error::from_raw_os_error(ERROR_BROKEN_PIPE))
            } else {
                Ok(())
            }
        };
        let (names, filters) = match query::parse(&request.query) {
            Ok(parsed) => parsed,
            Err(why) => return proto::write_message(out, &Message::error(why)),
        };
        if names.is_empty() && filters.is_empty() {
            return proto::write_message(out, &Message::error("Type part of a file name to search for"));
        }
        let matcher = NameMatcher::from_terms(names.clone());
        let now = now_ms() * 10_000 + 116_444_736_000_000_000;
        let excludes = Excludes::new(&request.exclude);
        let (mut targets, mut indexed, mut skipped) = (Vec::new(), Vec::new(), Vec::new());
        for root in &request.roots {
            let target = split_drive(root).and_then(|(letter, rest)| {
                let slot = self.ready_slot(letter)?;
                let scope = slot.tree.read().unwrap_or_else(PoisonError::into_inner).resolve(rest)?;
                Some((slot, scope))
            });
            match target {
                Some(target) => {
                    targets.push(target);
                    indexed.push(root.clone());
                }
                None => skipped.push(root.clone()),
            }
        }
        proto::write_message(out, &Message::Plan { indexed, skipped })?;
        targets.retain(|(slot, _)| matcher.wants_drive(slot.letter));

        let max = request.max_results.filter(|&m| m > 0).unwrap_or(MAX_HITS).min(MAX_HITS);
        // What a ranked search compares names with: the first word typed (or the last segment of a path), folded, without wildcards.
        let word = names
            .first()
            .map(|w| {
                let seg = w.rsplit(['\\', '/', ':']).find(|s| !s.is_empty()).unwrap_or(w);
                query::fold(seg).replace(['*', '?', '"'], "")
            })
            .unwrap_or_default();
        // Plain words only: a wildcard or a path looks at names alone.
        let words: Option<Vec<String>> =
            (request.marks && !names.is_empty() && names.iter().all(|t| !t.contains(['*', '?', '\\', '/', ':'])))
                .then(|| names.iter().map(|t| query::fold(t)).collect());
        let mut send = |matcher: &NameMatcher, filters: &Filters, by_marks: bool| -> io::Result<(usize, bool)> {
            // A count needs no order, so it is never ranked.
            let (mut count, mut limited) = if request.rank && !request.count_only {
                send_ranked(
                    &targets,
                    matcher,
                    filters,
                    now,
                    request.hidden,
                    &excludes,
                    word.as_bytes(),
                    max,
                    gone,
                    out,
                )?
            } else {
                let (mut count, mut limited) = (0, false);
                for (slot, scope) in &targets {
                    if count >= max {
                        limited = true;
                        break;
                    }
                    check()?;
                    // Results are encoded under the lock (ids are only valid until the next change), then sent.
                    let (mut frames, found) = {
                        let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
                        let search = Search {
                            matcher,
                            filters,
                            now,
                            scope: *scope,
                            hidden: request.hidden,
                            excludes: &excludes,
                        };
                        if request.count_only {
                            // Counted, and no path put together or sent for any of them.
                            (Vec::new(), tree.search_until(&search, gone).len())
                        } else {
                            collect_hits_framed(&tree, slot.letter, &search, max - count, gone)
                        }
                    };
                    check()?;
                    let taken = found.min(max - count);
                    limited |= taken < found;
                    count += taken;
                    for frame in &mut frames {
                        proto::write_frame_with_head(out, FRAME_HITS, frame)?;
                    }
                }
                (count, limited)
            };
            if let Some(words) = words.as_ref().filter(|_| by_marks) {
                for (slot, scope) in &targets {
                    check()?;
                    let (mut frames, found) = {
                        let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
                        let search = Search {
                            matcher,
                            filters,
                            now,
                            scope: *scope,
                            hidden: request.hidden,
                            excludes: &excludes,
                        };
                        let found = tree.search_marks(&search, words, gone);
                        let taken = &found[..found.len().min(max - count)];
                        let drive = format!("{}:\\", slot.letter);
                        let taken = if request.count_only { &[][..] } else { taken };
                        let frames: Vec<Vec<u8>> = taken
                            .chunks(BATCH)
                            .map(|c| encode_hits_by(&tree, c, &drive, true))
                            .collect();
                        (frames, found.len())
                    };
                    check()?;
                    let taken = found.min(max - count);
                    limited |= taken < found;
                    count += taken;
                    for frame in &mut frames {
                        proto::write_frame_with_head(out, FRAME_HITS, frame)?;
                    }
                }
            }
            Ok((count, limited))
        };
        let (mut count, mut limited) = send(&matcher, &filters, true)?;
        // Nothing as typed: a tag or label that nothing has gives way to the nearest that something has.
        let mut nearer = None;
        if count == 0 && request.fuzzy && !filters.marks.is_empty() {
            let (mut labels, mut tags) = (Vec::new(), Vec::new());
            for (slot, _) in &targets {
                let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
                labels.extend(tree.label_counts().into_iter().map(|(n, _)| n));
                tags.extend(tree.tag_counts().into_iter().map(|(n, _)| n));
            }
            let (labels, tags): (Vec<&str>, Vec<&str>) = (
                labels.iter().map(String::as_str).collect(),
                tags.iter().map(String::as_str).collect(),
            );
            if let Some(marks) = filters.marks.nearest(&labels, &tags) {
                check()?;
                let swapped = Filters {
                    marks,
                    ..filters.clone()
                };
                (count, limited) = send(&matcher, &swapped, true)?;
                nearer = Some(swapped);
            }
        }
        let fuzzy_marks = count > 0 && nearer.is_some();
        // Still nothing: close matches of the names, when asked for and a word is long enough to have typos.
        let near = if count == 0 && request.fuzzy {
            NameMatcher::near(names)
        } else {
            None
        };
        if let Some(near) = &near {
            check()?;
            (count, limited) = send(near, nearer.as_ref().unwrap_or(&filters), false)?;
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

    /// Folder sizes: the folder's total and the total of each folder in it; with `count`, how many files
    /// and folders are below it too (O(1) lookup).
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
                    .map(|ids| encode_hits(&tree, ids, &drive, true))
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
            Err(why) => proto::write_message(out, &Message::error(why)),
        }
    }

    /// Answers a disk-usage map: one frame with the map, one with what its items held at the mark
    /// closest to `since` when that's asked for, then a summary.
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
            Err(why) => proto::write_message(out, &Message::error(why)),
        }
    }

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

/// Searches one drive and encodes up to `max` results into frames; also returns how many matched.
/// A ranked search's answer: every drive's matches ranked, and the best `max` of them all sent, best first.
/// How many were sent, and whether there were more.
/// Gives up (a broken-pipe error) once `gone` says the client has gone, between drives and before ranking.
#[expect(
    clippy::too_many_arguments,
    reason = "independent inputs of one ranked search: scope, pattern, filters and output"
)]
fn send_ranked(
    targets: &[(Arc<Slot>, u32)],
    matcher: &NameMatcher,
    filters: &Filters,
    now: i64,
    hidden: bool,
    excludes: &Excludes,
    word: &[u8],
    max: usize,
    gone: &(dyn Fn() -> bool + Sync),
    out: &mut dyn Write,
) -> io::Result<(usize, bool)> {
    let check = || {
        if gone() {
            Err(io::Error::from_raw_os_error(ERROR_BROKEN_PIPE))
        } else {
            Ok(())
        }
    };
    // Single-drive fast path: `rank_edits_until` already returns the best `max` in rank order,
    // so encode each batch straight into ready-to-send frames without re-sorting or double-copying.
    if let [(slot, scope)] = targets {
        check()?;
        let drive = format!("{}:\\", slot.letter);
        let (mut frames, sent, total) = {
            let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
            let search = Search {
                matcher,
                filters,
                now,
                scope: *scope,
                hidden,
                excludes,
            };
            let found = tree.search_until_edits(&search, gone);
            check()?;
            let total = found.len();
            let ranked = tree.rank_edits_until(&found, word, max, gone);
            check()?;
            let (frames, sent) = encode_ranked_frames(&tree, &ranked, &drive, gone);
            (frames, sent, total)
        };
        check()?;
        for frame in &mut frames {
            proto::write_frame_with_head(out, FRAME_HITS, frame)?;
        }
        return Ok((sent, total > sent));
    }
    let mut total = 0;
    let mut drives = Vec::with_capacity(targets.len());
    for (slot, scope) in targets {
        check()?;
        // Ranked and encoded under the lock: ids are only valid until the next change.
        let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
        let search = Search {
            matcher,
            filters,
            now,
            scope: *scope,
            hidden,
            excludes,
        };
        let found = tree.search_until_edits(&search, gone);
        check()?;
        total += found.len();
        let ranked = tree.rank_edits_until(&found, word, max, gone);
        check()?;
        drives.push(encode_ranked(&tree, &ranked, &format!("{}:\\", slot.letter), gone));
    }
    let mut best: Vec<(Rank, usize, std::ops::Range<usize>)> = drives
        .iter()
        .enumerate()
        .flat_map(|(d, (_, hits))| hits.iter().map(move |(rank, at)| (*rank, d, at.clone())))
        .collect();
    best.sort_unstable_by_key(|&(rank, ..)| (rank.score, rank.len));
    best.truncate(max);
    for chunk in best.chunks(BATCH) {
        let mut frame = Vec::with_capacity(5 + chunk.len() * 96);
        frame.extend_from_slice(&[0u8; 5]);
        for (_, d, at) in chunk {
            frame.extend_from_slice(&drives[*d].0[at.clone()]);
        }
        proto::write_frame_with_head(out, FRAME_HITS, &mut frame)?;
    }
    Ok((best.len(), total > best.len()))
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
        .map(|ids| encode_hits(tree, ids, &drive, with_head))
        .collect();
    (frames, found.len())
}

fn encode_hits(tree: &Tree, ids: &[u32], drive: &str, with_head: bool) -> Vec<u8> {
    let mut dirs: HashMap<u32, String, std::hash::BuildHasherDefault<crate::growth::RecordHasher>> = HashMap::default();
    let mut path_buf = String::with_capacity(256);
    let mut out = Vec::with_capacity(ids.len() * 96 + if with_head { 5 } else { 0 });
    if with_head {
        out.extend_from_slice(&[0u8; 5]);
    }
    for &id in ids {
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
            0,
        );
    }
    out
}

/// The hits of `ids`, each with how it was found (0: by its name).
fn encode_hits_by(tree: &Tree, ids: &[(u32, u8)], drive: &str, with_head: bool) -> Vec<u8> {
    let mut dirs: HashMap<u32, String, std::hash::BuildHasherDefault<crate::growth::RecordHasher>> = HashMap::default();
    let mut path_buf = String::with_capacity(256);
    let mut out = Vec::with_capacity(ids.len() * 96 + if with_head { 5 } else { 0 });
    if with_head {
        out.extend_from_slice(&[0u8; 5]);
    }
    for &(id, by) in ids {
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
