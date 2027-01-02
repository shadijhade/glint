//! What the person sees: the pages of the plugin's commands.

pub mod blame;
pub mod branches;
pub mod changes;
pub mod choice;
pub mod commit;
pub mod files;
pub mod history;
pub mod one_commit;
pub mod stashes;

use glint_plugin::fault::Done;
use glint_plugin::page::{Block, Leaf, ui};
use glint_plugin::say;
use glint_plugin::serve::Stay;
use glint_plugin::talk::Going;
use std::rc::Rc;

/// Shows the page that led to another one.
pub type Back = Rc<dyn Fn() -> Going<Done>>;

/// A page, which others can lead back to.
trait Shows: Sized + 'static {
    /// Where it is shown.
    fn stay(&self) -> &Stay;

    /// What is on it now.
    fn view(self: &Rc<Self>) -> Leaf;

    /// Shows it.
    fn show(self: &Rc<Self>) -> Done {
        let page = Rc::clone(self);
        self.stay().show(Rc::new(move || page.view()))
    }

    /// What shows it again.
    fn again(self: &Rc<Self>) -> Back {
        let page = Rc::clone(self);
        Rc::new(move || {
            let shown = page.show();
            Box::pin(async { shown })
        })
    }
}

/// The button that goes to the page before, if there was one.
fn back_button(back: Option<&Back>) -> Block {
    let button = back.map(|back| {
        let back = Rc::clone(back);
        ui::button(say!("Back"), move || back())
            .icon("arrow-left")
            .keys("Escape")
    });
    button.into()
}
