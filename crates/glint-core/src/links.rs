//! Paste as link: what is on the clipboard made into links in a folder instead of copies.
//!
//! A folder becomes a directory junction (a reparse point, which needs no administrator rights), a file on the same
//! drive a hardlink, and a file from another drive or a network share a `.lnk` shortcut, which is the only link that
//! crosses drives. A drive that keeps no hardlinks but clones blocks (ReFS, a Dev Drive) gets a block clone instead of
//! a shortcut: a copy that shares the original's space until either changes.
//!
//! Taking a link back ([`remove_links`]) must never touch what it points to. A junction is removed with `remove_dir`,
//! which on a junction removes the link only and on a real folder with anything in it fails; a folder that is not a
//! reparse point is refused outright. A clone may have changed since it was made, so the app recycles it instead.

use crate::fsx::{self, NewItem};
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::said;
use crate::shell::{self, WindowsError};
use glint_model::english;
use glint_model::paths::{into_text, name_there};
use glint_win::shell::Shortcut;
use reflink_copy::ReflinkSupport;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

/// `FILE_ATTRIBUTE_DIRECTORY` and `FILE_ATTRIBUTE_REPARSE_POINT`.
const DIRECTORY: u32 = 0x10;
const REPARSE_POINT: u32 = 0x400;

/// Why an item couldn't be linked to, or a link couldn't be removed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The item is a drive's root, which has no name to link by.
    #[error("{}", said(english!("A drive can't be linked to."), &[]))]
    Drive,
    /// The item couldn't be read.
    #[error("{path}: {}", fsx::file_error(error))]
    Item {
        /// The item's path.
        path: String,
        /// What Windows answered.
        error: io::Error,
    },
    /// There's no free name for the link.
    #[error(transparent)]
    Name(#[from] fsx::Error),
    /// The drive can't hold a junction (only NTFS and ReFS can), or Windows refused to make it.
    #[error(
        "{}",
        said(english!("This drive can't hold a junction (only NTFS and ReFS can), or Windows refused it: {said}"), &[("said", &.0.to_string())])
    )]
    Junction(#[source] io::Error),
    /// The shell's shortcut object couldn't be made.
    #[error("{}", said(english!("Windows can't make a shortcut: {error}"), &[("error", &.0.to_string())]))]
    NoShortcut(WindowsError),
    /// The shortcut couldn't be filled in or saved.
    #[error("{path}: {error}")]
    Shortcut {
        /// The shortcut's path.
        path: String,
        /// What Windows answered.
        error: WindowsError,
    },
    /// A shell call failed.
    #[error(transparent)]
    Shell(#[from] shell::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

impl Error {
    /// Says which item an error is about.
    fn item(path: &Path) -> impl FnOnce(io::Error) -> Error {
        move |error| Error::Item {
            path: path.display().to_string(),
            error,
        }
    }
}

/// What kind of link was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A directory junction to a folder.
    Junction,
    /// A second name for a file on the same drive.
    Hardlink,
    /// A block clone of a file, on a drive that keeps no hardlinks but clones blocks (ReFS, a Dev Drive).
    Clone,
    /// A `.lnk` shortcut.
    Shortcut,
}

/// A link that was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    /// Where the link is, every unit of its name kept: Undo acts on it.
    pub path: PathBuf,
    /// What it points to.
    pub target: String,
    /// What kind it is.
    pub kind: Kind,
}

/// What a paste as link did: the links made and, for each item that failed, its path and why.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// The links made, in the order of the sources.
    pub made: Vec<Made>,
    /// The sources that could not be linked, with the reason.
    pub failed: Vec<(String, String)>,
}

/// Links every source into `dest`, on a thread of its own. Nothing is replaced.
///
/// # Errors
///
/// When the task that makes the links fails.
pub async fn paste_as_links(sources: Vec<PathBuf>, dest: PathBuf) -> Result<Report, JoinError> {
    spawn_blocking(move || make_links(&sources, &dest)).await
}

/// Takes links made by [`paste_as_links`] away again, each by its own kind of removal (see the module's note).
///
/// # Errors
///
/// The first error from [`remove_links`], or from the task that runs it.
pub async fn undo_links(paths: Vec<PathBuf>) -> Result<(), Error> {
    spawn_blocking(move || remove_links(&paths)).await?
}

