//! Works on many pictures, a few at once. One that fails doesn't stop the others, and is named at the end.

use glint_num::nearest_f64;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::page::{Block, Cell, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{run, say};
use std::cell::RefCell;
use std::collections::HashSet;
use std::future::Future;

/// How many pictures are worked on at once. A photo can have hundreds of megabytes of pixels.
const AT_ONCE: usize = 4;

/// Pictures with what is wrong with them, in the order in which that was found.
#[derive(Debug, Clone, Default)]
pub struct Failures(Vec<(Item, String)>);

impl Failures {
    /// This is wrong with a picture from now on.
    pub fn set(&mut self, item: &Item, why: String) {
        match self.0.iter_mut().find(|(failed, _)| failed.path == item.path) {
            Some((_, had)) => *had = why,
            None => self.0.push((item.clone(), why)),
        }
    }

    /// What is wrong with a picture, if something is.
    #[must_use]
    pub fn of(&self, item: &Item) -> Option<&str> {
        let own = self.0.iter().find(|(failed, _)| failed.path == item.path);
        own.map(|(_, why)| why.as_str())
    }

    /// How many there are.
    #[must_use]
    pub const fn count(&self) -> usize {
        self.0.len()
    }

    /// A table of the pictures with something wrong, if there are any.
    #[must_use]
    pub fn shown(&self) -> Block {
        if self.0.is_empty() {
            return Block::Nothing;
        }
        ui::table(self.0.clone())
            .column(say!("Picture"), |(item, _)| Cell::from(item))
            .column(say!("What is wrong"), |(_, why)| why.clone())
            .into()
    }
}

/// What came of many pictures so far.
#[derive(Debug, Clone, Default)]
pub struct Outcome {
    /// How many there are to be. It is 0 until the first is begun.
    of: usize,
    /// The paths of those that are made.
    made: HashSet<String>,
    /// What is wrong with those of which nothing came.
    pub failures: Failures,
}

impl Outcome {
    /// How many of the `items` aren't made yet, such as after the person stopped it.
    #[must_use]
    pub fn left_of(&self, items: &[Item]) -> usize {
        items.iter().filter(|item| !self.made.contains(&item.path)).count()
    }

    /// What is shown of it, once there is something: how many pictures are there, and what is wrong with the others.
    #[must_use]
    pub fn shown(&self) -> Block {
        if self.of == 0 {
            return Block::Nothing;
        }
        let tone = if self.failures.count() > 0 { "warn" } else { "info" };
        let text = say!("{made} of {n} pictures are made", made = self.made.len(), n = self.of);
        Block::Many(vec![ui::note_in(text, tone), self.failures.shown()])
    }

    /// Closes the page when all pictures are made.
    pub fn close_when_all_are_made(&self, stay: &Stay) {
        if self.failures.count() == 0 {
            stay.notify(&say!("{n} pictures are made", n = self.made.len()));
            stay.close();
        }
    }
}

/// Calls `make` for each of the `items` that isn't made yet, with its place among all of them. The `outcome` says what came of
/// them, also when the person stops it halfway.
pub async fn make_each<F>(
    stay: &Stay,
    items: &[Item],
    outcome: &RefCell<Outcome>,
    make: impl Fn(Item, usize) -> F,
) -> Done
where
    F: Future<Output = Done>,
{
    {
        let mut outcome = outcome.borrow_mut();
        outcome.of = items.len();
        outcome.failures = Failures::default();
    }
    few_at_once(items, |item, number| {
        let make = &make;
        async move {
            let far = {
                let outcome = outcome.borrow();
                if outcome.made.contains(&item.path) {
                    return Ok(());
                }
                nearest_f64(outcome.made.len() + outcome.failures.count())
            };
            stay.progress(Some((far, nearest_f64(items.len()))), Some(&item.name))
                .await?;
            match make(item.clone(), number).await {
                Ok(()) => {
                    outcome.borrow_mut().made.insert(item.path);
                }
                Err(fault) => {
                    let why = reason_of(fault)?;
                    outcome.borrow_mut().failures.set(&item, why);
                }
            }
            Ok(())
        }
    })
    .await
}

/// Calls `work` for each of the `items`, a few at once. Once one of them ends with a fault, no other begins.
pub async fn few_at_once<F>(items: &[Item], work: impl Fn(Item, usize) -> F) -> Done
where
    F: Future<Output = Done>,
{
    let fault = RefCell::new(None);
    run::each(items.to_vec(), AT_ONCE, |number, item| {
        let (fault, work) = (&fault, &work);
        async move {
            if fault.borrow().is_some() {
                return;
            }
            if let Err(why) = work(item, number).await {
                fault.borrow_mut().get_or_insert(why);
            }
        }
    })
    .await;
    fault.into_inner().map_or(Ok(()), Err)
}

/// What went wrong with a picture, in words for the person. Being stopped and faults in the code go on their way.
pub fn reason_of(fault: Fault) -> Done<String> {
    match fault {
        Fault::Refused(why) => Ok(why),
        fault if fault.is_for_person() => Ok(fault.to_string()),
        fault => Err(fault),
    }
}
