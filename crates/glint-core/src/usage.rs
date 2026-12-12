//! Disk usage: a map of what fills a folder, its biggest files and folders a few levels down, like
//! WizTree or WinDirStat draw. From the instant search index when it has the folder (one request,
//! milliseconds), otherwise measured with the bundled pdu (parallel-disk-usage).

use crate::AppState;
use crate::fsx::{ms_since, stat_sized};
use crate::host::State;
use crate::host::async_runtime::spawn_blocking;
use crate::sizes::{self, Node};
pub use glint_index::proto::{GrowthSummary, NEW, NO_PARENT, UsageNode, WRITTEN};
use glint_model::num::{nearest_f32, saturating_i64};
use glint_model::paths::into_text;
use glint_model::usage::UsageEngine;
use std::collections::VecDeque;
use std::io::Read;
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// A folder mapped: its biggest items a few levels down, who measured them, and how.
#[derive(Debug)]
pub struct Measured {
    /// The folder that was mapped, as it was asked for.
    pub path: PathBuf,
    /// The folder first, then every item after the folder it's in, biggest first.
    pub nodes: Vec<UsageNode>,
    /// Milliseconds spent: the index's answer, pdu's whole run, or reading the archive's list.
    pub elapsed: f64,
    /// Which source gave the map.
    pub engine: UsageEngine,
    /// Whether the map was cut short, by smaller items left out or by a frame's size; they still count in their
    /// folders' sizes.
    pub limited: bool,
    /// pdu measured it because the index service runs, but is a version from before maps.
    pub service_too_old: bool,
    /// What grew was asked for, but the index service running is too old to say.
    pub growth_too_old: bool,
    /// What each item held at the index's daily mark closest to the time asked (`NEW`: it wasn't there;
    /// `WRITTEN`: a file written since), and the mark.
    pub growth: Option<(Vec<u64>, GrowthSummary)>,
}

/// What the index said to a map request.
enum Indexed {
    /// The map, whether it was cut short, and what its items held at a mark (when asked
    /// and known).
    Map(Vec<UsageNode>, bool, Option<(Vec<u64>, GrowthSummary)>),
    /// The service runs, but is a version from before maps: it drops a request it doesn't know.
    TooOld,
    /// It doesn't run, isn't allowed, or doesn't have the folder.
    No,
}

/// Asks the index for its map of `path`. Junctions and links are resolved first: the index knows each
/// folder by its real path.
fn index_usage(path: &Path, depth: u32, max_items: u32, since: Option<i64>) -> Indexed {
    use glint_index::client::{Error, usage};
    use glint_index::proto::UsageRequest;
    let Ok(real) = std::fs::canonicalize(path) else {
        return Indexed::No;
    };
    match usage(&UsageRequest {
        // The service's requests are text.
        path: into_text(real),
        depth,
        max_items,
        since,
    }) {
        Ok(map) => Indexed::Map(map.nodes, map.summary.limited, map.previous.zip(map.summary.growth)),
        Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => Indexed::TooOld,
        Err(_) => Indexed::No,
    }
}

