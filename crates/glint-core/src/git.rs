//! Git commits for Time Machine: which hold a folder, what was in it at each, and a file or folder out of one. Read
//! with gitoxide, which only reads: nothing here writes to a repository, runs git, or goes on the network.

use gix::bstr::ByteSlice;
use glint_model::cut::after_prefix;
use std::path::{Path, PathBuf};

/// `folder` as a path from `root` with forward slashes ("src/lib"), "" for the root itself; None when
/// it isn't in it.
fn inside(root: &Path, folder: &Path) -> Option<String> {
    let (root, folder) = (
        root.to_string_lossy().replace('/', "\\"),
        folder.to_string_lossy().replace('/', "\\"),
    );
    let (root, folder) = (root.trim_end_matches('\\'), folder.trim_end_matches('\\'));
    if folder.eq_ignore_ascii_case(root) {
        return Some(String::new());
    }
    let rest = after_prefix(folder, root).filter(|rest| rest.starts_with('\\'))?;
    Some(rest.trim_start_matches('\\').replace('\\', "/"))
}

/// Fast check for whether `folder` appears in HEAD or recent Git commits (used for the folder head's
/// Time Machine button): checks HEAD in O(depth) first, then caps the walk so untracked/ignored folders
/// like `target/` or `node_modules/` never scan tens of thousands of historical trees.
pub fn folder_has_commits(folder: &str) -> bool {
    const MAX_SCAN: usize = 256;
    let Ok(repo) = gix::discover(folder) else {
        return false;
    };
    let Some(workdir) = repo.workdir().map(Path::to_path_buf) else {
        return false;
    };
    let Some(relative) = inside(&workdir, Path::new(folder)) else {
        return false;
    };
    let Ok(head) = repo.head_id() else {
        return false;
    };
    if relative.is_empty() {
        return true;
    }
    if repo
        .find_commit(head.detach())
        .ok()
        .and_then(|c| c.tree().ok())
        .and_then(|t| t.lookup_entry_by_path(relative.as_str()).ok().flatten())
        .is_some_and(|e| e.mode().is_tree())
    {
        return true;
    }
    let Ok(walk) = repo.rev_walk([head.detach()]).all() else {
        return false;
    };
    for info in walk.skip(1).take(MAX_SCAN) {
        let Ok(info) = info else { continue };
        let Ok(commit) = repo.find_commit(info.id) else {
            continue;
        };
        let has_folder = commit
            .tree()
            .ok()
            .and_then(|tree| tree.lookup_entry_by_path(relative.as_str()).ok().flatten())
            .is_some_and(|entry| entry.mode().is_tree());
        if has_folder {
            return true;
        }
    }
    false
}

/// Returns up to `max` recent commits (`(oid_hex, time_ms, subject, repo_root)`) for the Git
/// repository containing `folder`, walking newest-first without modifying the repository.
pub fn folder_commits(folder: &str, max: usize) -> Vec<(String, i64, String, String)> {
    let Ok(repo) = gix::discover(folder) else {
        return Vec::new();
    };
    let Some(workdir) = repo.workdir().map(Path::to_path_buf) else {
        return Vec::new();
    };
    let Some(relative) = inside(&workdir, Path::new(folder)) else {
        return Vec::new();
    };
    let root = workdir
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .replace('/', "\\");
    let Ok(head) = repo.head_id() else {
        return Vec::new();
    };
    let Ok(walk) = repo.rev_walk([head.detach()]).all() else {
        return Vec::new();
    };
    let scan_limit = max.saturating_mul(64).max(2_048);
    let mut out = Vec::new();
    for info in walk.take(scan_limit) {
        if out.len() >= max {
            break;
        }
        let Ok(info) = info else { continue };
        let Ok(commit) = repo.find_commit(info.id) else {
            continue;
        };
        if !relative.is_empty() {
            let has_folder = commit
                .tree()
                .ok()
                .and_then(|tree| tree.lookup_entry_by_path(relative.as_str()).ok().flatten())
                .is_some_and(|entry| entry.mode().is_tree());
            if !has_folder {
                continue;
            }
        }
        let time_ms = commit.time().map(|t| t.seconds * 1000).unwrap_or(0);
        let msg = commit
            .message_raw()
            .ok()
            .map(|b| {
                let text = b.to_str_lossy();
                text.lines().next().unwrap_or("").trim().to_string()
            })
            .unwrap_or_default();
        out.push((info.id.to_hex().to_string(), time_ms, msg, root.clone()));
    }
    out
}

/// Relative forward-slash path of `path` within `repo_root` (`""` for the root itself).
pub fn rel_path_in(repo_root: &str, path: &str) -> Option<String> {
    inside(Path::new(repo_root), Path::new(path))
}

