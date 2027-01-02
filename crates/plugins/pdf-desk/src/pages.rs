//! The plugin's pages: each command has one of its own.

pub mod about;
pub mod arrange;
pub mod files;
pub mod parts;
pub mod pictures;
pub mod ranges;
pub mod shrink;
pub mod smaller;
pub mod split;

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

/// Tells the person only what is done, as nobody knows how far that is.
#[must_use]
pub fn says_only(stay: &Stay, text: String) -> Says {
    let (stay, text) = (stay.clone(), Rc::<str>::from(text));
    Rc::new(move |_, _| {
        let (stay, text) = (stay.clone(), Rc::clone(&text));
        Box::pin(async move { stay.progress(None, Some(&text)).await })
    })
}

/// Tells the person nothing new.
#[must_use]
pub fn says_nothing() -> Says {
    Rc::new(|_, _| Box::pin(async { Ok(()) }))
}
