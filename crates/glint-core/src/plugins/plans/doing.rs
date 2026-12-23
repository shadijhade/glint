//! Does what the person agreed to have done with their files, by Glint's own operations. Nothing is replaced, nothing is
//! deleted for good unless they let Windows do that, and all of it can be taken back.
//!
//! Steps of one kind that follow each other are done together, as far as none of them is about something that another one
//! takes elsewhere.

use super::places::Places;
use crate::batch_rename::{self, RenamePair, batch_rename};
use crate::fsx::{self, NewItem, numbered};
use crate::host::Window;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::host::ipc::Channel;
use crate::marks::carry::Uncarried;
use crate::plugins::files::{in_lower_case, verbatim};
use crate::plugins::wish::{Deed, Step};
use crate::said;
use crate::shell::{self, Back, Confirmation, Deleting, Done, FileOp, Mover, Performed, file_op};
use glint_model::english;
use glint_model::paths::into_text;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsStr;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::{fs, io, mem};

/// The most items that are recycled, moved or copied at once. It can be stopped before the next ones.
const MOST_AT_ONCE: usize = 500;

/// The most numbers that are tried for a name that is taken.
const MOST_NUMBERS: u32 = 100_000;

/// What was done of a plan.
#[derive(Debug, Default)]
pub struct Carried {
    /// The numbers of the steps that were done, in the order of the plan.
    pub done: Vec<usize>,
    /// What that was, one after another. It is taken back from the last one on.
    pub changes: Vec<Change>,
    /// The items whose marks didn't come along.
    pub uncarried: Vec<Uncarried>,
    /// What went wrong, if anything did.
    pub trouble: Option<String>,
}

/// Something that was done for several steps at once.
#[derive(Debug)]
pub enum Change {
    /// These folders were made for others to go to, each before those in it.
    Made(Vec<PathBuf>),
    /// Items have other names. These pairs give them back those they had.
    Renamed(Vec<RenamePair>),
    /// Items are elsewhere.
    Moved(Vec<Done>),
    /// There is another one like each of these items.
    Copied(Vec<Done>),
    /// Items are in the recycle bin.
    Recycled(Vec<Done>),
}

