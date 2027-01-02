//! The page of a folder on a server, with all that can be done there.

use super::deletion::deletion;
use super::desk::Desk;
use super::download::download;
use super::folder::{Folder, Row, Uses, contents_of, way_to};
use super::link::link;
use super::look::look;
use super::naming::{new_folder, new_name};
use crate::remote::Entry;
use crate::server::Kind;
use glint_plugin::does;
use glint_plugin::page::{Block, Leaf, ListOf, View, ui};
use glint_plugin::say;
use std::rc::Rc;

/// The page of a `folder`.
#[must_use]
pub fn browse(desk: &Rc<Desk>, folder: Rc<Folder>) -> View {
    let desk = Rc::clone(desk);
    Rc::new(move || view(&desk, &folder))
}

/// What is ticked, as a button finds it. The page with that can be from before the last tick.
fn ticked_in(folder: &Folder) -> Vec<Entry> {
    folder.ticked().iter().map(|row| (*row.entry).clone()).collect()
}

/// What an entry in the menu of one is for: all that are ticked when that is one of them, or else it alone.
fn these(folder: &Folder, one: &Row) -> Vec<Entry> {
    let ticked = folder.ticked();
    if ticked.iter().any(|row| Rc::ptr_eq(&row.entry, &one.entry)) {
        ticked.iter().map(|row| (*row.entry).clone()).collect()
    } else {
        vec![(*one.entry).clone()]
    }
}

fn view(desk: &Rc<Desk>, folder: &Rc<Folder>) -> Leaf {
    // Nobody can open a file by SFTP with nothing but its address.
    let has_links = folder.server.access.kind() != Kind::Sftp;
    let (ticked, can_change) = (ticked_in(folder), folder.can_change());
    let (has_any, one) = match ticked.as_slice() {
        [] => (false, None),
        [one] => (true, Some(one)),
        _ => (true, None),
    };
    let loads = does!(
        [desk, folder] || {
            match ticked_in(&folder) {
                some if some.is_empty() => Ok(()),
                some => download(&desk, &folder, some).await,
            }
        }
    );
    let makes = does!(
        [desk, folder] || {
            desk.turn_to(new_folder(&desk, &folder));
            Ok(())
        }
    );
    let renames = does!(
        [desk, folder] || {
            if let [one] = ticked_in(&folder).as_slice() {
                desk.turn_to(new_name(&desk, &folder, one));
            }
            Ok(())
        }
    );
    let deletes = does!(
        [desk, folder] || {
            match ticked_in(&folder) {
                some if some.is_empty() => Ok(()),
                some => deletion(&desk, &folder, some).await,
            }
        }
    );
    let links = does!(
        [desk, folder] || {
            match ticked_in(&folder).as_slice() {
                [one] if !one.is_folder => link(&desk, &folder, one).await,
                _ => Ok(()),
            }
        }
    );
    let open_file = {
        let (desk, folder) = (Rc::clone(desk), Rc::clone(folder));
        Rc::new(move |file: Rc<Entry>| {
            let (desk, folder) = (Rc::clone(&desk), Rc::clone(&folder));
            Box::pin(async move { look(&desk, &folder, &file).await }) as _
        })
    };
    let uses = Uses {
        open_file,
        menu: Box::new({
            let (desk, folder) = (Rc::clone(desk), Rc::clone(folder));
            move |table| menu(table, &desk, &folder, has_links)
        }),
    };
    let link_button = has_links.then(|| {
        ui::button(say!("Copy a link…"), links)
            .off(one.is_none_or(|one| one.is_folder))
            .icon("link")
    });
    ui::page(
        folder.server.name.clone(),
        vec![
            Block::Many(folder.seen.borrow().said.clone()),
            way_to(desk, folder),
            contents_of(desk, folder, Some(uses)),
            ui::button(say!("Download…"), loads)
                .off(!has_any)
                .icon("download")
                .into(),
            ui::button(say!("New folder…"), makes)
                .off(!can_change)
                .icon("folder-plus")
                .into(),
            ui::button(say!("Rename…"), renames)
                .off(one.is_none() || !can_change)
                .icon("pencil")
                .into(),
            ui::button(say!("Delete…"), deletes)
                .off(!has_any || !can_change)
                .icon("trash")
                .into(),
            link_button.map_or(Block::Nothing, Into::into),
            desk.home_button(),
        ],
    )
}

/// What the menu of each has beside "Open".
fn menu(table: ListOf<Row>, desk: &Rc<Desk>, folder: &Rc<Folder>, has_links: bool) -> ListOf<Row> {
    let can_change = folder.can_change();
    table
        .entry(
            say!("Download…"),
            Some("download"),
            |_| true,
            does!(
                [desk, folder] | one: Row | {
                    let some = these(&folder, &one);
                    download(&desk, &folder, some).await
                }
            ),
        )
        .entry(
            say!("Rename…"),
            Some("pencil"),
            |_| can_change,
            does!(
                [desk, folder] | one: Row | {
                    desk.turn_to(new_name(&desk, &folder, &one.entry));
                    Ok(())
                }
            ),
        )
        .entry(
            say!("Copy a link…"),
            Some("link"),
            |row| has_links && !row.entry.is_folder,
            does!([desk, folder] | one: Row | { link(&desk, &folder, &one.entry).await }),
        )
        .entry(
            say!("Delete…"),
            Some("trash"),
            |_| can_change,
            does!(
                [desk, folder] | one: Row | {
                    let some = these(&folder, &one);
                    deletion(&desk, &folder, some).await
                }
            ),
        )
        .danger()
}
