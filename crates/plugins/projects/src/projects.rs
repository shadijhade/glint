//! What is known of the person's projects. It is kept until the next time, so that all of them are there at once.

use crate::paths::{as_within, from, is_in};
use crate::repository::{State, count_of, is_git_there, is_in_repository, state_of};
use crate::scan::{Found, Repository, scan};
use crate::space::{Known, Space, measure, size_of};
use crate::there::{Seen, find_out};
use crate::turns::in_turns;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Item, picked_folders};
use glint_plugin::serve::Stay;
use glint_plugin::{js, say, store};
use serde_json::{Map, Value as Json, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// What Git says of a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Git {
    /// This.
    Says(State),
    /// It is in no repository.
    None,
    /// Git can't read it.
    Unreadable,
}

/// A project of the person's.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Project {
    /// Where it is.
    pub path: String,
    /// What it is made with.
    pub kinds: Vec<String>,
    /// When the newest of its files was changed, in milliseconds since 1970.
    pub worked: f64,
    /// What Git says of it. There is nothing before it was asked, or when a repository begins above the picked folder.
    pub git: Option<Git>,
    /// How many bytes of it its tools can make again.
    pub space: Option<f64>,
}

impl Project {
    /// What Git says of it, where that is something.
    #[must_use]
    pub fn state(&self) -> Option<&State> {
        match &self.git {
            Some(Git::Says(state)) => Some(state),
            _ => None,
        }
    }

    /// Reads what was kept of one.
    fn read(kept: &Json) -> Option<Self> {
        let kinds = kept.get("kinds").and_then(Json::as_array).into_iter().flatten();
        Some(Self {
            path: kept.get("path")?.as_str()?.to_owned(),
            kinds: kinds.filter_map(Json::as_str).map(str::to_owned).collect(),
            worked: kept.get("worked").and_then(Json::as_f64).unwrap_or(0.0),
            git: kept.get("git").and_then(Git::read),
            space: kept.get("space").and_then(Json::as_f64),
        })
    }

    /// How it is kept.
    fn written(&self) -> Json {
        Json::Object(js::object([
            ("path", Some(json!(self.path))),
            ("kinds", Some(json!(self.kinds))),
            ("worked", Some(js::num(self.worked))),
            ("git", self.git.as_ref().map(Git::written)),
            ("space", self.space.map(js::num)),
        ]))
    }
}

impl Git {
    fn read(kept: &Json) -> Option<Self> {
        match kept {
            Json::Object(state) => {
                let count = |key: &str| count_of(state.get(key).and_then(Json::as_f64).unwrap_or(0.0));
                let is = |key: &str| state.get(key).and_then(Json::as_bool).unwrap_or(false);
                Some(Self::Says(State {
                    branch: state.get("branch").and_then(Json::as_str).map(str::to_owned),
                    changes: count("changes"),
                    stashes: count("stashes"),
                    has_server: is("hasServer"),
                    to_push: count("toPush"),
                    to_pull: count("toPull"),
                    is_partial: is("isPartial"),
                }))
            }
            Json::String(kept) if kept == "none" => Some(Self::None),
            Json::String(kept) if kept == "unreadable" => Some(Self::Unreadable),
            _ => None,
        }
    }

    fn written(&self) -> Json {
        match self {
            Self::None => json!("none"),
            Self::Unreadable => json!("unreadable"),
            Self::Says(state) => Json::Object(js::object([
                ("branch", state.branch.as_ref().map(|branch| json!(branch))),
                ("changes", Some(json!(state.changes))),
                ("stashes", Some(json!(state.stashes))),
                ("toPull", Some(json!(state.to_pull))),
                ("hasServer", Some(json!(state.has_server))),
                ("toPush", Some(json!(state.to_push))),
                ("isPartial", state.is_partial.then(|| json!(true))),
            ])),
        }
    }
}

/// A folder that the person picked, with what is known of it.
#[derive(Debug)]
pub struct Root {
    /// The folder.
    pub folder: Rc<Item>,
    /// The projects in it.
    pub projects: RefCell<Vec<Project>>,
    /// What can go of the projects that were looked at since the page is open.
    space: RefCell<Space>,
    /// How many of its projects are still to be looked at. Nobody knows before they were found.
    left: Cell<Option<usize>>,
}

impl Root {
    /// Whether it was looked through since the page is open.
    #[must_use]
    pub fn is_known(&self) -> bool {
        self.left.get().is_some()
    }

    /// Changes what is known of the project at `path`, when it is still there.
    fn with(&self, path: &str, change: impl FnOnce(&mut Project)) {
        let mut projects = self.projects.borrow_mut();
        if let Some(project) = projects.iter_mut().find(|project| project.path == path) {
            change(project);
        }
    }
}

/// What was found in a folder. Not each of these is a project.
struct Of {
    root: Rc<Root>,
    found: Found,
}

const KEY: &str = "projects";

