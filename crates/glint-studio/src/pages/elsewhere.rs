//! The colors of the look for other programs: what one looks like in them, and the file that it wants.

use super::put::put;
use super::said::{Said, Shown};
use super::studio::{Side, Studio};
use crate::does;
use crate::making::screens::screen_of;
use crate::making::take::{FORMS, Form};
use crate::sdk::page::{Block, ui};
use crate::sdk::picture::Picture;
use crate::sdk::serve::Stay;
use crate::sdk::words::say;
use crate::t;
use std::cell::Cell;
use std::rc::Rc;

/// Where each program has its file, by what the forms are called.
fn place_of(form: &str) -> String {
    match form {
        "terminal" => t!("Open the settings as a file, and paste it among the “schemes”"),
        "vscode" => t!("Put it into the “themes” folder of an extension of your own"),
        "css" => t!("Link it from your page, and write var(--window) for a color"),
        "base16" => t!("Hundreds of programs have a builder that reads it"),
        "alacritty" => t!("Name it under “import” in alacritty.toml"),
        "gimp" => t!("Put it into the “palettes” folder of the program"),
        "obsidian" => {
            t!("Put it into the “.obsidian/snippets” folder of your notes, and turn it on under Appearance")
        }
        _ => t!("Open it with a plugin that reads design tokens"),
    }
}

/// The page.
struct Elsewhere {
    given: Stay,
    said: Rc<Said>,
    form: Cell<&'static Form>,
}

/// The page for the look that `said` speaks of.
#[must_use]
pub fn elsewhere(studio: &Studio, said: &Rc<Said>) -> Rc<dyn Side> {
    let [first, ..] = &FORMS;
    Rc::new(Elsewhere {
        given: studio.given().clone(),
        said: Rc::clone(said),
        form: Cell::new(first),
    })
}

impl Side for Elsewhere {
    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let (me, form) = (&self, self.form.get());
        let Shown { is_dark, seen, other } = self.said.shown();
        let text = (form.write)(&self.said.theme(), &seen, is_dark, Some(&other));
        let screen = screen_of(form.id, &text, &seen).ok();
        let screen = screen.map(|screen| ui::picture(Picture::of_bytes(screen.into_bytes()), say(form.label)));
        let programs = FORMS.iter().map(|form| (form.id.to_owned(), say(form.label)));
        let saves = does!(
            [me, text] || {
                let after = format!(" {}", me.form.get().file);
                put(&me.given, &me.said.words().name, &after, async {
                    Ok(text.into_bytes())
                })
                .await
            }
        );
        vec![
            screen.into(),
            ui::choice(t!("Program"), form.id, programs.collect())
                .on_text(does!([me] |id: String| {
                    if let Some(form) = FORMS.iter().find(|form| form.id == id) {
                        me.form.set(form);
                    }
                    Ok(())
                }))
                .into(),
            ui::button(t!("Save the file"), saves).main().icon("file-down").into(),
            ui::button(t!("Copy it"), does!([me, text] || { me.given.copy(&text).await }))
                .icon("copy")
                .into(),
            ui::text(place_of(form.id)),
        ]
    }
}
