//! Windows' menus alone as a test plays them: what they are asked, when what they are for is found, and what is chosen.

use super::{MenuAlone, MenusAlone};
use crate::core_bridge::Call;
use async_channel::{Receiver, Sender, unbounded};
use glint_core::shell::Error;
use glint_core::shellmenu::{Chose, Opening, Subject};
use gpui_kit::App;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// What was asked of them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Asked {
    Find(Subject),
    Show(Opening),
}

/// What the test answers, to whoever waits for it.
struct Answers<T> {
    says: Sender<Result<T, Error>>,
    heard: Receiver<Result<T, Error>>,
}

impl<T: Send + 'static> Answers<T> {
    fn new() -> Self {
        let (says, heard) = unbounded();
        Self { says, heard }
    }

    fn next(&self) -> Call<T, Error> {
        let heard = self.heard.clone();
        Box::pin(async move { heard.recv().await.expect("the test has the other end") })
    }
}

struct Inner {
    asked: Mutex<Vec<Asked>>,
    has_button: AtomicBool,
    takes_long: AtomicBool,
    found: Answers<()>,
    chosen: Answers<Option<Chose>>,
}

/// Windows' menus as a test plays them. What one is for is found at once.
#[derive(Clone)]
pub(crate) struct Played(Arc<Inner>);

impl Played {
    pub(crate) fn new() -> Self {
        Self(Arc::new(Inner {
            asked: Mutex::default(),
            has_button: AtomicBool::new(false),
            takes_long: AtomicBool::new(false),
            found: Answers::new(),
            chosen: Answers::new(),
        }))
    }

    /// What they were asked since the last time.
    pub(crate) fn asked(&self) -> Vec<Asked> {
        std::mem::take(&mut self.0.asked.lock().unwrap())
    }

    /// Has the button that asks for a menu be down, or up again.
    pub(crate) fn hold_button(&self, is_down: bool) {
        self.0.has_button.store(is_down, Ordering::Relaxed);
    }

    /// From now on, what a menu is for is found only when [`Self::found`] says so.
    pub(crate) fn take_long(&self) {
        self.0.takes_long.store(true, Ordering::Relaxed);
    }

    /// What a menu is for is found, or can't be.
    pub(crate) fn found(&self, found: Result<(), Error>) {
        self.0.found.says.send_blocking(found).expect("they hear it");
    }

    /// The menu on screen closes, with what was chosen in it.
    pub(crate) fn chose(&self, chosen: Result<Option<Chose>, Error>) {
        self.0.chosen.says.send_blocking(chosen).expect("they hear it");
    }
}

impl MenusAlone for Played {
    fn has_button(&self) -> bool {
        self.0.has_button.load(Ordering::Relaxed)
    }

    fn find(&self, subject: Subject, _: &App) -> Option<Call<Box<dyn MenuAlone>, Error>> {
        self.0.asked.lock().unwrap().push(Asked::Find(subject));
        if !self.0.takes_long.load(Ordering::Relaxed) {
            self.found(Ok(()));
        }
        let (found, menu) = (self.0.found.next(), self.clone());
        Some(Box::pin(async move {
            found.await?;
            let menu: Box<dyn MenuAlone> = Box::new(menu);
            Ok(menu)
        }))
    }
}

impl MenuAlone for Played {
    fn show(self: Box<Self>, opening: Opening) -> Call<Option<Chose>, Error> {
        self.0.asked.lock().unwrap().push(Asked::Show(opening));
        self.0.chosen.next()
    }
}
