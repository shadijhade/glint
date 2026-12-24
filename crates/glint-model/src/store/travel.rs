//! Paths that travel. A portable Glint's folder goes from PC to PC with all it saved, and the paths in there would point
//! nowhere on the next: a stick that is `E:` on one is `F:` on another, and the person's own folder has another name. So a
//! portable copy writes a path from what both PCs have, with a mark in place of its start:
//!
//! - `<glint>\npp\npp.exe`, in the program's folder
//! - `<drive>\Projects`, on the program's drive
//! - `<home>\Documents`, in the person's own folder
//!
//! No path starts with `<`, as no name on Windows can hold one. A text that starts like a mark without being one gets
//! `<>` in front. A key that is a path in lower case ([`Location::lower_key`]) has a mark of its own, such as
//! `<drive:lower>\projects`.
//!
//! What the marks stood for is saved beside the state ([`Anchors`]), and a state saved without it has none. Where the
//! state is read, a mark stands for what that PC has. The drive's does only while it is the same drive, or a new one in
//! place of a stick: a folder copied from a PC's disk to a stick would otherwise take the disk's paths along. A run that
//! can't tell its drive, as one started by a share's name, leaves those paths as they were.
//!
//! A path without a mark belongs to one PC, and it stays as it is on every other. The stick can have its letter there:
//! `D:\Work` of the PC at home isn't on the stick that is `D:` at work. [`Travel`] knows such paths as long as they are in
//! the same part of the state. When the stick has a `Work` too, the two are one path at work, where it leads to the
//! stick's, and it is saved as that one.
//!
//! [`Location::lower_key`]: crate::location::Location::lower_key

use super::{AppState, PERSIST_VERSION};
use crate::location::{Moves, StandIns};
use crate::path_json;
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;

/// What stands in front of a text that starts like a mark, or with this.
const LITERAL: &str = "<>";

/// What can stand before a path in the saved state: the start of a tab's scroll key, and that of a path Windows takes as
/// it is spelled.
const BEFORE: [&str; 2] = ["dir:", r"\\?\"];

/// The part of the state with the connections to shares. An address is the same on every PC, also that of the share the
/// program is on.
const CONNECTIONS: &str = "remotes";

/// The part of the state with the pinned folders, and those with the pinned files and what is said of either.
const PINS: &str = "pinned";
const OF_PINS: [&str; 3] = ["pinNames", "quickPins", "pinnedFiles"];

/// The part of the state with the folders' own views, by the folders' paths in lower case.
const VIEWS: &str = "folderViews";

/// The parts that stay as they are when a folder has another path: the settings, and the plugins that may run, by name.
const STAYING: [&str; 2] = ["settings", "allowedPlugins"];

/// What a path can be written from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Anchor {
    /// The program's folder.
    Glint,
    /// The person's own folder, such as `C:\Users\alice`.
    Home,
    /// The program's drive.
    Drive,
}

impl Anchor {
    /// Of two that are the same folder, the later one is taken: a program in the top folder of a stick doesn't make the
    /// stick's paths its own.
    const ALL: [Self; 3] = [Self::Glint, Self::Home, Self::Drive];

    /// The mark in a path that starts with the anchor as it is spelled, and in one that has it in lower case.
    fn marks(self) -> [&'static str; 2] {
        match self {
            Self::Glint => ["<glint>", "<glint:lower>"],
            Self::Home => ["<home>", "<home:lower>"],
            Self::Drive => ["<drive>", "<drive:lower>"],
        }
    }
}

/// The start of a path: a folder without a closing separator, or a drive such as `E:`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Base {
    text: String,
    lower: String,
}

impl Base {
    /// `folder` as the paths in it are spelled. None for a text that names no folder.
    fn new(folder: &str) -> Option<Self> {
        let folder = match folder.strip_prefix(r"\\?\UNC\") {
            Some(share) => format!(r"\\{share}"),
            None => folder.strip_prefix(r"\\?\").unwrap_or(folder).to_owned(),
        };
        let folder = folder.trim_end_matches(is_separator);
        let text = match letter(folder) {
            Some(letter) => folder.replacen(letter, &letter.to_uppercase(), 1),
            None => folder.to_owned(),
        };
        let lower = text.to_lowercase();
        (!text.is_empty()).then_some(Self { text, lower })
    }

    /// The base in the spelling that the mark at `spelling` in [`Anchor::marks`] says.
    fn spelled(&self, spelling: usize) -> &str {
        if spelling == 0 { &self.text } else { &self.lower }
    }

    /// What follows the base in `path`, with the spelling the base has there. None when the path isn't in it. Where both
    /// spellings are the same it is the lower one, which every key has that needs it.
    fn tail_of<'a>(&self, path: &'a str) -> Option<(usize, &'a str)> {
        [1, 0].into_iter().find_map(|spelling| {
            let tail = path.strip_prefix(self.spelled(spelling))?;
            ends_name(tail).then_some((spelling, tail))
        })
    }
}

