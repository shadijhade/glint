//! Bringing marks in: one pipeline for XYplorer's `tag.dat` / `XYplorerTag.dat` and
//! Glint's own export. Read the file, find each item (by the storage mode, then where the index's history says
//! it went), plan what each gets, then apply in batches with the befores in a journal and one Undo step.
//! XYplorer's files are only read.

#![deny(clippy::indexing_slicing)]

use super::apply::Forgot;
use super::xy_find;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::host::ipc::Channel;
use crate::said;
use glint_model::english;
use glint_model::marks::lines::{NotAnExport, read_export};
use glint_model::marks::xyplorer::{self, XY_MAX_BYTES, XyError};
use glint_model::marks::{Label, MAX_LABELS, Marks, Meet, NotMarked, XyExtra, default_labels, label_of, tidy};
use glint_model::paths::into_text;
use glint_win::volumes::{DriveLetters, DriveType, NoDiskDialogs, drive_type, volume_serial};
use std::collections::{HashMap, HashSet};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, PoisonError, mpsc};
use std::time::{Duration, Instant};

/// Why an import couldn't be planned.
#[derive(Debug, thiserror::Error)]
pub enum PlanError {
    /// The file couldn't be read.
    #[error("{}", said(english!("Couldn't read this file: {error}"), &[("error", &.0.to_string())]))]
    Unreadable(std::io::Error),
    /// The file is over the size limit.
    #[error("{}", said(english!("This file is too big to be a tag database (64 MB at most)"), &[]))]
    TooBig,
    /// The file isn't a Glint export.
    #[error(transparent)]
    Export(#[from] NotAnExport),
    /// The file isn't an XYplorer tag database Glint reads.
    #[error(transparent)]
    Xyplorer(#[from] XyError),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// What the person chose in the preview.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportOptions {
    /// Fill what is empty (the default), or the source's marks replace Glint's.
    pub meet: Meet,
    /// XYplorer's extra columns come in as tags and comment lines.
    pub extras: bool,
    /// The Glint label each of the source's labels becomes, by the source's name; one not here goes by name,
    /// else becomes a new label (32 at most, then a tag).
    pub labels: Vec<(String, String)>,
    /// XYplorer's own folder, for storage modes 1 and 2 when Glint couldn't tell (asked once in the preview).
    pub base: Option<String>,
    /// Glint's labels as they are now: the settings are the interface's, so it hands them in.
    pub have: Vec<Label>,
}

/// Where a planned item is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum At {
    /// Where the source says.
    Here,
    /// Not there, but the index's history says where it went (`now`).
    Moved {
        /// The item's path now.
        now: String,
    },
    /// On a drive that isn't connected: it waits in the ledger.
    Away,
    /// Not found: it waits, or is left out.
    Missing,
}

/// One item of the plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    /// As the source has it, made whole.
    pub path: String,
    /// Where the item is.
    pub at: At,
    /// What it gets from the source.
    pub gets: Marks,
    /// What it has in Glint already.
    pub has: Has,
}

/// What an item of the plan has in Glint already, where it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Has {
    /// No marks, or it isn't where marks are read (`At::Away`, `At::Missing`).
    #[default]
    Nothing,
    /// These marks.
    Marks(Marks),
    /// Not known: the `.glint-marks` that may hold its marks can't be read. An item whose marks aren't known isn't
    /// marked, so applying the plan leaves it as it is unless that file can be read by then.
    Unknown(NotMarked),
}

/// One of the source's labels and what it becomes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabelPlan {
    /// The label's name in the source.
    pub name: String,
    /// `0xRRGGBB`.
    pub color: u32,
    /// The Glint label it becomes; empty when it comes in as a tag by its own name (there are 32 labels already,
    /// or the person pointed it at none).
    pub to: String,
    /// `to` is a label Glint doesn't have yet.
    pub new: bool,
    /// It is Glint's label `to` by XYplorer's own color and not by name, and `to` still has the name Glint gave
    /// it: when the import is applied, the interface renames `to` to `name`.
    pub takes_name: bool,
}

/// What an import would do, for the preview; applied as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportPlan {
    /// The path of the source file.
    pub source: String,
    /// The source's format version (0 for a Glint export).
    pub version: u32,
    /// When the source last changed before it was read, Unix ms.
    pub changed: i64,
    /// How many bytes of the source were read.
    pub size: u64,
    /// What the person chose.
    pub options: ImportOptions,
    /// The source's labels and what each becomes.
    pub labels: Vec<LabelPlan>,
    /// XYplorer's extra columns.
    pub extras: Vec<XyExtra>,
    /// The items the source marks.
    pub items: Vec<Planned>,
    /// Storage 1 or 2 and Glint couldn't tell where XYplorer is: the preview asks for its folder once, and plans
    /// again with `options.base`.
    pub needs_base: bool,
}

/// How far an import is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// Items handled so far.
    pub done: u64,
    /// Items to handle.
    pub total: u64,
}

/// What an import did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    /// Items that were marked.
    pub marked: u64,
    /// In the ledger, waiting for their drive or their file.
    pub waiting: u64,
    /// Items that weren't found, whose marks wait in the ledger.
    pub missing: u64,
    /// Items whose own, different comment was kept (fill what is empty), among those that got their marks.
    pub kept_comments: u64,
    /// Every item's marks before, for the one Undo step.
    pub befores: Vec<(String, Marks)>,
    /// Every item, as the source has it, with what became of it, for "What happened".
    pub items: Vec<(String, Became)>,
    /// The journal of befores in Glint's data folder (`imports\<time>.jsonl`), when one was written.
    pub journal: Option<String>,
    /// Why what Glint remembered of earlier imports couldn't be used, when it couldn't: the import then runs as
    /// one that has never run.
    pub forgot: Option<Forgot>,
}

impl ImportReport {
    /// The paths whose marks the import changed, or tried to change and may have changed in part
    /// ([`NotMarked::Partly`]): what shows marks reads theirs again.
    pub fn touched(&self) -> impl Iterator<Item = &str> {
        let partly = self.items.iter().filter_map(|(_, became)| match became {
            Became::NotMarked {
                at,
                why: NotMarked::Partly { .. },
            } => Some(at.as_str()),
            _ => None,
        });
        self.befores.iter().map(|(path, _)| path.as_str()).chain(partly)
    }
}

/// What became of one item of an import.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Became {
    /// Its marks came in.
    Marked,
    /// It moved since the source was written, and its marks came in where it is now.
    MarkedWhereItIs {
        /// The item's path now.
        now: String,
    },
    /// It kept its own comment, which isn't the source's (fill what is empty); the rest of the source's marks that it
    /// didn't have came in.
    KeptComment,
    /// It had these marks already.
    Already,
    /// It is on a drive or server that isn't connected: its marks wait on this PC.
    Waiting,
    /// It wasn't found: its marks wait on this PC.
    NotFound,
    /// Its marks couldn't be changed.
    NotMarked {
        /// Where they were to be changed: the item's path, or where it is now.
        at: String,
        /// Why not.
        why: NotMarked,
    },
}

/// Reads `source` and plans the import, finding each item (reading only: nothing is written, anywhere).
///
/// # Errors
///
/// When `source` can't be read, is too big to be a tag database, or isn't an export or an XYplorer file Glint reads, or
/// the task fails.
pub async fn import_plan(source: PathBuf, options: ImportOptions) -> Result<ImportPlan, PlanError> {
    spawn_blocking(move || {
        let history = real_history();
        let env = Env {
            cap: XY_MAX_BYTES,
            base_of: &xy_find::base_of,
            serial_root: &serial_root,
            history: &history,
        };
        plan(&source, options, &env)
    })
    .await?
}

