//! The page of one program: what is known of it, and what can be done with it.

use super::alike::{Row, source_of};
use super::desk::Desk;
use crate::about::About;
use crate::work::{installing, removing, updating};
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, Cell, Leaf, ui};
use glint_plugin::{does, say};
use std::cell::Cell as Held;
use std::rc::Rc;

/// Shows what winget or Scoop say of a program.
pub async fn look(desk: &Rc<Desk>, program: &Row) -> Done {
    say_whom_it_asks(desk, program).await?;
    let about = program.about().await?;
    let (shows, program) = (Rc::clone(desk), Rc::clone(program));
    desk.turn_to(move || page(&shows, &program, &about));
    Ok(())
}

/// Shows what goes when a program is removed, before it does.
pub async fn confirm_removal(desk: &Rc<Desk>, program: &Row) -> Done {
    say_whom_it_asks(desk, program).await?;
    let folder = match program.about().await {
        Ok(about) => about.folder,
        // Without the internet winget says nothing of a program, but still removes it.
        Err(wrong) => wrong.for_person().map(|_| String::new())?,
    };
    turn_to_removal(desk, program, folder);
    Ok(())
}

async fn say_whom_it_asks(desk: &Desk, program: &Row) -> Done {
    let asks = say!(
        "Asking {manager} about “{name}”",
        manager = program.manager.title(),
        name = &program.name
    );
    desk.progress(&asks).await
}

/// A text that is known, and nothing for one that isn't.
fn known(text: &str) -> Cell {
    Some(text).filter(|text| !text.is_empty()).into()
}

fn page(desk: &Rc<Desk>, program: &Row, about: &About) -> Leaf {
    let here = desk.stock.here(program);
    let lines = about.description.split('\n').filter(|line| !line.is_empty());
    let mut blocks: Vec<Block> = lines.map(|line| ui::text(ui::put(line))).collect();
    let version = here.as_ref().map(|here| here.version.as_str()).unwrap_or_default();
    let mut facts = vec![
        (say!("From"), source_of(program).into()),
        (say!("On this PC"), known(version)),
    ];
    facts.extend(about.facts.iter().map(|(name, value)| (name.clone(), value.into())));
    facts.push((say!("Folder"), known(&about.folder)));
    blocks.push(ui::facts(facts));
    if !about.links.is_empty() {
        let address = |(name, address): &(String, String)| format!("[{name}](<{address}>)");
        let all: Vec<String> = about.links.iter().map(address).collect();
        blocks.push(ui::text(all.join(" · ")));
    }
    if !about.notes.is_empty() {
        blocks.push(ui::code(&about.notes, ""));
    }
    if !about.news.is_empty() {
        blocks.push(ui::text(format!("## {}", say!("What is new"))));
        // Its lines are as they are. In Markdown they would run into one another.
        blocks.push(ui::text(about.news.replace('\n', "  \n")));
    }
    blocks.push(desk.back_button(false));
    let Some(here) = here else {
        let installs = does!(
            [desk, program] || {
                desk.start(vec![installing(&program)]);
                Ok(())
            }
        );
        blocks.push(ui::button(say!("Install"), installs).main().icon("download").into());
        return ui::page(program.name.clone(), blocks);
    };
    let folder = about.folder.clone();
    let removes = does!(
        [desk, here, folder] || {
            turn_to_removal(&desk, &here, folder);
            Ok(())
        }
    );
    blocks.push(ui::button(say!("Remove…"), removes).icon("trash").into());
    if here.newer.is_some() {
        blocks.push(skip_button(desk, &here));
        let updates = does!(
            [desk, here] || {
                desk.start(updating(&[here]));
                Ok(())
            }
        );
        blocks.push(ui::button(say!("Update"), updates).main().icon("download").into());
    }
    ui::page(program.name.clone(), blocks)
}

fn skip_button(desk: &Rc<Desk>, program: &Row) -> Block {
    let label = if desk.is_skipped(program) {
        say!("Don't skip it any more")
    } else {
        say!("Skip this one")
    };
    let skips = does!(
        [desk, program] || {
            desk.skip(&program).await?;
            desk.go_back();
            Ok(())
        }
    );
    ui::button(label, skips).into()
}

/// Shows what there is to say of the removal of what is in `folder`, and the button that does it.
fn turn_to_removal(desk: &Rc<Desk>, program: &Row, folder: String) {
    let purges = Rc::new(Held::new(false));
    let (shows, program) = (Rc::clone(desk), Rc::clone(program));
    desk.turn_to(move || removal_of(&shows, &program, &folder, &purges));
}

fn removal_of(desk: &Rc<Desk>, program: &Row, folder: &str, purges: &Rc<Held<bool>>) -> Leaf {
    // Windows keeps the data of such apps itself, and takes it away with them.
    let is_app = program.source == "msstore" || program.id.starts_with("MSIX\\");
    let is_scoop = program.manager == crate::program::Manager::Scoop;
    let facts = vec![
        (say!("From"), source_of(program).into()),
        (say!("On this PC"), known(&program.version)),
        (say!("Folder"), known(folder)),
    ];
    let mut blocks = vec![ui::facts(facts)];
    if is_scoop {
        blocks.push(ui::text(say!(
            "Scoop deletes the program's folder. Its settings stay, for the next time you install it."
        )));
        let switch = ui::switch(say!("Remove its settings, too"), purges.get());
        blocks.push(
            switch
                .on_switch(does!(
                    [purges] | is_on | {
                        purges.set(is_on);
                        Ok(())
                    }
                ))
                .into(),
        );
    } else if is_app {
        blocks.push(ui::text(say!(
            "Windows removes it with all that it has saved for itself."
        )));
    } else {
        blocks.push(ui::text(say!(
            "Its own uninstaller does this, and can ask you something. What it saved often stays."
        )));
    }
    let removes = does!(
        [desk, program, purges] || {
            desk.start(vec![removing(&program, purges.get())]);
            Ok(())
        }
    );
    blocks.push(desk.back_button(false));
    blocks.push(ui::button(say!("Remove"), removes).danger().icon("trash").into());
    ui::page(say!("Remove “{name}”", name = &program.name), blocks)
}
