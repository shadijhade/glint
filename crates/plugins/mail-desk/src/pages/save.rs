//! "Save attachments…": all that is attached to the chosen messages as one list, and what is ticked in it as files.

use super::attached::{Attached, find_attached, save_attached};
use super::batch::{Failures, Folder, failures_on, place_of, show_while, tick};
use super::rows::{FEW, MOST_ROWS};
use crate::text::search::Finder;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::page::{Cell as Value, Leaf, Pick, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, say};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The files, and what the person wants to have of them.
struct Save {
    stay: Stay,
    files: RefCell<Vec<Rc<Attached>>>,
    picked: RefCell<Vec<Rc<Attached>>>,
    unread: Failures,
    unsaved: Failures,
    words: RefCell<String>,
    has_folders: Cell<bool>,
    /// The first of those that are found, and how many there are in all.
    shown: RefCell<(Vec<Rc<Attached>>, usize)>,
}

/// Shows that list.
pub async fn save(stay: Stay) -> Done<Option<View>> {
    let this = Rc::new(Save {
        stay: stay.clone(),
        files: RefCell::default(),
        picked: RefCell::default(),
        unread: Failures::default(),
        unsaved: Failures::default(),
        words: RefCell::default(),
        has_folders: Cell::default(),
        shown: RefCell::default(),
    });
    let (shown, refreshed) = (Rc::clone(&this), Rc::clone(&this));
    let view: View = Rc::new(move || shown.page());
    show_while(
        &stay,
        Rc::clone(&view),
        move || refreshed.refresh(),
        async |watch| {
            let add = |more: Vec<Rc<Attached>>| {
                // Most pictures in the text are logos and signatures, which hardly anybody wants to have as files.
                let wanted = more.iter().filter(|file| !file.is_in_text && !file.is_program).cloned();
                this.picked.borrow_mut().extend(wanted);
                this.files.borrow_mut().extend(more);
                watch.found()
            };
            find_attached(&stay.items, add, &this.unread, &stay).await
        },
    )
    .await?;
    if this.files.borrow().is_empty() && this.unread.is_empty() {
        return Err(Fault::said(say!("There is nothing attached to it")));
    }
    Ok(Some(view))
}

impl Save {
    fn refresh(&self) {
        let finder = Finder::of(&self.words.borrow());
        let files = self.files.borrow();
        let found = files.iter().filter(|file| {
            let summary = &file.entry.summary;
            finder.finds([file.name.as_str(), &summary.subject, &summary.from, &summary.address])
        });
        let mut found: Vec<Rc<Attached>> = found.cloned().collect();
        let total = found.len();
        found.truncate(MOST_ROWS);
        *self.shown.borrow_mut() = (found, total);
    }

    async fn save(&self) -> Done {
        self.unsaved.clear();
        let stay = &self.stay;
        let folder = Folder::at(place_of(&stay.items, &say!("Attachments"))?);
        let picked = self.picked.borrow().clone();
        let came = save_attached(&picked, &folder, self.has_folders.get(), &self.unsaved, stay).await?;
        if !came.saved.is_empty() {
            let folder = folder.get().await?;
            let said = say!(
                "{n} files are saved in “{folder}”",
                n = came.saved.len(),
                folder = &folder.name
            );
            stay.notify(&said);
            stay.reveal(&folder.path).await?;
        }
        if !came.twice.is_empty() {
            stay.notify(&say!("{n} copies of the same files are left out", n = came.twice.len()));
        }
        // Where something is wrong with others, those stay ticked.
        let done = |file: &Rc<Attached>| came.saved.iter().chain(&came.twice).any(|own| Rc::ptr_eq(own, file));
        self.picked.borrow_mut().retain(|file| !done(file));
        if self.unsaved.is_empty() {
            stay.close();
        }
        Ok(())
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let (this, files, shown) = (self, self.files.borrow(), self.shown.borrow());
        let search = (files.len() > FEW).then(|| {
            let words = ui::input(say!("Search"), self.words.borrow().as_str()).id("words");
            let words = words.more("placeholder", say!("Name of a file, subject or sender"));
            words.on_text(does!([this] | typed: String | {
                *this.words.borrow_mut() = typed;
                this.refresh();
                Ok(())
            }))
        });
        let count = self.picked.borrow().len();
        let ticked: std::collections::HashSet<*const Attached> = self.picked.borrow().iter().map(Rc::as_ptr).collect();
        let mut table = ui::table(shown.0.clone())
            .id("files")
            .column(say!("File"), |file| Value::file(file.name.as_str()))
            .column_of("size", say!("Size"), |file| Some(file.size).filter(|size| *size != 0.0));
        if files.iter().any(|file| file.is_in_text) {
            table = table.column(say!("Kind"), |file| {
                if file.is_in_text {
                    say!("In the text")
                } else {
                    say!("Attached")
                }
            });
        }
        let table = table
            .column(say!("Subject"), |file| Value::from(&*file.entry.summary.subject))
            .column(say!("From"), |file| Value::from(&*file.entry.summary.from))
            .column_of("date", say!("Sent"), |file| file.entry.summary.sent)
            .pick(Pick::Many)
            .picked(|file| ticked.contains(&Rc::as_ptr(file)))
            .on_change(does!([this] | now: Vec<Rc<Attached>> | {
                tick(&this.picked, &this.shown.borrow().0, now);
                Ok(())
            }))
            .total(shown.1);
        let are_of_many = files
            .first()
            .is_some_and(|first| files.iter().any(|file| !Rc::ptr_eq(&file.entry, &first.entry)));
        let folders = are_of_many.then(|| {
            let folders = ui::switch(say!("A folder for each message"), self.has_folders.get()).id("folders");
            folders.on_switch(does!([this] | is_on: bool | {
                this.has_folders.set(is_on);
                Ok(())
            }))
        });
        let button = ui::button(
            say!("Save {n} files", n = count),
            does!([this] || { this.save().await }),
        );
        ui::page(
            say!("Attachments"),
            vec![
                search.into(),
                table.into(),
                folders.into(),
                failures_on(&[&self.unread, &self.unsaved]),
                button.main().off(count == 0).into(),
            ],
        )
    }
}
