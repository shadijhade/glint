//! The files that a plugin's code reads and writes. The code has none by itself: it asks Glint, and gets what the person
//! agreed to (`glint_model::plugins::permission`) and no more.
//!
//! A path is judged twice. By what is written in it, it has to lie in what the code was given, so that nothing at all is
//! opened anywhere else: to open a file on a server is to sign in there. Then it is opened, and has to lie there still by
//! where it really is, once every link on the way was followed.

mod drafts;
mod items;
mod kinds;
mod paths;
mod places;
mod temporary;

use super::walk::walk;
use super::{Error, real};
use crate::checksums::hex;
use crate::fsx::{Entry, NewItem, create_numbered_in, file_error, once_let_go, read_some};
use drafts::Draft;
pub(super) use drafts::Written;
use glint_index::client::sizes_of;
use glint_model::custom::Target;
use glint_model::entries::attr::ONLINE_ONLY;
use glint_model::file_dialog::can_name_a_file;
use glint_model::paths::into_text;
use glint_model::plugins::ask::Item;
use glint_model::plugins::wire::Failure;
use glint_model::plugins::{Grant, Permission, Read, Write};
use glint_win::files::{final_path, identity, is_on_disk, links, long_identity};
pub(super) use items::{folder_at, listed};
use items::{item, items};
pub use kinds::is_opened;
pub(super) use kinds::{is_for_agents, is_loaded, is_run};
use paths::{at, is_at, options, plain, really_at};
pub(super) use paths::{in_lower_case, matches, verbatim};
use places::{Place, Places};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::os::windows::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use temporary::Temporary;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Storage::FileSystem::FILE_READ_ATTRIBUTES;

/// The most bytes of a file in one answer.
const MOST_READ: u64 = 4 << 20;

/// How many bytes are hashed before Glint looks whether anybody still waits for that.
const PIECE: usize = 1 << 20;

/// The most items of a folder that are listed.
const MOST_LISTED: usize = 100_000;

/// The most files that are being written at once.
const MOST_BEGUN: usize = 64;

/// The most items at a place that a plugin's manifest names.
const MOST_NAMED: usize = 1_000;

/// The most folders in one another that are made for something that goes there.
const MOST_NEW: usize = 10;

/// How many names there are at most from the folder of a chosen item to what lies beside it: its own, and that of a
/// folder there. Somebody can have all they have below that folder, so it doesn't go on from there.
const BESIDE: usize = 2;

/// From how many chosen items in one folder on their sizes and dates come from a listing of it. A share takes a
/// millisecond or more to answer for each on its own.
const MANY: usize = 32;

/// From how many files on the index's word is taken for what is in a folder.
const KNOWN: u64 = 1_000;

/// What a plugin's code may do with files, and what it has at hand just now. It has nothing while no call of Glint's is
/// under way: nobody would know what it does then.
#[derive(Debug)]
pub(super) struct Files {
    may: Vec<Grant>,
    own: Own,
    now: Mutex<Now>,
}

/// Where Glint's own folders really are. No plugin has any business there, whatever was chosen: the code of the others is
/// there, and runs with what they may do.
#[derive(Debug, Clone)]
pub(super) struct Own(Arc<[PathBuf]>);

#[derive(Debug, Default)]
struct Now {
    /// What was given for each call that isn't over, by its number.
    given: HashMap<u64, (How, Places)>,
    /// Those of them for which the code may have looked beside what is shown.
    looked_beside: HashSet<u64>,
    /// The folders and files that the person picked for the plugin.
    picked: Places,
    /// What the code has made since the last time that no call was under way.
    made: Places,
    /// The folders that go once a call is over, or the last one.
    temporary: Vec<(Option<u64>, Temporary)>,
    /// The files it has begun to write, by their numbers.
    drafts: HashMap<u64, Arc<Draft>>,
    /// The number of the last one of them.
    last: u64,
}

/// How the code got the items that it was given for a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum How {
    /// The person chose them, or looks at them.
    Chosen,
    /// They are listed in a window.
    Shown,
}

/// What the code wants with a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// To read it, or what is in it.
    Read,
    /// To read it, though its contents are only online and have to be downloaded for that.
    Fetch,
    /// To look through all that is in it, and in the folders there, all the way down.
    Search,
    /// To put something new in this folder.
    Add,
    /// To write this file anew.
    Replace,
}