/// Maps `path` down to `depth` levels with at most `max_items` items (the biggest); with `since` (Unix ms), what
/// each item held at the index's daily mark closest to then comes along. Each tab maps in its own `lane`, so one
/// pane's pdu run doesn't stop the other's. Fails with [`sizes::Error::Cancelled`] when a newer map in the lane, or
/// Stop, ended its pdu run.
///
/// # Errors
///
/// [`sizes::Error::Cancelled`] when a newer map in the tab or Stop ends it; otherwise when the worker can't be
/// started or its tree can't be read.
pub async fn disk_usage(
    state: State<'_, AppState>,
    path: PathBuf,
    depth: u32,
    max_items: u32,
    lane: String,
    since: Option<f64>,
) -> Result<Measured, sizes::Error> {
    let started = Instant::now();
    let (depth, max_items) = (depth.clamp(1, 32), max_items.clamp(1, 500_000));
    let since = since.map(saturating_i64);
    let slot = state.usage.slot(&lane);
    // A folder in an archive is named by text, as archives name what they hold.
    let asked = into_text(&path);
    if let Some(found) = spawn_blocking(move || crate::archive::usage(&asked, depth, max_items)).await? {
        slot.kill();
        let (nodes, limited, format) = found?;
        let elapsed = ms_since(started);
        return Ok(Measured {
            path,
            nodes,
            elapsed,
            engine: UsageEngine::Archive(format.label()),
            limited,
            service_too_old: false,
            growth_too_old: false,
            growth: None,
        });
    }
    let asked = path.clone();
    let too_old = match spawn_blocking(move || index_usage(&asked, depth, max_items, since)).await? {
        Indexed::Map(nodes, limited, growth) => {
            // A pdu run still going in this tab is for a map no longer wanted.
            slot.kill();
            let growth_too_old = since.is_some() && growth.is_none();
            let elapsed = ms_since(started);
            return Ok(Measured {
                path,
                nodes,
                elapsed,
                engine: UsageEngine::Index,
                limited,
                service_too_old: false,
                growth_too_old,
                growth,
            });
        }
        Indexed::TooOld => true,
        Indexed::No => false,
    };
    // Files and folders, `depth` levels below, apparent sizes in bytes; what's under a fifth of
    // `max_items`' share of the whole is left out by the worker, the rest cut to the biggest `max_items` here.
    let ratio = if max_items == 0 {
        0.0
    } else {
        1.0 / (nearest_f32(max_items) * 5.0)
    };
    // Started on a blocking thread too: Windows takes its time to start a program, and the runtime has few threads.
    spawn_blocking(move || {
        let (child, mut stdout) = sizes::start_worker(depth + 1, ratio, &[&path])?;
        let pid = slot.replace(child);
        let mut json = String::new();
        // What couldn't be read leaves the JSON incomplete, and parsing it reports that.
        crate::fsx::unreported(
            stdout.read_to_string(&mut json),
            crate::fsx::Unreported::NextStepReports,
        );
        if slot.finish(pid).is_none() {
            return Err(sizes::Error::Cancelled);
        }
        let (nodes, limited) = pdu_map(sizes::parse_tree(&json)?, &path, depth, max_items);
        let elapsed = ms_since(started);
        Ok(Measured {
            path,
            nodes,
            elapsed,
            engine: UsageEngine::Pdu,
            limited,
            service_too_old: too_old,
            growth_too_old: false,
            growth: None,
        })
    })
    .await?
}

/// The map of the folder `top` from pdu's `tree` of it, `depth` levels down, with at most `max_items` items, and
/// whether smaller items were left out.
fn pdu_map(tree: Node, top: &Path, depth: u32, max_items: u32) -> (Vec<UsageNode>, bool) {
    let mut nodes = biggest(pdu_nodes(tree, top), max_items as usize);
    let own = fill_in(&mut nodes);
    without_folder_entries(nodes.into_iter().map(|(node, _)| node).collect(), &own, depth)
}

/// Stops the tab's pdu run (Stop, the map closed, or the tab closed).
pub fn cancel_disk_usage(state: &State<'_, AppState>, lane: &str) {
    state.usage.close(lane);
}

/// pdu's tree in the index's order: the folder first, then breadth first, each folder's items
/// together and biggest first, empty ones left out; each with its full path (pdu names what's in a
/// folder by its own name, the top `top`). Only items with something below them are known to be
/// folders yet (see `fill_in`).
///
/// # Panics
///
/// If the listing has more than `u32::MAX` nodes, which `max_items` rules out.
fn pdu_nodes(root: Node, top: &Path) -> Vec<(UsageNode, PathBuf)> {
    let mut nodes = Vec::new();
    let mut queue = VecDeque::from([(root, NO_PARENT, top.to_path_buf())]);
    while let Some((mut node, parent, path)) = queue.pop_front() {
        let mut children = std::mem::take(&mut node.children);
        children.retain(|c| c.size > 0);
        children.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
        let name = if parent == NO_PARENT {
            String::new()
        } else {
            node.name.clone()
        };
        let dir = parent == NO_PARENT || !children.is_empty();
        let at = u32::try_from(nodes.len()).expect("a listing has at most `max_items` nodes");
        queue.extend(children.into_iter().map(|c| {
            let below = path.join(&c.name);
            (c, at, below)
        }));
        nodes.push((
            UsageNode {
                parent,
                name,
                dir,
                size: node.size,
                modified: 0,
                attrs: 0,
            },
            path,
        ));
    }
    nodes
}