/// What the plan asks of the world, so a test can say where XYplorer is, which drive has a serial and where the
/// index's history says a file went, and can make the size cap small.
struct Env<'a> {
    /// A source bigger than this is refused.
    cap: usize,
    /// XYplorer's own folder, from where its `tag.dat` is (storage 1 and 2, when the person gave none).
    base_of: &'a dyn Fn(&Path) -> Option<PathBuf>,
    /// The root (`D:\`) of the drive with this volume serial (storage 4).
    serial_root: &'a dyn Fn(u32) -> Option<String>,
    /// Where the index's history says the file that was at this path is now.
    history: &'a dyn Fn(&str) -> Option<String>,
}

/// A server that does not answer is given this long, once, however many items are on it.
const SERVER_WAIT: Duration = Duration::from_secs(2);

/// The most the history is asked about one folder after the broad question came back full (see [`real_history`]).
const HISTORY_FOLDERS: usize = 20;

/// XYplorer's own colors for its first seven labels, whatever the language: Red, Orange, Yellow, Green, Blue,
/// Purple, Grey (the places of `default_labels()`).
const XY_COLORS: [u32; 7] = [
    0x00FC_7268,
    0x00F6_AB46,
    0x00EF_DC4A,
    0x00B5_D74A,
    0x005D_A4FE,
    0x00E2_9CDC,
    0x00B5_B5B5,
];

/// The brightness (0 to 255, Rec. 709 weights) above which a color is too pale to tell a row by: a wash of it on
/// the white sheet looks like no label. XYplorer's own palest, Yellow `EFDC4A`, is 214; `DDF4FF` is 240.
const PALE: f64 = 225.0;

/// One item as read, before it is found: its path as written, what it brings (its label is the source's name
/// until the plan's labels are known), and which of the source's labels it has (an index into them).
struct Src {
    path: String,
    marks: Marks,
    label: Option<usize>,
}

/// One of the source's labels: its name, its color, its text's color, and whether XYplorer's own colors may name it.
type SrcLabel = (String, u32, u32, bool);

/// A color's brightness, 0 to 255.
fn luma(color: u32) -> f64 {
    let (r, g, b) = ((color >> 16) & 0xFF, (color >> 8) & 0xFF, color & 0xFF);
    0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b)
}

/// The color a new label gets: XYplorer's own (`back`), or its text's color where its own is too pale (see
/// [`PALE`]) and the text's is a color (neither pale nor nearly black: XYplorer's default text is black).
fn tone(back: u32, text: u32) -> u32 {
    if luma(back) > PALE && (40.0..=PALE).contains(&luma(text)) {
        text
    } else {
        back
    }
}

/// A name as compared: trimmed, lower case.
fn fold(name: &str) -> String {
    name.trim().to_lowercase()
}

/// What each of the source's labels (`name`, `back`, `text`, and whether XYplorer's own colors may name it) becomes
/// in Glint, in the source's order.
fn plan_labels(source: &[SrcLabel], options: &ImportOptions) -> Vec<LabelPlan> {
    let have = &options.have;
    let defaults = default_labels();
    let mut made: Vec<String> = Vec::new();
    let mut out: Vec<LabelPlan> = Vec::with_capacity(source.len());
    for (name, back, text, by_color) in source {
        let mut plan = LabelPlan {
            name: name.clone(),
            color: *back,
            to: String::new(),
            new: false,
            takes_name: false,
        };
        let pointed = options
            .labels
            .iter()
            .find(|(s, _)| !fold(s).is_empty() && fold(s) == fold(name));
        // A label of Glint's by this name, else a new one of this name while there is room, else a tag.
        let mut by_name = |plan: &mut LabelPlan, glint: &str| {
            if let Some((_, l)) = label_of(have, glint) {
                plan.to.clone_from(&l.name);
            } else if made.contains(&fold(glint)) {
                (plan.to, plan.new, plan.color) = (glint.trim().to_string(), true, tone(*back, *text));
            } else if have.len() + made.len() < MAX_LABELS && !fold(glint).is_empty() {
                made.push(fold(glint));
                (plan.to, plan.new, plan.color) = (glint.trim().to_string(), true, tone(*back, *text));
            }
        };
        if let Some((_, glint)) = pointed {
            by_name(&mut plan, glint);
        } else if let Some((_, l)) = label_of(have, name) {
            plan.to.clone_from(&l.name);
        } else if let Some((def, l)) = by_color
            .then(|| XY_COLORS.iter().position(|c| c == back))
            .flatten()
            .and_then(|k| defaults.get(k))
            .and_then(|def| label_of(have, &def.name).map(|(_, l)| (def, l)))
        {
            plan.takes_name = l.name == def.name && !fold(name).is_empty();
            plan.to.clone_from(&l.name);
        } else {
            by_name(&mut plan, name);
        }
        out.push(plan);
    }
    out
}

/// What `raw` could mean in a folder it must not leave: false for a path that names a drive or a server, starts
/// at a root, or goes up with `..`.
fn stays_inside(raw: &str) -> bool {
    !raw.contains(':') && !raw.starts_with(['\\', '/']) && !raw.split(['\\', '/']).any(|part| part == "..")
}

/// A path that names its own drive or server.
fn is_absolute(raw: &str) -> bool {
    matches!(raw.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic()) || raw.starts_with("\\\\")
}

/// `rel` below `base`, with each `..` going up one folder (and stopping at the root). Nothing is read. The answer is
/// text, as marks keep paths.
fn join_up(base: &Path, rel: &str) -> String {
    let mut out = base.to_path_buf();
    for part in rel.split(['\\', '/']) {
        match part {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            // A drive or a server would replace the base, and a folder can't be named like one.
            p if matches!(Path::new(p).components().next(), Some(std::path::Component::Prefix(_))) => {}
            p => out.push(p),
        }
    }
    into_text(out)
}

/// What the storage line makes of an item's path.
enum Made {
    /// The path, whole.
    Path(String),
    /// The drive it is on is not connected: the path as written.
    Away(String),
    /// Refused or not found, as written.
    Missing(String),
    /// Storage 1 or 2 and nothing says where XYplorer is.
    Unresolved(String),
}

/// What storage 1 to 4 need to make a path whole.
struct Ctx<'a> {
    storage: u32,
    /// The source's folder (storage 3).
    folder: Option<PathBuf>,
    /// XYplorer's own folder (storage 1 and 2).
    base: Option<PathBuf>,
    drives: Vec<char>,
    env: &'a Env<'a>,
}

