//! The lines of the list: the items of the folder, and under each folder that is open there what is in that.

use glint_model::entries::{FileEntry, is_hidden};
use gpui_kit::SharedString;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The most items listed of one folder. To find one among more, a person goes into the folder.
const MOST: usize = 1_000;

/// What is listed of one folder.
#[derive(Default)]
pub(super) struct Held {
    items: Vec<Rc<FileEntry>>,
    /// How many more there are than are listed.
    more: usize,
}

impl Held {
    /// What is listed of `items`, all there are in a folder. The hidden ones are left out as they are in the folder itself.
    pub(super) fn of(items: &[FileEntry], show_hidden: bool) -> Self {
        let mut shown = items.iter().filter(|item| show_hidden || !is_hidden(item));
        Held {
            items: shown.by_ref().take(MOST).cloned().map(Rc::new).collect(),
            more: shown.count(),
        }
    }
}

/// What is known of a folder that is open in the list.
pub(super) enum Open {
    /// It is being read, and that takes a moment or not.
    Reading {
        is_late: bool,
    },
    Held(Held),
    /// Why it can't be read.
    Failed(SharedString),
}

/// What is on a line.
#[derive(Clone)]
pub(super) enum What {
    Item(Rc<FileEntry>),
    /// A folder's that is open and has nothing in it.
    Empty,
    /// A folder's that is open and can't be read, for this reason.
    Failed(SharedString),
    /// Counts the items of a folder that aren't listed.
    More(usize),
}

/// A line of the list.
#[derive(Clone)]
pub(super) struct Line {
    /// How many of the folders that are open in the list it is in.
    pub(super) depth: usize,
    pub(super) what: What,
}

impl Line {
    fn item(&self) -> Option<&Rc<FileEntry>> {
        match &self.what {
            What::Item(item) => Some(item),
            What::Empty | What::Failed(_) | What::More(_) => None,
        }
    }
}

/// A folder's items, and those of the folders in it that are open.
#[derive(Default)]
pub(super) struct Tree {
    top: Held,
    open: HashMap<PathBuf, Open>,
    lines: Vec<Line>,
    /// There is one to open or to close on a line.
    has_folders: bool,
}

impl Tree {
    pub(super) fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// The item on the line `at`, if it is one's.
    pub(super) fn item(&self, at: usize) -> Option<&Rc<FileEntry>> {
        self.lines.get(at)?.item()
    }

    /// Whether there is a folder to open or to close.
    pub(super) const fn has_folders(&self) -> bool {
        self.has_folders
    }

    /// What is known of `folder`, if it is open.
    pub(super) fn opened(&self, folder: &Path) -> Option<&Open> {
        self.open.get(folder)
    }

    /// The folders that are open.
    pub(super) fn all_open(&self) -> Vec<PathBuf> {
        self.open.keys().cloned().collect()
    }

    /// How many items of the folder itself aren't listed.
    #[cfg(test)]
    pub(super) fn more(&self) -> usize {
        self.top.more
    }

    /// Lists `held` as what is in the folder itself. What was open stays so where it is still there.
    pub(super) fn set_top(&mut self, held: Held) {
        self.top = held;
        self.lay();
    }

    /// Says what is known of `folder`. Nothing changes when it was closed meanwhile.
    pub(super) fn learn(&mut self, folder: &Path, known: Open) {
        if let Some(open) = self.open.get_mut(folder) {
            *open = known;
            self.lay();
        }
    }

    /// Opens `folder`, which is to be read then.
    pub(super) fn open(&mut self, folder: PathBuf) {
        self.open.insert(folder, Open::Reading { is_late: false });
        self.lay();
    }

    /// Closes `folder`, and what is open in it.
    pub(super) fn close(&mut self, folder: &Path) {
        self.open.retain(|open, _| !open.starts_with(folder));
        self.lay();
    }

    /// Puts the lines under each other.
    fn lay(&mut self) {
        let (mut lines, mut seen) = (Vec::with_capacity(self.lines.len()), Vec::new());
        lay_folder(&self.top, 0, &self.open, &mut lines, &mut seen);
        // One that isn't there any more isn't read again either.
        self.open.retain(|folder, _| seen.contains(folder));
        self.has_folders = lines.iter().filter_map(Line::item).any(|item| item.dir);
        self.lines = lines;
    }

    /// The line of the item at `path`.
    pub(super) fn position_of(&self, path: &Path) -> Option<usize> {
        let is_it = |line: &Line| line.item().is_some_and(|item| item.path == path);
        self.lines.iter().position(is_it)
    }

    /// The line of the folder that the line `at` is under.
    pub(super) fn parent_of(&self, at: usize) -> Option<usize> {
        let depth = self.lines.get(at)?.depth;
        self.lines.get(..at)?.iter().rposition(|line| line.depth < depth)
    }

    /// The first item under the line `at`.
    pub(super) fn after(&self, at: usize) -> Option<usize> {
        let under = self.lines.iter().enumerate().skip(at + 1);
        under
            .into_iter()
            .find(|(_, line)| line.item().is_some())
            .map(|(row, _)| row)
    }

    /// The first item in the folder that is open on the line `at`, if it has one.
    pub(super) fn first_in(&self, at: usize) -> Option<usize> {
        let depth = |row: usize| self.lines.get(row).map(|line| line.depth);
        self.after(at).filter(|row| depth(*row) > depth(at))
    }

    /// The last item over the line `at`.
    pub(super) fn before(&self, at: usize) -> Option<usize> {
        self.lines.get(..at)?.iter().rposition(|line| line.item().is_some())
    }

    /// The line of the last item.
    pub(super) fn last(&self) -> usize {
        self.before(self.lines.len()).unwrap_or_default()
    }

