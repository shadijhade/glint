//! Applying an import's plan: in batches through the homes, the befores in a journal
//! (`imports\<time>.jsonl` in Glint's data folder) and in the report for one Undo step; what was applied
//! remembered item by item (`xyplorer.json`), which is what running an import twice and following XYplorer
//! compare with.
//!
//! `xyplorer.json`: `{"sources":{"<source path, lower case>":{"path","modified"(ms),"size","at"(ms applied),"xy",
//! "options":{meet,extras,labels,base,have},"items":{"<item path, lower case>":{"hash","at"}}}}}`.
//! A journal: `{"glint-import":1,"source":…,"at":…}`, then one ledger-format line for each item it set out to change,
//! written and synced before the change, holding its marks before (a line with `"none":true` where it had none). An
//! item whose change then failed and left it as it was gets a line with only its path after its batch's writes: a
//! journal is read as the ledger is, where an item's later line stands, so taking back leaves that item alone.

mod journal;

use super::import::{At, Became, ImportOptions, ImportPlan, ImportReport, LabelPlan, PlanError, Planned, Progress};
use super::{World, read_known, real, work};
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::host::ipc::Channel;
use crate::said;
use glint_model::english;
use glint_model::format::now_ms;
use glint_model::marks::{
    Change, Label, Line, MAX_LABELS, Marks, Meet, NotMarked, Outcome, Why, label_of, meet, tidy, write_ledger,
};
use glint_model::paths::{into_text, path_key};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs::Metadata;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// Items a batch holds: one write a folder, one ledger save and one progress message each.
const BATCH: usize = 200;
/// A journal is kept this long.
const KEEP_DAYS: u64 = 30;
/// More of `xyplorer.json` is never read.
const MAX_READ: u64 = 64 << 20;

/// Why an import couldn't be taken back.
#[derive(Debug, thiserror::Error)]
pub enum TakeBackError {
    /// Glint has no data folder to look for journals in.
    #[error("{}", said(english!("Glint's data folder isn't available"), &[]))]
    NoDataFolder,
    /// The file isn't a journal Glint wrote.
    #[error("{}", said(english!("That is not one of Glint's import journals"), &[]))]
    NotAJournal,
    /// The journal couldn't be read.
    #[error("{}", said(english!("The journal can't be read"), &[]))]
    Unreadable(#[source] std::io::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// The last import that can still be taken back (Settings → Files → Marks).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LastImport {
    /// Its journal of befores.
    pub journal: String,
    /// The file it read.
    pub source: String,
    /// When it ran, Unix ms.
    pub at: i64,
    /// How many items it changed that taking it back would put back: its journal's items, which leave out any whose
    /// change failed and left it as it was, and keep any a failed write changed in part. Of a journal past what one
    /// take back reads, the items of the part it reads.
    pub items: u64,
    /// Glint's labels as they were before it (None for a journal written before the labels were kept).
    pub labels: Option<Vec<Label>>,
    /// The labels as the import left them: Undo and take back put `labels` back only while Settings still have these.
    pub made: Option<Vec<Label>>,
}

/// What following XYplorer brought in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Followed {
    /// The `tag.dat` followed.
    pub source: String,
    /// Items whose marks came in, new or changed.
    pub came: u64,
    /// Items whose line is gone from XYplorer and whose marks were taken off.
    pub gone: u64,
    /// Every item it changed, or may have changed in part ([`NotMarked::Partly`]), for what shows marks to read again.
    pub paths: Vec<String>,
    /// The plan's labels: the interface adds a new one to Settings (`apply_labels`).
    pub labels: Vec<LabelPlan>,
    /// Items whose marks couldn't be changed to match the source, each with its path and why.
    pub failed: Vec<(String, NotMarked)>,
}

/// What `xyplorer.json` remembers: each source that was brought in, and what each item was given.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Memory {
    sources: BTreeMap<String, Source>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Source {
    path: String,
    /// The source's modified time (Unix ms) and size when it was read.
    modified: i64,
    size: u64,
    /// When it was applied, Unix ms.
    at: i64,
    /// An XYplorer file (a Glint export isn't followed).
    xy: bool,
    options: Opts,
    items: BTreeMap<String, Item>,
}

/// The options an import ran with (what following plans again with).
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Opts {
    meet: Meet,
    extras: bool,
    labels: Vec<(String, String)>,
    base: Option<String>,
    have: Vec<Label>,
}

/// One item as it was given: a hash of the marks, and the path they were given at.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Item {
    hash: String,
    at: String,
}

/// Blake3 of the marks (tidied), cut to 128 bits: enough to tell two sets of marks apart.
fn hash_of(marks: &Marks) -> String {
    let m = tidy(marks);
    let mut h = blake3::Hasher::new();
    h.update(m.label.as_deref().unwrap_or("").as_bytes());
    h.update(&[0]);
    for t in &m.tags {
        h.update(t.as_bytes());
        h.update(&[0]);
    }
    h.update(&[1]);
    h.update(m.comment.as_deref().unwrap_or("").as_bytes());
    h.finalize().to_hex().as_str().chars().take(32).collect()
}

/// A file's modified time in Unix ms.
fn stamp(meta: &Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

fn read_capped(path: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_READ)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// `xyplorer.json`; a damaged one reads as empty.
fn load(data: &Path) -> Memory {
    read_capped(&data.join("xyplorer.json"))
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save(data: &Path, memory: &Memory) {
    let file = data.join("xyplorer.json");
    let saved = std::fs::create_dir_all(data).and_then(|()| {
        let text = serde_json::to_string(memory).map_err(std::io::Error::other)?;
        crate::write_whole(&file, text.as_bytes())
    });
    if let Err(error) = saved {
        crate::crash::note(format_args!("couldn't save {}: {error}", file.display()));
    }
}

/// What the plan ran as, written into the memory: the source as the plan read it, its options, and the items applied.
/// What changed in the source since, while the dialog was open, is then what following brings in.
fn remember(memory: &mut Memory, plan: &ImportPlan, applied: BTreeMap<String, Item>, forget: &[String]) {
    let s = memory.sources.entry(path_key(&plan.source)).or_default();
    s.path.clone_from(&plan.source);
    s.modified = plan.changed;
    s.size = plan.size;
    s.at = now_ms();
    s.xy = plan.version > 0;
    let o = &plan.options;
    s.options = Opts {
        meet: o.meet,
        extras: o.extras,
        labels: o.labels.clone(),
        base: o.base.clone(),
        have: o.have.clone(),
    };
    for k in forget {
        s.items.remove(k);
    }
    s.items.extend(applied);
}

/// The journal of one import, created before its first write. Each batch's befores are written and synced before the
/// batch's writes, so an item a crash leaves changed can still be taken back.
struct Journal {
    dir: Option<PathBuf>,
    source: String,
    started: i64,
    file: Option<(std::fs::File, PathBuf)>,
    /// The labels before the import and as it left them, for the header.
    labels: (Vec<Label>, Vec<Label>),
}

impl Journal {
    fn new(data: Option<&Path>, plan: &ImportPlan) -> Journal {
        // The interface hands in the labels as they were when the plan was made (`options.have`): the same list
        // the import then changes, as the dialog is open until it runs.
        let before = plan.options.have.clone();
        let mut made = before.clone();
        apply_labels(&mut made, &plan.labels);
        Journal {
            dir: data.map(|d| d.join("imports")),
            source: plan.source.clone(),
            started: now_ms(),
            file: None,
            labels: (before, made),
        }
    }

    fn append(&mut self, lines: &[Line]) {
        if lines.is_empty() {
            return;
        }
        if self.file.is_none() {
            let Some(dir) = self.dir.clone() else { return };
            if let Err(error) = std::fs::create_dir_all(&dir) {
                self.give_up(&dir, &error);
                return;
            }
            let mut ms = self.started;
            let created = loop {
                let path = dir.join(format!("{ms}.jsonl"));
                match std::fs::File::create_new(&path) {
                    Ok(f) => break Ok((f, path)),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => ms += 1,
                    Err(e) => break Err((path, e)),
                }
            };
            let (mut f, path) = match created {
                Ok(made) => made,
                Err((path, error)) => {
                    self.give_up(&path, &error);
                    return;
                }
            };
            let header = serde_json::json!({
                "glint-import": 1, "source": self.source, "at": self.started,
                "labels": self.labels.0, "made": self.labels.1,
            });
            if let Err(error) = writeln!(f, "{header}") {
                self.give_up(&path, &error);
                return;
            }
            self.file = Some((f, path));
        }
        self.write(&journal_text(lines));
    }

    /// Takes the items at `paths` out of the journal: their changes failed and left them as they were, so there is
    /// nothing of theirs to take back, and taking back mustn't put back what they had over what they get since. A line
    /// with only an item's path holds nothing, and the later of two lines for an item stands.
    fn unchanged<'a>(&mut self, paths: impl IntoIterator<Item = &'a str>) {
        let mut body = String::new();
        for path in paths {
            body.push_str(&serde_json::json!({ "path": path }).to_string());
            body.push('\n');
        }
        if !body.is_empty() {
            self.write(&body);
        }
    }

    /// Writes `body` at the end of the journal, once it is there, and syncs it. A write that fails stops journaling.
    fn write(&mut self, body: &str) {
        if self.dir.is_none() {
            return;
        }
        if let Some((f, path)) = &mut self.file
            && let Err(error) = f.write_all(body.as_bytes()).and_then(|()| f.sync_data())
        {
            let path = path.clone();
            self.give_up(&path, &error);
        }
    }

    /// Removes the journal of a run whose writes changed nothing, so it isn't offered to take back.
    fn discard(&mut self) {
        let Some((file, path)) = self.file.take() else {
            return;
        };
        drop(file);
        if let Err(error) = std::fs::remove_file(&path) {
            crate::crash::note(format_args!(
                "couldn't remove the import journal {}: {error}",
                path.display()
            ));
        }
    }

    /// Stops journaling after a failed write: what the import changes from here on can't be taken back from the
    /// journal.
    fn give_up(&mut self, at: &Path, error: &std::io::Error) {
        crate::crash::note(format_args!(
            "couldn't write the import journal at {}: {error}",
            at.display()
        ));
        self.dir = None;
    }

    fn path(&self) -> Option<String> {
        // The report's journal is text, as Take back is handed it.
        self.file.as_ref().map(|(_, p)| into_text(p))
    }
}

/// Journal lines as text: the ledger's, without its first line (its version).
fn journal_text(lines: &[Line]) -> String {
    let text = write_ledger(lines);
    text.split_once('\n')
        .map_or_else(String::new, |(_, body)| body.to_owned())
}

/// A journal line: the item and its marks before.
fn journal_line(path: &str, before: &Marks, at: i64) -> Line {
    let mut rest = serde_json::Map::new();
    if before.is_empty() {
        // A line with no marks and nothing else would not be read back; this says "had none".
        rest.insert("none".into(), serde_json::Value::Bool(true));
    }
    Line {
        name: path.to_string(),
        marks: before.clone(),
        at,
        why: None,
        rest,
    }
}

/// The settings' labels after an import: a new label of the plan is added (never past 32), and Glint's label that
/// took XYplorer's name is renamed to it, the old name kept in `was` (PLAN 5.5).
pub fn apply_labels(labels: &mut Vec<Label>, plan: &[LabelPlan]) {
    for label in plan {
        if label.to.is_empty() {
            continue;
        }
        if label.new {
            if labels.len() < MAX_LABELS && label_of(labels, &label.name).is_none() {
                labels.push(Label {
                    name: label.name.clone(),
                    color: label.color,
                    was: Vec::new(),
                });
            }
        } else if label.takes_name {
            let Some((at, _)) = label_of(labels, &label.to) else {
                continue;
            };
            // The name is taken by another label: leave both as they are.
            if label_of(labels, &label.name).is_some_and(|(other, _)| other != at) {
                continue;
            }
            if let Some(own) = labels.get_mut(at)
                && own.name != label.name
            {
                let old = std::mem::replace(&mut own.name, label.name.clone());
                if !own.was.contains(&old) {
                    own.was.push(old);
                }
            }
        }
    }
}

/// Journals older than 30 days are removed.
fn clean_journals(data: &Path) {
    let Ok(read) = std::fs::read_dir(data.join("imports")) else {
        return;
    };
    let old = std::time::Duration::from_secs(KEEP_DAYS * 24 * 3600);
    for e in read.flatten() {
        let p = e.path();
        let aged = e
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|a| a > old);
        if aged && p.extension().is_some_and(|x| x == "jsonl") {
            crate::fsx::tidy(std::fs::remove_file(p));
        }
    }
}

