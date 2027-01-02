//! The command that sends files and folders to a server: to which one, and into which folder there.

use super::desk::Desk;
use super::folder::{Folder, contents_of, way_to};
use super::list::List;
use super::naming::new_folder;
use super::transfer::{Transfer, transfer};
use crate::transfer::upload::{Uploads, WhenTaken, uploads};
use crate::transfer::work::files_in;
use glint_plugin::does;
use glint_plugin::fault::Done;
use glint_plugin::page::{Leaf, View, ui};
use glint_plugin::say;
use glint_plugin::serve::Stay;
use std::cell::Cell;
use std::rc::Rc;

/// "Send to a server…".
///
/// # Errors
///
/// When Glint can't say which servers there are.
pub async fn send(stay: Stay) -> Done<Option<View>> {
    let desk = Desk::of(stay);
    List::begin(&desk, say!("Send to a server"), target).await?;
    Ok(desk.view())
}

/// The page of a folder on the server that the files could go into.
fn target(desk: &Rc<Desk>, folder: Rc<Folder>) -> View {
    let (desk, when_taken) = (Rc::clone(desk), Rc::new(Cell::new(WhenTaken::default())));
    Rc::new(move || view(&desk, &folder, &when_taken))
}

fn view(desk: &Rc<Desk>, folder: &Rc<Folder>, when_taken: &Rc<Cell<WhenTaken>>) -> Leaf {
    let what = match desk.stay.items.as_slice() {
        [one] => say!("“{name}” goes into the folder that is open here.", name = &one.name),
        items => say!("{n} items go into the folder that is open here.", n = items.len()),
    };
    let choices = vec![
        (WhenTaken::Both, say!("Keep both")),
        (WhenTaken::Replace, say!("Replace")),
        (WhenTaken::Skip, say!("Skip")),
    ];
    let choice = ui::choices(say!("When a name is taken"), &when_taken.get(), choices).on_change(does!(
        [when_taken] | chosen | {
            when_taken.set(chosen);
            Ok(())
        }
    ));
    let sends = does!([desk, folder, when_taken] || { sends(&desk, &folder, when_taken.get()).await });
    let makes = does!(
        [desk, folder] || {
            desk.turn_to(new_folder(&desk, &folder));
            Ok(())
        }
    );
    let is_off = !folder.can_change();
    ui::page(
        say!("Send to “{name}”", name = &folder.server.name),
        vec![
            ui::text(ui::put(&what)),
            way_to(desk, folder),
            contents_of(desk, folder, None),
            choice.into(),
            ui::button(say!("Send here"), sends)
                .main()
                .off(is_off)
                .icon("cloud-upload")
                .into(),
            ui::button(say!("New folder…"), makes)
                .off(is_off)
                .icon("folder-plus")
                .into(),
            desk.home_button(),
        ],
    )
}

async fn sends(desk: &Rc<Desk>, folder: &Rc<Folder>, when_taken: WhenTaken) -> Done {
    let server = folder.server.clone();
    let remote = desk.connections.to(&server).await?;
    let (items, path, progress) = (&desk.stay.items, folder.path(), desk.progress());
    let Uploads { jobs, skipped, .. } = uploads(&remote, items, &path, when_taken, &progress).await?;
    let (stay, name, count) = (desk.stay.clone(), server.name.clone(), files_in(&jobs));
    let after = move || {
        stay.notify(&say!("{n} files sent to “{server}”", n = count, server = &name));
        if skipped > 0 {
            stay.notify(&say!("{n} files were there already", n = skipped));
        }
        stay.close();
    };
    let whole = Transfer {
        server,
        jobs,
        after: Rc::new(after),
    };
    transfer(desk, Rc::new(whole)).await
}