/// The projects that were found the last time, by the folders that they are in.
pub async fn kept_projects() -> Done<Vec<(String, Vec<Project>)>> {
    let Json::Object(kept) = store::get(KEY).await? else {
        return Ok(Vec::new());
    };
    let projects = |each: &Json| {
        each.as_array()
            .into_iter()
            .flatten()
            .filter_map(Project::read)
            .collect()
    };
    Ok(kept.iter().map(|(root, each)| (root.clone(), projects(each))).collect())
}

/// Tells the page how far it is while projects are looked at.
pub struct Teller {
    stay: Stay,
}

/// While the folders are looked through, the page changes only after so many milliseconds. Somebody reads there.
const PAUSE: f64 = 500.0;

impl Teller {
    /// For a page.
    #[must_use]
    pub fn new(stay: &Stay) -> Self {
        Self { stay: stay.clone() }
    }

    /// Says how many files were seen so far in a folder.
    async fn seen(&self, files: usize, folder: &Item) -> Done {
        let far = say!("{folder}: {n} files so far", folder = &folder.name, n = files);
        self.stay.progress(None, Some(&far)).await
    }

    /// Says that `count` of so many projects are done, and what the next one is called.
    async fn done(&self, count: usize, of: usize, found: &Found) -> Done {
        let name = from(&found.root.path, &found.path);
        self.stay.progress(Some((number(count), number(of))), Some(name)).await
    }

    /// Shows that more is known than before.
    async fn news(&self, list: &List) -> Done {
        if self.stay.renew_once_in(PAUSE)? {
            // Whoever opens a project now leaves the page, and finds this there the next time.
            list.keep().await?;
        }
        Ok(())
    }
}

fn number(count: usize) -> f64 {
    glint_num::nearest_f64(count)
}

/// The folders of these that are in no other of them.
#[must_use]
pub fn outermost(mut folders: Vec<Item>) -> Vec<Item> {
    for folder in &mut folders {
        folder.path = as_within(&folder.path).to_owned();
    }
    let is_outer = |folder: &&Item| !folders.iter().any(|other| is_in(&folder.path, &other.path));
    folders.iter().filter(is_outer).cloned().collect()
}

/// The person's projects, by the folders that they have picked.
pub struct List {
    /// The folders.
    pub roots: RefCell<Vec<Rc<Root>>>,
    /// Whether Git is on this PC.
    pub has_git: Cell<bool>,
}

impl List {
    /// All that were found the last time.
    pub async fn kept() -> Done<Self> {
        let list = Self {
            roots: RefCell::default(),
            has_git: Cell::new(true),
        };
        list.pick_up().await?;
        Ok(list)
    }

    /// Takes the folders that are picked now. Gives those that weren't there before: what is known of the others stays.
    pub async fn pick_up(&self) -> Done<Vec<Rc<Root>>> {
        let before = self.roots.borrow().clone();
        let mut kept: HashMap<String, Vec<Project>> = kept_projects().await?.into_iter().collect();
        let (mut roots, mut added) = (Vec::new(), Vec::new());
        for folder in outermost(picked_folders().await?) {
            if let Some(root) = before.iter().find(|root| root.folder.path == folder.path) {
                roots.push(Rc::clone(root));
                continue;
            }
            let root = Rc::new(Root {
                projects: RefCell::new(kept.remove(&folder.path).unwrap_or_default()),
                folder: Rc::new(folder),
                space: RefCell::default(),
                left: Cell::new(None),
            });
            added.push(Rc::clone(&root));
            roots.push(root);
        }
        *self.roots.borrow_mut() = roots;
        Ok(added)
    }

    /// Keeps them for the next time.
    pub async fn keep(&self) -> Done {
        let kept: Map<String, Json> = self
            .roots
            .borrow()
            .iter()
            .map(|root| {
                let projects = root.projects.borrow();
                (
                    root.folder.path.clone(),
                    projects.iter().map(Project::written).collect(),
                )
            })
            .collect();
        store::set(KEY, &Json::Object(kept)).await
    }

    /// Finds the projects in these of its `roots`, and then what is to be known of each.
    pub async fn look_through(&self, roots: &[Rc<Root>], teller: &Teller) -> Done {
        self.has_git.set(is_git_there().await?);
        let mut each: Vec<Of> = Vec::new();
        for root in roots {
            if let Some(found) = self.unless_gone(root, find_in(root, teller)).await? {
                each.extend(found);
                teller.news(self).await?;
            }
        }
        // Those first that somebody worked on last. They stand first on the page, too.
        each.sort_by(|one, other| other.found.worked.total_cmp(&one.found.worked));
        // What isn't committed or pushed comes before the sizes, as it can take long to measure folders.
        let asks = each.iter().map(|of| (of, false));
        let works: Vec<(&Of, bool)> = asks.chain(each.iter().map(|of| (of, true))).collect();
        in_turns(
            &works,
            async |(of, is_measured)| {
                let looked = if *is_measured {
                    self.unless_gone(&of.root, self.measure_in(of)).await?
                } else {
                    self.unless_gone(&of.root, self.ask_git(of)).await?
                };
                match looked {
                    Some(()) => teller.news(self).await,
                    None => Ok(()),
                }
            },
            async |count, (of, _)| teller.done(count, works.len(), &of.found).await,
        )
        .await?;
        self.keep().await
    }

