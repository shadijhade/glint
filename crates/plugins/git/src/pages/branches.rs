//! The page of a repository's branches: which there are, and what can be done with them.

use super::history::show_history;
use super::{Shows, back_button};
use crate::branches::{Branch, branches_of, fetch, make, pull, push, remotes_of, remove, switch_to};
use crate::git::Came;
use crate::log::{Commits, has_commit, short};
use crate::outcome::Outcome;
use crate::repository::{Repository, chosen};
use crate::status::{Status, status_of};
use crate::under_way::{Work, work_in};
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, Cell, Filled, Leaf, Pick, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, run, say};
use std::cell::RefCell;
use std::rc::Rc;

/// How the repository is.
struct State {
    /// A bare repository has none, as it has no files.
    status: Option<Status>,
    branches: Vec<Branch>,
    remotes: Vec<String>,
    work: Option<Work>,
}

/// The page.
struct Branches {
    stay: Stay,
    repository: Repository,
    state: RefCell<Rc<State>>,
    /// The branch that is ticked.
    picked: RefCell<Option<Branch>>,
    outcome: RefCell<Option<Outcome>>,
}

/// Shows the branches of the repository that the person chose something in.
pub async fn branches(stay: Stay) -> Done {
    let repository = chosen(&stay.items).await?.repository;
    let page = Rc::new(Branches {
        state: RefCell::new(Rc::new(read(&repository).await?)),
        stay,
        repository,
        picked: RefCell::default(),
        outcome: RefCell::default(),
    });
    page.show()
}

impl Shows for Branches {
    fn stay(&self) -> &Stay {
        &self.stay
    }

    fn view(self: &Rc<Self>) -> Leaf {
        let page = Rc::clone(self);
        let state = Rc::clone(&self.state.borrow());
        let picked = self.picked.borrow().clone();
        let outcome = self.outcome.borrow();
        let other = picked.as_ref().filter(|branch| !branch.is_current).cloned();
        let status = state.status.as_ref();
        let upstream = status.and_then(|status| status.upstream.as_ref());
        let branch = status.and_then(|status| status.branch.as_ref());
        let of_server = vec![
            ui::button(
                say!("Fetch"),
                does!([page] || { page.does_here(fetch(&page.stay, &page.repository)).await }),
            )
            .into(),
            upstream
                .map(|_| {
                    let pull = does!([page] || { page.does_here(pull(&page.stay, &page.repository)).await });
                    ui::button(say!("Pull"), pull)
                })
                .into(),
            branch
                .map(|_| ui::button(say!("Push"), does!([page, state] || { page.push(&state).await })))
                .into(),
        ];
        let new = ui::button(
            say!("New branch…"),
            does!(
                [page] || {
                    let own = Rc::clone(&page);
                    page.stay.show(Rc::new(move || own.new_branch()))
                }
            ),
        );
        let delete = other.as_ref().filter(|branch| branch.is_here).map(|branch| {
            let branch = branch.clone();
            ui::button(
                say!("Delete"),
                does!([page, branch] || { page.remove(&page.ticked_or(&branch)).await }),
            )
        });
        let switch = other.as_ref().map(|branch| {
            let branch = branch.clone();
            let switch = does!([page, branch] || { page.switch_to(&page.ticked_or(&branch)).await });
            ui::button(say!("Switch to it"), switch).main()
        });
        ui::page(
            say!("Branches"),
            vec![
                outcome.as_ref().map(Outcome::shown).into(),
                about_head(&state),
                self.table(&state, picked.as_ref()),
                (!state.remotes.is_empty()).then_some(of_server).map(Block::from).into(),
                status
                    .map(|_| Block::from(vec![new.into(), delete.into(), switch.into()]))
                    .into(),
            ],
        )
    }
}

impl Branches {
    /// What a button does: its work, and then the page says what came of it and how all is now. `ticked` is the branch that
    /// stays ticked.
    async fn does(self: &Rc<Self>, work: impl Future<Output = Came<Outcome>>, ticked: Option<Branch>) -> Done {
        let outcome = work.await?;
        self.outcome.replace(Some(outcome));
        let state = Rc::new(read(&self.repository).await?);
        let same = ticked.and_then(|ticked| state.branches.iter().find(|branch| branch.name == ticked.name));
        self.picked.replace(same.cloned());
        self.state.replace(state);
        self.show()
    }

    /// What is done on the page of the branches, where one can be ticked.
    async fn does_here(self: &Rc<Self>, work: impl Future<Output = Came<Outcome>>) -> Done {
        let ticked = self.picked.borrow().clone();
        self.does(work, ticked).await
    }

    /// The branch that is ticked when a button is pressed, which can be another one than a moment before.
    fn ticked_or(&self, other: &Branch) -> Branch {
        self.picked.borrow().as_ref().unwrap_or(other).clone()
    }

    async fn push(self: &Rc<Self>, state: &State) -> Done {
        let Some(status) = &state.status else { return Ok(()) };
        self.does_here(push(&self.stay, &self.repository, status, &state.remotes))
            .await
    }

    async fn remove(self: &Rc<Self>, branch: &Branch) -> Done {
        self.does_here(remove(&self.repository, branch)).await
    }

    async fn switch_to(self: &Rc<Self>, branch: &Branch) -> Done {
        self.does_here(switch_to(&self.stay, &self.repository, branch)).await
    }

