//! The page "Projects": all that are in the folders which the person picked, and what of them no server has yet.

use super::{folders, space};
use crate::paths::from;
use crate::projects::{Git, List, Project, Root, Teller};
use crate::repository::{State, number_of};
use glint_plugin::fault::Done;
use glint_plugin::letters::is_space;
use glint_plugin::page::{Block, Cell, Leaf, Stands, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, say};
use std::cell::{Cell as Held, RefCell};
use std::fmt;
use std::rc::Rc;

/// Why there can be work in a project that no server has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Need {
    /// For no reason: these are all projects.
    #[default]
    All,
    Changes,
    Commits,
    Server,
}

impl fmt::Display for Need {
    /// By what a page knows it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::All => "all",
            Self::Changes => "changes",
            Self::Commits => "commits",
            Self::Server => "server",
        })
    }
}

impl Need {
    fn is_of(self, project: &Project) -> bool {
        let is = |has: fn(&State) -> bool| project.state().is_some_and(has);
        match self {
            Self::All => true,
            Self::Changes => is(|state| state.changes + state.stashes > 0),
            Self::Commits => is(|state| state.to_push > 0),
            Self::Server => project.git == Some(Git::None) || is(|state| !state.has_server),
        }
    }
}

/// A project with the folder that it was found in.
#[derive(Debug, Clone)]
struct Row {
    root: Rc<Root>,
    project: Project,
}

impl Row {
    /// What it is called in that folder.
    fn name(&self) -> &str {
        from(&self.root.folder.path, &self.project.path)
    }
}

/// What the pages of the place share.
pub struct Desk {
    /// Where they are shown.
    pub stay: Stay,
    /// The projects.
    pub list: List,
    teller: Teller,
    /// What the person wants to see: those with one of the needs, and of these those with a name.
    need: Held<Need>,
    name: RefCell<String>,
    is_looking: Held<bool>,
}

/// Shows the place.
pub async fn projects(stay: Stay) -> Done<Option<View>> {
    let desk = Rc::new(Desk {
        list: List::kept().await?,
        teller: Teller::new(&stay),
        need: Held::default(),
        name: RefCell::default(),
        is_looking: Held::default(),
        stay,
    });
    desk.back()?;
    desk.look_again().await?;
    desk.stay.renew()?;
    Ok(None)
}

impl Desk {
    /// Shows all projects.
    pub fn back(self: &Rc<Self>) -> Done {
        let desk = Rc::clone(self);
        self.stay.show(Rc::new(move || {
            if desk.list.roots.borrow().is_empty() {
                folders::first_page(&desk)
            } else {
                desk.page()
            }
        }))
    }

    /// Goes on with the folders that are picked now.
    pub async fn changed(self: &Rc<Self>) -> Done {
        let added = self.list.pick_up().await?;
        self.back()?;
        self.list.look_through(&added, &self.teller).await
    }

    async fn look_again(&self) -> Done {
        // The page can be used while it is filled for the first time.
        if self.is_looking.replace(true) {
            return Ok(());
        }
        let roots = self.list.roots.borrow().clone();
        let done = self.list.look_through(&roots, &self.teller).await;
        self.is_looking.set(false);
        done
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let desk = self;
        let roots = desk.list.roots.borrow();
        let rows: Vec<Row> = roots.iter().flat_map(rows_of).collect();
        let mut blocks: Vec<Block> = Vec::new();
        blocks.extend(about_work(&rows));
        blocks.extend(about_git(&rows, desk.list.has_git.get()));
        if !rows.is_empty() {
            let shown: Vec<Row> = rows
                .into_iter()
                .filter(|row| desk.need.get().is_of(&row.project) && is_called(row, &desk.name.borrow()))
                .collect();
            blocks.push(ui::columns(vec![vec![desk.name_field()], vec![desk.need_field()]]));
            blocks.push(if shown.is_empty() {
                ui::text(say!("None of your projects is like this."))
            } else {
                desk.table(shown, roots.len() > 1)
            });
        } else if roots.iter().all(|root| root.is_known()) {
            blocks.push(ui::text(say!("There are no projects in these folders.")));
        }
        let shows_folders = does!([desk] || { folders::show(&desk).await });
        let looks = does!([desk] || { desk.look_again().await });
        let frees = does!([desk] || { desk.free_up(None) });
        blocks.push(ui::button(say!("Folders…"), shows_folders).into());
        blocks.push(ui::button(say!("Look again"), looks).icon("refresh-cw").into());
        blocks.push(ui::button(say!("Free up space…"), frees).icon("recycle").into());
        ui::page(say!("Projects"), blocks)
    }

    fn name_field(self: &Rc<Self>) -> Block {
        let desk = self;
        let input = ui::input(say!("Name"), self.name.borrow().as_str()).id("name");
        let changes = does!(
            [desk] | name | {
                *desk.name.borrow_mut() = name;
                Ok(())
            }
        );
        input.on_text(changes).into()
    }

