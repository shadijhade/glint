//! The history of files, folders or a branch: its commits, each of which can be opened.

use super::one_commit::{save, show_commit, show_since};
use super::{Back, Shows, back_button};
use crate::log::{Commit, Commits, has_commit, short, whole_commit};
use crate::repository::{Repository, chosen, name_of, written};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::letters::trimmed;
use glint_plugin::page::{Block, Cell, Leaf, ui};
use glint_plugin::serve::Stay;
use glint_plugin::talk::Going;
use glint_plugin::{does, run, say};
use std::cell::{Cell as Holds, RefCell};
use std::rc::Rc;

/// More commits than that would take too much memory.
const MOST: usize = 100_000;

/// For how many milliseconds the page stays as it is while more commits come.
const PAUSE: f64 = 400.0;

/// A file whose history somebody looks at.
#[derive(Debug, Clone)]
pub struct Followed {
    /// Its path in the repository now, or the last one that it had.
    pub now: String,
    /// Whether it isn't there any more.
    pub is_gone: bool,
    /// The file itself, if the person chose it. Only beside that one may something be written.
    pub item: Option<Item>,
}

/// The same with the path that it had in a commit.
#[derive(Debug, Clone)]
pub struct Traced {
    /// The file.
    pub file: Followed,
    /// The path that it had then.
    pub then: String,
}

/// The page of a history.
struct History {
    stay: Stay,
    title: String,
    repository: Repository,
    /// The file whose history this is, if it is that of one.
    file: Option<Followed>,
    back: Option<Back>,
    known: RefCell<Vec<Rc<Commit>>>,
    /// Whether the file was called something else in one of them.
    had_other_names: Holds<bool>,
    wanted: RefCell<String>,
}

/// Shows the history of what the person chose.
pub async fn history(stay: Stay) -> Done {
    let found = chosen(&stay.items).await?;
    let (repository, paths) = (found.repository, found.paths);
    if !has_commit(&repository).await? {
        return Err(Fault::said(say!("There is no commit yet")));
    }
    let title = match &*stay.items {
        [item] if item.is_folder => say!("History of “{name}”", name = &item.name),
        [item] => {
            let file = Followed {
                now: paths.into_iter().next().unwrap_or_default(),
                is_gone: false,
                item: Some(item.clone()),
            };
            return show_history_of_file(&stay, &repository, file, None).await;
        }
        _ => say!("History of {n} items", n = paths.len()),
    };
    let commits = Commits::from(&repository, "HEAD", &paths);
    show_history(&stay, title, &repository, commits, None).await
}

/// Shows the history of one file.
pub fn show_history_of_file(stay: &Stay, repository: &Repository, file: Followed, back: Option<Back>) -> Going<Done> {
    let commits = Commits::of_file(repository, &file.now);
    let title = say!("History of “{name}”", name = name_of(&file.now));
    Box::pin(shows(
        stay.clone(),
        title,
        repository.clone(),
        commits,
        Some(file),
        back,
    ))
}

/// Shows commits, from the first ones that come.
pub async fn show_history(
    stay: &Stay,
    title: String,
    repository: &Repository,
    commits: Commits,
    back: Option<Back>,
) -> Done {
    shows(stay.clone(), title, repository.clone(), commits, None, back).await
}

async fn shows(
    stay: Stay,
    title: String,
    repository: Repository,
    mut commits: Commits,
    file: Option<Followed>,
    back: Option<Back>,
) -> Done {
    let page = Rc::new(History {
        stay,
        title,
        repository,
        file,
        back,
        known: RefCell::default(),
        had_other_names: Holds::new(false),
        wanted: RefCell::default(),
    });

    // Later on the person can have opened a commit, and then that is what is drawn again.
    let mut is_first = true;
    let mut draw = || {
        if std::mem::take(&mut is_first) {
            page.show()
        } else {
            page.stay.renew()
        }
    };
    let mut due = run::now() + PAUSE / 4.0;
    while let Some(commit) = commits.next().await? {
        let count = page.adds(commit);
        if count == MOST {
            break;
        }
        if run::now() < due {
            continue;
        }
        draw()?;
        page.stay
            .progress(None, Some(&say!("{n} commits so far", n = count)))
            .await?;
        due = run::now() + PAUSE;
    }
    drop(commits);
    draw()
}

impl Shows for History {
    fn stay(&self) -> &Stay {
        &self.stay
    }

