//! What the columns of plugins have for the items in the lists.
//!
//! A list asks for the rows that it draws ([`Columns::ask`]), and `components::marked` for all of its items while it is
//! sorted by such a column ([`Columns::ask_all`]). The plugin's code is asked about a few items at a time, and about more
//! once it turns out to be quick.
//!
//! What it says of an item is kept for as long as the item stays as it is, so a folder that the person comes back to has it
//! at once. A value can change without its item, though, as that of a commit does. So the rows in sight are asked about
//! again whenever that may have happened: the folder was listed again, the plugin did something, or the person comes back
//! to Glint. Until the answer is there the old value stays. A sort asks about all items again only once one of them turns
//! out to have changed so.
//!
//! No code runs for a column before the person has agreed to all that its plugin does ([`Stands::Asks`]).

use super::{Cells, Known, agreed_to, backend, making};
use crate::components::row_facts::on_this_disk;
use crate::explorer::{self, Explorer, ExplorerEvent, Tab};
use crate::kit::prelude::*;
use glint_core::plugins::{Error, Stopped};
use glint_model::columns::ColumnId;
use glint_model::custom::Target;
use glint_model::entries::{FileEntry, SortKey};
use glint_model::plugins::value::Value;
use glint_model::plugins::{Column, OfPlugin};
use std::collections::{HashMap, VecDeque};
use std::iter::repeat;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

/// About how many items the code is asked at first in one call, and at most.
const FEWEST: usize = 8;
const MOST: usize = 256;

/// How many calls for one column can be under way.
const CALLS: usize = 3;

/// After a call that took no longer than `QUICK` the next is about twice as many items, and after one that took longer than
/// `SLOW` about half as many.
const QUICK: Duration = Duration::from_millis(250);
const SLOW: Duration = Duration::from_secs(1);

/// How often the rows in sight are asked about again because something in their folder changes, as it does all the time
/// while much is copied into it.
const RESTS: Duration = Duration::from_secs(2);

/// How long all items of a list are read for a sort before its column says so.
const LATE: Duration = Duration::from_millis(300);

/// How many columns are kept that aren't in sight, each of one list.
const MOST_SHEETS: usize = 24;

/// How many items one keeps, unless its list is sorted by them. Past that it begins anew.
const MOST_KEPT: usize = 20_000;

/// The columns of plugins in the lists. There is one of these (`plugins::columns`).
pub(crate) struct Columns {
    known: Entity<Known>,
    /// The one that was asked for last is at the end.
    sheets: Vec<Sheet>,
    /// The number of the last call.
    last: u64,
    _heard: Vec<Subscription>,
}

/// How a column is doing, for its head.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Stands {
    /// All that was asked for is there, or comes in a moment.
    Well,
    /// All items of the list are being read, as it is sorted by them.
    Reads,
    /// The person has to agree to its plugin first.
    Asks,
    /// The plugin's code doesn't answer, for this reason.
    Fails(SharedString),
}

/// Which state of an item a value is of: when that was changed last, and its size.
type Version = (i64, u64);

fn version_of(entry: &FileEntry) -> Version {
    // What is known of a folder's size comes and goes.
    (entry.modified, if entry.dir { 0 } else { entry.size })
}

/// One column in one list.
struct Sheet {
    /// `Tab::view_key` of the tabs that show the list.
    list: String,
    column: OfPlugin,
    /// Whether one of them is in sight, with this column or sorted by it.
    is_seen: bool,
    cells: HashMap<PathBuf, Cell>,
    /// It goes up whenever values may have changed without their items. Those that were asked for in an earlier turn are
    /// asked for again once they are in sight.
    turn: u64,
    /// The first turn whose values a sort goes by.
    sorts_from: u64,
    /// How often anything has changed in `cells`.
    changes: u64,
    /// The rows in sight that nobody has asked about yet.
    waiting: VecDeque<Item>,
    calls: HashMap<u64, Call>,
    /// The items that these are about.
    asked: HashMap<PathBuf, Asked>,
    all: Option<All>,
    /// About how many items the next call is.
    size: usize,
    /// Whether the code gave no answer to a call. It is asked about few items at a time from then on, and the next call
    /// that it gives none to is the last.
    has_failed: bool,
    trouble: Option<Trouble>,
    /// When its turn went up last, and what waits until it can again.
    renewed: Instant,
    renews: Option<Task<()>>,
}

