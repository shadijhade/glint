//! "Compare two folders…": what only one of them has, what differs, and what is only elsewhere. What is missing is copied.

use super::MOST_ROWS;
use super::search::shown_unread;
use crate::finding::copies::Far;
use crate::finding::differences::{Differences, Missing, Pair, differences_of};
use crate::finding::files::{File, Folders, are_apart, names_of, place_in, sidestep, touching};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{pick_folder, picked_folders};
use glint_plugin::page::{Block, Cell, Leaf, Pick, View, ui};
use glint_plugin::plan::{self, Step};
use glint_plugin::serve::Stay;
use glint_plugin::{does, format, run, say};
use std::cell::{Cell as Held, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

/// How many of the folders that were picked before can be chosen again.
const EARLIER: usize = 5;

/// The most steps of a plan.
const MOST_STEPS: usize = 10_000;

/// What the table can have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum List {
    /// What only the first folder has.
    First,
    /// What only the second has.
    Second,
    /// Files that differ.
    Different,
    /// Files that are elsewhere.
    Moved,
}

impl List {
    const ALL: [Self; 4] = [Self::First, Self::Second, Self::Different, Self::Moved];

    const fn id(self) -> &'static str {
        match self {
            Self::First => "first",
            Self::Second => "second",
            Self::Different => "different",
            Self::Moved => "moved",
        }
    }

    /// How many things it has.
    const fn count(self, found: &Differences) -> usize {
        let [first, second] = &found.missing;
        match self {
            Self::First => first.len(),
            Self::Second => second.len(),
            Self::Different => found.different.len(),
            Self::Moved => found.moved.len(),
        }
    }

    /// The list to show: this one, unless only others have something in them.
    fn or_one_with_more(self, found: &Differences) -> Self {
        let mut all = std::iter::once(self).chain(Self::ALL);
        all.find(|list| list.count(found) > 0).unwrap_or(self)
    }
}

/// Two folders that were compared.
struct Compared {
    pair: Pair,
    /// What they are called on the page.
    names: [String; 2],
    found: RefCell<Differences>,
    /// Whether all bytes were compared, and not only sizes and dates.
    is_sure: Held<bool>,
    /// What the table has.
    list: Held<List>,
}

struct Page {
    stay: Stay,
    one: File,
    /// Folders that were picked before.
    earlier: RefCell<Vec<File>>,
    compared: RefCell<Option<Rc<Compared>>>,
}

/// Opens it for one or two folders.
pub async fn compare(stay: Stay) -> Done<Option<View>> {
    let this = Rc::new(Page {
        one: stay.item()?.into(),
        stay,
        earlier: RefCell::default(),
        compared: RefCell::default(),
    });
    if let Some(other) = this.stay.items.get(1) {
        this.begin(&other.clone().into()).await?;
    }
    let mut earlier = picked_folders().await?;
    earlier.retain(|folder| folder.path != this.one.path);
    let earlier = earlier.split_off(earlier.len().saturating_sub(EARLIER));
    this.earlier.replace(earlier.into_iter().map(File::from).collect());
    Ok(ui::view(move || {
        let compared = this.compared.borrow().clone();
        compared.map_or_else(|| this.pick_page(), |compared| this.page(&compared))
    }))
}

/// Takes a comparison to its end, and says how far it is.
async fn followed(pair: &Pair, is_sure: bool, stay: &Stay) -> Done<Differences> {
    let (all, done) = (Held::new(0.0), Held::new(0.0));
    let tells = async |far: Far| match far {
        Far::Files { files, to_read } => {
            all.set(to_read);
            stay.progress(None, Some(&say!("{n} files so far", n = files))).await
        }
        Far::Read { read, of } => {
            done.set(done.get() + read);
            stay.progress(Some((done.get(), all.get())), Some(&of.name)).await
        }
    };
    differences_of(pair, is_sure, &tells).await
}

/// What of that is to be copied which only the folder at this `side` has.
fn ticked(found: &Differences, side: usize) -> Vec<Rc<Missing>> {
    let missing = found.missing.get(side).into_iter().flatten();
    missing.filter(|row| row.is_ticked.get()).cloned().collect()
}

impl Page {
    /// Compares the folder with the `other`.
    async fn begin(&self, other: &File) -> Done {
        let pair: Pair = [self.one.clone(), other.clone()];
        if !are_apart(&self.one.path, &other.path) {
            return Err(Fault::said(say!(
                "One of these folders is in the other. Choose two that are apart"
            )));
        }
        let (first, second) = run::both(self.one.identity(), other.identity()).await;
        // Whoever hears that both have the same files may take one of them away.
        if first?.id == second?.id {
            return Err(Fault::said(say!("Both are the same folder, reached in two ways")));
        }
        let found = followed(&pair, false, &self.stay).await?;
        let mut names = names_of(pair.iter().map(|folder| &**folder)).into_iter();
        let compared = Compared {
            names: std::array::from_fn(|_| names.next().unwrap_or_default()),
            pair,
            is_sure: Held::new(false),
            list: Held::new(List::First.or_one_with_more(&found)),
            found: RefCell::new(found),
        };
        self.compared.replace(Some(Rc::new(compared)));
        Ok(())
    }

