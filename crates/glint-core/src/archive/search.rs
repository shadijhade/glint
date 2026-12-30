//! Searching a folder in an archive by name, with the meaning fd's search gives a query.

use super::open::{enter, spot};
use super::tree::ROOT;
use super::{Failure, guarded};
use crate::fsx::Entry;
use glint_index::query::{Excludes, NameMatcher, is_hidden};
use glint_query::{Item, Kind, Query, TimeUnit, age_secs, fold, parse};
use std::sync::atomic::{AtomicBool, Ordering};

/// Searches a folder in an archive and the folders in it by name, with the meaning fd's search has
/// (`glint_index::query`), for `find::find_files`. Returns the engine's name ("zip" or "7z") and
/// whether it stopped at `max`. None when `root` doesn't go into an archive.
pub fn search(
    root: &str,
    query: &str,
    hidden: bool,
    exclude: &[String],
    max: Option<usize>,
    stop: &AtomicBool,
    push: &mut dyn FnMut(Entry),
) -> Option<Result<(&'static str, bool), Failure>> {
    let found = spot(root)?;
    Some(found.and_then(|spot| {
        let (archive, start) = if spot.node().dir {
            (spot.archive.clone(), spot.node)
        } else {
            (guarded(|| enter(&spot.archive, spot.node))?.0, ROOT)
        };
        // find_files has checked the query: it reads, and asks for something.
        let Query { names, filters } = parse(query).map_err(|e| Failure::Unsupported(e.to_string()))?;
        let matcher = NameMatcher::from_terms(names);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        let excludes = Excludes::new(exclude);
        let max = max.filter(|&m| m > 0).unwrap_or(usize::MAX);
        let base = root.trim_end_matches(['\\', '/']);
        let mut found = 0;
        let mut stack: Vec<(u32, String)> = vec![(start, base.to_string())];
        while let Some((folder, path)) = stack.pop() {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            for &child in &archive.tree.node(folder).children {
                let c = archive.tree.node(child);
                let folded = (!c.name.is_ascii()).then(|| fold(&c.name));
                let folded = folded.as_deref().map(str::as_bytes);
                if (!hidden && is_hidden(c.attrs, c.name.as_bytes())) || excludes.name(c.name.as_bytes(), folded) {
                    continue;
                }
                let full = format!("{path}\\{}", c.name);
                let full_folded = (matcher.has_paths() && !full.is_ascii()).then(|| fold(&full));
                if matcher.matches_in(
                    c.name.as_bytes(),
                    folded,
                    full_folded.as_deref().unwrap_or(&full).as_bytes(),
                ) && filters.accepts(Item {
                    name: c.name.as_bytes(),
                    folded,
                    kind: Kind::of_dir(c.dir),
                    size: Some(c.size),
                    age_secs: age_secs(now, c.modified, TimeUnit::Millis),
                }) {
                    if found == max {
                        return Ok((archive.format.label(), true));
                    }
                    found += 1;
                    push(Entry {
                        name: c.name.to_string().into(),
                        path: Some(full.clone().into()),
                        dir: c.dir,
                        size: c.size,
                        modified: c.modified,
                        attrs: c.attrs,
                        ..Entry::default()
                    });
                }
                if c.dir {
                    stack.push((child, full));
                }
            }
        }
        Ok((archive.format.label(), false))
    }))
}