/// What a column has for an item.
struct Cell {
    value: Value,
    version: Version,
    /// The turn it was asked for in.
    turn: u64,
}

/// The newest call that an item is in.
struct Asked {
    call: u64,
    version: Version,
    turn: u64,
}

/// An item to ask about.
struct Item {
    path: PathBuf,
    is_folder: bool,
    version: Version,
}

/// A call that is under way. It ends with this.
struct Call {
    items: Vec<Item>,
    turn: u64,
    began: Instant,
    _waits: Task<()>,
}

/// All items of the list, which is sorted by the column.
struct All {
    entries: Arc<[FileEntry]>,
    /// Those before this one are there, or in a call.
    next: usize,
    /// Whether that takes long enough to say so, and what waits until it does.
    is_late: bool,
    becomes_late: Option<Task<()>>,
    /// The values as they were handed out, and the `changes` that they have.
    values: Option<(u64, Arc<HashMap<PathBuf, Value>>)>,
}

/// Why nothing is asked for a column.
#[derive(Clone)]
enum Trouble {
    /// The person has to agree to something first that only the plugin's files tell.
    Asks,
    Fails(SharedString),
}

impl Columns {
    pub(super) fn new(known: Entity<Known>, cx: &mut Context<Self>) -> Self {
        let mut heard = vec![cx.observe(&known, |this, _, cx| {
            this.renew(|_| true, cx);
            this.sheets.iter_mut().for_each(Sheet::sorts_anew);
        })];
        if let Some(explorer) = explorer::try_explorer(cx) {
            heard.push(cx.subscribe(&explorer, |this, explorer, event, cx| this.hear(&explorer, event, cx)));
        }
        Self {
            known,
            sheets: Vec::new(),
            last: 0,
            _heard: heard,
        }
    }

