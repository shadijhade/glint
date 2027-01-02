//! What there is to do for a download.

use super::tree::{Found, tree_of};
use super::work::{Job, Progress};
use crate::names::windows_name;
use crate::parallel::Once;
use crate::reasons::Came;
use crate::remote::{Entry, More, Remote};
use glint_num::nearest_f64;
use glint_plugin::files::{Item, Place, Writes};
use glint_plugin::talk::Going;
use std::rc::Rc;

/// The folders on this PC that the files go into.
struct Folders {
    found: Vec<Found>,
    /// Where all goes.
    to: Item,
    /// Those that are made, once something goes into them, by the numbers of what was found.
    made: Vec<Once<Item>>,
}

impl Folders {
    async fn place_of(self: &Rc<Self>, number: usize) -> Came<Place> {
        let Found { entry, parent, .. } = &self.found[number];
        let name = windows_name(&entry.name);
        Ok(match parent {
            Some(parent) => Rc::clone(self).make(*parent).await?.inside(&name),
            None => self.to.inside(&name),
        })
    }

    fn make(self: Rc<Self>, number: usize) -> Going<Came<Item>> {
        Box::pin(async move {
            let make = || async { Ok(self.place_of(number).await?.make_folder().await?) };
            self.made[number].get(make).await
        })
    }
}

/// What brings the `chosen` files and folders into the folder `to`. Nothing is written yet.
pub async fn downloads(remote: &Remote, chosen: &[Entry], to: &Item, progress: &Progress) -> Came<Vec<Job>> {
    // Somebody who chooses a link wants what it leads to.
    let themselves = chosen.iter().map(|entry| Entry {
        is_link: false,
        ..entry.clone()
    });
    let found = tree_of(remote, themselves.collect(), progress).await?;
    let folders = Rc::new(Folders {
        made: found.iter().map(|_| Once::default()).collect(),
        found,
        to: to.clone(),
    });
    let jobs = folders
        .found
        .iter()
        .enumerate()
        .map(|(number, Found { entry, name, .. })| {
            let (name, folders) = (name.clone(), Rc::clone(&folders));
            if entry.is_opened() {
                return Job::folder(name, move |_| {
                    let folders = Rc::clone(&folders);
                    async move { folders.make(number).await.map(|_| ()) }
                });
            }
            if entry.is_folder {
                return Job::link(name);
            }
            Job::new(name, entry.size, move |remote, sent| {
                let folders = Rc::clone(&folders);
                async move {
                    let place = folders.place_of(number).await?;
                    let mut writing = place.begin(Writes::default()).await?;
                    remote
                        .read(&folders.found[number].entry, None, async |part: &[u8]| {
                            writing.add(part).await?;
                            sent(nearest_f64(part.len())).await?;
                            Ok(More::Wanted)
                        })
                        .await?;
                    writing.finish().await?;
                    Ok(())
                }
            })
        });
    Ok(jobs.collect())
}
