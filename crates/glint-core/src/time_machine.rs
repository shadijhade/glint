//! Live Folder Time-Machine Scrubber engine.
//!
//! Unifies Windows shadow copies (`versions.rs`) and the NTFS USN journal (`shadui-index`) into a single
//! timeline per folder.

use crate::fsx::{self, blocking};
use crate::host::Window;
use glint_model::entries::{FileEntry, RawEntry, with_details};
use glint_model::paths::join_path;
use glint_model::time_machine::{Moment, MomentSource, RestoreSource, TimeEntry, diff_entries};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn to_model_entries(folder: &str, raw: Vec<fsx::Entry>) -> Vec<FileEntry> {
    raw.into_iter()
        .map(|e| {
            let full = e.path.unwrap_or_else(|| join_path(folder, &e.name));
            let mut item = with_details(
                RawEntry {
                    name: e.name,
                    dir: e.dir,
                    size: e.size,
                    modified: e.modified,
                    attrs: e.attrs,
                    ..RawEntry::default()
                },
                folder,
            );
            item.path = full;
            item
        })
        .collect()
}

fn day_bucket(ts_ms: i64) -> i64 {
    ts_ms.div_euclid(86_400_000) * 86_400_000
}

fn usn_moments(folder: &str) -> Vec<Moment> {
    #[cfg(not(windows))]
    {
        let _ = folder;
        Vec::new()
    }
    #[cfg(windows)]
    {
        let clean = folder.trim_end_matches(['\\', '/']);
        if clean.len() < 3 {
            return Vec::new();
        }
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let since = now_ms.saturating_sub(30 * 86_400_000);
        let Ok(ans) = shadui_index::client::history(&shadui_index::proto::HistoryRequest {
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
                shadui_index::proto::Kind::Deleted
                    | shadui_index::proto::Kind::Recycled
                    | shadui_index::proto::Kind::Moved
                    | shadui_index::proto::Kind::Renamed
            ) {
                let day = day_bucket(ev.time);
                let slot = by_day.entry(day).or_insert((ev.time, 0));
                slot.0 = slot.0.max(ev.time);
                slot.1 += 1;
            }
        }
        by_day
            .into_iter()
            .map(|(day, (latest, count))| Moment {
                id: format!("usn-{day}"),
                timestamp_ms: latest,
                label: "Journal activity".to_string(),
                detail: format!("{count} change(s)"),
                source: MomentSource::UsnActivity,
                shadow_path: None,
            })
            .collect()
    }
}

/// Receives a batch of moments as soon as one source has them. Batches arrive in whatever order the sources
/// finish, possibly from several threads at once; the receiver merges them with glint-model's
/// `merge_moments`, whose order depends only on the moments, so the timeline reads the same whichever came first.
pub type MomentSink = Arc<dyn Fn(Vec<Moment>) + Send + Sync>;

/// Streams every historical moment available for `folder` to `sink`: Windows shadow copies and the NTFS USN
/// journal, each reported the moment it is known. Returns when both have answered.
pub async fn stream_moments(folder: String, sink: MomentSink) -> Result<(), String> {
    blocking(move || {
        stream_local_moments(&folder, &*sink);
        Ok(())
    })
    .await
}

/// Windows shadow copies of the drive that hold `folder` (non-admin via shadui-index or a device probe).
fn vss_moments(folder: &str) -> Vec<Moment> {
    let mut moments = Vec::new();
    if let Ok(norm) = fsx::normalize(folder)
        && let Some((drive, rest)) = norm.split_at_checked(2).filter(|(drive, _)| drive.ends_with(':'))
    {
        let rest = rest.trim_start_matches('\\');
        for snap in crate::versions::snapshots()
            .into_iter()
            .filter(|s| s.drive.eq_ignore_ascii_case(drive))
        {
            let at = format!("{}{rest}", snap.root);
            if fsx::stat(&at).is_some_and(|s| s.dir) {
                moments.push(Moment {
                    id: format!("vss-{}", snap.root),
                    timestamp_ms: snap.created,
                    label: if snap.exact {
                        "Restore point".to_string()
                    } else {
                        "Shadow copy".to_string()
                    },
                    detail: snap.drive,
                    source: MomentSource::VssShadow,
                    shadow_path: Some(at),
                });
            }
        }
    }
    moments
}

/// Asks shadow copies and the USN journal at the same time, and hands `sink` each one's moments as it finishes.
/// Returns when both have.
fn stream_local_moments(folder: &str, sink: &(dyn Fn(Vec<Moment>) + Sync)) {
    let report = |moments: Vec<Moment>| {
        if !moments.is_empty() {
            sink(moments);
        }
    };
    std::thread::scope(|scope| {
        scope.spawn(|| report(vss_moments(folder)));
        report(usn_moments(folder));
    });
}

/// Inspects `folder` at `moment`, returning entries diffed against the live folder today.
pub async fn inspect_moment(folder: String, moment: Moment) -> Result<Vec<TimeEntry>, String> {
    blocking(move || inspect_moment_sync(&folder, &moment)).await
}