    /// The plugins whose columns these are.
    pub(crate) fn known<'a>(&self, cx: &'a App) -> &'a Known {
        self.known.read(cx)
    }

    /// What the `column` of the list `list` has for the item at `path`, or had before that was changed.
    pub(crate) fn value(&self, list: &str, column: OfPlugin, path: &Path) -> Option<&Value> {
        Some(&self.sheet(list, column)?.cells.get(path)?.value)
    }

    /// How the `column` of the list `list` is doing.
    pub(crate) fn stands(&self, list: &str, column: OfPlugin, cx: &App) -> Stands {
        let known = self.known.read(cx);
        if known.column(column).is_some() && !known.runs(column.plugin()) {
            return Stands::Asks;
        }
        let Some(sheet) = self.sheet(list, column) else {
            return Stands::Well;
        };
        match &sheet.trouble {
            Some(Trouble::Asks) => Stands::Asks,
            Some(Trouble::Fails(why)) => Stands::Fails(why.clone()),
            None if sheet.all.as_ref().is_some_and(|all| all.is_late) && !sheet.has_all() => Stands::Reads,
            None => Stands::Well,
        }
    }

    /// These `entries` of the list `list` are in sight, or about to be. Asks about those that the `column` has nothing for,
    /// or something that may be too old, before all others.
    pub(crate) fn ask<'a>(
        &mut self,
        list: &str,
        column: OfPlugin,
        entries: impl IntoIterator<Item = &'a FileEntry>,
        cx: &mut Context<Self>,
    ) {
        let Some(about) = self.usable(column, cx) else {
            return;
        };
        let sheet = self.sheet_of(list, column, cx);
        let entries = entries.into_iter().filter(|entry| is_for(&about, entry));
        let missing: VecDeque<Item> = entries
            .filter(|entry| !sheet.is_new(entry) && !sheet.is_asked(entry))
            .map(Item::of)
            .collect();
        if !missing.is_empty() {
            sheet.waiting = missing;
            self.go_on(&about, cx);
        }
    }

    /// The list `list` is sorted by the `column`: asks about all of its `entries` that it has nothing for.
    pub(crate) fn ask_all(&mut self, list: &str, column: OfPlugin, entries: &Arc<[FileEntry]>, cx: &mut Context<Self>) {
        let Some(about) = self.usable(column, cx) else {
            return;
        };
        let sheet = self.sheet_of(list, column, cx);
        let is_same = |all: &All| Arc::ptr_eq(&all.entries, entries);
        if !sheet.all.as_ref().is_some_and(is_same) {
            sheet.all = Some(All {
                entries: entries.clone(),
                next: 0,
                is_late: false,
                becomes_late: None,
                values: None,
            });
        }
        self.go_on(&about, cx);
    }

    /// What the `column` has for all of `entries` of the list `list`, once it is all there. As long as nothing changes this
    /// is the same map.
    pub(crate) fn all(
        &mut self,
        list: &str,
        column: OfPlugin,
        entries: &Arc<[FileEntry]>,
    ) -> Option<Arc<HashMap<PathBuf, Value>>> {
        let sheet = self.sheet_mut(list, column)?;
        if !sheet.has_all() {
            return None;
        }
        let all = sheet.all.as_mut().filter(|all| Arc::ptr_eq(&all.entries, entries))?;
        let values = match all.values.take() {
            Some((changes, values)) if changes == sheet.changes => values,
            _ => {
                let cell = |entry: &FileEntry| Some((entry.path.clone(), sheet.cells.get(&entry.path)?.value.clone()));
                Arc::new(all.entries.iter().filter_map(cell).collect())
            }
        };
        all.values = Some((sheet.changes, values.clone()));
        Some(values)
    }

    /// What the columns of the plugin `id` have may be too old, as its code did something. All of it is asked for again
    /// where a list is sorted by it.
    pub(super) fn has_run(&mut self, id: &str, cx: &mut Context<Self>) {
        self.renew(|column| column.plugin() == id, cx);
        for sheet in self.sheets.iter_mut().filter(|sheet| sheet.column.plugin() == id) {
            sheet.sorts_anew();
        }
    }

    /// What the columns have may be too old, and those that had stopped for a reason try again.
    pub(crate) fn renew(&mut self, which: impl Fn(OfPlugin) -> bool, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        for sheet in self.sheets.iter_mut().filter(|sheet| which(sheet.column)) {
            sheet.renew(now);
            (sheet.has_failed, sheet.trouble) = (false, None);
        }
        cx.notify();
    }

    fn sheet(&self, list: &str, column: OfPlugin) -> Option<&Sheet> {
        self.sheets.iter().rev().find(|sheet| sheet.is_of(list, column))
    }

    fn sheet_mut(&mut self, list: &str, column: OfPlugin) -> Option<&mut Sheet> {
        self.sheets.iter_mut().rev().find(|sheet| sheet.is_of(list, column))
    }

    /// The sheet of that column in that list, which is in sight. It is the last from now on.
    fn sheet_of(&mut self, list: &str, column: OfPlugin, cx: &App) -> &mut Sheet {
        let before = self.sheets.iter().position(|sheet| sheet.is_of(list, column));
        let mut sheet = match before {
            Some(at) => self.sheets.remove(at),
            None => Sheet::new(list.to_owned(), column, cx.background_executor().now()),
        };
        sheet.is_seen = true;
        self.sheets.push_mut(sheet)
    }

    /// What the plugin says of `column`, if its code may be asked.
    fn usable(&self, column: OfPlugin, cx: &App) -> Option<Column> {
        let known = self.known.read(cx);
        let (_, about) = known.column(column)?;
        known.runs(column.plugin()).then(|| about.clone())
    }

    /// Asks what is left to ask for the last sheet, whose column is `about`.
    fn go_on(&mut self, about: &Column, cx: &mut Context<Self>) {
        let Some(sheet) = self.sheets.last_mut() else {
            return;
        };
        let column = sheet.column;
        while sheet.trouble.is_none() && sheet.calls.len() < CALLS {
            let items = sheet.next_items(about);
            if items.is_empty() {
                break;
            }
            self.last += 1;
            let number = self.last;
            let targets: Vec<Target> = items.iter().map(Item::target).collect();
            let (id, labels) = (column.plugin().to_owned(), vec![column.label().to_owned()]);
            let agreed = agreed_to(&id, cx);
            let answer = backend(cx).columns(id, labels, targets.into(), agreed);
            let waits = cx.spawn(async move |this, cx| {
                let answer = answer.await;
                this.update(cx, |columns, cx| columns.answered(number, answer, cx)).ok();
            });
            let turn = sheet.turn;
            let asked = |item: &Item| {
                let version = item.version;
                (
                    item.path.clone(),
                    Asked {
                        call: number,
                        version,
                        turn,
                    },
                )
            };
            sheet.asked.extend(items.iter().map(asked));
            let call = Call {
                items,
                turn,
                began: cx.background_executor().now(),
                _waits: waits,
            };
            sheet.calls.insert(number, call);
        }
        let has_all = sheet.has_all();
        if let Some(all) = &mut sheet.all {
            if has_all {
                (all.is_late, all.becomes_late) = (false, None);
            } else if all.becomes_late.is_none() {
                all.becomes_late = Some(becomes_late(sheet.list.clone(), column, cx));
            }
        }
    }

    /// The call with this `number` has its `answer`.
    fn answered(&mut self, number: u64, answer: Result<Cells, Error>, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let Some(at) = self.sheets.iter().position(|sheet| sheet.calls.contains_key(&number)) else {
            return;
        };
        let mut sheet = self.sheets.remove(at);
        match answer {
            Ok(Some(values)) => sheet.keep(number, values, now),
            Ok(None) => sheet.stops(Trouble::Asks),
            // The process can have ended because of something else, or because of one of the items.
            Err(Error::Stopped(Stopped::Late | Stopped::Ended)) if !sheet.has_failed => sheet.tries_again(),
            Err(error) => {
                making::has_failed(sheet.column.plugin(), &error, cx);
                sheet.stops(Trouble::Fails(error.to_string().into()));
            }
        }
        let column = sheet.column;
        self.sheets.push(sheet);
        if let Some(about) = self.usable(column, cx) {
            self.go_on(&about, cx);
        }
        cx.notify();
    }

    fn hear(&mut self, explorer: &Entity<Explorer>, event: &ExplorerEvent, cx: &mut Context<Self>) {
        let explorer = explorer.read(cx);
        match event {
            _ if self.sheets.is_empty() => {}
            ExplorerEvent::ListingChanged { tab, .. } => {
                let list = explorer.tab(*tab).map(Tab::view_key);
                self.rests_unseen(explorer);
                if let Some(list) = list {
                    self.listed_again(&list, cx);
                }
            }
            ExplorerEvent::TabsChanged
            | ExplorerEvent::TabChanged(_)
            | ExplorerEvent::ViewChanged(_)
            | ExplorerEvent::TabClosed { .. } => self.rests_unseen(explorer),
            _ => {}
        }
    }

    /// Asks for nothing more that no tab in sight needs.
    fn rests_unseen(&mut self, explorer: &Explorer) {
        let tabs = explorer.visible_tabs().into_iter().filter_map(|id| explorer.tab(id));
        let tabs: Vec<(String, &Tab)> = tabs.map(|tab| (tab.view_key(), tab)).collect();
        for sheet in &mut self.sheets {
            let (key, id) = (SortKey::Plugin(sheet.column), ColumnId::Plugin(sheet.column));
            let tabs = tabs.iter().filter(|(list, _)| *list == sheet.list);
            let is_sorted = tabs.clone().any(|(_, tab)| tab.sort.key == key);
            if !is_sorted {
                sheet.all = None;
            }
            sheet.is_seen = is_sorted || tabs.clone().any(|(_, tab)| tab.columns.contains(&id));
            if !sheet.is_seen {
                sheet.rests();
            }
        }
        let unseen = self.sheets.iter().filter(|sheet| !sheet.is_seen).count();
        let mut too_many = unseen.saturating_sub(MOST_SHEETS);
        self.sheets.retain(|sheet| {
            let is_kept = sheet.is_seen || too_many == 0;
            too_many -= usize::from(!is_kept);
            is_kept
        });
    }

    /// Something in the folder of the list `list` has changed.
    fn listed_again(&mut self, list: &str, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        for sheet in self.sheets.iter_mut().filter(|sheet| sheet.list == list) {
            let rests = (sheet.renewed + RESTS).saturating_duration_since(now);
            if rests.is_zero() {
                sheet.renew(now);
            } else if sheet.renews.is_none() {
                let (list, column) = (list.to_owned(), sheet.column);
                sheet.renews = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(rests).await;
                    this.update(cx, |columns, cx| {
                        let now = cx.background_executor().now();
                        if let Some(sheet) = columns.sheet_mut(&list, column) {
                            sheet.renew(now);
                            cx.notify();
                        }
                    })
                    .ok();
                }));
            }
        }
        cx.notify();
    }
}

