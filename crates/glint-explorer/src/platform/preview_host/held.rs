//! The files that previews have open or are about to, with the views to tell about them. Core asks for a file back from
//! its own threads, before it renames, moves or recycles it.

use super::{Event, Token};
use crate::unheard::{Unheard, unheard};
use async_channel::Sender;
use glint_model::paths::{into_text, path_key};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// A file that a preview has open or is about to, and where its view hears of it.
struct Entry {
    token: Token,
    path: PathBuf,
    view: Sender<Event>,
}

impl Entry {
    /// Whether the file is at one of `paths`, or in a folder that is.
    fn goes_with(&self, paths: &[String]) -> bool {
        let held = path_key(&into_text(&self.path));
        paths.iter().any(|path| {
            held.strip_prefix(path_key(path).as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
        })
    }
}

/// Process-wide, as core asks for any file from any thread.
static HELD: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

fn held() -> MutexGuard<'static, Vec<Entry>> {
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keeps a file for a preview until this is dropped, which closes the view's channel, or until Glint takes the file
/// back ([`take_back`]).
#[derive(Debug)]
pub(super) struct Hold(Token);

impl Hold {
    /// Keeps the file at `path` for the preview `token`, whose view hears of it on `view`.
    pub(super) fn new(token: Token, path: &Path, view: Sender<Event>) -> Self {
        held().push(Entry {
            token,
            path: path.to_owned(),
            view,
        });
        Self(token)
    }

    /// Whether the preview may still have the file.
    pub(super) fn is_held(&self) -> bool {
        held().iter().any(|entry| entry.token == self.0)
    }

    /// Tells the view `event`, unless Glint took the file back, which the view heard then.
    pub(super) fn tell(&self, event: Event) {
        if let Some(entry) = held().iter().find(|entry| entry.token == self.0) {
            unheard(entry.view.try_send(event), Unheard::Left);
        }
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        held().retain(|entry| entry.token != self.0);
    }
}

/// Files that previews gave back. Once this is dropped, the views of those that are still there hear that they may show
/// them again.
pub(super) struct TakenBack(Vec<Entry>);

impl TakenBack {
    /// Whether no preview had any of the files.
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Drop for TakenBack {
    fn drop(&mut self) {
        for entry in self.0.drain(..).filter(|entry| entry.path.exists()) {
            unheard(entry.view.try_send(Event::Returned), Unheard::Left);
        }
    }
}

/// Takes the files at `paths`, and those in folders there, from the previews that have them, and tells their views. A
/// preview closes its file once it finds that it isn't held any more.
pub(super) fn take_back(paths: &[String]) -> TakenBack {
    let taken: Vec<Entry> = held().extract_if(.., |entry| entry.goes_with(paths)).collect();
    for entry in &taken {
        unheard(entry.view.try_send(Event::Released), Unheard::Left);
    }
    TakenBack(taken)
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_channel::{TryRecvError, unbounded};

    /// A file of the test's own, as the list is the process's.
    fn file(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("glint-held-{}-{name}", std::process::id()))
    }

    #[test]
    fn a_view_hears_nothing_more_once_its_preview_let_go_of_the_file() {
        let path = file("let-go.docx");
        let (view, events) = unbounded();
        let hold = Hold::new(Token::next(), &path, view);
        assert!(hold.is_held());
        hold.tell(Event::Ready);
        drop(hold);
        assert_eq!(events.try_recv(), Ok(Event::Ready));
        assert_eq!(events.try_recv(), Err(TryRecvError::Closed));
        assert!(take_back(&[into_text(&path)]).is_empty());
    }

    /// The view mustn't hear that the preview is there after it heard that the file was taken.
    #[test]
    fn a_file_is_taken_back_once_and_returned_only_while_it_is_there() {
        let path = file("taken.docx");
        std::fs::write(&path, "x").expect("the file is made");
        let (view, events) = unbounded();
        let hold = Hold::new(Token::next(), &path, view.clone());
        let taken = take_back(&[into_text(&path).to_uppercase()]);
        assert!(!taken.is_empty() && !hold.is_held());
        hold.tell(Event::Ready);
        assert_eq!(events.try_recv(), Ok(Event::Released));
        assert_eq!(events.try_recv(), Err(TryRecvError::Empty));
        assert!(take_back(&[into_text(&path)]).is_empty(), "it was taken already");
        drop(taken);
        assert_eq!(events.try_recv(), Ok(Event::Returned));

        let _hold = Hold::new(Token::next(), &path, view);
        let taken = take_back(&[into_text(&path)]);
        std::fs::remove_file(&path).expect("the file goes");
        drop(taken);
        assert_eq!(events.try_recv(), Ok(Event::Released));
        assert_eq!(
            events.try_recv(),
            Err(TryRecvError::Closed),
            "the file is gone for good"
        );
    }

    #[test]
    fn a_folder_takes_the_files_in_it_along_and_no_others() {
        let folder = file("reports");
        let (view, _events) = unbounded();
        let inside = Hold::new(Token::next(), &folder.join("2026").join("may.docx"), view.clone());
        let beside = Hold::new(Token::next(), &file("reports.docx"), view);
        let _taken = take_back(&[format!("{}\\", into_text(&folder))]);
        assert!(!inside.is_held());
        assert!(beside.is_held());
    }
}
