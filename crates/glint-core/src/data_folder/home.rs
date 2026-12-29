//! The usual folders of one person's Glint, and the file that says where its data is.

use super::copying::{COPYING, recycle};
use super::lock::{LOCK, take, take_file};
use super::{Error, Finished, Place, Plan, is_there};
use crate::fsx::{tidy, write_whole};
use crate::host::IDENTIFIER;
use crate::recycle::has_no_bin;
use glint_model::paths::{into_text, path_key};
use glint_model::store::parse_persisted;
use glint_win::process;
use glint_win::volumes;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io;
use std::ops::ControlFlow;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The file that says where the data is. It is in the usual local folder, and beside the program as well where that is
/// on another drive: a PC whose C: is put back as it was at every start keeps what is on its other drives.
pub(super) const FILE: &str = "data-folder.json";
/// The file whose open handle says that a Glint is finishing a move.
pub(super) const FINISHING: &str = "data-folder.lock";
/// The folder made in one that has other things in it.
pub(super) const NAME: &str = "Glint data";
/// The saved state, in the data.
pub(super) const STATE: &str = "state.json";

/// What of the data is in the roaming one of the two usual folders, by the names at its top, besides the saved state
/// and what is made while that is written (`state.json`, `state.corrupt-….json`). All else is in the local one.
const ROAMING: [&str; 5] = [
    "updater.json",
    "plugins",
    "plugin-data",
    // The theme that is open as a file, and the one before it.
    "theme.json",
    "theme.before.json",
];

/// The rest of the data, by the names at its top. What is named neither here nor above is copied all the same, but it
/// stays where data is deleted: somebody can have put a file of their own there.
const LOCAL: [&str; 31] = [
    "gallery-dates.json",
    "gallery-geo.json",
    "gallery-meta.bin",
    "imports",
    "marks-settled.json",
    "marks.jsonl",
    "marks.jsonl.lock",
    "panics.log",
    "panics.old.log",
    "plugin-agents",
    "plugin-market",
    "plugin-thumbnails",
    "recent.jsonl",
    "recent.jsonl.lock",
    "shares.json",
    "startup.json",
    "themes-whole",
    "themes.json",
    "themes.tag",
    "tools",
    "updates",
    "window.json",
    "xyplorer.json",
    "xyplorer.json.bad",
    // What isn't copied.
    COPYING,
    LOCK,
    "EBWebView",
    "models",
    "plugin-engine",
    // A portable copy's own.
    "pcs.json",
    "temp",
];

/// How the names end of what is made while a file is written. One that stays was cut short.
const UNFINISHED: &str = ".glint-tmp";

/// Where one person's Glint can have its data, and where it is written down.
#[derive(Clone, Debug)]
pub(super) struct Home {
    /// `%APPDATA%\com.shado.shadui-ripgrep`
    pub(super) roaming: PathBuf,
    /// `%LOCALAPPDATA%\com.shado.shadui-ripgrep`
    pub(super) local: PathBuf,
    /// The program's folder, where it is on another drive than those.
    pub(super) program: Option<PathBuf>,
    /// Moves items to the Recycle Bin. The tests' items don't go to the person's.
    pub(super) recycle: fn(Vec<PathBuf>) -> Result<(), Error>,
}

/// What is written down for one person. Without a file, that is [`Place::Usual`] and nothing else.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Entry {
    /// Where the data is.
    pub(super) place: Place,
    /// The move that the next start finishes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) next: Option<Next>,
    /// Where the data was before the last move and still is as well, until the person says what becomes of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) left: Option<Place>,
    /// When this was written, in milliseconds since 1970. The later of two is the one that counts.
    pub(super) when: u64,
}

/// A move that was begun.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Next {
    /// Where the data goes.
    pub(super) place: Place,
    /// How far it has come.
    pub(super) step: Step,
    /// The Glint that began it, by its process id. It may change its data until it ends.
    pub(super) by: u32,
}

/// How far a move has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Step {
    /// The data is being copied. When that Glint has ended, it was cut short.
    Copying,
    /// The data is copied, but for what has changed since.
    Copied,
    /// Nothing is copied: the data that is there is used from then on.
    Found,
}