/// The synchronous work of [`paste_as_links`].
#[must_use]
pub fn make_links(sources: &[PathBuf], dest: &Path) -> Report {
    let mut report = Report::default();
    for source in sources {
        match make_link(source, dest) {
            Ok(made) => report.made.push(made),
            // The report is the window's, and its paths are text.
            Err(why) => report.failed.push((into_text(source), why.to_string())),
        }
    }
    report
}

/// The letter of the local drive `path` is on (a letter and a colon), where a junction or hardlink can point.
fn local(path: &Path) -> Option<u8> {
    match path.as_os_str().as_encoded_bytes() {
        [letter, b':', ..] if letter.is_ascii_alphabetic() => Some(letter.to_ascii_uppercase()),
        _ => None,
    }
}

/// Whether both paths are on the same local drive letter.
fn same_drive(a: &Path, b: &Path) -> bool {
    local(a).is_some_and(|letter| local(b) == Some(letter))
}

/// The first name in `dest` for `name`, numbered for `item` when it is taken, that nothing (not even a broken link)
/// has.
///
/// # Errors
///
/// When the folder can't be read or no free name is left.
fn free_in(dest: &Path, name: &OsStr, item: NewItem) -> Result<PathBuf, fsx::Error> {
    (1..10_000)
        .map(|n| dest.join(fsx::numbered(name, item, n)))
        .find(|candidate| std::fs::symlink_metadata(candidate).is_err())
        .ok_or(fsx::Error::NoFreeName)
}

/// Makes the link for `source` in `dest`: a shortcut for a file, a junction for a folder.
///
/// # Errors
///
/// When `source` can't be read, is a drive, no free name is left, or the shortcut or junction can't be made.
fn make_link(source: &Path, dest: &Path) -> Result<Made, Error> {
    let meta = std::fs::metadata(source).map_err(Error::item(source))?;
    let name = name_there(source).ok_or(Error::Drive)?;
    let mut shortcut_name = name.to_os_string();
    shortcut_name.push(".lnk");
    // The target is only shown, so the report names it as text; the path is what Undo acts on.
    let made = |link: &Path, kind| Made {
        path: link.to_path_buf(),
        target: into_text(source),
        kind,
    };
    if meta.is_dir() {
        // A junction points at a local folder; a folder on a share can only be reached by a shortcut.
        if local(source).is_none() {
            let link = free_in(dest, &shortcut_name, NewItem::File)?;
            shortcut(source, &link)?;
            return Ok(made(&link, Kind::Shortcut));
        }
        let link = free_in(dest, name, NewItem::Folder)?;
        junction(source, &link)?;
        return Ok(made(&link, Kind::Junction));
    }
    if same_drive(source, dest) {
        let link = free_in(dest, name, NewItem::File)?;
        match std::fs::hard_link(source, &link) {
            Ok(()) => return Ok(made(&link, Kind::Hardlink)),
            // A drive that keeps no hardlinks clones the file where it can, else takes a shortcut (FAT, exFAT);
            // any other failure is told.
            Err(e) if unsupported(&e) => {
                if without_hardlinks(&cloning_support(dest)) == Kind::Clone {
                    reflink_copy::reflink(source, &link).map_err(Error::item(source))?;
                    return Ok(made(&link, Kind::Clone));
                }
            }
            Err(e) => return Err(Error::item(source)(e)),
        }
    }
    let link = free_in(dest, &shortcut_name, NewItem::File)?;
    shortcut(source, &link)?;
    Ok(made(&link, Kind::Shortcut))
}

/// What a file on the same drive becomes when that drive keeps no hardlinks: a block clone where the volume clones
/// blocks (ReFS, a Dev Drive), else a shortcut.
fn without_hardlinks(cloning: &ReflinkSupport) -> Kind {
    match cloning {
        ReflinkSupport::Supported => Kind::Clone,
        ReflinkSupport::NotSupported | ReflinkSupport::Unknown => Kind::Shortcut,
    }
}

/// The file system doesn't do hardlinks (`ERROR_INVALID_FUNCTION` or `ERROR_NOT_SUPPORTED`).
fn unsupported(e: &io::Error) -> bool {
    matches!(e.raw_os_error(), Some(1 | 50)) || e.kind() == io::ErrorKind::Unsupported
}

