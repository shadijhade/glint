//! A folder on a server as the person sees it: the way to it, and what is in it.

use super::desk::Desk;
use crate::reasons::Came;
use crate::remote::{Entry, Step};
use crate::server::Server;
use glint_plugin::does;
use glint_plugin::fault::Done;
use glint_plugin::letters::is_space;
use glint_plugin::now::{self, app};
use glint_plugin::page::{Block, Cell, ListOf, Pick, ui};
use glint_plugin::say;
use glint_plugin::talk::Going;
use glint_win::collation::Collator;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

/// A folder on a server.
pub struct Folder {
    /// The server.
    pub server: Server,
    /// What is there to be seen.
    pub seen: RefCell<Seen>,
}

/// What the person sees of a folder.
#[derive(Default)]
pub struct Seen {
    /// The folders from the server's first one to this one, which is the last of them.
    pub way: Vec<Step>,
    /// What is in it.
    pub entries: Vec<Rc<Entry>>,
    /// Whether something can be made and changed in it.
    pub can_change: bool,
    /// What the person looks for in it, and the numbers of what they have ticked.
    filter: String,
    ticked: BTreeSet<usize>,
    /// What came of the last thing that was done here.
    pub said: Vec<Block>,
}

/// Something in a folder, with its number there.
#[derive(Clone)]
pub struct Row {
    number: usize,
    /// What it is.
    pub entry: Rc<Entry>,
}

/// What can be done with the files and folders in one, where they aren't only looked at.
pub struct Uses {
    /// Shows a file.
    pub open_file: Rc<dyn Fn(Rc<Entry>) -> Going<Done>>,
    /// Adds what the menu of each has.
    pub menu: Box<dyn Fn(ListOf<Row>) -> ListOf<Row>>,
}

/// How many folders of a way have a button. Of a longer one, those after the first are left out.
const MOST_STEPS: usize = 5;

/// Opens a server at the folder in which the person begins there.
pub async fn folder_on(desk: &Rc<Desk>, server: &Server) -> Came<Rc<Folder>> {
    let folder = Rc::new(Folder {
        server: server.clone(),
        seen: RefCell::default(),
    });
    let remote = desk.connections.to(server).await?;
    go(desk, &folder, remote.start().await?).await?;
    Ok(folder)
}

/// Goes to the folder at the end of a `way`. The one before stays in sight until all of the new one is known.
pub async fn go(desk: &Rc<Desk>, folder: &Rc<Folder>, way: Vec<Step>) -> Came {
    let remote = desk.connections.to(&folder.server).await?;
    let path = way.last().map(|step| step.path.clone()).unwrap_or_default();
    let (mut entries, progress) = (Vec::new(), desk.progress());
    remote
        .list(&path, async |some| {
            entries.extend(some.into_iter().map(Rc::new));
            let far = say!("{n} files and folders so far", n = entries.len());
            Ok(progress.words(&far).await?)
        })
        .await?;
    let order = Collator::numeric(&app().language);
    entries.sort_by_cached_key(|entry| {
        let name = order
            .as_ref()
            .map_or_else(|| entry.name.clone().into_bytes(), |order| order.key(&entry.name));
        (!entry.is_folder, name)
    });
    *folder.seen.borrow_mut() = Seen {
        way,
        entries,
        can_change: remote.can_change(&path),
        ..Seen::default()
    };
    Ok(())
}

/// Looks anew at what is in the folder after a change. What is gone doesn't stay in sight when the person stops it.
pub async fn refresh(desk: &Rc<Desk>, folder: &Rc<Folder>) -> Came {
    let way = folder.seen.borrow().way.clone();
    let end = go(desk, folder, way.clone()).await;
    if end.is_ok() || now::check().is_ok() {
        return end;
    }
    // Glint lets that go on for ten seconds.
    let (desk, folder) = (Rc::clone(desk), Rc::clone(folder));
    now::tidy(async move { go(&desk, &folder, way).await }).await
}

impl Seen {
    fn shown(&self) -> Vec<Row> {
        let words = self.filter.to_lowercase();
        let words: Vec<&str> = words.split(is_space).filter(|word| !word.is_empty()).collect();
        let rows = self.entries.iter().enumerate().filter(|(_, entry)| {
            let name = entry.name.to_lowercase();
            words.iter().all(|word| name.contains(word))
        });
        rows.map(|(number, entry)| Row {
            number,
            entry: Rc::clone(entry),
        })
        .collect()
    }
}

impl Folder {
    /// What is ticked of what is in sight.
    #[must_use]
    pub fn ticked(&self) -> Vec<Row> {
        let seen = self.seen.borrow();
        let mut ticked = seen.shown();
        ticked.retain(|row| seen.ticked.contains(&row.number));
        ticked
    }

