//! The files that are attached to a message, on its page: to open them, and to save them beside it.

use super::batch::{Failures, failures_on};
use super::reader::{Around, Sheet};
use crate::boxes::entries::What;
use crate::mail::files::{is_program, name_of, write};
use crate::mail::message::Attachment;
use glint_num::nearest_f64;
use glint_plugin::does;
use glint_plugin::fault::Done;
use glint_plugin::files::temporary_folder;
use glint_plugin::page::{Block, Cell, Pick, ui};
use glint_plugin::say;
use glint_plugin::talk::Going;
use std::cell::RefCell;
use std::rc::Rc;

/// Gives the page of a file in place of the message, if there is one for it here.
pub type SheetOf = Rc<dyn Fn(Rc<Attachment>) -> Going<Done<Option<Sheet>>>>;

/// The files of a message from a moment, as they stand on its page.
pub struct Files {
    all: Vec<Rc<Attachment>>,
    sent: Option<f64>,
    around: Around,
    sheet_of: SheetOf,
    picked: RefCell<Vec<Rc<Attachment>>>,
    failures: Failures,
}

impl Files {
    /// The `files` of a message that was `sent` then. What `sheet_of` has a page for is shown in place of the message, and all
    /// others are opened in the programs that Windows has for them.
    #[must_use]
    pub fn new(files: Vec<Attachment>, sent: Option<f64>, around: Around, sheet_of: SheetOf) -> Rc<Self> {
        let files: Vec<Rc<Attachment>> = files.into_iter().map(Rc::new).collect();
        let picked = files.iter().filter(|file| !is_program(file)).cloned().collect();
        Rc::new(Self {
            all: files,
            sent,
            around,
            sheet_of,
            picked: RefCell::new(picked),
            failures: Failures::default(),
        })
    }

    async fn open(&self, file: Rc<Attachment>) -> Done {
        if let Some(sheet) = (self.sheet_of)(Rc::clone(&file)).await? {
            self.around.put(sheet);
            return Ok(());
        }
        let folder = temporary_folder().await?;
        let (bytes, name) = (file.bytes().await?, name_of(&file));
        let item = write(&bytes, &name, async || Ok(folder.inside(&name)), self.sent).await?;
        self.around.stay.open(&item.path).await
    }

    async fn save(&self, some: Vec<Rc<Attachment>>) -> Done {
        self.failures.clear();
        let Around { item, stay, .. } = &self.around;
        let mut count = 0;
        for (done, file) in some.iter().enumerate() {
            let name = name_of(file);
            stay.progress(Some((nearest_f64(done), nearest_f64(some.len()))), Some(&name))
                .await?;
            let work = async { write(&file.bytes().await?, &name, async || item.beside(&name), self.sent).await };
            if self
                .failures
                .tried(What::Name(name.as_str().into()), work)
                .await?
                .is_some()
            {
                count += 1;
            }
        }
        if count > 0 {
            stay.notify(&say!(
                "{n} files are saved beside “{name}”",
                n = count,
                name = &item.name
            ));
        }
        Ok(())
    }

    /// The table of them.
    pub fn table(self: &Rc<Self>) -> Block {
        let this = self;
        // Glint neither opens nor writes a program for a plugin.
        let can_be_had = |file: &Rc<Attachment>| !is_program(file);
        let picked = self.picked.borrow();
        let table = ui::table(self.all.clone())
            .id("files")
            .column(say!("Attached"), |file| Cell::file(name_of(file)))
            .column_of("size", say!("Size"), |file| Some(file.size).filter(|size| *size != 0.0))
            .pick(Pick::Many)
            .picked(|file| picked.iter().any(|own| Rc::ptr_eq(own, file)))
            .on_change(does!([this] | now: Vec<Rc<Attachment>> | {
                *this.picked.borrow_mut() = now;
                Ok(())
            }))
            .on_open(does!([this] | file: Rc<Attachment> | { this.open(file).await }))
            .entry(
                say!("Open"),
                Some("external-link"),
                can_be_had,
                does!([this] | file: Rc<Attachment> | { this.open(file).await }),
            )
            .entry(
                say!("Save {n} files", n = 1),
                Some("save"),
                can_be_had,
                does!([this] | file: Rc<Attachment> | { this.save(vec![file]).await }),
            );
        vec![table.into(), failures_on(&[&self.failures])].into()
    }

    /// The button that saves those that are ticked.
    pub fn button(self: &Rc<Self>) -> Block {
        let (this, count) = (self, self.picked.borrow().len());
        let save = does!(
            [this] || {
                let picked = this.picked.borrow().clone();
                this.save(picked).await
            }
        );
        ui::button(say!("Save {n} files", n = count), save)
            .main()
            .off(count == 0)
            .into()
    }
}