/// Why a step can't be done.
#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("{}: {}", .0, said(english!("It isn't there anymore."), &[]))]
    Gone(String),
    #[error("{}", said(english!("“{path}” can't go into itself"), &[("path", .0)]))]
    IntoItself(String),
    #[error("{path}: {}", fsx::file_error(error))]
    NoFolder { path: String, error: io::Error },
    #[error(transparent)]
    NoName(#[from] fsx::Error),
    #[error(transparent)]
    Shell(#[from] shell::Error),
    #[error(transparent)]
    Rename(#[from] batch_rename::Error),
    #[error(transparent)]
    Join(#[from] JoinError),
}

/// Does the `steps` that the person agreed to, each with its number in the plan, one after another. `at` hears how many
/// are done, and `stop` keeps the next ones from being begun. What Windows asks meanwhile, it asks over `window`, and
/// `mover` says who moves what is small.
///
/// It ends with the first step that can't be done, since what follows can depend on that.
pub async fn carry_out(
    window: Window,
    steps: Vec<(usize, Step)>,
    mover: Mover,
    stop: &AtomicBool,
    at: &Channel<usize>,
) -> Carried {
    let operate = move |op| file_op(window.clone(), op, mover);
    carry_out_by(operate, steps, stop, at).await
}

/// [`carry_out`] with file operations that `operate` does.
async fn carry_out_by<F>(
    operate: impl Fn(FileOp) -> F,
    steps: Vec<(usize, Step)>,
    stop: &AtomicBool,
    at: &Channel<usize>,
) -> Carried
where
    F: Future<Output = Result<Performed, shell::Error>>,
{
    let mut left = VecDeque::from(steps);
    let mut under_way = UnderWay::default();
    while !left.is_empty() && !stop.load(Ordering::Relaxed) {
        let goes_on = match Group::first_of(&mut left, &under_way.places) {
            Ok(group) => under_way.does(group, &operate).await,
            Err(why) => Err(why),
        };
        // Nobody may listen any more.
        let _ = at.send(under_way.carried.done.len());
        match goes_on {
            Ok(true) => {}
            Ok(false) => break,
            Err(why) => {
                under_way.carried.trouble = Some(why.to_string());
                break;
            }
        }
    }
    let mut carried = under_way.carried;
    carried.done.sort_unstable();
    carried
}

/// Removes `folders`, which were made for a plan ([`Change::Made`]), as far as they are empty again.
///
/// # Errors
///
/// When Windows can't remove an empty one. The others are gone.
pub async fn remove_made(folders: Vec<PathBuf>) -> Result<(), fsx::Error> {
    spawn_blocking(move || {
        let mut trouble = None;
        for folder in folders.iter().rev() {
            match fs::remove_dir(verbatim(folder)) {
                Err(error) if !matches!(error.kind(), ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty) => {
                    trouble.get_or_insert(error);
                }
                _ => {}
            }
        }
        trouble.map_or(Ok(()), |error| Err(fsx::Error::Folder(error)))
    })
    .await?
}

/// An item of a step.
#[derive(Debug)]
struct One {
    /// The step's number.
    number: usize,
    /// Where the item was when the plan was made, and where it is now.
    path: PathBuf,
    now: PathBuf,
    kind: NewItem,
    what: Deed,
    /// The folder that it goes to, if it goes to one, as that is called now.
    to: Option<PathBuf>,
}

impl One {
    /// The step of the number `number`, in which the items are where `places` says.
    ///
    /// # Errors
    ///
    /// When the item or the folder that it goes to isn't there, or is one in the other.
    fn new(number: usize, step: &Step, places: &Places) -> Result<Self, Error> {
        let now = |path: &Path| places.now(path).ok_or_else(|| Error::Gone(name_of(path)));
        let to = match &step.what {
            Deed::Move(folder) | Deed::Copy(folder) => {
                if places.is_in(folder, &step.path) {
                    return Err(Error::IntoItself(name_of(&step.path)));
                }
                Some(now(folder)?)
            }
            Deed::Recycle | Deed::Rename(_) => None,
        };
        Ok(Self {
            number,
            now: now(&step.path)?,
            path: step.path.clone(),
            kind: if step.is_folder { NewItem::Folder } else { NewItem::File },
            what: step.what.clone(),
            to,
        })
    }

    /// The name that it is to have.
    fn wanted(&self) -> &OsStr {
        match &self.what {
            Deed::Rename(name) => OsStr::new(name),
            _ => self.now.file_name().unwrap_or_default(),
        }
    }

    /// Whether it is where it is to be, and called so.
    fn is_there(&self) -> bool {
        let is_same = |folder: &Path, to: &PathBuf| in_lower_case(folder) == in_lower_case(to);
        let is_in = |to| self.now.parent().is_some_and(|folder| is_same(folder, to));
        !matches!(self.what, Deed::Copy(_)) && self.now.file_name() == Some(self.wanted()) && self.to.iter().all(is_in)
    }
}

/// Items that are done with together.
#[derive(Debug, Default)]
struct Group {
    ones: Vec<One>,
    /// Where they are, and each folder that one of them is in or goes to, in lower case.
    items: HashSet<PathBuf>,
    around: HashSet<PathBuf>,
}

impl Group {
    /// The first of the steps that are `left`, with those after it that can be done at the same time.
    ///
    /// # Errors
    ///
    /// Why the first one can't be done.
    fn first_of(left: &mut VecDeque<(usize, Step)>, places: &Places) -> Result<Self, Error> {
        let mut group = Self::default();
        while let Some((number, step)) = left.front() {
            if !group.has_room_for(&step.what) {
                break;
            }
            match One::new(*number, step, places) {
                Ok(one) if group.can_have(&one) => group.add(one),
                // It has its turn once these are done.
                _ if !group.ones.is_empty() => break,
                Ok(one) => group.add(one),
                Err(why) => return Err(why),
            }
            left.pop_front();
        }
        Ok(group)
    }

    /// Whether `what` is of the same kind, and there aren't too many yet. Names are changed all at once, as they can go
    /// from one item to another.
    fn has_room_for(&self, what: &Deed) -> bool {
        let is_same = |one: &One| mem::discriminant(&one.what) == mem::discriminant(what);
        let is_full = self.ones.len() == MOST_AT_ONCE && !matches!(what, Deed::Rename(_));
        self.ones.first().is_none_or(is_same) && !is_full
    }

    /// Whether neither `one` nor the folder that it goes to is taken elsewhere by the others, nor one of theirs by it.
    fn can_have(&self, one: &One) -> bool {
        let is_still = |path: &Path| {
            let lower = in_lower_case(path);
            !lower.ancestors().any(|above| self.items.contains(above))
        };
        is_still(&one.now) && one.to.as_deref().is_none_or(is_still) && !self.around.contains(&in_lower_case(&one.now))
    }

    fn add(&mut self, one: One) {
        let lower = in_lower_case(&one.now);
        let to = one.to.as_deref().map(in_lower_case);
        for folder in lower.ancestors().skip(1).chain(to.iter().flat_map(|to| to.ancestors())) {
            if !self.around.contains(folder) {
                self.around.insert(folder.to_path_buf());
            }
        }
        self.items.insert(lower);
        self.ones.push(one);
    }

    /// Finds a name for each, and makes the folders that they go to. These are noted in `made`, also when it fails.
    ///
    /// # Errors
    ///
    /// When there is no free name, or a folder can't be made.
    fn prepare(self, made: &mut Vec<PathBuf>) -> Result<Vec<Goes>, Error> {
        let mut names = Names::default();
        let is_renamed = |one: &&One| matches!(one.what, Deed::Rename(_)) && !one.is_there();
        names.freed = self
            .ones
            .iter()
            .filter(is_renamed)
            .map(|one| in_lower_case(&one.now))
            .collect();
        let mut folders = HashSet::new();
        self.ones
            .into_iter()
            .map(|one| {
                let folder = one.to.as_deref().or_else(|| one.now.parent());
                let to = match folder {
                    Some(folder) if !one.is_there() => {
                        if folders.insert(folder.to_path_buf()) {
                            make(folder, made)?;
                        }
                        names.free_in(folder, one.wanted(), one.kind)?
                    }
                    _ => one.now.clone(),
                };
                Ok(Goes { one, to })
            })
            .collect()
    }
}

/// An item, and the path that it gets.
struct Goes {
    one: One,
    to: PathBuf,
}

impl Goes {
    /// It, as Glint's operations are given where something goes.
    fn back(&self) -> Option<Back> {
        Some(Back {
            path: self.one.now.clone(),
            folder: self.to.parent()?.to_path_buf(),
            name: self.to.file_name()?.to_os_string(),
        })
    }
}

/// The names that several items get at once.
#[derive(Default)]
struct Names {
    /// Paths that are free once the items which have them now get others, and those that are given away, in lower case.
    freed: HashSet<PathBuf>,
    given: HashSet<PathBuf>,
    /// The number to go on with for a path that was taken.
    next: HashMap<PathBuf, u32>,
}

impl Names {
    /// A path in `folder` for an item of this `kind` that is to be called `wanted`. It has a number when that is taken.
    ///
    /// # Errors
    ///
    /// When too many numbers are taken as well.
    fn free_in(&mut self, folder: &Path, wanted: &OsStr, kind: NewItem) -> Result<PathBuf, fsx::Error> {
        let next = self.next.entry(in_lower_case(&folder.join(wanted))).or_insert(1);
        while *next < MOST_NUMBERS {
            let path = folder.join(numbered(wanted, kind, *next));
            *next += 1;
            let lower = in_lower_case(&path);
            if !self.given.contains(&lower) && (self.freed.contains(&lower) || !exists(&path)) {
                self.given.insert(lower);
                return Ok(path);
            }
        }
        Err(fsx::Error::NoFreeName)
    }
}

/// Whether there is something at `path`.
fn exists(path: &Path) -> bool {
    fsx::stat(&verbatim(path)).is_some()
}

/// Makes `folder` and those around it that aren't there, and notes them in `made`.
///
/// # Errors
///
/// When Windows can't.
fn make(folder: &Path, made: &mut Vec<PathBuf>) -> Result<(), Error> {
    let missing: Vec<&Path> = folder.ancestors().take_while(|folder| !exists(folder)).collect();
    for folder in missing.into_iter().rev() {
        fs::create_dir(verbatim(folder)).map_err(|error| Error::NoFolder {
            path: into_text(folder),
            error,
        })?;
        made.push(folder.to_path_buf());
    }
    Ok(())
}

/// What the person knows the item at `path` by.
fn name_of(path: &Path) -> String {
    into_text(path.file_name().unwrap_or(path.as_os_str()))
}

/// A plan of which some steps are done.
#[derive(Default)]
struct UnderWay {
    places: Places,
    carried: Carried,
}

impl UnderWay {
    /// Does the steps of `group`. Whether the next ones are to be done.
    ///
    /// # Errors
    ///
    /// Why some of them couldn't be done. What was done until then is noted.
    async fn does<F>(&mut self, group: Group, operate: &impl Fn(FileOp) -> F) -> Result<bool, Error>
    where
        F: Future<Output = Result<Performed, shell::Error>>,
    {
        let Some(what) = group.ones.first().map(|one| one.what.clone()) else {
            return Ok(true);
        };
        if what == Deed::Recycle {
            let paths = group.ones.iter().map(|one| one.now.clone()).collect();
            let op = FileOp::Delete {
                paths,
                how: Deleting::ToRecycleBin,
                confirm: Confirmation::Skip,
            };
            return self.operates(operate(op).await, group.ones, Change::Recycled);
        }
        let prepared = spawn_blocking(move || {
            let mut made = Vec::new();
            (group.prepare(&mut made), made)
        });
        let (goes, made) = prepared.await?;
        if !made.is_empty() {
            self.carried.changes.push(Change::Made(made));
        }
        let (stay, go): (Vec<Goes>, Vec<Goes>) = goes?.into_iter().partition(|goes| goes.to == goes.one.now);
        self.carried.done.extend(stay.iter().map(|goes| goes.one.number));
        if go.is_empty() {
            return Ok(true);
        }
        if let Deed::Rename(_) = what {
            let pairs = go.iter().map(|goes| RenamePair {
                from: into_text(&goes.one.now),
                to: into_text(&goes.to),
            });
            let renamed = batch_rename(pairs.collect()).await?;
            self.carried.changes.push(Change::Renamed(renamed.undo_ops));
            for goes in go {
                self.places
                    .renamed(&goes.one.path, goes.to.file_name().unwrap_or_default());
                self.carried.done.push(goes.one.number);
            }
            return Ok(true);
        }
        let items = go.iter().filter_map(Goes::back).collect();
        let ones = go.into_iter().map(|goes| goes.one).collect();
        if let Deed::Copy(_) = what {
            self.operates(operate(FileOp::CopyInto { items }).await, ones, Change::Copied)
        } else {
            self.operates(operate(FileOp::MoveBack { items }).await, ones, Change::Moved)
        }
    }

    /// Notes what an operation did with `ones`, which is the `change` that is made of it. Whether the next steps are to be
    /// done: not when the person said no to one of Windows' questions.
    ///
    /// # Errors
    ///
    /// Why the operation didn't do all of it.
    fn operates(
        &mut self,
        performed: Result<Performed, shell::Error>,
        ones: Vec<One>,
        change: fn(Vec<Done>) -> Change,
    ) -> Result<bool, Error> {
        let (items, goes_on) = match performed {
            Ok(performed) => {
                self.carried.uncarried.extend(performed.uncarried);
                (performed.items, Ok(performed.completed))
            }
            Err(shell::Error::Incomplete { done, error }) => (done, Err(*error)),
            Err(error) => (Vec::new(), Err(error)),
        };
        let mut ones: HashMap<PathBuf, One> = ones.into_iter().map(|one| (one.now.clone(), one)).collect();
        for done in &items {
            // What went along with one of them isn't a step.
            let Some(one) = ones.remove(&done.from) else { continue };
            match (&one.what, &done.to) {
                (Deed::Move(folder), Some(to)) => {
                    self.places.moved(&one.path, folder, to.file_name().unwrap_or_default());
                }
                (Deed::Recycle, _) if done.to.is_some() || !exists(&done.from) => self.places.gone(&one.path),
                (Deed::Copy(_), Some(_)) => {}
                _ => continue,
            }
            self.carried.done.push(one.number);
        }
        let kept: Vec<Done> = items.into_iter().filter(|done| done.to.is_some()).collect();
        if !kept.is_empty() {
            self.carried.changes.push(change(kept));
        }
        match goes_on {
            Ok(goes_on) => Ok(goes_on),
            // These stay where they are, and nobody is asked whether they are to be deleted for good.
            Err(error) if error.too_big().is_some() => {
                self.carried.trouble.get_or_insert_with(|| error.to_string());
                Ok(true)
            }
            Err(error) => Err(error.into()),
        }
    }
}

#[cfg(test)]
mod tests;