    /// Asks for the second folder.
    fn pick_page(self: &Rc<Self>) -> Leaf {
        let this = self;
        let name = &self.one.name;
        let pick = does!(
            [this] || {
                let title = say!("The folder to compare with “{name}”", name = &this.one.name);
                match pick_folder(&title).await? {
                    Some(other) => this.begin(&other.into()).await,
                    None => Ok(()),
                }
            }
        );
        let mut blocks = vec![ui::text(say!(
            "With which folder? It can be on another drive, such as a backup."
        ))];
        blocks.extend(self.earlier.borrow().iter().map(|folder| {
            let begin = does!([this, folder] || { this.begin(&folder).await });
            ui::button(&folder.path, begin).icon("folder").into()
        }));
        let pick = ui::button(say!("Pick the other folder…"), pick);
        blocks.push(pick.main().icon("folder-search").into());
        ui::page(say!("Compare “{name}”", name = name), blocks)
    }

    fn page(self: &Rc<Self>, compared: &Rc<Compared>) -> Leaf {
        let this = self;
        let [one, other] = &compared.names;
        let found = compared.found.borrow();
        let counts = List::ALL.map(|list| list.count(&found));
        let [first, second, different, moved] = counts;
        let differs = counts.iter().any(|count| *count > 0);
        let mut blocks = vec![shown_unread(&found.unread)];
        if !differs && found.unread.is_empty() {
            blocks.push(ui::note_in(say!("Both have the same files"), "good"));
        }
        blocks.push(ui::facts(vec![(
            say!("Files that are the same"),
            Cell::from(found.same),
        )]));
        if differs {
            let lists = vec![
                (List::First, say!("Only in “{name}”: {n}", name = one, n = first)),
                (List::Second, say!("Only in “{name}”: {n}", name = other, n = second)),
                (List::Different, say!("Different: {n}", n = different)),
                (List::Moved, say!("Elsewhere: {n}", n = moved)),
            ];
            let lists = lists.into_iter().map(|(list, label)| (list.id().to_owned(), label));
            let list = ui::choice(say!("Show"), compared.list.get().id(), lists.collect());
            let list = list.on_text(does!([compared] | id: String | {
                if let Some(list) = List::ALL.into_iter().find(|list| list.id() == id) {
                    compared.list.set(list);
                }
                Ok(())
            }));
            blocks.extend([list.into(), self.listed(compared, &found)]);
        }
        if !compared.is_sure.get() {
            let sure = does!([this, compared] || { this.make_sure(&compared).await });
            blocks.extend([
                ui::text(say!("Files with the same name, size and date count as the same.")),
                ui::button(say!("Compare every byte"), sure).icon("scan-search").into(),
            ]);
        }
        blocks.push(copy_button(compared, &found));
        ui::page(say!("“{one}” and “{other}”", one = one, other = other), blocks)
    }

    async fn make_sure(&self, compared: &Compared) -> Done {
        let found = followed(&compared.pair, true, &self.stay).await?;
        {
            let before = compared.found.borrow();
            // What the person doesn't want to have copied stays unticked. It can be in more rows or fewer now, as a folder
            // has one row if the other folder lacks all of it.
            let unwanted = before.missing.iter().flatten().filter(|row| !row.is_ticked.get());
            let unwanted: Vec<&str> = unwanted.map(|row| row.item.path.as_str()).collect();
            let is_unwanted = touching(&unwanted);
            for row in found.missing.iter().flatten() {
                row.is_ticked.set(!is_unwanted(&row.item.path));
            }
        }
        compared.list.set(compared.list.get().or_one_with_more(&found));
        compared.found.replace(found);
        compared.is_sure.set(true);
        Ok(())
    }

    /// The table that is chosen.
    fn listed(self: &Rc<Self>, compared: &Compared, found: &Differences) -> Block {
        match compared.list.get() {
            List::First => self.missing_table(compared, found, 0),
            List::Second => self.missing_table(compared, found, 1),
            List::Different => self.different_table(compared, found),
            List::Moved => self.moved_table(compared, found),
        }
    }

