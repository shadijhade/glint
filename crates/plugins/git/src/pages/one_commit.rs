//! The page of one commit: what was written about it, its files, and what it changed in them.

use super::files::FileList;
use super::history::{Followed, Traced, show_history_of_file};
use super::{Back, Shows, back_button};
use crate::diff::{between_commits, of_change, show_differences, since_commit};
use crate::git::{ask, git};
use crate::index::{empty_second, second_of};
use crate::log::{Changed, WholeCommit, short, whole_commit};
use crate::repository::{Repository, kept_in, name_of, on_disk};
use crate::status::{Change, DELETED};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Item, Writes};
use glint_plugin::letters::trimmed;
use glint_plugin::page::{Block, Cell, Leaf, Stands, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, run, say};
use std::collections::HashSet;
use std::rc::Rc;

/// The page.
struct OneCommit {
    stay: Stay,
    repository: Repository,
    commit: WholeCommit,
    /// The paths that Git keeps now.
    kept: HashSet<String>,
    /// The file that this is about, if it is about one.
    file: Option<Traced>,
    files: Rc<FileList<Changed>>,
    back: Back,
}

/// Shows a commit, and at first what it did to the file that this is about.
pub async fn show_commit(stay: &Stay, repository: &Repository, hash: &str, file: Option<Traced>, back: Back) -> Done {
    let (commit, kept) = run::both(whole_commit(repository, hash), kept_in(repository)).await;
    let (commit, kept) = (commit?, kept?);
    let all: Vec<Rc<Changed>> = commit.files.iter().cloned().map(Rc::new).collect();
    let (before, after) = (commit.parents.first().cloned(), commit.about.hash.clone());
    let compare = move |changed: &Changed| between_commits(before.as_deref(), &after, changed);
    let own = file
        .as_ref()
        .and_then(|file| all.iter().find(|changed| changed.path == file.then));
    let first = own.or_else(|| all.first()).cloned();
    let files = FileList::of(repository, all, compare);
    files.pick(first).await?;
    let page = Rc::new(OneCommit {
        stay: stay.clone(),
        repository: repository.clone(),
        commit,
        kept,
        file,
        files,
        back,
    });
    page.show()
}

impl Shows for OneCommit {
    fn stay(&self) -> &Stay {
        &self.stay
    }

    fn view(self: &Rc<Self>) -> Leaf {
        let page = Rc::clone(self);
        let hash = &self.commit.about.hash;
        let item = self.file.as_ref().and_then(|traced| traced.file.item.clone());
        let save_it = item.map(|item| {
            ui::button(
                say!("Save it as it was then"),
                does!(
                    [page, item] || {
                        let then = page.file.as_ref().map(|traced| &*traced.then).unwrap_or_default();
                        save(&page.stay, &page.repository, &page.commit, &item, then).await
                    }
                ),
            )
        });
        let since = self
            .file
            .as_ref()
            .filter(|traced| !traced.file.is_gone)
            .cloned()
            .map(|traced| {
                ui::button(
                    say!("What has changed since"),
                    does!([page, traced] || { page.since(&traced).await }),
                )
            });
        let lost = self
            .files
            .picked()
            .filter(|changed| self.is_lost(changed))
            .map(|changed| {
                ui::button(
                    say!("Bring the file back"),
                    does!([page, changed] || { page.bring_back(&changed.path).await }),
                )
            });
        let copy = ui::button(
            say!("Copy its ID"),
            does!([page] || { page.stay.copy(&page.commit.about.hash).await }),
        );
        ui::page(
            say!("Commit {name}", name = short(hash)),
            vec![
                about(&self.commit),
                self.list(),
                back_button(Some(&self.back)),
                save_it.into(),
                since.into(),
                lost.into(),
                copy.into(),
            ],
        )
    }
}

impl OneCommit {
    fn is_there(&self, changed: &Changed) -> bool {
        self.kept.contains(&changed.path)
    }

    /// Whether the commit deleted a file that can be brought back.
    fn is_lost(&self, changed: &Changed) -> bool {
        self.repository.has_files && changed.kind == DELETED && !self.is_there(changed)
    }

    /// The files, with what can be done with each.
    fn list(self: &Rc<Self>) -> Block {
        let page = Rc::clone(self);
        self.files.show(|table| {
            table
                .stands(|changed| {
                    let place = || Stands::at(on_disk(&page.repository, &changed.path));
                    page.is_there(changed).then(place)
                })
                .entry(
                    say!("Show its history"),
                    Some("rotate-ccw-clock"),
                    |_| true,
                    does!([page] | changed: Rc<Changed> | {
                        let file = Followed {
                            now: changed.path.clone(),
                            is_gone: !page.is_there(&changed),
                            item: None,
                        };
                        show_history_of_file(&page.stay, &page.repository, file, Some(page.again())).await
                    }),
                )
                .entry(
                    say!("What has changed since"),
                    Some("file-diff"),
                    |changed| page.is_there(changed),
                    does!([page] | changed: Rc<Changed> | {
                        let traced = Traced {
                            then: changed.path.clone(),
                            file: Followed {
                                now: changed.path.clone(),
                                is_gone: false,
                                item: None,
                            },
                        };
                        page.since(&traced).await
                    }),
                )
                .entry(
                    say!("Bring the file back"),
                    Some("undo-2"),
                    |changed| page.is_lost(changed),
                    does!([page] | changed: Rc<Changed> | { page.bring_back(&changed.path).await }),
                )
        })
    }

