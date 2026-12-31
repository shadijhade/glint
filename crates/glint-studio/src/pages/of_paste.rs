//! Something that the person has copied, or a file of it: a theme for any program that Glint knows, or colors in a text.

use super::of_picture::{Begins, Colored, from_colors, on_both_sides, takes_pictures};
use super::of_theme::{Choice, side_for, windows};
use super::studio::{Side, Studio};
use super::work::{How, name_of};
use crate::does;
use crate::making::letters::trimmed;
use crate::making::pasted::colors_in;
use crate::making::schemes::scheme_in;
use crate::making::theme::Theme;
use crate::sdk::fault::{Done, Fault};
use crate::sdk::files::{self, Item};
use crate::sdk::looks;
use crate::sdk::page::{Block, ui};
use crate::sdk::talk::Going;
use crate::t;
use serde_json::Value as Json;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// What the names of the files end in that a theme is read from.
const THEMES: [&str; 8] = ["json", "yaml", "yml", "toml", "conf", "itermcolors", "css", "gpl"];

/// Has the page take the file of a theme that is dropped on it.
#[must_use]
pub fn takes_themes(studio: &Studio) -> Block {
    let opens = does!([studio] |items: Vec<Json>| {
        let Some(item) = items.first().map(Item::read) else {
            return Ok(());
        };
        studio.over(item.name.clone(), of_paste(&studio, Some(item))).await
    });
    ui::dropped(t!("Begin with this theme"), opens).types(&THEMES).into()
}

/// The page of what is pasted.
struct OfPaste {
    studio: Studio,
    /// The file that it begins with.
    file: RefCell<Option<Item>>,
    text: RefCell<String>,
    /// What was found, or nothing where there is no theme and no color.
    found: RefCell<Option<Rc<dyn Side>>>,
    /// The looks from the colors that were found last.
    colored: RefCell<Option<Rc<Colored>>>,
}

/// The page of what is pasted, or of a file. The window has it as soon as there is something in it.
#[must_use]
pub fn of_paste(studio: &Studio, file: Option<Item>) -> Rc<dyn Side> {
    Rc::new(OfPaste {
        studio: studio.clone(),
        file: RefCell::new(file),
        text: RefCell::default(),
        found: RefCell::default(),
        colored: RefCell::default(),
    })
}

/// The theme that a text is, or nothing if it can't be read as one.
async fn theme_in(text: &str, name: &str) -> Option<Theme> {
    let name = if name.is_empty() { t!("Pasted") } else { name.to_owned() };
    let bare = trimmed(text);
    let bare = bare.strip_suffix(',').unwrap_or(bare);
    if let Ok(theme) = looks::read(bare, Some(&name)).await {
        return Some(theme);
    }
    let scheme = scheme_in(text, &name)?;
    looks::read(&scheme, Some(&name)).await.ok()
}

impl OfPaste {
    async fn opens_found(&self) -> Done {
        let found = self.found.borrow().clone();
        match found {
            Some(found) => found.opens().await,
            None => Ok(()),
        }
    }

    async fn reads(&self, pasted: &str, name: &str) -> Done {
        let theme = theme_in(pasted, name).await;
        let colors = colors_in(pasted);
        let found: Option<Rc<dyn Side>> = if let Some(theme) = theme {
            Some(of_found(&self.studio, &theme))
        } else if colors.is_empty() {
            None
        } else {
            let begins = Begins {
                joins: Some("typed"),
                way: self.colored.borrow().as_ref().and_then(|colored| colored.way()),
                ..Begins::default()
            };
            let colored = from_colors(&self.studio, name, colors, begins);
            *self.colored.borrow_mut() = Some(Rc::clone(&colored));
            Some(colored)
        };
        *self.found.borrow_mut() = found;
        self.opens_found().await
    }

    async fn reads_file(&self, item: Item) -> Done {
        self.text.borrow_mut().clear();
        self.reads(&item.text().await?, item.stem()).await?;
        if self.found.borrow().is_none() {
            return Err(Fault::Said(t!("There is no theme in it")));
        }
        Ok(())
    }

    async fn picks(&self) -> Done {
        match files::pick(&t!("A theme"), &THEMES).await? {
            Some(item) => self.reads_file(item).await,
            None => Ok(()),
        }
    }
}

impl Side for OfPaste {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Box::pin(async move {
            let file = self.file.take();
            match file {
                Some(item) => self.reads_file(item).await,
                None => self.opens_found().await,
            }
        })
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let (me, text) = (&self, self.text.borrow().clone());
        let found = self.found.borrow().clone();
        let last = match found {
            Some(found) => found.blocks().into(),
            None if trimmed(&text).is_empty() => Block::Nothing,
            None => ui::text(t!("There is no theme and no color in it")),
        };
        let picks = ui::button(t!("Open a file…"), does!([me] || { me.picks().await })).icon("folder-open");
        vec![
            takes_themes(&self.studio),
            takes_pictures(&self.studio),
            ui::input(t!("Colors or a theme"), text)
                .id("text")
                .more("lines", 5)
                .more(
                    "placeholder",
                    t!("#264653 #2a9d8f, the web address of a palette, a theme for VS Code…"),
                )
                .on_text(does!([me] |typed: String| {
                    me.text.borrow_mut().clone_from(&typed);
                    me.reads(&typed, "").await
                }))
                .into(),
            // In a column it stays where it is, also while nothing comes after it.
            ui::columns(vec![vec![picks.into()]]),
            last,
        ]
    }
}

/// The page of a theme that was read.
struct OfFound {
    studio: Studio,
    choices: [Choice; 2],
    is_dark: bool,
    is_new: Cell<bool>,
}

fn of_found(studio: &Studio, theme: &Theme) -> Rc<dyn Side> {
    let light = Choice::new(on_both_sides(theme), false, name_of(theme));
    Rc::new(OfFound {
        is_dark: side_for(theme, studio.work()),
        choices: [light.clone(), light.on(true)],
        studio: studio.clone(),
        is_new: Cell::new(true),
    })
}

impl Side for OfFound {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Box::pin(async move {
            if self.is_new.get() {
                let [Choice { theme, title, .. }, _] = &self.choices;
                let work = self.studio.work();
                work.change(title.clone(), |_| (**theme).clone(), How::on(self.is_dark))
                    .await?;
            }
            self.is_new.set(false);
            Ok(())
        })
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        vec![windows(self.studio.work(), "found", self.choices.to_vec()).into()]
    }
}

#[cfg(test)]
mod tests;
