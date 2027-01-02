//! The pages on which changes are put away in Git's stash, looked at there, and taken back.

use super::files::FileList;
use super::{Back, Shows, back_button};
use crate::diff::{between_commits, since_last};
use crate::git::Came;
use crate::listing::list_changes;
use crate::log::{Changed, files_between, has_commit, short};
use crate::outcome::Outcome;
use crate::repository::{Repository, chosen_files, kept_in, name_of, on_disk};
use crate::stashes::{SUBMODULE, Stash, bring_back, drop_stash, put_away, stashes_of, take_back};
use crate::status::{Change, DELETED, Group, Shown, Status, status_of};
use crate::under_way::{Work, work_in};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::letters::trimmed;
use glint_plugin::page::{Block, Cell, Leaf, Stands, ui};
use glint_plugin::serve::Stay;
use glint_plugin::talk::Going;
use glint_plugin::{does, run, say};
use glint_win::locale::Locale;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// How many files give a stash its name, unless the person has a better one.
const NAMED: usize = 3;

/// The page on which changes are put away.
struct PutAway {
    stay: Stay,
    repository: Repository,
    paths: Vec<String>,
    /// How many files have changed.
    count: usize,
    files: Rc<FileList<Change>>,
    /// Those that aren't in the folder any more.
    gone: Rc<HashSet<String>>,
    /// What gives the stash its name when the person doesn't, and what stands there.
    usual: String,
    name: RefCell<String>,
}

/// Shows what has changed at what the person chose, so that they can put it away.
pub async fn stash(stay: Stay) -> Done {
    let found = chosen_files(&stay.items).await?;
    if !has_commit(&found.repository).await? {
        return Err(Fault::said(say!("Nothing can be put away before there is a commit")));
    }
    show_changes(&stay, &found.repository, found.paths, None).await
}

/// Shows what has changed at the paths by now. `typed` is the name that the person has given it before.
fn show_changes(stay: &Stay, repository: &Repository, paths: Vec<String>, typed: Option<String>) -> Going<Done> {
    Box::pin(changes_shown(stay.clone(), repository.clone(), paths, typed))
}

async fn changes_shown(stay: Stay, repository: Repository, paths: Vec<String>, typed: Option<String>) -> Done {
    let (status, changes) = read(&repository, &paths).await?;
    if let Some(hindrance) = hindrance_in(&repository, &status, &changes).await? {
        let beside = Beside {
            said: Some(Outcome::info(hindrance)),
            ..Beside::default()
        };
        return show_stashes(&stay, &repository, beside).await;
    }

    let once = each_once(&changes);
    // What has changed since a file was staged comes after that.
    let last: HashMap<&str, &str> = changes.iter().map(|change| (&*change.path, change.kind)).collect();
    let gone = last.into_iter().filter(|(_, kind)| *kind == DELETED);
    let gone: Rc<HashSet<String>> = Rc::new(gone.map(|(path, _)| path.to_owned()).collect());
    let names: Vec<&str> = once.iter().take(NAMED).map(|change| name_of(&change.path)).collect();
    let more = if once.len() > NAMED { "…" } else { "" };
    let usual = format!("{}{more}", names.join(", "));
    let count = once.len();
    let is_gone = Rc::clone(&gone);
    let page = Rc::new(PutAway {
        files: FileList::of(&repository, once, move |change| {
            since_last(change, is_gone.contains(&change.path))
        }),
        name: RefCell::new(typed.unwrap_or_else(|| usual.clone())),
        stay: stay.clone(),
        repository,
        paths,
        count,
        usual,
        gone,
    });
    page.show()
}

impl Shows for PutAway {
    fn stay(&self) -> &Stay {
        &self.stay
    }

    fn view(self: &Rc<Self>) -> Leaf {
        let page = Rc::clone(self);
        let name = ui::input(say!("Name"), &**self.name.borrow()).on_text(does!(
            [page] | typed | {
                page.name.replace(typed);
                Ok(())
            }
        ));
        let files = self.files.show(|table| {
            table.stands(|change| {
                let place = || Stands::at(on_disk(&page.repository, &change.path));
                (!self.gone.contains(&change.path)).then(place)
            })
        });
        let before = does!(
            [page] || {
                let beside = Beside {
                    back: Some(page.anew()),
                    ..Beside::default()
                };
                show_stashes(&page.stay, &page.repository, beside).await
            }
        );
        ui::page(
            say!("Put changes away"),
            vec![
                name.into(),
                files,
                ui::button(say!("What was put away before"), before).into(),
                ui::button(
                    say!("Put {n} files away", n = self.count),
                    does!([page] || { page.put().await }),
                )
                .main()
                .into(),
            ],
        )
    }
}

impl PutAway {
    /// Goes to this page, with what has changed by then.
    fn anew(self: &Rc<Self>) -> Back {
        let page = Rc::clone(self);
        Rc::new(move || {
            let name = page.name.borrow().clone();
            let typed = (name != page.usual).then_some(name);
            show_changes(&page.stay, &page.repository, page.paths.clone(), typed)
        })
    }

