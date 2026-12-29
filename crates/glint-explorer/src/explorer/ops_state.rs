//! What the file operations keep in the [`Explorer`](super::Explorer): the items cut to the clipboard, Undo's and
//! Redo's steps, the slow work that is running, the copy queue's jobs as last seen and the New menu's kinds.

use super::ops_types::{NewKind, Working};
use super::rest::Hand;
use super::undo_types::{UndoAction, UndoId, UndoWhat};
use glint_core::fsx::Fingerprint;
use glint_model::location::Moves;
use gpui_kit::Task;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

/// How many steps Undo keeps. Redo has no more: each of its steps was one of Undo's.
pub(super) const UNDO_MOST: usize = 50;

/// One step Ctrl+Z can take back, or one it took back that Ctrl+Y can do again.
pub(super) struct UndoStep {
    pub id: UndoId,
    pub what: UndoWhat,
    /// When it was done, in Unix milliseconds.
    pub at: i64,
    /// What takes it back, or does it again.
    pub action: UndoAction,
    /// The items that doing the step again moves, renames, recycles or marks, each as the undo left it. Empty for a
    /// step to take back.
    pub left: Vec<Left>,
    /// How often it failed, with nothing done.
    pub failed: u8,
}

/// An item's path, and what was there then.
pub(super) type Left = (PathBuf, Option<Fingerprint>);

/// Slow work in progress, whose toast shows once it has run for half a second.
pub(super) struct BusyWork {
    /// What its toast says. None for work that has no toast.
    pub what: Option<Working>,
    pub shown: bool,
    /// Waits out the half second; dropped (cancelled) when the work ends. None for work that has no toast.
    pub _timer: Option<Task<()>>,
}

/// The state of the file operations part.
pub(super) struct OpsState {
    /// Paths cut to the clipboard here, shown dimmed until pasted (`cut`).
    pub cut: Arc<HashSet<PathBuf>>,
    pub undo: Vec<UndoStep>,
    /// How many changes the person has made. The step of one has that number as its id.
    pub undo_seq: u64,
    /// The steps taken back, the last one last. A new change of the person's clears them.
    pub redo: Vec<UndoStep>,
    /// Where what is known of folders goes back to when a step is taken back that made each one with another
    /// (`Explorer::follow_merged`): the step's action tells only what was in them.
    pub merged: HashMap<UndoId, Moves>,
    /// Closes when the undo or redo pressed last is over. The next one waits for it.
    pub undo_turn: Option<async_channel::Receiver<()>>,
    pub busy: HashMap<u64, BusyWork>,
    pub busy_seq: u64,
    /// The items on their way into a new folder, which the same key pressed again leaves alone.
    pub gathering: HashSet<PathBuf>,
    /// The copy queue's jobs by id as last told, and whether each had finished: a job that goes from running to
    /// finished is a copy or move that is done.
    pub queue_seen: HashMap<u64, bool>,
    /// The New menu's kinds as last read.
    pub new_kinds: Arc<[NewKind]>,
    /// What the basket holds (explorer/basket.rs): paths from any folder, gathered to be moved, copied, zipped or
    /// renamed together. Empty means nothing is kept and nothing runs.
    pub basket: Vec<String>,
    /// When they were last asked for: they are read again after 30 s (an app installed since shows up).
    pub kinds_asked: Option<Instant>,
    pub kinds_loading: bool,
    /// The names changed by hand one after the other, and what Do the rest offers for them (explorer/rest.rs).
    pub hand: Hand,
}

impl OpsState {
    pub(super) fn new() -> Self {
        OpsState {
            cut: Arc::new(HashSet::new()),
            undo: Vec::new(),
            undo_seq: 0,
            redo: Vec::new(),
            merged: HashMap::new(),
            undo_turn: None,
            busy: HashMap::new(),
            busy_seq: 0,
            gathering: HashSet::new(),
            queue_seen: HashMap::new(),
            new_kinds: Arc::from(Vec::new()),
            basket: Vec::new(),
            kinds_asked: None,
            kinds_loading: false,
            hand: Hand::default(),
        }
    }
}
