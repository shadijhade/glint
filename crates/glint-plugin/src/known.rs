//! What is known of files for the columns of a list. Glint asks for each column of each file by itself, and with [`Known`] a
//! file is looked at once for all of them.

use super::files::Item;
use super::now::{self, Together};
use super::run::Shared;
use std::cell::RefCell;
use std::collections::HashMap;

/// What is known of the files of one list, by their paths.
struct Sheet<T> {
    of: Together,
    files: HashMap<String, Shared<T>>,
}

/// What is known of the files of each list that Glint asks for now. It is forgotten with the list's last question: by the next
/// one a file can have changed.
pub struct Known<T>(RefCell<Vec<Sheet<T>>>);

impl<T> Default for Known<T> {
    fn default() -> Self {
        Self(RefCell::default())
    }
}

impl<T: Clone + 'static> Known<T> {
    /// What `look` finds out about a file. It looks only the first time that the file's list asks.
    pub async fn of<F>(&self, item: &Item, look: impl FnOnce(Item) -> F) -> T
    where
        F: Future<Output = T> + 'static,
    {
        let Some(of) = now::together() else {
            return look(item.clone()).await;
        };
        self.seen_for(of, item, look).await
    }

    fn seen_for<L, F>(&self, of: Together, item: &Item, look: L) -> impl Future<Output = T> + use<T, L, F>
    where
        L: FnOnce(Item) -> F,
        F: Future<Output = T> + 'static,
    {
        let mut sheets = self.0.borrow_mut();
        sheets.retain(|sheet| sheet.of.goes_on());
        let number = sheets.iter().position(|sheet| sheet.of == of).unwrap_or_else(|| {
            let files = HashMap::new();
            sheets.push(Sheet { of, files });
            sheets.len() - 1
        });
        let files = &mut sheets[number].files;
        let file = files
            .entry(item.path.clone())
            .or_insert_with(|| Shared::begin(look(item.clone())));
        file.seen()
    }
}
