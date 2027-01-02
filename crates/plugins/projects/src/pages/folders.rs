//! The page of the folders that the plugin looks for projects in.

use super::overview::Desk;
use crate::paths::is_in;
use crate::projects::List;
use glint_plugin::fault::Done;
use glint_plugin::files::{Item, forget_folder, pick_folder, picked_folders};
use glint_plugin::page::{Block, Leaf, Pick, Stands, ui};
use glint_plugin::{does, say};
use std::cell::RefCell;
use std::rc::Rc;

/// Shows the folders that are picked.
pub async fn show(desk: &Rc<Desk>) -> Done {
    let all = picked_folders().await?;
    let (shown, ticked) = (Rc::clone(desk), Rc::default());
    desk.stay.show(Rc::new(move || page(&shown, &all, &ticked)))
}

fn page(desk: &Rc<Desk>, all: &[Item], ticked: &Rc<RefCell<Vec<Item>>>) -> Leaf {
    let label = say!("Remove from the list");
    let is_ticked = |folder: &Item| ticked.borrow().iter().any(|other| other.path == folder.path);
    let table = ui::table(all.to_vec())
        .column(say!("Folder"), |folder: &Item| folder.path.clone())
        .column(say!("Projects"), |folder| {
            glint_num::nearest_f64(count_in(&desk.list, &folder.path))
        })
        .pick(Pick::Many)
        .picked(is_ticked)
        .on_change(does!(
            [ticked] | now: Vec<Item> | {
                *ticked.borrow_mut() = now;
                Ok(())
            }
        ))
        .entry(
            label.clone(),
            None,
            |_| true,
            does!(
                [desk, ticked] | folder: Item | {
                    // One that isn't ticked is meant by itself.
                    let ticked = ticked.borrow().clone();
                    let is_ticked = ticked.iter().any(|other| other.path == folder.path);
                    take_away(&desk, if is_ticked { ticked } else { vec![folder] }).await
                }
            ),
        )
        .stands(|folder| Some(Stands::of(folder)));
    let removes = does!(
        [desk, ticked] || {
            let ticked = ticked.borrow().clone();
            take_away(&desk, ticked).await
        }
    );
    let back = does!([desk] || { desk.back() });
    ui::page(
        say!("Folders with projects"),
        vec![
            table.into(),
            ui::button(say!("Back"), back).icon("arrow-left").keys("Escape").into(),
            ui::button(label, removes).off(ticked.borrow().is_empty()).into(),
            add_button(desk),
        ],
    )
}

async fn take_away(desk: &Rc<Desk>, folders: Vec<Item>) -> Done {
    for folder in folders {
        forget_folder(&folder.path).await?;
    }
    desk.changed().await
}

/// What stands on the page as long as no folder was picked.
#[must_use]
pub fn first_page(desk: &Rc<Desk>) -> Leaf {
    ui::page(
        say!("Projects"),
        vec![
            ui::text(say!(
                "In which folders are your projects? All that is below them is found: each Git repository, and each folder with a file such as package.json, Cargo.toml or App.csproj."
            )),
            add_button(desk),
        ],
    )
}

fn add_button(desk: &Rc<Desk>) -> Block {
    let adds = does!(
        [desk] || {
            match pick_folder(&say!("Pick a folder with projects in it")).await? {
                Some(_) => desk.changed().await,
                None => Ok(()),
            }
        }
    );
    ui::button(say!("Add a folder…"), adds)
        .main()
        .icon("folder-plus")
        .into()
}

fn count_in(list: &List, folder: &str) -> usize {
    let roots = list.roots.borrow();
    let each = roots.iter().map(|root| {
        let projects = root.projects.borrow();
        let is_there = |path: &str| path == folder || is_in(path, folder);
        projects.iter().filter(|project| is_there(&project.path)).count()
    });
    each.sum()
}
