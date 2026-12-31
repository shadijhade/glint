//! How an agent gets into the studio that Glint doesn't start itself: what to put where, for each of the usual programs,
//! and who is here by now.

use super::session::Session;
use crate::does;
use crate::making::agent::programs::{PROGRAMS, Program};
use crate::pages::studio::{Side, Studio};
use crate::sdk::fault::Done;
use crate::sdk::page::{Block, ui};
use crate::sdk::talk::Going;
use crate::t;
use glint_model::i18n;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// What one does with the text that a program wants.
fn to_do(program: &Program) -> String {
    let file = program.file.unwrap_or_default();
    if program.language.is_none() {
        return t!("Type this once in a terminal");
    }
    if program.name.is_none() {
        return t!("Most programs that can use an MCP server take this in their settings");
    }
    if let Some(menu) = program.menu {
        return t!(
            "Choose {menu} there, and put this into the file that it shows",
            menu = menu
        );
    }
    if program.language == Some("toml") {
        return t!("Put this at the end of the file {file}", file = file);
    }
    t!("Put this into the file {file}", file = file)
}

/// The page of it.
struct Connect {
    studio: Studio,
    session: Rc<Session>,
    program: Cell<&'static Program>,
    /// The text that was copied last.
    copied: RefCell<String>,
}

/// What to put where for an agent that Glint doesn't start.
#[must_use]
pub fn connect(studio: &Studio) -> Rc<dyn Side> {
    Rc::new(Connect {
        studio: studio.clone(),
        session: studio.session(),
        program: Cell::new(&PROGRAMS[0]),
        copied: RefCell::default(),
    })
}

impl Connect {
    fn copies(self: &Rc<Self>, text: &str) -> Block {
        let (me, text) = (self, Rc::<str>::from(text));
        let is_copied = *self.copied.borrow() == *text;
        let (label, icon) = if is_copied {
            (t!("Copied"), "check")
        } else {
            (t!("Copy it"), "copy")
        };
        let copy = does!(
            [me, text] || {
                me.studio.given().copy(&text).await?;
                text.as_ref().clone_into(&mut me.copied.borrow_mut());
                Ok(())
            }
        );
        ui::button(label, copy).main().icon(icon).into()
    }
}

impl Side for Connect {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Box::pin(async move { self.session.open().await })
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let (me, session, program) = (&self, &self.session, self.program.get());
        let Some(way) = session.way.borrow().clone() else {
            return Vec::new();
        };
        let (here, text) = (session.here.borrow().clone(), program.write(&way));
        let at_work = session.talk().filter(|talk| talk.is_at_work.get());
        let programs = PROGRAMS.iter().map(|program| {
            let name = program.name.map_or_else(|| t!("Another program"), str::to_owned);
            (program.id.to_owned(), name)
        });
        vec![
            (!here.is_empty())
                .then(|| ui::note_in(t!("Connected: {names}", names = i18n::list(&here)), "good"))
                .into(),
            at_work
                .map(|talk| {
                    let watch = t!("Watch {agent}", agent = talk.name.as_str());
                    ui::button(watch, does!([me] || { me.studio.back().await })).icon("eye")
                })
                .into(),
            ui::choice(t!("The program with your agent"), program.id, programs.collect())
                .on_text(does!([me] |id: String| {
                    if let Some(program) = PROGRAMS.iter().find(|program| program.id == id) {
                        me.program.set(program);
                    }
                    Ok(())
                }))
                .into(),
            ui::plain(&to_do(program)),
            ui::code(&text, program.language.unwrap_or_default()),
            self.copies(&text),
            (program.language == Some("json"))
                .then(|| {
                    ui::text(t!(
                        "If the file has a list of servers already, add only the part “theme-studio” to it"
                    ))
                })
                .into(),
            ui::text(t!(
                "Then start the program again, and tell your agent there what Glint should look like"
            )),
            ui::text(t!(
                "It can change the look as long as the studio is open here, and you see each step"
            )),
        ]
    }
}
