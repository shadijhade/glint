//! Folder sizes and disk-usage maps of a folder in an archive, from the archive's own sizes.

use super::open::{enter, spot};
use super::tree::{ROOT, number};
use super::{Failure, Format, guarded};
use shadui_index::proto::{NO_PARENT, UsageNode};

/// A folder's total, each of its subfolders' (by name), and the engine that answered ("zip", "7z").
pub type Sizes = (u64, Vec<(String, u64)>, &'static str);

/// Every subfolder's total, from the archive's own sizes, for `sizes::folder_sizes`. None when
/// `path` doesn't go into an archive.
#[must_use]
pub fn folder_sizes(path: &str) -> Option<Result<Sizes, Failure>> {
    let found = spot(path)?;
    Some(found.and_then(|spot| {
        let (archive, node) = if spot.node().dir {
            (spot.archive.clone(), spot.node)
        } else {
            (guarded(|| enter(&spot.archive, spot.node))?.0, ROOT)
        };
        let n = archive.tree.node(node);
        let sizes = n
            .children
            .iter()
            .map(|&c| archive.tree.node(c))
            .filter(|c| c.dir)
            .map(|c| (c.name.to_string(), c.size))
            .collect();
        Ok((n.size, sizes, archive.format.label()))
    }))
}

/// A map's items, whether smaller ones were left out, and the archive's format (the engine).
pub type Usage = (Vec<UsageNode>, bool, Format);

/// A disk-usage map of a folder in an archive, from the archive's own sizes, for `usage::disk_usage`,
/// in the order the index gives one: the folder first, then breadth first, each folder's items
/// together and biggest first, empty ones left out, `depth` levels down. When there are more than
/// `max_items`, the biggest are kept (with the folders they're in), and the flag says so. Also gives
/// the archive's format, the engine that answered.
#[must_use]
pub fn usage(path: &str, depth: u32, max_items: u32) -> Option<Result<Usage, Failure>> {
    let found = spot(path)?;
    Some(found.and_then(|spot| {
        let (archive, top) = if spot.node().dir {
            (spot.archive.clone(), spot.node)
        } else {
            (guarded(|| enter(&spot.archive, spot.node))?.0, ROOT)
        };
        let tree = &archive.tree;
        let mut within = Vec::new();
        let mut queue = std::collections::VecDeque::from([(top, 0u32)]);
        while let Some((node, level)) = queue.pop_front() {
            if level >= depth {
                continue;
            }
            for &child in &tree.node(node).children {
                let c = tree.node(child);
                if c.size > 0 {
                    within.push(child);
                    if c.dir {
                        queue.push_back((child, level + 1));
                    }
                }
            }
        }
        let limited = within.len() > max_items as usize;
        if limited {
            within.sort_unstable_by_key(|&n| std::cmp::Reverse(tree.node(n).size));
            within.truncate(max_items as usize);
        }
        // What's kept, and the folders it's in (a folder is never smaller than what's in it,
        // but ties at the cut could leave one out).
        let mut keep = std::collections::HashSet::new();
        for n in within {
            let mut at = n;
            while at != top && keep.insert(at) {
                at = tree.node(at).parent;
            }
        }
        let t = tree.node(top);
        let mut nodes = vec![UsageNode {
            parent: NO_PARENT,
            name: String::new(),
            dir: true,
            size: t.size,
            modified: t.modified,
            attrs: t.attrs,
        }];
        let mut queue = std::collections::VecDeque::from([(top, 0u32)]);
        while let Some((node, at)) = queue.pop_front() {
            let mut children: Vec<u32> = tree
                .node(node)
                .children
                .iter()
                .copied()
                .filter(|c| keep.contains(c))
                .collect();
            children.sort_by(|&a, &b| {
                tree.node(b)
                    .size
                    .cmp(&tree.node(a).size)
                    .then_with(|| tree.node(a).name.cmp(&tree.node(b).name))
            });
            for child in children {
                let c = tree.node(child);
                let index = number(nodes.len());
                nodes.push(UsageNode {
                    parent: at,
                    name: c.name.to_string(),
                    dir: c.dir,
                    size: c.size,
                    modified: c.modified,
                    attrs: c.attrs,
                });
                if c.dir {
                    queue.push_back((child, index));
                }
            }
        }
        Ok((nodes, limited, archive.format))
    }))
}
