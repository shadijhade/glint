//! Which of the ledger's items a search finds. Neither the index nor fd lists them (they are inside an archive, or
//! on a drive whose streams and folders can't be written), so a search adds them itself, and the sidebar's counts
//! take the same ones: a tag's count is what a click on it finds.

use glint_index::query::{Excludes, is_hidden};
use glint_model::paths::path_key;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

/// What the counts of marks are of: what a search of `roots` finds that shows hidden items or not (`hidden`) and
/// skips `exclude`, as `FindOptions` has them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Searched {
    /// The folders searched, each with everything below it: every fixed and removable drive for This PC.
    pub roots: Vec<String>,
    /// Hidden items and what is in hidden folders too.
    pub hidden: bool,
    /// Names or globs skipped, with everything inside them.
    pub exclude: Vec<String>,
}

/// The rule a search applies to the ledger's items, as the index and fd apply it to theirs: an item under one of the
/// roots, with no part of its path below that root hidden (unless hidden items are wanted) or excluded. A part is
/// hidden when its name starts with a dot or the disk says so; a part the disk can't say about (inside an archive,
/// or gone) goes by its name.
pub(crate) struct LedgerReach {
    /// Each root as `path_key` makes it, with how many components its path has.
    roots: Vec<(String, usize)>,
    hidden: bool,
    excludes: Excludes,
    /// Whether the disk says each folder or item looked at is hidden.
    hidden_on_disk: HashMap<PathBuf, bool>,
}

impl LedgerReach {
    pub(crate) fn new(roots: &[String], hidden: bool, exclude: &[String]) -> Self {
        LedgerReach {
            roots: roots
                .iter()
                .map(|root| (path_key(root), Path::new(root).components().count()))
                .collect(),
            hidden,
            excludes: Excludes::new(exclude),
            hidden_on_disk: HashMap::new(),
        }
    }

    /// The rule for `searched`.
    pub(crate) fn of(searched: &Searched) -> Self {
        Self::new(&searched.roots, searched.hidden, &searched.exclude)
    }

    /// Whether a search finds the ledger's item at `path`.
    pub(crate) fn finds(&mut self, path: &str) -> bool {
        let path = path.trim_end_matches(['\\', '/']);
        let key = path_key(path);
        let Some(&(_, depth)) = self
            .roots
            .iter()
            .filter(|(root, _)| {
                key.strip_prefix(root.as_str())
                    .is_some_and(|below| below.starts_with(['\\', '/']))
            })
            .max_by_key(|&&(_, depth)| depth)
        else {
            return false;
        };
        // The ledger's names are text, so every part is.
        let parts: Vec<&str> = Path::new(path)
            .components()
            .skip(depth)
            .filter_map(|part| match part {
                Component::Normal(name) => name.to_str(),
                _ => None,
            })
            .collect();
        let mut at = Path::new(path).components().take(depth).collect::<PathBuf>();
        let mut relative = String::new();
        for name in parts {
            at.push(name);
            let folded = (!name.is_ascii()).then(|| glint_query::fold(name));
            let folded = folded.as_deref().map(str::as_bytes);
            if self.excludes.name(name.as_bytes(), folded) {
                return false;
            }
            if !relative.is_empty() {
                relative.push('\\');
            }
            relative.push_str(name);
            if self.excludes.has_paths() && self.excludes.path(&relative) {
                return false;
            }
            if !self.hidden && (is_hidden(0, name.as_bytes()) || self.hidden_on_disk(&at)) {
                return false;
            }
        }
        true
    }

    fn hidden_on_disk(&mut self, at: &Path) -> bool {
        use std::os::windows::fs::MetadataExt;
        *self
            .hidden_on_disk
            .entry(at.to_path_buf())
            .or_insert_with(|| std::fs::symlink_metadata(at).is_ok_and(|meta| is_hidden(meta.file_attributes(), b"")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_is_found_under_a_root_with_nothing_hidden_or_excluded_on_the_way() {
        let roots = [r"C:\".to_string(), r"Z:\Share".to_string()];
        let mut every = LedgerReach::new(&roots, true, &[]);
        let mut shown = LedgerReach::new(
            &roots,
            false,
            &["node_modules".into(), r"proj\build".into(), "ilik".into()],
        );
        for (path, by_every, by_shown) in [
            (r"C:\x.zip\a\report.pdf", true, true),
            (r"c:\X.ZIP\A\Report.pdf\", true, true),
            (r"Z:\Share\notes.txt", true, true),
            (r"Z:\Other\notes.txt", false, false),
            (r"Z:\Shared\notes.txt", false, false),
            (r"D:\x.zip\a.txt", false, false),
            (r"C:\x.zip\.git\a.txt", true, false),
            (r"C:\x.zip\.hidden.txt", true, false),
            (r"C:\x.zip\node_modules\a.txt", true, false),
            (r"C:\x.zip\Node_Modules", true, false),
            (r"C:\proj\build\out.txt", true, false),
            (r"C:\proj\builder\out.txt", true, true),
            (r"C:\other\proj\build\out.txt", true, true),
            (r"C:\ILIK\a.txt", true, false),
            (r"C:\ılık\a.txt", true, true),
        ] {
            assert_eq!(every.finds(path), by_every, "{path} with hidden items");
            assert_eq!(
                shown.finds(path),
                by_shown,
                "{path} without hidden items or the exclusions"
            );
        }
    }

    #[test]
    fn a_folder_the_disk_calls_hidden_hides_what_is_in_it() {
        let dir = std::env::temp_dir().join(format!("glint-ledger-reach-{}", std::process::id()));
        let secret = dir.join("Secret");
        std::fs::create_dir_all(&secret).unwrap();
        crate::actions::hide(&secret);
        let root = dir.to_str().unwrap().to_string();
        let roots = [root.clone()];
        let inside = format!(r"{root}\Secret\x.zip\a.txt");
        let beside = format!(r"{root}\Open\x.zip\a.txt");
        assert!(!LedgerReach::new(&roots, false, &[]).finds(&inside));
        assert!(LedgerReach::new(&roots, true, &[]).finds(&inside));
        assert!(LedgerReach::new(&roots, false, &[]).finds(&beside));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