    fn table(self: &Rc<Self>, state: &State, picked: Option<&Branch>) -> Block {
        let page = Rc::clone(self);
        let has_files = state.status.is_some();
        let table = ui::table(state.branches.iter().cloned().map(Rc::new).collect())
            .column(say!("Branch"), |branch| Cell::from(&branch.name))
            .column(say!("State"), |branch| state_of(branch))
            .column(say!("On the server"), |branch| against(branch))
            .column(say!("Last commit"), |branch| Cell::from(&branch.title))
            .column(say!("By"), |branch| Cell::from(&branch.who))
            .column_of("date", say!("When"), |branch| Cell::date(branch.when))
            .pick(Pick::One)
            .group(|branch| {
                if branch.is_here {
                    say!("On this PC")
                } else {
                    say!("Only on the server")
                }
            })
            .on_change(does!([page] | branches: Vec<Rc<Branch>> | {
                page.picked.replace(branches.first().map(|branch| Branch::clone(branch)));
                Ok(())
            }))
            .on_open(does!([page] | branch: Rc<Branch> | {
                let title = say!("History of “{name}”", name = &branch.name);
                let commits = Commits::from(&page.repository, &branch.hash, &[]);
                show_history(&page.stay, title, &page.repository, commits, Some(page.again())).await
            }))
            .entry(
                say!("Switch to it"),
                Some("git-branch"),
                |branch| has_files && !branch.is_current,
                does!([page] | branch: Rc<Branch> | { page.switch_to(&branch).await }),
            )
            .entry(
                say!("Delete"),
                Some("trash"),
                |branch| has_files && branch.is_here && !branch.is_current,
                does!([page] | branch: Rc<Branch> | { page.remove(&branch).await }),
            )
            .danger();
        match picked {
            Some(picked) => table.picked(|branch| branch.path == picked.path).into(),
            None => table.into(),
        }
    }

    /// The page on which a branch is made.
    fn new_branch(self: &Rc<Self>) -> Leaf {
        let page = Rc::clone(self);
        let state = self.state.borrow();
        let here = state.status.as_ref().and_then(|status| status.branch.clone());
        let here = here.unwrap_or_else(|| say!("the commit that is checked out"));
        let picked = self.picked.borrow();
        let start = picked.as_ref().filter(|branch| !branch.is_current).map(|branch| {
            let starts = vec![("HEAD".to_owned(), here), (branch.path.clone(), branch.name.clone())];
            ui::choice(say!("Begins at"), "HEAD", starts).id("start")
        });
        let make = does!([page] | filled: Filled | {
            let start = Some(filled.text("start")).filter(|start| !start.is_empty()).unwrap_or("HEAD");
            page.does(make(&page.repository, filled.text("name"), start), None).await
        });
        ui::page(
            say!("New branch"),
            vec![
                ui::input(say!("Name"), "")
                    .id("name")
                    .more("placeholder", "fix/parser")
                    .into(),
                start.into(),
                back_button(Some(&self.again())),
                ui::button_with(say!("Make it and switch to it"), make).main().into(),
            ],
        )
    }
}

async fn read(repository: &Repository) -> Came<State> {
    let status = if repository.has_files {
        Some(status_of(&repository.root).await?)
    } else {
        None
    };
    let is_begun = match &status {
        Some(status) => status.commit.is_some(),
        None => has_commit(repository).await?,
    };
    let work = async {
        match &status {
            Some(status) => work_in(&repository.root, status).await,
            None => Ok(None),
        }
    };
    let all = run::both(
        branches_of(repository, is_begun),
        run::both(remotes_of(repository), work),
    )
    .await;
    let (branches, (remotes, work)) = all;
    let (branches, remotes, work) = (branches?, remotes?, work?);
    Ok(State {
        status,
        branches,
        remotes,
        work,
    })
}

/// What is out of the ordinary with what is checked out.
fn about_head(state: &State) -> Block {
    let Some(Status { branch, commit, .. }) = &state.status else {
        return Block::Nothing;
    };
    let first = commit.is_none().then(|| {
        ui::note(say!(
            "There is no commit yet. The first one begins the branch “{branch}”",
            branch = branch.as_deref().unwrap_or_default()
        ))
    });
    let loose = commit.as_ref().filter(|_| branch.is_none() && state.work.is_none()).map(|commit| {
        let note = say!(
            "No branch is checked out: the folder has the files of commit {commit}. Switch to a branch, or make one that begins there",
            commit = short(commit)
        );
        ui::note_in(note, "warn")
    });
    vec![
        state.work.map(|work| ui::note_in(work.said(), "warn")).into(),
        first.into(),
        loose.into(),
    ]
    .into()
}

fn state_of(branch: &Branch) -> Cell {
    if branch.is_current {
        return Cell::chip(say!("current")).tone("good");
    }
    if branch.is_merged {
        Cell::chip(say!("merged"))
    } else {
        Cell::default()
    }
}

/// What is different between a branch and the one on the server that it follows.
fn against(branch: &Branch) -> String {
    if !branch.is_here {
        return String::new();
    }
    let Some(upstream) = &branch.upstream else {
        return say!("not there");
    };
    if upstream.is_gone {
        return say!("not there any more");
    }
    match (upstream.ahead, upstream.behind) {
        (0, 0) => say!("the same"),
        (0, behind) => say!("{n} to pull", n = behind),
        (ahead, 0) => say!("{n} to push", n = ahead),
        (ahead, behind) => say!("{ahead} to push, {behind} to pull", ahead = ahead, behind = behind),
    }
}
