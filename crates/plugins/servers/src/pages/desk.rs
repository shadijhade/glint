//! What the pages share: the connections to the servers, and how one page leads to another.

use crate::connect::Connections;
use crate::parallel::Behind;
use crate::transfer::work::Progress;
use glint_plugin::page::{Block, Leaf, View, ui};
use glint_plugin::say;
use glint_plugin::serve::Stay;
use std::cell::RefCell;
use std::rc::Rc;

/// The pages that lead to one another, in the place of one.
pub struct Desk {
    /// Where they are shown.
    pub stay: Stay,
    /// The servers that they have open.
    pub connections: Connections,
    /// The one in front comes last.
    pages: RefCell<Vec<View>>,
}

impl Desk {
    /// To be called by the function that shows the page.
    #[must_use]
    pub fn of(stay: Stay) -> Rc<Self> {
        let desk = Rc::new(Self {
            connections: Connections::of_page(Behind::this_page()),
            pages: RefCell::default(),
            stay,
        });
        // The pages have the desk in them, and nobody would ever forget it.
        let closed = Rc::downgrade(&desk);
        desk.stay.signal.on_stop(move || {
            if let Some(desk) = closed.upgrade() {
                desk.pages.take();
            }
        });
        desk
    }

    /// The page that is in front at each time.
    #[must_use]
    pub fn view(self: &Rc<Self>) -> Option<View> {
        let desk = Rc::clone(self);
        ui::view(move || {
            let front = desk.pages.borrow().last().cloned();
            front.map_or_else(|| ui::page("", Vec::new()), |front| front())
        })
    }

    /// Shows a page in front of the one that is there.
    pub fn turn_to(&self, page: impl Fn() -> Leaf + 'static) {
        self.pages.borrow_mut().push(Rc::new(page));
    }

    /// Goes back to the page before. The first one stays.
    pub fn go_back(&self) {
        let mut pages = self.pages.borrow_mut();
        if pages.len() > 1 {
            pages.pop();
        }
    }

    /// Goes back to the first page.
    pub fn go_home(&self) {
        self.pages.borrow_mut().truncate(1);
    }

    /// Says how far something is on the page.
    #[must_use]
    pub fn progress(&self) -> Progress {
        Progress::on(&self.stay)
    }

    /// The button that leaves a page without doing what it is for.
    #[must_use]
    pub fn cancel(self: &Rc<Self>) -> Block {
        self.back(say!("Cancel"), None)
    }

    /// The button that goes back from a page that only says something.
    #[must_use]
    pub fn back_button(self: &Rc<Self>) -> Block {
        self.back(say!("Back"), Some("arrow-left"))
    }

    fn back(self: &Rc<Self>, label: String, icon: Option<&str>) -> Block {
        let desk = Rc::clone(self);
        let button = ui::button(label, move || {
            desk.go_back();
            async { Ok(()) }
        });
        let button = match icon {
            Some(icon) => button.icon(icon),
            None => button,
        };
        button.keys("Escape").into()
    }

    /// The button that goes to the list of servers.
    #[must_use]
    pub fn home_button(self: &Rc<Self>) -> Block {
        let desk = Rc::clone(self);
        let button = ui::button(say!("All servers"), move || {
            desk.go_home();
            async { Ok(()) }
        });
        button.icon("server").into()
    }
}