impl Home {
    /// Those of this copy. None when it has no say in where its data is, or Windows doesn't name the folders.
    pub(super) fn of_this_copy() -> Option<Self> {
        if crate::portable::is_portable() || crate::packaged() {
            return None;
        }
        let usual = |var| Some(PathBuf::from(std::env::var_os(var)?).join(IDENTIFIER));
        let local = usual("LOCALAPPDATA")?;
        let program = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf))
            .filter(|program| drive(program) != drive(&local));
        Some(Self {
            roaming: usual("APPDATA")?,
            local,
            program,
            recycle,
        })
    }

    /// The folders that `place` is.
    pub(super) fn folders<'a>(&'a self, place: &'a Place) -> Vec<&'a Path> {
        match place {
            Place::Usual => vec![&self.roaming, &self.local],
            Place::Chosen(folder) => vec![folder],
        }
    }

    /// Where the item of the data is at `place` that is at `inside` of it.
    pub(super) fn at(&self, place: &Place, inside: impl AsRef<Path>) -> PathBuf {
        let inside = inside.as_ref();
        let folder = match place {
            Place::Chosen(folder) => folder,
            Place::Usual if inside.iter().next().is_some_and(is_roaming) => &self.roaming,
            Place::Usual => &self.local,
        };
        folder.join(inside)
    }

    /// Whether data of Glint's is at `place`, all of it.
    pub(super) fn has_data(&self, place: &Place) -> bool {
        let state = self.at(place, STATE);
        !self.is_unfinished(place)
            && match place {
                Place::Usual => state.exists(),
                // Other programs have files of that name as well.
                Place::Chosen(folder) => {
                    folder.join(LOCK).exists()
                        || fs::read_to_string(state).is_ok_and(|state| parse_persisted(&state).is_some())
                }
            }
    }

    /// Whether a copy of the data that was never finished is at `place`.
    pub(super) fn is_unfinished(&self, place: &Place) -> bool {
        self.at(place, COPYING).exists()
    }

    /// The files that say where the data is.
    fn files(&self) -> impl Iterator<Item = PathBuf> {
        [&self.local]
            .into_iter()
            .chain(&self.program)
            .map(|folder| folder.join(FILE))
    }

    /// Whom an entry is for. A program's folder can be several people's, and one that is on a stick several PCs'.
    fn key(&self) -> String {
        path_key(&into_text(&self.local))
    }

    /// What is written down.
    pub(super) fn read(&self) -> Entry {
        self.files()
            .filter_map(|file| entries(&file).remove(&self.key()))
            .max_by_key(|entry| entry.when)
            .unwrap_or_default()
    }

    /// Writes `entry` down.
    ///
    /// # Errors
    ///
    /// When it can't be written in the usual local folder.
    pub(super) fn write(&self, entry: Entry) -> io::Result<()> {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default();
        let entry = Entry {
            when: u64::try_from(now.as_millis()).unwrap_or(u64::MAX),
            ..entry
        };
        let write = |file: &Path| {
            let mut entries = entries(file);
            entries.insert(self.key(), entry.clone());
            write_whole(file, &serde_json::to_vec_pretty(&entries)?)
        };
        fs::create_dir_all(&self.local)?;
        write(&self.local.join(FILE))?;
        if let Some(program) = &self.program
            && let Err(error) = write(&program.join(FILE))
        {
            // A program's folder can be an administrator's.
            crate::crash::note(format_args!(
                "where the data is isn't written beside the program: {error}"
            ));
        }
        Ok(())
    }

    /// Forgets all that is written down for this person.
    pub(super) fn forget(&self) {
        for file in self.files() {
            let mut entries = entries(&file);
            if entries.remove(&self.key()).is_none() {
                continue;
            }
            tidy(if entries.is_empty() {
                fs::remove_file(&file)
            } else {
                serde_json::to_vec_pretty(&entries)
                    .map_err(io::Error::from)
                    .and_then(|entries| write_whole(&file, &entries))
            });
        }
    }

    /// What it takes to move the data from `from` to the place `picked`.
    ///
    /// # Errors
    ///
    /// When the data can't go there or can't be read.
    pub(super) fn plan(&self, from: &Place, picked: Place, scoops: Option<&Path>) -> Result<Plan, Error> {
        let to = match picked {
            Place::Usual => Place::Usual,
            Place::Chosen(folder) => self.place_in(folder)?,
        };
        let folders = |place| self.folders(place).into_iter().map(real).collect::<Vec<_>>();
        let (old, new) = (folders(from), folders(&to));
        if old == new {
            return Err(Error::Same);
        }
        // Everything in the usual folders is taken for data of Glint's there.
        let usual = folders(&Place::Usual);
        let taken = if to == Place::Usual { &[][..] } else { &usual };
        let nested = |new: &PathBuf| {
            let mut others = old.iter().chain(taken);
            others.any(|old| old.starts_with(new) || new.starts_with(old))
        };
        if new.iter().any(nested) {
            return Err(Error::Nested);
        }
        if scoops.is_some_and(|scoops| new.iter().any(|new| new.starts_with(real(scoops)))) {
            return Err(Error::Scoops);
        }
        if let Place::Chosen(folder) = &to
            && folder.join(LOCK).exists()
            && matches!(take(folder, Duration::ZERO), Ok(None))
        {
            return Err(Error::InUse);
        }
        // There is nothing to copy while its drive is unplugged.
        let is_there = match from {
            Place::Usual => true,
            Place::Chosen(folder) => is_there(folder),
        };
        Ok(Plan {
            has_data: self.has_data(&to),
            is_old: self.read().left.is_some_and(|left| left == to),
            has_bin: !self
                .folders(&to)
                .into_iter()
                .any(|folder| has_no_bin(&into_text(folder))),
            bytes: is_there.then(|| self.size(from)).transpose()?,
            free: self.free(&to),
            to,
        })
    }

    /// Where the data goes when the person picks `folder`: there when nothing else is in it, or in a folder of its own
    /// there.
    ///
    /// # Errors
    ///
    /// When it can't be written down, or that folder has other things in it.
    fn place_in(&self, folder: PathBuf) -> Result<Place, Error> {
        if folder.to_str().is_none() {
            return Err(Error::Unnamable);
        }
        if self
            .folders(&Place::Usual)
            .into_iter()
            .any(|usual| real(usual) == real(&folder))
        {
            return Ok(Place::Usual);
        }
        let is_a_drive = folder.parent().is_none();
        let own = Place::Chosen(folder.join(NAME));
        let picked = Place::Chosen(folder);
        [picked, own]
            .into_iter()
            .skip(usize::from(is_a_drive))
            .find(|place| self.has_data(place) || self.is_free(place))
            .ok_or(Error::Occupied)
    }

    /// Whether nothing is at `place` but what is left there of a copy that was never finished.
    fn is_free(&self, place: &Place) -> bool {
        let copied = self.noted(place).unwrap_or_default();
        let is_of_it = |name: &OsStr| name == COPYING || copied.keys().any(|inside| inside.starts_with(name));
        self.folders(place)
            .into_iter()
            .all(|folder| match fs::read_dir(folder) {
                Ok(mut entries) => entries.all(|entry| entry.is_ok_and(|entry| is_of_it(&entry.file_name()))),
                Err(error) => error.kind() == io::ErrorKind::NotFound,
            })
    }

    /// The bytes that are free for the data at `place`. None when Windows doesn't say.
    fn free(&self, place: &Place) -> Option<u64> {
        let folder = *self.folders(place).last()?;
        let there = folder.ancestors().find(|above| above.is_dir())?;
        Some(volumes::space(there).ok()?.available)
    }

    /// Finishes the move that was begun, once the Glint that began it has ended. None when there is nothing to finish.
    pub(super) fn finish(&self) -> Option<Finished> {
        self.read().next?;
        // Two starts at once: the second goes on when the first is done, and finds nothing left to do.
        let one_at_a_time = take_file(&self.local.join(FINISHING), Duration::from_secs(60));
        let finished = self.finish_alone();
        drop(one_at_a_time);
        tidy(fs::remove_file(self.local.join(FINISHING)));
        finished
    }

    /// [`Self::finish`], while no other start does the same.
    fn finish_alone(&self) -> Option<Finished> {
        let mut entry = self.read();
        let next = entry.next.take()?;
        if is_running(next.by) {
            return None;
        }
        if next.step == Step::Copying {
            self.take_back(&next.place);
            tidy(self.write(entry));
            return None;
        }
        // The usual folders can have been put back as they were before that, with their drive. What was copied is
        // newer.
        let was_put_back = entry.place == Place::Usual
            && entries(&self.local.join(FILE))
                .get(&self.key())
                .is_none_or(|kept| kept.when != entry.when);
        let copied = next.step == Step::Copied;
        let arrived = if copied {
            self.copy_rest((!was_put_back).then_some(&entry.place), &next.place)
        } else if next.place == Place::Usual || self.has_data(&next.place) {
            Ok(())
        } else {
            Err(Error::Gone)
        };
        let done = arrived.and_then(|()| {
            if let Place::Chosen(folder) = &next.place {
                File::create(folder.join(LOCK)).map_err(Error::Unwritten)?;
            }
            Ok(())
        });
        if done.is_ok() {
            entry.left = copied.then(|| std::mem::replace(&mut entry.place, next.place.clone()));
            entry.place = next.place.clone();
        } else if copied {
            self.take_back(&next.place);
        }
        let left = entry.left.clone().filter(|_| done.is_ok());
        // What came to nothing isn't tried again at every start.
        let written = self.write(entry).map_err(Error::Unwritten);
        Some(Finished {
            to: next.place,
            result: done.and(written),
            left,
        })
    }

    /// Begins the move to `to`: copies the data there while Glint runs, for the next start to finish. Data that is
    /// there already goes away when the copy `replaces` it. `heard` is told how many bytes are copied so far, and stops
    /// it.
    ///
    /// # Errors
    ///
    /// When it is stopped, or the data can't be copied. Nothing of the copy stays then.
    pub(super) fn begin(
        &self,
        to: &Place,
        replaces: bool,
        heard: &dyn Fn(u64) -> ControlFlow<()>,
    ) -> Result<(), Error> {
        self.call_off()?;
        self.go_to(to, Step::Copying)?;
        let make_room = || {
            if self.is_unfinished(to) {
                self.take_back(to);
            }
            if replaces { self.clear(to) } else { Ok(()) }
        };
        let done = make_room()
            .and_then(|()| self.copy_first(&self.read().place, to, heard))
            .and_then(|()| self.go_to(to, Step::Copied));
        if done.is_err() {
            // The next start does what can't be done now.
            tidy(self.call_off().map_err(io::Error::other));
        }
        done
    }

    /// Has the next start go to `place`, which has come as far as `step` says.
    ///
    /// # Errors
    ///
    /// When that can't be written down.
    pub(super) fn go_to(&self, place: &Place, step: Step) -> Result<(), Error> {
        let next = Next {
            place: place.clone(),
            step,
            by: std::process::id(),
        };
        let entry = Entry {
            next: Some(next),
            ..self.read()
        };
        self.write(entry).map_err(Error::Unwritten)
    }

    /// Forgets the move that the next start would finish, and takes its copy back.
    ///
    /// # Errors
    ///
    /// When that can't be written down.
    pub(super) fn call_off(&self) -> Result<(), Error> {
        let mut entry = self.read();
        let Some(next) = entry.next.take() else { return Ok(()) };
        if next.step != Step::Found {
            self.take_back(&next.place);
        }
        self.write(entry).map_err(Error::Unwritten)
    }
}

