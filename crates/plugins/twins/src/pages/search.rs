//! A search that goes on while its page is there: how far it is, and what stops it.

use super::filters::Wanted;
use crate::finding::batch::Unread;
use crate::finding::files::File;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::page::{Block, ui};
use glint_plugin::{does, js, run, say};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// How many milliseconds there are at least between two drawings of the page.
const PAUSE: f64 = 500.0;

/// How many times as long as it takes to draw the page there is nothing drawn after it.
const REST: f64 = 10.0;

/// A search, and what it has found so far.
pub struct Search<T> {
    /// What is looked for.
    pub wanted: Rc<Wanted>,
    /// What shows how far it is, until it has ended.
    pub far: Option<Block>,
    /// Whether it ended before it was done.
    pub is_stopped: bool,
    /// Whether a button of the page began it. While that is at work, Glint has a button of its own to stop it.
    is_by_button: bool,
    /// How many files there are.
    pub files: usize,
    /// What of them wasn't read.
    pub unread: Rc<RefCell<Unread>>,
    /// What was found.
    pub found: T,
}

/// A search that its page shows while it goes on.
pub type Searched<T> = Rc<RefCell<Search<T>>>;

/// A search for what is `wanted`, which says `text` until it knows more.
#[must_use]
pub fn search_for<T: Default>(wanted: &Rc<Wanted>, text: String, is_by_button: bool) -> Searched<T> {
    Rc::new(RefCell::new(Search {
        wanted: Rc::clone(wanted),
        far: Some(ui::progress(text)),
        is_stopped: false,
        is_by_button,
        files: 0,
        unread: Rc::default(),
        found: T::default(),
    }))
}

impl<T> Search<T> {
    /// Ends it, unless it is done. What is under way for it still runs to its end, and nothing comes of it.
    pub fn stop(&mut self) {
        if self.far.take().is_some() {
            self.is_stopped = true;
        }
    }

    /// Whether it has seen all that there is. Nobody knows what is in files that weren't read.
    #[must_use]
    pub fn has_seen_all(&self) -> bool {
        self.far.is_none() && !self.is_stopped && self.unread.borrow().is_empty()
    }
}

/// Hands each step that `seeks` tells of to `take` until the search is stopped, and has the page drawn anew now and then.
pub async fn follow<T, S>(
    search: &RefCell<Search<T>>,
    take: impl Fn(S, &mut Search<T>),
    draw: impl Fn() -> Done,
    seeks: impl AsyncFnOnce(&dyn Fn(S) -> Done) -> Done,
) -> Done {
    let next = Cell::new(0.0);
    let tells = |step: S| {
        if search.borrow().is_stopped {
            return Err(Fault::Stopped);
        }
        take(step, &mut search.borrow_mut());
        let begins = run::now();
        if begins < next.get() {
            return Ok(());
        }
        draw()?;
        let ends = run::now();
        next.set(ends + js::larger(PAUSE, REST * (ends - begins)));
        Ok(())
    };
    let end = seeks(&tells).await;
    let mut search = search.borrow_mut();
    match end {
        Ok(()) => search.far = None,
        // The person has stopped it, or looks for something else by now.
        Err(Fault::Stopped) if search.is_stopped => {}
        Err(fault) => {
            search.stop();
            return Err(fault);
        }
    }
    Ok(())
}

/// What the page says of a `search`: how far it is, or that it didn't come to its end.
#[must_use]
pub fn shown_search<T: 'static>(search: &Searched<T>) -> Block {
    let held = search.borrow();
    let mut shown = Vec::new();
    if let Some(far) = &held.far {
        shown.push(far.clone());
        if !held.is_by_button {
            let stop = does!(
                [search] || {
                    search.borrow_mut().stop();
                    Ok(())
                }
            );
            shown.push(ui::button(say!("Stop looking"), stop).icon("circle-stop").into());
        }
    }
    if held.is_stopped {
        shown.push(ui::note_in(
            say!("It was stopped before it had seen everything"),
            "warn",
        ));
    }
    shown.into()
}

/// What the page says of what wasn't read.
#[must_use]
pub fn shown_unread(unread: &Unread) -> Block {
    let (online, broken): (Vec<&File>, Vec<&File>) = unread.each().iter().partition(|file| file.is_online);
    let mut shown = Vec::new();
    if let Some(file) = online.first() {
        let text = say!(
            "{n} files are only online, such as “{name}”",
            n = online.len(),
            name = &file.name
        );
        shown.push(ui::note_in(text, "warn"));
    }
    if let Some(file) = broken.first() {
        let text = say!(
            "{n} items can't be read, such as “{name}”",
            n = broken.len(),
            name = &file.name
        );
        shown.push(ui::note_in(text, "warn"));
    }
    shown.into()
}