    fn view(self: &Rc<Self>) -> Leaf {
        let page = Rc::clone(self);
        let known = self.known.borrow();
        let most =
            (known.len() == MOST).then(|| ui::note(say!("These are the newest {n} commits. There are more", n = MOST)));
        let commits: Block = if known.is_empty() {
            ui::note(say!("No commit has it yet"))
        } else {
            let wanted = self.wanted.borrow();
            let filter = ui::input(say!("Filter"), &**wanted)
                .more("placeholder", say!("Words, a name or the beginning of an ID"))
                .on_text(does!(
                    [page] | typed | {
                        page.wanted.replace(typed);
                        Ok(())
                    }
                ));
            vec![filter.into(), self.table(filtered(&known, &wanted))].into()
        };
        ui::page(
            self.title.clone(),
            vec![most.into(), commits, back_button(self.back.as_ref())],
        )
    }
}

impl History {
    /// Takes one more commit, and says how many there are.
    fn adds(&self, commit: Commit) -> usize {
        if self
            .file
            .as_ref()
            .is_some_and(|file| commit.path.as_ref() != Some(&file.now))
        {
            self.had_other_names.set(true);
        }
        let mut known = self.known.borrow_mut();
        known.push(Rc::new(commit));
        known.len()
    }

    /// The commits, and what can be done with one of them, and with the file as it was in that.
    fn table(self: &Rc<Self>, commits: Vec<Rc<Commit>>) -> Block {
        let page = Rc::clone(self);
        let table = ui::table(commits)
            .column(say!("Commit"), |commit| Cell::from(commit.title()))
            .column(say!("By"), |commit| Cell::from(&commit.who))
            .column_of("date", say!("When"), |commit| Cell::date(commit.when))
            .column_of("code", say!("ID"), |commit| Cell::from(short(&commit.hash)));
        let table = if self.had_other_names.get() {
            table.column(say!("Its name then"), |commit| {
                written(commit.path.as_deref().unwrap_or_default())
            })
        } else {
            table
        };
        let table = table.on_open(does!([page] | commit: Rc<Commit> | {
            show_commit(&page.stay, &page.repository, &commit.hash, page.traced(&commit), page.again()).await
        }));
        let table = match self.file.as_ref().and_then(|file| file.item.clone()) {
            Some(item) => table.entry(
                say!("Save it as it was then"),
                Some("save"),
                |_| true,
                does!([page, item] | commit: Rc<Commit> | {
                    let whole = whole_commit(&page.repository, &commit.hash).await?;
                    let then = page.traced(&commit).map(|traced| traced.then).unwrap_or_default();
                    save(&page.stay, &page.repository, &whole, &item, &then).await
                }),
            ),
            None => table,
        };
        let table = if self.file.as_ref().is_some_and(|file| !file.is_gone) {
            table.entry(
                say!("What has changed since"),
                Some("file-diff"),
                |_| true,
                does!([page] | commit: Rc<Commit> | {
                    let whole = whole_commit(&page.repository, &commit.hash).await?;
                    let Some(traced) = page.traced(&commit) else { return Ok(()) };
                    show_since(&page.stay, &page.repository, &whole, &traced, page.again()).await
                }),
            )
        } else {
            table
        };
        table
            .entry(
                say!("Copy its ID"),
                Some("copy"),
                |_| true,
                does!([page] | commit: Rc<Commit> | { page.stay.copy(&commit.hash).await }),
            )
            .into()
    }

    /// The file whose history this is, with the path that it had in a commit.
    fn traced(&self, commit: &Commit) -> Option<Traced> {
        let file = self.file.as_ref()?;
        Some(Traced {
            then: commit.path.as_ref().unwrap_or(&file.now).clone(),
            file: file.clone(),
        })
    }
}

/// The commits that have a text in their message, in the name of who made them, or in their ID.
fn filtered(commits: &[Rc<Commit>], text: &str) -> Vec<Rc<Commit>> {
    let wanted = trimmed(text).to_lowercase();
    let is_wanted = |commit: &&Rc<Commit>| {
        let Commit { message, who, hash, .. } = &***commit;
        wanted.is_empty()
            || [message, who, hash]
                .iter()
                .any(|place| place.to_lowercase().contains(&wanted))
    };
    commits.iter().filter(is_wanted).cloned().collect()
}