fn is_separator(c: char) -> bool {
    matches!(c, '\\' | '/')
}

/// Whether a name can't go on with `tail`. The colon is of a scroll key, which ends in the way the folder is shown.
fn ends_name(tail: &str) -> bool {
    tail.is_empty() || tail.starts_with(|c| is_separator(c) || c == ':')
}

/// The drive's letter in a path such as `E:\Apps`, as text.
fn letter(path: &str) -> Option<&str> {
    let (letter, rest) = path.split_once(':')?;
    let is_letter = matches!(letter.as_bytes(), [byte] if byte.is_ascii_alphabetic());
    (is_letter && (rest.is_empty() || rest.starts_with(is_separator))).then_some(letter)
}

/// What tells a drive from another one that has its letter on another PC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    /// The volume's serial number, or the share the letter is mapped to.
    pub id: String,
    /// Whether it is a stick or a card. A new one with the letter it had stands in its place.
    pub removable: bool,
}

/// What the paths in a portable copy's saved state are written from, as one PC has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Anchors {
    glint: Option<Base>,
    home: Option<Base>,
    /// The drive `glint` is on.
    drive: Option<(Base, Volume)>,
}

impl Anchors {
    /// The anchors of a PC that has the program in the folder `glint`, on the drive `volume`, and the person's own in
    /// `home`. What isn't known is None, and nothing is written from it.
    #[must_use]
    pub fn new(glint: Option<&str>, volume: Option<Volume>, home: Option<&str>) -> Self {
        let glint = glint.and_then(Base::new);
        let drive = glint
            .as_ref()
            .and_then(|glint| Base::new(&format!("{}:", letter(&glint.text)?)))
            .zip(volume);
        Self {
            glint,
            home: home.and_then(Base::new),
            drive,
        }
    }

    /// The anchors in `at`, as [`Anchors::saved`] writes them.
    pub(super) fn read(at: &Value) -> Self {
        let text = |name| at.get(name).and_then(Value::as_str);
        let base = |name| text(name).and_then(Base::new);
        let volume = text("volume").map(|id| Volume {
            id: id.to_owned(),
            removable: at.get("removable").and_then(Value::as_bool).unwrap_or_default(),
        });
        Self {
            glint: base("glint"),
            home: base("home"),
            drive: base("drive").zip(volume),
        }
    }

    /// The anchors as they are saved.
    fn saved(&self) -> Value {
        let folder = |base: &Base| Value::from(base.text.as_str());
        let drive = self.drive.as_ref();
        let named = [
            ("glint", self.glint.as_ref().map(folder)),
            ("drive", drive.map(|(letter, _)| folder(letter))),
            ("volume", drive.map(|(_, volume)| volume.id.as_str().into())),
            ("removable", drive.map(|(_, volume)| volume.removable.into())),
            ("home", self.home.as_ref().map(folder)),
        ];
        named
            .into_iter()
            .filter_map(|(name, value)| Some((name, value?)))
            .collect()
    }

    /// These anchors, and for one that isn't known here the one in `was`.
    fn or(&self, was: &Self) -> Self {
        Self {
            glint: self.glint.clone().or_else(|| was.glint.clone()),
            home: self.home.clone().or_else(|| was.home.clone()),
            drive: self.drive.clone().or_else(|| was.drive.clone()),
        }
    }

    fn base(&self, anchor: Anchor) -> Option<&Base> {
        match anchor {
            Anchor::Glint => self.glint.as_ref(),
            Anchor::Home => self.home.as_ref(),
            Anchor::Drive => self.drive.as_ref().map(|(base, _)| base),
        }
    }

    /// The anchor that `path` is written from: of those it is in, the one that says the most of it.
    fn anchor_of(&self, path: &str) -> Option<Anchor> {
        let longest = |anchor: &Anchor| self.base(*anchor).map_or(0, |base| base.text.len());
        Anchor::ALL
            .into_iter()
            .filter(|anchor| self.base(*anchor).is_some_and(|base| base.tail_of(path).is_some()))
            .max_by_key(longest)
    }

    /// `path` with the mark of `anchor`. None when it isn't in it.
    fn marked(&self, path: &str, anchor: Anchor) -> Option<String> {
        let (spelling, tail) = self.base(anchor)?.tail_of(path)?;
        anchor.marks().get(spelling).map(|mark| format!("{mark}{tail}"))
    }

    /// Whether `anchor` is here what it was in `was`. Only a drive can be another one: neither the same, nor a new one in
    /// place of a stick. A state that doesn't say which drive it was on is taken to have been on this one.
    fn has(&self, anchor: Anchor, was: &Self) -> bool {
        match (anchor, &self.drive, &was.drive) {
            (Anchor::Drive, Some((letter, volume)), Some((old_letter, old))) => {
                volume.id == old.id || old.removable && letter == old_letter
            }
            _ => true,
        }
    }
}

