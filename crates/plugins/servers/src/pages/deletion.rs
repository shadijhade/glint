//! The page that says what is deleted on a server, before it is.

use super::desk::Desk;
use super::folder::{Folder, refresh};
use crate::parallel::{Each, in_parallel};
use crate::reasons::{Came, Wrong};
use crate::remote::{Entry, Remote};
use crate::transfer::tree::{Found, tree_of};
use crate::transfer::work::Progress;
use glint_num::nearest_f64;
use glint_plugin::does;
use glint_plugin::fault::Done;
use glint_plugin::page::{Cell as Shown, ui};
use glint_plugin::say;
use std::cell::Cell;
use std::rc::Rc;

/// How many files are deleted at once.
const AT_ONCE: usize = 8;

/// Finds out what goes with the `chosen` files and folders, and asks whether that is meant.
pub async fn deletion(desk: &Rc<Desk>, folder: &Rc<Folder>, chosen: Vec<Entry>) -> Done {
    let remote = desk.connections.to(&folder.server).await?;
    let all: Rc<[Found]> = tree_of(&remote, chosen.clone(), &desk.progress()).await?.into();
    let folders = all.iter().filter(|found| found.entry.is_opened()).count();
    let size: f64 = all.iter().filter_map(|found| found.entry.size).sum();
    // Not each server says the sizes of files. A link that leads nowhere never has one.
    let is_known = all
        .iter()
        .all(|Found { entry, .. }| entry.is_folder || entry.is_link || entry.size.is_some());
    let (shows, folder) = (Rc::clone(desk), Rc::clone(folder));
    desk.turn_to(move || {
        let desk = Rc::clone(&shows);
        let deletes = does!(
            [desk, folder, all] || {
                let remote = desk.connections.to(&folder.server).await?;
                desk.go_back();
                let chosen = all
                    .iter()
                    .filter(|found| !remote.removes_whole() || found.parent.is_none());
                let end = remove(&remote, &chosen.collect::<Vec<_>>(), &desk.progress()).await;
                // Also when one of them couldn't be deleted: the others are gone.
                refresh(&desk, &folder).await?;
                Ok(end?)
            }
        );
        ui::page(
            say!("Delete from “{name}”?", name = &folder.server.name),
            vec![
                ui::note_in(
                    say!("Most servers have no Recycle Bin. What is deleted there is gone"),
                    "warn",
                ),
                ui::facts(vec![
                    (say!("Files"), Shown::from(nearest_f64(all.len() - folders))),
                    (say!("Folders"), Shown::from(nearest_f64(folders))),
                    (
                        say!("Size"),
                        if is_known { Shown::size(size) } else { Shown::default() },
                    ),
                ]),
                ui::table(chosen.clone())
                    .column(say!("Name"), |entry| entry.name.clone())
                    .into(),
                ui::button(say!("Delete for good"), deletes)
                    .danger()
                    .icon("trash")
                    .into(),
                desk.cancel(),
            ],
        )
    });
    Ok(())
}

/// Removes the files, and then the folders from the deepest on. It ends at the first that can't be removed.
async fn remove(remote: &Remote, all: &[&Found], progress: &Progress) -> Came {
    let done = Cell::new(0);
    let remove_one = async |Found { entry, name, .. }: &Found| {
        if let Err(wrong) = remote.remove(entry).await {
            return Err(Wrong::said(say!(
                "“{name}”: {reason}",
                name = name,
                reason = wrong.reason()?
            )));
        }
        done.set(done.get() + 1);
        Ok(progress
            .far(nearest_f64(done.get()), nearest_f64(all.len()), name)
            .await?)
    };
    let files = all.iter().filter(|found| !found.entry.is_opened());
    in_parallel(Each(files), AT_ONCE, |found| remove_one(found)).await?;
    for found in all.iter().rev().filter(|found| found.entry.is_opened()) {
        remove_one(found).await?;
    }
    Ok(())
}
