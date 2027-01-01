//! The plugin's own page, with the folders of fonts that the person keeps there, and what is found in them by Ctrl+K.

use super::compare::Wall;
use super::gather::{self, MOST_SHOWN};
use crate::font::{self, TYPES};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{self, Finds, Item, find};
use glint_plugin::letters::trimmed;
use glint_plugin::page::{Block, Cell, Leaf, View, ui};
use glint_plugin::serve::{Found, Stay};
use glint_plugin::{does, say};
use std::cell::RefCell;
use std::rc::Rc;

/// How many fonts are compared that were dropped on the page, and how many are found.
const MOST_DROPPED: usize = 60;
const MOST_FOUND: usize = 25;

/// The plugin's page.
struct Desk {
    stay: Stay,
    /// Which of its two parts is open: the fonts, or the folders.
    open: RefCell<usize>,
    folders: RefCell<Vec<Item>>,
    /// The fonts in them, if there are any.
    wall: RefCell<Option<Rc<Wall>>>,
    count: RefCell<usize>,
    /// Those that were dropped on the page, until the person goes back.
    dropped: RefCell<Option<Rc<Wall>>>,
}

/// Shows the fonts in the folders that the person has picked.
pub async fn place(stay: Stay) -> Done<Option<View>> {
    let desk = Rc::new(Desk {
        stay,
        open: RefCell::new(0),
        folders: RefCell::default(),
        wall: RefCell::default(),
        count: RefCell::default(),
        dropped: RefCell::default(),
    });
    desk.reads().await?;
    Ok(ui::view(move || desk.page()))
}

impl Desk {
    /// Reads the folders and the fonts in them.
    async fn reads(&self) -> Done {
        let folders = files::picked_folders().await?;
        let (fonts, failed) = if folders.is_empty() {
            (Vec::new(), 0)
        } else {
            let items = gather::items_in(&self.stay, &folders, MOST_SHOWN).await?;
            gather::loaded(&self.stay, items).await?
        };
        *self.folders.borrow_mut() = folders;
        *self.count.borrow_mut() = fonts.len();
        *self.wall.borrow_mut() = (!fonts.is_empty()).then(|| Wall::new(&self.stay, fonts, failed, None));
        Ok(())
    }

    async fn adds(&self) -> Done {
        let Some(picked) = files::pick_folder(&say!("Choose a font folder to add to Font Desk")).await? else {
            return Ok(());
        };
        self.reads().await?;
        self.stay
            .notify(&say!("Added {name} to Font Desk", name = &picked.name));
        Ok(())
    }

    async fn removes(&self, folder: &Item) -> Done {
        files::forget_folder(&folder.path).await?;
        self.reads().await?;
        self.stay
            .notify(&say!("Removed {name} from Font Desk", name = &folder.name));
        Ok(())
    }

    /// Compares the fonts that were dropped on the page.
    async fn compares(self: &Rc<Self>, items: &[Item]) -> Done {
        let items = gather::items_in(&self.stay, items, MOST_DROPPED).await?;
        if items.is_empty() {
            self.stay.notify(&say!("No readable font files were found here"));
            return Ok(());
        }
        let (fonts, failed) = gather::loaded(&self.stay, items).await?;
        if fonts.is_empty() {
            self.stay.notify(&say!("None of these font files could be read"));
            return Ok(());
        }
        // Not itself: a page that holds on to itself is never forgotten.
        let me = Rc::downgrade(self);
        let back = Rc::new(move || {
            if let Some(me) = me.upgrade() {
                *me.dropped.borrow_mut() = None;
            }
        });
        *self.dropped.borrow_mut() = Some(Wall::new(&self.stay, fonts, failed, Some(back)));
        self.stay.renew()
    }

