//! Finds out something about a folder that was seen before. One of them that has gone since doesn't stop all the others.

use glint_plugin::fault::Done;
use glint_plugin::files::{Item, item_at};

/// What came of finding out something about a folder.
#[derive(Debug, Clone, PartialEq)]
pub enum Seen<T> {
    /// This is known now.
    Known(T),
    /// The folder isn't there any more.
    Gone,
    /// It is there, and nobody can find that out.
    Unreadable,
}

/// What `looks` finds out about the folder at a `path` below `root`, or why nobody can find that out.
pub async fn find_out<T>(root: &Item, path: &str, looks: impl Future<Output = Done<T>>) -> Done<Seen<T>> {
    let fault = match looks.await {
        Ok(known) => return Ok(Seen::Known(known)),
        Err(fault) => fault,
    };
    // A drive that somebody has unplugged comes back, so nothing that was known of it may be forgotten.
    if !fault.is_for_person() || item_at(&root.path).await?.is_none() {
        return Err(fault);
    }
    Ok(match item_at(path).await? {
        Some(_) => Seen::Unreadable,
        None => Seen::Gone,
    })
}
