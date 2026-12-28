//! Where a folder is, told by what the folders from the desktop down to it are called. That is all the list of places
//! in an Open or Save As dialog of the older look says of the folder it shows: the folder's own line and, above it, the
//! lines of the ones it is in, each as File Explorer calls it.
//!
//! Windows 11 lists nothing else between the desktop and the folder. A list that also has what is beside those on the
//! desktop and in This PC, such as the other drives, is followed all the same: a name that isn't found in the place
//! named before it is looked for on the desktop and in This PC, and one that is no folder there is passed over. Inside
//! a folder, and past the last of This PC, the user's own files and the drives, a name that isn't found makes the
//! whole list lead nowhere: the folder is in something that is no folder on a disk then, such as a library, and what
//! is called the same beside that is another folder.

use crate::shell::{KnownFolder, ShellItem};
use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

/// What the shell knows This PC by.
const THIS_PC: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
/// What it knows the folder of the user's own files by, which is on the desktop under the user's name.
const USERS_FILES: &str = "::{59031A47-3F72-44A7-89C5-5595FE6B30EE}";
/// The most items of a folder that are read to find the one that is called other than its name is.
const MOST_READ: usize = 2000;
/// The most times a name is looked for. The lines of a list take one each, and a few more where the list has what is
/// beside the folders.
const MOST_LOOKS: usize = 96;
/// How long a list is followed for. One of Windows 11 took 50 ms here. Tests are about where it leads, and wait for a
/// busy PC to read the desktop.
const LED_WITHIN: Duration = if cfg!(test) {
    Duration::from_secs(60)
} else {
    Duration::from_millis(400)
};

/// Where the folder is that the last of `names` calls: they are the lines of a list of places down to the one chosen.
/// `None` for a place that is no folder on a disk, such as This PC, and where the names lead to none. COM should be
/// initialized on the calling thread.
pub(super) fn led_to(names: &[OsString]) -> Option<PathBuf> {
    let desktop = ShellItem::from_path(&KnownFolder::Desktop.path().ok()?).ok()?.name()?;
    // What is above the desktop in a list, such as the folders used last, is in none of the others.
    let top = names.iter().position(|name| *name == desktop)?;
    let below = names.get(top + 1..)?;
    let this_pc = ShellItem::from_path(Path::new(THIS_PC)).ok()?;
    let users_files = ShellItem::from_path(Path::new(USERS_FILES)).ok();
    let mut shell = Shell {
        users_files: users_files.and_then(|files| Some((files.name()?, files.file_system_path()?))),
        this_pc,
        on_desktop: None,
        in_this_pc: None,
        looks: MOST_LOOKS,
        until: Instant::now() + LED_WITHIN,
    };
    // What can be passed over comes before the last name that is certain to be beside it, not in it.
    let passable = below.iter().rposition(|name| shell.is_certain(name)).unwrap_or(0);
    let found = shell.follow(&[Place::Desktop], below, passable)?;
    found.is_dir().then_some(found)
}

/// A place in which a folder is found by what it is called.
#[derive(Clone, Debug)]
enum Place {
    /// The desktop, which all the others are in.
    Desktop,
    /// This PC, which the drives are in.
    ThisPc,
    /// A folder on a disk.
    Folder(PathBuf),
}

/// What an item is called, and its path in the file system if it has one.
type Called = (OsString, Option<PathBuf>);

/// The shell's namespace, as far as a list of places needs it.
struct Shell {
    this_pc: ShellItem,
    /// What the folder of the user's own files is called, and where it is.
    users_files: Option<(OsString, PathBuf)>,
    /// What is on the desktop and in This PC, once it was read.
    on_desktop: Option<Vec<Called>>,
    in_this_pc: Option<Vec<Called>>,
    /// How many more times a name is looked for, and until when.
    looks: usize,
    until: Instant,
}

impl Shell {
    /// Whether `name` is what This PC, the folder of the user's own files or a drive is called: none of them is in
    /// something that is no folder.
    fn is_certain(&self, name: &OsStr) -> bool {
        self.this_pc.name().is_some_and(|called| called == name)
            || self.users_files.as_ref().is_some_and(|(called, _)| called == name)
            || drive_called(name).is_some()
    }