/// An item's path made whole, as text, which marks keep. Reads only to tell which drive a `?:` path is on.
fn whole(raw: &str, c: &Ctx) -> Made {
    if raw.is_empty() || raw.len() > 32_000 || raw.contains('\0') {
        return Made::Missing(raw.to_string());
    }
    let strip = |s: &str| s.trim_start_matches(['\\', '/']).to_string();
    match c.storage {
        3 => match &c.folder {
            Some(folder) if stays_inside(raw) => Made::Path(into_text(folder.join(raw.replace('/', "\\")))),
            _ => Made::Missing(raw.to_string()),
        },
        4 => match raw.split_once(':') {
            Some((serial, rest)) if !serial.is_empty() && serial.len() <= 8 => {
                match u32::from_str_radix(serial, 16)
                    .ok()
                    .and_then(|s| (c.env.serial_root)(s))
                {
                    Some(root) => Made::Path(format!("{}\\{}", root.trim_end_matches(['\\', '/']), strip(rest))),
                    None if u32::from_str_radix(serial, 16).is_ok() => Made::Away(raw.to_string()),
                    None => Made::Missing(raw.to_string()),
                }
            }
            _ if is_absolute(raw) => Made::Path(raw.to_string()),
            _ => Made::Missing(raw.to_string()),
        },
        1 => match raw.strip_prefix("?:") {
            Some(rest) => {
                let rest = strip(rest);
                let drive = c
                    .base
                    .as_ref()
                    .and_then(|b| b.as_os_str().encode_wide().next())
                    .and_then(|unit| u8::try_from(unit).ok())
                    .filter(u8::is_ascii_alphabetic)
                    .map(char::from);
                if let Some(d) = drive {
                    return Made::Path(format!("{d}:\\{rest}"));
                }
                // Probing a drive with no disk in it must not raise Windows' "insert a disk" box.
                let _no_dialogs = NoDiskDialogs::on_this_thread();
                let there: Vec<&char> = c
                    .drives
                    .iter()
                    .filter(|d| std::fs::symlink_metadata(format!("{d}:\\{rest}")).is_ok())
                    .collect();
                match there.as_slice() {
                    [d] => Made::Path(format!("{d}:\\{rest}")),
                    _ => Made::Unresolved(raw.to_string()),
                }
            }
            None => Made::Path(raw.to_string()),
        },
        2 if is_absolute(raw) => Made::Path(raw.to_string()),
        2 => match &c.base {
            Some(base) => Made::Path(join_up(base, raw)),
            None => Made::Unresolved(raw.to_string()),
        },
        _ => Made::Path(raw.to_string()),
    }
}

/// The local drives' letters (fixed, removable, RAM): where a `?:` path is looked for.
fn local_drives() -> Vec<char> {
    DriveLetters::now()
        .iter()
        .filter(|letter| {
            let root = format!("{letter}:\\");
            matches!(
                drive_type(Path::new(&root)),
                DriveType::Removable | DriveType::Fixed | DriveType::RamDisk
            )
        })
        .collect()
}

/// The root (`D:\`) of the local drive whose volume serial number is `serial`. XYplorer's storage 4 names drives
/// by it.
fn serial_root(serial: u32) -> Option<String> {
    local_drives()
        .into_iter()
        .map(|letter| format!("{letter}:\\"))
        .find(|root| volume_serial(Path::new(root)).is_ok_and(|found| found == serial))
}

/// The drive or the server's share a path is on, as a root (`C:\`, `\\server\share\`); None for a path that is on
/// neither.
fn root_of(path: &str) -> Option<String> {
    let p = path.strip_prefix("\\\\?\\").unwrap_or(path);
    if let [letter, b':', ..] = p.as_bytes()
        && letter.is_ascii_alphabetic()
    {
        return Some(format!("{}:\\", char::from(letter.to_ascii_uppercase())));
    }
    let mut parts = p.strip_prefix("\\\\")?.split(['\\', '/']).filter(|s| !s.is_empty());
    let (server, share) = (parts.next()?, parts.next()?);
    Some(format!("\\\\{server}\\{share}\\"))
}

/// The most roots asked at once. A share whose server is down keeps its thread for as long as Windows waits for it,
/// so there are enough threads that such shares don't keep the other roots from being asked, and few enough that a
/// source naming thousands of roots starts no thread for each.
const ROOT_THREADS: usize = 64;

