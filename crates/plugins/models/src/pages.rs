//! What the person sees: the preview, the pages of the commands, and the columns and thumbnails in the lists of files.

pub mod batch;
pub mod convert;
pub mod files;
pub mod frame;
pub mod numbers;
pub mod opened;
pub mod pictures;
pub mod preview;
pub mod printer;
pub mod printing;
pub mod stage;
#[cfg(test)]
mod tests;
pub mod verdict;

use glint_plugin::serve::Stay;
use glint_plugin::threads::Says;
use std::rc::Rc;

/// Tells the person how far something is that is called `name`.
#[must_use]
pub fn says(stay: &Stay, name: &str) -> Says {
    let (stay, name) = (stay.clone(), Rc::<str>::from(name));
    Rc::new(move |done, of| {
        let (stay, name) = (stay.clone(), Rc::clone(&name));
        Box::pin(async move { stay.progress(Some((done, of)), Some(&name)).await })
    })
}

/// The same for what is one of several, behind so many others.
#[must_use]
pub fn says_within(stay: &Stay, before: f64, all: f64, name: &str) -> Says {
    let says = says(stay, name);
    Rc::new(move |done, of| says(before + done / of, all))
}

/// Tells the person only what is done, as nobody knows how far that is.
#[must_use]
pub fn says_only(stay: &Stay, text: String) -> Says {
    let (stay, text) = (stay.clone(), Rc::new(text));
    Rc::new(move |_, _| {
        let (stay, text) = (stay.clone(), Rc::clone(&text));
        Box::pin(async move { stay.progress(None, Some(&text)).await })
    })
}