/// Resolves a full hex commit OID, `"HEAD"`, or branch/tag ref name without requiring `revision` rev-parse features.
fn resolve_commit<'repo>(repo: &'repo gix::Repository, rev: &str) -> Result<gix::Commit<'repo>, String> {
    let trimmed = rev.trim();
    if trimmed.eq_ignore_ascii_case("HEAD") {
        return repo.head_commit().map_err(|e| format!("Couldn't resolve HEAD: {e}"));
    }
    if let Ok(oid) = gix::ObjectId::from_hex(trimmed.as_bytes()) {
        return repo
            .find_commit(oid)
            .map_err(|e| format!("Commit not found ({rev}): {e}"));
    }
    let mut reference = repo
        .find_reference(trimmed)
        .map_err(|e| format!("Revision not found ({rev}): {e}"))?;
    let id = reference.peel_to_id().map_err(|e| e.to_string())?;
    repo.find_commit(id.detach()).map_err(|e| e.to_string())
}

/// Lists the direct entries of `folder` inside commit/rev `rev` of `repo_root`.
pub fn list_tree_at(repo_root: &str, rev: &str, folder: &str) -> Result<Vec<crate::fsx::Entry>, String> {
    let repo = gix::open(repo_root).map_err(|e| format!("Couldn't open repository: {e}"))?;
    let commit = resolve_commit(&repo, rev)?;
    let time_ms = commit.time().map(|t| t.seconds * 1000).unwrap_or(0);
    let root_tree = commit.tree().map_err(|e| e.to_string())?;
    let workdir = repo
        .workdir()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from(repo_root));
    let relative =
        inside(&workdir, Path::new(folder)).unwrap_or_else(|| folder.trim_matches(['\\', '/']).replace('\\', "/"));

    let target_tree = if relative.is_empty() {
        root_tree
    } else {
        let entry = root_tree
            .lookup_entry_by_path(relative.as_str())
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Folder not found in commit {rev}"))?;
        entry
            .object()
            .map_err(|e| e.to_string())?
            .try_into_tree()
            .map_err(|e| e.to_string())?
    };

    let mut entries = Vec::new();
    for item in target_tree.iter() {
        let Ok(entry) = item else { continue };
        let name = entry.filename().to_str_lossy().into_owned();
        if name == ".git" {
            continue;
        }
        let dir = entry.mode().is_tree();
        let size = if dir {
            0
        } else {
            repo.find_header(entry.object_id()).map(|h| h.size()).unwrap_or(0)
        };
        entries.push(crate::fsx::Entry {
            name,
            path: None,
            dir,
            size,
            modified: time_ms,
            attrs: if dir { 0x10 } else { 0x80 },
        });
    }
    Ok(entries)
}

/// Extracts a blob or directory tree at `rel_path` in commit/rev `rev` of `repo_root` to `dest`.
pub fn extract_blob_at(repo_root: &str, rev: &str, rel_path: &str, dest: &Path) -> Result<(), String> {
    let repo = gix::open(repo_root).map_err(|e| format!("Couldn't open repository: {e}"))?;
    let commit = resolve_commit(&repo, rev)?;
    let root_tree = commit.tree().map_err(|e| e.to_string())?;
    let rel = rel_path.trim_matches(['\\', '/']).replace('\\', "/");
    if rel.is_empty() {
        return write_git_tree(&root_tree, dest);
    }
    let entry = root_tree
        .lookup_entry_by_path(rel.as_str())
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("“{rel}” was not in {rev}"))?;
    if entry.mode().is_tree() {
        let subtree = entry
            .object()
            .map_err(|e| e.to_string())?
            .try_into_tree()
            .map_err(|e| e.to_string())?;
        write_git_tree(&subtree, dest)
    } else {
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let data = entry.object().map_err(|e| e.to_string())?.detach().data;
        std::fs::write(dest, data).map_err(|e| e.to_string())
    }
}

fn write_git_tree(tree: &gix::Tree<'_>, dest: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    for item in tree.iter() {
        let Ok(entry) = item else { continue };
        let name = entry.filename().to_str_lossy().into_owned();
        if name == ".git" || name == ".." || name == "." || name.contains(['\\', '/']) {
            continue;
        }
        let out = dest.join(&name);
        if entry.mode().is_tree() {
            let sub = entry
                .object()
                .map_err(|e| e.to_string())?
                .try_into_tree()
                .map_err(|e| e.to_string())?;
            write_git_tree(&sub, &out)?;
        } else {
            let data = entry.object().map_err(|e| e.to_string())?.detach().data;
            std::fs::write(&out, data).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_folder_in_its_repository() {
        assert_eq!(
            inside(Path::new(r"C:\Repos\App"), Path::new(r"c:\repos\app\src\lib")).as_deref(),
            Some("src/lib")
        );
        assert_eq!(
            inside(Path::new(r"C:\Repos\App\"), Path::new(r"C:\Repos\App")).as_deref(),
            Some("")
        );
        assert_eq!(inside(Path::new(r"C:\Repos\App"), Path::new(r"C:\Repos\Apple")), None);
    }
}