pub(crate) fn inspect_moment_sync(folder: &str, moment: &Moment) -> Result<Vec<TimeEntry>, String> {
    let now_raw = fsx::read_dir(folder).unwrap_or_default();
    let now_entries = to_model_entries(folder, now_raw);

    match moment.source {
        MomentSource::VssShadow => {
            let shadow_path = moment
                .shadow_path
                .as_deref()
                .ok_or_else(|| "Missing shadow copy path".to_string())?;
            let then_raw = fsx::read_dir(shadow_path).map_err(|e| format!("Couldn't read shadow copy: {e}"))?;
            let then_entries = to_model_entries(shadow_path, then_raw);
            Ok(diff_entries(&then_entries, &now_entries, |entry| {
                RestoreSource::ShadowPath(entry.path.clone())
            }))
        }
        MomentSource::UsnActivity => inspect_usn_moment(folder, moment, &now_entries),
    }
}

fn inspect_usn_moment(folder: &str, moment: &Moment, now_entries: &[FileEntry]) -> Result<Vec<TimeEntry>, String> {
    #[cfg(not(windows))]
    {
        let _ = (folder, moment, now_entries);
        Ok(Vec::new())
    }
    #[cfg(windows)]
    {
        let clean = folder.trim_end_matches(['\\', '/']);
        let day = day_bucket(moment.timestamp_ms);
        let ans = shadui_index::client::history(&shadui_index::proto::HistoryRequest {
            query: clean.to_string(),
            since: day,
            max: 500,
        })
        .map_err(|e| e.to_string())?;
        let prefix = format!("{clean}\\").to_lowercase();
        let mut synthetic_then = now_entries.to_vec();
        let mut usn_targets: HashMap<String, (Option<String>, String)> = HashMap::new();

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
                shadui_index::proto::Kind::Deleted
                    | shadui_index::proto::Kind::Recycled
                    | shadui_index::proto::Kind::Moved
                    | shadui_index::proto::Kind::Renamed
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
                        name,
                        dir: ev.dir,
                        size: 0,
                        modified: ev.time,
                        ..RawEntry::default()
                    },
                    folder,
                ));
            }
            usn_targets.insert(key, (ev.now.or(ev.to), ev.path));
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
}

/// Restores `item` back into `folder` (either beside existing items or replacing via Recycle Bin).
pub async fn restore_item(window: Window, folder: String, item: TimeEntry, replace: bool) -> Result<String, String> {
    let dest = join_path(&folder, &item.name);
    match item.restore {
        RestoreSource::ShadowPath(from) => crate::versions::restore_version(window, from, dest, replace).await,
        RestoreSource::UsnMoved { now_path, was_path } => {
            let owner = crate::shell::owner(&window);
            blocking(move || {
                let Some(cur) = now_path.filter(|p| Path::new(p).exists()) else {
                    return Err(format!(
                        "“{}” is no longer at its moved or recycled path (no shadow copy held it)",
                        Path::new(&was_path)
                            .file_name()
                            .map(|n| n.to_string_lossy())
                            .unwrap_or_default()
                    ));
                };
                let mut target = PathBuf::from(&dest);
                if target.exists() {
                    if replace {
                        crate::shell::recycle(owner, vec![dest.clone()]).map_err(|e| e.to_string())?;
                    } else {
                        target = crate::queue::free_name(&target);
                    }
                }
                if Path::new(&cur).is_dir() {
                    return Err("Copy moved folders directly from their current location".into());
                }
                std::fs::copy(&cur, &target).map_err(|e| format!("Couldn't restore it: {e}"))?;
                Ok(target.to_string_lossy().into_owned())
            })
            .await
        }
    }
}

/// A file to read `item` from for Compare with today, Quick Look, or Drag-out: a read-only copy out of a shadow
/// copy, or the file itself where the journal says it is now.
pub async fn stage_item(item: TimeEntry) -> Result<String, String> {
    if item.dir {
        return Err("Only files can be staged for preview or comparison".into());
    }
    match item.restore {
        RestoreSource::ShadowPath(path) => crate::versions::version_copy(path).await,
        RestoreSource::UsnMoved { now_path, .. } => {
            let Some(cur) = now_path.filter(|p| Path::new(p).is_file()) else {
                return Err("File content is no longer on disk in the USN journal".into());
            };
            Ok(cur)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::time_machine::EntryDelta;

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
            label: "Restore point".into(),
            detail: "C:".into(),
            source: MomentSource::VssShadow,
            shadow_path: Some(then.clone()),
        };
        let diff = inspect_moment_sync(&now.to_string_lossy(), &moment).unwrap();
        let of = |name: &str| diff.iter().find(|e| e.name == name).unwrap();
        assert_eq!(diff.len(), 2);
        assert_eq!(of("deleted_later.txt").delta, EntryDelta::Deleted);
        assert_eq!(
            of("deleted_later.txt").restore,
            RestoreSource::ShadowPath(join_path(&then, "deleted_later.txt"))
        );
        assert!(matches!(of("notes.txt").delta, EntryDelta::Modified { .. }));

        // Without its path there is nothing to compare with.
        let lost = Moment {
            shadow_path: None,
            ..moment
        };
        assert!(inspect_moment_sync(&now.to_string_lossy(), &lost).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