/// The biggest `most` of `nodes` (a folder is at least as big as what's in it, so each one kept has
/// its folder kept too), in their order. What's cut goes into its folder's smaller items.
///
/// # Panics
///
/// If more than `u32::MAX` nodes are kept, which the number of nodes rules out.
fn biggest(nodes: Vec<(UsageNode, PathBuf)>, most: usize) -> Vec<(UsageNode, PathBuf)> {
    if nodes.len() <= most {
        return nodes;
    }
    let mut order: Vec<usize> = (0..nodes.len()).collect();
    order.sort_by(|&a, &b| nodes[b].0.size.cmp(&nodes[a].0.size).then(a.cmp(&b)));
    let mut wanted = vec![false; nodes.len()];
    for &i in order.iter().take(most) {
        wanted[i] = true;
    }
    let mut place = vec![NO_PARENT; nodes.len()];
    let mut kept = Vec::with_capacity(most);
    for (i, (node, path)) in nodes.into_iter().enumerate() {
        let parent = if i == 0 { NO_PARENT } else { place[node.parent as usize] };
        if i == 0 || (wanted[i] && parent != NO_PARENT) {
            place[i] = u32::try_from(kept.len()).expect("kept is a part of the nodes");
            kept.push((UsageNode { parent, ..node }, path));
        }
    }
    kept
}

/// pdu counts a folder's own entry in its size (`own`: its index of names, none for the smallest
/// folders on NTFS, 4 KB and up for the rest, 18 MB for WinSxS). Taken out, a folder above the depth
/// limit is what's in it plus what was left out of it (by pdu's cut or `biggest`), its "smaller
/// items", as Explorer's Properties and the index count it; left in, folders would show smaller items
/// that aren't there, most of the map for a folder of tiny files. Folders that then hold nothing go.
/// Also says whether anything was left out.
///
/// # Panics
///
/// If more than `u32::MAX` nodes are kept, which the number of nodes rules out.
fn without_folder_entries(mut nodes: Vec<UsageNode>, own: &[u64], depth: u32) -> (Vec<UsageNode>, bool) {
    let mut level = vec![0u32; nodes.len()];
    for i in 1..nodes.len() {
        level[i] = level[nodes[i].parent as usize] + 1;
    }
    // What's listed in each folder, as pdu counted it and as it's drawn.
    let mut counted = vec![0u64; nodes.len()];
    let mut inside = vec![0u64; nodes.len()];
    let mut left_out = false;
    // Items come after their folder, so going backwards sees every folder after what's in it.
    for i in (0..nodes.len()).rev() {
        let size = nodes[i].size;
        if nodes[i].dir && level[i] < depth {
            let smaller = size.saturating_sub(own[i]).saturating_sub(counted[i]);
            left_out |= smaller > 0;
            nodes[i].size = inside[i] + smaller;
        }
        if i > 0 {
            counted[nodes[i].parent as usize] += size;
            inside[nodes[i].parent as usize] += nodes[i].size;
        }
    }
    // Folders that held only their own entries have no room on the map.
    let mut place = vec![NO_PARENT; nodes.len()];
    let mut kept = Vec::with_capacity(nodes.len());
    for (i, node) in nodes.into_iter().enumerate() {
        let parent = if i == 0 { NO_PARENT } else { place[node.parent as usize] };
        if i == 0 || (parent != NO_PARENT && node.size > 0) {
            place[i] = u32::try_from(kept.len()).expect("kept is a part of the nodes");
            kept.push(UsageNode { parent, ..node });
        }
    }
    (kept, left_out)
}