#[cfg(test)]
thread_local! {
    /// How many times a batch went to the homes (a test counts the writes it cost).
    static WORKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn put_all(items: Vec<(String, Change)>, w: &World<'_>) -> Vec<Outcome> {
    #[cfg(test)]
    WORKS.with(|n| n.set(n.get() + 1));
    work(items, w)
}

/// What one run did.
struct Done {
    report: ImportReport,
    /// What each item was given, to remember.
    applied: BTreeMap<String, Item>,
    /// Items whose marks were taken off (following).
    gone: u64,
    /// Where the items are whose failed write changed some of their marks ([`NotMarked::Partly`]): their journal lines
    /// stay, to take back, and what shows marks reads them again.
    partly: Vec<String>,
    /// Items whose line is gone and whose marks couldn't be read or taken off (following), with why.
    not_taken_off: Vec<(String, NotMarked)>,
}

impl Done {
    /// Sorts what `outcome`, the write of a journaled item, did not change: an item it left as it was goes into
    /// `unchanged`, to take out of the journal, and one it changed in part into [`Done::partly`]. Whether it changed
    /// the item's marks.
    fn changed(&mut self, outcome: &Outcome, unchanged: &mut Vec<String>) -> bool {
        match &outcome.after {
            Ok((after, _)) if *after != outcome.before => return true,
            Err(NotMarked::Partly { .. }) => self.partly.push(outcome.path.clone()),
            Ok(_) | Err(_) => unchanged.push(outcome.path.clone()),
        }
        false
    }
}

/// Applies the plan in batches of 200: the items, then `gone` (remembered items whose line is gone: their marks
/// come off only where they are still what the source gave).
fn apply_in(
    plan: &ImportPlan,
    progress: Option<&Channel<Progress>>,
    data: Option<&Path>,
    w: &World<'_>,
    known: &BTreeMap<String, Item>,
    gone: &[(String, Item)],
) -> Done {
    // The thread runs at background priority while this is held (as `aware::pool`'s quiet lane does), and not after.
    let _quiet = glint_win::thread::BackgroundMode::begin().ok();
    if let Some(d) = data {
        clean_journals(d);
    }
    let mut journal = Journal::new(data, plan);
    let mut done = Done {
        report: ImportReport::default(),
        applied: BTreeMap::new(),
        gone: 0,
        partly: Vec::new(),
        not_taken_off: Vec::new(),
    };
    let total = (plan.items.len() + gone.len()) as u64;
    let mut count = 0u64;
    let say = |count: u64| {
        if let Some(p) = progress {
            let _ = p.send(Progress { done: count, total });
        }
    };

    for items in plan.items.chunks(BATCH) {
        batch(plan, items, known, w, &mut journal, &mut done);
        count += items.len() as u64;
        say(count);
    }
    for chunk in gone.chunks(BATCH) {
        let paths: Vec<String> = chunk.iter().map(|(_, it)| it.at.clone()).collect();
        let has = read_known(&paths, w);
        let (mut befores, mut puts): (Vec<Line>, Vec<(String, Change)>) = (Vec::new(), Vec::new());
        for ((_, it), has) in chunk.iter().zip(has) {
            match has {
                Ok(has) if hash_of(&has) == it.hash => {
                    befores.push(journal_line(&it.at, &has, w.now));
                    puts.push((it.at.clone(), Change::Put(Marks::default())));
                }
                // Marks the person changed since keep what they hold.
                Ok(_) => {}
                // Marks that can't be read aren't known to be what the source gave, so they stay.
                Err(why) => done.not_taken_off.push((it.at.clone(), why)),
            }
        }
        journal.append(&befores);
        let mut unchanged = Vec::new();
        for o in put_all(puts, w) {
            if done.changed(&o, &mut unchanged) {
                done.gone += 1;
                done.report.befores.push((o.path, o.before));
            } else if let Err(why) = o.after {
                done.not_taken_off.push((o.path, why));
            }
        }
        journal.unchanged(unchanged.iter().map(String::as_str));
        count += chunk.len() as u64;
        say(count);
    }
    // The befores went in before their writes; when none of those changed anything, there is nothing to take back.
    if done.report.befores.is_empty() && done.partly.is_empty() {
        journal.discard();
    }
    done.report.journal = journal.path();
    done
}

/// The items whose files can't be reached (away, or missing) get their marks kept in the ledger, to apply when they
/// come back. What became of each goes in `became`, and the befores of what changes are journaled before the ledger is
/// saved. A save that fails drops the ledger's changes, so those items are told so and have nothing to take back.
fn wait_in_ledger(
    plan: &ImportPlan,
    items: &[Planned],
    known: &BTreeMap<String, Item>,
    w: &World<'_>,
    journal: &mut Journal,
    done: &mut Done,
    became: &mut [Became],
) {
    let waits: Vec<usize> = (0..items.len())
        .filter(|&i| matches!(items[i].at, At::Away | At::Missing))
        .collect();
    if waits.is_empty() {
        return;
    }
    let mut ledger = w.ledger();
    // Each item the ledger is to change, with its marks there before.
    let mut changed: Vec<(usize, Marks)> = Vec::new();
    // The items that keep a comment of their own, counted once the ledger holds what they get.
    let mut kept = HashSet::new();
    for &i in &waits {
        let it = &items[i];
        let has = ledger.get(&it.path).map(|l| tidy(&l.marks)).unwrap_or_default();
        let hash = hash_of(&it.gets);
        let same = known.get(&path_key(&it.path)).is_some_and(|k| k.hash == hash);
        done.applied.insert(
            path_key(&it.path),
            Item {
                hash,
                at: it.path.clone(),
            },
        );
        let (after, was_kept) = meet(&has, &it.gets, plan.options.meet);
        if was_kept && !(same && has == tidy(&it.gets)) {
            kept.insert(i);
        }
        became[i] = if matches!(it.at, At::Away) {
            Became::Waiting
        } else {
            Became::NotFound
        };
        if after != has {
            ledger.put(&it.path, &after, Why::Away, w.now);
            changed.push((i, has));
        }
    }
    let befores: Vec<Line> = changed
        .iter()
        .map(|(i, has)| journal_line(&items[*i].path, has, w.now))
        .collect();
    journal.append(&befores);
    match ledger.save() {
        Ok(()) => done
            .report
            .befores
            .extend(changed.into_iter().map(|(i, has)| (items[i].path.clone(), has))),
        Err(error) => {
            let why = NotMarked::Ledger {
                kind: error.kind(),
                message: error.to_string(),
            };
            for (i, _) in &changed {
                let path = &items[*i].path;
                done.applied.remove(&path_key(path));
                became[*i] = Became::NotMarked {
                    at: path.clone(),
                    why: why.clone(),
                };
            }
            journal.unchanged(changed.iter().map(|(i, _)| items[*i].path.as_str()));
        }
    }
    for &i in &waits {
        match became[i] {
            Became::Waiting => done.report.waiting += 1,
            Became::NotFound => done.report.missing += 1,
            _ => continue,
        }
        if kept.contains(&i) {
            done.report.kept_comments += 1;
        }
    }
}

/// One batch: what each item gets, written once a folder (the homes') and once in the ledger. The befores of what
/// changes are journaled before either write.
fn batch(
    plan: &ImportPlan,
    items: &[Planned],
    known: &BTreeMap<String, Item>,
    w: &World<'_>,
    journal: &mut Journal,
    done: &mut Done,
) {
    // What became of each item: nothing changed, until the batch says otherwise.
    let mut became: Vec<Became> = vec![Became::Already; items.len()];
    let mut kept = HashSet::new();
    let mut befores = Vec::new();
    let (mut puts, mut put_of) = (Vec::new(), Vec::new());

    // Where each is marked: here, or where it moved to; the others wait.
    let mut targets: Vec<(usize, &str)> = Vec::new();
    for (i, it) in items.iter().enumerate() {
        match &it.at {
            At::Here => targets.push((i, it.path.as_str())),
            At::Moved { now } => targets.push((i, now.as_str())),
            At::Away | At::Missing => {}
        }
    }
    let paths: Vec<String> = targets.iter().map(|(_, p)| (*p).to_string()).collect();
    let has = read_known(&paths, w);
    for (&(i, path), has) in targets.iter().zip(has) {
        let it = &items[i];
        // Marks that can't be read have no before to journal, so the item is neither journaled nor changed.
        let has = match has {
            Ok(has) => has,
            Err(why) => {
                became[i] = Became::NotMarked {
                    at: path.to_string(),
                    why,
                };
                continue;
            }
        };
        let hash = hash_of(&it.gets);
        let same = known.get(&path_key(&it.path)).is_some_and(|k| k.hash == hash);
        done.applied.insert(
            path_key(&it.path),
            Item {
                hash,
                at: path.to_string(),
            },
        );
        if same && has == tidy(&it.gets) {
            continue;
        }
        let (after, was_kept) = meet(&has, &it.gets, plan.options.meet);
        if was_kept {
            kept.insert(i);
        }
        if after == has {
            if was_kept {
                became[i] = Became::KeptComment;
            }
            continue;
        }
        befores.push(journal_line(path, &has, w.now));
        puts.push((path.to_string(), Change::Put(after)));
        put_of.push(i);
    }
    journal.append(&befores);
    let mut unchanged = Vec::new();
    for (o, i) in put_all(puts, w).into_iter().zip(put_of) {
        let it = &items[i];
        if done.changed(&o, &mut unchanged) {
            done.report.marked += 1;
            became[i] = match &it.at {
                _ if kept.contains(&i) => Became::KeptComment,
                At::Moved { now } => Became::MarkedWhereItIs { now: now.clone() },
                _ => Became::Marked,
            };
            done.report.befores.push((o.path, o.before));
        } else if let Err(why) = o.after {
            done.applied.remove(&path_key(&it.path));
            became[i] = Became::NotMarked { at: o.path, why };
        }
    }
    journal.unchanged(unchanged.iter().map(String::as_str));
    // A comment counts as kept where the item has what it was to get: nothing to write, or written. A write that
    // failed kept nothing.
    for b in &became {
        if *b == Became::KeptComment {
            done.report.kept_comments += 1;
        }
    }

    wait_in_ledger(plan, items, known, w, journal, done, &mut became);
    done.report
        .items
        .extend(items.iter().map(|it| it.path.clone()).zip(became));
}

/// Applies `plan`, saying how far it is (the blocking part of `import_apply`).
#[must_use]
pub fn apply(plan: &ImportPlan, progress: &Channel<Progress>) -> ImportReport {
    let data = crate::tools::data_dir();
    real(|w| import_in(plan, Some(progress), data.as_deref(), w))
}

fn import_in(
    plan: &ImportPlan,
    progress: Option<&Channel<Progress>>,
    data: Option<&Path>,
    w: &World<'_>,
) -> ImportReport {
    let mut memory = data.map(load).unwrap_or_default();
    let known = memory
        .sources
        .get(&path_key(&plan.source))
        .map(|s| s.items.clone())
        .unwrap_or_default();
    let done = apply_in(plan, progress, data, w, &known, &[]);
    if let Some(d) = data {
        remember(&mut memory, plan, done.applied, &[]);
        save(d, &memory);
    }
    done.report
}

/// The newest journal in `data`'s imports folder, as `last_import` answers.
fn last_import_in(data: &Path) -> Option<LastImport> {
    last_import_capped(data, journal::MAX)
}

/// [`last_import_in`], counting the items of the first `max` bytes of the journal.
fn last_import_capped(data: &Path, max: usize) -> Option<LastImport> {
    let newest = std::fs::read_dir(data.join("imports"))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .filter_map(|p| Some((p.file_stem()?.to_str()?.parse::<i64>().ok()?, p)))
        .max_by_key(|(ms, _)| *ms)?;
    // A journal that can't be read is still offered, and taking it back says why it can't be.
    let part = journal::read(&newest.1, max).ok();
    let head = part
        .as_ref()
        .and_then(|part| serde_json::from_str::<serde_json::Value>(part.head.as_deref()?).ok());
    let source = head
        .as_ref()
        .and_then(|h| h["source"].as_str())
        .unwrap_or("")
        .to_string();
    let at = head.as_ref().and_then(|h| h["at"].as_i64()).unwrap_or(newest.0);
    let labels_of = |key: &str| {
        head.as_ref()
            .and_then(|h| serde_json::from_value::<Vec<Label>>(h[key].clone()).ok())
    };
    let (labels, made) = (labels_of("labels"), labels_of("made"));
    Some(LastImport {
        journal: into_text(newest.1),
        source,
        at,
        // What taking back reads: the first line is the journal's own, and an item's later line stands.
        items: part.map_or(0, |part| part.lines.len() as u64),
        labels,
        made,
    })
}

/// The last import whose journal is still kept (30 days), if any.
#[must_use]
pub fn last_import() -> Option<LastImport> {
    last_import_in(&crate::tools::data_dir()?)
}

/// Puts back what the import with this journal changed: each item's marks as they were before it. The journal is
/// removed once every item is back, and otherwise keeps the lines of those that aren't, to try again. A journal past
/// what one take back reads keeps the lines past that too, for the next take back.
///
/// # Errors
///
/// When Glint's data folder isn't there, `journal` isn't one of its import journals or can't be read, or the task
/// fails.
pub async fn import_take_back(journal: String) -> Result<Vec<Outcome>, TakeBackError> {
    let data = crate::tools::data_dir();
    spawn_blocking(move || real(|w| take_back_in(&journal, data.as_deref(), w))).await?
}

/// Puts back what the import `journal` records, which has to be one of the journals in `data`'s imports folder.
///
/// # Errors
///
/// `TakeBackError::NoDataFolder` without a data folder, `NotAJournal` for any other file, and `Unreadable` when the
/// journal can't be read.
fn take_back_in(journal: &str, data: Option<&Path>, w: &World<'_>) -> Result<Vec<Outcome>, TakeBackError> {
    take_back_capped(journal, data, journal::MAX, w)
}

/// [`take_back_in`] of the first `max` bytes of the journal.
///
/// # Errors
///
/// As [`take_back_in`].
fn take_back_capped(
    journal: &str,
    data: Option<&Path>,
    max: usize,
    w: &World<'_>,
) -> Result<Vec<Outcome>, TakeBackError> {
    let data = data.ok_or(TakeBackError::NoDataFolder)?;
    // A journal is only read from where Glint keeps them.
    let path = Path::new(journal);
    let inside = match (path.canonicalize(), data.join("imports").canonicalize()) {
        (Ok(p), Ok(imports)) => p.parent() == Some(imports.as_path()) && p.extension().is_some_and(|x| x == "jsonl"),
        _ => false,
    };
    if !inside {
        return Err(TakeBackError::NotAJournal);
    }
    let part = journal::read(path, max).map_err(TakeBackError::Unreadable)?;
    let outcomes = put_all(
        part.lines
            .iter()
            .map(|l| (l.name.clone(), Change::Put(l.marks.clone())))
            .collect(),
        w,
    );

    // What wasn't put back keeps its line, and what the import gave it stays remembered.
    let mut back = HashSet::new();
    let mut left = Vec::new();
    for (line, outcome) in part.lines.into_iter().zip(&outcomes) {
        if outcome.after.is_ok() {
            back.insert(path_key(&line.name));
        } else {
            left.push(line);
        }
    }
    let mut memory = load(data);
    for s in memory.sources.values_mut() {
        let before = s.items.len();
        s.items
            .retain(|k, it| !back.contains(k) && !back.contains(&path_key(&it.at)));
        if s.items.len() < before && s.items.is_empty() {
            s.path.clear();
        }
    }
    memory.sources.retain(|_, s| !s.path.is_empty());
    save(data, &memory);
    if left.is_empty() && part.rest.is_none() {
        // A journal left behind would be offered for taking back again, over whatever changed since.
        if let Err(e) = std::fs::remove_file(path) {
            crate::crash::note(format_args!(
                "can't remove the taken-back import journal {}: {e}",
                path.display()
            ));
        }
    } else if let Err(e) = journal::rewrite(path, part.head.as_deref(), &left, part.rest) {
        crate::crash::note(format_args!(
            "can't keep the lines not taken back in the import journal {}: {e}",
            path.display()
        ));
    }
    Ok(outcomes)
}

/// The XYplorer file to follow if it changed since it was read (one `stat`), and the options to plan it again
/// with: the newest source that was brought in, when its date or size isn't what is remembered.
fn changed_source(data: &Path) -> Option<(String, ImportOptions)> {
    let memory = load(data);
    let s = memory.sources.values().filter(|s| s.xy).max_by_key(|s| s.at)?;
    let meta = std::fs::metadata(&s.path).ok()?;
    if stamp(&meta) == s.modified && meta.len() == s.size {
        return None;
    }
    let o = &s.options;
    let options = ImportOptions {
        meet: o.meet,
        extras: o.extras,
        labels: o.labels.clone(),
        base: o.base.clone(),
        have: o.have.clone(),
    };
    Some((s.path.clone(), options))
}

/// Following XYplorer: one `stat` of the source that was brought in; when it changed since, what is new
/// or changed in it comes in. None when nothing is followed, or when nothing changed and no change failed.
///
/// It is planned with Glint's labels as they are now (`have`, from Settings) and not as they were at the import. A
/// label renamed in Glint since is matched by its new name and `was`, and one XYplorer gained since is named new in
/// `Followed::labels`.
///
/// # Errors
///
/// When the source can't be read or planned (see `import_plan`), or the task fails.
pub async fn follow_with(have: Vec<Label>) -> Result<Option<Followed>, PlanError> {
    let Some(data) = crate::tools::data_dir() else {
        return Ok(None);
    };
    let d = data.clone();
    let Some((source, mut options)) = spawn_blocking(move || changed_source(&d)).await? else {
        return Ok(None);
    };
    options.have = have;
    let plan = super::import::import_plan(source.into(), options).await?;
    Ok(spawn_blocking(move || real(|w| follow_plan(&plan, &data, w))).await?)
}

/// What following does with a plan that was just made of the source: the items new or changed since are applied,
/// and what is remembered whose line is gone loses its marks where they are still what the source gave.
fn follow_plan(plan: &ImportPlan, data: &Path, w: &World<'_>) -> Option<Followed> {
    let mut memory = load(data);
    let known = memory
        .sources
        .get(&path_key(&plan.source))
        .map(|s| s.items.clone())
        .unwrap_or_default();
    let present: HashSet<String> = plan.items.iter().map(|it| path_key(&it.path)).collect();
    let fresh = ImportPlan {
        items: plan
            .items
            .iter()
            .filter(|it| {
                known
                    .get(&path_key(&it.path))
                    .is_none_or(|k| k.hash != hash_of(&it.gets))
            })
            .cloned()
            .collect(),
        ..plan.clone()
    };
    let gone: Vec<(String, Item)> = known
        .iter()
        .filter(|(k, _)| !present.contains(*k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let done = apply_in(&fresh, None, Some(data), w, &known, &gone);
    let forget: Vec<String> = gone.into_iter().map(|(k, _)| k).collect();
    remember(&mut memory, plan, done.applied, &forget);
    save(data, &memory);
    let (came, gone) = (done.report.marked, done.gone);
    let failed: Vec<(String, NotMarked)> = done
        .report
        .items
        .into_iter()
        .filter_map(|(_, became)| match became {
            Became::NotMarked { at, why } => Some((at, why)),
            _ => None,
        })
        .chain(done.not_taken_off)
        .collect();
    if came + gone == 0 && done.partly.is_empty() && failed.is_empty() {
        return None;
    }
    let paths = done
        .report
        .befores
        .into_iter()
        .map(|(p, _)| p)
        .chain(done.partly)
        .collect();
    Some(Followed {
        source: plan.source.clone(),
        came,
        gone,
        paths,
        labels: plan.labels.clone(),
        failed,
    })
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::super::import::Has;
    use super::super::ledger::Ledger;
    use super::super::{caps, read_all, streams};
    use super::*;
    use crate::marks::testing::marked;
    use glint_model::cut::Cut;
    use std::cell::Cell;
    use std::sync::{Arc, Mutex};

    fn none(_: &Path) -> bool {
        false
    }

    /// A folder of the test's own: files, Glint's data folder, and a ledger of its own.
    struct Rig {
        root: PathBuf,
        data: PathBuf,
        files: PathBuf,
        ledger: Mutex<Ledger>,
    }

    impl Rig {
        fn new(name: &str) -> Rig {
            let root = std::env::temp_dir().join(format!("glint-apply-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let (data, files) = (root.join("data"), root.join("files"));
            std::fs::create_dir_all(&files).unwrap();
            std::fs::create_dir_all(&data).unwrap();
            let ledger = Mutex::new(Ledger::open(Some(root.join("ledger").join("marks.jsonl"))));
            Rig {
                root,
                data,
                files,
                ledger,
            }
        }

        fn w(&self) -> World<'_> {
            World {
                streams: &none,
                ledger: &self.ledger,
                empty: None,
                now: 1_000,
            }
        }

        fn file(&self, name: &str) -> String {
            let p = self.files.join(name);
            std::fs::write(&p, b"hello").unwrap();
            p.to_string_lossy().into_owned()
        }

        fn ghost(&self, name: &str) -> String {
            self.files.join(name).to_string_lossy().into_owned()
        }

        fn read(&self, paths: &[&String]) -> Vec<Marks> {
            read_all(&paths.iter().map(|p| (*p).clone()).collect::<Vec<_>>(), &self.w())
        }

        fn import(&self, plan: &ImportPlan) -> ImportReport {
            import_in(plan, None, Some(&self.data), &self.w())
        }

        fn journals(&self) -> Vec<PathBuf> {
            std::fs::read_dir(self.data.join("imports"))
                .map(|r| r.flatten().map(|e| e.path()).collect())
                .unwrap_or_default()
        }
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn full(label: &str, tag: &str, comment: &str) -> Marks {
        Marks {
            label: Some(label.into()),
            tags: vec![tag.into()],
            comment: Some(comment.into()),
        }
    }

    fn at(path: &str, at: At, gets: Marks) -> Planned {
        Planned {
            path: path.into(),
            at,
            gets,
            has: Has::Nothing,
        }
    }

    fn here(path: &str, gets: Marks) -> Planned {
        at(path, At::Here, gets)
    }

    fn plan(source: &str, items: Vec<Planned>) -> ImportPlan {
        ImportPlan {
            source: source.into(),
            version: 5,
            items,
            ..ImportPlan::default()
        }
    }

    /// `p` with the stamp `import_plan` gives a plan of `source` as the file is now.
    fn read_now(mut p: ImportPlan, source: &Path) -> ImportPlan {
        p.changed = super::super::xy_find::modified_ms(source);
        p.size = std::fs::metadata(source).unwrap().len();
        p
    }

    /// The items a take back of the journal at `path` reads.
    fn journal_items(path: &Path) -> Vec<Line> {
        journal::read(path, journal::MAX)
            .map(|part| part.lines)
            .unwrap_or_default()
    }

    fn lines_of(path: &Path) -> Vec<String> {
        std::fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(String::from)
            .collect()
    }

    /// The whole of an import, as the dialog runs it: planned from a file XYplorer wrote (issue 8's, in Chinese,
    /// its two paths made relative to where it is), applied, applied again, taken back.
    #[test]
    fn a_tag_dat_xyplorer_wrote_is_planned_applied_once_changes_nothing_the_second_time_and_is_taken_back() {
        let r = Rig::new("whole");
        std::fs::create_dir_all(r.files.join("sub")).unwrap();
        let (a, b) = (r.file("a.txt"), r.file("sub\\b.txt"));
        let real = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/marks/real-v5-zh.dat"
        ))
        .unwrap();
        let units: Vec<u16> = real[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| u16::from_le_bytes(c))
            .collect();
        let text = String::from_utf16(&units)
            .unwrap()
            .replace("Storage: 0 (Absolute paths)", "Storage: 3 (Relative to tags database)")
            .replace("C:\\$Recycle.Bin", "a.txt")
            .replace("C:\\Documents and Settings", "sub\\b.txt");
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        let source = r.files.join("tag.dat");
        std::fs::write(&source, bytes).unwrap();
        let options = ImportOptions {
            have: glint_model::marks::default_labels(),
            ..ImportOptions::default()
        };

        let plan = super::super::import::plan_here(&source, options.clone()).unwrap();
        assert_eq!((plan.version, plan.items.len()), (5, 2));
        assert!(plan.items.iter().all(|i| i.at == At::Here), "{:?}", plan.items);
        let red = &plan.labels[0];
        assert_eq!(
            (red.name.as_str(), red.to.as_str(), red.new, red.takes_name),
            ("红色", "Red", false, true)
        );

        let report = r.import(&plan);
        assert_eq!(
            (report.marked, report.waiting, report.missing),
            (2, 0, 0),
            "{:?}",
            report.items
        );
        let want_a = Marks {
            label: Some("Red".into()),
            tags: vec!["tag1".into()],
            comment: Some("comment1\nlala".into()),
        };
        let want_b = Marks {
            tags: vec!["tag2".into()],
            ..Marks::default()
        };
        assert_eq!(r.read(&[&a, &b]), vec![want_a, want_b]);

        let again = r.import(&super::super::import::plan_here(&source, options).unwrap());
        assert_eq!((again.marked, again.journal.as_deref()), (0, None), "{:?}", again.items);

        take_back_in(&report.journal.unwrap(), Some(&r.data), &r.w()).unwrap();
        assert_eq!(r.read(&[&a, &b]), vec![Marks::default(), Marks::default()]);
    }

    #[test]
    fn a_plan_of_three_items_marks_them_keeps_their_befores_a_journal_and_reports_three_of_three() {
        let r = Rig::new("three");
        let paths: Vec<String> = ["a.txt", "b.txt", "c.txt"].iter().map(|n| r.file(n)).collect();
        let p = plan(
            "C:\\xy\\tag.dat",
            paths.iter().map(|p| here(p, marked("Red"))).collect(),
        );
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        let channel = Channel::new(move |m: Progress| {
            sink.lock().unwrap().push(m);
            Ok(())
        });
        let report = import_in(&p, Some(&channel), Some(&r.data), &r.w());
        assert_eq!(
            (report.marked, report.waiting, report.missing, report.kept_comments),
            (3, 0, 0, 0)
        );
        assert_eq!(report.befores.len(), 3);
        assert!(report.befores.iter().all(|(_, m)| m.is_empty()));
        assert_eq!(report.items.len(), 3);
        assert!(report.items.iter().all(|(_, became)| *became == Became::Marked));
        assert_eq!(r.read(&[&paths[0], &paths[1], &paths[2]]), vec![marked("Red"); 3]);
        let journal = report.journal.expect("a journal");
        assert!(journal.contains("imports"), "{journal}");
        let lines = lines_of(Path::new(&journal));
        assert_eq!(lines.len(), 4, "{lines:?}");
        let head: serde_json::Value = serde_json::from_str(&lines[0]).unwrap();
        assert_eq!(
            (head["glint-import"].as_i64(), head["source"].as_str()),
            (Some(1), Some("C:\\xy\\tag.dat"))
        );
        assert!(lines[1..].iter().all(|l| l.contains("\"none\":true")), "{lines:?}");
        assert_eq!(
            seen.lock().unwrap().last().copied(),
            Some(Progress { done: 3, total: 3 })
        );
    }

    #[test]
    fn fill_keeps_a_different_comment_and_counts_it_and_replace_replaces_all_three_marks() {
        let mine = full("Old", "a", "mine");
        let theirs = full("New", "b", "theirs");
        for replace in [false, true] {
            let r = Rig::new(if replace { "replace" } else { "fill" });
            let paths: Vec<String> = ["a.txt", "b.txt", "c.txt"].iter().map(|n| r.file(n)).collect();
            work(
                paths.iter().map(|p| (p.clone(), Change::Put(mine.clone()))).collect(),
                &r.w(),
            );
            let mut p = plan(
                "C:\\xy\\tag.dat",
                paths.iter().map(|p| here(p, theirs.clone())).collect(),
            );
            p.options.meet = if replace { Meet::Replace } else { Meet::Fill };
            let report = r.import(&p);
            let now = r.read(&[&paths[0], &paths[1], &paths[2]]);
            if replace {
                assert_eq!((report.marked, report.kept_comments), (3, 0));
                assert_eq!(now, vec![theirs.clone(); 3]);
            } else {
                assert_eq!((report.marked, report.kept_comments), (3, 3));
                assert_eq!(now, vec![full("Old", "a", "mine").tap_tags(&["a", "b"]); 3]);
                assert!(
                    report.items.iter().all(|(_, became)| *became == Became::KeptComment),
                    "{:?}",
                    report.items
                );
            }
        }
    }

    trait TapTags {
        fn tap_tags(self, tags: &[&str]) -> Marks;
    }

    impl TapTags for Marks {
        fn tap_tags(mut self, tags: &[&str]) -> Marks {
            self.tags = tags.iter().map(ToString::to_string).collect();
            self
        }
    }

    #[test]
    fn moved_marks_the_file_where_it_is_now_and_away_and_missing_wait_in_the_ledger() {
        let r = Rig::new("waits");
        let now = r.file("now.txt");
        let (old, missing) = (r.ghost("old.txt"), r.ghost("lost.txt"));
        let away = "Z:\\Nowhere\\far.txt".to_string();
        let p = plan(
            "C:\\xy\\tag.dat",
            vec![
                at(&old, At::Moved { now: now.clone() }, marked("Blue")),
                at(&away, At::Away, marked("Red")),
                at(&missing, At::Missing, marked("Green")),
            ],
        );
        let report = r.import(&p);
        assert_eq!((report.marked, report.waiting, report.missing), (1, 1, 1));
        assert_eq!(r.read(&[&now]), vec![marked("Blue")]);
        assert_eq!(report.items[0].1, Became::MarkedWhereItIs { now: now.clone() });
        assert_eq!(report.items[1].1, Became::Waiting);
        assert_eq!(report.items[2].1, Became::NotFound);
        let ledger = std::fs::read_to_string(r.root.join("ledger").join("marks.jsonl")).unwrap();
        assert_eq!(ledger.matches("\"why\":\"away\"").count(), 2, "{ledger}");
        assert_eq!(r.ledger.lock().unwrap().away(), 2);
    }

    #[test]
    fn the_same_plan_applied_twice_changes_nothing_the_second_time() {
        let r = Rig::new("twice");
        let paths: Vec<String> = ["a.txt", "b.txt", "c.txt"].iter().map(|n| r.file(n)).collect();
        let away = "Z:\\Nowhere\\far.txt".to_string();
        let mut items: Vec<Planned> = paths.iter().map(|p| here(p, full("Red", "t", "c"))).collect();
        items.push(at(&away, At::Away, marked("Blue")));
        let p = plan("C:\\xy\\tag.dat", items);
        assert_eq!(r.import(&p).marked, 3);
        let side = r.files.join(".glint-marks");
        let (m_side, m_file) = (
            std::fs::metadata(&side).unwrap().modified().unwrap(),
            std::fs::metadata(&paths[0]).unwrap().modified().unwrap(),
        );
        let journals = r.journals();
        assert_eq!(journals.len(), 1);
        let before = lines_of(&journals[0]);
        std::thread::sleep(std::time::Duration::from_millis(30));
        let again = r.import(&p);
        assert_eq!((again.marked, again.waiting), (0, 1));
        assert!(again.journal.is_none() && again.befores.is_empty());
        assert_eq!(std::fs::metadata(&side).unwrap().modified().unwrap(), m_side);
        assert_eq!(std::fs::metadata(&paths[0]).unwrap().modified().unwrap(), m_file);
        assert_eq!(r.journals(), journals);
        assert_eq!(lines_of(&journals[0]), before);
        assert!(
            again.items.iter().take(3).all(|(_, became)| *became == Became::Already),
            "{:?}",
            again.items
        );
    }

    #[test]
    fn four_hundred_and_fifty_items_in_one_folder_write_the_sidecar_three_times() {
        let r = Rig::new("batches");
        let items: Vec<Planned> = (0..450)
            .map(|i| here(&r.file(&format!("f{i:03}.txt")), marked("Red")))
            .collect();
        let p = plan("C:\\xy\\tag.dat", items);
        WORKS.with(|n| n.set(0));
        let report = r.import(&p);
        assert_eq!(report.marked, 450);
        assert_eq!(WORKS.with(Cell::get), 3);
        assert_eq!(lines_of(&r.files.join(".glint-marks")).len(), 451);
    }

    #[test]
    fn taking_an_import_back_restores_every_item_forgets_it_and_removes_the_journal() {
        let r = Rig::new("back");
        let (a, b) = (r.file("a.txt"), r.file("b.txt"));
        let away = "Z:\\Nowhere\\far.txt".to_string();
        work(vec![(a.clone(), Change::Put(marked("Had")))], &r.w());
        let mut p = plan(
            "C:\\xy\\tag.dat",
            vec![
                here(&a, marked("Imp")),
                here(&b, marked("Imp")),
                at(&away, At::Away, marked("Imp")),
            ],
        );
        p.options.meet = Meet::Replace;
        let report = r.import(&p);
        assert_eq!(report.marked, 2);
        assert_eq!(r.read(&[&a, &b]), vec![marked("Imp"), marked("Imp")]);
        let last = last_import_in(&r.data).expect("a last import");
        assert_eq!((last.source.as_str(), last.items), ("C:\\xy\\tag.dat", 3));
        assert_eq!(Some(last.journal.clone()), report.journal);
        assert!(load(&r.data).sources.contains_key(&path_key("C:\\xy\\tag.dat")));

        // A journal from anywhere else is refused.
        let other = r.root.join("other.jsonl");
        std::fs::write(&other, std::fs::read(&last.journal).unwrap()).unwrap();
        let refused = take_back_in(&other.to_string_lossy(), Some(&r.data), &r.w());
        assert!(matches!(refused, Err(TakeBackError::NotAJournal)), "{refused:?}");
        assert_eq!(r.read(&[&a]), vec![marked("Imp")]);

        let outcomes = take_back_in(&last.journal, Some(&r.data), &r.w()).unwrap();
        assert_eq!(outcomes.len(), 3);
        assert_eq!(r.read(&[&a, &b]), vec![marked("Had"), Marks::default()]);
        assert!(r.ledger.lock().unwrap().get(&away).is_none());
        assert!(!Path::new(&last.journal).exists());
        assert_eq!(last_import_in(&r.data), None);
        assert!(!load(&r.data).sources.contains_key(&path_key("C:\\xy\\tag.dat")));
    }

    /// Each item's before is in the journal on disk when its write happens, for the items an import marks and for
    /// those whose marks following takes off, so a crash between them can't leave an item changed with nothing to
    /// take back. They were journaled after the batch's writes.
    #[test]
    fn the_journal_holds_each_items_before_when_its_write_happens() {
        let r = Rig::new("journal-first");
        let src = r.root.join("tag.dat").to_string_lossy().into_owned();
        let (a, b) = (r.file("a.txt"), r.file("b.txt"));
        let imports = r.data.join("imports");
        let seen = Mutex::new(Vec::new());
        // The homes ask `streams` about an item just before they write its marks.
        let probe = |path: &Path| {
            let name = path.to_string_lossy();
            let journaled = std::fs::read_dir(&imports)
                .into_iter()
                .flatten()
                .flatten()
                .any(|e| journal_items(&e.path()).iter().any(|l| l.name == name));
            seen.lock().unwrap().push((name.into_owned(), journaled));
            false
        };
        let w = World {
            streams: &probe,
            ledger: &r.ledger,
            empty: None,
            now: 1_000,
        };
        let mut first = plan(&src, vec![here(&a, marked("One")), here(&b, marked("One"))]);
        first.options.meet = Meet::Replace;
        assert_eq!(import_in(&first, None, Some(&r.data), &w).marked, 2);
        // Following a source that changed a.txt's marks and no longer has b.txt.
        std::fs::remove_dir_all(&imports).unwrap();
        let mut second = plan(&src, vec![here(&a, marked("Two"))]);
        second.options.meet = Meet::Replace;
        let followed = follow_plan(&second, &r.data, &w).expect("something came");
        assert_eq!((followed.came, followed.gone), (1, 1));
        assert_eq!(
            seen.into_inner().unwrap(),
            [(a.clone(), true), (b.clone(), true), (a, true), (b, true)]
        );
    }

    /// A run whose writes all fail leaves no journal: there is nothing to take back.
    #[test]
    fn an_import_whose_writes_all_fail_leaves_no_journal() {
        let r = Rig::new("journal-none");
        let a = r.file("a.txt");
        let side = r.files.join(".glint-marks");
        std::fs::write(&side, "").unwrap();
        let held = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&side)
                .unwrap()
        };
        let report = r.import(&plan("C:\\xy\\tag.dat", vec![here(&a, marked("Red"))]));
        drop(held);
        assert_eq!(report.marked, 0, "{:?}", report.items);
        assert_eq!(report.journal, None);
        assert!(r.journals().is_empty(), "{:?}", r.journals());
    }

    /// Taking back keeps the journal with the lines of the items it couldn't put back (behind a marks file another
    /// program holds), and they stay remembered, so taking back can be tried again; once all are back, the journal
    /// goes. The journal was removed with those lines in it.
    #[test]
    fn taking_back_keeps_the_lines_it_couldnt_put_back_to_try_again() {
        let r = Rig::new("back-held");
        std::fs::create_dir_all(r.files.join("held")).unwrap();
        let (a, b) = (r.file("a.txt"), r.file("held\\b.txt"));
        work(vec![(b.clone(), Change::Put(marked("Had")))], &r.w());
        let mut p = plan(
            "C:\\xy\\tag.dat",
            vec![here(&a, marked("Imp")), here(&b, marked("Imp"))],
        );
        p.options.meet = Meet::Replace;
        let journal = r.import(&p).journal.expect("a journal");

        let held = {
            use std::os::windows::fs::OpenOptionsExt;
            let side = r.files.join("held").join(".glint-marks");
            std::fs::OpenOptions::new().read(true).share_mode(0).open(side).unwrap()
        };
        let outcomes = take_back_in(&journal, Some(&r.data), &r.w()).unwrap();
        drop(held);
        assert!(outcomes[0].after.is_ok() && outcomes[1].after.is_err(), "{outcomes:?}");
        assert_eq!(r.read(&[&a, &b]), vec![Marks::default(), marked("Imp")]);
        let last = last_import_in(&r.data).expect("the journal is kept");
        assert_eq!(
            (last.journal.as_str(), last.source.as_str(), last.items),
            (journal.as_str(), "C:\\xy\\tag.dat", 1)
        );
        let items = &load(&r.data).sources[&path_key("C:\\xy\\tag.dat")].items;
        assert!(items.contains_key(&path_key(&b)) && !items.contains_key(&path_key(&a)));

        let again = take_back_in(&journal, Some(&r.data), &r.w()).unwrap();
        assert_eq!(again.len(), 1);
        assert_eq!(r.read(&[&a, &b]), vec![Marks::default(), marked("Had")]);
        assert_eq!(last_import_in(&r.data), None);
        assert!(load(&r.data).sources.is_empty());
    }

    /// Taking back an item whose marks file can't be read is refused and its line kept to try again, as its marks
    /// aren't known. Putting back "none" was taken for a change with nothing to do, said it was made, and the
    /// journal went with the line.
    #[test]
    fn taking_back_behind_a_marks_file_that_cannot_be_read_keeps_the_line() {
        let r = Rig::new("back-unread");
        let a = r.file("a.txt");
        let mut p = plan("C:\\xy\\tag.dat", vec![here(&a, marked("Imp"))]);
        p.options.meet = Meet::Replace;
        let journal = r.import(&p).journal.expect("a journal");
        // Everyone (S-1-1-0) may delete it but not read it, as on a share where another account wrote it.
        let side = r.files.join(".glint-marks");
        crate::testing::icacls(&side, &["/deny", "*S-1-1-0:(RD)"]);
        let outcomes = take_back_in(&journal, Some(&r.data), &r.w()).unwrap();
        crate::testing::icacls(&side, &["/remove:d", "*S-1-1-0"]);
        assert!(
            matches!(outcomes[0].after, Err(NotMarked::Beside { .. })),
            "{outcomes:?}"
        );
        assert_eq!(r.read(&[&a]), vec![marked("Imp")]);
        assert_eq!(last_import_in(&r.data).map(|last| last.items), Some(1));
        take_back_in(&journal, Some(&r.data), &r.w()).unwrap();
        assert_eq!(r.read(&[&a]), vec![Marks::default()]);
        assert_eq!(last_import_in(&r.data), None);
    }

    /// An item whose marks file can't be read is neither journaled nor marked, as what it has isn't known, and
    /// taking the import back leaves its marks. It was journaled as having none, and taking back cleared them.
    #[test]
    fn an_item_whose_marks_cannot_be_read_is_not_journaled_and_taking_back_leaves_it() {
        let r = Rig::new("import-unread");
        std::fs::create_dir_all(r.files.join("held")).unwrap();
        let (a, b) = (r.file("a.txt"), r.file("held\\b.txt"));
        work(vec![(b.clone(), Change::Put(marked("Had")))], &r.w());
        let mut p = plan(
            "C:\\xy\\tag.dat",
            vec![here(&a, marked("Imp")), here(&b, marked("Imp"))],
        );
        p.options.meet = Meet::Replace;
        let side = r.files.join("held").join(".glint-marks");
        crate::testing::icacls(&side, &["/deny", "*S-1-1-0:(RD)"]);
        let report = r.import(&p);
        crate::testing::icacls(&side, &["/remove:d", "*S-1-1-0"]);
        assert_eq!(report.marked, 1, "{:?}", report.items);
        assert!(
            matches!(&report.items[1].1, Became::NotMarked { at, why: NotMarked::Beside { .. } } if *at == b),
            "{:?}",
            report.items
        );
        let journal = report.journal.expect("a journal");
        let lines = journal_items(Path::new(&journal));
        assert_eq!(lines.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), [a.as_str()]);
        take_back_in(&journal, Some(&r.data), &r.w()).unwrap();
        assert_eq!(r.read(&[&a, &b]), vec![Marks::default(), marked("Had")]);
    }

    /// An item whose change failed and left it as it was is taken out of the journal: the last import counts only what
    /// it changed, and taking it back leaves what the item got since. Its line stayed, so the import counted it, and
    /// taking back put its marks from before over the person's own.
    #[test]
    fn an_item_whose_change_failed_is_left_out_of_what_taking_back_puts_back() {
        let r = Rig::new("failed-out");
        let (a, b) = (r.file("a.txt"), r.file("b.txt"));
        // More tags than a file can hold (4 KB).
        let too_many = Marks {
            tags: (0..600).map(|i| format!("tag-{i:04}")).collect(),
            ..Marks::default()
        };
        let mut p = plan("C:\\xy\\tag.dat", vec![here(&a, marked("Imp")), here(&b, too_many)]);
        p.options.meet = Meet::Replace;
        let report = r.import(&p);
        assert_eq!(report.marked, 1, "{:?}", report.items);
        assert!(
            matches!(&report.items[1].1, Became::NotMarked { at, why: NotMarked::TooManyTags } if *at == b),
            "{:?}",
            report.items
        );
        let last = last_import_in(&r.data).expect("a last import");
        assert_eq!(last.items, 1);
        // The person marks b.txt themselves since.
        work(vec![(b.clone(), Change::Put(marked("Mine")))], &r.w());
        let outcomes = take_back_in(&last.journal, Some(&r.data), &r.w()).unwrap();
        assert_eq!(outcomes.len(), 1, "{outcomes:?}");
        assert_eq!(r.read(&[&a, &b]), vec![Marks::default(), marked("Mine")]);
    }

    /// When the ledger can't be saved, the items whose marks were to wait in it are told so, and left out of the
    /// counts, the befores and the journal, as the save dropped their changes. They were counted as waiting, offered to
    /// Undo and kept in the journal.
    #[test]
    fn items_whose_marks_the_ledger_couldnt_keep_are_neither_counted_nor_kept_to_take_back() {
        let r = Rig::new("ledger-unsaved");
        let a = r.file("a.txt");
        let away = "Z:\\Nowhere\\far.txt".to_string();
        // A file where the ledger's folder goes.
        std::fs::write(r.root.join("ledger"), b"in the way").unwrap();
        let p = plan(
            "C:\\xy\\tag.dat",
            vec![here(&a, marked("Imp")), at(&away, At::Away, marked("Imp"))],
        );
        let report = r.import(&p);
        assert_eq!(
            (report.marked, report.waiting, report.missing),
            (1, 0, 0),
            "{:?}",
            report.items
        );
        assert!(
            matches!(&report.items[1].1, Became::NotMarked { at, why: NotMarked::Ledger { .. } } if *at == away),
            "{:?}",
            report.items
        );
        let befores: Vec<&str> = report.befores.iter().map(|(path, _)| path.as_str()).collect();
        assert_eq!(befores, [a.as_str()]);
        assert_eq!(last_import_in(&r.data).map(|last| last.items), Some(1));
        assert!(r.ledger.lock().unwrap().get(&away).is_none());
    }

    /// A comment counts as kept only where the item got what it was to get: one whose write failed, or whose marks were
    /// to wait in a ledger that couldn't be saved, kept nothing. Both were counted, before the write and the save.
    #[test]
    fn a_comment_counts_as_kept_only_where_the_item_got_its_marks() {
        use std::os::windows::fs::OpenOptionsExt;
        let r = Rig::new("kept-unwritten");
        let (a, b) = (r.file("a.txt"), r.file("b.txt"));
        let away = "Z:\\Nowhere\\far.txt".to_string();
        let mine = full("Old", "a", "mine");
        work(
            vec![
                (a.clone(), Change::Put(mine.clone())),
                (b.clone(), Change::Put(mine.clone())),
            ],
            &r.w(),
        );
        // The item that is away waits in the ledger with a comment of its own.
        let first = r.import(&plan("C:\\xy\\first.dat", vec![at(&away, At::Away, mine)]));
        assert_eq!(first.waiting, 1, "{:?}", first.items);
        // Another program holds the ledger's file, so the next save can't replace it.
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(r.root.join("ledger").join("marks.jsonl"))
            .unwrap();
        // Another comment for all three, and for b more tags than a file can hold (4 KB).
        let theirs = full("New", "b", "theirs");
        let mut too_many = theirs.clone();
        too_many.tags.extend((0..600).map(|i| format!("tag-{i:04}")));
        let mut p = plan(
            "C:\\xy\\tag.dat",
            vec![
                here(&a, theirs.clone()),
                here(&b, too_many),
                at(&away, At::Away, theirs),
            ],
        );
        p.options.meet = Meet::Fill;
        let report = r.import(&p);
        drop(held);
        assert!(
            matches!(
                &report.items[1].1,
                Became::NotMarked {
                    why: NotMarked::TooManyTags,
                    ..
                }
            ),
            "{:?}",
            report.items
        );
        assert!(
            matches!(
                &report.items[2].1,
                Became::NotMarked {
                    why: NotMarked::Ledger { .. },
                    ..
                }
            ),
            "{:?}",
            report.items
        );
        assert_eq!((report.marked, report.kept_comments), (1, 1), "{:?}", report.items);
    }

    /// Makes the next write of `path`'s marks fail partway, where its drive keeps streams: another program wrote its
    /// tags, longer than a write holds to put back, and holds its label's stream open. None where there are no streams.
    fn fails_partway(path: &str) -> Option<std::fs::File> {
        use std::os::windows::fs::OpenOptionsExt;
        if !caps::has_streams(Path::new(path)) {
            return None;
        }
        std::fs::write(format!("{path}:glint.tags"), "Blue\n".repeat(220_000)).unwrap();
        std::fs::write(format!("{path}:glint.label"), "Old\n").unwrap();
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(format!("{path}:glint.label"))
            .unwrap();
        Some(held)
    }

    /// An item a failed write changed in part is among what an import touched and what following changed, so what
    /// shows marks reads it again, and its journal line stays to take back. Following said nothing came then, and the
    /// item wasn't read again.
    #[test]
    fn an_item_a_failed_write_changed_in_part_is_read_again_and_kept_to_take_back() {
        let r = Rig::new("partly");
        let (a, b) = (r.file("a.txt"), r.file("b.txt"));
        let w = World {
            streams: &caps::has_streams,
            ledger: &r.ledger,
            empty: None,
            now: 1_000,
        };
        let source = r.root.join("tag.dat");
        std::fs::write(&source, b"version one").unwrap();
        let src = source.to_string_lossy().into_owned();
        let mut first = read_now(plan(&src, vec![here(&b, marked("One"))]), &source);
        first.options.meet = Meet::Replace;
        assert_eq!(import_in(&first, None, Some(&r.data), &w).marked, 1);

        let Some(held) = fails_partway(&a) else { return };
        let report = import_in(
            &plan("C:\\xy\\other.dat", vec![here(&a, full("Two", "t", "c"))]),
            None,
            Some(&r.data),
            &w,
        );
        drop(held);
        assert!(
            matches!(&report.items[0].1, Became::NotMarked { at, why: NotMarked::Partly { .. } } if *at == a),
            "{:?}",
            report.items
        );
        assert_eq!(report.touched().collect::<Vec<_>>(), [a.as_str()]);
        assert_eq!(last_import_in(&r.data).map(|last| last.items), Some(1));

        // Following the first source, which changed b.txt's marks since, as b.txt's next write fails partway.
        let Some(held) = fails_partway(&b) else { return };
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::fs::write(&source, b"version two, longer").unwrap();
        let mut second = read_now(plan(&src, vec![here(&b, full("Two", "t", "c"))]), &source);
        second.options.meet = Meet::Replace;
        let followed = follow_plan(&second, &r.data, &w);
        drop(held);
        let followed = followed.expect("an item changed in part");
        assert_eq!((followed.came, followed.gone), (0, 0));
        assert!(
            matches!(followed.failed.as_slice(), [(at, NotMarked::Partly { .. })] if *at == b),
            "{:?}",
            followed.failed
        );
        assert_eq!(followed.paths, [b]);
    }

    /// Why an import can't be planned or taken back is said in the interface's language. Each was English whatever
    /// the language.
    #[test]
    fn why_an_import_cant_be_planned_or_taken_back_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let errors: [&dyn std::fmt::Display; 5] = [
            &TakeBackError::NoDataFolder,
            &TakeBackError::NotAJournal,
            &TakeBackError::Unreadable(std::io::ErrorKind::NotFound.into()),
            &PlanError::TooBig,
            &PlanError::Unreadable(std::io::ErrorKind::NotFound.into()),
        ];
        for error in errors {
            let said = speaking(Language::Pseudo, || error.to_string());
            assert!(said.starts_with('['), "{said}");
        }
    }

    /// A journal past what one take back reads is never removed with lines it didn't read. Take back read its first
    /// 64 MiB, put those items back and removed the journal, so the befores of the items after were lost.
    #[test]
    fn a_journal_past_what_is_read_keeps_its_unread_lines_for_the_next_take_back() {
        let r = Rig::new("past-cap");
        let (a, c) = (r.file("a.txt"), r.file("c.txt"));
        put_all(
            vec![
                (a.clone(), Change::Put(marked("Blue"))),
                (c.clone(), Change::Put(marked("Blue"))),
            ],
            &r.w(),
        );
        let line = |path: &str, label: &str| journal_text(&[journal_line(path, &marked(label), 1)]);
        let mut text = String::from("{\"glint-import\":1,\"source\":\"C:\\\\xy\\\\tag.dat\",\"at\":5}\n");
        let (red, green) = (line(&a, "Red"), line(&c, "Green"));
        // a's lines fill what one take back reads, and c's line runs past it.
        while text.len() + red.len() <= journal::MAX {
            text.push_str(&red);
        }
        text.push_str(&green);
        assert!(text.len() > journal::MAX);
        std::fs::create_dir_all(r.data.join("imports")).unwrap();
        let journal = r.data.join("imports").join("5.jsonl");
        std::fs::write(&journal, &text).unwrap();
        let journal = journal.to_string_lossy().into_owned();
        take_back_in(&journal, Some(&r.data), &r.w()).unwrap();
        assert_eq!(r.read(&[&a, &c]), vec![marked("Red"), marked("Blue")]);
        assert!(
            Path::new(&journal).exists(),
            "the journal keeps the lines it didn't read"
        );
        take_back_in(&journal, Some(&r.data), &r.w()).unwrap();
        assert_eq!(r.read(&[&a, &c]), vec![marked("Red"), marked("Green")]);
        assert!(!Path::new(&journal).exists());
    }

    /// The later of two lines for an item stands even past what one take back reads. An item whose change failed after
    /// its before was journaled is left alone, and its later line is kept for the next take back.
    #[test]
    fn a_later_line_past_what_is_read_still_stands_for_its_item() {
        let r = Rig::new("later-past-cap");
        let (a, b, c) = (r.file("a.txt"), r.file("b.txt"), r.file("c.txt"));
        let blue = |path: &String| (path.clone(), Change::Put(marked("Blue")));
        put_all(vec![blue(&a), blue(&b), blue(&c)], &r.w());
        let head = "{\"glint-import\":1,\"source\":\"C:\\\\xy\\\\tag.dat\",\"at\":5}\n";
        let read = journal_text(&[journal_line(&a, &marked("Red"), 1), journal_line(&b, &marked("Red"), 1)]);
        // b's change failed and left it as it was, so its later line holds only its path.
        let rest = format!(
            "{{\"path\":{}}}\n{}",
            serde_json::Value::from(b.as_str()),
            journal_text(&[journal_line(&c, &marked("Green"), 1)])
        );
        std::fs::create_dir_all(r.data.join("imports")).unwrap();
        let journal = r.data.join("imports").join("5.jsonl");
        std::fs::write(&journal, format!("{head}{read}{rest}")).unwrap();
        let (path, max) = (journal.to_string_lossy().into_owned(), head.len() + read.len());
        assert_eq!(last_import_capped(&r.data, max).map(|last| last.items), Some(1));
        let outcomes = take_back_capped(&path, Some(&r.data), max, &r.w()).unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            r.read(&[&a, &b, &c]),
            vec![marked("Red"), marked("Blue"), marked("Blue")]
        );
        assert_eq!(std::fs::read_to_string(&journal).unwrap(), format!("{head}{rest}"));
        take_back_capped(&path, Some(&r.data), max, &r.w()).unwrap();
        assert_eq!(
            r.read(&[&a, &b, &c]),
            vec![marked("Red"), marked("Blue"), marked("Green")]
        );
        assert!(!journal.exists());
    }

    /// A journal with no line end within what one take back reads can't be read, and stays as it is.
    #[test]
    fn a_journal_whose_first_line_runs_past_what_is_read_is_unreadable_and_kept() {
        let r = Rig::new("long-line");
        let text = format!("{{\"glint-import\":1,\"source\":\"{}\"}}\n", "x".repeat(100));
        std::fs::create_dir_all(r.data.join("imports")).unwrap();
        let journal = r.data.join("imports").join("5.jsonl");
        std::fs::write(&journal, &text).unwrap();
        let refused = take_back_capped(&journal.to_string_lossy(), Some(&r.data), 50, &r.w());
        assert!(matches!(refused, Err(TakeBackError::Unreadable(_))), "{refused:?}");
        assert_eq!(std::fs::read_to_string(&journal).unwrap(), text);
    }

    #[test]
    fn a_journal_cut_mid_line_gives_back_the_lines_before_the_cut() {
        let r = Rig::new("cut");
        let paths: Vec<String> = ["x.txt", "y.txt", "z.txt"].iter().map(|n| r.file(n)).collect();
        let report = r.import(&plan(
            "C:\\xy\\tag.dat",
            paths.iter().map(|p| here(p, marked("Imp"))).collect(),
        ));
        let text = std::fs::read_to_string(report.journal.unwrap()).unwrap();
        let ends: Vec<usize> = text.match_indices('\n').map(|(i, _)| i + 1).collect();
        // The header, the first item whole, and half of the second.
        let cut = text.cut(..ends[1] + (ends[2] - ends[1]) / 2);
        let path = r.data.join("imports").join("1.jsonl");
        std::fs::write(&path, cut).unwrap();
        let outcomes = take_back_in(&path.to_string_lossy(), Some(&r.data), &r.w()).unwrap();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(
            r.read(&[&paths[0], &paths[1], &paths[2]]),
            vec![Marks::default(), marked("Imp"), marked("Imp")]
        );
    }

    #[test]
    fn marking_leaves_a_files_dates_and_contents() {
        let r = Rig::new("dates");
        let a = r.file("a.txt");
        let modified = std::fs::metadata(&a).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        r.import(&plan("C:\\xy\\tag.dat", vec![here(&a, full("Red", "t", "c"))]));
        assert_eq!(std::fs::metadata(&a).unwrap().modified().unwrap(), modified);
        assert_eq!(std::fs::read(&a).unwrap(), b"hello");
        // And where the drive keeps streams, which is where the marks go then.
        if caps::has_streams(&r.files) {
            let b = r.file("b.txt");
            let modified = std::fs::metadata(&b).unwrap().modified().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(30));
            let w = World {
                streams: &caps::has_streams,
                ledger: &r.ledger,
                empty: None,
                now: 1_000,
            };
            let report = import_in(
                &plan("C:\\xy\\other.dat", vec![here(&b, marked("Blue"))]),
                None,
                Some(&r.data),
                &w,
            );
            assert_eq!(report.marked, 1);
            assert_eq!(streams::read(Path::new(&b)), Some(marked("Blue")));
            assert_eq!(std::fs::metadata(&b).unwrap().modified().unwrap(), modified);
            assert_eq!(std::fs::read(&b).unwrap(), b"hello");
        }
    }

    #[test]
    fn following_brings_in_the_new_and_the_changed_and_takes_off_what_is_gone_where_it_is_still_xyplorers() {
        let r = Rig::new("follow");
        let source = r.root.join("tag.dat");
        std::fs::write(&source, b"version one").unwrap();
        let src = source.to_string_lossy().into_owned();
        let [a_txt, b_txt, c_txt, d_txt, e_txt] = ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt"].map(|n| r.file(n));
        let mut first = read_now(
            plan(
                &src,
                [&a_txt, &b_txt, &c_txt, &d_txt]
                    .iter()
                    .map(|p| here(p, marked("One")))
                    .collect(),
            ),
            &source,
        );
        first.options.meet = Meet::Replace;
        r.import(&first);

        // Nothing changed in the source: nothing to read, one stat.
        assert!(changed_source(&r.data).is_none());
        assert_eq!(
            follow_plan(
                &ImportPlan {
                    items: first.items.clone(),
                    ..first
                },
                &r.data,
                &r.w()
            ),
            None
        );

        // The person marked d.txt themselves since.
        work(vec![(d_txt.clone(), Change::Put(marked("Mine")))], &r.w());
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::fs::write(&source, b"version two, longer").unwrap();
        let (found, options) = changed_source(&r.data).expect("the source changed");
        assert_eq!(found, src);
        assert_eq!(options.meet, Meet::Replace);

        let mut second = read_now(
            plan(
                &src,
                vec![
                    here(&a_txt, marked("One")),
                    here(&b_txt, marked("Two")),
                    here(&e_txt, marked("New")),
                ],
            ),
            &source,
        );
        second.options.meet = Meet::Replace;
        let followed = follow_plan(&second, &r.data, &r.w()).expect("something came");
        assert_eq!((followed.came, followed.gone), (2, 1));
        let mut paths = followed.paths;
        paths.sort();
        assert_eq!(paths, [b_txt.clone(), c_txt.clone(), e_txt.clone()]);
        assert_eq!(
            r.read(&[&a_txt, &b_txt, &c_txt, &d_txt, &e_txt]),
            vec![
                marked("One"),
                marked("Two"),
                Marks::default(),
                marked("Mine"),
                marked("New")
            ]
        );
        // What was followed is the new state: the source is as it is now, and a_txt second look finds nothing.
        assert!(changed_source(&r.data).is_none());
        assert_eq!(follow_plan(&second, &r.data, &r.w()), None);
        assert!(
            !load(&r.data)
                .sources
                .values()
                .any(|s| s.items.contains_key(&path_key(&c_txt)) || s.items.contains_key(&path_key(&d_txt)))
        );
        // It wrote a_txt journal of its own, so the last import can be taken back.
        assert!(last_import_in(&r.data).is_some());
    }

    /// Following names each item whose marks it couldn't change to match the source, with why. Here a read-only
    /// `.glint-marks` refuses an item whose marks changed and one whose line is gone. It said nothing came, as if
    /// nothing had changed in the source.
    #[test]
    fn following_names_the_items_whose_marks_it_couldnt_change_with_why() {
        let r = Rig::new("follow-refused");
        let source = r.root.join("tag.dat");
        std::fs::write(&source, b"version one").unwrap();
        let src = source.to_string_lossy().into_owned();
        let [a, b, c] = ["a.txt", "b.txt", "c.txt"].map(|n| r.file(n));
        let mut first = read_now(
            plan(&src, [&a, &b, &c].iter().map(|p| here(p, marked("One"))).collect()),
            &source,
        );
        first.options.meet = Meet::Replace;
        assert_eq!(r.import(&first).marked, 3);

        // The source changed a.txt's marks and no longer has b.txt; their folder's marks can't be written now.
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::fs::write(&source, b"version two, longer").unwrap();
        let mut second = read_now(
            plan(&src, vec![here(&a, marked("Two")), here(&c, marked("One"))]),
            &source,
        );
        second.options.meet = Meet::Replace;
        let sidecar = r.files.join(".glint-marks");
        let writable = std::fs::metadata(&sidecar).unwrap().permissions();
        let mut read_only = writable.clone();
        read_only.set_readonly(true);
        std::fs::set_permissions(&sidecar, read_only).unwrap();
        let followed = follow_plan(&second, &r.data, &r.w());
        std::fs::set_permissions(&sidecar, writable).unwrap();

        let followed = followed.expect("what couldn't be changed is said");
        assert_eq!((followed.came, followed.gone), (0, 0));
        let failed: Vec<(&str, bool)> = followed
            .failed
            .iter()
            .map(|(at, why)| (at.as_str(), matches!(why, NotMarked::Beside { .. })))
            .collect();
        assert_eq!(failed, [(a.as_str(), true), (b.as_str(), true)]);
        assert_eq!(r.read(&[&a, &b, &c]), vec![marked("One"); 3]);
    }

    /// The fixture of issue 8 (Chinese label names) as a tag.dat in the rig's folder, its two paths relative.
    fn xyplorer_file(r: &Rig) -> PathBuf {
        r.file("a.txt");
        std::fs::create_dir_all(r.files.join("sub")).unwrap();
        r.file("sub\\b.txt");
        let real = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/marks/real-v5-zh.dat"
        ))
        .unwrap();
        let units: Vec<u16> = real[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| u16::from_le_bytes(c))
            .collect();
        let text = String::from_utf16(&units)
            .unwrap()
            .replace("Storage: 0 (Absolute paths)", "Storage: 3 (Relative to tags database)")
            .replace("C:\\$Recycle.Bin", "a.txt")
            .replace("C:\\Documents and Settings", "sub\\b.txt");
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        let source = r.files.join("tag.dat");
        std::fs::write(&source, bytes).unwrap();
        source
    }

    fn with_have(have: Vec<Label>) -> ImportOptions {
        ImportOptions {
            have,
            meet: Meet::Replace,
            ..ImportOptions::default()
        }
    }

    #[test]
    fn the_journals_first_line_keeps_the_labels_before_and_after_and_a_journal_from_before_reads_without() {
        let r = Rig::new("journal-labels");
        let a = r.file("a.txt");
        let before = glint_model::marks::default_labels();
        let new = LabelPlan {
            name: "天蓝色".into(),
            color: 0x000e_a5e9,
            to: "天蓝色".into(),
            new: true,
            takes_name: false,
        };
        let mut p = plan("C:\\xy\\tag.dat", vec![here(&a, marked("天蓝色"))]);
        p.options = with_have(before.clone());
        p.labels = vec![new];
        let report = r.import(&p);
        let last = last_import_in(&r.data).expect("a last import");
        assert_eq!(Some(last.journal.clone()), report.journal);
        assert_eq!(last.labels.as_ref(), Some(&before));
        let made = last.made.clone().expect("the labels it made");
        assert_eq!(
            (made.len(), made.last().map(|l| l.name.as_str())),
            (before.len() + 1, Some("天蓝色"))
        );

        // A journal written before the labels were kept: the same lines with a bare first line.
        let text = std::fs::read_to_string(&last.journal).unwrap();
        let body = text.split_once('\n').unwrap().1;
        let old = format!(
            "{{\"glint-import\":1,\"source\":\"C:\\\\xy\\\\tag.dat\",\"at\":{}}}\n{body}",
            last.at
        );
        std::fs::write(&last.journal, old).unwrap();
        let again = last_import_in(&r.data).expect("still a last import");
        assert_eq!((again.labels, again.made, again.items), (None, None, 1));
    }

    /// What XYplorer writes while the import dialog is open, after the plan read the file, is a change following
    /// finds. The source was remembered as it was after applying, which hid that change until the next one.
    #[test]
    fn following_finds_what_changed_in_the_source_after_the_plan_read_it() {
        let r = Rig::new("follow-late");
        let source = xyplorer_file(&r);
        let options = with_have(glint_model::marks::default_labels());
        let plan = super::super::import::plan_here(&source, options).unwrap();
        assert_eq!(plan.size, std::fs::metadata(&source).unwrap().len());
        // XYplorer writes the file again: a line end more, in UTF-16.
        let mut bytes = std::fs::read(&source).unwrap();
        bytes.extend([0x0D, 0x00, 0x0A, 0x00]);
        std::fs::write(&source, bytes).unwrap();
        assert_eq!(r.import(&plan).marked, 2);
        let (found, _) = changed_source(&r.data).expect("the source changed after the plan read it");
        assert_eq!(found, plan.source);
    }

    #[test]
    fn following_with_a_label_xyplorer_gained_since_names_it_new_and_one_renamed_in_glint_is_matched_by_its_new_name() {
        let r = Rig::new("follow-labels");
        let source = xyplorer_file(&r);
        let mut have = glint_model::marks::default_labels();
        let first = super::super::import::plan_here(&source, with_have(have.clone())).unwrap();
        assert!(
            first.labels.iter().any(|l| l.name == "天蓝色" && l.new),
            "{:?}",
            first.labels
        );
        r.import(&first);

        // Since then Red was renamed in Glint (keeping its old name), and the file's marks changed.
        let old = std::mem::replace(&mut have[0].name, "红色".into());
        have[0].was.push(old);
        let mut second = super::super::import::plan_here(&source, with_have(have.clone())).unwrap();
        second.items[0].gets = marked("天蓝色");
        let red = &second.labels[0];
        assert_eq!(
            (red.name.as_str(), red.to.as_str(), red.new, red.takes_name),
            ("红色", "红色", false, false)
        );
        let followed = follow_plan(&second, &r.data, &r.w()).expect("something came");
        assert_eq!(followed.labels, second.labels);
        let sky = followed
            .labels
            .iter()
            .find(|l| l.name == "天蓝色")
            .expect("the label XYplorer gained");
        assert!(sky.new && sky.to == "天蓝色");
        // Its own journal keeps the labels it was planned with.
        assert_eq!(last_import_in(&r.data).and_then(|l| l.labels), Some(have));
    }

    #[test]
    fn a_damaged_memory_reads_as_empty_and_an_unknown_source_was_not_brought_in() {
        let r = Rig::new("damaged");
        std::fs::write(r.data.join("xyplorer.json"), b"{{ not json").unwrap();
        assert!(load(&r.data).sources.is_empty());
        r.import(&plan("C:\\xy\\tag.dat", vec![]));
        assert!(load(&r.data).sources.contains_key(&path_key("c:\\XY\\tag.dat")));
        assert!(!load(&r.data).sources.contains_key(&path_key("C:\\xy\\other.dat")));
    }

    #[test]
    #[ignore = "a measurement: 10,000 items over 10,000 small files in 100 folders"]
    fn ten_thousand_items_in_a_hundred_folders_time() {
        for streams in [false, true] {
            let r = Rig::new(if streams { "perf-streams" } else { "perf" });
            let mut items = Vec::new();
            for f in 0..100 {
                let dir = r.files.join(format!("d{f:03}"));
                std::fs::create_dir_all(&dir).unwrap();
                for i in 0..100 {
                    let p = dir.join(format!("f{i:03}.txt"));
                    std::fs::write(&p, b"x").unwrap();
                    items.push(here(&p.to_string_lossy(), full("Red", "t", "a comment")));
                }
            }
            let p = plan("C:\\xy\\tag.dat", items);
            let w = World {
                streams: if streams { &caps::has_streams } else { &none },
                ledger: &r.ledger,
                empty: None,
                now: 1_000,
            };
            let started = std::time::Instant::now();
            let report = import_in(&p, None, Some(&r.data), &w);
            println!(
                "10,000 items, streams {streams}: {} ms, marked {}",
                started.elapsed().as_millis(),
                report.marked
            );
            assert_eq!(report.marked, 10_000);
        }
    }
}
