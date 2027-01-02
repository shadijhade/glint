//! The address of a file on a server, for somebody else.

use super::desk::Desk;
use super::folder::Folder;
use crate::remote::Entry;
use crate::server::{Kind, Server};
use glint_plugin::does;
use glint_plugin::fault::Done;
use glint_plugin::page::ui;
use glint_plugin::say;
use std::cell::Cell;
use std::rc::Rc;

const HOUR: u32 = 60 * 60;

/// Copies the address of a file, or first asks how long it is to hold when anybody can open it.
pub async fn link(desk: &Rc<Desk>, folder: &Rc<Folder>, file: &Entry) -> Done {
    let server = folder.server.clone();
    if server.access.kind() == Kind::WebDav {
        copy(desk, &server, file, 0).await?;
        desk.stay
            .notify(&say!("The link is copied. Whoever opens it has to sign in"));
        return Ok(());
    }
    let seconds = Rc::new(Cell::new(24 * HOUR));
    let (shows, file) = (Rc::clone(desk), file.clone());
    desk.turn_to(move || {
        let desk = Rc::clone(&shows);
        let times = vec![
            (HOUR, say!("1 hour")),
            (24 * HOUR, say!("1 day")),
            (7 * 24 * HOUR, say!("7 days")),
        ];
        let holds = ui::choices(say!("It holds for"), &seconds.get(), times).on_change(does!(
            [seconds] | chosen: u32 | {
                seconds.set(chosen);
                Ok(())
            }
        ));
        let copies = does!(
            [desk, server, file, seconds] || {
                copy(&desk, &server, &file, seconds.get()).await?;
                desk.go_back();
                desk.stay.notify(&say!("The link is copied"));
                Ok(())
            }
        );
        ui::page(
            say!("A link to “{name}”", name = &file.name),
            vec![
                ui::text(say!(
                    "Whoever has it can download the file without a key, until the time is over."
                )),
                holds.into(),
                ui::button(say!("Copy"), copies).main().icon("copy").into(),
                desk.cancel(),
            ],
        )
    });
    Ok(())
}

async fn copy(desk: &Rc<Desk>, server: &Server, file: &Entry, seconds: u32) -> Done {
    let remote = desk.connections.to(server).await?;
    match remote.link_to(file, f64::from(seconds)) {
        Some(address) => desk.stay.copy(&address?).await,
        None => Ok(()),
    }
}
