//! Items that have another path now, and what the paths in them are since.

use super::{Location, StandIns};
use crate::path_json;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Items that were renamed or moved, all at once: two of them can have changed names. A path is found in any case, and by
/// whole names, so that `C:\Acme2` isn't in `C:\Acme`. An item whose own path isn't valid Unicode isn't followed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Moves {
    /// Where each item is, by the path it had, in lower case.
    now: HashMap<String, String>,
    /// The folders they were in, in lower case.
    parents: HashSet<String>,
}

impl Moves {
    /// Whether nothing has another path.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.now.is_empty()
    }

    /// Whether a path in `json`, a text of one line, can be one of the items or in one. A quick look that spares reading
    /// all of it, as most items that get another name are files that nothing is saved of.
    pub(crate) fn can_be_in(&self, json: &str) -> bool {
        /// With more items than this, reading it all is no slower.
        const LOOKED_FOR: usize = 8;
        if self.now.len() > LOOKED_FOR || path_json::can_be_in(json) {
            return true;
        }
        let json = json.to_lowercase();
        self.now.keys().any(|item| {
            // As JSON has it, without the quotation marks.
            serde_json::to_string(item).map_or(true, |item| json.contains(item.trim_matches('"')))
        })
    }

    /// Where `path` is now, when it is one of the items or in one: what follows the item stays as it is spelled. None for
    /// any other path, and for one that is as it was.
    #[must_use]
    pub fn text(&self, path: &str) -> Option<String> {
        if self.is_empty() {
            return None;
        }
        let lower = path.to_lowercase();
        // Lower case can be longer, but it has the same separators. The colon is the one before the way a folder is shown,
        // in a scroll key.
        let separators = ['\\', '/', ':'];
        let ends = path.rmatch_indices(separators).map(|(end, _)| end);
        let lower_ends = lower.rmatch_indices(separators).map(|(end, _)| end);
        let above = std::iter::once((path.len(), lower.len())).chain(ends.zip(lower_ends));
        let mut above =
            above.filter_map(|(end, lower_end)| Some((path.split_at_checked(end)?.1, lower.get(..lower_end)?)));
        let (rest, now) = above.find_map(|(rest, item)| Some((rest, self.now.get(item)?)))?;
        let there = format!("{now}{rest}");
        (there != path).then_some(there)
    }

    /// [`Moves::text`] of a path, which can have names in it that aren't valid Unicode.
    #[must_use]
    pub fn path(&self, path: &Path) -> Option<PathBuf> {
        let stand_ins = StandIns::new(&[path.as_os_str()]);
        let there = self.text(&stand_ins.text(path.as_os_str()))?;
        Some(stand_ins.restore(there).into())
    }

    /// [`Moves::path`] of a location. None for a place, as those don't move.
    #[must_use]
    pub fn location(&self, location: &Location) -> Option<Location> {
        if !location.is_folder_path() {
            return None;
        }
        self.path(&location.to_path_buf()).map(Location::from_path)
    }

    /// Those that only have another name, in the folder they were in.
    #[must_use]
    pub fn renamed(&self) -> Self {
        let folder = |path: &str| Some(path.rsplit_once('\\')?.0.to_lowercase());
        let stays = |(from, to): &(&String, &String)| folder(from) == folder(to);
        let renamed = self.now.iter().filter(stays);
        Self::of(renamed.map(|(from, to)| (from.clone(), to.clone())).collect())
    }

    /// Whether anything right in `folder` can have another path: one of the items was in it, or it went itself.
    #[must_use]
    pub fn touches(&self, folder: &Location) -> bool {
        let path = folder.text().to_lowercase();
        self.parents.contains(path.trim_end_matches('\\')) || self.location(folder).is_some()
    }

    /// Whether one of the items was in `folder`, however deep. A place shows those of any folder.
    #[must_use]
    pub fn any_in(&self, folder: &Location) -> bool {
        let path = folder.text().to_lowercase();
        let path = path.trim_end_matches('\\');
        let is_in = |item: &String| item.strip_prefix(path).is_some_and(|rest| rest.starts_with('\\'));
        !folder.is_folder_path() || self.now.keys().any(is_in)
    }

    fn of(now: HashMap<String, String>) -> Self {
        let parent = |from: &String| Some(from.rsplit_once('\\')?.0.to_owned());
        let parents = now.keys().filter_map(parent).collect();
        Self { now, parents }
    }
}

