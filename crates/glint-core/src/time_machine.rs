//! Live Folder Time-Machine Scrubber engine.
//!
//! Unifies Windows shadow copies (`versions.rs`) and the NTFS USN journal (`glint-index`) into a single
//! timeline per folder.

use crate::host::Window;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::{fsx, said};
use glint_model::english;
use glint_model::entries::{FileEntry, RawEntry, with_details};
use glint_model::paths::{into_text, join_path};
use glint_model::time_machine::{Moment, MomentKind, MomentSource, RestoreSource, TimeEntry, diff_entries};
use std::collections::HashMap;
use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Why a folder couldn't be looked at as it was, or an item couldn't be restored or opened.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The moment names no shadow copy to read from.
    #[error("{}", said(english!("This moment names no shadow copy to read from."), &[]))]
    NoShadowPath,
    /// The file couldn't be read in the shadow copy.
    #[error("{}", said(english!("Couldn't read the shadow copy: {error}"), &[("error", &.0.to_string())]))]
    ReadShadow(io::Error),
    /// The folder couldn't be listed as it is now.
    #[error("{}", said(english!("Couldn't read the folder: {error}"), &[("error", &.0.to_string())]))]
    ReadFolder(io::Error),
    /// The item isn't where it was moved or recycled to, and no shadow copy has it. Holds its name.
    #[error(
        "{}",
        said(english!("“{name}” is no longer where it was moved or recycled to, and no shadow copy held it."), &[("name", .0.as_str())])
    )]
    Gone(String),
    /// The item is a folder that was moved, which this restore does not copy.
    #[error("{}", said(english!("Copy a moved folder from where it is now."), &[]))]
    MovedFolder,
    /// The item couldn't be copied back.
    #[error("{}", said(english!("Couldn't restore it: {error}"), &[("error", &.0.to_string())]))]
    Copy(io::Error),
    /// Only files can be staged.
    #[error("{}", said(english!("Only files can be staged for preview or comparison."), &[]))]
    NotAFile,
    /// The file's content is no longer where the USN journal says it went.
    #[error("{}", said(english!("The file's content is no longer where the USN journal says it went."), &[]))]
    NotOnDisk,
    /// A previous version couldn't be restored or copied out.
    #[error(transparent)]
    Version(#[from] crate::versions::Error),
    /// The index service couldn't be asked.
    #[error(transparent)]
    Index(#[from] glint_index::client::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

fn to_model_entries(folder: &Path, raw: Vec<fsx::Entry>) -> Vec<FileEntry> {
    raw.into_iter()
        .map(|e| {
            with_details(
                RawEntry {
                    name: e.name,
                    path: e.path,
                    dir: e.dir,
                    size: e.size,
                    modified: e.modified,
                    attrs: e.attrs,
                    ..RawEntry::default()
                },
                folder,
            )
        })
        .collect()
}

fn day_bucket(ts_ms: i64) -> i64 {
    ts_ms.div_euclid(86_400_000) * 86_400_000
}

fn usn_moments(folder: &str) -> Vec<Moment> {
    let clean = folder.trim_end_matches(['\\', '/']);
    if clean.len() < 3 {
        return Vec::new();
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    let since = now_ms.saturating_sub(30 * 86_400_000);
    let Ok(ans) = glint_index::client::history(&glint_index::proto::HistoryRequest {
        query: clean.to_string(),
        since,
        max: 500,
    }) else {
        return Vec::new();
    };
    let prefix = format!("{clean}\\").to_lowercase();
    let mut by_day: HashMap<i64, (i64, usize)> = HashMap::new();
    for ev in ans.events {
        let p_lower = ev.path.to_lowercase();
        let Some(rest) = p_lower.strip_prefix(&prefix) else {
            continue;
        };
        if rest.is_empty() || rest.contains('\\') {
            continue;
        }
        if matches!(
            ev.kind,
            glint_index::proto::Kind::Deleted
                | glint_index::proto::Kind::Recycled
                | glint_index::proto::Kind::Moved
                | glint_index::proto::Kind::Renamed
        ) {
            let day = day_bucket(ev.time);
            let slot = by_day.entry(day).or_insert((ev.time, 0));
            slot.0 = slot.0.max(ev.time);
            slot.1 += 1;
        }
    }
    by_day
        .into_iter()
        .map(|(day, (latest, count))| journal_day(day, latest, count))
        .collect()
}

/// The moment for one day of the journal: `count` changes, the last at `latest`. The count is said in the interface's
/// language, in its forms for a count.
fn journal_day(day: i64, latest: i64, count: usize) -> Moment {
    Moment {
        id: format!("usn-{day}"),
        timestamp_ms: latest,
        kind: MomentKind::JournalDay,
        detail: glint_model::format::plural(count, "change"),
        shadow_path: None,
    }
}

/// Receives a batch of moments as soon as one source has them, and answers whether anyone still wants them:
/// `Break` once nobody does, which stops the sources still at work. Batches arrive in whatever order the sources
/// finish, possibly from several threads at once; the receiver merges them with glint-model's `merge_moments`, whose
/// order depends only on the moments, so the timeline reads the same whichever came first.
pub type MomentSink = Arc<dyn Fn(Vec<Moment>) -> ControlFlow<()> + Send + Sync>;

/// Streams every historical moment available for `folder` to `sink`: Windows shadow copies and the NTFS USN
/// journal, each reported the moment it is known. Returns when both have answered; once `sink` refuses a batch, the
/// shadow copies not looked at yet are left.
///
/// # Errors
///
/// When the task that finds the moments fails.
pub async fn stream_moments(folder: String, sink: MomentSink) -> Result<(), JoinError> {
    spawn_blocking(move || stream_local_moments(&folder, &*sink)).await
}

/// Windows shadow copies of the drive that hold `folder` (non-admin via glint-index or a device probe). Stops, with
/// what it found, once `unwanted` is set.
fn vss_moments(folder: &str, unwanted: &AtomicBool) -> Vec<Moment> {
    let mut moments = Vec::new();
    if let Ok(norm) = fsx::normalize_exact(folder)
        && let Some((drive, rest)) = norm.split_at_checked(2).filter(|(drive, _)| drive.ends_with(':'))
    {
        let rest = rest.trim_start_matches('\\');
        for snap in crate::versions::snapshots()
            .into_iter()
            .filter(|s| s.drive.eq_ignore_ascii_case(drive))
        {
            if unwanted.load(Ordering::Relaxed) {
                break;
            }
            let at = format!("{}{rest}", snap.root);
            if fsx::stat(Path::new(&at)).is_some_and(|s| s.dir) {
                moments.push(Moment {
                    id: format!("vss-{}", snap.root),
                    timestamp_ms: snap.created,
                    kind: if snap.exact {
                        MomentKind::RestorePoint
                    } else {
                        MomentKind::ShadowCopy
                    },
                    detail: snap.drive,
                    shadow_path: Some(at),
                });
            }
        }
    }
    moments
}

/// Asks shadow copies and the USN journal at the same time, and hands `sink` each one's moments as it finishes.
/// Returns when both have.
fn stream_local_moments(folder: &str, sink: &(dyn Fn(Vec<Moment>) -> ControlFlow<()> + Sync)) {
    ask_both(|unwanted| vss_moments(folder, unwanted), || usn_moments(folder), sink);
}

/// Runs `slow` on a thread of its own and `quick` on this one, and hands `sink` each one's moments as it finishes.
/// Once `sink` refuses a batch, `slow` is told through the flag it is given. Returns when both have.
fn ask_both(
    slow: impl FnOnce(&AtomicBool) -> Vec<Moment> + Send,
    quick: impl FnOnce() -> Vec<Moment>,
    sink: &(dyn Fn(Vec<Moment>) -> ControlFlow<()> + Sync),
) {
    let unwanted = AtomicBool::new(false);
    let report = |moments: Vec<Moment>| {
        if !moments.is_empty() && sink(moments).is_break() {
            unwanted.store(true, Ordering::Relaxed);
        }
    };
    std::thread::scope(|scope| {
        scope.spawn(|| report(slow(&unwanted)));
        report(quick());
    });
}

/// Inspects `folder` at `moment`, returning entries diffed against the live folder today.
///
/// # Errors
///
/// Any error from `inspect_moment_sync`, or from the task that runs it.
pub async fn inspect_moment(folder: PathBuf, moment: Moment) -> Result<Vec<TimeEntry>, Error> {
    spawn_blocking(move || inspect_moment_sync(&folder, &moment)).await?
}

/// Compares `folder` as it was at `moment` with today's.
///
/// # Errors
///
/// When the moment has no shadow copy path or the folder can't be read there, or the journal can't be read.
pub(crate) fn inspect_moment_sync(folder: &Path, moment: &Moment) -> Result<Vec<TimeEntry>, Error> {
    // An empty listing would say every file in the shadow copy was deleted, each with a Restore offer.
    let now_raw = fsx::read_dir(folder).map_err(Error::ReadFolder)?;
    let now_entries = to_model_entries(folder, now_raw);

    match moment.kind.source() {
        MomentSource::VssShadow => {
            let shadow_path = Path::new(moment.shadow_path.as_deref().ok_or(Error::NoShadowPath)?);
            let then_raw = fsx::read_dir(shadow_path).map_err(Error::ReadShadow)?;
            let then_entries = to_model_entries(shadow_path, then_raw);
            Ok(diff_entries(&then_entries, &now_entries, |entry| {
                RestoreSource::ShadowPath(entry.path.clone())
            }))
        }
        // The change journal is asked about the folder by its path as text.
        MomentSource::UsnActivity => inspect_usn_moment(&into_text(folder), moment, &now_entries),
    }
}

/// Compares `folder` now with the change journal's record up to `moment`.
///
/// # Errors
///
/// When the change journal can't be opened or read.
fn inspect_usn_moment(folder: &str, moment: &Moment, now_entries: &[FileEntry]) -> Result<Vec<TimeEntry>, Error> {
    let clean = folder.trim_end_matches(['\\', '/']);
    let day = day_bucket(moment.timestamp_ms);
    let ans = glint_index::client::history(&glint_index::proto::HistoryRequest {
        query: clean.to_string(),
        since: day,
        max: 500,
    })?;
    let prefix = format!("{clean}\\").to_lowercase();
    let mut synthetic_then = now_entries.to_vec();
    let mut usn_targets: HashMap<String, (Option<PathBuf>, PathBuf)> = HashMap::new();

    for ev in ans.events {
        if day_bucket(ev.time) != day {
            continue;
        }
        let p_lower = ev.path.to_lowercase();
        let Some(rest) = p_lower.strip_prefix(&prefix) else {
            continue;
        };
        if rest.is_empty() || rest.contains('\\') {
            continue;
        }
        if !matches!(
            ev.kind,
            glint_index::proto::Kind::Deleted
                | glint_index::proto::Kind::Recycled
                | glint_index::proto::Kind::Moved
                | glint_index::proto::Kind::Renamed
        ) {
            continue;
        }
        let name = ev.path.rsplit('\\').next().unwrap_or(&ev.path).to_string();
        let key = name.to_lowercase();
        if usn_targets.contains_key(&key) {
            continue;
        }
        if !now_entries.iter().any(|n| n.name.eq_ignore_ascii_case(&name)) {
            synthetic_then.push(with_details(
                RawEntry {
                    name: name.into(),
                    dir: ev.dir,
                    size: 0,
                    modified: ev.time,
                    ..RawEntry::default()
                },
                folder,
            ));
        }
        usn_targets.insert(key, (ev.now.or(ev.to).map(PathBuf::from), PathBuf::from(ev.path)));
    }

    Ok(diff_entries(&synthetic_then, now_entries, |entry| {
        if let Some((now_path, was_path)) = usn_targets.get(&entry.name.to_lowercase()) {
            RestoreSource::UsnMoved {
                now_path: now_path.clone(),
                was_path: was_path.clone(),
            }
        } else {
            RestoreSource::UsnMoved {
                now_path: Some(entry.path.clone()),
                was_path: entry.path.clone(),
            }
        }
    }))
}

/// Restores `item` into `folder`, under the next free name when its own is taken.
///
/// # Errors
///
/// When the item is gone, its folder moved, or it can't be copied out of the shadow copy.
pub async fn restore_item(window: Window, folder: String, item: TimeEntry) -> Result<String, Error> {
    let dest = join_path(&folder, &item.name);
    match item.restore {
        RestoreSource::ShadowPath(from) => {
            let how = crate::versions::Restore::Beside;
            let restored = crate::versions::restore_version(window, from, PathBuf::from(dest), how).await?;
            // The window gets where it went as text, as from the journal's copy below.
            Ok(into_text(restored.at))
        }
        RestoreSource::UsnMoved { now_path, was_path } => {
            spawn_blocking(move || {
                let Some(cur) = now_path.filter(|p| p.exists()) else {
                    let name = was_path.file_name().unwrap_or_default();
                    return Err(Error::Gone(into_text(name)));
                };
                if cur.is_dir() {
                    return Err(Error::MovedFolder);
                }
                let mut target = PathBuf::from(&dest);
                if target.exists() {
                    // Every numbered name taken as well: fail rather than overwrite one.
                    let Some(free) = crate::queue::free_name(&target, &std::collections::HashSet::new()) else {
                        return Err(Error::Copy(io::Error::from(io::ErrorKind::AlreadyExists)));
                    };
                    target = free;
                }
                std::fs::copy(&cur, &target).map_err(Error::Copy)?;
                // The copy's path goes back as text, as `restore_version`'s does.
                Ok(into_text(target))
            })
            .await?
        }
    }
}

/// A file to read a historical item from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Staged {
    /// Where it is.
    pub path: PathBuf,
    /// Its size in bytes, which the journal doesn't tell of an item.
    pub size: u64,
}

/// A file to read `item` from for Compare with today, Quick Look, or Drag-out: a read-only copy out of a shadow
/// copy, or the file itself where the journal says it is now.
///
/// # Errors
///
/// When `item` isn't a file, or the copy can't be made.
pub async fn stage_item(item: TimeEntry) -> Result<Staged, Error> {
    if item.dir {
        return Err(Error::NotAFile);
    }
    let path = match item.restore {
        RestoreSource::ShadowPath(path) => crate::versions::version_copy(path).await?.into(),
        RestoreSource::UsnMoved { now_path, .. } => now_path.ok_or(Error::NotOnDisk)?,
    };
    match std::fs::metadata(&path) {
        Ok(found) if found.is_file() => Ok(Staged {
            path,
            size: found.len(),
        }),
        _ => Err(Error::NotOnDisk),
    }
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;
    use glint_model::time_machine::EntryDelta;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    fn activity(id: &str) -> Moment {
        Moment {
            id: id.into(),
            timestamp_ms: 0,
            kind: MomentKind::JournalDay,
            detail: String::new(),
            shadow_path: None,
        }
    }

    #[test]
    fn both_sources_hand_over_their_moments_while_someone_listens() {
        let got = Mutex::new(Vec::new());
        let take = |batch: Vec<Moment>| {
            got.lock().unwrap().extend(batch.into_iter().map(|m| m.id));
            ControlFlow::Continue(())
        };
        ask_both(|_| vec![activity("slow")], || vec![activity("quick")], &take);
        let mut got = got.into_inner().unwrap();
        got.sort();
        assert_eq!(got, ["quick", "slow"]);
    }

    #[test]
    fn the_slow_source_stops_once_nobody_wants_the_moments() {
        let stopped = AtomicBool::new(false);
        let refuse = |_: Vec<Moment>| ControlFlow::Break(());
        ask_both(
            |unwanted| {
                // Goes on looking, as a walk of many shadow copies would, until it is told nobody listens.
                let start = Instant::now();
                while !unwanted.load(Ordering::Relaxed) && start.elapsed() < Duration::from_secs(10) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                stopped.store(unwanted.load(Ordering::Relaxed), Ordering::Relaxed);
                vec![activity("slow")]
            },
            || vec![activity("quick")],
            &refuse,
        );
        assert!(stopped.into_inner(), "the slow source was told nobody listens");
    }

    #[test]
    fn a_moved_file_is_staged_where_it_is_now_with_the_size_it_has() {
        let path = std::env::temp_dir().join(format!("glint-tm-moved-{}.txt", std::process::id()));
        std::fs::write(&path, "moved").unwrap();
        let moved = TimeEntry {
            name: "moved.txt".into(),
            dir: false,
            size: 0,
            modified: 0,
            delta: EntryDelta::Deleted,
            restore: RestoreSource::UsnMoved {
                now_path: Some(path.clone()),
                was_path: "C:\\was\\moved.txt".into(),
            },
        };
        let staged = crate::host::async_runtime::block_on(stage_item(moved.clone()));
        assert_eq!(
            staged.unwrap(),
            Staged {
                path: path.clone(),
                size: 5
            }
        );
        std::fs::remove_file(&path).unwrap();
        let gone = crate::host::async_runtime::block_on(stage_item(moved));
        assert!(matches!(gone, Err(Error::NotOnDisk)), "{gone:?}");
    }

    #[test]
    fn a_shadow_copys_folder_is_compared_with_the_folder_now() {
        let dir = std::env::temp_dir().join(format!("glint-tm-shadow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // A plain folder stands in for the one in a shadow copy: both are listed by their path.
        let (then, now) = (dir.join("then"), dir.join("now"));
        std::fs::create_dir_all(&then).unwrap();
        std::fs::create_dir_all(&now).unwrap();
        std::fs::write(then.join("notes.txt"), "v1 notes\n").unwrap();
        std::fs::write(then.join("deleted_later.txt"), "precious data\n").unwrap();
        std::fs::write(now.join("notes.txt"), "v2 edited notes much longer\n").unwrap();

        let then = then.to_string_lossy().into_owned();
        let moment = Moment {
            id: "vss-test".into(),
            timestamp_ms: 0,
            kind: MomentKind::RestorePoint,
            detail: "C:".into(),
            shadow_path: Some(then.clone()),
        };
        let diff = inspect_moment_sync(&now, &moment).unwrap();
        let of = |name: &str| diff.iter().find(|e| e.name == name).unwrap();
        assert_eq!(diff.len(), 2);
        assert_eq!(of("deleted_later.txt").delta, EntryDelta::Deleted);
        assert_eq!(
            of("deleted_later.txt").restore,
            RestoreSource::ShadowPath(join_path(&then, "deleted_later.txt").into())
        );
        assert!(matches!(of("notes.txt").delta, EntryDelta::Modified { .. }));

        // Without its path there is nothing to compare with.
        let lost = Moment {
            shadow_path: None,
            ..moment
        };
        let lost = inspect_moment_sync(&now, &lost);
        assert!(matches!(lost, Err(Error::NoShadowPath)), "{lost:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A folder that can't be listed is an error, not an empty folder: every file in the shadow copy would
    /// otherwise show as deleted, each with a Restore offer that makes a duplicate beside the original.
    #[test]
    fn a_folder_that_cannot_be_listed_is_an_error_not_all_deleted() {
        let dir = std::env::temp_dir().join(format!("glint-tm-unlisted-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let then = dir.join("then");
        std::fs::create_dir_all(&then).unwrap();
        std::fs::write(then.join("kept.txt"), "x").unwrap();
        let moment = Moment {
            id: "vss-test".into(),
            timestamp_ms: 0,
            kind: MomentKind::RestorePoint,
            detail: "C:".into(),
            shadow_path: Some(then.to_string_lossy().into_owned()),
        };
        let answer = inspect_moment_sync(&dir.join("gone"), &moment);
        assert!(matches!(answer, Err(Error::ReadFolder(_))), "{answer:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A day of the journal counts its changes in the forms the interface's language has for a count, such as
    /// Arabic's for two. It said "2 change(s)" in every language.
    #[test]
    fn a_journal_days_changes_are_counted_in_the_languages_forms() {
        use glint_model::format::plural;
        use glint_model::i18n::{Language, speaking};
        let one = speaking(Language::En, || journal_day(20_000, 5, 1));
        assert_eq!(
            (one.id.as_str(), one.timestamp_ms, one.kind, one.detail.as_str()),
            ("usn-20000", 5, MomentKind::JournalDay, "1 change")
        );
        let (said, two) = speaking(Language::Ar, || (journal_day(20_000, 5, 2).detail, plural(2, "change")));
        assert_eq!(said, two);
    }

    /// Why an item couldn't be restored or staged from a moment is said in the interface's language; Windows' words
    /// and the item's name go in as they are.
    #[test]
    fn why_a_moment_was_not_restored_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || {
            [
                Error::NoShadowPath,
                Error::ReadShadow(io::Error::other("Access is denied.")),
                Error::Gone("a.txt".into()),
                Error::MovedFolder,
                Error::Copy(io::Error::other("Access is denied.")),
                Error::NotAFile,
                Error::NotOnDisk,
                Error::ReadFolder(io::Error::other("Access is denied.")),
            ]
            .map(|error| error.to_string())
        });
        for text in &said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
        assert!(said[2].contains("“a.txt”"), "{}", said[2]);
        assert!(said[4].contains("Access is denied."), "{}", said[4]);
    }
}
