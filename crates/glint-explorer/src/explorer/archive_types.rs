//! The plain types of the archive actions (`archive.rs`): what staging, compressing and extracting ask of glint-core
//! and answer, and what they tell the person while they work.
//!
//! Nothing here touches GPUI or the disk. The wording each [`ArchiveNotice`] has is given in its doc (English, `{x}`
//! marking what goes in): the workspace says it with `t!`. A [`Subject`] picks one of two sentences, one with the
//! item's `“{name}”` for one item and one with `{what}`, `plural(count, "item")` ("3 items"), for several. A name is
//! the last part of a path.

use super::undo_types::UndoId;
pub use glint_model::archives::CompressFormat;
use std::path::PathBuf;

/// Core's own types for what is to be packed and where, what a staging, a packing or an extraction made, what it skipped,
/// how far it has come, and what files are staged for.
pub use glint_core::archive::{AddRequest, CompressRequest, Packed, Skipped, StageProgress, StagePurpose, Staged};

/// Where a source reports progress to. Cheap to clone and safe to send from any thread: core's workers send.
pub type ProgressSink = async_channel::Sender<StageProgress>;

/// How a file is opened once it is a copy on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenHow {
    /// With its app, as a double-click in File Explorer does.
    Default,
    /// With this program (the editor in Settings).
    Editor(PathBuf),
    /// With that program, at a line of the file (from 1), as far as the program takes one
    /// ([`glint_model::editor::editor_args`]): a search's matching line, double-clicked.
    EditorAt {
        /// The program to run.
        editor: PathBuf,
        /// The line to open at, counted from 1.
        line: u64,
    },
    /// With Windows' "Open with" picker.
    Picker,
}

/// What archive work is about, for its words: one item by name, or several by count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subject {
    /// One item, by the name its sentence puts in quotes (`“{name}”`).
    One(String),
    /// Several, by how many, which their sentence says as `{what}` ("3 items").
    Many(usize),
}

impl Subject {
    /// One item by its name when there is one path, else all of them by count.
    #[must_use]
    pub fn of(paths: &[String]) -> Subject {
        match paths {
            [one] => Subject::One(glint_model::paths::base_name(one).to_string()),
            _ => Subject::Many(paths.len()),
        }
    }
}

/// Which slow archive work runs: the words of its notice are `{doing}…`, with ` {percent}%` once progress is
/// known (and for staging work, a Stop button that calls [`Explorer::stop_archive_work`](super::Explorer)).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Doing {
    /// `Compressing “{name}”`, or `Compressing {what}` for several (Compress to).
    Compressing(Subject),
    /// `Adding “{name}” to “{archive}”`, or `Adding {what} to “{archive}”` for several (files dropped, pasted or copied
    /// into an archive).
    AddingTo {
        /// What is added.
        what: Subject,
        /// The name of the archive it is added to.
        archive: String,
    },
    /// `Extracting “{name}”`, or `Extracting {what}` for several (Extract here).
    Extracting(Subject),
    /// `Extracting “{name}” from the archive`, or `Extracting {what} from the archive` for several (copying out of an
    /// archive: the other pane, the clipboard, a drag).
    ExtractingFromArchive(Subject),
    /// `Getting the copied files`, or `Getting the dropped files` (files that another program makes only now).
    Fetching(Promise),
    /// `Extracting “{name}”` (a file in an archive, to open it). No Stop, no progress.
    ExtractingFile(String),
    /// `Mounting “{name}”`. No Stop, no progress.
    Mounting(String),
    /// `Copying out “{name}”`, or `Copying out {what}` for several (a previous version of a file or one on a phone, for a
    /// program to open it). No Stop, no progress.
    CopyingOut(Subject),
}

impl Doing {
    /// Whether the notice has a Stop button (the work can be cancelled in core).
    #[must_use]
    pub fn stoppable(&self) -> bool {
        matches!(
            self,
            Doing::Compressing(_)
                | Doing::AddingTo { .. }
                | Doing::Extracting(_)
                | Doing::ExtractingFromArchive(_)
                | Doing::Fetching(_)
        )
    }

