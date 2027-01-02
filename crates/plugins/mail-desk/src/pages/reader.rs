//! What is open on a page: a message, a contact or an event, and what was opened from there, each of them with a way back.

use glint_plugin::files::Item;
use glint_plugin::page::{Block, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, say};
use std::cell::RefCell;
use std::rc::Rc;

/// Something that fills the page.
pub struct Sheet {
    /// What it is called.
    pub title: String,
    /// What is on it, as it is now.
    pub content: Box<dyn Fn() -> Vec<Block>>,
}

impl Sheet {
    /// One whose content stays as it is.
    #[must_use]
    pub fn still(title: String, content: Vec<Block>) -> Self {
        Self {
            title,
            content: Box::new(move || content.clone()),
        }
    }
}

/// What a sheet can do on its page.
#[derive(Clone)]
pub struct Around {
    /// The file that everything is from. What is saved goes beside it.
    pub item: Rc<Item>,
    /// The page.
    pub stay: Stay,
    /// What is open on it, the last one on top.
    sheets: Rc<RefCell<Vec<Rc<Sheet>>>>,
    /// Where the first sheet leads back to, if there is anything.
    leave: Option<Rc<dyn Fn()>>,
}

impl Around {
    /// A page for what is in the `item`. Its first sheet leads back where `leave` does.
    #[must_use]
    pub fn new(item: Rc<Item>, stay: Stay, leave: Option<Rc<dyn Fn()>>) -> Self {
        Self {
            item,
            stay,
            sheets: Rc::default(),
            leave,
        }
    }

    /// Shows something else in place of the sheet, until the person goes back.
    pub fn put(&self, sheet: Sheet) {
        self.sheets.borrow_mut().push(Rc::new(sheet));
    }

    /// The last one that was put there: what it is called, and what is on it.
    #[must_use]
    pub fn top(&self) -> (String, Vec<Block>) {
        let (sheet, count) = {
            let sheets = self.sheets.borrow();
            (sheets.last().cloned(), sheets.len())
        };
        let Some(sheet) = sheet else {
            return (String::new(), Vec::new());
        };
        let back = |press: Rc<dyn Fn()>| {
            let back = ui::button(
                say!("Back"),
                does!(
                    [press] || {
                        press();
                        Ok(())
                    }
                ),
            );
            back.icon("arrow-left").keys("Escape").into()
        };
        let sheets = Rc::clone(&self.sheets);
        let go_back: Option<Rc<dyn Fn()>> = if count > 1 {
            Some(Rc::new(move || {
                sheets.borrow_mut().pop();
            }))
        } else {
            self.leave.clone()
        };
        let mut blocks: Vec<Block> = go_back.map(back).into_iter().collect();
        blocks.extend((sheet.content)());
        (sheet.title.clone(), blocks)
    }
}