/// The wrapper of a state whose paths have marks, with what they stood for.
#[derive(Serialize)]
struct TravellingOut {
    state: Value,
    version: i64,
    at: Value,
}

/// How a portable copy saves its state on this PC.
#[derive(Debug, Clone, Default)]
pub struct Travel {
    here: Anchors,
    /// What the marks in a saved state stand for: `here`, with what isn't known here as it was.
    marks: Anchors,
    /// For each part of the state, the paths in it that are in an anchor here or were written from one, by [`alike`], each
    /// with the anchor it is written from. None for one of another PC, or of a drive that isn't here.
    from: HashMap<String, HashMap<String, Option<Anchor>>>,
}

impl Travel {
    /// For a copy that has nothing saved yet, on the PC with the anchors `here`.
    #[must_use]
    pub fn new(here: Anchors) -> Self {
        Self {
            marks: here.clone(),
            here,
            from: HashMap::new(),
        }
    }

    /// The text saved for `state`.
    ///
    /// # Errors
    ///
    /// When `state` can't be written as JSON.
    pub fn json(&mut self, state: &AppState) -> Result<String, serde_json::Error> {
        let mut state = serde_json::to_value(state)?;
        self.mark(&mut state);
        serde_json::to_string(&TravellingOut {
            state,
            version: PERSIST_VERSION,
            at: self.marks.saved(),
        })
    }

    /// Writes every path in `state` from its anchor. A path that has gone from its part of the state is forgotten: when it
    /// comes back, as a folder that is unpinned and pinned again, it is the one that it leads to here.
    fn mark(&mut self, state: &mut Value) {
        let known = std::mem::take(&mut self.from);
        change_state(state, &mut |part, path| {
            let known = known.get(part).and_then(|paths| paths.get(&alike(path)));
            let from = known.copied().unwrap_or_else(|| self.here.anchor_of(path));
            self.note(part, path, from);
            from.and_then(|anchor| self.marks.marked(path, anchor))
                .or_else(|| starts_like_a_mark(path).then(|| format!("{LITERAL}{path}")))
        });
    }

    /// Turns every mark in `state`, which was written from `was`, into what it stands for here.
    pub(super) fn read(&mut self, state: &mut Value, was: &Anchors) {
        self.marks = self.here.or(was);
        change_state(state, &mut |part, saved| {
            if let Some(literal) = saved.strip_prefix(LITERAL) {
                return Some(literal.to_owned());
            }
            let (path, from) = match mark_in(saved) {
                Some((anchor, spelling, tail)) => {
                    let same = self.marks.has(anchor, was);
                    let base = if same { &self.marks } else { was }.base(anchor)?;
                    (joined(base.spelled(spelling), tail, anchor), same.then_some(anchor))
                }
                None => (saved.to_owned(), None),
            };
            self.note(part, &path, from);
            (path != saved).then_some(path)
        });
    }

    /// Notes what `path` in `part` of the state is written from. Of two that are one path here, the one that is written
    /// from an anchor counts, as its folder is the one that is here.
    fn note(&mut self, part: &str, path: &str, from: Option<Anchor>) {
        if from.is_none() && self.here.anchor_of(path).is_none() {
            return;
        }
        let paths = self.from.entry(part.to_owned()).or_default();
        let noted = paths.entry(alike(path)).or_default();
        *noted = noted.or(from);
    }
}

impl AppState {
    /// Takes the places kept in the state along to where the items in `moves` are now: the pins with their names, the tabs,
    /// saved searches, workspaces, visits, folders' own views and the rest. The settings stay as they are. Of two places
    /// that become one, what is said of the one that moved counts. Whether anything went.
    pub fn follow(&mut self, moves: &Moves) -> bool {
        if !serde_json::to_string(&*self).is_ok_and(|json| moves.can_be_in(&json)) {
            return false;
        }
        let Ok(mut state) = serde_json::to_value(&*self) else {
            return false;
        };
        if let Value::Object(parts) = &mut state {
            parts.retain(|name, _| !STAYING.contains(&name.as_str()));
        }
        let mut went = HashSet::new();
        change_state(&mut state, &mut |part, path| {
            let there = moves.text(path)?;
            if !went.contains(part) {
                went.insert(part.to_owned());
            }
            Some(if part == VIEWS { there.to_lowercase() } else { there })
        });
        let Value::Object(mut parts) = state else {
            return false;
        };
        parts.retain(|name, _| went.contains(if OF_PINS.contains(&name.as_str()) { PINS } else { name }));
        if parts.is_empty() {
            return false;
        }
        self.read_fields(parts);
        self.pin_once();
        true
    }