    async fn put(&self) -> Done {
        // The person can have gone on in the meantime.
        let (status, changes) = read(&self.repository, &self.paths).await?;
        let said = if let Some(hindrance) = hindrance_in(&self.repository, &status, &changes).await? {
            Outcome::info(hindrance)
        } else {
            let typed = self.name.borrow().clone();
            let name = Some(trimmed(&typed))
                .filter(|name| !name.is_empty())
                .unwrap_or(&self.usual);
            put_away(&self.repository, &status, &changes, name).await?
        };
        let beside = Beside {
            said: Some(said),
            ..Beside::default()
        };
        show_stashes(&self.stay, &self.repository, beside).await
    }
}

/// Whether a change can be put away, as those of submodules can't. One in conflict has to be resolved first.
#[must_use]
pub fn can_be_put_away(change: &Change) -> bool {
    change.group != Group::Conflict && !is_submodule(change)
}

fn is_submodule(change: &Change) -> bool {
    change.entry.as_ref().is_some_and(|entry| entry.mode == SUBMODULE)
}

/// Puts away all that has changed in a file, or a new folder.
pub async fn put_path_away(repository: &Repository, path: &str) -> Came<Outcome> {
    let folder = path.strip_suffix('/').unwrap_or(path);
    let (status, changes) = read(repository, &[folder.to_owned()]).await?;
    if let Some(hindrance) = hindrance_in(repository, &status, &changes).await? {
        return Ok(Outcome::info(hindrance));
    }
    let name = name_of(folder);
    let outcome = put_away(repository, &status, &changes, name).await?;
    if !outcome.is_good() {
        return Ok(outcome);
    }
    Ok(Outcome::good(say!(
        "“{name}” is as in the last commit now. “Put changes away…” can bring back what had changed",
        name = name
    )))
}

/// The changes at the paths, with each new file by itself. Those of submodules can't be put away.
async fn read(repository: &Repository, paths: &[String]) -> Came<(Status, Vec<Rc<Change>>)> {
    let status = status_of(&repository.root).await?;
    let mut changes = list_changes(repository, &status, paths, |_| true).await?.changes;
    changes.retain(|change| !is_submodule(change));
    Ok((status, changes))
}

/// One change for each file, in the order of their paths. A file that is staged in part has two.
fn each_once(changes: &[Rc<Change>]) -> Vec<Rc<Change>> {
    let mut known: HashMap<&str, usize> = HashMap::new();
    let mut first: Vec<Rc<Change>> = Vec::new();
    for change in changes.iter().rev() {
        let place = *known.entry(&change.path).or_insert(first.len());
        match first.get_mut(place) {
            Some(other) => *other = Rc::clone(change),
            None => first.push(Rc::clone(change)),
        }
    }
    let locale = Locale::default();
    first.sort_by(|one, other| {
        let (one, other) = (&one.path, &other.path);
        locale.compare(one, other).unwrap_or_else(|_| one.cmp(other))
    });
    first
}

/// Why nothing can be put away now, if that is so.
async fn hindrance_in(repository: &Repository, status: &Status, changes: &[Rc<Change>]) -> Came<Option<String>> {
    let work = work_in(&repository.root, status).await?;
    if let Some(work) = work.filter(|work| *work != Work::Bisect) {
        return Ok(Some(work.said()));
    }
    if changes.is_empty() {
        return Ok(Some(say!("Nothing has changed here since the last commit")));
    }
    let conflict = changes.iter().find(|change| change.group == Group::Conflict);
    Ok(conflict.map(|conflict| {
        say!(
            "“{name}” is in conflict. Resolve that first",
            name = name_of(&conflict.path)
        )
    }))
}

/// What the page of all stashes has beside them.
#[derive(Default, Clone)]
struct Beside {
    /// What came of what was done last.
    said: Option<Outcome>,
    /// The stash that was dropped by that.
    dropped: Option<Stash>,
    /// Goes to the page that it was opened from.
    back: Option<Back>,
}

/// The page of all that was put away.
struct Stashes {
    stay: Stay,
    repository: Repository,
    all: Vec<Stash>,
    beside: Beside,
}

/// Shows what was put away.
fn show_stashes(stay: &Stay, repository: &Repository, beside: Beside) -> Going<Done> {
    let (stay, repository) = (stay.clone(), repository.clone());
    Box::pin(async move {
        let page = Rc::new(Stashes {
            all: stashes_of(&repository).await?,
            stay,
            repository,
            beside,
        });
        page.show()
    })
}

impl Shows for Stashes {
    fn stay(&self) -> &Stay {
        &self.stay
    }