    fn missing_table(self: &Rc<Self>, compared: &Compared, found: &Differences, side: usize) -> Block {
        let this = self;
        let (Some(missing), Some(folder)) = (found.missing.get(side), compared.pair.get(side)) else {
            return Block::Nothing;
        };
        let folder = Folders::from(vec![(**folder).clone()]);
        let mut table = ui::table(missing.clone())
            .column(say!("Name"), |row: &Rc<Missing>| Cell::from(&*row.item))
            .column(say!("Folder"), |row| folder.shortened(row.item.parent()))
            .column(say!("Files"), |row| row.item.is_folder.then_some(row.files));
        if missing.iter().any(|row| row.elsewhere > 0) {
            let elsewhere = |row: &Rc<Missing>| (row.elsewhere > 0).then_some(row.elsewhere);
            table = table.column(say!("Of these elsewhere"), elsewhere);
        }
        // Those for which the table has no room stay as they are.
        let seen: Vec<Rc<Missing>> = missing.iter().take(MOST_ROWS).cloned().collect();
        let seen = Rc::new(seen);
        table
            .column_of("size", say!("Size"), |row| row.size)
            .column_of("date", say!("Changed"), |row| Cell::date(row.item.modified))
            .id(format!("missing {side}"))
            .pick(Pick::Many)
            .picked(|row| row.is_ticked.get())
            .on_change(does!([seen] | picked: Vec<Rc<Missing>> | {
                for row in &*seen {
                    row.is_ticked.set(false);
                }
                for row in picked {
                    row.is_ticked.set(true);
                }
                Ok(())
            }))
            .on_open(does!([this] | row: Rc<Missing> | { this.stay.open(&row.item.path).await }))
            .into()
    }

    /// Both files of each pair, one above the other.
    fn different_table(self: &Rc<Self>, compared: &Compared, found: &Differences) -> Block {
        let this = self;
        let rows = found.different.iter().flat_map(|[one, other]| {
            let is_newer = one.modified > other.modified;
            let is_older = one.modified < other.modified;
            [(one.clone(), 0, is_newer), (other.clone(), 1, is_older)]
        });
        let place = |(file, side, _): &(File, usize, bool)| {
            let folder = compared.pair.get(*side);
            folder.map_or_else(String::new, |folder| place_in(&folder.path, &file.path).to_owned())
        };
        ui::table(rows.collect())
            .column(say!("In"), |(_, side, _)| compared.names.get(*side).cloned())
            .column_of("size", say!("Size"), |(file, _, _)| file.size)
            .column_of("date", say!("Changed"), |(file, _, _)| Cell::date(file.modified))
            .column(say!("Age"), |(_, _, is_newer)| {
                is_newer.then(|| Cell::chip(say!("Newer")))
            })
            .id("different")
            .group(place)
            .on_open(does!([this] | row: (File, usize, bool) | { this.stay.open(&row.0.path).await }))
            .into()
    }

    fn moved_table(self: &Rc<Self>, compared: &Compared, found: &Differences) -> Block {
        let this = self;
        let [one_name, other_name] = &compared.names;
        let [one_folder, other_folder] = &compared.pair;
        ui::table(found.moved.clone())
            .column(one_name, |[file, _]| place_in(&one_folder.path, &file.path).to_owned())
            .column(other_name, |[_, file]| {
                place_in(&other_folder.path, &file.path).to_owned()
            })
            .column_of("size", say!("Size"), |[file, _]| file.size)
            .id("moved")
            .on_open(does!([this] | pair: Pair | { this.stay.open(&pair[0].path).await }))
            .into()
    }
}

/// The button that copies what is ticked into the other folder.
fn copy_button(compared: &Rc<Compared>, found: &Differences) -> Block {
    let side = match compared.list.get() {
        List::First => 0,
        List::Second => 1,
        List::Different | List::Moved => return Block::Nothing,
    };
    let rows = ticked(found, side);
    if rows.is_empty() {
        return Block::Nothing;
    }
    let copies = does!([compared] || { copy_missing(&compared, side).await });
    let button = ui::button(copies_to(&rows, &compared.names, side), copies);
    button.main().icon("copy").into()
}

/// "Copy 3 files (2 MB) to “Backup”".
fn copies_to(rows: &[Rc<Missing>], names: &[String; 2], side: usize) -> String {
    let files: usize = rows.iter().map(|row| row.files).sum();
    let bytes = format::size(rows.iter().map(|row| row.size).sum());
    let [one, other] = names;
    let name = if side == 0 { other } else { one };
    say!(
        "Copy {n} files ({size}) to “{name}”",
        n = files,
        size = bytes,
        name = name
    )
}

/// Has Glint copy what is ticked, as many at a time as a plan can have.
async fn copy_missing(compared: &Compared, side: usize) -> Done {
    // Something can have been unticked since the button was drawn.
    let rows = ticked(&compared.found.borrow(), side);
    let [one, other] = &compared.pair;
    let (from, to) = if side == 0 { (one, other) } else { (other, one) };
    for some in rows.chunks(MOST_STEPS) {
        let steps = some.iter().map(|row| Step::Copy {
            from: row.item.path.clone(),
            to: sidestep(row.item.parent(), &from.path, &to.path),
        });
        let steps: Vec<Step> = steps.collect();
        let done = plan::plan(&copies_to(some, &compared.names, side), &steps).await?;
        let done: Vec<&Rc<Missing>> = done.into_iter().filter_map(|number| some.get(number)).collect();
        if done.is_empty() {
            break;
        }
        let items: HashSet<&File> = done.iter().map(|row| &row.item).collect();
        let mut found = compared.found.borrow_mut();
        if let Some(missing) = found.missing.get_mut(side) {
            missing.retain(|row| !items.contains(&row.item));
        }
        found.same += done.iter().map(|row| row.files).sum::<usize>();
    }
    Ok(())
}