/// Has the `column` of the list `list` say after a while that all of it is being read.
fn becomes_late(list: String, column: OfPlugin, cx: &mut Context<Columns>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(LATE).await;
        this.update(cx, |columns, cx| {
            if let Some(all) = columns.sheet_mut(&list, column).and_then(|sheet| sheet.all.as_mut()) {
                all.is_late = true;
                cx.notify();
            }
        })
        .ok();
    })
}

/// Whether the column that is `about` this can have something for `entry`. Nobody can ask about one in an archive or in the
/// Recycle Bin, nor about one with a name that no text can have.
fn is_for(about: &Column, entry: &FileEntry) -> bool {
    about.is_for(entry.ext()) && on_this_disk(entry) && entry.path.to_str().is_some()
}

impl Item {
    fn of(entry: &FileEntry) -> Self {
        Self {
            path: entry.path.clone(),
            is_folder: entry.dir,
            version: version_of(entry),
        }
    }

    fn target(&self) -> Target {
        Target {
            path: self.path.clone(),
            is_folder: self.is_folder,
        }
    }
}

impl Sheet {
    fn new(list: String, column: OfPlugin, now: Instant) -> Self {
        Self {
            list,
            column,
            is_seen: true,
            cells: HashMap::new(),
            turn: 0,
            sorts_from: 0,
            changes: 0,
            waiting: VecDeque::new(),
            calls: HashMap::new(),
            asked: HashMap::new(),
            all: None,
            size: FEWEST,
            has_failed: false,
            trouble: None,
            renewed: now,
            renews: None,
        }
    }