    /// The last line of what follows the item on the line `at` and is none, such as the count of the others. That is the line
    /// itself where the next one is an item's.
    pub(super) fn end_of(&self, at: usize) -> usize {
        self.after(at).unwrap_or(self.lines.len()).saturating_sub(1).max(at)
    }
}

/// Puts the lines of `held` under `lines`, `depth` folders deep, with what is in the folders that are `open`. Those are noted as
/// `seen`.
fn lay_folder(
    held: &Held,
    depth: usize,
    open: &HashMap<PathBuf, Open>,
    lines: &mut Vec<Line>,
    seen: &mut Vec<PathBuf>,
) {
    for item in &held.items {
        lines.push(Line {
            depth,
            what: What::Item(item.clone()),
        });
        let Some(known) = open.get(&item.path).filter(|_| item.dir) else {
            continue;
        };
        seen.push(item.path.clone());
        let note = |what| Line { depth: depth + 1, what };
        match known {
            Open::Reading { .. } => {}
            Open::Failed(why) => lines.push(note(What::Failed(why.clone()))),
            Open::Held(held) if held.items.is_empty() => lines.push(note(What::Empty)),
            Open::Held(held) => lay_folder(held, depth + 1, open, lines, seen),
        }
    }
    if held.more > 0 {
        lines.push(Line {
            depth,
            what: What::More(held.more),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::{file, folder};

    fn held(items: &[FileEntry]) -> Held {
        Held::of(items, false)
    }

    /// The lines as they are seen: two spaces for each folder they are in.
    fn seen(tree: &Tree) -> Vec<String> {
        let line = |line: &Line| {
            let what = match &line.what {
                What::Item(item) => item.name.clone(),
                What::Empty => "(empty)".to_owned(),
                What::Failed(why) => format!("({why})"),
                What::More(count) => format!("(and {count} more)"),
            };
            format!("{}{what}", "  ".repeat(line.depth))
        };
        tree.lines().iter().map(line).collect()
    }

    /// `C:\x` with a folder in a folder, both open.
    fn nested() -> (Tree, PathBuf, PathBuf) {
        let (letters, old) = (PathBuf::from("C:\\x\\Letters"), PathBuf::from("C:\\x\\Letters\\Old"));
        let mut tree = Tree::default();
        tree.set_top(held(&[folder("C:\\x", "Letters"), file("C:\\x", "plan.txt", 1, 1)]));
        tree.open(letters.clone());
        tree.learn(
            &letters,
            Open::Held(held(&[
                folder("C:\\x\\Letters", "Old"),
                file("C:\\x\\Letters", "a.txt", 1, 1),
            ])),
        );
        tree.open(old.clone());
        tree.learn(&old, Open::Held(held(&[file("C:\\x\\Letters\\Old", "b.txt", 1, 1)])));
        (tree, letters, old)
    }

    #[test]
    fn what_is_in_an_open_folder_is_under_it_and_goes_with_it() {
        let (mut tree, letters, old) = nested();
        assert_eq!(seen(&tree), ["Letters", "  Old", "    b.txt", "  a.txt", "plan.txt"]);
        tree.close(&letters);
        assert_eq!(seen(&tree), ["Letters", "plan.txt"]);
        assert!(
            tree.opened(&old).is_none(),
            "it isn't open any more when the other is opened again"
        );
        tree.learn(&letters, Open::Held(held(&[])));
        assert_eq!(seen(&tree), ["Letters", "plan.txt"], "closed before it was read");
    }

    #[test]
    fn the_folder_read_again_keeps_open_what_is_still_there() {
        let (mut tree, letters, old) = nested();
        tree.set_top(held(&[folder("C:\\x", "Letters"), file("C:\\x", "new.txt", 1, 1)]));
        assert_eq!(seen(&tree), ["Letters", "  Old", "    b.txt", "  a.txt", "new.txt"]);
        tree.learn(&letters, Open::Held(held(&[file("C:\\x\\Letters", "a.txt", 1, 1)])));
        assert_eq!(seen(&tree), ["Letters", "  a.txt", "new.txt"]);
        assert!(tree.opened(&old).is_none() && tree.opened(&letters).is_some());
    }

    #[test]
    fn the_keys_go_from_item_to_item_and_to_the_folder_around() {
        let (mut tree, letters, old) = nested();
        tree.learn(&old, Open::Held(held(&[])));
        tree.learn(&letters, Open::Held(Held::of(&many(1_003), false)));
        // The folder that was in it is gone, and the last line counts.
        assert_eq!(seen(&tree)[1_001], "  (and 3 more)");
        assert_eq!((tree.after(1_000), tree.before(1_002)), (Some(1_002), Some(1_000)));
        assert_eq!((tree.parent_of(5), tree.parent_of(0)), (Some(0), None));
        assert_eq!((tree.last(), tree.after(1_002)), (1_002, None));
        assert_eq!((tree.end_of(1_000), tree.end_of(5)), (1_001, 5));

        tree.learn(&letters, Open::Failed("No".into()));
        assert_eq!(seen(&tree), ["Letters", "  (No)", "plan.txt"]);
        assert_eq!((tree.after(0), tree.before(2)), (Some(2), Some(0)));
        tree.learn(&letters, Open::Held(held(&[])));
        assert_eq!(seen(&tree), ["Letters", "  (empty)", "plan.txt"]);
        assert_eq!(tree.first_in(0), None, "the next item isn't in it");
        tree.learn(&letters, Open::Held(Held::of(&many(2), false)));
        assert_eq!(tree.first_in(0), Some(1));
    }

    fn many(count: usize) -> Vec<FileEntry> {
        (0..count)
            .map(|n| file("C:\\x\\Letters", &format!("{n:04}.txt"), 1, 1))
            .collect()
    }
}
