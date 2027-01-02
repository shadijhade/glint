//! The place "Programs": what there is to choose at its top, and what was chosen below.

pub mod alike;
pub mod along;
pub mod desk;
pub mod installed;
pub mod look;
pub mod menu;
pub mod more;
pub mod updates;
pub mod working;

use crate::program::Manager;
use crate::winget::agree_to_sources;
use along::Along;
use desk::Desk;
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, Leaf, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, say};
use installed::Installed;
use more::More;
use std::cell::Cell;
use std::fmt;
use std::rc::Rc;
use updates::Updates;

/// Shows the place.
pub async fn programs(stay: Stay) -> Done<Option<View>> {
    let desk = Desk::of(stay).await?;
    let lists = Lists {
        updates: Updates::of(&desk),
        installed: Installed::of(&desk),
        more: More::of(&desk),
        along: Along::of(&desk),
        chosen: Rc::default(),
        desk: Rc::clone(&desk),
    };
    desk.show(move || lists.view())?;
    desk.stock.look().await?;
    Ok(None)
}

/// One of the lists that there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum List {
    #[default]
    Updates,
    Installed,
    More,
    Along,
}

impl fmt::Display for List {
    /// By what a page knows it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Updates => "updates",
            Self::Installed => "installed",
            Self::More => "more",
            Self::Along => "along",
        })
    }
}

/// The lists, and the choice between them.
struct Lists {
    desk: Rc<Desk>,
    chosen: Rc<Cell<List>>,
    updates: Rc<Updates>,
    installed: Rc<Installed>,
    more: Rc<More>,
    along: Rc<Along>,
}

impl Lists {
    fn view(&self) -> Leaf {
        let choices = [
            (List::Updates, say!("Updates")),
            (List::Installed, say!("Installed")),
            (List::More, say!("Get more")),
            (List::Along, say!("Take along")),
        ];
        let chosen = &self.chosen;
        let choice = ui::choices(say!("Show"), &chosen.get(), choices).on_change(does!(
            [chosen] | list | {
                chosen.set(list);
                Ok(())
            }
        ));
        ui::page(
            say!("Programs"),
            vec![
                choice.into(),
                troubles(&self.desk).into(),
                match chosen.get() {
                    List::Updates => self.updates.blocks(),
                    List::Installed => self.installed.blocks(),
                    List::More => self.more.blocks(),
                    List::Along => self.along.blocks(),
                }
                .into(),
            ],
        )
    }
}

/// What keeps winget or Scoop from saying what they know.
fn troubles(desk: &Rc<Desk>) -> Vec<Block> {
    let (winget, scoop) = (desk.stock.of(Manager::Winget), desk.stock.of(Manager::Scoop));
    let mut blocks = Vec::new();
    if winget.is_missing {
        blocks.push(ui::note_in(say!("winget isn't on this PC"), "warn"));
        blocks.push(ui::text(say!(
            "It comes with “App Installer” from the [Microsoft Store](https://apps.microsoft.com/detail/9nblggh4nns1)."
        )));
    }
    if winget.is_cut {
        blocks.push(ui::note_in(
            say!(
                "This winget is old and cuts long names, so programs are missing. Update “App Installer” in the Microsoft Store"
            ),
            "warn",
        ));
    }
    for has in [&winget, &scoop] {
        if !has.trouble.is_empty() {
            blocks.push(ui::note_in(&has.trouble, "bad"));
        }
    }
    if !winget.terms.is_empty() {
        let agrees = does!(
            [desk] || {
                agree_to_sources().await?;
                desk.stock.look().await
            }
        );
        blocks.push(ui::note_in(
            say!("The sources of winget have terms. It says nothing before you agree to them"),
            "warn",
        ));
        blocks.push(ui::code(&winget.terms, ""));
        blocks.push(ui::button(say!("I agree"), agrees).icon("check").into());
    }
    blocks
}