    fn is_of(&self, list: &str, column: OfPlugin) -> bool {
        self.column == column && self.list == list
    }

    /// Whether the value for `entry` is of the item as it is, and was asked for in this turn.
    fn is_new(&self, entry: &FileEntry) -> bool {
        let cell = self.cells.get(&entry.path);
        cell.is_some_and(|cell| cell.version == version_of(entry) && cell.turn == self.turn)
    }

    /// Whether a sort can go by the value for `entry`.
    fn sorts(&self, entry: &FileEntry) -> bool {
        let cell = self.cells.get(&entry.path);
        cell.is_some_and(|cell| cell.version == version_of(entry) && cell.turn >= self.sorts_from)
    }

    /// Whether a call of this turn is about `entry` as it is.
    fn is_asked(&self, entry: &FileEntry) -> bool {
        let asked = self.asked.get(&entry.path);
        asked.is_some_and(|asked| asked.version == version_of(entry) && asked.turn == self.turn)
    }

    /// Whether all items are there that a sort needs.
    fn has_all(&self) -> bool {
        let is_through = self.all.as_ref().is_some_and(|all| all.next >= all.entries.len());
        is_through && self.calls.is_empty() && self.waiting.is_empty() && self.trouble.is_none()
    }

    /// What the next call for the column that is `about` this asks for: the rows in sight first.
    fn next_items(&mut self, about: &Column) -> Vec<Item> {
        if !self.waiting.is_empty() {
            let size = self.size.min(self.waiting.len());
            return self.waiting.drain(..size).collect();
        }
        let Some(mut all) = self.all.take() else {
            return Vec::new();
        };
        let mut items = Vec::new();
        while items.len() < self.size
            && let Some(entry) = all.entries.get(all.next)
        {
            all.next += 1;
            if is_for(about, entry) && !self.sorts(entry) && !self.is_asked(entry) {
                items.push(Item::of(entry));
            }
        }
        self.all = Some(all);
        items
    }