impl Files {
    /// What the code of a plugin that `may` do this has: what the person `picked` for it, and nothing else yet. `own`
    /// are Glint's own folders.
    pub(super) fn new(may: &[Permission], own: &[PathBuf], picked: Vec<(PathBuf, bool)>) -> Self {
        let grants = may.iter().flat_map(|permission| &permission.grants);
        let files = Self {
            may: grants.cloned().collect(),
            own: Own(own.iter().filter_map(|own| really_at(own)).collect()),
            now: Mutex::default(),
        };
        files.pick(picked);
        files
    }

    /// Hands over the items at `targets` until the call `call` is [over](Self::over).
    ///
    /// # Errors
    ///
    /// When one of them has a name that isn't text, which the code couldn't ask for.
    pub(super) fn give(&self, call: u64, how: How, targets: &[Target]) -> Result<Vec<Item>, Error> {
        let items = items(targets)?;
        let places = targets.iter().map(|target| (target.path.clone(), target.is_folder));
        self.now().given.insert(call, (how, places.collect()));
        Ok(items)
    }

    /// Hands over the items at `paths` as well, until the call `call` is [over](Self::over). It isn't yet.
    ///
    /// # Errors
    ///
    /// When one of them has a name that isn't text, as in [`give`](Self::give).
    pub(super) fn give_more(&self, call: u64, paths: Vec<PathBuf>) -> Result<Vec<Item>, Error> {
        let target = |path: PathBuf| Target {
            is_folder: path.is_dir(),
            path,
        };
        let targets: Vec<Target> = paths.into_iter().map(target).collect();
        let items = items(&targets)?;
        if let Some((_, places)) = self.now().given.get_mut(&call) {
            places.extend(targets.into_iter().map(|target| (target.path, target.is_folder)));
        }
        Ok(items)
    }

    /// What the person picked for the plugin is at these paths from now on. Each says whether that is a folder.
    pub(super) fn pick(&self, picked: Vec<(PathBuf, bool)>) {
        self.now().picked = picked.into_iter().collect();
    }

    /// The folders that the person picked for the plugin, or the files, those of them that are there. One that is gone can
    /// be on a drive that isn't there now.
    pub(super) fn picked(&self, folders: bool) -> Vec<Item> {
        let picked: Vec<Arc<Place>> = self.now().picked.by_path.values().cloned().collect();
        let there = |place: &Arc<Place>| {
            let file = options(FILE_READ_ATTRIBUTES.0).open(verbatim(&place.path)).ok()?;
            item(&place.path, &file).ok()
        };
        let wanted = picked.iter().filter(|place| place.is_folder == folders);
        let mut there: Vec<Item> = wanted.filter_map(there).collect();
        there.sort_by(|a, b| a.path.cmp(&b.path));
        there
    }

    /// Whether the person can pick anything for the plugin at all.
    pub(super) fn takes_picked(&self) -> bool {
        let is_about_it = |grant: &Grant| matches!(grant, Grant::Read(Read::Picked) | Grant::Write(Write::Picked));
        self.may.iter().any(is_about_it)
    }

    /// Whether the code may have looked at what lies beside the items of the call `call`, which are shown. Its answer can be
    /// another later then, though these are as they were.
    pub(super) fn has_looked_beside(&self, call: u64) -> bool {
        self.now().looked_beside.contains(&call)
    }

    /// Whether the plugin may ask the person to have something done with files.
    pub(super) fn may_plan(&self) -> bool {
        self.may.contains(&Grant::Plan)
    }

    /// Takes back what was handed over for the call `call`, and deletes what the code needed for that alone. After the
    /// last one, what it has made isn't its own any more, and what it has only begun goes.
    pub(super) fn over(&self, call: u64) {
        let mut now = self.now();
        now.given.remove(&call);
        now.looked_beside.remove(&call);
        let is_last = now.given.is_empty();
        let is_over = |(owner, _): &mut (Option<u64>, Temporary)| match *owner {
            Some(owner) => owner == call,
            None => is_last,
        };
        let temporary: Vec<_> = now.temporary.extract_if(.., is_over).collect();
        let drafts = is_last.then(|| {
            now.made = Places::default();
            std::mem::take(&mut now.drafts)
        });
        drop(now);
        // Deletes files, which nobody else has to wait for.
        drop((temporary, drafts));
    }

    /// The process of the code has ended: all calls are over.
    pub(super) fn end(&self) {
        let last = std::mem::take(&mut *self.now());
        drop(last);
    }

