//! What the pages of the place share: what is known, and how one page leads to another.

use super::working::Working;
use crate::program::Program;
use crate::stock::Stock;
use crate::work::{Step, Work, end_of};
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, Leaf, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{now, say, store};
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::rc::Rc;

/// Where the plugin keeps the programs that the person wants no updates of.
const SKIPPED: &str = "skipped";

/// What the pages share.
pub struct Desk {
    /// Where they are shown.
    pub stay: Stay,
    /// What is on this PC.
    pub stock: Stock,
    /// The programs that the person wants no updates of, by their keys.
    skipped: RefCell<Vec<String>>,
    /// The page that is in front of the lists.
    front: RefCell<Option<View>>,
}

impl Desk {
    /// To be called by the function that shows the page.
    pub async fn of(stay: Stay) -> Done<Rc<Self>> {
        let skipped = store::get(SKIPPED).await?;
        let skipped = skipped.as_array().into_iter().flatten().filter_map(Json::as_str);
        let page = stay.clone();
        let desk = Rc::new(Self {
            stock: Stock::new(move || page.renew()),
            skipped: RefCell::new(skipped.map(str::to_owned).collect()),
            front: RefCell::default(),
            stay,
        });
        // The page in front has the desk in it, and nobody would ever forget it.
        let closed = Rc::downgrade(&desk);
        desk.stay.signal.on_stop(move || {
            if let Some(desk) = closed.upgrade() {
                desk.front.take();
            }
        });
        Ok(desk)
    }

    /// Shows the page that is in front, and what `lists` makes when there is none.
    pub fn show(self: &Rc<Self>, lists: impl Fn() -> Leaf + 'static) -> Done {
        let desk = Rc::clone(self);
        self.stay.show(Rc::new(move || {
            let front = desk.front.borrow().clone();
            front.map_or_else(&lists, |front| front())
        }))
    }

    /// Shows a page in place of the lists.
    pub fn turn_to(&self, page: impl Fn() -> Leaf + 'static) {
        *self.front.borrow_mut() = Some(Rc::new(page));
    }

    /// Goes back to the lists.
    pub fn go_back(&self) {
        self.front.take();
    }

    /// The button that does that.
    #[must_use]
    pub fn back_button(self: &Rc<Self>, is_main: bool) -> Block {
        let desk = Rc::clone(self);
        let button = ui::button(say!("Back"), move || {
            desk.go_back();
            async { Ok(()) }
        });
        let button = button.icon("arrow-left").keys("Escape");
        if is_main { button.main() } else { button }.into()
    }

    /// Says what is under way.
    pub async fn progress(&self, text: &str) -> Done {
        self.stay.progress(None, Some(text)).await
    }

    /// Whether the person wants no updates of a program.
    #[must_use]
    pub fn is_skipped(&self, program: &Program) -> bool {
        self.skipped.borrow().contains(&program.key())
    }

    /// Leaves a program out of the updates for good, or no longer.
    pub async fn skip(&self, program: &Program) -> Done {
        let key = program.key();
        let skipped = {
            let mut skipped = self.skipped.borrow_mut();
            let before = skipped.len();
            skipped.retain(|other| *other != key);
            if skipped.len() == before {
                skipped.push(key);
            }
            json!(*skipped)
        };
        store::set(SKIPPED, &skipped).await
    }

    /// Does these steps while the person goes on, and shows how far they are. It ends with the page.
    pub fn start(self: &Rc<Self>, steps: Vec<Step>) {
        let work = Work::new(steps);
        let page = Working::of(self, &work);
        self.turn_to(move || page.view());
        let desk = Rc::clone(self);
        now::goes_on_at_once(async move {
            work.does(&|| desk.stay.renew()).await?;
            let end = end_of(&work.steps.borrow());
            desk.stay.notify(&end);
            desk.stock.look().await
        });
    }
}
