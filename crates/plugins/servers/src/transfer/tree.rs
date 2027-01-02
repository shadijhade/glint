//! All that is in folders on a server, however deep.

use super::work::Progress;
use crate::parallel::{Each, in_parallel};
use crate::reasons::Came;
use crate::remote::{Entry, Remote};
use glint_plugin::say;
use std::cell::RefCell;
use std::rc::Rc;

/// How many folders are looked into at once.
const AT_ONCE: usize = 4;

/// Something that was found on a server.
#[derive(Debug, Clone)]
pub struct Found {
    /// What it is.
    pub entry: Entry,
    /// The number that the folder it was found in has among all. What the person chose has none.
    pub parent: Option<usize>,
    /// Its name with those of the folders: `photos/2026/cat.jpg`.
    pub name: String,
}

/// The `chosen` files and folders with all that is below them. Each folder comes before what is in it.
pub async fn tree_of(remote: &Remote, chosen: Vec<Entry>, progress: &Progress) -> Came<Vec<Found>> {
    let found = chosen.into_iter().map(|entry| Found {
        name: entry.name.clone(),
        entry,
        parent: None,
    });
    let mut all: Vec<Rc<Found>> = found.map(Rc::new).collect();
    let mut looked = 0;
    while looked < all.len() {
        let folders = all
            .iter()
            .enumerate()
            .skip(looked)
            .filter(|(_, found)| found.entry.is_opened());
        let folders: Vec<(usize, Rc<Found>)> = folders.map(|(number, found)| (number, Rc::clone(found))).collect();
        looked = all.len();
        let below = RefCell::new(Vec::new());
        in_parallel(Each(folders.into_iter()), AT_ONCE, |(number, folder)| {
            let below = &below;
            async move {
                remote
                    .list(&folder.entry.path, async |some| {
                        let found = some.into_iter().map(|entry| {
                            Rc::new(Found {
                                name: format!("{}/{}", folder.name, entry.name),
                                entry,
                                parent: Some(number),
                            })
                        });
                        below.borrow_mut().extend(found);
                        let count = looked + below.borrow().len();
                        let far = say!("{n} files and folders so far", n = count);
                        Ok(progress.words(&far).await?)
                    })
                    .await
            }
        })
        .await?;
        all.extend(below.into_inner());
    }
    Ok(all.into_iter().map(Rc::unwrap_or_clone).collect())
}