    /// The path of it.
    #[must_use]
    pub fn path(&self) -> String {
        self.seen
            .borrow()
            .way
            .last()
            .map(|step| step.path.clone())
            .unwrap_or_default()
    }

    /// What it is called. The first one is called as its server is.
    #[must_use]
    pub fn name(&self) -> String {
        let seen = self.seen.borrow();
        let name = seen
            .way
            .last()
            .map(|step| step.name.as_str())
            .filter(|name| !name.is_empty());
        name.unwrap_or(&self.server.name).to_owned()
    }

    /// Whether something can be made and changed in it.
    #[must_use]
    pub fn can_change(&self) -> bool {
        self.seen.borrow().can_change
    }
}

/// A button for each folder on the way. That of the folder itself looks anew at what is in it.
#[must_use]
pub fn way_to(desk: &Rc<Desk>, folder: &Rc<Folder>) -> Block {
    let seen = folder.seen.borrow();
    let last = seen.way.len().saturating_sub(1);
    // Those that are left out have one button, which leads to the last of them.
    let last_hidden = if seen.way.len() > MOST_STEPS {
        seen.way.len() - MOST_STEPS + 1
    } else {
        0
    };
    let buttons = seen.way.iter().enumerate().map(|(at, step)| {
        if at > 0 && at < last_hidden {
            return Block::Nothing;
        }
        let label = if at > 0 && at == last_hidden {
            "…".to_owned()
        } else if step.name.is_empty() {
            folder.server.name.clone()
        } else {
            step.name.clone()
        };
        let way: Vec<Step> = seen.way.iter().take(at + 1).cloned().collect();
        let button = ui::button(
            label,
            does!([desk, folder, way] || { Ok(go(&desk, &folder, way).await?) }),
        );
        // The keys that Windows has for these: to look anew at a folder, and to go to the one above.
        let button = if at == last {
            button.icon("refresh-cw").keys("F5")
        } else if at + 1 == last {
            button.keys("Alt+Up")
        } else {
            button
        };
        button.into()
    });
    Block::Many(buttons.collect())
}

/// What is in the folder. A double click opens a folder in it. Files are there to be ticked where they have `uses`.
#[must_use]
pub fn contents_of(desk: &Rc<Desk>, folder: &Rc<Folder>, uses: Option<Uses>) -> Block {
    let seen = folder.seen.borrow();
    if seen.entries.is_empty() {
        return ui::text(say!("There is nothing in it."));
    }
    let rows = seen.shown();
    let count = rows.len();
    let filter = ui::input(say!("Find"), seen.filter.clone())
        .more("placeholder", say!("A part of the name"))
        .on_text(does!(
            [folder] | text | {
                folder.seen.borrow_mut().filter = text;
                Ok(())
            }
        ));
    let open_file = uses.as_ref().map(|uses| Rc::clone(&uses.open_file));
    let opens = does!(
        [desk, folder, open_file] | row: Row | {
            if row.entry.is_folder {
                let mut way = folder.seen.borrow().way.clone();
                way.push(Step {
                    name: row.entry.name.clone(),
                    path: row.entry.path.clone(),
                });
                return Ok(go(&desk, &folder, way).await?);
            }
            match open_file {
                Some(open_file) => open_file(row.entry).await,
                None => Ok(()),
            }
        }
    );
    let table = ui::table(rows)
        .column(say!("Name"), |row| row.entry.name.clone())
        .column_of("size", say!("Size"), |row| {
            row.entry.size.map(Cell::from).unwrap_or_default()
        })
        .column_of("date", say!("Changed"), |row| {
            row.entry.modified.map(Cell::date).unwrap_or_default()
        })
        .group(|row| {
            if row.entry.is_folder {
                say!("Folders")
            } else {
                say!("Files")
            }
        })
        .picked(|row| seen.ticked.contains(&row.number))
        .on_change(does!(
            [folder] | picked: Vec<Row> | {
                folder.seen.borrow_mut().ticked = picked.iter().map(|row| row.number).collect();
                Ok(())
            }
        ))
        .on_open(opens.clone());
    let table = match uses {
        Some(uses) => (uses.menu)(
            table
                .pick(Pick::Many)
                .entry(say!("Open"), Some("folder-open"), |_| true, opens),
        ),
        None => table,
    };
    let shown =
        (!seen.filter.is_empty()).then(|| ui::text(say!("Shown: {n} of {all}", n = count, all = seen.entries.len())));
    Block::Many(vec![filter.into(), table.into(), shown.unwrap_or(Block::Nothing)])
}