    /// The item at `path`. `None` when there is none.
    ///
    /// # Errors
    ///
    /// When the code may not look there, or Windows can't.
    pub(super) fn stat(&self, path: &str) -> Result<Option<Item>, Failure> {
        let Some((path, file)) = self.open(path, FILE_READ_ATTRIBUTES.0)? else {
            return Ok(None);
        };
        item(&path, &file).map(Some).map_err(said(&path))
    }

    /// What is in the folder at `path`.
    ///
    /// # Errors
    ///
    /// When the code may not look there, Windows can't, there is too much in it, or something in it has a name that isn't
    /// text.
    pub(super) fn list(&self, path: &str) -> Result<Vec<Item>, Failure> {
        let (path, _held) = self.open(path, FILE_READ_ATTRIBUTES.0)?.ok_or_else(|| gone(path))?;
        let entries = read_some(&verbatim(&path), MOST_LISTED + 1).map_err(said(&path))?;
        if entries.len() > MOST_LISTED {
            return Err(Failure::Broken(format!("{}: over {MOST_LISTED} items", path.display())));
        }
        let item = |entry: Entry| {
            let place = path.join(&entry.name);
            listed(&path, entry).ok_or_else(|| Failure::Said(Error::OddName(into_text(place)).to_string()))
        };
        entries.into_iter().map(item).collect()
    }

    /// The items at a `place` of the plugin's manifest.
    ///
    /// # Errors
    ///
    /// When it isn't one of them.
    pub(super) fn named(&self, place: &str) -> Result<Vec<Item>, Failure> {
        let is_it = |grant: &Grant| matches!(grant, Grant::Read(Read::At(named)) if named == place);
        if !self.may.iter().any(is_it) {
            return Err(refused(place, Way::Read));
        }
        let item = |path: PathBuf| {
            // One that isn't text can't be passed on, and one that can't be opened isn't there for the code either.
            let (path, file) = self.open(path.to_str()?, FILE_READ_ATTRIBUTES.0).ok()??;
            item(&path, &file).ok()
        };
        Ok(at(place).into_iter().take(MOST_NAMED).filter_map(item).collect())
    }

    /// Bytes of the file at `path` from `from` on, `length` of them at most, and how many it has in all.
    ///
    /// # Errors
    ///
    /// When the code may not read it, or Windows can't.
    pub(super) fn read(&self, path: &str, from: u64, length: Option<u64>) -> Result<(u64, Vec<u8>), Failure> {
        let (path, mut file, size) = self.contents(path)?;
        let most = length.unwrap_or(MOST_READ).min(MOST_READ);
        let mut bytes = Vec::new();
        file.seek(SeekFrom::Start(from))
            .and_then(|_| file.take(most).read_to_end(&mut bytes))
            .map_err(said(&path))?;
        Ok((size, bytes))
    }

    /// A text that only these bytes have: those of the file at `path` from `from` on, `length` of them or all.
    ///
    /// # Errors
    ///
    /// As [`Self::read`], or when nobody waits for it any more.
    pub(super) fn hash(&self, path: &str, from: u64, length: Option<u64>) -> Result<String, Failure> {
        let (path, mut file, _) = self.contents(path)?;
        file.seek(SeekFrom::Start(from)).map_err(said(&path))?;
        let mut hasher = blake3::Hasher::new();
        let mut left = length.unwrap_or(u64::MAX);
        let mut piece = Vec::with_capacity(PIECE);
        while left > 0 {
            piece.clear();
            let next = left.min(PIECE as u64);
            let read = file.by_ref().take(next).read_to_end(&mut piece).map_err(said(&path))?;
            hasher.update(&piece);
            if (read as u64) < next {
                break;
            }
            left -= next;
            if !self.may(Way::Read, &path, None) {
                return Err(Failure::Cancelled);
            }
        }
        Ok(hex(hasher.finalize().as_bytes()))
    }