/// Reads each item's attributes and date (without opening it, so online-only files stay online),
/// which also tells the folders pdu shows without contents (at the depth limit, or with only small
/// items) from files; and gives each folder's own entry, which pdu counts in its size. Several
/// threads, since a map can have thousands of items.
fn fill_in(nodes: &mut [(UsageNode, PathBuf)]) -> Vec<u64> {
    let mut own = vec![0u64; nodes.len()];
    let threads = std::thread::available_parallelism().map_or(4, NonZero::get).min(16);
    let chunk = nodes.len().div_ceil(threads).max(256);
    std::thread::scope(|scope| {
        for (part, own) in nodes.chunks_mut(chunk).zip(own.chunks_mut(chunk)) {
            scope.spawn(move || {
                for ((node, path), own) in part.iter_mut().zip(own) {
                    if let Some((found, size)) = stat_sized(path) {
                        node.dir |= found.dir;
                        node.attrs = found.attrs;
                        node.modified = found.modified;
                        if found.dir {
                            *own = size;
                        }
                    }
                }
            });
        }
    });
    own
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_pdu_trees_like_the_index() {
        let json = r#"{"schema-version":"2026-04-02","pdu":"0.24.0","unit":"bytes","tree":{"name":"C:\\x","size":1000,"children":[
            {"name":"small","size":100,"children":[{"name":"a.txt","size":100,"children":[]}]},
            {"name":"empty","size":0,"children":[]},
            {"name":"big","size":800,"children":[{"name":"deep","size":500,"children":[]},{"name":"b.bin","size":300,"children":[]}]},
            {"name":"c.log","size":100,"children":[]}]}}"#;
        let nodes = pdu_nodes(sizes::parse_tree(json).unwrap(), Path::new(r"C:\x"));
        let shape: Vec<_> = nodes
            .iter()
            .map(|(n, path)| (n.parent, n.name.as_str(), n.dir, n.size, path.to_str().unwrap()))
            .collect();
        assert_eq!(
            shape,
            [
                (NO_PARENT, "", true, 1000, r"C:\x"),
                (0, "big", true, 800, r"C:\x\big"),
                (0, "c.log", false, 100, r"C:\x\c.log"),
                (0, "small", true, 100, r"C:\x\small"),
                (1, "deep", false, 500, r"C:\x\big\deep"),
                (1, "b.bin", false, 300, r"C:\x\big\b.bin"),
                (3, "a.txt", false, 100, r"C:\x\small\a.txt"),
            ]
        );
        // The biggest 4, each with its folder; what's cut is the top folder's smaller items.
        let kept = biggest(nodes.clone(), 4);
        let shape: Vec<_> = kept.iter().map(|(n, _)| (n.parent, n.name.as_str())).collect();
        assert_eq!(shape, [(NO_PARENT, ""), (0, "big"), (1, "deep"), (1, "b.bin")]);
        let (kept, left_out) = without_folder_entries(kept.into_iter().map(|(n, _)| n).collect(), &[0; 4], 2);
        assert_eq!((kept[0].size, kept[1].size, left_out), (1000, 800, true));
        let all = biggest(nodes.clone(), 100);
        assert_eq!(all.len(), nodes.len());
        assert!(!without_folder_entries(all.into_iter().map(|(n, _)| n).collect(), &[0; 7], 2).1);
    }

    #[test]
    fn leaves_out_folder_entries() {
        let node = |parent, name: &str, dir, size| UsageNode {
            parent,
            name: name.into(),
            dir,
            size,
            modified: 0,
            attrs: 0,
        };
        // Two levels of C:\x as pdu counts them, with each folder's own 4 KB entry: sub (its entry and
        // a.txt), deep (its entry and inner, which is at the depth limit: its entry and 4 bytes below),
        // empty (only its entry) and b.bin.
        let nodes = vec![
            node(NO_PARENT, "", true, 20784),
            node(0, "sub", true, 4196),
            node(0, "deep", true, 8196),
            node(0, "empty", true, 4096),
            node(0, "b.bin", false, 200),
            node(1, "a.txt", false, 100),
            node(2, "inner", true, 4100),
        ];
        let own = [4096, 4096, 4096, 4096, 0, 0, 4096];
        let (fixed, left_out) = without_folder_entries(nodes.clone(), &own, 2);
        let shape: Vec<_> = fixed.iter().map(|n| (n.parent, n.name.as_str(), n.size)).collect();
        // Folders above the limit are what's in them; inner keeps its count, as nothing below it is known.
        let expected = vec![
            (NO_PARENT, "", 4400),
            (0, "sub", 100),
            (0, "deep", 4100),
            (0, "b.bin", 200),
            (1, "a.txt", 100),
            (2, "inner", 4100),
        ];
        assert_eq!((shape, left_out), (expected, false));
        // 50 bytes in sub that pdu left out (under its cut) are sub's smaller items, and count above it.
        let mut short = nodes;
        short[0].size += 50;
        short[1].size += 50;
        let (fixed, left_out) = without_folder_entries(short, &own, 2);
        assert_eq!(
            (
                fixed[0].size,
                fixed[1].size,
                fixed[4].name.as_str(),
                fixed[4].size,
                left_out
            ),
            (4450, 150, "a.txt", 100, true)
        );
    }

    /// pdu names what is in the folder it measured by their own names, and the folder's path, which a `String` can't
    /// hold, is kept whole: what pdu shows without contents is read, and so known for a folder.
    #[test]
    fn a_folder_named_with_an_unpaired_surrogate_is_mapped_with_what_is_in_it() {
        let dir = std::env::temp_dir().join(format!("shadui-usage-surrogate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (_, folder) = crate::testing::surrogate_names(&dir);
        let top = dir.join(folder);
        std::fs::create_dir(top.join("sub")).unwrap();
        std::fs::write(top.join("sub").join("a.txt"), b"hello").unwrap();
        // The tree a depth of 1 gives: sub, at the limit, without what's in it.
        let json =
            r#"{"unit":"bytes","tree":{"name":"top","size":5,"children":[{"name":"sub","size":5,"children":[]}]}}"#;
        let (nodes, _) = pdu_map(sizes::parse_tree(json).unwrap(), &top, 1, 100);
        let shape: Vec<_> = nodes.iter().map(|n| (n.name.as_str(), n.dir, n.modified > 0)).collect();
        assert_eq!(shape, [("", true, true), ("sub", true, true)]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reads_what_pdu_leaves_out() {
        let dir = std::env::temp_dir().join(format!("shadui-usage-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.txt"), b"hello").unwrap();
        let path = |name: &str| dir.join(name);
        let node = |parent, dir| UsageNode {
            parent,
            name: String::new(),
            dir,
            size: 5,
            modified: 0,
            attrs: 0,
        };
        // pdu shows a folder at its depth limit with no children: only reading it says it's a folder.
        let mut nodes = vec![
            (node(NO_PARENT, true), path("")),
            (node(0, false), path("sub")),
            (node(0, false), path("a.txt")),
            (node(0, false), path("gone")),
        ];
        let own = fill_in(&mut nodes);
        assert_eq!(
            nodes.iter().map(|(n, _)| n.dir).collect::<Vec<_>>(),
            [true, true, false, false]
        );
        assert!(nodes[2].0.modified > 1_600_000_000_000);
        assert_eq!((nodes[3].0.modified, own[2], own[3]), (0, 0, 0));
        // A folder's own entry, as pdu reads it (on NTFS 96 KB for these 300 names, none for a few).
        for i in 0..300 {
            std::fs::write(
                dir.join("sub").join(format!("a file with a longish name {i}.txt")),
                b"x",
            )
            .unwrap();
        }
        let own = fill_in(&mut nodes);
        assert_eq!(own[1], std::fs::symlink_metadata(dir.join("sub")).unwrap().len());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
