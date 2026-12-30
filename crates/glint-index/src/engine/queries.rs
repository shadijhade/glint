//! The answers to the app's requests: searches, sizes, listings, disk usage, history and marks.

use super::{
    BATCH, ERROR_BROKEN_PIPE, Engine, FolderError, MAX_HISTORY, MAX_HITS, MAX_TARGETS, MAX_USAGE_DEPTH,
    MAX_USAGE_ITEMS, MapAnswer, Slot, merged, ms, now_ms,
};
use crate::filetime;
use crate::growth::RecordHasher;
use crate::history;
use crate::proto::{
    self, FRAME_GROWTH, FRAME_HEAD, FRAME_HITS, FRAME_USAGE, GrowthSummary, HistoryAnswer, HistoryEvent,
    HistoryRequest, Message, NEW, NO_PARENT, OnDisk, SearchRequest, Sizes, Status, UsageNodeOf, UsageRequest,
    UsageSummary, WRITTEN, unix_ms,
};
use crate::query::{Excludes, NameMatcher};
use crate::tree::{self, Counting, Marked, NONE, ROOT, Rank, Rec, Search, Tree};
use crate::wtf8;
use glint_query::{Filters, Query};
use rayon::prelude::*;
use std::collections::HashMap;
use std::hash::BuildHasherDefault;
use std::io::{self, Write};
use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError, RwLockReadGuard};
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

    /// Whether the file at `path`, in WTF-8, is there. None when the index can't tell: the drive isn't indexed or is
    /// still being read, or a link on the way leads elsewhere.
    pub(crate) fn has_file(&self, path: &[u8]) -> Option<bool> {
        let (letter, rest) = split_drive(path)?;
        let slot = self.ready_slot(letter)?;
        let tree = tree_if_ready(&slot, slot.tree.read().unwrap_or_else(PoisonError::into_inner))?;
        tree.has_file(rest)
    }

    /// Every tag on the ready drives, with how many items have it, hidden ones included, most used first.
    pub(crate) fn tags(&self) -> Vec<(String, u64)> {
        let _req = self.begin_request();
        let every = Counting {
            hidden: true,
            excludes: &Excludes::default(),
        };
        merged(
            self.ready_slots()
                .iter()
                .flat_map(|s| s.tree.read().unwrap_or_else(PoisonError::into_inner).tag_counts(every)),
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
    /// have a comment: of the items a search with `hidden` and `exclude` finds (`Request::Marks`).
    pub(crate) fn marks(&self, hidden: bool, exclude: &[String]) -> proto::MarkCounts {
        let _req = self.begin_request();
        let excludes = Excludes::new(exclude);
        let counting = Counting {
            hidden,
            excludes: &excludes,
        };
        let slots = self.ready_slots();
        let trees: Vec<_> = slots
            .iter()
            .map(|s| s.tree.read().unwrap_or_else(PoisonError::into_inner))
            .collect();
        proto::MarkCounts {
            labels: merged(trees.iter().flat_map(|t| t.label_counts(counting))),
            tags: merged(trees.iter().flat_map(|t| t.tag_counts(counting))),
            comments: trees.iter().map(|t| t.comments(counting)).sum(),
        }
    }

    /// The marked items right inside `path`, never with a comment's text.
    ///
    /// # Errors
    ///
    /// `NotLocal` when `path` isn't on a drive letter, `DriveNotIndexed` when its drive isn't ready, `NotThere` when
    /// it doesn't exist, `NotAFolder` when it isn't a folder, and `MarksPending` when some marks are still being
    /// read.
    pub(crate) fn marks_in(&self, path: &str) -> Result<Vec<proto::MarkedChild>, FolderError> {
        let _req = self.begin_request();
        let (letter, rest) = split_drive(path.as_bytes()).ok_or(FolderError::NotLocal)?;
        let slot = self.ready_slot(letter).ok_or(FolderError::DriveNotIndexed)?;
        let guard = tree_if_ready(&slot, slot.tree.read().unwrap_or_else(PoisonError::into_inner))
            .ok_or(FolderError::DriveNotIndexed)?;
        let tree: &Tree = &guard;
        let dir = tree.resolve_wtf8(rest).ok_or(FolderError::NotThere)?;
        tree.rec(dir).filter(|r| r.dir()).ok_or(FolderError::NotAFolder)?;
        // This runs on every folder opened. The marked records (and those still to be read) number a few hundred
        // and the drive's names millions, so it walks those records instead of listing the folder.
        let inside = |rec: u32| {
            tree.links_of(rec).filter(move |&id| {
                tree.link(id).is_some_and(|link| {
                    link.flags & tree::LINK_USED != 0 && link.parent == dir && link.rec >= tree::FIRST_USER_RECORD
                })
            })
        };
        // An item whose marks are still unread (far.rs) would look unmarked, so the app reads the files itself.
        if tree.far.iter().any(|&rec| inside(rec).next().is_some()) {
            return Err(FolderError::MarksPending);
        }
        let mut children: Vec<(u32, &Marked)> = tree
            .marks
            .iter()
            .flat_map(|(&rec, marked)| inside(rec).map(move |id| (id, marked)))
            .collect();
        // Folder order (by name record), not the map's order.
        children.sort_unstable_by_key(|&(id, _)| id);
        Ok(children
            .into_iter()
            .map(|(id, marked)| proto::MarkedChild {
                name: tree.name(id).into_owned(),
                label: marked.label.to_string(),
                tags: marked.tags.lines().map(str::to_string).collect(),
                comment: !marked.comment.is_empty(),
            })
            .collect())
    }

    pub(crate) fn status(&self) -> Status {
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

    /// Answers a name search with a plan, result frames, then a summary. The hits' paths are WTF-8 with `wtf8`,
    /// and otherwise UTF-8 with U+FFFD for each unpaired surrogate.
    ///
    /// Stops as soon as `gone` reports the client has left. A fast typist's app closes the connection of the
    /// search a newer key press replaced, and without this the scan (every name on every drive, then the ranking,
    /// under the tree's read lock) would run to its end and find the pipe closed only at the first write.
    /// Ends with a broken-pipe error, as such a write would.
    ///
    /// # Errors
    ///
    /// When writing to `out` fails, or with a broken-pipe error once `gone` says the client has gone.
    pub(crate) fn search_until(
        &self,
        request: &SearchRequest,
        wtf8: bool,
        out: &mut dyn Write,
        gone: &(dyn Fn() -> bool + Sync),
    ) -> io::Result<()> {
        let _req = self.begin_request();
        let started = Instant::now();
        let Query { names, filters } = match glint_query::parse(&request.query) {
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
        // Plain words only. A wildcard or a path matches names alone.
        let words: Option<Vec<String>> = (request.answer.marks
            && !names.is_empty()
            && names.iter().all(|t| !t.contains(['*', '?', '\\', '/', ':'])))
        .then(|| names.iter().map(|t| glint_query::fold(t)).collect());
        let run = SearchRun {
            targets: &targets,
            request,
            now: filetime::from_unix_ms(now_ms()),
            excludes: &excludes,
            word: word.as_bytes(),
            max: request.max_results.filter(|&m| m > 0).unwrap_or(MAX_HITS).min(MAX_HITS),
            wtf8,
            gone,
        };
        let (mut count, mut limited) = run.send(&matcher, &filters, words.as_deref(), out)?;
        // No match as typed. A tag or label nothing has is replaced by the nearest one that something has.
        let nearer = if count == 0
            && request.matching.fuzzy
            && !filters.marks().is_empty()
            && let Some(marks) = nearest_marks(
                &targets,
                &filters,
                Counting {
                    hidden: request.hidden,
                    excludes: &excludes,
                },
            ) {
            run.check()?;
            let swapped = filters.clone().with_marks(marks);
            (count, limited) = run.send(&matcher, &swapped, words.as_deref(), out)?;
            Some(swapped)
        } else {
            None
        };
        let fuzzy_marks = count > 0 && nearer.is_some();
        // Still no match. Try close name matches, when requested and a word is long enough to contain a typo.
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

    /// Sends the plan of a search, saying which folders the index covers. Returns the drives to search, each once
    /// with the folders to search on it: at most `MAX_TARGETS` in all. The rest are in the plan as not covered.
    ///
    /// # Errors
    ///
    /// Any error from writing the plan to `out`.
    fn plan_search(
        &self,
        request: &SearchRequest,
        matcher: &NameMatcher,
        out: &mut dyn Write,
    ) -> io::Result<Vec<Target>> {
        let mut folders: Vec<(Arc<Slot>, u32)> = Vec::new();
        let (mut indexed, mut skipped) = (Vec::new(), Vec::new());
        for root in &request.roots {
            let folder = split_drive(root.as_bytes()).and_then(|(letter, rest)| {
                let slot = self.ready_slot(letter)?;
                let scope = {
                    let tree = tree_if_ready(&slot, slot.tree.read().unwrap_or_else(PoisonError::into_inner))?;
                    tree.resolve_wtf8(rest)?
                };
                Some((slot, scope))
            });
            match folder {
                // Named twice. It's searched once, and counts once against `MAX_TARGETS`.
                Some((slot, scope)) if folders.iter().any(|(s, at)| s.letter == slot.letter && *at == scope) => {
                    indexed.push(root.clone());
                }
                Some(folder) if folders.len() < MAX_TARGETS => {
                    folders.push(folder);
                    indexed.push(root.clone());
                }
                _ => skipped.push(root.clone()),
            }
        }
        proto::write_message(out, &Message::Plan { indexed, skipped })?;
        folders.retain(|(slot, _)| matcher.wants_drive(slot.letter));
        let mut targets: Vec<Target> = Vec::new();
        for (slot, scope) in folders {
            match targets.iter_mut().find(|target| target.slot.letter == slot.letter) {
                Some(target) => target.scopes.push(scope),
                None => targets.push(Target {
                    slot,
                    scopes: vec![scope],
                }),
            }
        }
        Ok(targets)
    }

    /// Folder sizes: the folder's total and that of each folder in it. With `count`, also the number of files
    /// and folders below it, an O(1) lookup. With `on_disk`, also what they take up on the disk, which is read from the
    /// first time an app asks for it. The `path` is WTF-8.
    ///
    /// # Errors
    ///
    /// `NotLocal` when `path` isn't on a drive letter, `DriveNotIndexed` when its drive isn't ready, `NotThere` when
    /// it doesn't exist, and `NotAFolder` when it isn't a folder.
    pub(crate) fn sizes(&self, path: &[u8], count: bool, on_disk: bool) -> Result<Sizes, FolderError> {
        let _req = self.begin_request();
        let started = Instant::now();
        let (letter, rest) = split_drive(path).ok_or(FolderError::NotLocal)?;
        let slot = self.ready_slot(letter).ok_or(FolderError::DriveNotIndexed)?;
        let tree = tree_if_ready(&slot, slot.tree.read().unwrap_or_else(PoisonError::into_inner))
            .ok_or(FolderError::DriveNotIndexed)?;
        let dir = tree.resolve_wtf8(rest).ok_or(FolderError::NotThere)?;
        let total = tree.rec(dir).filter(|r| r.dir()).ok_or(FolderError::NotAFolder)?.size();
        let (files, folders) = if count { tree.count_below(dir) } else { (0, 0) };
        let counted = |n| count.then_some(n);
        Ok(Sizes {
            path: wtf8::lossy(path).into_owned(),
            total,
            sizes: tree.child_dirs(dir),
            on_disk: on_disk.then(|| self.sizes_on_disk(&slot, &tree, dir)),
            elapsed: ms(started),
            files: counted(files),
            folders: counted(folders),
        })
    }

    /// Answers a listing of the folder at `path`, in WTF-8, with result frames, as a search does, then a summary.
    /// The paths are sent as `search_until` sends them for `wtf8`.
    ///
    /// # Errors
    ///
    /// Any error from writing to `out`.
    pub(crate) fn list(&self, path: &[u8], wtf8: bool, out: &mut dyn Write) -> io::Result<()> {
        let _req = self.begin_request();
        let started = Instant::now();
        let listed = (|| -> Result<(Vec<HitFrame>, usize), FolderError> {
            let (letter, rest) = split_drive(path).ok_or(FolderError::NotLocal)?;
            let slot = self.ready_slot(letter).ok_or(FolderError::DriveNotIndexed)?;
            // Encoded under the lock: names are only valid until the next change.
            let tree = tree_if_ready(&slot, slot.tree.read().unwrap_or_else(PoisonError::into_inner))
                .ok_or(FolderError::DriveNotIndexed)?;
            let dir = tree.resolve_wtf8(rest).ok_or(FolderError::NotThere)?;
            let ids = tree.list(dir);
            Ok((
                ids.par_chunks(BATCH)
                    .map(|ids| HitEncoder::new(&tree, letter, wtf8).frames(ids.iter().map(|&id| (id, 0))))
                    .collect::<Vec<_>>()
                    .into_iter()
                    .flatten()
                    .collect(),
                ids.len(),
            ))
        })();
        match listed {
            Ok((mut frames, count)) => {
                for frame in &mut frames {
                    frame.send(out)?;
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

    /// Answers a disk-usage map with one frame for the map, one for its items as of the mark closest to
    /// `since` when asked, then a summary. The names are sent as `search_until` sends paths for `wtf8`.
    ///
    /// # Errors
    ///
    /// Any error from writing to `out`.
    pub(crate) fn usage(&self, request: &UsageRequest, wtf8: bool, out: &mut dyn Write) -> io::Result<()> {
        let _req = self.begin_request();
        match self.map(request, wtf8) {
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

    /// The requested disk-usage map: its frame, its items as of the mark closest to `since`, and a summary.
    ///
    /// # Errors
    ///
    /// `NotLocal` when the path isn't on a drive letter, `DriveNotIndexed` when its drive isn't ready, and `NotThere`
    /// when it doesn't exist.
    pub(super) fn map(&self, request: &UsageRequest, wtf8: bool) -> Result<MapAnswer, FolderError> {
        self.map_capped(request, wtf8, FRAME_CAP)
    }

    /// `map`, with a frame payload of at most `cap` bytes. A test asks for a small one, as a real map would need
    /// millions of items to pass the real cap.
    ///
    /// # Errors
    ///
    /// As `map`.
    fn map_capped(&self, request: &UsageRequest, wtf8: bool, cap: usize) -> Result<MapAnswer, FolderError> {
        let started = Instant::now();
        let (letter, rest) = split_drive(request.path.as_bytes()).ok_or(FolderError::NotLocal)?;
        let slot = self.ready_slot(letter).ok_or(FolderError::DriveNotIndexed)?;
        // Encoded under the lock: names are only valid until the next change.
        let tree = tree_if_ready(&slot, slot.tree.read().unwrap_or_else(PoisonError::into_inner))
            .ok_or(FolderError::DriveNotIndexed)?;
        let dir = tree.resolve_wtf8(rest).ok_or(FolderError::NotThere)?;
        let depth = request.depth.clamp(1, MAX_USAGE_DEPTH);
        let most = (request.max_items as usize).min(MAX_USAGE_ITEMS);
        let (items, mut limited) = if request.on_disk {
            let Some(map) = tree.usage_on_disk(dir, depth, most) else {
                self.want_disk(&slot);
                let summary = UsageSummary {
                    path: request.path.clone(),
                    total: 0,
                    items: 0,
                    limited: false,
                    elapsed: ms(started),
                    growth: None,
                    on_disk: Some(OnDisk::Reading),
                };
                return Ok((Vec::new(), None, summary));
            };
            map
        } else {
            tree.usage(dir, depth, most)
        };
        // The marks hold the files' own sizes, which say nothing about what they took up.
        let since = request.since.filter(|_| !request.on_disk);
        let mark = since.and_then(|since| tree.growth.closest(since));
        let mut payload = Vec::with_capacity(items.len() * 48);
        let mut previous = Vec::with_capacity(if mark.is_some() { items.len() } else { 0 });
        let mut sent: u64 = 0;
        for item in &items {
            let (rec, name, parent) = if item.link == NONE {
                let name = tree.rec(dir).map_or(NONE, |r| r.first_link);
                (
                    dir,
                    if dir == ROOT || name == NONE {
                        &[][..]
                    } else {
                        tree.name_bytes(name)
                    },
                    NO_PARENT,
                )
            } else {
                let Some(link) = tree.link(item.link) else { continue };
                (link.rec, tree.name_bytes(item.link), item.parent)
            };
            let Some(r) = tree.rec(rec) else { continue };
            let node = UsageNodeOf {
                parent,
                name: proto::wire_name(name, wtf8),
                dir: item.dir,
                size: item.size,
                modified: unix_ms(r.modified),
                attrs: r.attrs(),
            };
            let before = payload.len();
            proto::encode_usage_node(&mut payload, &node);
            if payload.len() > cap {
                // A frame a reader refuses would lose the whole map, so it keeps what fits and says it was cut.
                payload.truncate(before);
                limited = true;
                break;
            }
            sent += 1;
            if let Some(mark) = mark {
                // For files only whether they were written since is known, because old sizes aren't kept.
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
            items: sent,
            limited,
            elapsed: ms(started),
            growth,
            on_disk: request.on_disk.then_some(OnDisk::Known),
        };
        Ok((payload, mark.map(|_| proto::encode_growth(&previous)), summary))
    }

    /// Renames, moves and deletions on every indexed drive, newest first, with the current location of each
    /// item that still exists.
    pub(crate) fn history(&self, request: &HistoryRequest) -> HistoryAnswer {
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

/// The tree when its drive is still ready under the read lock.
///
/// A reset clears readiness and then the tree under its write lock, so a readiness check made before taking the
/// lock can be stale by the time the tree is read.
fn tree_if_ready<'a>(slot: &Slot, tree: RwLockReadGuard<'a, Tree>) -> Option<RwLockReadGuard<'a, Tree>> {
    slot.ready.load(Ordering::SeqCst).then_some(tree)
}

/// Where the file `file` (a file reference) is now, if its record still holds it. A history answer holds text, so
/// an unpaired surrogate in the path shows as U+FFFD.
fn now_at(tree: &Tree, file: u64, letter: char, dirs: &mut HashMap<u32, Vec<u8>>) -> Option<String> {
    // An event with no file reference (`history::Event::file`).
    if file == 0 {
        return None;
    }
    let (number, seq) = tree::split_ref(file);
    let rec = tree
        .rec(u32::try_from(number).ok()?)
        .filter(|r| r.used() && r.seq() == seq && r.first_link != NONE)?;
    Some(format!("{letter}:\\{}", wtf8::lossy(&tree.path(rec.first_link, dirs)?)))
}

/// The text a ranked search compares names with: the first word (or the last path segment), case-folded and
/// without wildcards.
fn ranking_word(names: &[String]) -> String {
    names
        .first()
        .map(|w| {
            let seg = w.rsplit(['\\', '/', ':']).find(|s| !s.is_empty()).unwrap_or(w);
            glint_query::fold(seg).replace(['*', '?', '"'], "")
        })
        .unwrap_or_default()
}

/// The labels and tags that items the search can find have on the drives (`counting`), nearest to the ones `filters`
/// asks for, if any are near.
fn nearest_marks(targets: &[Target], filters: &Filters, counting: Counting) -> Option<glint_query::MarksFilter> {
    let (mut labels, mut tags) = (Vec::new(), Vec::new());
    for target in targets {
        let tree = target.slot.tree.read().unwrap_or_else(PoisonError::into_inner);
        labels.extend(tree.label_counts(counting).into_iter().map(|(n, _)| n));
        tags.extend(tree.tag_counts(counting).into_iter().map(|(n, _)| n));
    }
    let (labels, tags): (Vec<&str>, Vec<&str>) = (
        labels.iter().map(String::as_str).collect(),
        tags.iter().map(String::as_str).collect(),
    );
    filters.marks().nearest(&labels, &tags)
}

/// A drive to search, and the folders to search on it: one scan of its names, however many there are.
struct Target {
    slot: Arc<Slot>,
    scopes: Vec<u32>,
}

/// State shared by the passes of one name search.
struct SearchRun<'a> {
    targets: &'a [Target],
    request: &'a SearchRequest,
    /// The time ages are measured from, as a FILETIME.
    now: i64,
    excludes: &'a Excludes,
    /// The text a ranked search compares names with.
    word: &'a [u8],
    max: usize,
    /// Paths are sent in WTF-8 (`proto::wire_name`).
    wtf8: bool,
    gone: &'a (dyn Fn() -> bool + Sync),
}

impl SearchRun<'_> {
    /// Fails once the client has gone.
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

    /// The search of one target's folders.
    fn search<'s>(&'s self, matcher: &'s NameMatcher, filters: &'s Filters, scopes: &'s [u32]) -> Search<'s> {
        Search {
            matcher,
            filters,
            now: self.now,
            scopes,
            hidden: self.request.hidden,
            excludes: self.excludes,
        }
    }

    /// Sends the matches of one pass. With `words`, items whose tags, labels or comments contain them follow
    /// the name matches. Returns how many were sent and whether there were more.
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
        for Target { slot, scopes } in self.targets {
            if count >= self.max {
                limited = true;
                break;
            }
            self.check()?;
            // Results are encoded under the lock, because ids are valid only until the next change, then sent.
            let (mut frames, found) = {
                let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
                let search = self.search(matcher, filters, scopes);
                if self.request.answer.count_only {
                    // Counting only. No path is built or sent.
                    (
                        Vec::new(),
                        tree.search_until(&search, self.max - count, self.gone).len(),
                    )
                } else {
                    collect_hits_until(&tree, slot.letter, &search, self.max - count, self.wtf8, self.gone)
                }
            };
            self.check()?;
            self.send_frames(&mut frames, found, (&mut count, &mut limited), out)?;
        }
        Ok((count, limited))
    }

    /// Sends the items whose tags, labels or comments contain `words`, after the name matches.
    /// `sent` is how many have been sent so far. Returns the new count and whether there were more.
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
        for Target { slot, scopes } in self.targets {
            self.check()?;
            let (mut frames, found) = {
                let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
                let search = self.search(matcher, filters, scopes);
                let found = tree.search_marks(&search, words, self.gone);
                let taken = &found[..found.len().min(self.max - *count)];
                let taken = if self.request.answer.count_only { &[][..] } else { taken };
                let mut hits = HitEncoder::new(&tree, slot.letter, self.wtf8);
                let frames: Vec<HitFrame> = taken
                    .chunks(BATCH)
                    .flat_map(|c| hits.frames(c.iter().copied()))
                    .collect();
                (frames, found.len())
            };
            self.check()?;
            self.send_frames(&mut frames, found, (&mut *count, &mut *limited), out)?;
        }
        Ok(())
    }

    /// Counts one drive's `found` matches against the limit and sends their frames.
    ///
    /// # Errors
    ///
    /// Any error from writing to `out`.
    fn send_frames(
        &self,
        frames: &mut [HitFrame],
        found: usize,
        sent: (&mut usize, &mut bool),
        out: &mut dyn Write,
    ) -> io::Result<()> {
        let (count, limited) = sent;
        let taken = found.min(self.max - *count);
        // A hit whose path is too long for a frame is not sent, so it is not counted either. A count-only
        // answer sends no frames but still counts what it found.
        let sent = if self.request.answer.count_only {
            taken
        } else {
            frames_hits(frames).min(taken)
        };
        *limited |= sent < found;
        *count += sent;
        for frame in frames {
            frame.send(out)?;
        }
        Ok(())
    }

    /// Ranks every drive's matches and sends the best, best first. Returns how many were sent and whether
    /// there were more. Gives up with a broken-pipe error once the client has gone, checked between drives.
    ///
    /// # Errors
    ///
    /// Any error from writing to `out`, and a broken-pipe error once the client has gone.
    fn send_ranked(&self, matcher: &NameMatcher, filters: &Filters, out: &mut dyn Write) -> io::Result<(usize, bool)> {
        let (targets, max, gone) = (self.targets, self.max, self.gone);
        // Single-drive fast path: `search_ranked` already returns the best `max` in rank order,
        // so encode each batch straight into ready-to-send frames without re-sorting or double-copying.
        if let [Target { slot, scopes }] = targets {
            self.check()?;
            let (mut frames, sent, total) = {
                let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
                let search = self.search(matcher, filters, scopes);
                let (ranked, total) = tree.search_ranked(&search, self.word, max, gone);
                self.check()?;
                let (frames, sent) = HitEncoder::new(&tree, slot.letter, self.wtf8).ranked_frames(&ranked, gone);
                (frames, sent, total)
            };
            self.check()?;
            for frame in &mut frames {
                frame.send(out)?;
            }
            return Ok((sent, total > sent));
        }
        let mut total = 0;
        // Only the best `max` so far is kept, so memory holds `max` hits, not one set per target.
        let mut best = Encoded::default();
        for Target { slot, scopes } in targets {
            self.check()?;
            // Ranked and encoded under the lock, because ids are valid only until the next change. The merge
            // needs only the encoded hits, so changes can continue meanwhile.
            let encoded = {
                let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
                let search = self.search(matcher, filters, scopes);
                let (ranked, found) = tree.search_ranked(&search, self.word, max, gone);
                self.check()?;
                total += found;
                HitEncoder::new(&tree, slot.letter, self.wtf8).ranked_hits(&ranked, gone)
            };
            // A target's best hits already number at most `max`, so the first target with any is kept as is.
            best = if best.1.is_empty() {
                encoded
            } else {
                merge_ranked(&best, &encoded, max)
            };
        }
        let sent = best.1.len();
        send_encoded(&best, FRAME_CAP, out)?;
        Ok((sent, total > sent))
    }
}

/// Encoded hits in rank order, each with its rank and its offset in the buffer.
type Encoded = (Vec<u8>, Vec<(Rank, std::ops::Range<usize>)>);

/// The best `max` of two rank-ordered lists, in rank order, in a new buffer so dropped hits are freed.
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

/// About how many bytes one encoded hit takes, to size buffers.
const HIT_BYTES: usize = 96;

/// The most a frame's payload may hold: what a reader accepts, its kind counted.
const FRAME_CAP: usize = proto::MAX_FRAME_PAYLOAD;

/// The hits of one `FRAME_HITS` frame. The frame's head is reserved when it is made, so the hits are encoded in
/// place and sent without a copy.
pub(crate) struct HitFrame {
    bytes: Vec<u8>,
    /// How many hits `bytes` holds.
    hits: usize,
}

impl HitFrame {
    /// An empty frame with room for about `hits` hits.
    fn with_room_for(hits: usize) -> HitFrame {
        let mut bytes = Vec::with_capacity(FRAME_HEAD + hits * HIT_BYTES);
        bytes.resize(FRAME_HEAD, 0);
        HitFrame { bytes, hits: 0 }
    }

    /// Whether a hit of `bytes` bytes more fits under `cap`, since a reader refuses a frame past `MAX_FRAME`.
    fn fits(&self, bytes: usize, cap: usize) -> bool {
        self.bytes.len() - FRAME_HEAD + bytes <= cap
    }

    /// Whether it holds more than `cap` allows.
    fn over(&self, cap: usize) -> bool {
        !self.fits(0, cap)
    }

    /// Writes the frame to `out`.
    ///
    /// # Errors
    ///
    /// Any error from writing to `out`.
    fn send(&mut self, out: &mut dyn Write) -> io::Result<()> {
        proto::write_frame_with_head(out, FRAME_HITS, &mut self.bytes)
    }
}

/// How many hits the frames hold.
fn frames_hits(frames: &[HitFrame]) -> usize {
    frames.iter().map(|frame| frame.hits).sum()
}

/// Sends the encoded hits in rank order, each frame holding at most `BATCH` hits and a payload of at most `cap`
/// bytes, since a reader refuses a frame past `MAX_FRAME`.
///
/// # Errors
///
/// Any error from writing to `out`.
fn send_encoded(hits: &Encoded, cap: usize, out: &mut dyn Write) -> io::Result<()> {
    let mut frame = HitFrame::with_room_for(hits.1.len().min(BATCH));
    for (_, at) in &hits.1 {
        let hit = &hits.0[at.clone()];
        if frame.hits == BATCH || (frame.hits > 0 && !frame.fits(hit.len(), cap)) {
            frame.send(out)?;
            frame = HitFrame::with_room_for(BATCH.min(hits.1.len()));
        }
        frame.bytes.extend_from_slice(hit);
        frame.hits += 1;
    }
    if frame.hits > 0 {
        frame.send(out)?;
    }
    Ok(())
}

/// Encodes the hits of one drive. The folder paths it builds are kept for the hits after, and every hit's path is
/// built in the same buffer.
struct HitEncoder<'t> {
    tree: &'t Tree,
    /// `X:\`, which starts every path.
    drive: String,
    /// Whether paths are sent in WTF-8 (`proto::wire_name`).
    wtf8: bool,
    dirs: HashMap<u32, Vec<u8>, BuildHasherDefault<RecordHasher>>,
    path: Vec<u8>,
    /// The most a frame's payload may hold, `FRAME_CAP` or less for a test.
    cap: usize,
}

impl<'t> HitEncoder<'t> {
    /// An encoder of the hits of `tree`, the index of drive `letter`, with their paths in WTF-8 when `wtf8`.
    fn new(tree: &'t Tree, letter: char, wtf8: bool) -> HitEncoder<'t> {
        HitEncoder {
            tree,
            drive: format!("{letter}:\\"),
            wtf8,
            dirs: HashMap::default(),
            path: Vec::with_capacity(256),
            cap: FRAME_CAP,
        }
    }

    /// `new` with frames capped at `cap` bytes, for a test that can't build a real 64 MiB answer.
    #[cfg(test)]
    fn capped(tree: &'t Tree, letter: char, wtf8: bool, cap: usize) -> HitEncoder<'t> {
        HitEncoder {
            cap,
            ..HitEncoder::new(tree, letter, wtf8)
        }
    }

    /// Appends the hit `id`, found as `by` says, to `out`. False, with nothing appended, when its path or its record
    /// can't be reached, or its path is too long for a hit.
    fn encode(&mut self, id: u32, by: u8, out: &mut Vec<u8>) -> bool {
        let tree = self.tree;
        if !tree.write_path_into(id, &self.drive, &mut self.dirs, &mut self.path) {
            return false;
        }
        let Some(rec) = tree.link(id).and_then(|link| tree.rec(link.rec)) else {
            return false;
        };
        proto::encode_hit_raw(
            out,
            &proto::wire_name(&self.path, self.wtf8),
            rec.dir(),
            rec.attrs(),
            rec.size(),
            unix_ms(rec.modified),
            by,
        )
    }

    /// Appends the hit `id` to `frame`, or, when it wouldn't fit in it any more, to a new frame, with the one that
    /// is full left in `frames`. Returns whether the hit was appended.
    fn push(&mut self, id: u32, by: u8, frame: &mut HitFrame, frames: &mut Vec<HitFrame>) -> bool {
        let start = frame.bytes.len();
        if !self.encode(id, by, &mut frame.bytes) {
            return false;
        }
        if frame.over(self.cap) && start > FRAME_HEAD {
            // The hit that crossed the cap starts the next frame, so the one before stays readable.
            let tail = frame.bytes.split_off(start);
            let mut next = HitFrame::with_room_for(1);
            next.bytes.extend_from_slice(&tail);
            next.hits = 1;
            frames.push(std::mem::replace(frame, next));
        } else {
            frame.hits += 1;
        }
        true
    }

    /// The frames of the hits `ids`, each with how it was found, none empty and none longer than a reader
    /// accepts.
    fn frames(&mut self, ids: impl ExactSizeIterator<Item = (u32, u8)>) -> Vec<HitFrame> {
        let mut frames = Vec::with_capacity(ids.len().div_ceil(BATCH));
        let mut frame = HitFrame::with_room_for(ids.len().min(BATCH));
        for (id, by) in ids {
            self.push(id, by, &mut frame, &mut frames);
        }
        if frame.hits > 0 {
            frames.push(frame);
        }
        frames
    }

    /// The `ranked` hits in frames, none of them empty and none longer than a reader accepts, and how many hits
    /// they hold. Once `gone`, which is asked every 1024 hits, only the frames filled so far are kept.
    fn ranked_frames(&mut self, ranked: &[Rank], gone: &(dyn Fn() -> bool + Sync)) -> (Vec<HitFrame>, usize) {
        let mut frames = Vec::with_capacity(ranked.len().div_ceil(BATCH));
        for chunk in ranked.chunks(BATCH) {
            let mut frame = HitFrame::with_room_for(chunk.len());
            for (i, rank) in chunk.iter().enumerate() {
                if i.trailing_zeros() >= 10 && gone() {
                    // The frame being filled goes too, so its hits aren't counted.
                    let sent = frames_hits(&frames);
                    return (frames, sent);
                }
                self.push(rank.id, 0, &mut frame, &mut frames);
            }
            if frame.hits > 0 {
                frames.push(frame);
            }
        }
        let sent = frames_hits(&frames);
        (frames, sent)
    }

    /// The `ranked` hits encoded back to back, each with its rank and its offset. Once `gone`, which is asked every
    /// 1024 hits, the hits encoded so far.
    fn ranked_hits(&mut self, ranked: &[Rank], gone: &(dyn Fn() -> bool + Sync)) -> Encoded {
        let mut out = Vec::with_capacity(ranked.len() * HIT_BYTES);
        let mut hits = Vec::with_capacity(ranked.len());
        for (i, &rank) in ranked.iter().enumerate() {
            if i.trailing_zeros() >= 10 && gone() {
                break;
            }
            let start = out.len();
            if self.encode(rank.id, 0, &mut out) {
                hits.push((rank, start..out.len()));
            }
        }
        (out, hits)
    }
}

/// The frames of the first `max` hits of `search` in `tree`, the index of drive `letter`, and how many hits there are:
/// past `max`, only that there are more.
pub(crate) fn collect_hits(tree: &Tree, letter: char, search: &Search, max: usize) -> (Vec<HitFrame>, usize) {
    collect_hits_until(tree, letter, search, max, false, &|| false)
}

/// [`collect_hits`], with the paths in WTF-8 when `wtf8` and a scan that `gone` can end (see `Tree::search_until`);
/// nothing is encoded then.
fn collect_hits_until(
    tree: &Tree,
    letter: char,
    search: &Search,
    max: usize,
    wtf8: bool,
    gone: &(dyn Fn() -> bool + Sync),
) -> (Vec<HitFrame>, usize) {
    let found = tree.search_until(search, max, gone);
    if gone() {
        return (Vec::new(), 0);
    }
    let frames = found[..found.len().min(max)]
        .par_chunks(BATCH)
        .map(|ids| HitEncoder::new(tree, letter, wtf8).frames(ids.iter().map(|&id| (id, 0))))
        .collect::<Vec<_>>()
        .into_iter()
        .flatten()
        .collect();
    (frames, found.len())
}

/// The drive letter and the path below its root, in WTF-8, for `C:\Users\me` or `\\?\C:\Users\me`.
pub(super) fn split_drive(path: &[u8]) -> Option<(char, &[u8])> {
    let path = path.strip_prefix(br"\\?\").unwrap_or(path);
    let (&letter, rest) = path.split_first()?;
    let rest = rest.strip_prefix(b":")?;
    // "C:docs" means "docs in C:'s current folder", which a service can't know.
    if !letter.is_ascii_alphabetic() || rest.first().is_some_and(|&b| b != b'\\' && b != b'/') {
        return None;
    }
    Some((char::from(letter.to_ascii_uppercase()), rest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::{RecordState, make_ref};

    /// T:\Users\me\{report.pdf 1000 B, notes.txt 24 B, x.txt 1 B}.
    fn sample_tree() -> Tree {
        let mut tree = Tree::default();
        tree.set_record(
            ROOT,
            &RecordState {
                seq: 5,
                dir: true,
                ..Default::default()
            },
        );
        tree.set_record(
            20,
            &RecordState {
                seq: 1,
                dir: true,
                names: vec![(make_ref(ROOT, 5), "Users".into())],
                ..Default::default()
            },
        );
        tree.set_record(
            21,
            &RecordState {
                seq: 1,
                dir: true,
                names: vec![(make_ref(20, 1), "me".into())],
                ..Default::default()
            },
        );
        for (id, name, size) in [(22, "report.pdf", 1000), (23, "notes.txt", 24), (24, "x.txt", 1)] {
            tree.set_record(
                id,
                &RecordState {
                    seq: 1,
                    size,
                    names: vec![(make_ref(21, 1), name.into())],
                    ..Default::default()
                },
            );
        }
        tree
    }

    /// The link ids of records `records`, as a search or a listing returns them.
    fn links(tree: &Tree, records: &[u32]) -> Vec<(u32, u8)> {
        records.iter().map(|&n| (tree.rec(n).unwrap().first_link, 0)).collect()
    }

    /// The paths of the hits in `frames`, each frame's payload decoded on its own.
    fn hit_paths(frames: &[HitFrame]) -> Vec<String> {
        frames
            .iter()
            .flat_map(|frame| proto::decode_hits(&frame.bytes[FRAME_HEAD..]).unwrap())
            .map(|hit| hit.path)
            .collect()
    }

    /// T:\d\d…\f.txt, whose path is longer than a hit's 65,535-byte length.
    fn too_deep_tree() -> Tree {
        let mut tree = Tree::default();
        tree.set_record(
            ROOT,
            &RecordState {
                seq: 1,
                dir: true,
                ..Default::default()
            },
        );
        let mut parent = ROOT;
        for n in 1..=265u32 {
            let rec = 100 + n;
            tree.set_record(
                rec,
                &RecordState {
                    seq: 1,
                    dir: true,
                    names: vec![(make_ref(parent, 1), "d".repeat(250).into())],
                    ..Default::default()
                },
            );
            parent = rec;
        }
        tree.set_record(
            999,
            &RecordState {
                seq: 1,
                names: vec![(make_ref(parent, 1), "f.txt".into())],
                ..Default::default()
            },
        );
        tree
    }

    /// A path too long for a hit is left out of the count too, so no empty frame claims it.
    #[test]
    fn a_path_too_long_for_a_hit_is_not_counted() {
        let tree = too_deep_tree();
        let file = tree.rec(999).unwrap().first_link;
        let frames = HitEncoder::new(&tree, 'T', false).frames([(file, 0)].into_iter());
        assert!(frames.is_empty(), "{} frames", frames.len());
        let ranked = [Rank {
            score: 0,
            len: 1,
            id: file,
        }];
        let (frames, sent) = HitEncoder::new(&tree, 'T', false).ranked_frames(&ranked, &|| false);
        assert_eq!(sent, 0);
        assert!(frames.is_empty(), "{} frames", frames.len());
    }

    fn ranked(tree: &Tree) -> Vec<Rank> {
        links(tree, &[22, 23, 24])
            .into_iter()
            .enumerate()
            .map(|(i, (id, _))| Rank {
                score: u32::try_from(i).unwrap(),
                len: 20,
                id,
            })
            .collect()
    }

    /// A cap far below the real one, so a few hits is over it. Every frame fits it, and none of the hits is lost.
    #[test]
    fn a_hits_answer_is_split_before_a_reader_would_refuse_it() {
        let tree = sample_tree();
        let mut encoder = HitEncoder::capped(&tree, 'T', false, 100);
        let frames = encoder.frames(links(&tree, &[22, 23, 24]).into_iter());
        assert!(frames.len() > 1, "{} frames", frames.len());
        assert!(
            frames.iter().all(|frame| frame.fits(0, 100)),
            "every frame fits its cap"
        );
        assert_eq!(
            hit_paths(&frames),
            [
                r"T:\Users\me\report.pdf",
                r"T:\Users\me\notes.txt",
                r"T:\Users\me\x.txt"
            ]
        );
    }

    /// The same for a ranked answer, whose frames are made as it goes.
    #[test]
    fn a_ranked_answer_is_split_before_a_reader_would_refuse_it() {
        let tree = sample_tree();
        let mut encoder = HitEncoder::capped(&tree, 'T', false, 100);
        let (frames, sent) = encoder.ranked_frames(&ranked(&tree), &|| false);
        assert_eq!(sent, 3);
        assert!(frames.len() > 1, "{} frames", frames.len());
        assert!(
            frames.iter().all(|frame| frame.fits(0, 100)),
            "every frame fits its cap"
        );
        assert_eq!(
            hit_paths(&frames),
            [
                r"T:\Users\me\report.pdf",
                r"T:\Users\me\notes.txt",
                r"T:\Users\me\x.txt"
            ]
        );
    }

    /// The map is one frame, so it is cut at the cap. What is left decodes as a tree and the summary says so.
    #[test]
    fn a_usage_map_keeps_what_fits_in_a_frame_and_says_it_was_cut() {
        let engine = Engine::with_tree('T', sample_tree());
        let request = UsageRequest {
            path: r"T:\Users\me".into(),
            depth: 1,
            max_items: 100,
            since: None,
            on_disk: false,
        };
        let (payload, growth, summary) = engine.map_capped(&request, false, 70).unwrap();
        assert!(payload.len() <= 70, "{} bytes", payload.len());
        assert!(growth.is_none());
        let nodes = proto::decode_usage(&payload).unwrap();
        assert!(summary.limited, "the summary says it was cut");
        assert_eq!(summary.items, nodes.len() as u64);
        assert!(nodes.len() < 4, "the map was cut: {}", nodes.len());
        assert_eq!(summary.total, 1025);
    }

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

    /// The merged ranked answer is encoded already, and its frames are split the same way.
    #[test]
    fn a_merged_ranked_answer_is_split_before_a_reader_would_refuse_it() {
        let hits = encoded(&[(1, 5, "aaaaaaaaaa"), (2, 5, "bbbbbbbbbb"), (3, 5, "cccccccccc")]);
        let mut wire = Vec::new();
        send_encoded(&hits, 25, &mut wire).unwrap();
        let mut reader = wire.as_slice();
        let mut all = Vec::new();
        let mut frames = 0;
        while let Some((kind, payload)) = proto::read_frame(&mut reader, proto::MAX_FRAME).unwrap() {
            assert_eq!(kind, FRAME_HITS);
            assert!(payload.len() <= 25, "{} bytes", payload.len());
            frames += 1;
            all.extend_from_slice(&payload);
        }
        assert_eq!(frames, 2);
        assert_eq!(all, hits.0);
    }

    /// The default cap is the largest payload a reader accepts, not the frame length's limit, which would
    /// leave a full frame unwritable. No test reaches either size, so this pins the value.
    #[test]
    fn the_default_cap_is_what_a_reader_accepts() {
        assert_eq!(FRAME_CAP, proto::MAX_FRAME - 1);
        let tree = sample_tree();
        assert_eq!(HitEncoder::new(&tree, 'T', false).cap, FRAME_CAP);
    }

    /// A map cut for size sends one growth value per item it kept, no more.
    #[test]
    fn a_cut_map_keeps_its_growth_items_in_step() {
        let mut tree = sample_tree();
        tree.growth.mark(1_000, 1025);
        let engine = Engine::with_tree('T', tree);
        let request = UsageRequest {
            path: r"T:\Users\me".into(),
            depth: 1,
            max_items: 100,
            since: Some(1_000),
            on_disk: false,
        };
        let (payload, growth, summary) = engine.map_capped(&request, false, 70).unwrap();
        let nodes = proto::decode_usage(&payload).unwrap();
        let growth = proto::decode_growth(&growth.unwrap()).unwrap();
        assert_eq!(usize::try_from(summary.items).unwrap(), nodes.len());
        assert_eq!(growth.len(), nodes.len());
    }

    /// A search whose only hit has a path too long for a frame sends none, and says it sent none.
    #[test]
    fn a_search_counts_only_the_hits_it_sends() {
        use crate::proto::{SearchAnswer, SearchMatching};

        let engine = Engine::with_tree('T', too_deep_tree());
        let request = SearchRequest {
            query: "f.txt".into(),
            roots: vec![r"T:\".into()],
            hidden: false,
            exclude: vec![],
            max_results: None,
            matching: SearchMatching::default(),
            answer: SearchAnswer::default(),
        };
        let mut out = Vec::new();
        engine.search_until(&request, false, &mut out, &|| false).unwrap();
        let mut reader = out.as_slice();
        let mut done = None;
        while let Some((kind, payload)) = proto::read_frame(&mut reader, proto::MAX_FRAME).unwrap() {
            if kind != proto::FRAME_JSON {
                continue;
            }
            if let Message::Done { count, .. } = serde_json::from_slice(&payload).unwrap() {
                done = Some(count);
            }
        }
        assert_eq!(done, Some(0));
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
