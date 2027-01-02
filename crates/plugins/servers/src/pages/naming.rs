//! The page on which something on a server gets a name.

use super::desk::Desk;
use super::folder::{Folder, refresh};
use crate::reasons::{Came, Wrong, taken};
use crate::remote::{Entry, Hears};
use glint_plugin::does;
use glint_plugin::fault::Done;
use glint_plugin::letters::trimmed;
use glint_plugin::page::{Leaf, ui};
use glint_plugin::say;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// What gets a name.
struct Naming {
    desk: Rc<Desk>,
    folder: Rc<Folder>,
    /// What has another name so far. A new folder has none.
    entry: Option<Entry>,
    typed: RefCell<String>,
}

/// The page for a new folder in this one.
pub fn new_folder(desk: &Rc<Desk>, folder: &Rc<Folder>) -> impl Fn() -> Leaf + 'static + use<> {
    naming(desk, folder, None)
}

/// The page for another name of what is in this folder.
pub fn new_name(desk: &Rc<Desk>, folder: &Rc<Folder>, entry: &Entry) -> impl Fn() -> Leaf + 'static + use<> {
    naming(desk, folder, Some(entry.clone()))
}

fn naming(desk: &Rc<Desk>, folder: &Rc<Folder>, entry: Option<Entry>) -> impl Fn() -> Leaf + 'static + use<> {
    let naming = Rc::new(Naming {
        desk: Rc::clone(desk),
        folder: Rc::clone(folder),
        typed: RefCell::new(entry.as_ref().map(|entry| entry.name.clone()).unwrap_or_default()),
        entry,
    });
    move || naming.view()
}

impl Naming {
    fn view(self: &Rc<Self>) -> Leaf {
        let naming = Rc::clone(self);
        let (title, label) = match &self.entry {
            Some(entry) => (say!("Rename “{name}”", name = &entry.name), say!("Rename")),
            None => (
                say!("New folder in “{folder}”", folder = self.folder.name()),
                say!("Make it"),
            ),
        };
        let name = ui::input(say!("Name"), self.typed.borrow().clone()).on_text(does!(
            [naming] | text | {
                *naming.typed.borrow_mut() = text;
                Ok(())
            }
        ));
        ui::page(
            title,
            vec![
                name.into(),
                ui::button(label, does!([naming] || { naming.does().await }))
                    .main()
                    .into(),
                self.desk.cancel(),
            ],
        )
    }

    async fn does(&self) -> Done {
        let typed = self.typed.borrow().clone();
        let old = self.entry.as_ref().map_or("", |entry| &entry.name);
        // With the name that it has already, nothing is to be done. A server would refuse that.
        if !old.is_empty() && (typed == old || trimmed(&typed) == old) {
            self.desk.go_back();
            return Ok(());
        }
        let name = self.checked(trimmed(&typed), old)?.to_owned();
        let remote = self.desk.connections.to(&self.folder.server).await?;
        if let Some(entry) = &self.entry {
            let (done, progress) = (Rc::new(Cell::new(0.0)), self.desk.progress());
            let moved: Hears = Rc::new(move |count| {
                done.set(done.get() + count);
                let far = say!("{n} files so far", n = done.get());
                let progress = progress.clone();
                Box::pin(async move { Ok(progress.words(&far).await?) })
            });
            remote.rename(entry, &name, &moved).await?;
        } else {
            let path = remote.child_of(&self.folder.path(), &name, true);
            remote.make_folder(&path).await?;
        }
        self.desk.go_back();
        Ok(refresh(&self.desk, &self.folder).await?)
    }

    /// The name, if it can be one beside those of the others. What is named is called `old` so far.
    fn checked<'a>(&self, name: &'a str, old: &str) -> Came<&'a str> {
        let seen = self.folder.seen.borrow();
        let mut others = seen.entries.iter().filter(|other| other.name != old);
        let why = if name.is_empty() {
            say!("Fill in a name")
        } else if name.contains('/') {
            say!("A name can't have a “/” in it")
        } else if name == "." || name == ".." {
            say!("A name can't be only dots")
        } else if others.any(|other| other.name == name) {
            taken()
        } else {
            return Ok(name);
        };
        Err(Wrong::said(why))
    }
}
