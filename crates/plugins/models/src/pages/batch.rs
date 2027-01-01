//! Works on several files, one after another. One that fails doesn't stop the others, and is named at the end.

use super::says_within;
use crate::ordered::Ordered;
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::page::{Block, Cell as Value, ui};
use glint_plugin::say;
use glint_plugin::serve::Stay;
use glint_plugin::threads::Says;
use std::cell::{Cell, RefCell};
use std::future::Future;

/// What came of several files so far.
#[derive(Default)]
pub struct Outcome {
    of: Cell<usize>,
    done: Cell<usize>,
    /// What is wrong with those of which nothing came, by their paths.
    failures: RefCell<Ordered<String, (Item, String)>>,
}

impl Outcome {
    /// Calls `work` for each of the `items`. This says what came of them, also when the person stops it.
    pub async fn for_each<F>(&self, stay: &Stay, items: Vec<Item>, work: impl Fn(Item, Says) -> F) -> Done
    where
        F: Future<Output = Done>,
    {
        self.of.set(items.len());
        self.done.set(0);
        self.failures.take();
        let of = nearest_f64(items.len());
        for (number, item) in items.into_iter().enumerate() {
            let says = says_within(stay, nearest_f64(number), of, &item.name);
            says(0.0, 1.0).await?;
            match work(item.clone(), says).await {
                Ok(()) => self.done.set(self.done.get() + 1),
                Err(fault) if fault.is_for_person() => {
                    let failure = (item.clone(), fault.to_string());
                    self.failures.borrow_mut().insert(item.path, failure);
                }
                Err(fault) => return Err(fault),
            }
        }
        Ok(())
    }

    /// What is wrong with an item, if something is.
    #[must_use]
    pub fn failure(&self, item: &Item) -> Option<String> {
        self.failures.borrow().get(&item.path).map(|(_, why)| why.clone())
    }

    /// How many failed.
    #[must_use]
    pub fn failed(&self) -> usize {
        self.failures.borrow().len()
    }

    /// What is shown of files that were to be written, as long as not all of them are.
    #[must_use]
    pub fn shown(&self) -> Block {
        let (of, done) = (self.of.get(), self.done.get());
        if done == of {
            return Block::Nothing;
        }
        let failures: Vec<(Item, String)> = self
            .failures
            .borrow()
            .iter()
            .map(|(_, failure)| failure.clone())
            .collect();
        let text = say!("{done} of {n} files are written", done = done, n = of);
        let note = ui::note_in(text, if failures.is_empty() { "info" } else { "warn" });
        let table = (!failures.is_empty()).then(|| {
            ui::table(failures)
                .column(say!("File"), |(item, _)| Value::from(item))
                .column(say!("What is wrong"), |(_, why)| Value::from(why))
        });
        vec![note, table.into()].into()
    }

    /// Closes the page when all files are written.
    pub fn close_when_all_are_written(&self, stay: &Stay) {
        if self.failed() == 0 {
            stay.notify(&say!("{n} files are written", n = self.done.get()));
            stay.close();
        }
    }
}