    /// Takes the `values` that the call with this `number` has brought.
    fn keep(&mut self, number: u64, values: Vec<Vec<Value>>, now: Instant) {
        let Some(call) = self.ends(number) else {
            return;
        };
        let took = now.saturating_duration_since(call.began);
        if took <= QUICK && !self.has_failed {
            self.size = (self.size * 2).min(MOST);
        } else if took > SLOW {
            self.size = (self.size / 2).max(FEWEST);
        }
        if self.all.is_none() && self.cells.len() + call.items.len() > MOST_KEPT {
            self.cells.clear();
        }
        let mut has_changed_alone = false;
        let values = values
            .into_iter()
            .map(|item| item.into_iter().next().unwrap_or(Value::Nothing));
        for (item, value) in call.items.into_iter().zip(values.chain(repeat(Value::Nothing))) {
            let before = self.cells.get(&item.path);
            // The answer to a later call came first.
            if before.is_some_and(|before| before.turn > call.turn) {
                continue;
            }
            let is_other = before.is_none_or(|before| before.value != value);
            has_changed_alone |= is_other && before.is_some_and(|before| before.version == item.version);
            self.changes += u64::from(is_other);
            let (version, turn) = (item.version, call.turn);
            self.cells.insert(item.path, Cell { value, version, turn });
        }
        // The others can have changed as well.
        if has_changed_alone && self.sorts_from < call.turn {
            self.sorts_from = call.turn;
            self.looks_through_all();
        }
    }

    /// The call with this `number` is over.
    fn ends(&mut self, number: u64) -> Option<Call> {
        let call = self.calls.remove(&number)?;
        for item in &call.items {
            if self.asked.get(&item.path).is_some_and(|asked| asked.call == number) {
                self.asked.remove(&item.path);
            }
        }
        Some(call)
    }

    /// Goes through all items once more, for those that the sort can't go by.
    fn looks_through_all(&mut self) {
        if let Some(all) = &mut self.all {
            all.next = 0;
        }
    }

    /// All values are too old for a sort.
    fn sorts_anew(&mut self) {
        self.sorts_from = self.turn;
        self.looks_through_all();
    }

    /// Values can be too old from now on.
    fn renew(&mut self, now: Instant) {
        self.turn += 1;
        (self.renewed, self.renews) = (now, None);
    }

    /// Asks for everything once more that is under way, a few items at a time.
    fn tries_again(&mut self) {
        (self.has_failed, self.size) = (true, FEWEST);
        let calls = std::mem::take(&mut self.calls);
        let waited = std::mem::take(&mut self.waiting);
        let asked = calls.into_values().flat_map(|call| call.items);
        self.waiting = asked.chain(waited).collect();
        self.asked.clear();
        self.looks_through_all();
    }

    /// Asks for nothing more, because of `trouble`. What it has stays.
    fn stops(&mut self, trouble: Trouble) {
        self.trouble = Some(trouble);
        self.asks_no_more();
    }

    /// Nobody sees it.
    fn rests(&mut self) {
        self.asks_no_more();
        if self.cells.len() > MOST_KEPT {
            self.cells.clear();
        }
    }

    fn asks_no_more(&mut self) {
        self.calls.clear();
        self.asked.clear();
        self.waiting.clear();
        self.looks_through_all();
    }
}