    /// How long the work runs before its notice shows (400 ms for staging, 500 ms for the small jobs).
    #[must_use]
    pub fn shows_after(&self) -> std::time::Duration {
        std::time::Duration::from_millis(if self.stoppable() { 400 } else { 500 })
    }
}

/// Where another program offers files that have no path, as it makes them once they are asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Promise {
    /// On the clipboard: attachments copied in Outlook, what was copied in a Remote Desktop window.
    Copied,
    /// In the drop just made on a window: a picture out of a web page, an attachment out of a mail.
    Dropped,
}

/// What "couldn't be {verb}" says about the files core left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkippedVerb {
    /// `added` (compressing, or adding to an archive).
    Added,
    /// `extracted`.
    Extracted,
    /// `pasted`.
    Pasted,
    /// `copied` (dropped files).
    Copied,
}

/// What failed, for the title of the error notice that says why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArchiveFailure {
    /// `Couldn't compress “{name}”`, or `Couldn't compress {what}` for several.
    Compress(Subject),
    /// `Couldn't add “{name}” to “{archive}”`, or `Couldn't add {what} to “{archive}”` for several.
    AddTo {
        /// What wasn't added.
        what: Subject,
        /// The name of the archive.
        archive: String,
    },
    /// `Couldn't extract “{name}”`, or `Couldn't extract {what}` for several.
    Extract(Subject),
    /// `Couldn't copy out “{name}”`, or `Couldn't copy out {what}` for several.
    CopyOut(Subject),
    /// `Couldn't paste`
    Paste,
    /// `Couldn't copy the dropped files`
    Drop,
    /// `Couldn't drag these items`
    Drag,
    /// `Couldn't mount “{name}”`
    Mount(String),
}

