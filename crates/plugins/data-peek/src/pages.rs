//! What the person sees: the previews, the pages of the commands, and what an agent can do there.

pub mod answer;
pub mod ask;
pub mod cells;
pub mod choices;
pub mod columns;
pub mod convert;
pub mod files;
pub mod formats;
pub mod groups;
pub mod in_words;
pub mod questions;
pub mod rows;
pub mod table_names;
pub mod tables;
pub mod tallies;
#[cfg(test)]
mod tests;
pub mod tools;

use glint_plugin::fault::{Done, Fault};
use glint_plugin::serve::Stay;
use glint_plugin::threads::Says;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The words of a fault that tells of a file or a question. Being stopped and faults in the code go on their way.
pub fn reason_of(fault: Fault) -> Done<String> {
    match fault {
        Fault::Refused(why) => Ok(why),
        fault if fault.is_for_person() => Ok(fault.to_string()),
        fault => Err(fault),
    }
}

/// Has the person read what `text` makes of the two numbers that a work says of how far it is.
#[must_use]
pub fn says(stay: &Stay, text: impl Fn(f64, f64) -> String + 'static) -> Says {
    let (stay, text) = (stay.clone(), Rc::new(text));
    Rc::new(move |done, of| {
        let (stay, text) = (stay.clone(), Rc::clone(&text));
        Box::pin(async move { stay.progress(None, Some(&text(done, of))).await })
    })
}

/// What a work on another thread finds out bit by bit, while the page shows what there is by then.
#[derive(Default)]
pub struct Growing<T> {
    held: Mutex<T>,
    is_new: AtomicBool,
}

impl<T> Growing<T> {
    /// What there is now.
    pub fn held(&self) -> MutexGuard<'_, T> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The page has to show what there is now.
    pub fn is_to_be_seen(&self) {
        self.is_new.store(true, Ordering::Release);
    }

    /// Whether the page has to show more than the last time that this was asked.
    pub fn is_new(&self) -> bool {
        self.is_new.swap(false, Ordering::AcqRel)
    }
}