    async fn since(self: &Rc<Self>, traced: &Traced) -> Done {
        show_since(&self.stay, &self.repository, &self.commit, traced, self.again()).await
    }

    /// Puts a file back that the commit deleted, unless there is one again.
    async fn bring_back(&self, path: &str) -> Done {
        let (root, name) = (&*self.repository.root, name_of(path));
        let asked = ask(root, ["ls-files", "-z", "--cached", "--others", "--", path]);
        if !asked.text().await?.is_empty() {
            return Err(Fault::said(say!(
                "There is a “{name}” again, so nothing was changed",
                name = name
            )));
        }
        // “git restore” would write over a file that has other capitals in its name, or that is called as the folder was.
        let second = second_of(root, self.commit.parents.first().map(|parent| &**parent)).await?;
        let refusal = git(root, ["checkout-index", "--", path])
            .index(Some(&second.path))
            .attempt()
            .await?;
        empty_second(root, &second).await?;
        if let Some(refusal) = refusal {
            return Err(Fault::Said(refusal));
        }
        self.stay.notify(&say!("“{name}” is back in its folder", name = name));
        Ok(())
    }
}

/// What was written about a commit, and by whom.
fn about(commit: &WholeCommit) -> Block {
    let WholeCommit {
        about,
        mail,
        committer,
        committed,
        parents,
        names,
        ..
    } = commit;
    let title = about.title();
    let more = trimmed(about.message.get(title.len()..).unwrap_or_default());
    let joined: Vec<&str> = parents.iter().map(|parent| short(parent)).collect();
    #[expect(clippy::float_cmp, reason = "both are whole seconds")]
    let later = (*committed != about.when).then_some(*committed);
    let joins = (parents.len() > 1).then(|| Cell::code(joined.join(", ")));
    let facts: Vec<(String, Cell)> = vec![
        (say!("By"), format!("{} ({mail})", about.who).into()),
        (say!("When"), Cell::date(about.when)),
        (
            say!("Committed by"),
            (*committer != about.who).then_some(committer).into(),
        ),
        // It is another date when the commit was made anew somewhere else, as in a rebase.
        (say!("Committed"), later.map(Cell::date).unwrap_or_default()),
        (say!("Joins"), joins.unwrap_or_default()),
        (
            say!("Branches and tags"),
            (!names.is_empty()).then(|| names.join(", ")).into(),
        ),
        (say!("ID"), Cell::code(&about.hash)),
    ];
    vec![
        ui::text(format!("**{}**", ui::put(title))),
        (!more.is_empty()).then(|| ui::code(more, "")).into(),
        ui::facts(facts),
    ]
    .into()
}

/// Shows all that is different in a file since a commit. After one that deleted it, that is all of the file.
pub async fn show_since(
    stay: &Stay,
    repository: &Repository,
    commit: &WholeCommit,
    traced: &Traced,
    back: Back,
) -> Done {
    let (now, then) = (&traced.file.now, &traced.then);
    let title = say!(
        "“{name}” since {commit}",
        name = name_of(now),
        commit = short(&commit.about.hash)
    );
    let since = if is_deleted_by(commit, then) {
        of_change(&Change::new_at(now))
    } else {
        since_commit(&commit.about.hash, then, now)
    };
    let differences = show_differences(repository, &since).await?;
    stay.show(Rc::new(move || {
        ui::page(title.clone(), vec![differences.clone(), back_button(Some(&back))])
    }))
}

fn is_deleted_by(commit: &WholeCommit, then: &str) -> bool {
    commit
        .files
        .iter()
        .any(|file| file.path == then && file.kind == DELETED)
}

/// Writes a file beside itself as it was in a commit, where it had the path `then`, or before one that deleted it.
pub async fn save(stay: &Stay, repository: &Repository, commit: &WholeCommit, item: &Item, then: &str) -> Done {
    let before = commit.parents.first().filter(|_| is_deleted_by(commit, then));
    let from = before.unwrap_or(&commit.about.hash);
    let kind = item.name.get(item.stem().len()..).unwrap_or_default();
    let place = item.beside(&format!("{} ({}){kind}", item.stem(), short(from)))?;
    let writes = async {
        let mut writing = place.begin(Writes::default()).await?;
        let kept = format!("{from}:{then}");
        let mut stream = ask(&repository.root, ["cat-file", "--filters", &kept])
            .stream(None)
            .await?;
        while let Some(part) = stream.next().await? {
            writing.add(&part).await?;
        }
        writing.finish().await
    };
    match writes.await {
        Ok(saved) => {
            stay.notify(&say!("“{name}” is saved", name = &saved.name));
            Ok(())
        }
        Err(Fault::Refused(_)) => Err(Fault::said(say!(
            "Glint doesn't let a plugin write files of this type, as they can be programs"
        ))),
        Err(fault) => Err(fault),
    }
}