/// Each item as the path it had and the one it has.
impl<A: AsRef<Path>, B: AsRef<Path>> FromIterator<(A, B)> for Moves {
    fn from_iter<I: IntoIterator<Item = (A, B)>>(items: I) -> Self {
        let text = |path: &Path| path.to_str().map(|path| path.trim_end_matches('\\').to_owned());
        let now = items.into_iter().filter_map(|(from, to)| {
            let (from, to) = (text(from.as_ref())?, text(to.as_ref())?);
            (from != to).then(|| (from.to_lowercase(), to))
        });
        Self::of(now.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt as _;

    #[test]
    fn a_path_is_followed_by_whole_names_in_any_case() {
        let moves = Moves::from_iter([(r"C:\Work\Acme", r"D:\Old\Acme"), (r"C:\Work\ΑΣ İ", r"C:\Work\new")]);
        for (path, there) in [
            (r"C:\Work\Acme", Some(r"D:\Old\Acme")),
            (r"c:\work\ACME\Src\Main.rs", Some(r"D:\Old\Acme\Src\Main.rs")),
            (r"C:\Work\Acme/src", Some(r"D:\Old\Acme/src")),
            (r"C:\Work\Acme:grid", Some(r"D:\Old\Acme:grid")),
            (r"C:\Work\ας İ\İn", Some(r"C:\Work\new\İn")),
            (r"C:\Work\Acme2", None),
            (r"C:\Work\Acme.zip", None),
            (r"C:\Work", None),
            (r"D:\Old\Acme", None),
            ("Acme", None),
            ("", None),
        ] {
            assert_eq!(moves.text(path).as_deref(), there, "{path}");
        }
        assert_eq!(moves.location(&Location::default()), None);
        assert_eq!(
            moves.location(&Location::parse(r"C:\Work\Acme\a.zip\in")),
            Some(Location::parse(r"D:\Old\Acme\a.zip\in"))
        );
    }

    #[test]
    fn what_was_moved_is_not_renamed() {
        let moves = Moves::from_iter([
            (r"C:\Work\İ\a.txt", r"C:\work\İ\A.txt"),
            (r"C:\Work\src", r"C:\Work\old"),
            (r"C:\Work\b.txt", r"C:\Work\old\b.txt"),
        ]);
        let renamed = moves.renamed();
        assert_eq!(renamed.text(r"C:\Work\İ\a.txt").as_deref(), Some(r"C:\work\İ\A.txt"));
        assert_eq!(renamed.text(r"C:\Work\src\x").as_deref(), Some(r"C:\Work\old\x"));
        assert_eq!(renamed.text(r"C:\Work\b.txt"), None);
    }

    #[test]
    fn only_the_folders_that_items_were_in_and_those_that_went_are_touched() {
        let moves = Moves::from_iter([
            (r"C:\Work\Acme\a.txt", r"C:\b.txt"),
            (r"D:\Old", r"D:\New"),
            (r"E:\x", r"E:\y"),
        ]);
        for (folder, touched) in [
            (r"c:\work\ACME", true),
            (r"C:\Work", false),
            (r"C:\Work\Acme\in", false),
            (r"C:\", false),
            (r"D:\Old\in", true),
            (r"E:\", true),
            ("", false),
        ] {
            assert_eq!(moves.touches(&Location::parse(folder)), touched, "{folder}");
        }
    }

    #[test]
    fn items_that_changed_names_are_followed_at_once_and_the_deepest_counts() {
        let moves = Moves::from_iter([(r"C:\a", r"C:\b"), (r"C:\b", r"C:\a"), (r"C:\a\in", r"C:\out")]);
        let there = |path| moves.text(path);
        assert_eq!(there(r"C:\a\x").as_deref(), Some(r"C:\b\x"));
        assert_eq!(there(r"C:\b\x").as_deref(), Some(r"C:\a\x"));
        assert_eq!(there(r"C:\a\in\x").as_deref(), Some(r"C:\out\x"));
        // Only its spelling changed.
        let spelled = Moves::from_iter([(r"C:\acme", r"C:\Acme")]);
        assert_eq!(spelled.text(r"C:\acme\x").as_deref(), Some(r"C:\Acme\x"));
        assert_eq!(spelled.text(r"C:\Acme\x"), None);
        assert!(Moves::from_iter([(r"C:\a", r"C:\a")]).is_empty());
    }

    #[test]
    fn a_name_that_isnt_valid_unicode_stays_as_it_is_in_a_folder_that_moved() {
        let moves = Moves::from_iter([(r"C:\a", r"C:\b")]);
        let below = |folder: &str| {
            let units = folder.encode_utf16().chain([0xDC00, u16::from(b'x')]);
            PathBuf::from(OsString::from_wide(&units.collect::<Vec<_>>()))
        };
        assert_eq!(moves.path(&below(r"C:\a\")), Some(below(r"C:\b\")));
        assert_eq!(moves.path(&below(r"C:\a")), None);
    }
}