    /// Two pinned places can have become one path, and a place is pinned once.
    pub(super) fn pin_once(&mut self) {
        let mut pinned = HashSet::new();
        for pins in [&mut self.pinned, &mut self.pinned_files] {
            pins.retain(|place| pinned.insert(place.map_key().into_owned()));
        }
    }
}

/// What [`Travel`] knows a path by, so that a key made of it later is known as well.
fn alike(path: &str) -> String {
    path.trim_end_matches(is_separator).to_lowercase()
}

/// The anchor whose mark `saved` starts with, with the mark's place in [`Anchor::marks`] and what follows it.
fn mark_in(saved: &str) -> Option<(Anchor, usize, &str)> {
    Anchor::ALL.into_iter().find_map(|anchor| {
        let (spelling, tail) = anchor
            .marks()
            .into_iter()
            .enumerate()
            .find_map(|(spelling, mark)| Some((spelling, saved.strip_prefix(mark)?)))?;
        ends_name(tail).then_some((anchor, spelling, tail))
    })
}

fn starts_like_a_mark(text: &str) -> bool {
    text.starts_with(LITERAL)
        || Anchor::ALL
            .iter()
            .flat_map(|anchor| anchor.marks())
            .any(|mark| text.starts_with(mark))
}

/// `tail` after `base`. A folder that is the top of a drive here is `F:\`, as `F:` alone is no folder.
fn joined(base: &str, tail: &str, anchor: Anchor) -> String {
    let top =
        tail.is_empty() && anchor != Anchor::Drive && letter(base).is_some_and(|letter| base.len() == letter.len() + 1);
    format!("{base}{}", if top { r"\" } else { tail })
}

/// Changes every text in `state` that can be a path. `change` is told the part of the state it is in, by the name of the
/// field, with one for the pinned places and what is said of them.
fn change_state(state: &mut Value, change: &mut dyn FnMut(&str, &str) -> Option<String>) {
    let Value::Object(parts) = state else {
        return;
    };
    for (name, part) in parts.iter_mut().filter(|(name, _)| *name != CONNECTIONS) {
        let name = if OF_PINS.contains(&name.as_str()) { PINS } else { name };
        change_texts(part, &mut |path| change(name, path));
    }
}

/// Changes every text in `value` that can be a path, keys too. `change` gives the new text, or None to leave it.
fn change_texts(value: &mut Value, change: &mut dyn FnMut(&str) -> Option<String>) {
    match value {
        Value::String(text) => {
            if let Some(new) = changed(text, change) {
                *text = new;
            }
        }
        Value::Array(items) => {
            for item in items {
                change_texts(item, change);
            }
        }
        Value::Object(fields) => {
            if let Some(path) = wide_path(fields) {
                if let Some(new) = changed_wide(&path, change)
                    && let Ok(new) = path_json::serialize(&new, serde_json::value::Serializer)
                {
                    *value = new;
                }
                return;
            }
            for (key, mut value) in std::mem::take(fields) {
                change_texts(&mut value, change);
                // Of two keys that become one, the one that had a mark counts, as it does in [`Travel::note`].
                if let Some(key) = changed(&key, change) {
                    fields.insert(key, value);
                } else {
                    fields.entry(key).or_insert(value);
                }
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// What `change` makes of the path in `text`, after what can stand before it.
fn changed(text: &str, change: &mut dyn FnMut(&str) -> Option<String>) -> Option<String> {
    if let Some((before, rest)) = BEFORE
        .iter()
        .find_map(|before| Some((before, text.strip_prefix(before)?)))
    {
        return changed(rest, change).map(|rest| format!("{before}{rest}"));
    }
    // A path that isn't valid Unicode, as a key has it. Any other text that starts so is only a text.
    let wide = path_json::from_key(text);
    if wide.to_str().is_none() && path_json::to_key(&wide) == text {
        return changed_wide(&wide, change).map(|path| path_json::to_key(&path).into_owned());
    }
    change(text)
}

/// The path in an object that [`path_json`] wrote for one that isn't valid Unicode. None for any other object.
fn wide_path(fields: &Map<String, Value>) -> Option<OsString> {
    if fields.len() != 1 || !fields.contains_key(path_json::WIDE) {
        return None;
    }
    let path: OsString = path_json::deserialize(Value::Object(fields.clone())).ok()?;
    path.to_str().is_none().then_some(path)
}

/// What `change` makes of `path`, whose unpaired surrogates stay as they are.
fn changed_wide(path: &OsString, change: &mut dyn FnMut(&str) -> Option<String>) -> Option<OsString> {
    let stand_ins = StandIns::new(&[path]);
    change(&stand_ins.text(path)).map(|text| stand_ins.restore(text))
}

#[cfg(test)]
mod tests;
