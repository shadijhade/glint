//! Does what there is to do for a transfer, and shows what is left of it when it ends early.

use super::desk::Desk;
use crate::reasons::Came;
use crate::server::Server;
use crate::transfer::work::{Job, work};
use glint_plugin::does;
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, Leaf, ui};
use glint_plugin::say;
use std::rc::Rc;

/// Files that go to a server or come from there.
pub struct Transfer {
    /// The server.
    pub server: Server,
    /// What there is to do.
    pub jobs: Vec<Job>,
    /// What comes when all is done.
    pub after: Rc<dyn Fn()>,
}

/// Does all jobs. When some are left, because they failed or the person stopped it, a page says so and can go on.
///
/// # Errors
///
/// When the server is gone, or the person has stopped it.
pub async fn transfer(desk: &Rc<Desk>, whole: Rc<Transfer>) -> Done {
    let does = async {
        let remote = desk.connections.to(&whole.server).await?;
        work(&whole.jobs, &remote, &desk.progress()).await
    };
    let end: Came = does.await;
    if whole.jobs.iter().all(Job::is_done) {
        end?;
        (whole.after)();
        return Ok(());
    }
    desk.turn_to(rest(desk, whole));
    Ok(end?)
}

/// What failed, and why.
#[derive(Clone)]
struct Failed {
    name: String,
    trouble: String,
}

fn rest(desk: &Rc<Desk>, whole: Rc<Transfer>) -> impl Fn() -> Leaf + 'static + use<> {
    let desk = Rc::clone(desk);
    let files = whole.jobs.iter().filter(|job| !job.is_folder);
    let (count, done) = (files.clone().count(), files.filter(|job| job.is_done()).count());
    let failed = whole.jobs.iter().filter_map(|job| {
        let trouble = job.end.borrow().trouble.clone().filter(|trouble| !trouble.is_empty())?;
        Some(Failed {
            name: job.name.clone(),
            trouble,
        })
    });
    let failed: Vec<Failed> = failed.collect();
    move || {
        let tries = does!(
            [desk, whole] || {
                desk.go_back();
                transfer(&desk, whole).await
            }
        );
        let troubles = if failed.is_empty() {
            Block::Nothing
        } else {
            ui::table(failed.clone())
                .column(say!("Name"), |failed| failed.name.clone())
                .column(say!("What is wrong"), |failed| failed.trouble.clone())
                .into()
        };
        ui::page(
            say!("Not all is there yet"),
            vec![
                ui::text(say!("Files that are done: {n} of {all}.", n = done, all = count)),
                troubles,
                ui::button(say!("Try the rest again"), tries).main().into(),
                desk.back_button(),
            ],
        )
    }
}
