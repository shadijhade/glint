//! The page on which a commit is made: what goes into it, and what is written about it.

use super::Shows;
use super::choice::Choice;
use super::history::{Followed, show_history_of_file};
use super::stashes::{can_be_put_away, put_path_away};
use crate::branches::{push, remotes_of};
use crate::git::{Came, ask};
use crate::outcome::Outcome;
use crate::repository::{Repository, chosen_files, name_of, written};
use crate::staging::{Draft, commit_ticked, go_on, with_marks};
use crate::status::{Change, DELETED, Group, NEW, Status, status_of};
use crate::suggest::{Message, Subject, suggest};
use crate::under_way::{Work, work_in};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::letters::trimmed;
use glint_plugin::page::{Block, Leaf, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{agents, does, run, say};
use serde_json::Value as Json;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

/// How the repository is.
struct State {
    status: Status,
    work: Option<Work>,
    remotes: Vec<String>,
    /// Whether a server has the last commit already.
    is_on_server: bool,
}

impl State {
    /// What is under way, if that ends with a commit of all that is staged, for which Git has a message.
    fn bound(&self) -> Option<Work> {
        self.work.filter(|work| work.is_bound())
    }
}

/// One of the person's agents.
#[derive(Debug, Clone)]
struct Agent {
    id: Json,
    name: String,
}

/// A commit that is being made.
struct Making {
    stay: Stay,
    repository: Repository,
    /// What the person chose.
    paths: Vec<String>,
    /// Whether what has changed anywhere in the repository can go into it.
    is_whole: Cell<bool>,
    state: RefCell<Rc<State>>,
    choice: Rc<Choice>,
    /// What is written about it.
    message: RefCell<Rc<Message>>,
    /// What the person had written before the message of the last commit took its place.
    typed: RefCell<Rc<Message>>,
    /// The agents that can suggest one. The one that was asked last comes first.
    agents: Vec<Agent>,
    /// What one of them has suggested last, and what that took the place of.
    suggested: RefCell<Option<Rc<Message>>>,
    replaced: RefCell<Option<Rc<Message>>>,
    /// Whether it takes the place of the last commit.
    is_amended: Cell<bool>,
    outcomes: RefCell<Vec<Outcome>>,
}

/// Shows what has changed at what the person chose, and commits what they tick of it.
pub async fn commit(stay: Stay) -> Done {
    let found = chosen_files(&stay.items).await?;
    let (repository, paths) = (found.repository, found.paths);
    let (state, agents) = run::both(read(&repository), agents::found()).await;
    let (state, agents) = (state?, agents?);
    let agents = agents.as_array().into_iter().flatten().map(|agent| Agent {
        id: agent.get("id").cloned().unwrap_or_default(),
        name: agent.get("name").and_then(Json::as_str).unwrap_or_default().to_owned(),
    });
    let page = Rc::new(Making {
        stay,
        choice: Choice::of(&repository),
        repository,
        paths,
        is_whole: Cell::new(false),
        state: RefCell::new(Rc::new(state)),
        message: RefCell::default(),
        typed: RefCell::default(),
        agents: agents.collect(),
        suggested: RefCell::default(),
        replaced: RefCell::default(),
        is_amended: Cell::new(false),
        outcomes: RefCell::default(),
    });
    page.list_anew().await?;
    page.show()
}

impl Shows for Making {
    fn stay(&self) -> &Stay {
        &self.stay
    }

    fn view(self: &Rc<Self>) -> Leaf {
        let page = Rc::clone(self);
        let state = self.state();
        let is_amended = self.is_amended.get();
        let count = {
            let ticked = self.choice.ticked();
            let files = ticked.all().iter().flat_map(|change| change.each_file());
            files.collect::<HashSet<&String>>().len()
        };
        let off = count == 0 && !is_amended;
        let branch = state.status.branch.as_ref();
        let title = match branch {
            Some(branch) => say!("Commit to “{branch}”", branch = branch),
            None => say!("Commit"),
        };
        let words = state.bound().is_none().then(|| -> Block {
            let taken = self.replaced.borrow().is_some();
            let back = taken.then(|| {
                let take_back = does!(
                    [page] || {
                        page.take_back();
                        Ok(())
                    }
                );
                ui::button(say!("Back to what was there"), take_back).icon("undo-2")
            });
            vec![self.fields(), self.ask_buttons(off), back.into(), self.switches(&state)].into()
        });
        let end: Block = if let Some(work) = state.bound() {
            let finish = does!([page] || { page.finish(work).await });
            ui::button(say!("Go on with the {work}", work = work.name()), finish)
                .main()
                .into()
        } else {
            let and_push = (branch.is_some() && !state.remotes.is_empty())
                .then(|| ui::button(say!("Commit and push"), does!([page] || { page.make(true).await })).off(off));
            let label = if is_amended {
                say!("Change the last commit")
            } else {
                say!("Commit {n} files", n = count)
            };
            let commit = ui::button(label, does!([page] || { page.make(false).await }));
            vec![and_push.into(), commit.main().off(off).into()].into()
        };
        let outcomes: Vec<Block> = self.outcomes.borrow().iter().map(Outcome::shown).collect();
        ui::page(
            title,
            vec![
                outcomes.into(),
                self.notes(&state),
                words.into(),
                self.list_of_changes(&state),
                end,
            ],
        )
    }
}

impl Making {
    fn state(&self) -> Rc<State> {
        Rc::clone(&self.state.borrow())
    }

    fn says(&self, outcome: Outcome) {
        self.outcomes.replace(vec![outcome]);
    }

    /// What the person has to know before they commit.
    fn notes(&self, state: &State) -> Block {
        let listing = self.choice.listing();
        let changes = &listing.changes;
        let of = |group: Group| changes.iter().filter(move |change| change.group == group);
        let since: HashSet<&str> = of(Group::Changed).map(|change| &*change.path).collect();
        let in_part = of(Group::Staged).filter(|change| since.contains(&*change.path)).count();
        let of_none = (state.status.branch.is_none() && state.bound().is_none()).then(|| {
            let note = say!("No branch is checked out, so none will have this commit. Make one in “Branches…” first");
            ui::note_in(note, "warn")
        });
        let conflict = of(Group::Conflict).next();
        let conflict = conflict.map(|_| ui::note(say!("Tick a file in conflict once you have resolved it")));
        let in_part = (in_part > 0).then(|| {
            ui::note(say!(
                "{n} files are staged in part. Under “Staged” is what you staged of them, and under “Changed” all that is in them now",
                n = in_part
            ))
        });
        let inner = (!listing.inner.is_empty()).then(|| {
            let names: Vec<String> = listing.inner.iter().map(|path| written(path)).collect();
            ui::note(say!(
                "Left out, as they are repositories of their own: {names}",
                names = names.join(", ")
            ))
        });
        vec![
            state.work.map(|work| ui::note_in(work.said(), "warn")).into(),
            of_none.into(),
            conflict.into(),
            in_part.into(),
            inner.into(),
        ]
        .into()
    }

    fn fields(self: &Rc<Self>) -> Block {
        let page = Rc::clone(self);
        let message = Rc::clone(&self.message.borrow());
        let write = |change: fn(&mut Message, String)| {
            does!([page] | typed: String | {
                let mut message = Message::clone(&page.message.borrow());
                change(&mut message, typed);
                page.message.replace(Rc::new(message));
                Ok(())
            })
        };
        vec![
            ui::input(say!("What it does, in a line"), &*message.title)
                .id("title")
                .on_text(write(|message, title| message.title = title))
                .into(),
            ui::input(say!("More about it"), &*message.more)
                .id("more")
                .more("lines", 3)
                .on_text(write(|message, more| message.more = more))
                .into(),
        ]
        .into()
    }

    /// The first is the one that was asked last. The others stand beside it by their names alone.
    fn ask_buttons(self: &Rc<Self>, off: bool) -> Block {
        let page = Rc::clone(self);
        let buttons = self.agents.iter().enumerate().map(|(at, agent)| {
            let agent = agent.clone();
            let label = if at == 0 {
                say!("Ask {agent} what to write", agent = &agent.name)
            } else {
                agent.name.clone()
            };
            let button = ui::button(label, does!([page, agent] || { page.ask_agent(&agent).await })).off(off);
            if at == 0 { button.icon("sparkles") } else { button }.into()
        });
        buttons.collect::<Vec<Block>>().into()
    }

    fn switches(self: &Rc<Self>, state: &State) -> Block {
        let page = Rc::clone(self);
        let elsewhere = self.choice.listing().elsewhere;
        let is_whole = self.is_whole.get();
        let whole = (is_whole || elsewhere > 0).then(|| {
            let whole = ui::switch(say!("All of the repository"), is_whole).on_switch(does!(
                [page] | is_on | {
                    page.is_whole.set(is_on);
                    page.list_anew().await.map_err(Fault::from)
                }
            ));
            if is_whole {
                whole
            } else {
                whole.more("hint", say!("{n} more changes are elsewhere in it", n = elsewhere))
            }
        });
        let amended = state.status.commit.is_some().then(|| {
            let amended = ui::switch(say!("Change the last commit"), self.is_amended.get())
                .on_switch(does!([page] | is_on | { page.amend(is_on).await.map_err(Fault::from) }));
            if state.is_on_server {
                let hint = say!("A server has it already, and others may have built on it");
                amended.more("off", true).more("hint", hint)
            } else {
                amended
            }
        });
        ui::columns(vec![vec![whole.into()], vec![amended.into()]])
    }

    fn list_of_changes(self: &Rc<Self>, state: &State) -> Block {
        let page = Rc::clone(self);
        let has_commit = state.status.commit.is_some();
        let can_be_away = has_commit && state.bound().is_none();
        // The last commit has one that was renamed under the name before.
        let has_history = move |change: &Rc<Change>| {
            has_commit && change.group != Group::New && (change.kind != NEW || change.from.is_some())
        };
        self.choice.show(|table| {
            table
                .entry(
                    say!("Show its history"),
                    Some("rotate-ccw-clock"),
                    has_history,
                    does!([page] | change: Rc<Change> | {
                        let file = Followed {
                            now: change.from.as_ref().unwrap_or(&change.path).clone(),
                            is_gone: change.kind == DELETED || change.from.is_some(),
                            item: None,
                        };
                        show_history_of_file(&page.stay, &page.repository, file, Some(page.again())).await
                    }),
                )
                .entry(
                    say!("Put it away"),
                    Some("archive"),
                    move |change| can_be_away && can_be_put_away(change),
                    does!([page] | change: Rc<Change> | {
                        let outcome = put_path_away(&page.repository, &change.path).await?;
                        page.list().await?;
                        page.says(outcome);
                        Ok(())
                    }),
                )
        })
    }

    /// Has an agent write the message. What the person has written stays there until it does.
    async fn ask_agent(self: &Rc<Self>, agent: &Agent) -> Done {
        let message = Rc::clone(&self.message.borrow());
        let suggested = self.suggested.borrow().clone();
        let is_same = |one: &Option<Rc<Message>>, other: &Option<Rc<Message>>| match (one, other) {
            (Some(one), Some(other)) => Rc::ptr_eq(one, other),
            (None, None) => true,
            _ => false,
        };
        let is_suggested = is_same(&Some(Rc::clone(&message)), &suggested);
        let reads = say!("{agent} reads what goes into the commit", agent = &agent.name);
        self.stay.progress(None, Some(&reads)).await?;
        let (page, before) = (Rc::clone(self), Rc::clone(&message));
        let subject = Subject {
            repository: self.repository.clone(),
            status: self.state().status.clone(),
            changes: self.choice.ticked().all().to_vec(),
            is_amended: self.is_amended.get(),
            message: Message::clone(&message),
            is_suggested,
            write: Box::new(move |written| {
                if !is_suggested && *before != Message::default() {
                    page.replaced.replace(Some(Rc::clone(&before)));
                }
                let written = Rc::new(written);
                page.message.replace(Rc::clone(&written));
                page.suggested.replace(Some(written));
            }),
        };
        let said = suggest(&agent.id, Rc::new(subject)).await?;
        if !is_same(&self.suggested.borrow(), &suggested) {
            self.outcomes.replace(Vec::new());
        } else if said.is_empty() {
            self.says(Outcome::info(say!(
                "{agent} has suggested nothing",
                agent = &agent.name
            )));
        } else {
            self.says(Outcome::info(said));
        }
        Ok(())
    }

    /// Brings back what stood there before an agent wrote something else.
    fn take_back(&self) {
        if let Some(replaced) = self.replaced.take() {
            self.message.replace(replaced);
        }
    }

    /// Fills in the message of the last commit, or what the person had written before.
    async fn amend(&self, is_on: bool) -> Came {
        self.is_amended.set(is_on);
        self.replaced.replace(None);
        if !is_on {
            let typed = Rc::clone(&self.typed.borrow());
            self.message.replace(typed);
            return Ok(());
        }
        let asked = ask(
            &self.repository.root,
            ["log", "-1", "--format=%B", "--no-show-signature"],
        );
        let last = asked.text().await?;
        let (title, more) = last.split_once('\n').unwrap_or((&last, ""));
        let message = Message {
            title: title.to_owned(),
            more: trimmed(more).to_owned(),
        };
        let typed = self.message.replace(Rc::new(message));
        self.typed.replace(typed);
        Ok(())
    }

    /// Commits what is ticked, and closes the page unless something is left to be said.
    async fn make(&self, is_pushed: bool) -> Done {
        let message = Rc::clone(&self.message.borrow());
        let (title, is_amended) = (trimmed(&message.title), self.is_amended.get());
        if title.is_empty() {
            return Err(Fault::said(say!("Write in a line what the commit does")));
        }
        if self.has_changed().await? {
            self.says(Outcome::info(say!(
                "The repository has changed since, so there is no commit yet. Look at it again"
            )));
            return Ok(());
        }
        self.refuse_marks().await?;

        self.stay.progress(None, Some(&say!("Git makes the commit"))).await?;
        let state = self.state();
        let ticked = self.choice.ticked().all().to_vec();
        let draft = Draft {
            message: format!("{title}\n\n{}", self.message.borrow().more),
            is_amended,
        };
        if let Some(refusal) = commit_ticked(&self.repository, &state.status, &ticked, &draft).await? {
            self.list().await?;
            self.says(Outcome::bad(say!("Git or one of its hooks refused the commit")).said(refusal));
            return Ok(());
        }
        let done = Outcome::good(if is_amended {
            say!("The last commit is changed")
        } else {
            say!("“{title}” is committed", title = title)
        });
        if !is_pushed {
            self.end(&[done]);
            return Ok(());
        }
        // The person can stop the push, and then the page has to know of the commit.
        self.says(done);
        self.is_amended.set(false);
        self.message.replace(Rc::default());
        self.replaced.replace(None);
        self.list_anew().await?;
        let pushed = push(&self.stay, &self.repository, &state.status, &state.remotes).await?;
        let outcomes = {
            let mut outcomes = self.outcomes.borrow_mut();
            outcomes.push(pushed);
            outcomes.clone()
        };
        if outcomes.iter().all(Outcome::is_good) {
            self.end(&outcomes);
        }
        Ok(())
    }

    /// Reads anew what there is, and says whether the commit would be another one than the person saw when they pressed
    /// the button, as somebody can have worked in a terminal meanwhile.
    async fn has_changed(&self) -> Came<bool> {
        let count = self.choice.ticked().all().len();
        let before = self.state();
        self.list().await?;
        let now = self.state();
        // What came in with a merge would be left out of it where it isn't ticked.
        let is_bound = now.bound().is_some();
        if is_bound {
            self.list_anew().await?;
        }
        let is_other = self.is_amended.get() && (now.status.commit != before.status.commit || now.is_on_server);
        if is_other {
            self.amend(false).await?;
        }
        let is_less = self.choice.ticked().all().len() < count;
        Ok(is_bound || is_other || now.status.branch != before.status.branch || is_less)
    }

    /// Goes on with what is under way, and closes the page when that is over.
    async fn finish(&self, work: Work) -> Done {
        let ticked = self.choice.ticked().all().to_vec();
        let is_left = {
            let (listing, ticked) = (self.choice.listing(), self.choice.ticked());
            let is_needed = |change: &&Rc<Change>| matches!(change.group, Group::Conflict | Group::Staged);
            listing
                .changes
                .iter()
                .filter(is_needed)
                .any(|change| !ticked.has(change))
        };
        if is_left {
            return Err(Fault::said(say!(
                "Resolve what is in conflict, and tick it. What is staged has to stay ticked, too"
            )));
        }
        self.refuse_marks().await?;
        let before = self.state();
        let refusal = go_on(&self.repository, work, &ticked).await?;
        self.list_anew().await?;
        let now = self.state();
        let is_bound = now.bound().is_some();
        // Git also ends with an error when it went on, and has stopped at a later commit.
        let has_gone_on = refusal.is_none() || (is_bound && now.status.commit != before.status.commit);
        if !has_gone_on {
            self.says(Outcome::bad(say!("Git didn't go on")).said(refusal));
        } else if is_bound {
            self.says(Outcome::info(say!("It went on, and has stopped again")).said(refusal));
        } else {
            self.end(&[Outcome::good(say!("The {work} is done", work = work.name()))]);
        }
        Ok(())
    }

    /// Says in the corner of the window what came of it all.
    fn end(&self, outcomes: &[Outcome]) {
        for outcome in outcomes {
            self.stay.notify(&outcome.note);
        }
        self.stay.close();
    }

    /// Fails when a file that is ticked as resolved isn't.
    async fn refuse_marks(&self) -> Done {
        let conflicts: Vec<String> = {
            let ticked = self.choice.ticked();
            let conflicts = ticked.all().iter().filter(|change| change.group == Group::Conflict);
            conflicts.map(|change| change.path.clone()).collect()
        };
        match with_marks(&self.repository, &conflicts).await?.first() {
            Some(path) => Err(Fault::said(say!(
                "“{name}” still has the marks of a conflict in it. Resolve that first",
                name = name_of(path)
            ))),
            None => Ok(()),
        }
    }

    /// Reads how the repository is now, and lists what can go into the commit.
    async fn list(&self) -> Came {
        let state = Rc::new(read(&self.repository).await?);
        self.state.replace(Rc::clone(&state));
        let all = [String::new()];
        let paths = if self.is_whole.get() || state.bound().is_some() {
            &all[..]
        } else {
            &self.paths
        };
        self.choice.take(&state.status, paths).await
    }

    /// The same, and ticks what goes in unless the person says something else: what is staged, or all when nothing is.
    async fn list_anew(&self) -> Came {
        self.list().await?;
        let changes = self.choice.listing().changes.clone();
        let staged: Vec<Rc<Change>> = changes
            .iter()
            .filter(|change| change.group == Group::Staged)
            .cloned()
            .collect();
        // What else has changed may have nothing to do with a merge or the like that is under way.
        if staged.is_empty() && self.state().bound().is_none() {
            self.choice
                .tick(changes.into_iter().filter(|change| change.group != Group::Conflict));
        } else {
            self.choice.tick(staged);
        }
        Ok(())
    }
}

async fn read(repository: &Repository) -> Came<State> {
    let root = &*repository.root;
    let status = status_of(root).await?;
    let servers = async {
        if status.commit.is_none() {
            return Ok(String::new());
        }
        let asked = ask(root, ["for-each-ref", "--count=1", "--contains=HEAD", "refs/remotes"]);
        asked.text().await
    };
    let all = run::both(work_in(root, &status), run::both(remotes_of(repository), servers)).await;
    let (work, (remotes, servers)) = all;
    let (work, remotes, servers) = (work?, remotes?, servers?);
    Ok(State {
        status,
        work,
        remotes,
        is_on_server: !servers.is_empty(),
    })
}