    /// What tells the item at `path` from every other, whatever it is called, and how many names it has.
    ///
    /// # Errors
    ///
    /// When the code may not look there, there is nothing, or Windows can't.
    pub(super) fn identity(&self, path: &str) -> Result<(String, u32), Failure> {
        let (path, file) = self.open(path, FILE_READ_ATTRIBUTES.0)?.ok_or_else(|| gone(path))?;
        let id = if let Ok(long) = long_identity(&file) {
            format!("{:x}-{:x}", long.volume_serial, long.file_id)
        } else if let Some(short) = identity(&file).ok().filter(|short| short.file_index != 0) {
            format!("{:x}-{:x}", short.volume_serial, short.file_index)
        } else {
            // Where files have no numbers, each has one name.
            into_text(final_path(&file).map_err(said(&path))?)
        };
        Ok((id, links(&file).unwrap_or(1)))
    }

    /// How many bytes there are in the folder at `path`, all the way down, and in how many files.
    ///
    /// # Errors
    ///
    /// When the code may not look there, Windows can't, or nobody waits for it any more.
    pub(super) fn total(&self, path: &str) -> Result<(u64, u64), Failure> {
        let (path, file) = self.open(path, FILE_READ_ATTRIBUTES.0)?.ok_or_else(|| gone(path))?;
        let found = file.metadata().map_err(said(&path))?;
        if !found.is_dir() {
            return Ok((found.len(), 1));
        }
        let place = final_path(&file).map_err(said(&path))?;
        if !self.may(Way::Search, &path, Some(&place)) {
            return Err(refused(&into_text(&path), Way::Search));
        }
        // The index knows it at once, by where the folder really is. It can be a moment behind, so its word is taken only
        // where looking takes long.
        let known = real(&verbatim(&path)).ok().and_then(|real| sizes_of(&real, true).ok());
        if let Some((size, Some(files @ KNOWN..))) = known.map(|sizes| (sizes.total, sizes.files)) {
            return Ok((size, files));
        }
        let (size, files) = (AtomicU64::new(0), AtomicU64::new(0));
        let is_whole = walk(path.clone(), |folder, entries| {
            let mut inside = Vec::new();
            // What can't be read isn't counted.
            let entries = entries.unwrap_or_default().into_iter();
            for entry in entries.filter_map(|entry| listed(folder, entry)) {
                if !entry.is_folder {
                    size.fetch_add(entry.size, Ordering::Relaxed);
                    files.fetch_add(1, Ordering::Relaxed);
                } else if !entry.is_link {
                    inside.push(entry.path.into());
                }
            }
            self.may(Way::Read, &path, None).then_some(inside)
        });
        if is_whole {
            Ok((size.into_inner(), files.into_inner()))
        } else {
            Err(Failure::Cancelled)
        }
    }

    /// The folder at `path`, to look for something below it, and Glint's own folders, which aren't among what is there.
    ///
    /// # Errors
    ///
    /// When the code may not look there, or Windows can't.
    pub(super) fn to_search(&self, path: &str) -> Result<(PathBuf, Own), Failure> {
        let held = self.open_for(&[Way::Search], path, FILE_READ_ATTRIBUTES.0)?;
        let (path, _held) = held.ok_or_else(|| gone(path))?;
        // One that can't be read would seem to have nothing in it.
        read_some(&verbatim(&path), 1).map_err(said(&path))?;
        Ok((path, self.own.clone()))
    }

    /// Begins a file, which goes to `path` once it is [whole](Self::finish), and gives its number and where it is until
    /// then. With `over`, it takes the place of a file that is there.
    ///
    /// # Errors
    ///
    /// When the code may not write there, there is too much that it has begun already, or Windows can't.
    pub(super) fn create(&self, path: &str, over: bool, how: Written) -> Result<(u64, String), Failure> {
        let (path, replaces) = self.target(path, over)?;
        if self.now().drafts.len() >= MOST_BEGUN {
            return Err(Failure::Broken(format!(
                "over {MOST_BEGUN} files begun and not finished"
            )));
        }
        let draft = Draft::begin(path.clone(), replaces, how).map_err(said(&path))?;
        let at = into_text(draft.written_at());
        let mut now = self.now();
        if now.given.is_empty() {
            // The last call was over meanwhile, and this would stay.
            drop(now);
            return Err(Failure::Cancelled);
        }
        now.last += 1;
        let number = now.last;
        now.drafts.insert(number, Arc::new(draft));
        Ok((number, at))
    }

    /// Writes `bytes` at the end of what there is of the file with this `number`.
    ///
    /// # Errors
    ///
    /// When there is no such file, or Windows can't.
    pub(super) fn write(&self, number: u64, bytes: &[u8]) -> Result<(), Failure> {
        let draft = self.now().drafts.get(&number).cloned().ok_or_else(no_such_file)?;
        let written = draft.write(bytes).ok_or_else(no_such_file)?;
        written.map_err(said(&draft.path))
    }