    /// Follows `names` from the last place of `trail` to the folder that the last of them calls. The first `passable`
    /// of them can be passed over.
    fn follow(&mut self, trail: &[Place], names: &[OsString], passable: usize) -> Option<PathBuf> {
        let Some((name, rest)) = names.split_first() else {
            return match trail.last()? {
                Place::Folder(folder) => Some(folder.clone()),
                Place::Desktop => KnownFolder::Desktop.path().ok(),
                Place::ThisPc => None,
            };
        };
        let passable_after = passable.saturating_sub(1);
        // In the place named last, or on the desktop or in This PC above it: a list has what is beside its folders
        // there only.
        for depth in (1..=trail.len()).rev() {
            let around = trail.get(..depth)?;
            let (place, last) = (around.last()?, depth == trail.len());
            if !last && matches!(place, Place::Folder(_)) {
                continue;
            }
            for inside in self.called(place, name, last) {
                let deeper = [around, &[inside]].concat();
                if let Some(found) = self.follow(&deeper, rest, passable_after) {
                    return Some(found);
                }
            }
        }
        // A place that is no folder, such as the libraries, beside the ones that lead on.
        if passable == 0 {
            return None;
        }
        self.follow(trail, rest, passable_after)
    }

    /// The places in `place` that are called `name`. A folder that is called other than its name is, as Windows' own
    /// are in another language than English, is looked for only in the `last` place of a trail: the folder has to be
    /// read for it.
    fn called(&mut self, place: &Place, name: &OsStr, last: bool) -> Vec<Place> {
        if self.looks == 0 || Instant::now() > self.until {
            return Vec::new();
        }
        self.looks -= 1;
        let folders = |listed: &[Called]| -> Vec<Place> {
            let called = listed.iter().filter(|(called, _)| called == name);
            called
                .filter_map(|(_, path)| path.clone())
                .filter(|path| path.is_dir())
                .map(Place::Folder)
                .collect()
        };
        match place {
            Place::Desktop => {
                // The two that nearly every list goes through are told without reading the desktop.
                if self.this_pc.name().is_some_and(|called| called == name) {
                    return vec![Place::ThisPc];
                }
                if let Some((_, folder)) = self.users_files.as_ref().filter(|(called, _)| called == name) {
                    return vec![Place::Folder(folder.clone())];
                }
                let desktop = self.this_pc.parent();
                let listed = self
                    .on_desktop
                    .get_or_insert_with(|| desktop.map(|desktop| desktop.listed(MOST_READ)).unwrap_or_default());
                folders(listed)
            }
            Place::ThisPc => {
                if let Some(drive) = drive_called(name) {
                    return vec![Place::Folder(drive)];
                }
                let this_pc = &self.this_pc;
                let listed = self.in_this_pc.get_or_insert_with(|| this_pc.listed(MOST_READ));
                folders(listed)
            }
            Place::Folder(folder) => match plain_folder(folder, name) {
                Some(inside) => vec![Place::Folder(inside)],
                None if last => {
                    let folder = ShellItem::from_path(folder);
                    folders(&folder.map(|folder| folder.listed(MOST_READ)).unwrap_or_default())
                }
                None => Vec::new(),
            },
        }
    }
}

/// The drive that `name` calls by its letter at the end, as in `Local Disk (C:)`, if that is what the drive is called.
fn drive_called(name: &OsStr) -> Option<PathBuf> {
    let letter = name.to_str()?.strip_suffix(":)")?.chars().next_back()?;
    let drive = PathBuf::from(format!("{letter}:\\"));
    let called = ShellItem::from_path(&drive).ok()?.name()?;
    (letter.is_ascii_alphabetic() && called == name).then_some(drive)
}