/// Which of `roots` answer (lower case): each is asked once, drives before shares, by at most [`ROOT_THREADS`]
/// threads that share them, and a root that has not answered within `wait` of the start is not there. The threads
/// that are still waiting are left to end by themselves.
fn roots_up(
    mut roots: Vec<String>,
    check: impl Fn(&str) -> bool + Send + Sync + 'static,
    wait: Duration,
) -> HashSet<String> {
    // A drive answers at once, where a share on a server that is down takes its thread with it: the drives go
    // first, so that no number of such shares leaves one unasked.
    roots.sort_by_key(|root| root.starts_with(r"\\"));
    let check = Arc::new(check);
    let roots = Arc::new(roots);
    let next = Arc::new(AtomicUsize::new(0));
    let (tx, rx) = mpsc::channel();
    let deadline = Instant::now() + wait;
    for _ in 0..roots.len().min(ROOT_THREADS) {
        let (tx, check, roots, next) = (tx.clone(), check.clone(), roots.clone(), next.clone());
        // A worker that can't start leaves its roots unasked, as a root that doesn't answer is.
        let _ = std::thread::Builder::new().name("marks-roots".into()).spawn(move || {
            loop {
                if Instant::now() >= deadline {
                    break;
                }
                let Some(root) = roots.get(next.fetch_add(1, Ordering::Relaxed)) else {
                    break;
                };
                let up = check(root);
                if tx.send((root.clone(), up)).is_err() {
                    break;
                }
            }
        });
    }
    drop(tx);
    let mut up = HashSet::new();
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(left) {
            Ok((root, true)) => {
                up.insert(root.to_lowercase());
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    up
}

/// Whether a root is there: no "no disk in the drive" box for an empty card reader.
fn root_answers(root: &str) -> bool {
    let _no_dialogs = NoDiskDialogs::on_this_thread();
    std::fs::metadata(root).is_ok()
}

/// Asks the index's history where files went: one request for everything of the last 30
/// days (10,000 events at most); only when that came back full, one more for the folder of each path it did not
/// answer, 20 folders at most. Nothing when the service is older than this app or does not answer.
///
/// An event's `now` is where its file is at present, found by the file's record and sequence number, not where that
/// one move took it: a file moved on since (A to B, then B to C) answers C for A.
fn real_history() -> impl Fn(&str) -> Option<String> {
    #[derive(Default)]
    struct Asked {
        known: Option<HashMap<String, String>>,
        full: bool,
        folders: HashSet<String>,
    }
    let state = std::sync::Mutex::new(Asked::default());
    move |old: &str| {
        use glint_index::proto::HistoryRequest;
        if !crate::find::service_is_current() {
            return None;
        }
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .and_then(|d| i64::try_from(d.as_millis()).ok())
            .unwrap_or(0);
        let ask = |query: &str, into: &mut HashMap<String, String>| -> Option<bool> {
            let request = HistoryRequest {
                query: query.to_string(),
                since: now_ms - 30 * 86_400_000,
                max: 10_000,
            };
            let answer = glint_index::client::history(&request).ok()?;
            // Newest first: the first event for a path says where it went last.
            for e in answer.events {
                if let Some(now) = e.now.filter(|n| *n != e.path) {
                    into.entry(e.path.to_lowercase()).or_insert(now);
                }
            }
            Some(answer.limited)
        };
        let mut s = state.lock().unwrap_or_else(PoisonError::into_inner);
        if s.known.is_none() {
            let mut known = HashMap::new();
            s.full = ask("", &mut known).unwrap_or(false);
            s.known = Some(known);
        }
        let key = old.to_lowercase();
        if let Some(now) = s.known.as_ref().and_then(|k| k.get(&key)) {
            return Some(now.clone());
        }
        let folder = key.rsplit_once('\\').map(|(f, _)| f.to_string())?;
        if !s.full || s.folders.len() >= HISTORY_FOLDERS || !s.folders.insert(folder.clone()) {
            return None;
        }
        let mut more = HashMap::new();
        ask(&folder, &mut more);
        let found = more.get(&key).cloned();
        if let Some(known) = s.known.as_mut() {
            known.extend(more);
        }
        found
    }
}

/// Whether a file's bytes are a Glint export (its first line is `{"glint-export":…`), with or without a UTF-8 mark.
fn is_glint_export(bytes: &[u8]) -> bool {
    bytes
        .strip_prefix(&[0xEF, 0xBB, 0xBF])
        .unwrap_or(bytes)
        .starts_with(b"{\"glint-export\"")
}

/// The source's labels, its items as written, and how its paths are written (an XYplorer file's version
/// and extras go into `plan`).
///
/// # Errors
///
/// When `bytes` isn't an export or an XYplorer file Glint reads.
fn read_source(
    bytes: &[u8],
    options: &ImportOptions,
    plan: &mut ImportPlan,
) -> Result<(Vec<SrcLabel>, Vec<Src>, u32), PlanError> {
    Ok(if is_glint_export(bytes) {
        let text = String::from_utf8_lossy(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)).into_owned();
        let export = read_export(&text)?;
        let labels = export
            .labels
            .iter()
            .map(|l| (l.name.clone(), l.color, l.color, false))
            .collect();
        let items = export
            .lines
            .iter()
            .map(|line| Src {
                path: line.name.clone(),
                marks: line.marks.clone(),
                label: line
                    .marks
                    .label
                    .as_deref()
                    .and_then(|n| label_of(&export.labels, n))
                    .map(|(i, _)| i),
            })
            .collect();
        (labels, items, 3)
    } else {
        let file = xyplorer::read(bytes)?;
        plan.version = file.version;
        plan.extras.clone_from(&file.extras);
        let labels = file
            .labels
            .iter()
            .map(|l| (l.name.clone(), l.back, l.text, true))
            .collect();
        let items = file
            .items
            .iter()
            .map(|i| Src {
                path: i.path.clone(),
                marks: xyplorer::marks_of(&file, i, options.extras),
                label: (i.label as usize).checked_sub(1).filter(|k| *k < file.labels.len()),
            })
            .collect();
        (labels, items, file.storage)
    })
}

/// Where each path is: here, where the index history says it moved to, away (its drive or server isn't up,
/// as `up` lists the roots that are), or missing.
fn locate(made: Vec<Made>, up: &HashSet<String>, env: &Env) -> Vec<(String, At)> {
    made.into_iter()
        .map(|m| match m {
            Made::Path(p) => match root_of(&p) {
                Some(r) if up.contains(&r.to_lowercase()) => {
                    if std::fs::symlink_metadata(&p).is_ok() {
                        return (p, At::Here);
                    }
                    let moved = (env.history)(&p).filter(|now| std::fs::symlink_metadata(now).is_ok());
                    match moved {
                        Some(now) => (p, At::Moved { now }),
                        None => (p, At::Missing),
                    }
                }
                Some(_) => (p, At::Away),
                None => (p, At::Missing),
            },
            Made::Away(p) => (p, At::Away),
            Made::Missing(p) | Made::Unresolved(p) => (p, At::Missing),
        })
        .collect()
}

/// Reads `source` and plans what importing it would do. Reads only.
///
/// # Errors
///
/// When `source` can't be read or is too big, or isn't an export or an XYplorer file Glint reads.
fn plan(source: &Path, options: ImportOptions, env: &Env) -> Result<ImportPlan, PlanError> {
    // Taken before the read, so a change made after it is newer than what following remembers of this plan.
    let changed = xy_find::modified_ms(source);
    let bytes = xy_find::read_shared(source, env.cap).map_err(PlanError::Unreadable)?;
    if bytes.len() > env.cap {
        return Err(PlanError::TooBig);
    }
    let mut plan = ImportPlan {
        // The window holds the plan, and its fields are text.
        source: into_text(source),
        changed,
        size: bytes.len() as u64,
        ..ImportPlan::default()
    };

    // 1. Read: the source's labels, its items as written, how its paths are written.
    let (labels, items, storage) = read_source(&bytes, &options, &mut plan)?;

    // 2. Labels.
    plan.labels = plan_labels(&labels, &options);

    // 3. Each path made whole.
    let base = (storage == 1 || storage == 2)
        .then(|| {
            let given = options
                .base
                .as_deref()
                .map(str::trim)
                .filter(|b| !b.is_empty())
                .map(PathBuf::from);
            given.or_else(|| (env.base_of)(source))
        })
        .flatten();
    let ctx = Ctx {
        storage,
        folder: source.parent().map(Path::to_path_buf),
        base,
        drives: local_drives(),
        env,
    };
    let made: Vec<Made> = items.iter().map(|i| whole(&i.path, &ctx)).collect();
    plan.needs_base = made.iter().any(|m| matches!(m, Made::Unresolved(_)));

    // 4. Where each is: the roots asked once, then one call an item.
    let mut roots: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for m in &made {
        if let Made::Path(p) = m
            && let Some(root) = root_of(p)
            && seen.insert(root.clone())
        {
            roots.push(root);
        }
    }
    let up = roots_up(roots, root_answers, SERVER_WAIT);
    let found = locate(made, &up, env);

    // 5. What each gets, and what it has now where it is.
    let here: Vec<String> = found
        .iter()
        .filter_map(|(p, at)| match at {
            At::Here => Some(p.clone()),
            At::Moved { now } => Some(now.clone()),
            _ => None,
        })
        .collect();
    // Read as a change would start from them: marks that can't be known aren't taken for none.
    let mut has = super::real(|w| super::read_known(&here, w)).into_iter();
    for (src, (path, at)) in items.into_iter().zip(found) {
        let mut marks = src.marks;
        marks.label = match src.label.and_then(|i| plan.labels.get(i)) {
            Some(l) if l.to.is_empty() => {
                if !l.name.trim().is_empty() {
                    marks.tags.push(l.name.clone());
                }
                None
            }
            Some(l) => Some(l.to.clone()),
            // An export's label that its first line does not list: Glint's by that name, else as written.
            None => marks
                .label
                .map(|n| label_of(&options.have, &n).map_or(n, |(_, l)| l.name.clone())),
        };
        let now_has = match matches!(at, At::Here | At::Moved { .. }).then(|| has.next()).flatten() {
            Some(Ok(marks)) if !marks.is_empty() => Has::Marks(marks),
            Some(Err(why)) => Has::Unknown(why),
            Some(Ok(_)) | None => Has::Nothing,
        };
        plan.items.push(Planned {
            path,
            at,
            gets: tidy(&marks),
            has: now_has,
        });
    }
    plan.options = options;
    Ok(plan)
}

/// [`import_plan`]'s work for another module's test: no index history, no XYplorer folder, no drive by serial.
///
/// # Errors
///
/// When `source` can't be read or planned (see `import_plan`).
#[cfg(test)]
pub(super) fn plan_here(source: &Path, options: ImportOptions) -> Result<ImportPlan, PlanError> {
    let env = Env {
        cap: XY_MAX_BYTES,
        base_of: &|_| None,
        serial_root: &|_| None,
        history: &|_| None,
    };
    plan(source, options, &env)
}

/// Applies `plan` in batches on background threads, saying how far it is.
///
/// # Errors
///
/// When the task fails.
pub async fn import_apply(plan: ImportPlan, progress: Channel<Progress>) -> Result<ImportReport, JoinError> {
    spawn_blocking(move || super::apply::apply(&plan, &progress)).await
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;
    use crate::marks::testing::{fixture, put};
    use glint_model::marks::Export;
    use glint_model::marks::lines::{Line, write_export};
    use proptest::prelude::*;
    use std::fmt::Write as _;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A folder of the test's own, empty.
    fn folder() -> PathBuf {
        // Process-wide, as tests run at once on threads of this process.
        static N: AtomicUsize = AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!(
            "glint-import-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::create_dir_all(&d);
        d
    }

    fn text(p: &Path) -> String {
        p.to_string_lossy().into_owned()
    }

    fn no_history(_: &str) -> Option<String> {
        None
    }

    /// The plan with no XYplorer known, no drive with a serial, and the history this test gives.
    ///
    /// # Errors
    ///
    /// When `source` can't be read or planned (see `plan`).
    fn plan_with(
        source: &Path,
        options: ImportOptions,
        cap: usize,
        history: &dyn Fn(&str) -> Option<String>,
    ) -> Result<ImportPlan, PlanError> {
        let env = Env {
            cap,
            base_of: &|_| None,
            serial_root: &|_| None,
            history,
        };
        plan(source, options, &env)
    }

    /// `plan_with` with the size cap of a real import and no history.
    ///
    /// # Errors
    ///
    /// When `source` can't be read or planned (see `plan`).
    fn plan_of(source: &Path, options: ImportOptions) -> Result<ImportPlan, PlanError> {
        plan_with(source, options, XY_MAX_BYTES, &no_history)
    }

    fn with_have(have: Vec<Label>) -> ImportOptions {
        ImportOptions {
            have,
            ..ImportOptions::default()
        }
    }

    fn defaults() -> ImportOptions {
        with_have(default_labels())
    }

    /// A version 5 file with these labels (name, color) and items (path, label, tags), storage 0.
    fn tag_file(dir: &Path, labels: &[(&str, u32)], items: &[(&str, u32, &str)]) -> PathBuf {
        let names: Vec<String> = labels.iter().map(|(n, c)| format!("{n}|000000|{c:06X}")).collect();
        let mut out = format!(
            "XYplorer File Tags v5\n\nLabels:\n{}\n\nExtra Tags:\n\nStorage: 0\n\nData:\n",
            names.join(";")
        );
        for (path, label, tags) in items {
            let _ = writeln!(out, "{path}|{label}|{tags}|");
        }
        put(dir, "tag.dat", out.as_bytes())
    }

    fn by_path<'a>(plan: &'a ImportPlan, end: &str) -> &'a Planned {
        plan.items.iter().find(|i| i.path.ends_with(end)).unwrap()
    }

    #[test]
    fn every_fixture_plans_and_storage_0_is_taken_as_written() {
        let dir = folder();
        for name in [
            "v5-storage0-bom-crlf.dat",
            "real-v5-zh.dat",
            "v3-storage0.dat",
            "v5-storage1-nobom-lf.dat",
            "v5-storage2.dat",
            "v5-storage4.dat",
            "XYplorerTag-storage3.dat",
        ] {
            let file = put(&dir, name, &fixture(name));
            assert!(plan_of(&file, defaults()).is_ok(), "{name}");
        }
        let p = plan_of(&dir.join("v5-storage0-bom-crlf.dat"), defaults()).unwrap();
        assert_eq!((p.version, p.items.len(), p.needs_base), (5, 7, false));
        assert_eq!(p.items[0].path, "C:\\ops\\bond0.conf");
        assert_eq!(p.extras.len(), 16);
        assert_eq!(plan_of(&dir.join("v3-storage0.dat"), defaults()).unwrap().version, 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn storage_3_joins_the_sources_folder_and_finds_both_files() {
        let dir = folder();
        let file = put(&dir, "XYplorerTag.dat", &fixture("XYplorerTag-storage3.dat"));
        put(&dir, "bond0.conf", b"x");
        put(&dir, "sub/notes.md", b"y");
        let p = plan_of(&file, defaults()).unwrap();
        assert_eq!(p.items.len(), 2);
        assert!(p.items.iter().all(|i| i.at == At::Here), "{:?}", p.items);
        assert_eq!(Path::new(&p.items[0].path), dir.join("bond0.conf"));
        assert_eq!(Path::new(&p.items[1].path), dir.join("sub").join("notes.md"));
        assert_eq!(p.changed, xy_find::modified_ms(&file));
        assert_eq!(p.size, std::fs::metadata(&file).unwrap().len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn storage_4_with_a_serial_no_drive_has_is_away_and_one_that_is_there_is_whole() {
        let dir = folder();
        let file = put(&dir, "t.dat", &fixture("v5-storage4.dat"));
        let p = plan_of(&file, defaults()).unwrap();
        assert!(p.items.iter().all(|i| i.at == At::Away), "{:?}", p.items);
        assert_eq!(p.items[0].path, "B2D60DFE:\\ops\\bond0.conf");
        let drive = text(&dir).chars().next().unwrap_or('C');
        let root = format!("{drive}:\\");
        let env = Env {
            cap: XY_MAX_BYTES,
            base_of: &|_| None,
            serial_root: &|s| (s == 0xB2D6_0DFE).then(|| root.clone()),
            history: &no_history,
        };
        let p = plan(&file, defaults(), &env).unwrap();
        assert_eq!(p.items[0].path, format!("{drive}:\\ops\\bond0.conf"));
        assert_eq!(p.items[1].at, At::Away);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn storage_1_and_2_with_no_base_ask_for_one_and_with_it_find_the_files() {
        let dir = folder();
        for name in ["v5-storage1-nobom-lf.dat", "v5-storage2.dat"] {
            let p = plan_of(&put(&dir, name, &fixture(name)), defaults()).unwrap();
            assert!(p.needs_base, "{name}");
            assert!(p.items.iter().all(|i| i.at == At::Missing), "{name}");
        }
        // Storage 2: relative to XYplorer's folder, \`..\` going up.
        let base = dir.join("a").join("b");
        put(&dir, "ops/bond0.conf", b"x");
        put(&dir, "a/data/notes.md", b"y");
        let options = ImportOptions {
            base: Some(text(&base)),
            ..defaults()
        };
        let p = plan_of(&dir.join("v5-storage2.dat"), options).unwrap();
        assert!(!p.needs_base);
        assert!(p.items.iter().all(|i| i.at == At::Here), "{:?}", p.items);
        assert_eq!(Path::new(&p.items[0].path), dir.join("ops").join("bond0.conf"));
        // Storage 1: XYplorer's drive.
        let drive = text(&dir).chars().next().unwrap_or('C');
        let options = ImportOptions {
            base: Some(text(&dir)),
            ..defaults()
        };
        let p = plan_of(&dir.join("v5-storage1-nobom-lf.dat"), options).unwrap();
        assert!(!p.needs_base);
        assert_eq!(p.items[0].path, format!("{drive}:\\ops\\bond0.conf"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_xyplorer_wrote_in_chinese_meets_the_default_labels_by_its_own_colors() {
        let dir = folder();
        let file = put(&dir, "tag.dat", &fixture("real-v5-zh.dat"));
        let p = plan_of(&file, defaults()).unwrap();
        let first_six: Vec<(&str, bool)> = p.labels[..6].iter().map(|l| (l.to.as_str(), l.takes_name)).collect();
        assert_eq!(
            first_six,
            [
                ("Red", true),
                ("Orange", true),
                ("Yellow", true),
                ("Green", true),
                ("Blue", true),
                ("Purple", true)
            ]
        );
        assert_eq!(
            (p.labels[0].name.as_str(), p.labels[0].new, p.labels[0].color),
            ("红色", false, 0x00FC_7268)
        );
        let sky = &p.labels[6];
        assert_eq!(
            (sky.name.as_str(), sky.to.as_str(), sky.new, sky.takes_name, sky.color),
            ("天蓝色", "天蓝色", true, false, 0x0009_69DA)
        );
        assert_eq!(by_path(&p, "$Recycle.Bin").gets.label.as_deref(), Some("Red"));
        assert_eq!(
            by_path(&p, "$Recycle.Bin").gets.comment.as_deref(),
            Some("comment1\nlala")
        );
        // Red renamed: its old name is in was, and the person's word stays.
        let mut have = default_labels();
        have[0] = Label {
            name: "Important".into(),
            color: have[0].color,
            was: vec!["Red".into()],
        };
        let p = plan_of(&file, with_have(have)).unwrap();
        assert_eq!((p.labels[0].to.as_str(), p.labels[0].takes_name), ("Important", false));
        assert_eq!(by_path(&p, "$Recycle.Bin").gets.label.as_deref(), Some("Important"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn labels_go_by_name_in_any_case_with_grey_for_gray_and_old_names() {
        let dir = folder();
        let file = tag_file(
            &dir,
            &[("Grey", 0x0012_3456), ("rEd", 0x0065_4321), ("Mine", 0x0011_1111)],
            &[("C:\\a", 1, ""), ("C:\\b", 2, ""), ("C:\\c", 3, "")],
        );
        let p = plan_of(&file, defaults()).unwrap();
        assert_eq!(
            (p.labels[0].to.as_str(), p.labels[0].new, p.labels[0].takes_name),
            ("Gray", false, false)
        );
        assert_eq!(p.labels[1].to, "Red");
        assert_eq!(
            (p.labels[2].to.as_str(), p.labels[2].new, p.labels[2].color),
            ("Mine", true, 0x0011_1111)
        );
        let mut have = default_labels();
        have[0] = Label {
            name: "Important".into(),
            color: 0x00ef_4444,
            was: vec!["Red".into()],
        };
        let p = plan_of(&file, with_have(have.clone())).unwrap();
        assert_eq!(p.labels[1].to, "Important");
        // A pointing by the person wins over the name.
        let options = ImportOptions {
            labels: vec![("rEd".into(), "Blue".into()), ("Mine".into(), "Orange".into())],
            ..with_have(have)
        };
        let p = plan_of(&file, options).unwrap();
        assert_eq!((p.labels[1].to.as_str(), p.labels[1].new), ("Blue", false));
        assert_eq!((p.labels[2].to.as_str(), p.labels[2].new), ("Orange", false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_label_pointed_at_none_becomes_a_tag_and_so_does_one_past_32() {
        let dir = folder();
        let file = tag_file(&dir, &[("Mine", 0x0011_1111)], &[("C:\\a", 1, "x")]);
        let options = ImportOptions {
            labels: vec![("Mine".into(), String::new())],
            ..defaults()
        };
        let p = plan_of(&file, options).unwrap();
        assert_eq!((p.labels[0].to.as_str(), p.labels[0].new), ("", false));
        assert_eq!(
            (p.items[0].gets.label.clone(), p.items[0].gets.tags.clone()),
            (None, vec!["x".to_string(), "Mine".to_string()])
        );
        let full: Vec<Label> = (0..32)
            .map(|i| Label {
                name: format!("L{i}"),
                color: 0x0080_8080,
                was: Vec::new(),
            })
            .collect();
        let p = plan_of(&file, with_have(full)).unwrap();
        assert_eq!((p.labels[0].to.as_str(), p.labels[0].new), ("", false));
        assert_eq!(p.items[0].gets.tags, ["x", "Mine"]);
        let some: Vec<Label> = (0..31)
            .map(|i| Label {
                name: format!("L{i}"),
                color: 0x0080_8080,
                was: Vec::new(),
            })
            .collect();
        let two = tag_file(&dir, &[("One", 0x0011_1111), ("Two", 0x0022_2222)], &[("C:\\a", 2, "")]);
        let p = plan_of(&two, with_have(some)).unwrap();
        assert_eq!(
            (p.labels[0].new, p.labels[1].new, p.labels[1].to.as_str()),
            (true, false, "")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_pale_color_is_told_by_its_text_and_yellow_is_not_pale() {
        assert_eq!(tone(0x00DD_F4FF, 0x0009_69DA), 0x0009_69DA);
        assert_eq!(tone(0x00DD_F4FF, 0x0000_0000), 0x00DD_F4FF);
        assert_eq!(tone(0x00DD_F4FF, 0x00FF_FFFF), 0x00DD_F4FF);
        assert_eq!(tone(0x00EF_DC4A, 0x0009_69DA), 0x00EF_DC4A);
        assert_eq!(tone(0x00FC_7268, 0x0000_0000), 0x00FC_7268);
    }

    #[test]
    fn what_is_there_is_here_with_what_it_has_what_moved_is_found_and_the_rest_is_missing() {
        let dir = folder();
        let a = put(&dir, "a.txt", b"x");
        put(&dir, "new/b.txt", b"y");
        let (old_b, gone) = (text(&dir.join("old").join("b.txt")), text(&dir.join("nowhere.txt")));
        let file = tag_file(
            &dir,
            &[("Red", 0x00FC_7268)],
            &[
                (&text(&a), 1, "t"),
                (&old_b, 0, "m"),
                (&gone, 0, "n"),
                ("Z:\\no\\drive.txt", 0, "d"),
            ],
        );
        crate::host::async_runtime::block_on(super::super::marks_set(
            vec![text(&a)],
            glint_model::marks::Change::Label(Some("Blue".into())),
        ))
        .unwrap();
        let new_b = text(&dir.join("new").join("b.txt"));
        let history = |p: &str| {
            (p == old_b)
                .then(|| new_b.clone())
                .or_else(|| (p == gone).then(|| text(&dir.join("still-nowhere"))))
        };
        let p = plan_with(&file, defaults(), XY_MAX_BYTES, &history).unwrap();
        assert_eq!(p.items[0].at, At::Here);
        assert!(
            matches!(&p.items[0].has, Has::Marks(m) if m.label.as_deref() == Some("Blue")),
            "{:?}",
            p.items[0].has
        );
        assert_eq!(p.items[1].at, At::Moved { now: new_b });
        assert_eq!(p.items[1].path, old_b);
        assert_eq!(p.items[1].has, Has::Nothing);
        assert_eq!(p.items[2].at, At::Missing);
        assert_eq!(p.items[2].has, Has::Nothing);
        let zed = text(&dir).starts_with(['Z', 'z']);
        assert_eq!(p.items[3].at, if zed { At::Missing } else { At::Away });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An item whose folder keeps a `.glint-marks` that can't be read has marks that aren't known, and the plan says so
    /// apart from an item that has none. It was planned as having none, as if the import would fill it.
    #[test]
    fn an_item_behind_a_marks_file_that_cannot_be_read_has_marks_not_known() {
        let dir = folder();
        let (a, b) = (put(&dir, "a.txt", b"x"), put(&dir, "held/b.txt", b"y"));
        let side = put(
            &dir,
            "held/.glint-marks",
            b"{\"glint-marks\":1}\n{\"name\":\"b.txt\",\"label\":\"Red\"}\n",
        );
        let file = tag_file(&dir, &[("Red", 0x00FC_7268)], &[(&text(&a), 1, ""), (&text(&b), 1, "")]);
        // Everyone (S-1-1-0) may delete it but not read it, as on a share where another account wrote it.
        crate::testing::icacls(&side, &["/deny", "*S-1-1-0:(RD)"]);
        let p = plan_of(&file, defaults());
        crate::testing::icacls(&side, &["/remove:d", "*S-1-1-0"]);
        let p = p.unwrap();
        assert_eq!(by_path(&p, "a.txt").has, Has::Nothing);
        let unknown = &by_path(&p, "b.txt").has;
        assert!(matches!(unknown, Has::Unknown(NotMarked::Beside { .. })), "{unknown:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_path_that_leaves_the_folder_is_missing_and_nothing_outside_is_looked_at() {
        let dir = folder();
        put(&dir, "x", b"outside");
        put(&dir, "src/inside.txt", b"in");
        let body = "XYplorer File Tags v5\n\nLabels:\nRed|000000|FC7268\n\nExtra Tags:\n\nStorage: 3\n\nData:\n..\\x|1||\nsub\\..\\..\\x|1||\n\\x|1||\nC:\\Windows|1||\ninside.txt|1||\n";
        let file = put(&dir, "src/t.dat", body.as_bytes());
        let looked = std::cell::RefCell::new(Vec::new());
        let history = |p: &str| {
            looked.borrow_mut().push(p.to_string());
            None
        };
        let p = plan_with(&file, defaults(), XY_MAX_BYTES, &history).unwrap();
        let ats: Vec<&At> = p.items.iter().map(|i| &i.at).collect();
        assert_eq!(ats, [&At::Missing, &At::Missing, &At::Missing, &At::Missing, &At::Here]);
        assert_eq!(p.items[0].path, "..\\x");
        assert!(looked.borrow().is_empty(), "{:?}", looked.borrow());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_glint_export_plans_as_version_0_with_its_labels_and_its_paths_under_its_folder() {
        let dir = folder();
        put(&dir, "a.txt", b"x");
        put(&dir, "sub/b.txt", b"y");
        let line = |name: &str, label: &str, tag: &str| Line {
            name: name.into(),
            marks: Marks {
                label: Some(label.into()),
                tags: vec![tag.into()],
                comment: None,
            },
            ..Line::default()
        };
        let export = Export {
            labels: vec![
                Label {
                    name: "Red".into(),
                    color: 0x00ff_0000,
                    was: Vec::new(),
                },
                Label {
                    name: "Mine".into(),
                    color: 0x0011_2233,
                    was: Vec::new(),
                },
            ],
            lines: vec![
                line("a.txt", "Mine", "one"),
                line("sub\\b.txt", "red", "two"),
                line("c.txt", "Unlisted", "three"),
            ],
        };
        let file = put(&dir, "all.glint-marks", write_export(&export).as_bytes());
        let p = plan_of(&file, defaults()).unwrap();
        assert_eq!((p.version, p.labels.len()), (0, 2));
        assert_eq!((p.labels[0].to.as_str(), p.labels[0].new), ("Red", false));
        assert_eq!(
            (p.labels[1].to.as_str(), p.labels[1].new, p.labels[1].color),
            ("Mine", true, 0x0011_2233)
        );
        // An export's lines are in name order.
        assert_eq!(Path::new(&p.items[0].path), dir.join("a.txt"));
        assert_eq!(
            (p.items[0].at.clone(), p.items[0].gets.label.as_deref()),
            (At::Here, Some("Mine"))
        );
        assert_eq!(
            (p.items[1].at.clone(), p.items[1].gets.label.as_deref()),
            (At::Missing, Some("Unlisted"))
        );
        assert_eq!(
            (p.items[2].at.clone(), p.items[2].gets.label.as_deref()),
            (At::Here, Some("Red"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extra_columns_come_in_only_when_asked_for() {
        let dir = folder();
        let file = put(&dir, "t.dat", &fixture("v5-storage0-bom-crlf.dat"));
        let p = plan_of(
            &file,
            ImportOptions {
                extras: true,
                ..defaults()
            },
        )
        .unwrap();
        let review = by_path(&p, "review.docx");
        assert_eq!(review.gets.tags, ["Status: In review", "Stars: 4", "Reviewed"]);
        assert_eq!(review.gets.comment.as_deref(), Some("Due: 2026-11-30"));
        assert_eq!(review.gets.label.as_deref(), Some("Blue"));
        let p = plan_of(&file, defaults()).unwrap();
        let review = by_path(&p, "review.docx");
        assert_eq!((review.gets.tags.len(), review.gets.comment.clone()), (0, None));
        assert_eq!(by_path(&p, "past.txt").gets.label, None);
        assert_eq!(by_path(&p, "archive").gets.label.as_deref(), Some("Gray"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn damaged_files_do_not_panic() {
        let dir = folder();
        let head = "XYplorer File Tags v5\n\nLabels:\nRed|000000|FC7268\n\nExtra Tags:\n\nStorage: 0\n\nData:\n";
        let bars = "|".repeat(1000);
        let cases: Vec<(&str, Vec<u8>)> = vec![
            ("empty", Vec::new()),
            ("one byte", vec![b'X']),
            ("cut line", format!("{head}C:\\a|1|t|c\nC:\\b|9").into_bytes()),
            ("bars", format!("{head}{bars}\nC:\\a|1{bars}\n").into_bytes()),
            (
                "huge label number",
                format!("{head}C:\\a|4294967295|t|c\nC:\\b|99999999999999999999|t|c\n").into_bytes(),
            ),
            ("nul in a path", format!("{head}C:\\a\0b|1||\n").into_bytes()),
            (
                "long path",
                format!("{head}C:\\{}|1||\n", "a".repeat(100_000)).into_bytes(),
            ),
            ("garbage", (0..=255u8).cycle().take(5000).collect()),
        ];
        for (what, bytes) in cases {
            let file = put(&dir, "d.dat", &bytes);
            let r = plan_of(&file, defaults());
            match what {
                "empty" | "one byte" | "garbage" => assert!(r.is_err(), "{what}"),
                "cut line" => assert_eq!(r.unwrap().items.len(), 2),
                "huge label number" => assert!(r.unwrap().items.iter().all(|i| i.gets.label.is_none())),
                "nul in a path" | "long path" => assert_eq!(r.unwrap().items[0].at, At::Missing),
                _ => assert!(r.is_ok(), "{what}"),
            }
        }
        // Over the cap: refused with words, and read no further than one byte past it.
        let big = put(&dir, "big.dat", &[b'x'; 5000]);
        let e = plan_with(&big, defaults(), 1000, &no_history).unwrap_err();
        assert_eq!(
            e.to_string(),
            "This file is too big to be a tag database (64 MB at most)"
        );
        let missing = plan_of(&dir.join("missing.dat"), defaults());
        assert!(matches!(missing, Err(PlanError::Unreadable(_))), "{missing:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_root_that_does_not_answer_is_given_the_wait_once_and_the_others_are_not_held_up() {
        let check = |root: &str| {
            if root.starts_with("\\\\slow") {
                std::thread::sleep(Duration::from_secs(3));
            }
            !root.starts_with("\\\\down")
        };
        let roots: Vec<String> = ["C:\\", "\\\\slow\\share\\", "\\\\down\\share\\", "D:\\"]
            .map(String::from)
            .to_vec();
        let started = Instant::now();
        let up = roots_up(roots, check, Duration::from_millis(300));
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
        assert_eq!(up, HashSet::from(["c:\\".to_string(), "d:\\".to_string()]));
    }

    /// A share whose server is down keeps its thread for as long as Windows waits for it. A drive named after more
    /// such shares than a few threads carry is still asked, and so is a share that answers.
    #[test]
    fn roots_that_never_answer_do_not_keep_the_others_from_being_asked() {
        let (release, held) = mpsc::channel::<()>();
        let held = std::sync::Mutex::new(held);
        let check = move |root: &str| {
            if root.starts_with("\\\\down") {
                // Until the test lets go: the wait is over long before.
                let _ = held.lock().unwrap_or_else(PoisonError::into_inner).recv();
                return false;
            }
            true
        };
        let mut roots: Vec<String> = (0..40).map(|i| format!("\\\\down{i}\\share\\")).collect();
        roots.extend(["C:\\".to_string(), "\\\\up\\share\\".to_string()]);
        let up = roots_up(roots, check, Duration::from_millis(300));
        drop(release);
        assert_eq!(up, HashSet::from(["c:\\".to_string(), "\\\\up\\share\\".to_string()]));
    }

    /// A source naming thousands of servers plans with a bounded number of threads. A thread's id is never reused, so
    /// the set of the threads the checks ran on is how many there were.
    #[test]
    fn thousands_of_roots_are_asked_by_a_bounded_number_of_threads() {
        let roots: Vec<String> = (0..2048).map(|i| format!("\\\\server{i}\\share\\")).collect();
        let seen = Arc::new(std::sync::Mutex::new(HashSet::new()));
        let check = {
            let seen = Arc::clone(&seen);
            move |_: &str| {
                seen.lock().unwrap().insert(std::thread::current().id());
                true
            }
        };
        let count = roots.len();
        let up = roots_up(roots, check, SERVER_WAIT);
        assert_eq!(up.len(), count);
        let asked = seen.lock().unwrap().len();
        assert!(asked <= ROOT_THREADS, "{asked} threads");
    }

    #[test]
    fn a_path_names_its_drive_or_its_servers_share() {
        assert_eq!(root_of("c:\\a\\b").as_deref(), Some("C:\\"));
        assert_eq!(root_of("\\\\?\\D:\\x").as_deref(), Some("D:\\"));
        assert_eq!(
            root_of("\\\\nas\\media\\films\\a.mkv").as_deref(),
            Some("\\\\nas\\media\\")
        );
        for no in ["relative\\x", "\\\\nas", "", "C", "..\\x"] {
            assert_eq!(root_of(no), None, "{no:?}");
        }
    }

    /// 10,000 lines over 10,000 small files: what reading and finding cost. Prints the milliseconds.
    #[test]
    #[ignore = "a timing, run by hand"]
    fn ten_thousand_lines_over_ten_thousand_files_cost() {
        let dir = folder();
        let mut body = String::from(
            "XYplorer File Tags v5\r\n\r\nLabels:\r\nRed|000000|FC7268;Blue|000000|5DA4FE\r\n\r\nExtra Tags:\r\n\r\nStorage: 0\r\n\r\nData:\r\n",
        );
        for i in 0..10_000 {
            let path = dir.join("files").join(format!("f{i}.txt"));
            put(&dir, &format!("files/f{i}.txt"), b"x");
            let _ = write!(
                body,
                "{}|{}|tag{}, shared|comment {i}\r\n",
                text(&path),
                1 + i % 2,
                i % 7
            );
        }
        let bytes: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain(body.encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        let file = put(&dir, "tag.dat", &bytes);
        let started = Instant::now();
        let read = xyplorer::read(&std::fs::read(&file).unwrap()).unwrap();
        let reading = started.elapsed().as_secs_f64() * 1000.0;
        let started = Instant::now();
        let p = plan_of(&file, defaults()).unwrap();
        let planning = started.elapsed().as_secs_f64() * 1000.0;
        println!(
            "{} lines: reading {reading:.1} ms; the whole plan (reading, finding each, what each has) {planning:.1} ms",
            read.items.len()
        );
        assert_eq!(p.items.iter().filter(|i| i.at == At::Here).count(), 10_000);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Text as a `tag.dat` may give a path: separators, drives, servers, ways up, `?:`, a volume serial and its colon,
    /// a NUL, and letters of one to four bytes.
    fn any_raw_path() -> impl Strategy<Value = String> {
        const PIECES: &[&str] = &[
            r"\",
            "/",
            ":",
            "?:",
            "..",
            ".",
            r"C:\",
            "d:",
            r"\\",
            r"\\?\",
            r"\\server\share\",
            "1A2B3C4D:",
            "公司",
            "😀",
            "é",
            " ",
            "\0",
        ];
        let piece = prop_oneof![
            3 => "[a-zA-Z0-9]{1,3}",
            4 => prop::sample::select(PIECES).prop_map(str::to_string),
        ];
        prop::collection::vec(piece, 0..10).prop_map(|pieces| pieces.concat())
    }

    /// A folder on a drive, as XYplorer's own folder or a source's folder is.
    fn any_folder() -> impl Strategy<Value = PathBuf> {
        ("[A-Z]", prop::collection::vec("[a-z公😀]{1,6}", 0..4)).prop_map(|(letter, names)| {
            let mut folder = PathBuf::from(format!(r"{letter}:\"));
            folder.extend(names);
            folder
        })
    }

    proptest! {
        #[test]
        fn any_text_is_made_a_whole_path_or_kept_as_written(
            raw in any_raw_path(),
            storage in 0u32..6,
            folder in prop::option::of(any_folder()),
            base in prop::option::of(any_folder()),
        ) {
            // No drives to look on, and a drive for every other serial: nothing is read.
            let env = Env {
                cap: XY_MAX_BYTES,
                base_of: &|_| None,
                serial_root: &|serial| (serial % 2 == 0).then(|| r"E:\".to_string()),
                history: &no_history,
            };
            let c = Ctx { storage, folder: folder.clone(), base, drives: Vec::new(), env: &env };
            match whole(&raw, &c) {
                Made::Path(path) => {
                    prop_assert!(!path.is_empty());
                    // A path in the source's folder stays in it.
                    if storage == 3 {
                        prop_assert!(folder.is_some_and(|f| Path::new(&path).starts_with(f)), "{}", path);
                    }
                }
                Made::Away(text) | Made::Missing(text) | Made::Unresolved(text) => prop_assert_eq!(text, raw),
            }
        }

        #[test]
        fn a_path_joined_up_from_a_folder_stays_on_its_drive(base in any_folder(), rel in any_raw_path()) {
            let root: PathBuf = base.components().take(2).collect();
            let joined = join_up(&base, &rel);
            prop_assert!(Path::new(&joined).starts_with(&root), "{} from {:?}", joined, rel);
        }

        #[test]
        fn a_root_is_a_drive_or_a_share(path in any_raw_path()) {
            if let Some(root) = root_of(&path) {
                let drive = matches!(root.as_bytes(), [letter, b':', b'\\'] if letter.is_ascii_uppercase());
                let share = root
                    .strip_prefix(r"\\")
                    .and_then(|rest| rest.strip_suffix('\\'))
                    .and_then(|rest| rest.split_once('\\'))
                    .is_some_and(|(server, share)| {
                        let good = |part: &str| !part.is_empty() && !part.contains(['\\', '/']);
                        good(server) && good(share)
                    });
                prop_assert!(drive || share, "{}", root);
            }
        }

        #[test]
        fn a_path_on_a_drive_or_a_share_has_its_root(
            letter in "[a-zA-Z]",
            server in "[a-z0-9]{1,8}",
            share in r"[a-z0-9]{1,8}\$?",
            rest in any_raw_path(),
        ) {
            let drive = Some(format!(r"{}:\", letter.to_ascii_uppercase()));
            prop_assert_eq!(&root_of(&format!("{letter}:{rest}")), &drive);
            prop_assert_eq!(&root_of(&format!(r"\\?\{letter}:{rest}")), &drive);
            prop_assert_eq!(root_of(&format!(r"\\{server}\{share}\{rest}")), Some(format!(r"\\{server}\{share}\")));
        }
    }

    #[test]
    fn joining_up_past_the_root_never_leaves_the_drive() {
        // A part that names a drive would replace the base, as `PathBuf::push` does.
        assert_eq!(join_up(Path::new(r"A:\folder"), r"..\..\..\C:\x"), r"A:\x");
        assert_eq!(join_up(Path::new(r"A:\"), r"C:\"), r"A:\");
    }
}