    /// Puts the file with this `number` in its place, whole: under another name when it isn't to be written over what is
    /// there.
    ///
    /// # Errors
    ///
    /// When there is no such file, or Windows can't.
    pub(super) fn finish(&self, number: u64) -> Result<Item, Failure> {
        let draft = self.now().drafts.remove(&number).ok_or_else(no_such_file)?;
        let path = draft.put_in_place().map_err(said(&draft.path))?;
        self.made(&path, false).map_err(said(&path))
    }

    /// Nothing comes of the file with this `number`.
    pub(super) fn drop(&self, number: u64) {
        let draft = self.now().drafts.remove(&number);
        drop(draft);
    }

    /// Makes a folder at `path`, or beside what is there under another name.
    ///
    /// # Errors
    ///
    /// When the code may not write there, or Windows can't.
    pub(super) fn make(&self, path: &str) -> Result<Item, Failure> {
        let (path, _) = self.target(path, false)?;
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(refused(&into_text(&path), Way::Add));
        };
        let made = create_numbered_in(&verbatim(folder), name, NewItem::Folder);
        let made = made.map_err(|error| Failure::Said(error.to_string()))?;
        let path = folder.join(made.file_name().unwrap_or(name));
        self.made(&path, true).map_err(said(&path))
    }

    /// Makes a folder that goes once the call `owner` is over, or without one, the last of them.
    ///
    /// # Errors
    ///
    /// When that call is over already, or Windows can't.
    pub(super) fn temporary(&self, owner: Option<u64>) -> Result<Item, Failure> {
        let folder = Temporary::new().map_err(|error| Failure::Said(error.to_string()))?;
        let path = folder.path().to_path_buf();
        let mut now = self.now();
        let is_wanted = owner.map_or(!now.given.is_empty(), |owner| now.given.contains_key(&owner));
        if !is_wanted {
            drop(now);
            return Err(Failure::Cancelled);
        }
        now.temporary.push((owner, folder));
        drop(now);
        self.made(&path, true).map_err(said(&path))
    }

    /// What is at `path`, for something that Glint does with it.
    ///
    /// # Errors
    ///
    /// When the code may not read it, or it isn't there.
    pub(super) fn there(&self, path: &str) -> Result<(PathBuf, Item), Failure> {
        self.found(path, &[Way::Read])
    }

    /// Whether the code may have the item at `path` shown to the person, by what is written there.
    pub(super) fn reaches(&self, path: &str) -> bool {
        let ways = [Way::Read, Way::Add];
        plain(path).is_some_and(|path| ways.into_iter().any(|way| self.may(way, &path, None)))
    }

    /// What is at `path`, to show it to the person. That is for a folder too that the code only puts something in.
    ///
    /// # Errors
    ///
    /// When it is none of the code's business, or isn't there.
    pub(super) fn to_show(&self, path: &str) -> Result<(PathBuf, Item), Failure> {
        let (found, item) = self.found(path, &[Way::Read, Way::Add])?;
        if item.is_folder || self.may(Way::Read, &found, None) {
            Ok((found, item))
        } else {
            Err(refused(path, Way::Read))
        }
    }

    /// What is at `path`, which the code may do one of these with.
    ///
    /// # Errors
    ///
    /// When it may do none of them, or it isn't there.
    fn found(&self, path: &str, ways: &[Way]) -> Result<(PathBuf, Item), Failure> {
        let (path, file) = self
            .open_for(ways, path, FILE_READ_ATTRIBUTES.0)?
            .ok_or_else(|| gone(path))?;
        let item = item(&path, &file).map_err(said(&path))?;
        Ok((path, item))
    }

    /// What the code wants opened for the person: the item at `path`, and whether it is a folder.
    ///
    /// # Errors
    ///
    /// As [`Self::to_show`], or when to open it is to run it.
    pub(super) fn to_open(&self, path: &str) -> Result<(PathBuf, bool), Failure> {
        let (path, item) = self.to_show(path)?;
        if !item.is_folder && !is_opened(&item.name) {
            return Err(Failure::Refused(format!("{}: to open it is to run it", path.display())));
        }
        Ok((path, item.is_folder))
    }

    /// The folder at `path`, for something that the person is asked to have put there. It needn't be there yet, nor the
    /// folders around it: they are made then. The code may read or add something in the one that they are all in.
    ///
    /// # Errors
    ///
    /// When it may neither, there is something else, or no folder can have such a name.
    pub(super) fn folder(&self, path: &str) -> Result<PathBuf, Failure> {
        let target = plain(path).ok_or_else(|| refused(path, Way::Add))?;
        for (above, folder) in target.ancestors().take(MOST_NEW + 1).enumerate() {
            let is_given = |folder: &Path, really: Option<&Path>| {
                self.may(Way::Read, folder, really) || self.may(Way::Add, folder, really)
            };
            // By what is written in it first, as for everything that is opened.
            let given = folder.ancestors().find(|folder| is_given(folder, None));
            let given = given.ok_or_else(|| refused(path, Way::Add))?;
            let place = match options(FILE_READ_ATTRIBUTES.0).open(verbatim(folder)) {
                Ok(file) if is_on_disk(&file) && file.metadata().is_ok_and(|found| found.is_dir()) => {
                    final_path(&file).map_err(said(folder))?
                }
                Ok(_) => return Err(Failure::Broken(format!("{}: no folder", folder.display()))),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    let name = folder.file_name().and_then(OsStr::to_str).unwrap_or_default();
                    if can_name_a_file(name) && !name.ends_with(['.', ' ']) {
                        continue;
                    }
                    return Err(Failure::Broken(format!("{path}: no folder can have this name")));
                }
                Err(error) => return Err(said(folder)(error)),
            };
            // No link on the way leads out of what the code has.
            let base = if given == folder {
                Some(place.clone())
            } else {
                really_at(given)
            };
            let is_in_it = |base: &PathBuf| is_given(given, Some(base)) && place.starts_with(base);
            return if base.as_ref().is_some_and(is_in_it) && !self.own.has(&place) {
                Ok(target)
            } else {
                Err(refused(path, if above == 0 { Way::Read } else { Way::Add }))
            };
        }
        Err(Failure::Broken(format!(
            "{path}: over {MOST_NEW} new folders in one another"
        )))
    }

    /// The file at `path`, open to be read, and how many bytes it has.
    ///
    /// # Errors
    ///
    /// When the code may not read it, it isn't there, or it is a folder. What is only listed isn't downloaded either.
    pub(super) fn contents(&self, path: &str) -> Result<(PathBuf, File, u64), Failure> {
        let (path, file) = self.open(path, GENERIC_READ.0)?.ok_or_else(|| gone(path))?;
        let found = file.metadata().map_err(said(&path))?;
        if found.is_dir() {
            return Err(Failure::Broken(format!("{}: a folder can't be read", path.display())));
        }
        if found.file_attributes() & ONLINE_ONLY != 0 && !self.may(Way::Fetch, &path, None) {
            return Err(refused(&into_text(&path), Way::Fetch));
        }
        Ok((path, file, found.len()))
    }

    /// The file or folder at `path`, opened with this `access`, once it is certain that the code may read it. `None` when
    /// there is nothing.
    ///
    /// # Errors
    ///
    /// When it may not, or Windows can't open it.
    fn open(&self, path: &str, access: u32) -> Result<Option<(PathBuf, File)>, Failure> {
        self.open_for(&[Way::Read], path, access)
    }

    /// The same, once it is certain that the code may do one of these with it.
    ///
    /// # Errors
    ///
    /// As [`Self::open`].
    fn open_for(&self, ways: &[Way], path: &str, access: u32) -> Result<Option<(PathBuf, File)>, Failure> {
        let may = |path: &Path, really: Option<&Path>| ways.iter().any(|way| self.may(*way, path, really));
        let refused = || refused(path, ways.first().copied().unwrap_or(Way::Read));
        let plain = plain(path).filter(|plain| may(plain, None)).ok_or_else(refused)?;
        let file = match once_let_go(|| options(access).open(verbatim(&plain))) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(said(&plain)(error)),
        };
        let place = final_path(&file).map_err(said(&plain))?;
        if is_on_disk(&file) && may(&plain, Some(&place)) {
            Ok(Some((plain, file)))
        } else {
            Err(refused())
        }
    }

    /// Where something that the code writes at `path` goes, once it is certain that it may, and whether it takes the
    /// place of the file there. That is only `over` one, and then this is where the file really is.
    ///
    /// # Errors
    ///
    /// When it may not, or Windows can't look there.
    fn target(&self, path: &str, over: bool) -> Result<(PathBuf, bool), Failure> {
        let plain = plain(path).ok_or_else(|| refused(path, Way::Add))?;
        let (Some(folder), Some(name)) = (plain.parent(), plain.file_name().and_then(OsStr::to_str)) else {
            return Err(refused(path, Way::Add));
        };
        if !can_name_a_file(name) || name.ends_with(['.', ' ']) {
            return Err(Failure::Broken(format!("{path}: no file can have this name")));
        }
        if is_loaded(name) || is_for_agents(name) {
            let why = "no plugin writes programs, shortcuts or what Windows and agents read by themselves";
            return Err(Failure::Refused(format!("{path}: {why}")));
        }
        let way = if over { Way::Replace } else { Way::Add };
        let can_add = self.may(Way::Add, folder, None);
        let can_replace = over && self.may(way, &plain, None);
        if !can_add && !can_replace {
            return Err(refused(path, way));
        }
        if over {
            match options(FILE_READ_ATTRIBUTES.0).open(verbatim(&plain)) {
                Ok(file) => {
                    let place = final_path(&file).map_err(said(&plain))?;
                    let is_file = is_on_disk(&file) && file.metadata().is_ok_and(|found| found.is_file());
                    if !is_file || !self.may(way, &plain, Some(&place)) {
                        return Err(refused(path, way));
                    }
                    // Not a link to it, which would be what is replaced.
                    let path = real(&verbatim(&plain)).map_err(said(&plain))?;
                    return Ok((path, true));
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(said(&plain)(error)),
            }
        }
        if !can_add {
            return Err(refused(path, way));
        }
        let held = options(FILE_READ_ATTRIBUTES.0).open(verbatim(folder));
        let place = held.and_then(|held| final_path(&held)).map_err(said(folder))?;
        if !self.may(Way::Add, folder, Some(&place)) {
            return Err(refused(path, way));
        }
        Ok((plain, false))
    }

    /// Whether the code may do this with the item at `path`, by what is written there and, once that is known, by where it
    /// `really` is.
    fn may(&self, way: Way, path: &Path, really: Option<&Path>) -> bool {
        if really.is_some_and(|really| self.own.has(really)) {
            return false;
        }
        let lower = in_lower_case(path);
        let mut now = self.now();
        let Some(near) = now.near(&lower) else {
            return false;
        };
        if near.shown.is_empty() {
            // Nobody knows which of them it is for.
            now.looked_beside.extend(near.beside_shown.iter().map(|(call, _)| call));
        }
        drop(now);
        let has = |grant: Grant| self.may.contains(&grant);
        let is_in = |places: &[Arc<Place>]| places.iter().any(|place| place.has(&lower, really, way == Way::Add));
        let is_named = |grant: &Grant| matches!(grant, Grant::Read(Read::At(place)) if is_at(&lower, place));
        let is_written = || {
            has(Grant::Write(Write::Chosen)) && is_in(&near.chosen)
                || has(Grant::Write(Write::Picked)) && is_in(&near.picked)
        };
        // What it has made is its own, for all of these.
        is_in(&near.made)
            || match way {
                Way::Read | Way::Fetch | Way::Search => {
                    let is_near = |place: &Arc<Place>| place.is_near(&lower, really);
                    let is_beside_shown = || near.beside_shown.iter().any(|(_, place)| is_near(place));
                    has(Grant::Read(Read::Chosen)) && is_in(&near.chosen)
                        || way != Way::Search && has(Grant::Read(Read::Beside)) && near.beside.iter().any(is_near)
                        || has(Grant::Read(Read::Picked)) && is_in(&near.picked)
                        || way != Way::Fetch && has(Grant::Read(Read::Shown)) && is_in(&near.shown)
                        // Whoever looks at a folder waits for no download.
                        || way == Way::Read
                            && has(Grant::Read(Read::Shown))
                            && has(Grant::Read(Read::Beside))
                            && is_beside_shown()
                        || self.may.iter().any(is_named)
                }
                Way::Add => {
                    let is_beside = || near.beside.iter().any(|place| place.is_in(&lower, really));
                    has(Grant::Write(Write::Beside)) && (is_beside() || is_in(&near.chosen)) || is_written()
                }
                Way::Replace => is_written(),
            }
    }

    /// What the code made at `path` is its own until its commands are over: to read, and to write anew.
    ///
    /// # Errors
    ///
    /// When it is gone already.
    fn made(&self, path: &Path, is_folder: bool) -> io::Result<Item> {
        let file = options(FILE_READ_ATTRIBUTES.0).open(verbatim(path))?;
        let place = Place::new(path.to_path_buf(), is_folder);
        place.real.get_or_init(|| final_path(&file).unwrap_or_default());
        self.now().made.add(place);
        item(path, &file)
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Own {
    /// Whether one of them is or has what `really` is at this path.
    fn has(&self, really: &Path) -> bool {
        self.0.iter().any(|own| really.starts_with(own))
    }

    /// Whether the folder at `path` is one of them.
    pub(super) fn is_one(&self, path: &Path) -> bool {
        let name = path.file_name().map(OsStr::to_ascii_lowercase);
        // Hardly any other is called that, and it isn't cheap to find out where one really is.
        let mut named = self.0.iter().filter_map(|own| own.file_name());
        named.any(|own| Some(own.to_ascii_lowercase()) == name) && really_at(path).is_some_and(|path| self.has(&path))
    }
}

/// What the code has near a path.
#[derive(Debug)]
struct Near {
    /// What it was given that the path is or may lie in, by how that was given.
    chosen: Vec<Arc<Place>>,
    shown: Vec<Arc<Place>>,
    /// Something that was chosen in the folder at the path, or in one of those that the path can be beside.
    beside: Vec<Arc<Place>>,
    /// The same of what is shown, with the number of the call.
    beside_shown: Vec<(u64, Arc<Place>)>,
    /// What was picked, likewise, and what the code has made.
    picked: Vec<Arc<Place>>,
    made: Vec<Arc<Place>>,
}

impl Now {
    /// What there is near the path `lower`, which is in lower case. `None` when no call is under way.
    fn near(&self, lower: &Path) -> Option<Near> {
        if self.given.is_empty() {
            return None;
        }
        let given = |wanted: How| {
            let given = self.given.iter().filter(move |(_, (how, _))| *how == wanted);
            given.map(|(call, (_, places))| (*call, places))
        };
        let around = |how| given(how).flat_map(|(_, places)| places.around(lower)).collect();
        let beside = |how| given(how).flat_map(|(call, places)| places.beside(lower).map(move |place| (call, place)));
        Some(Near {
            chosen: around(How::Chosen),
            shown: around(How::Shown),
            beside: beside(How::Chosen).map(|(_, place)| place).collect(),
            beside_shown: beside(How::Shown).collect(),
            picked: self.picked.around(lower).collect(),
            made: self.made.around(lower).collect(),
        })
    }
}

/// What the code is told when it may not do this with what is at `path`.
fn refused(path: &str, way: Way) -> Failure {
    let what = match way {
        Way::Read => "read it",
        Way::Fetch => "read it, as its contents are only online and would have to be downloaded",
        Way::Search => "look through all that is in it",
        Way::Add => "add anything there",
        Way::Replace => "write it",
    };
    Failure::Refused(format!("{path}: nothing in \"may\" lets the plugin {what}"))
}

/// What Windows said about the item at `path`, as the person reads it.
fn said(path: &Path) -> impl Fn(io::Error) -> Failure {
    let name = into_text(path.file_name().unwrap_or(path.as_os_str()));
    move |error| Failure::Said(format!("{name}: {}", file_error(&error)))
}

/// There is nothing at `path`.
fn gone(path: &str) -> Failure {
    said(Path::new(path))(io::ErrorKind::NotFound.into())
}

/// The folder at `path`, for a program to run in. That needs no right to read it: a program reads what it wants wherever
/// it runs.
///
/// # Errors
///
/// When there is no such folder.
pub(super) fn to_run_in(path: &str) -> Result<PathBuf, Failure> {
    let no_folder = || Failure::Broken(format!("{path}: no folder"));
    let plain = plain(path).ok_or_else(no_folder)?;
    let folder = options(FILE_READ_ATTRIBUTES.0).open(verbatim(&plain));
    let is_folder = folder.and_then(|folder| Ok(folder.metadata()?.is_dir()));
    if is_folder.map_err(said(&plain))? {
        Ok(plain)
    } else {
        Err(no_folder())
    }
}

fn no_such_file() -> Failure {
    Failure::Broken("no file with this number is being written".into())
}

#[cfg(test)]
mod tests;
