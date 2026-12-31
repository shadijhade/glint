//! Searches below a folder with the instant search index and with fd, and folder sizes from pdu's engine.

use super::{Error, OFF_LIMITS, Run};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};

/// Runs each of `queries` on the index below `root`, handing it every hit. What below `root` it
/// can't answer for (for fd), or None when the service is older than this app (such a one may read
/// "folder:" as part of a name) or answers for none of it.
pub(super) fn index_search(
    root: &str,
    queries: &[String],
    hidden: bool,
    skip: &[&str],
    stop: &AtomicBool,
    mut each: impl FnMut(glint_index::proto::Hit),
) -> Option<Vec<String>> {
    use glint_index::client::{self, Event};
    if !crate::find::service_is_current() {
        return None;
    }
    let mut skipped = None;
    let exclude: Vec<String> = OFF_LIMITS.iter().chain(skip).map(ToString::to_string).collect();
    for query in queries {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let request = glint_index::proto::SearchRequest {
            query: query.clone(),
            roots: vec![root.to_string()],
            hidden,
            exclude: exclude.clone(),
            max_results: None,
            matching: glint_index::proto::SearchMatching::default(),
            answer: glint_index::proto::SearchAnswer::default(),
        };
        let mut answered = false;
        let ran = client::search(&request, |event| {
            match event {
                Event::Plan { indexed, skipped: rest } => {
                    answered = !indexed.is_empty();
                    skipped.get_or_insert(rest);
                    return answered;
                }
                Event::Hits(hits) => hits.into_iter().for_each(&mut each),
                Event::Done { .. } => {}
            }
            !stop.load(Ordering::Relaxed)
        });
        if ran.is_err() || !answered {
            return None;
        }
    }
    Some(skipped.unwrap_or_default())
}

/// What fd prints for `flags` (and `pattern`) below `roots`, not looking into [`OFF_LIMITS`] or folders named as in
/// `skip`. A run per hundred roots, as Windows starts nothing with a command line of more than 32,767 characters: a
/// whole drive has thousands of folders that only share junk's name, and [`super::junk::find_junk`] looks into each.
///
/// # Errors
///
/// When fd can't be found or started, its output can't be read, or the run is stopped.
pub(super) fn fd_paths(
    flags: &[&str],
    pattern: Option<&str>,
    roots: &[String],
    skip: &[&str],
    run: &Run,
) -> Result<Vec<String>, Error> {
    let mut found = Vec::new();
    for roots in roots.chunks(100) {
        let mut command = crate::proc::tool("fd")?;
        command
            .args(["--color=never", "--absolute-path", "--no-ignore"])
            .args(flags);
        for name in OFF_LIMITS.iter().chain(skip) {
            // As NTFS and FAT spell it: $Recycle.Bin, $RECYCLE.BIN.
            command
                .arg(format!("--exclude={name}"))
                .arg(format!("--exclude={}", name.to_uppercase()));
        }
        match pattern {
            Some(pattern) => command.arg("--").arg(pattern).args(roots),
            None => roots
                .iter()
                .fold(&mut command, |c, root| c.arg("--search-path").arg(root)),
        };
        command
            .env_remove("MSYSTEM")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = crate::proc::spawn_tool(&mut command).map_err(Error::StartFd)?;
        let stdout = child.stdout.take().ok_or(Error::FdOutput)?;
        let pid = run.child.replace(child);
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            let path = line.trim_end_matches(['\\', '/']);
            if !path.is_empty() {
                found.push(path.to_string());
            }
        }
        let _ = run.child.finish(pid);
        run.stopped()?;
    }
    Ok(found)
}

/// Sizes of `paths` (full paths) with pdu's engine in the sizing worker (sizes.rs): a run per hundred, so
/// the command line stays short.
///
/// # Errors
///
/// When the sizing worker can't be started, its answer can't be read, or the run is stopped.
pub(super) fn sizes(paths: &[String], run: &Run) -> Result<HashMap<String, u64>, Error> {
    let mut sizes = HashMap::new();
    for chunk in paths.chunks(100) {
        let (child, mut stdout) = crate::sizes::start_worker(2, 0.0, chunk)?;
        let pid = run.child.replace(child);
        let mut json = String::new();
        // What couldn't be read leaves the JSON incomplete, and parsing it reports that.
        crate::fsx::unreported(
            stdout.read_to_string(&mut json),
            crate::fsx::Unreported::NextStepReports,
        );
        let _ = run.child.finish(pid);
        run.stopped()?;
        let tree = crate::sizes::parse_tree(&json)?;
        // Several paths are children of a "(total)", each by its path as asked; one is the tree itself.
        let nodes = if tree.name == "(total)" && chunk.len() > 1 {
            tree.children
        } else {
            vec![tree]
        };
        for node in nodes {
            sizes.insert(node.name.to_lowercase(), node.size);
        }
    }
    Ok(sizes)
}