    fn need_field(self: &Rc<Self>) -> Block {
        let desk = self;
        let needs = [
            (Need::All, say!("All")),
            (Need::Changes, say!("Not committed")),
            (Need::Commits, say!("Not pushed")),
            (Need::Server, say!("No server")),
        ];
        let choice = ui::choices(say!("Show"), &self.need.get(), needs).id("need");
        let changes = does!(
            [desk] | need | {
                desk.need.set(need);
                Ok(())
            }
        );
        choice.on_change(changes).into()
    }

    fn table(self: &Rc<Self>, rows: Vec<Row>, is_grouped: bool) -> Block {
        let desk = self;
        let count = |row: &Row, of: fn(&State) -> u64| count_of(row.project.state().map_or(0, of));
        let table = ui::table(rows)
            .column(say!("Project"), |row| row.name().to_owned())
            .column(say!("Kind"), |row| row.project.kinds.join(", "))
            .column(say!("Branch"), branch_of)
            .column(say!("Changes"), |row| count(row, |state| state.changes))
            .column_if_any(say!("Stashes"), |row| count(row, |state| state.stashes))
            .column(say!("To push"), |row| match row.project.state() {
                Some(state) if !state.has_server => Cell::chip(say!("no server")).tone("bad"),
                _ => count(row, |state| state.to_push),
            })
            .column_if_any(say!("To pull"), |row| count(row, |state| state.to_pull))
            .column_of("date", say!("Last worked on"), |row| {
                Some(row.project.worked).filter(|worked| *worked != 0.0)
            })
            .column_of("size", say!("Can be freed"), |row| {
                row.project.space.filter(|space| *space != 0.0)
            })
            .on_open(does!([desk] | row: Row | { desk.stay.open(&row.project.path).await }))
            .entry(
                say!("Free up space…"),
                Some("recycle"),
                |row| row.project.space.is_some_and(|space| space != 0.0),
                does!([desk] | row: Row | { desk.free_up(Some(row.project.path)) }),
            )
            .stands(|row| Some(Stands::folder(&row.project.path)));
        if is_grouped {
            table.group(|row| row.root.folder.path.clone()).into()
        } else {
            table.into()
        }
    }

    /// Shows what can go of all projects, or of the one at the path `only`.
    fn free_up(self: &Rc<Self>, only: Option<String>) -> Done {
        let desk = Rc::clone(self);
        let before = space::Before {
            desk: Rc::clone(self),
            is_for_one: only.is_some(),
        };
        space::show(&self.stay, move || desk.list.space_in(only.as_deref()), Some(before))
    }
}

/// What people most want to know: whether there is anything that could be lost with this PC.
fn about_work(rows: &[Row]) -> Option<Block> {
    let needs = [Need::Changes, Need::Commits, Need::Server];
    let has_work = |row: &&Row| needs.iter().any(|need| need.is_of(&row.project));
    let count = rows.iter().filter(has_work).count();
    (count > 0).then(|| {
        ui::text(say!(
            "{n} of {all} projects have work that isn't on a server yet.",
            n = count,
            all = rows.len()
        ))
    })
}

/// Why less is known than there could be.
fn about_git(rows: &[Row], has_git: bool) -> Option<Block> {
    if !has_git {
        let why = say!("Git isn't on this PC, so nothing is known of commits. Get it from git-scm.com");
        return Some(ui::note_in(why, "warn"));
    }
    let why = || say!("Git can't read some of these projects. “git status” in their folders says why");
    let is_any = rows.iter().any(|row| is_unreadable(&row.project));
    is_any.then(|| ui::note_in(why(), "warn"))
}

/// Whether Git can't read a project, or a part of it.
fn is_unreadable(project: &Project) -> bool {
    project.git == Some(Git::Unreadable) || project.state().is_some_and(|state| state.is_partial)
}

/// The projects of a folder, those first that somebody worked on last.
fn rows_of(root: &Rc<Root>) -> Vec<Row> {
    let row = |project: &Project| Row {
        root: Rc::clone(root),
        project: project.clone(),
    };
    let mut rows: Vec<Row> = root.projects.borrow().iter().map(row).collect();
    rows.sort_by(|one, other| other.project.worked.total_cmp(&one.project.worked));
    rows
}

/// Whether each word of a `name` stands somewhere in the project's own, or in those of the folders around it.
fn is_called(row: &Row, name: &str) -> bool {
    let own = row.name().to_lowercase();
    name.to_lowercase().split(is_space).all(|word| own.contains(word))
}

fn branch_of(row: &Row) -> Cell {
    let project = &row.project;
    if is_unreadable(project) {
        return Cell::chip(say!("Git can't read it")).tone("warn");
    }
    match &project.git {
        None => Cell::default(),
        Some(Git::Says(State {
            branch: Some(branch), ..
        })) => branch.into(),
        Some(Git::Says(_) | Git::Unreadable) => Cell::chip(say!("no branch")).tone("warn"),
        Some(Git::None) => Cell::chip(say!("not in Git")).tone("bad"),
    }
}

/// How many there are of something. Where there are none, nothing stands, so that the others are seen.
fn count_of(count: u64) -> Cell {
    Some(count).filter(|count| *count > 0).map(number_of).into()
}