    /// What `looks` finds out about what is in the folder `root`. There is nothing when the person has taken that off the list:
    /// then the plugin may not look there any more, and nobody waits for what it finds.
    async fn unless_gone<T>(&self, root: &Rc<Root>, looks: impl Future<Output = Done<T>>) -> Done<Option<T>> {
        let is_gone = || !self.roots.borrow().iter().any(|own| Rc::ptr_eq(own, root));
        if is_gone() {
            return Ok(None);
        }
        match looks.await {
            Err(fault) if fault != Fault::Stopped && is_gone() => Ok(None),
            came => came.map(Some),
        }
    }

    async fn ask_git(&self, Of { root, found }: &Of) -> Done {
        if !found.is_project {
            return Ok(());
        }
        let git = if self.has_git.get() {
            match find_out(&found.root, &found.path, git_of(found)).await? {
                Seen::Known(git) => git,
                Seen::Unreadable => Some(Git::Unreadable),
                // Somebody has moved or deleted it since it was found.
                Seen::Gone => {
                    root.projects.borrow_mut().retain(|project| project.path != found.path);
                    return Ok(());
                }
            }
        } else {
            None
        };
        root.with(&found.path, |project| project.git = git);
        Ok(())
    }

    async fn measure_in(&self, Of { root, found }: &Of) -> Done {
        let space = measure(found, self.has_git.get()).await?;
        root.with(&found.path, |project| project.space = Some(size_of(&space.spares)));
        root.space.borrow_mut().add(space);
        root.left.set(root.left.get().map(|left| left.saturating_sub(1)));
        Ok(())
    }

    /// What can go of all the projects, or of the one at the path `only`, as far as that is known.
    #[must_use]
    pub fn space_in(&self, only: Option<&str>) -> Known {
        let is_meant = |path: &str| only.is_none_or(|only| path == only);
        let roots = self.roots.borrow();
        let mut space = Space::default();
        for root in roots.iter() {
            let own = root.space.borrow();
            let spares = own.spares.iter().filter(|spare| is_meant(&spare.path));
            space.spares.extend(spares.cloned());
            space
                .unsure
                .extend(own.unsure.iter().filter(|path| is_meant(path)).cloned());
        }
        Known {
            space,
            is_all: roots.iter().all(|root| root.left.get() == Some(0)),
            has_git: self.has_git.get(),
        }
    }

    /// Takes off what each of the projects at these paths has less now.
    pub async fn take_off(&self, gone: &[(String, f64)]) -> Done {
        for (path, size) in gone {
            for root in self.roots.borrow().iter() {
                root.with(path, |project| {
                    if let Some(space) = project.space.as_mut().filter(|space| **space != 0.0) {
                        *space -= size;
                    }
                });
            }
        }
        self.keep().await
    }
}

async fn find_in(root: &Rc<Root>, teller: &Teller) -> Done<Vec<Of>> {
    let all = scan(&root.folder, async |files| teller.seen(files, &root.folder).await).await?;
    // What was known of a project stands there until something newer is.
    let before = root.projects.take();
    let before: HashMap<&str, &Project> = before.iter().map(|project| (project.path.as_str(), project)).collect();
    let projects = all.iter().filter(|found| found.is_project).map(|found| {
        let before = before.get(found.path.as_str());
        Project {
            path: found.path.clone(),
            kinds: found.kinds.iter().map(|kind| (*kind).to_owned()).collect(),
            worked: found.worked,
            git: before.and_then(|before| before.git.clone()),
            space: before.and_then(|before| before.space),
        }
    });
    *root.projects.borrow_mut() = projects.collect();
    *root.space.borrow_mut() = Space::default();
    root.left.set(Some(all.len()));
    let of = |found| Of {
        root: Rc::clone(root),
        found,
    };
    Ok(all.into_iter().map(of).collect())
}

async fn git_of(found: &Found) -> Done<Option<Git>> {
    let Some(repository) = found.repository else {
        return Ok((!is_in_repository(&found.path).await?).then_some(Git::None));
    };
    let Some(mut state) = state_of(&found.path, repository == Repository::Worktree).await? else {
        return Ok(Some(Git::Unreadable));
    };
    for submodule in &found.submodules {
        match find_out(&found.root, submodule, state_of(submodule, false)).await? {
            Seen::Gone => {}
            Seen::Known(Some(own)) => {
                state.changes += own.changes;
                state.stashes += own.stashes;
                state.to_push += own.to_push;
            }
            Seen::Known(None) | Seen::Unreadable => state.is_partial = true,
        }
    }
    Ok(Some(Git::Says(state)))
}