/// What archive work tells the person. Carried by [`ExplorerEvent::Archive`](super::ExplorerEvent): the workspace
/// turns each into a notification with `t!`, the wording in the docs. Paths are carried whole; the notice shows their
/// `base_name`. Failures to open a file say `Notice::CouldNotOpenFile` (already worded), a read-only archive
/// `Notice::ReadOnly`, a closed folder `Notice::Closed`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArchiveNotice {
    /// Slow work is still running after [`Doing::shows_after`]: show a loading notice (no auto-hide) keyed by `id`
    /// that says `{doing}…` (`{doing}… {percent}%` when `percent` is known), with Stop when
    /// `doing.stoppable()`, and set the taskbar button to indeterminate (or normal with the progress, if any).
    Shown {
        /// Identifies the work, and the same id comes back in its `Progress` and `Ended`.
        id: u64,
        /// What the notice says.
        doing: Doing,
        /// Whole percent done, 0 to 100, or `None` when the work has no progress.
        percent: Option<u8>,
    },
    /// How far the work has come (sent only when the percent changes; before the notice shows too, for the
    /// taskbar). Taskbar: normal with `done` of `total` (indeterminate while `total` is 0). When `shown`, replace
    /// the notice with the same id by `{doing}… {percent}%`.
    Progress {
        /// Identifies the work, as in `Shown`.
        id: u64,
        /// What the notice says.
        doing: Doing,
        /// Whole percent done, 0 to 100.
        percent: u8,
        /// How much is done, in the work's unit.
        done: u64,
        /// How much there is, in the same unit, or 0 while that isn't known.
        total: u64,
        /// True when the loading notice is on screen.
        shown: bool,
    },
    /// The work ended: take the notice away when `was_shown`, and the taskbar progress when `idle` (no other
    /// operation, busy or archive work, runs).
    Ended {
        /// Identifies the work, as in `Shown`.
        id: u64,
        /// True when a `Shown` for this id was sent.
        was_shown: bool,
        /// True when no other operation runs.
        idle: bool,
    },
    /// Warning, 10 s, with a description: title `{count} file(s) couldn't be {verb}` ("1 file", "3 files"),
    /// description `{names}: {reason}`, where `names` lists the first (at most three) as `“{name}”` and, when
    /// `more > 0`, `{n} others`.
    Skipped {
        /// How many files were left out.
        count: usize,
        /// The names of the first three of them.
        names: Vec<String>,
        /// How many more there are beyond `names`.
        more: usize,
        /// Why the first one was left out.
        reason: String,
        /// What was being done to the files.
        verb: SkippedVerb,
    },
    /// Error with the message as description: the title of the failure.
    Failed {
        /// What failed, which gives the title.
        what: ArchiveFailure,
        /// Why it failed, as the description.
        message: String,
    },
    /// Success: `Compressed “{name}” into “{name of zip}”`, or `Compressed {what} into “{name of zip}”` for several
    /// (the archive isn't in the folder shown, so it can't be selected and renamed there).
    Compressed {
        /// What was compressed.
        what: Subject,
        /// Path of the archive that was made.
        zip: PathBuf,
    },
    /// Success: `Added “{name}” to “{name of archive}”`, or `Added {what} to “{name of archive}”` for several (neither
    /// what was added nor the archive could be selected on screen).
    Added {
        /// What was added.
        what: Subject,
        /// Path of the archive it was added to.
        archive: PathBuf,
    },
    /// Success, with an Undo button when `undo` is there: `Moved “{name}” into “{name of archive}”`, or `Moved {what} into
    /// “{name of archive}”` for several (files whose originals are deleted, now that the archive holds them).
    Moved {
        /// The originals that were deleted.
        what: Subject,
        /// Path of the archive that holds them.
        archive: PathBuf,
        /// The step that brings the originals back. None when they were deleted for good, where there is no Recycle Bin.
        undo: Option<UndoId>,
    },
    /// Warning with a description: title `“{name}” stays where it is`, or `{what} stay where they are` for several,
    /// description `“{name of archive}” doesn't hold all of it as it is now` (files that were to be moved into an
    /// archive, and weren't deleted).
    Stayed {
        /// The originals that stay.
        what: Subject,
        /// Path of the archive.
        archive: PathBuf,
    },
    /// Success: `Extracted “{name of archive}” {as|into} “{name of folder}”` (`as` when `file`, a single
    /// compressed file written as the file itself) with a button `Show` (when `file`) or `Open`, which calls
    /// [`Explorer::show_extracted`](super::Explorer::show_extracted) with `folder` and `file`.
    Extracted {
        /// Path of the archive that was extracted.
        archive: PathBuf,
        /// The extracted folder, or the extracted file's path when `file` is true.
        folder: PathBuf,
        /// True when a single compressed file was written as the file itself.
        file: bool,
    },
    /// Message (id "drag-ready") `Ready to drag`, description `They took a moment to extract: drag them again.`
    ReadyToDrag,
    /// Success: `Mounted “{name}” as {drive}` (`drive` is the drive's path as core gave it, "F:\"), or
    /// `Mounted “{name}”` when no new drive was found.
    Mounted {
        /// Name of the image that was mounted.
        name: String,
        /// The new drive's path as core gave it, or `None` when no new drive was found.
        drive: Option<String>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_percent_is_floored_clamped_and_zero_while_the_total_is_unknown() {
        let at = |done, total| StageProgress { done, total }.percent();
        assert_eq!(at(0, 0), 0);
        assert_eq!(at(50, 0), 0);
        assert_eq!(at(1, 3), 33);
        assert_eq!(at(2, 3), 66);
        assert_eq!(at(3, 3), 100);
        assert_eq!(at(9, 3), 100);
        assert_eq!(at(u64::MAX, u64::MAX), 100);
    }

    #[test]
    fn a_subject_is_a_name_for_one_path_and_a_count_for_more() {
        assert_eq!(
            Subject::of(&["C:\\a\\تقرير.pdf".to_string()]),
            Subject::One("تقرير.pdf".into())
        );
        assert_eq!(
            Subject::of(&["C:\\a".to_string(), "C:\\b".to_string()]),
            Subject::Many(2)
        );
        assert_eq!(Subject::of(&[]), Subject::Many(0));
    }

    #[test]
    fn only_staging_work_can_be_stopped_and_it_shows_sooner() {
        let subject = Subject::Many(2);
        assert!(Doing::Compressing(subject.clone()).stoppable());
        assert!(
            Doing::AddingTo {
                what: subject,
                archive: "a.zip".into()
            }
            .stoppable()
        );
        assert!(!Doing::Mounting("a.iso".into()).stoppable());
        assert!(
            Doing::Extracting(Subject::One("a.zip".into())).shows_after() < Doing::Mounting("a".into()).shows_after()
        );
    }
}
