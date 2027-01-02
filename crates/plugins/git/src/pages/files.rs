//! A table of the files that something changed, and below it what is different in one of them.

use crate::diff::{Comparison, show_differences};
use crate::repository::Repository;
use crate::status::{Shown, chip_of, path_of};
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, ListOf, Pick, ui};
use glint_plugin::{does, say};
use std::cell::RefCell;
use std::rc::Rc;

/// What says between which states of a file the differences are.
type Compares<F> = Box<dyn Fn(&F) -> Comparison>;

/// The table.
pub struct FileList<F> {
    repository: Repository,
    files: Vec<Rc<F>>,
    compare: Compares<F>,
    differences: RefCell<Block>,
    picked: RefCell<Option<Rc<F>>>,
}

impl<F: Shown + 'static> FileList<F> {
    /// A table of these files.
    pub fn of(repository: &Repository, files: Vec<Rc<F>>, compare: impl Fn(&F) -> Comparison + 'static) -> Rc<Self> {
        Rc::new(Self {
            repository: repository.clone(),
            files,
            compare: Box::new(compare),
            differences: RefCell::new(Block::Nothing),
            picked: RefCell::new(None),
        })
    }

    /// The file whose differences are shown.
    #[must_use]
    pub fn picked(&self) -> Option<Rc<F>> {
        self.picked.borrow().clone()
    }

    /// Shows what is different in another file.
    pub async fn pick(&self, file: Option<Rc<F>>) -> Done {
        let differences = match &file {
            Some(file) => show_differences(&self.repository, &(self.compare)(file)).await?,
            None => Block::Nothing,
        };
        self.differences.replace(differences);
        self.picked.replace(file);
        Ok(())
    }

    /// As a page has it. `more` says what else there is to the files.
    pub fn show(self: &Rc<Self>, more: impl FnOnce(ListOf<Rc<F>>) -> ListOf<Rc<F>>) -> Block {
        let list = Rc::clone(self);
        let table = ui::table(self.files.clone())
            .column(say!("File"), |file| path_of(&**file))
            .column(say!("Change"), |file| chip_of(&**file));
        // Of what isn't in a commit yet, Git counts no lines.
        let table = if self.files.iter().any(|file| file.lines().is_some()) {
            table
                .column_of("number", say!("New lines"), |file| file.lines().map(|(added, _)| added))
                .column_of("number", say!("Old lines"), |file| {
                    file.lines().map(|(_, removed)| removed)
                })
        } else {
            table
        };
        let table = table
            .pick(Pick::One)
            .on_change(does!([list] | files: Vec<Rc<F>> | { list.pick(files.into_iter().next()).await }))
            .on_open(does!([list] | file | { list.pick(Some(file)).await }));
        let picked = self.picked();
        let table = match picked {
            Some(picked) => table.picked(move |file| Rc::ptr_eq(file, &picked)),
            None => table,
        };
        vec![more(table).into(), self.differences.borrow().clone()].into()
    }
}