    fn page(self: &Rc<Self>) -> Leaf {
        if let Some(dropped) = &*self.dropped.borrow() {
            return dropped.page();
        }
        let (me, open) = (Rc::clone(self), *self.open.borrow());
        let folders = self.folders.borrow().len();
        let tabs = vec![
            (say!("Catalog ({n})", n = *self.count.borrow()), Some("type".to_owned())),
            (say!("Folders ({n})", n = folders), Some("folder".to_owned())),
        ];
        ui::page(
            say!("Font Desk"),
            vec![
                ui::dropped(
                    say!("Compare these fonts"),
                    does!([me] |items: Vec<Item>| { me.compares(&items).await }),
                )
                .types(&TYPES)
                .into(),
                ui::tabs(
                    open,
                    tabs,
                    does!([me] |tab: usize| {
                        *me.open.borrow_mut() = tab;
                        Ok(())
                    }),
                ),
                if open == 0 { self.fonts() } else { self.list() }.into(),
            ],
        )
    }

    /// The button that adds a folder.
    fn adding(self: &Rc<Self>) -> Block {
        let me = Rc::clone(self);
        ui::button(say!("Add font folder…"), does!([me] || { me.adds().await }))
            .main()
            .icon("folder-plus")
            .into()
    }

    fn fonts(self: &Rc<Self>) -> Vec<Block> {
        if self.folders.borrow().is_empty() {
            let about = say!(
                "Add your font folders to browse, filter, and compare every font visually — or drop font files directly \
                 onto this page."
            );
            return vec![ui::note_in(about, "info"), self.adding()];
        }
        match &*self.wall.borrow() {
            Some(wall) => wall.blocks(),
            None => vec![ui::note_in(
                say!("No readable font files were found in your saved folders."),
                "info",
            )],
        }
    }

    fn list(self: &Rc<Self>) -> Vec<Block> {
        let (folders, me) = (self.folders.borrow().clone(), Rc::clone(self));
        if folders.is_empty() {
            return vec![ui::note_in(say!("No font folders added yet."), "info"), self.adding()];
        }
        let table = ui::table(folders)
            .id("desk-folders")
            .column(say!("Folder"), |folder| Cell::from(folder))
            .column(say!("Path"), |folder| folder.path.clone())
            .entry(
                say!("Remove folder"),
                Some("trash-2"),
                |_| true,
                does!([me] |folder: Item| { me.removes(&folder).await }),
            )
            .danger();
        let reads = ui::button(say!("Refresh"), does!([me] || { me.reads().await })).icon("refresh-cw");
        vec![table.into(), self.adding(), reads.into()]
    }
}

/// Finds fonts by their names, those who have published them and their licenses, in the folders that the person has picked.
pub async fn search(text: &str) -> Done<Vec<Found>> {
    let query = trimmed(text).to_lowercase();
    let mut found = Vec::new();
    for folder in files::picked_folders().await? {
        let types = Finds {
            types: &TYPES,
            ..Finds::default()
        };
        let mut items = find(&folder, types).await?;
        while found.len() < MOST_FOUND
            && let Some(item) = items.next().await?
        {
            if item.is_folder || item.is_online || item.is_link {
                continue;
            }
            let facts = match font::facts_of(&item).await {
                Ok(facts) => facts,
                Err(Fault::Stopped) => return Err(Fault::Stopped),
                // Whoever looks for a font wants one that can be read.
                Err(_) => continue,
            };
            let (family, style, license) = (&facts.family, &facts.style, facts.license.name());
            let about = format!("{family} {style} {} {license} {}", facts.foundry, item.name);
            if about.to_lowercase().contains(&query) {
                let detail = format!("{} · {license} · {}", facts.format.name(), item.parent());
                found.push(Found::at(&item.path, format!("{family} — {style}")).detail(detail));
            }
        }
    }
    if "font desk catalog".contains(&query) || found.is_empty() {
        let about = say!("Browse and compare fonts across your saved folders");
        found.push(Found::that(say!("Open Font Desk"), place).detail(about));
    }
    Ok(found)
}
