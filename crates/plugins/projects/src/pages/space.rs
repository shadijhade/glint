//! The page "Free up space": what the tools of projects make again, and what of it goes to the Recycle Bin.

use super::overview::Desk;
use crate::paths::from;
use crate::projects::outermost;
use crate::repository::is_git_there;
use crate::scan::{Found, scan};
use crate::space::{Folder, Known, Space, Spare, measure, size_of};
use crate::turns::in_turns;
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, Filled, Leaf, Pick, Stands, View, ui};
use glint_plugin::plan::{Step, plan};
use glint_plugin::serve::Stay;
use glint_plugin::{does, format, js, say};
use std::cell::{Cell as Held, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// Where the page was opened from, when that isn't a menu.
pub struct Before {
    /// What that place has.
    pub desk: Rc<Desk>,
    /// Whether it was opened for one project, so that all of it is meant.
    pub is_for_one: bool,
}

/// How many projects are named in a note.
const MOST_NAMED: usize = 3;

/// Shows what can go of the folders that the command is for.
pub async fn free_up(stay: Stay) -> Done<Option<View>> {
    let has_git = is_git_there().await?;
    let mut left: Vec<Found> = Vec::new();
    for root in outermost(stay.items.clone()) {
        let root = Rc::new(root);
        let seen = async |files: usize| {
            let far = say!("{folder}: {n} files so far", folder = &root.name, n = files);
            stay.progress(None, Some(&far)).await
        };
        let all = scan(&root, seen).await?;
        left.extend(all.into_iter().filter(|found| !found.builds.is_empty()));
    }
    let space = RefCell::new(Space::default());
    in_turns(
        &left,
        async |found| {
            let own = measure(found, has_git).await?;
            space.borrow_mut().add(own);
            Ok(())
        },
        async |count, found| {
            let far = (nearest_f64(count), nearest_f64(left.len()));
            stay.progress(Some(far), Some(from(&found.root.path, &found.path)))
                .await
        },
    )
    .await?;
    let known = Known {
        space: space.into_inner(),
        is_all: true,
        has_git,
    };
    show(&stay, move || known.clone(), None)?;
    Ok(None)
}

/// What the page knows by itself.
struct Page {
    before: Option<Before>,
    /// How many bytes have gone.
    gone: Held<f64>,
    /// What the person ticked, or took the tick from. Each is held here, so that no other one ever gets its address.
    chosen: RefCell<HashMap<*const Spare, (Rc<Spare>, bool)>>,
}

/// Shows what can go of all that is `known`.
pub fn show(stay: &Stay, known: impl Fn() -> Known + 'static, before: Option<Before>) -> Done {
    let page = Rc::new(Page {
        before,
        gone: Held::new(0.0),
        chosen: RefCell::default(),
    });
    stay.show(Rc::new(move || page.view(known())))
}

impl Page {
    fn is_for_one(&self) -> bool {
        self.before.as_ref().is_some_and(|before| before.is_for_one)
    }

    fn is_ticked(&self, spare: &Rc<Spare>) -> bool {
        let chosen = self.chosen.borrow();
        let own = chosen.get(&Rc::as_ptr(spare));
        own.map_or_else(|| self.is_for_one() || spare.is_old, |(_, is_ticked)| *is_ticked)
    }

    fn view(self: &Rc<Self>, known: Known) -> Leaf {
        let Known { space, is_all, has_git } = known;
        let mut spares = space.spares;
        spares.retain(|spare| !spare.folders.borrow().is_empty());
        let ticked: Vec<Rc<Spare>> = spares.iter().filter(|spare| self.is_ticked(spare)).cloned().collect();
        let (gone, is_none) = (self.gone.get(), spares.is_empty());
        let mut blocks: Vec<Block> = Vec::new();
        if gone > 0.0 {
            let told = say!(
                "{size} is in the Recycle Bin. It is free once you empty that",
                size = format::size(gone)
            );
            blocks.push(ui::note_in(told, "good"));
        }
        blocks.extend(about_unsure(&space.unsure, has_git));
        // A table with the same id drops the tick of a row that has changed, unless others are to be ticked now. After some of
        // the folders have gone, that is every row which still has some.
        let id = format!("gone {}", js::text(gone));
        let mut rows = spares;
        rows.sort_by(|one, other| other.size().total_cmp(&one.size()));
        let rows = Rc::new(rows);
        if !is_none {
            blocks.push(ui::text(say!(
                "Builds, packages and caches, which the tools of a project make again when they need them."
            )));
            if !self.is_for_one() {
                blocks.push(ui::text(say!(
                    "At first, those are ticked that nobody has touched for a month."
                )));
            }
            blocks.push(self.table(&id, &rows));
        } else if is_all {
            blocks.push(ui::text(say!(
                "There is nothing here that the tools of a project could make again."
            )));
        }
        if let Some(Before { desk, .. }) = &self.before {
            let back = does!([desk] || { desk.back() });
            blocks.push(ui::button(say!("Back"), back).icon("arrow-left").keys("Escape").into());
        }
        if !is_none {
            let page = self;
            let recycles = does!(
                [page, rows, id] | filled: Filled | {
                    let ticked = filled.rows(&id).iter().filter_map(|row| rows.get(*row).cloned());
                    page.recycle(ticked.collect()).await
                }
            );
            let button = ui::button_with(freeing(&ticked), recycles).main().icon("recycle");
            blocks.push(button.off(ticked.is_empty()).into());
        }
        ui::page(say!("Free up space"), blocks)
    }

    fn table(self: &Rc<Self>, id: &str, rows: &Rc<Vec<Rc<Spare>>>) -> Block {
        let page = self;
        // The same name can be in two folders.
        let first = rows.first().map(|spare| &spare.root.path);
        let is_one = rows.iter().all(|spare| Some(&spare.root.path) == first);
        let changes = does!(
            [page, rows] | now: Vec<Rc<Spare>> | {
                let now: HashSet<*const Spare> = now.iter().map(Rc::as_ptr).collect();
                let chosen = rows.iter().map(|spare| {
                    let at = Rc::as_ptr(spare);
                    (at, (Rc::clone(spare), now.contains(&at)))
                });
                page.chosen.borrow_mut().extend(chosen);
                Ok(())
            }
        );
        ui::table(rows.to_vec())
            .id(id)
            .column(say!("Project"), |spare: &Rc<Spare>| {
                let name = if is_one {
                    from(&spare.root.path, &spare.path)
                } else {
                    &spare.path
                };
                name.to_owned()
            })
            .column(say!("Folders"), |spare| names_in(spare))
            .column(say!("Made by"), |spare| spare.by)
            .column_of("date", say!("Last changed"), |spare| spare.changed)
            .column_of("size", say!("Size"), |spare| spare.size())
            .pick(Pick::Many)
            .picked(|spare| page.is_ticked(spare))
            .on_change(changes)
            .stands(|spare| Some(Stands::folder(&spare.path)))
            .into()
    }

    /// Has the folders of these go to the Recycle Bin once the person agrees.
    async fn recycle(&self, ticked: Vec<Rc<Spare>>) -> Done {
        let mut each: Vec<(Rc<Spare>, Folder)> = Vec::new();
        for spare in &ticked {
            let folders = spare.folders.borrow();
            each.extend(folders.iter().map(|folder| (Rc::clone(spare), folder.clone())));
        }
        let steps: Vec<Step> = each
            .iter()
            .map(|(_, folder)| Step::Recycle(folder.item.path.clone()))
            .collect();
        let done = plan(&freeing(&ticked), &steps).await?;
        let mut gone = Vec::new();
        for (spare, folder) in done.into_iter().filter_map(|number| each.get(number)) {
            let mut left = spare.folders.borrow_mut();
            left.retain(|other| other.item.path != folder.item.path);
            self.gone.set(self.gone.get() + folder.size);
            gone.push((spare.path.clone(), folder.size));
        }
        match &self.before {
            Some(before) => before.desk.list.take_off(&gone).await,
            None => Ok(()),
        }
    }
}

/// What it is called to have these in the Recycle Bin.
fn freeing(spares: &[Rc<Spare>]) -> String {
    say!("Move {size} to the Recycle Bin", size = format::size(size_of(spares)))
}

/// What the folders are called, each name once.
fn names_in(spare: &Spare) -> String {
    let folders = spare.folders.borrow();
    let mut names: Vec<&str> = folders.iter().map(|folder| folder.item.name.as_str()).collect();
    names.sort_by(|one, other| js::order(one, other));
    names.dedup();
    names.join(", ")
}

/// Why something is missing on the page, if it is.
fn about_unsure(unsure: &[String], has_git: bool) -> Option<Block> {
    if unsure.is_empty() {
        return None;
    }
    if !has_git {
        let why = say!("Git isn't on this PC. Only Git can tell what to keep of a repository, so those are left out");
        return Some(ui::note_in(why, "warn"));
    }
    // On a disk from another PC, Git trusts none of them.
    let more = (unsure.len() > MOST_NAMED).then_some("…");
    let named = unsure.iter().take(MOST_NAMED).map(String::as_str);
    let paths: Vec<&str> = named.chain(more).collect();
    let why = say!(
        "Git can't read these projects, so they are left out. “git status” there says why: {paths}",
        paths = paths.join(", ")
    );
    Some(ui::note_in(why, "warn"))
}
