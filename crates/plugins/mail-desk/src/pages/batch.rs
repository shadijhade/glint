//! What the commands do with many things: one after another or a few at a time, and what goes wrong with one of them doesn't
//! stop the others.

use crate::boxes::entries::What;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Item, Place};
use glint_plugin::page::{Block, Cell, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{run, say};
use std::cell::{self, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

/// What went wrong: the file, or the subject of a message in a mailbox, and what is wrong with it.
#[derive(Debug, Default)]
pub struct Failures(RefCell<Vec<(What, String)>>);

impl Failures {
    /// Notes what is wrong. What Glint says of a file begins with its name, and that stands beside it already.
    pub fn note(&self, what: What, problem: &str) {
        let name = match &what {
            What::File(item) => format!("{}: ", item.name),
            What::Name(_) => String::new(),
        };
        let problem = problem.strip_prefix(&name).unwrap_or(problem).to_owned();
        self.0.borrow_mut().push((what, problem));
    }

    /// Forgets all of them.
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    /// Whether nothing went wrong.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.borrow().is_empty()
    }

    /// Whether something is wrong with the file at this path.
    #[must_use]
    pub fn has(&self, path: &str) -> bool {
        self.0
            .borrow()
            .iter()
            .any(|(what, _)| matches!(what, What::File(item) if item.path == path))
    }

    /// What the `work` gives, or nothing where it goes wrong, which is noted then.
    pub async fn tried<Of>(&self, what: What, work: impl Future<Output = Done<Of>>) -> Done<Option<Of>> {
        match work.await {
            Ok(given) => Ok(Some(given)),
            Err(fault) if fault.is_for_person() => {
                self.note(what, &fault.to_string());
                Ok(None)
            }
            Err(fault) => Err(fault),
        }
    }
}

/// What went wrong, for a page.
#[must_use]
pub fn failures_on(all: &[&Failures]) -> Block {
    let failures: Vec<(What, String)> = all.iter().flat_map(|some| some.0.borrow().clone()).collect();
    if failures.is_empty() {
        return Block::Nothing;
    }
    let note = ui::note_in(say!("{n} problems", n = failures.len()), "bad");
    let table = ui::table(failures)
        .column(say!("File"), |(what, _)| match what {
            What::File(item) => Cell::from(&**item),
            What::Name(name) => Cell::from(&**name),
        })
        .column(say!("Problem"), |(_, problem)| problem.clone());
    vec![note, table.into()].into()
}

/// How many files are read at once.
pub const AT_ONCE: usize = 8;

/// Keeps in `picked` what is ticked `now` of the rows that are `shown`. All others stay as they were.
pub fn tick<Of>(picked: &RefCell<Vec<Rc<Of>>>, shown: &[Rc<Of>], now: Vec<Rc<Of>>) {
    let shown: HashSet<*const Of> = shown.iter().map(Rc::as_ptr).collect();
    let mut picked = picked.borrow_mut();
    picked.retain(|row| !shown.contains(&Rc::as_ptr(row)));
    picked.extend(now);
}

/// Where something new goes: beside the first of the chosen files, or into the first of the folders.
pub fn place_of(items: &[Item], name: &str) -> Done<Place> {
    let first = items.first().ok_or_else(|| Fault::broken("This is for no file"))?;
    if first.is_folder {
        Ok(first.inside(name))
    } else {
        first.beside(name)
    }
}

/// A folder that is made when the first file goes into it, so that none stays empty where all of them fail.
pub struct Folder {
    place: Place,
    made: RefCell<Option<Item>>,
}

impl Folder {
    /// That at a place.
    #[must_use]
    pub fn at(place: Place) -> Self {
        Self {
            place,
            made: RefCell::new(None),
        }
    }

    /// The folder itself.
    pub async fn get(&self) -> Done<Item> {
        let made = self.made.borrow().clone();
        if let Some(made) = made {
            return Ok(made);
        }
        let made = self.place.make_folder().await?;
        *self.made.borrow_mut() = Some(made.clone());
        Ok(made)
    }
}

/// Draws a page anew while something is found for it, but not so often that it needs much of the time.
pub struct Watch {
    stay: Stay,
    refresh: Box<dyn Fn()>,
    next: cell::Cell<f64>,
}

impl Watch {
    /// There is something new.
    pub fn found(&self) -> Done {
        /// In milliseconds.
        const LEAST_PAUSE: f64 = 300.0;
        let now = run::now();
        if now < self.next.get() {
            return Ok(());
        }
        (self.refresh)();
        self.stay.renew()?;
        let end = run::now();
        self.next.set(end + LEAST_PAUSE + (end - now) * 10.0);
        Ok(())
    }
}

/// Shows a page while the `work` finds what stands on it, and says so when there is something new. `refresh` takes that into
/// the page. Whoever stops the work has what was found until then.
pub async fn show_while(
    stay: &Stay,
    view: View,
    refresh: impl Fn() + 'static,
    work: impl AsyncFnOnce(&Watch) -> Done,
) -> Done {
    stay.show(view)?;
    let watch = Watch {
        stay: stay.clone(),
        refresh: Box::new(refresh),
        next: cell::Cell::new(0.0),
    };
    let end = work(&watch).await;
    (watch.refresh)();
    end
}