/// Whether what is called `name` is in the roaming one of the two usual folders.
fn is_roaming(name: &OsStr) -> bool {
    name.as_encoded_bytes().starts_with(b"state.") || is_one_of(name, &ROAMING)
}

/// Whether what is called `name` at the top of a folder with the data is Glint's.
pub(super) fn is_ours(name: &OsStr) -> bool {
    is_roaming(name) || is_one_of(name, &LOCAL) || is_cut_short(name)
}

/// Whether what is called `name` was made while a file was written.
pub(super) fn is_cut_short(name: &OsStr) -> bool {
    name.as_encoded_bytes().ends_with(UNFINISHED.as_bytes())
}

/// Whether `name` is one of `names`, in any case.
pub(super) fn is_one_of(name: &OsStr, names: &[&str]) -> bool {
    names.iter().any(|one| name.eq_ignore_ascii_case(one))
}

/// What the file at `file` says, by whom it says it for. Nothing when it isn't there or can't be read.
fn entries(file: &Path) -> BTreeMap<String, Entry> {
    fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// The drive or the share that `path` is on.
fn drive(path: &Path) -> Option<Component<'_>> {
    path.components().next()
}

/// `path` as Windows has it, however it was reached: by the letter of a mapped drive, through a junction, in another
/// case. What isn't there yet goes by the folder that it would be in.
fn real(path: &Path) -> PathBuf {
    path.ancestors()
        .find_map(|above| Some(fs::canonicalize(above).ok()?.join(path.strip_prefix(above).ok()?)))
        .unwrap_or_else(|| path.to_path_buf())
}

/// Whether the process `pid` is another one of this program. An id goes to another process once its own has ended, and
/// the path to one program isn't always the same: Windows names the folder that Scoop's `current` leads to, and not
/// that.
fn is_running(pid: u32) -> bool {
    let name = |program: Option<PathBuf>| program?.file_name().map(OsStr::to_ascii_lowercase);
    pid != std::process::id()
        && name(process::image_path(pid))
            .zip(name(std::env::current_exe().ok()))
            .is_some_and(|(theirs, ours)| theirs == ours)
}
