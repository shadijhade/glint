//! What has changed in files since the last commit, and what of it is staged.

use super::Shows;
use super::history::{Followed, show_history_of_file};
use crate::diff::{Comparison, of_change, show_differences, since_last};
use crate::git::{ask, ask_about};
use crate::repository::{Repository, chosen_files, kept_in, written};
use crate::status::{Change, Group, chip_of, status_of};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::page::{Block, Cell, Leaf, Pick, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, run, say};
use std::cell::RefCell;
use std::collections::HashSet;
use std::fmt;
use std::rc::Rc;

/// One of the chosen files.
#[derive(Debug)]
struct File {
    item: Item,
    path: String,
    /// There are two when it is staged in part: what is staged, and what isn't.
    changes: Vec<Rc<Change>>,
    /// Whether Git keeps it, or will with the next commit.
    is_kept: bool,
    /// Whether there are commits that can have it.
    has_history: bool,
}

/// What is shown of a file that is staged in part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    All,
    Staged,
    Changed,
}

impl fmt::Display for Part {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::All => "all",
            Self::Staged => "staged",
            Self::Changed => "changed",
        })
    }
}

/// The page.
struct Changes {
    stay: Stay,
    repository: Repository,
    files: Vec<Rc<File>>,
    /// The file that is shown, what of it, and what is different in that.
    picked: RefCell<(Rc<File>, Part, Block)>,
}

/// Shows what has changed in the files that the person chose.
pub async fn changes(stay: Stay) -> Done {
    let found = chosen_files(&stay.items).await?;
    let files = look_at(&found.repository, &stay.items, &found.paths).await?;
    let first = files
        .iter()
        .find(|file| !file.changes.is_empty())
        .or_else(|| files.first());
    let first = first.cloned().ok_or_else(|| Fault::broken("Nothing was chosen"))?;
    let page = Rc::new(Changes {
        stay,
        repository: found.repository,
        files,
        picked: RefCell::new((Rc::clone(&first), Part::All, Block::Nothing)),
    });
    page.look(first, Part::All).await?;
    page.show()
}

impl Shows for Changes {
    fn stay(&self) -> &Stay {
        &self.stay
    }

    fn view(self: &Rc<Self>) -> Leaf {
        let page = Rc::clone(self);
        let (picked, part, differences) = self.picked.borrow().clone();
        let title = if self.files.len() > 1 {
            say!("Changes in {n} files", n = self.files.len())
        } else {
            say!("Changes in “{name}”", name = &picked.item.name)
        };
        let before = picked.changes.iter().find_map(|change| change.from.as_ref());
        let before = before.map(|path| ui::note(say!("It was called “{path}” before", path = written(path))));
        let parts = (picked.changes.len() > 1).then(|| {
            let parts = [
                (Part::All, say!("All since the last commit")),
                (Part::Staged, say!("What is staged")),
                (Part::Changed, say!("What isn't staged")),
            ];
            ui::choices(say!("Show"), &part, parts)
                .on_change(does!([page, picked] | part | { page.look(picked, part).await }))
        });
        let history = picked.has_history.then(|| {
            ui::button(
                say!("Show its history"),
                does!([page, picked] || { page.follow(&picked).await }),
            )
        });
        ui::page(
            title,
            vec![
                (self.files.len() > 1).then(|| self.table(&picked)).into(),
                before.into(),
                parts.into(),
                differences,
                history.into(),
            ],
        )
    }
}

impl Changes {
    async fn look(&self, file: Rc<File>, part: Part) -> Done {
        let differences = match file.compared(part) {
            Some(comparison) => show_differences(&self.repository, &comparison).await?,
            None if file.is_kept => ui::note(say!("It is as it was in the last commit")),
            None => ui::note(say!("Git ignores it, so no commit has it")),
        };
        self.picked.replace((file, part, differences));
        Ok(())
    }

    async fn follow(self: &Rc<Self>, file: &File) -> Done {
        let followed = Followed {
            now: file.path.clone(),
            is_gone: false,
            item: Some(file.item.clone()),
        };
        show_history_of_file(&self.stay, &self.repository, followed, Some(self.again())).await
    }

    fn table(self: &Rc<Self>, picked: &Rc<File>) -> Block {
        let page = Rc::clone(self);
        ui::table(self.files.clone())
            .column(say!("File"), |file| Cell::from(&file.item))
            .column(say!("Change"), |file| file.state())
            .pick(Pick::One)
            .picked(|file| Rc::ptr_eq(file, picked))
            .on_change(does!([page] | files: Vec<Rc<File>> | {
                match files.into_iter().next() {
                    Some(file) => page.look(file, Part::All).await,
                    None => Ok(()),
                }
            }))
            .on_open(does!([page] | file | { page.look(file, Part::All).await }))
            .entry(
                say!("Show its history"),
                Some("rotate-ccw-clock"),
                |file| file.has_history,
                does!([page] | file | { page.follow(&file).await }),
            )
            .into()
    }
}

async fn look_at(repository: &Repository, items: &[Item], paths: &[String]) -> Done<Vec<Rc<File>>> {
    let root = &*repository.root;
    let asked = ask(root, ["ls-files", "-z", "--others", "--exclude-standard"]);
    let (status, (kept, unknown)) =
        run::both(status_of(root), run::both(kept_in(repository), ask_about(asked, paths))).await;
    let (status, kept, unknown) = (status?, kept?, unknown?);
    let news: HashSet<&str> = unknown.iter().map(|path| &**path).collect();
    let files = items.iter().zip(paths).map(|(item, path)| {
        // Of a new folder, the status has only the folder itself, and there can be files in it that Git ignores.
        let is_in = |folder: &str| folder.ends_with('/') && path.starts_with(folder);
        let is_about = |change: &&Rc<Change>| change.path == *path || (news.contains(&**path) && is_in(&change.path));
        Rc::new(File {
            item: item.clone(),
            path: path.clone(),
            changes: status.changes.iter().filter(is_about).cloned().collect(),
            is_kept: kept.contains(path),
            has_history: kept.contains(path) && status.commit.is_some(),
        })
    });
    Ok(files.collect())
}

impl File {
    /// What is to be compared, unless nothing has changed.
    fn compared(&self, part: Part) -> Option<Comparison> {
        // A file that was taken out of the index and is still there is new, so that all of it isn't staged.
        let is_part = |change: &&Rc<Change>| (change.group == Group::Staged) == (part == Part::Staged);
        // The status has a new folder, and not the files in it.
        if part != Part::All
            && let Some(picked) = self.changes.iter().find(is_part)
        {
            return Some(of_change(&picked.of_file(&self.path)));
        }
        let first = self.changes.first()?;
        Some(since_last(&first.of_file(&self.path), false))
    }

    fn state(&self) -> Cell {
        match &*self.changes {
            [] if self.is_kept => say!("unchanged").into(),
            [] => say!("ignored").into(),
            [only] => chip_of(&**only),
            _ => Cell::chip(say!("staged in part")).tone("warn"),
        }
    }
}