/// The folder in `folder` whose name is `name`, if that is also what it is called: found without reading `folder`.
fn plain_folder(folder: &Path, name: &OsStr) -> Option<PathBuf> {
    let mut parts = Path::new(name).components();
    let (Some(Component::Normal(_)), None) = (parts.next(), parts.next()) else {
        return None;
    };
    let inside = ShellItem::from_path(&folder.join(name)).ok()?;
    let found = inside
        .file_system_path()
        .filter(|_| inside.name().is_some_and(|called| called == name))?;
    found.is_dir().then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_dialog::testing::Folder;

    /// What `item` is called.
    fn called(item: &str) -> OsString {
        ShellItem::from_path(Path::new(item))
            .expect("an item of the shell's")
            .name()
            .expect("its name")
    }

    /// What the folders from `top` down to `folder` are called, `top` first.
    fn down_to(folder: &Path, top: &Path) -> Vec<OsString> {
        let mut names: Vec<OsString> = folder
            .ancestors()
            .take_while(|at| at.starts_with(top))
            .map(|at| ShellItem::from_path(at).expect("a folder").name().expect("its name"))
            .collect();
        names.reverse();
        names
    }

    /// The drive that `folder` is on.
    fn drive_of(folder: &Path) -> &Path {
        folder.ancestors().last().expect("a drive")
    }

    #[test]
    fn a_folder_is_found_by_what_the_folders_down_to_it_are_called() {
        crate::com::mta();
        let at = Folder::new("places");
        let inner = at.0.join("in it");
        let desktop = KnownFolder::Desktop.path().expect("the desktop");
        let on_desktop = down_to(&desktop, &desktop);
        let from_drive = down_to(&inner, drive_of(&inner));
        // As Windows 11 lists a folder on a drive: what was used last, the desktop, This PC, the drive and the folders.
        let listed = [
            vec!["Recent Items".into()],
            on_desktop.clone(),
            vec![called(THIS_PC)],
            from_drive.clone(),
        ]
        .concat();
        assert_eq!(led_to(&listed), Some(inner.clone()));
        assert_eq!(led_to(&listed[..listed.len() - 1]), Some(at.0.clone()));
        // The desktop itself, and what is no folder on a disk.
        assert_eq!(led_to(&listed[..2]), Some(desktop));
        assert_eq!(led_to(&listed[..3]), None);
        assert_eq!(led_to(&listed[..1]), None);
        assert_eq!(led_to(&[]), None);
        // A name that nothing there is called.
        let gone = [&listed[..], &["nothing is called this".into()]].concat();
        assert_eq!(led_to(&gone), None);
        // What is in something that is no folder isn't the folder of that name beside it, nor is a name that is missing
        // in a folder the one above it.
        let down_to_it = &listed[..listed.len() - 1];
        let in_an_archive = [down_to_it, &["an archive".into(), "in it".into()]].concat();
        assert_eq!(led_to(&in_an_archive), None);
        std::fs::create_dir(at.0.join("beside it")).expect("a folder of the test's");
        assert_eq!(
            led_to(&[down_to_it, &["beside it".into()]].concat()),
            Some(at.0.join("beside it"))
        );
        assert_eq!(led_to(&[&listed[..], &["beside it".into()]].concat()), None);
        // With what is beside the folders in the list: the user's files and the Recycle Bin before This PC.
        let beside = [
            on_desktop.clone(),
            vec![
                called(USERS_FILES),
                called("::{645FF040-5081-101B-9F08-00AA002F954E}"),
                called(THIS_PC),
            ],
            from_drive,
        ]
        .concat();
        assert_eq!(led_to(&beside), Some(inner.clone()));
        // A folder among the user's own files is listed under the user's name.
        let users_files = ShellItem::from_path(Path::new(USERS_FILES))
            .ok()
            .and_then(|files| files.file_system_path())
            .expect("the user's files");
        if inner.starts_with(&users_files) {
            let own = [on_desktop, down_to(&inner, &users_files)].concat();
            assert_eq!(led_to(&own), Some(inner));
        }
    }

    #[test]
    fn a_folder_that_is_called_other_than_its_name_is_found() {
        crate::com::mta();
        let at = Folder::new("places-called");
        let inner = at.in_one_called("Shown Otherwise");
        let names = down_to(&inner, drive_of(&inner));
        let desktop = KnownFolder::Desktop.path().expect("the desktop");
        let found = led_to(&[down_to(&desktop, &desktop), vec![called(THIS_PC)], names.clone()].concat());
        assert_eq!(names[names.len() - 2], "Shown Otherwise");
        assert_eq!(found, Some(inner));
    }
}
