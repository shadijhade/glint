//! Downloads files and folders from a server.

use super::desk::Desk;
use super::folder::Folder;
use super::transfer::{Transfer, transfer};
use crate::remote::Entry;
use crate::transfer::download::downloads;
use crate::transfer::work::files_in;
use glint_plugin::does;
use glint_plugin::fault::Done;
use glint_plugin::files::pick_folder;
use glint_plugin::page::ui;
use glint_plugin::say;
use std::rc::Rc;

/// Brings files and folders into a folder on this PC that the person picks.
pub async fn download(desk: &Rc<Desk>, folder: &Rc<Folder>, chosen: Vec<Entry>) -> Done {
    let Some(to) = pick_folder(&say!("Download to")).await? else {
        return Ok(());
    };
    let server = folder.server.clone();
    let remote = desk.connections.to(&server).await?;
    let jobs = downloads(&remote, &chosen, &to, &desk.progress()).await?;
    let (count, folder, stay) = (files_in(&jobs), Rc::clone(folder), desk.stay.clone());
    let after = move || {
        let path = to.path.clone();
        folder.seen.borrow_mut().said = vec![
            ui::note_in(
                say!("{n} files are in “{folder}”", n = count, folder = &to.name),
                "good",
            ),
            ui::button(
                say!("Open the folder"),
                does!([stay, path] || { stay.open(&path).await }),
            )
            .icon("folder-open")
            .into(),
        ];
    };
    let whole = Transfer {
        server,
        jobs,
        after: Rc::new(after),
    };
    transfer(desk, Rc::new(whole)).await
}