/// Makes `link` a junction pointing at `target`, by Windows' own reparse point call. A drive that can't hold a
/// junction (FAT, exFAT, a share) is told in plain words.
///
/// # Errors
///
/// When Windows can't make the junction (a drive that can't hold one is told in plain words).
fn junction(target: &Path, link: &Path) -> Result<(), Error> {
    glint_win::files::make_junction(link, target).map_err(Error::Junction)
}

/// Writes a `.lnk` at `link` that points at `target`.
///
/// # Errors
///
/// When Windows has no shortcut object, or the shortcut can't be pointed at `target` or saved at `link`.
fn shortcut(target: &Path, link: &Path) -> Result<(), Error> {
    let (target, link) = (target.to_path_buf(), link.to_path_buf());
    shell::in_sta(move || {
        let shortcut = Shortcut::new().map_err(|e| Error::NoShortcut(e.into()))?;
        shortcut.set_target(&target).map_err(|e| Error::Shortcut {
            path: target.display().to_string(),
            error: e.into(),
        })?;
        if let Some(folder) = target.parent().filter(|_| target.is_file()) {
            let _ = shortcut.set_working_folder(folder);
        }
        shortcut.save(&link).map_err(|e| Error::Shortcut {
            path: link.display().to_string(),
            error: e.into(),
        })
    })?
}

/// Removes the links at `paths`, and only the links (see the module's note). The first that can't be removed
/// stops the rest and is told.
///
/// # Errors
///
/// When a link can't be removed; the links after it stay.
pub fn remove_links(paths: &[PathBuf]) -> Result<(), Error> {
    for path in paths {
        remove_link(path).map_err(Error::item(path))?;
    }
    Ok(())
}

/// Removes the link at `path`, and only the link.
///
/// # Errors
///
/// When Windows can't remove it, or `path` isn't a link; a path that is already gone is fine.
fn remove_link(path: &Path) -> io::Result<()> {
    use std::os::windows::fs::MetadataExt;
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        // Already gone: nothing to take back.
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let attrs = meta.file_attributes();
    if attrs & DIRECTORY != 0 {
        // A folder that is not a reparse point is a real folder now (someone replaced the link): never touched.
        if attrs & REPARSE_POINT == 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "It is a folder, not a link, any more",
            ));
        }
        // On a junction this removes the link and leaves the folder it points to as it is.
        std::fs::remove_dir(path)
    } else {
        std::fs::remove_file(path)
    }
}

