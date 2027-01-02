//! What the commands do with many files: go through them a few at a time, write them with their changes, and move them.

use super::says_nothing;
use crate::photo::Photo;
use crate::photo::edit::{Edit, cut, in_order};
use crate::photo::source::PART;
use glint_num::nearest_f64;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Item, Place, Writes};
use glint_plugin::page::{Block, Cell, ui};
use glint_plugin::plan::{Step, plan};
use glint_plugin::serve::Stay;
use glint_plugin::threads::{apart, here};
use glint_plugin::{run, say};
use std::cell::RefCell;
use std::pin::Pin;

/// The files for which something went wrong, and what that was.
#[derive(Default)]
pub struct Failures(RefCell<Vec<(Item, String)>>);

impl Failures {
    /// Forgets all of them.
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    /// For how many files something went wrong.
    #[must_use]
    pub fn count(&self) -> usize {
        self.0.borrow().len()
    }

    /// What went wrong with the first of them.
    #[must_use]
    pub fn first(&self) -> Option<String> {
        self.0.borrow().first().map(|(_, why)| why.clone())
    }

    /// Says for which files something went wrong. It is nothing when all went well.
    #[must_use]
    pub fn table(&self) -> Block {
        let count = self.count();
        if count == 0 {
            return Block::Nothing;
        }
        let table = ui::table(self.0.borrow().clone())
            .column(say!("File"), |(item, _): &(Item, String)| Cell::from(item))
            .column(say!("Why"), |(_, why)| why.clone())
            .id("failures");
        vec![
            ui::note_in(say!("{n} files could not be done", n = count), "bad"),
            table.into(),
        ]
        .into()
    }
}

/// How many files are looked after at once.
const AT_ONCE: usize = 8;

/// The most steps of a plan.
const MOST_STEPS: usize = 10_000;

/// Goes through the `items` a few at a time, and gives `took` the number of each and what `work` has made of it, which is done on
/// another thread. It says how far that is, and the person can stop it. What goes wrong with a file is kept in `failures`, and the
/// others go on.
pub async fn go_through<T: Send + 'static>(
    items: &[Item],
    stay: &Stay,
    failures: &Failures,
    work: impl Fn(&Item) -> Done<T> + Clone + Send + 'static,
    mut took: impl FnMut(usize, T),
) -> Done {
    let count = nearest_f64(items.len());
    for (number, some) in items.chunks(AT_ONCE).enumerate() {
        let done = number * AT_ONCE;
        let name = some.first().map(|item| item.name.as_str());
        stay.progress(Some((nearest_f64(done), count)), name).await?;
        let works = some.iter().map(|item| {
            let (item, work) = (item.clone(), work.clone());
            let works = async move { apart(&says_nothing(), move |_| work(&item)).await };
            Box::pin(works) as Pin<Box<dyn Future<Output = Done<T>>>>
        });
        let ends = run::all(works.collect()).await;
        // Those that are done are so, also when the person stops the others.
        let mut end = Ok(());
        for (at, (item, result)) in some.iter().zip(ends).enumerate() {
            match result {
                Ok(made) => took(done + at, made),
                Err(fault) if fault.is_for_person() => failures.0.borrow_mut().push((item.clone(), fault.to_string())),
                Err(fault) => end = end.and(Err(fault)),
            }
        }
        end?;
    }
    Ok(())
}

/// Where a photo is written.
pub enum Target {
    /// Beside the file, with this name.
    Beside(String),
    /// In the place of the file itself.
    Over,
}

/// Writes a photo with its `edits`. This is done on another thread.
pub fn write_edited(photo: &Photo, edits: Vec<Edit>, target: Target) -> Done<Item> {
    /// What is left between two changes is mostly short, and has been read already.
    const SHORT: u64 = 64 << 10;
    let (item, source, home) = (&photo.item, &photo.source, here()?);
    let is_over = matches!(target, Target::Over);
    let place = match target {
        Target::Beside(name) => item.beside(&name)?,
        Target::Over => Place {
            name: item.name.clone(),
            path: item.path.clone(),
        },
    };
    let writes = Writes {
        over: is_over,
        ..Writes::default()
    };
    let (mut writing, mut at) = (home.write(&place, writes), 0);
    for edit in in_order(edits).into_iter().chain([cut(source.size, 0)]) {
        let length = edit.at.saturating_sub(at);
        if length > SHORT {
            let mut parts = home.parts(item, at, length, PART);
            while let Some(part) = parts.next()? {
                writing.add(&part)?;
            }
        } else if length > 0 {
            writing.add(&source.read(at, length)?)?;
        }
        let mut from = 0;
        while from < edit.size() {
            writing.add(&edit.bytes(from, PART))?;
            from += PART;
        }
        at = edit.end();
    }
    // The page may have been open for long. The places of the edits are right only for the file as it was then.
    let now = home.item_at(&item.path)?;
    let about = |item: &Item| [item.size, item.modified].map(f64::to_bits);
    if now.is_none_or(|now| about(&now) != about(item)) {
        return Err(Fault::said(say!(
            "It has changed meanwhile. Choose the command once more"
        )));
    }
    writing.finish()
}

/// Has Glint do the `steps`, and gives how many it did. For very many, the person agrees to one plan after another.
pub async fn done_of(steps: &[Step], title_of: impl Fn(usize) -> String) -> Done<usize> {
    let mut done = 0;
    for some in steps.chunks(MOST_STEPS) {
        let count = plan(&title_of(some.len()), some).await?.len();
        if count == 0 {
            break;
        }
        done += count;
    }
    Ok(done)
}

/// Says how many of the files are something else, whatever their names say.
#[must_use]
pub fn strange_note(count: usize) -> Block {
    let note = (count > 0).then(|| ui::note(say!("{n} files aren't photos that can be read here", n = count)));
    note.into()
}

/// What a command says when none of the files is one that it can do something with.
#[must_use]
pub fn no_photos(items: &[Item]) -> Fault {
    Fault::said(match items {
        [one] => say!("“{name}” isn't a photo that can be read here", name = &one.name),
        _ => say!("None of these files is a photo that can be read here"),
    })
}