    fn view(self: &Rc<Self>) -> Leaf {
        let page = Rc::clone(self);
        let Beside { said, dropped, back } = &self.beside;
        let table = || {
            ui::table(self.all.clone())
                .column(say!("Name"), |stash| Cell::from(&stash.name))
                .column_of("date", say!("Put away"), |stash| Cell::date(stash.when))
                .on_open(does!([page] | stash | { show_stash(page, stash).await }))
                .entry(
                    say!("Take it back"),
                    Some("undo-2"),
                    |_| true,
                    does!([page] | stash: Stash | { page.take_back(&stash).await }),
                )
                .entry(
                    say!("Drop"),
                    Some("trash"),
                    |_| true,
                    does!([page] | stash: Stash | { page.drops(stash).await }),
                )
                .danger()
        };
        let stashes: Block = if self.all.is_empty() {
            ui::note(say!("Nothing is put away"))
        } else {
            table().into()
        };
        let bring = dropped.clone().map(|stash| {
            let label = say!("Bring “{name}” back", name = &stash.name);
            ui::button(
                label,
                does!(
                    [page, stash] || {
                        let said = bring_back(&page.repository, &stash).await?;
                        page.shows(said, None).await
                    }
                ),
            )
        });
        ui::page(
            say!("What is put away"),
            vec![
                said.as_ref().map(Outcome::shown).into(),
                stashes,
                back_button(back.as_ref()),
                bring.into(),
            ],
        )
    }
}

impl Stashes {
    /// The same page, as all is now, and with what came of something.
    async fn shows(&self, said: Outcome, dropped: Option<Stash>) -> Done {
        let beside = Beside {
            said: Some(said),
            dropped,
            back: self.beside.back.clone(),
        };
        show_stashes(&self.stay, &self.repository, beside).await
    }

    async fn take_back(&self, stash: &Stash) -> Done {
        let said = take_back(&self.repository, stash).await?;
        self.shows(said, None).await
    }

    async fn drops(&self, stash: Stash) -> Done {
        let said = drop_stash(&self.repository, &stash).await?;
        self.shows(said, Some(stash)).await
    }
}

/// A file in a stash.
struct Stashed {
    file: Changed,
    /// The commits between which it is different. All of a new file is.
    between: (Option<String>, String),
}

impl Shown for Stashed {
    fn kind(&self) -> &'static str {
        self.file.kind
    }

    fn path(&self) -> &str {
        &self.file.path
    }

    fn from(&self) -> Option<&str> {
        self.file.from.as_deref()
    }

    fn lines(&self) -> Option<(u64, u64)> {
        self.file.lines
    }
}

/// Shows what is in a stash.
async fn show_stash(page: Rc<Stashes>, stash: Stash) -> Done {
    let repository = &page.repository;
    let Stash {
        hash,
        base,
        staged,
        added,
        ..
    } = &stash;
    let news = async {
        match added {
            Some(added) => files_between(repository, None, added).await,
            None => Ok(Vec::new()),
        }
    };
    let changed = run::both(
        files_between(repository, Some(base), hash),
        files_between(repository, Some(base), staged),
    );
    let ((changed, in_index), (news, kept)) = run::both(changed, run::both(news, kept_in(repository))).await;
    let (changed, in_index, news, kept) = (changed?, in_index?, news?, kept?);
    // Something can be staged of a file that was as in the last commit in the folder, or that wasn't there at all.
    let in_folder = changed
        .iter()
        .flat_map(|file| [Some(&file.path), file.from.as_ref()])
        .flatten();
    let in_folder: HashSet<String> = in_folder.cloned().collect();
    let only_staged = in_index.into_iter().filter(|file| !in_folder.contains(&file.path));
    let between = |before: Option<&String>, after: &str| {
        let between = (before.cloned(), after.to_owned());
        move |file| {
            let between = between.clone();
            Rc::new(Stashed { file, between })
        }
    };
    let changed = changed.into_iter().map(between(Some(base), hash));
    let only_staged = only_staged.map(between(Some(base), staged));
    let news = news
        .into_iter()
        .map(between(None, added.as_deref().unwrap_or_default()));
    let files: Vec<Rc<Stashed>> = changed.chain(only_staged).chain(news).collect();
    let first = files.first().cloned();
    let list = FileList::of(repository, files, |stashed| {
        let (before, after) = &stashed.between;
        between_commits(before.as_deref(), after, &stashed.file)
    });
    list.pick(first).await?;
    let stay = page.stay.clone();
    let view = move || {
        let drop = does!([page, stash] || { page.drops(stash).await });
        let take = does!([page, stash] || { page.take_back(&stash).await });
        ui::page(
            stash.name.clone(),
            vec![
                ui::facts(vec![
                    (say!("Put away"), Cell::date(stash.when)),
                    (say!("After the commit"), short(&stash.base).into()),
                ]),
                list.show(|table| {
                    table.stands(|file| {
                        let place = || Stands::at(on_disk(&page.repository, file.path()));
                        kept.contains(file.path()).then(place)
                    })
                }),
                back_button(Some(&page.again())),
                ui::button(say!("Drop"), drop).danger().into(),
                ui::button(say!("Take it back"), take).main().into(),
            ],
        )
    };
    stay.show(Rc::new(view))
}