/// Whether `path`'s volume clones blocks (ReFS, a Dev Drive): a file's clone shares its space until
/// either changes. A volume that can't be asked is `Unknown`.
fn cloning_support(path: &Path) -> ReflinkSupport {
    reflink_copy::check_reflink_support(path, path).unwrap_or(ReflinkSupport::Unknown)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("glint-links-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_folder_becomes_a_junction_and_undoing_it_keeps_every_file_in_the_target() {
        let dir = scratch("junction");
        let target = dir.join("target folder");
        std::fs::create_dir_all(target.join("sub")).unwrap();
        std::fs::write(target.join("one.txt"), "1").unwrap();
        std::fs::write(target.join("sub").join("two.txt"), "2").unwrap();
        let dest = dir.join("dest");
        std::fs::create_dir(&dest).unwrap();

        let report = make_links(std::slice::from_ref(&target), &dest);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert_eq!(report.made.len(), 1);
        assert_eq!(report.made[0].kind, Kind::Junction);
        let link = PathBuf::from(&report.made[0].path);
        // Through the junction, the files are there.
        assert_eq!(std::fs::read_to_string(link.join("one.txt")).unwrap(), "1");
        assert_eq!(std::fs::read_to_string(link.join("sub").join("two.txt")).unwrap(), "2");

        remove_links(std::slice::from_ref(&link)).unwrap();
        assert!(std::fs::symlink_metadata(&link).is_err(), "the link is gone");
        // The folder it pointed to, and everything in it, is untouched.
        assert_eq!(std::fs::read_to_string(target.join("one.txt")).unwrap(), "1");
        assert_eq!(
            std::fs::read_to_string(target.join("sub").join("two.txt")).unwrap(),
            "2"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A folder whose name looks like a variable is linked to itself, not to what `cmd` would expand it to.
    #[test]
    fn a_folder_named_like_a_variable_is_linked_to_itself() {
        let dir = scratch("variable");
        let target = dir.join("%TEMP%");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("inside.txt"), "in").unwrap();
        let dest = dir.join("dest");
        std::fs::create_dir(&dest).unwrap();
        let report = make_links(std::slice::from_ref(&target), &dest);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert_eq!(report.made[0].kind, Kind::Junction);
        let link = PathBuf::from(&report.made[0].path);
        assert_eq!(std::fs::read_to_string(link.join("inside.txt")).unwrap(), "in");
        remove_links(std::slice::from_ref(&link)).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_real_folder_is_never_removed_as_if_it_were_a_link() {
        let dir = scratch("real");
        let folder = dir.join("real");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("keep.txt"), "k").unwrap();
        assert!(remove_links(std::slice::from_ref(&folder)).is_err());
        assert!(folder.join("keep.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_on_the_same_drive_becomes_a_hardlink_with_a_free_name() {
        let dir = scratch("hard");
        let source = dir.join("a.txt");
        std::fs::write(&source, "same").unwrap();
        // Into its own folder: the name is taken, so it is numbered.
        let first = make_links(std::slice::from_ref(&source), &dir);
        assert_eq!(first.made[0].kind, Kind::Hardlink);
        assert!(first.made[0].path.ends_with("a (2).txt"));
        let second = make_links(std::slice::from_ref(&source), &dir);
        assert!(second.made[0].path.ends_with("a (3).txt"));
        // One file with several names: a write through one shows in the others.
        std::fs::write(&source, "changed").unwrap();
        assert_eq!(std::fs::read_to_string(&first.made[0].path).unwrap(), "changed");
        // Taking a hardlink back leaves the original.
        remove_links(&[PathBuf::from(&first.made[0].path)]).unwrap();
        assert_eq!(std::fs::read_to_string(&source).unwrap(), "changed");
        assert!(std::fs::symlink_metadata(&first.made[0].path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_link_keeps_every_unit_of_its_source_name() {
        let dir = scratch("names");
        let (file, folder) = crate::testing::surrogate_names(&dir);
        let dest = dir.join("dest");
        std::fs::create_dir(&dest).unwrap();
        let report = make_links(&[dir.join(&file), dir.join(&folder)], &dest);
        let kinds: Vec<Kind> = report.made.iter().map(|m| m.kind).collect();
        assert_eq!(kinds, [Kind::Hardlink, Kind::Junction]);
        assert_eq!(std::fs::read_to_string(dest.join(&file)).unwrap(), "kept");
        assert!(dest.join(&folder).is_dir());
        assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 2);
        remove_links(&[dest.join(&folder)]).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The path in the report is the one on the disk, every unit kept: Undo of a link whose name holds an unpaired
    /// surrogate takes that link, never the file whose name reads the same as text.
    #[test]
    fn undoing_a_link_takes_it_and_not_a_file_whose_name_reads_the_same() {
        let dir = scratch("undo-names");
        let (file, _) = crate::testing::surrogate_names(&dir);
        let dest = dir.join("dest");
        std::fs::create_dir(&dest).unwrap();
        // The file the link's path would name as text: its U+FFFD spelling.
        let twin = dest.join(into_text(&file));
        std::fs::write(&twin, "innocent").unwrap();
        let report = make_links(&[dir.join(&file)], &dest);
        assert_eq!(report.made.len(), 1);
        remove_links(&[report.made[0].path.clone()]).unwrap();
        assert!(twin.exists(), "the file the text names is still there");
        assert!(std::fs::symlink_metadata(dest.join(&file)).is_err(), "the link is gone");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_shortcut_is_a_lnk_that_can_be_taken_back() {
        let dir = scratch("lnk");
        let source = dir.join("b.txt");
        std::fs::write(&source, "b").unwrap();
        let link = dir.join("b.txt.lnk");
        shortcut(&source, &link).unwrap();
        assert!(link.is_file());
        // The same file, not the same spelling: %TEMP% can be an 8.3 path (GitHub's runner has C:\Users\RUNNER~1)
        // and a shortcut keeps the long one.
        let target = crate::recent::link_target(&link).expect("the shortcut has a target");
        assert_eq!(
            std::fs::canonicalize(&target).unwrap(),
            std::fs::canonicalize(&source).unwrap()
        );
        // On a probe lane's thread it is read where it is, with no apartment of its own, and says the same.
        let on_lane = crate::aware::pool::install(crate::aware::Lane::Now, || {
            assert!(crate::aware::pool::in_mta());
            crate::recent::link_target(&link)
        });
        assert_eq!(on_lane, Some(target));
        remove_links(std::slice::from_ref(&link)).unwrap();
        assert!(!link.exists());
        assert_eq!(std::fs::read_to_string(&source).unwrap(), "b");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_shortcut_to_a_name_that_is_not_unicode_leads_to_it() {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        let dir = scratch("lnk-surrogates");
        let units = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
        let file = dir.join(OsString::from_wide(
            &[units("a"), vec![0xD800], units("b.txt")].concat(),
        ));
        let folder = dir.join(OsString::from_wide(&[units("dir"), vec![0xDC00], units("x")].concat()));
        std::fs::write(&file, "kept").unwrap();
        std::fs::create_dir(&folder).unwrap();
        let (to_file, to_folder) = (dir.join("file.lnk"), dir.join("folder.lnk"));
        shortcut(&file, &to_file).unwrap();
        shortcut(&folder, &to_folder).unwrap();
        // The same item, not the same spelling (see above).
        let same = |a: &Path, b: &Path| std::fs::canonicalize(a).unwrap() == std::fs::canonicalize(b).unwrap();
        let target = crate::recent::link_target(&to_file).expect("the shortcut has a target");
        assert!(same(&target, &file), "{target:?}");
        // Opening a shortcut to a folder opens nothing: it gives the folder, for a tab to open.
        let app = crate::host::AppHandle::new(|_| {}, |task| task(), |_| {});
        let window = crate::host::Window::new(app, "test", 0, || 1.0);
        let opened = crate::host::async_runtime::block_on(shell::open_item(window, to_folder)).unwrap();
        assert!(
            opened.as_deref().is_some_and(|opened| same(opened, &folder)),
            "{opened:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_source_is_reported_and_the_rest_are_still_linked() {
        let dir = scratch("missing");
        let source = dir.join("c.txt");
        std::fs::write(&source, "c").unwrap();
        let dest = dir.join("dest");
        std::fs::create_dir(&dest).unwrap();
        let report = make_links(&[dir.join("gone.txt"), source], &dest);
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.made.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn taking_back_a_link_that_is_already_gone_is_fine() {
        let dir = scratch("gone");
        assert!(remove_links(&[dir.join("nothing")]).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_drive_without_hardlinks_clones_where_it_can_and_takes_a_shortcut_where_it_cannot() {
        assert_eq!(without_hardlinks(&ReflinkSupport::Supported), Kind::Clone);
        assert_eq!(without_hardlinks(&ReflinkSupport::NotSupported), Kind::Shortcut);
        assert_eq!(without_hardlinks(&ReflinkSupport::Unknown), Kind::Shortcut);
        // This PC's temp folder is on NTFS, which keeps hardlinks: a file on the same drive still gets one.
        let dir = scratch("ntfs");
        std::fs::write(dir.join("one.txt"), "1").unwrap();
        let dest = dir.join("dest");
        std::fs::create_dir(&dest).unwrap();
        let report = make_links(&[dir.join("one.txt")], &dest);
        assert_eq!(report.made[0].kind, Kind::Hardlink);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Why a link couldn't be made is said in the interface's language; what mklink and Windows say goes in as they
    /// say it.
    #[test]
    fn why_a_link_was_not_made_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || {
            [
                Error::Drive,
                Error::Junction(io::Error::other(
                    "Local NTFS volumes are required to complete the operation.",
                )),
                Error::NoShortcut(WindowsError {
                    code: windows::Win32::Foundation::E_FAIL,
                    message: "Unspecified error".into(),
                }),
            ]
            .map(|error| error.to_string())
        });
        for text in &said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
        assert!(said[1].contains("Local NTFS volumes are required"), "{}", said[1]);
    }
}
