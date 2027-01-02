//! Looks at what is to be put in order: the files and folders there, which folders are empty or only around a single file,
//! and which files are copies of others.

use super::kinds::original_of;
use super::names::{is_protected, is_protected_folder, name_at, parent_of, plain};
use super::{Folders, Scope, Skipped, Wrapper};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Item, item_at};
use glint_plugin::{run, say};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// The largest file whose bytes are compared with those of another one: 128 MB.
const LARGEST: f64 = 134_217_728.0;

/// How many folders around a file are seen as one wrapper.
const DEEPEST: usize = 4;

/// How many folders are looked into at the most.
const MOST_FOLDERS: usize = 200;

/// What is looked for.
#[derive(Debug, Clone, Copy, Default)]
pub struct Looks {
    /// Whether hidden files are put in order too.
    pub at_hidden: bool,
    /// Whether files are compared with what they are called copies of.
    pub at_copies: bool,
    /// Whether the folders are looked into.
    pub into_folders: bool,
}

/// Something that came to nothing, unless the person has stopped it. The others don't matter here.
fn unless_stopped<T>(came: Done<T>) -> Done<Option<T>> {
    match came {
        Err(Fault::Stopped) => Err(Fault::Stopped),
        came => Ok(came.ok()),
    }
}

impl Scope {
    fn skip(&mut self, item: &Rc<Item>, why: String) {
        self.skipped.push(Skipped {
            item: Rc::clone(item),
            why,
        });
    }

    fn skip_link(&mut self, item: &Rc<Item>) {
        self.skip(item, say!("Symbolic link or shortcut folder"));
    }

    /// Takes a file in, unless it is there already.
    fn add_file(&mut self, item: Item, looks: Looks, seen: &mut HashSet<String>) {
        let item = Rc::new(item);
        if item.is_link {
            self.skip_link(&item);
        } else if item.is_hidden && !looks.at_hidden {
            self.skip(&item, say!("Hidden file"));
        } else if seen.insert(item.path.to_lowercase()) {
            self.files.push(item);
        }
    }

    /// Takes in what is in a folder, and gives the folders there.
    async fn add_folder(&mut self, folder: &Rc<Item>, looks: Looks, seen: &mut HashSet<String>) -> Done<Vec<Rc<Item>>> {
        if folder.is_link {
            self.skip_link(folder);
            return Ok(Vec::new());
        }
        let entries = match folder.list().await {
            Err(fault) if fault.is_for_person() => {
                self.skip(folder, fault.to_string());
                return Ok(Vec::new());
            }
            came => came?,
        };
        let is_base = folder.path.to_lowercase() == self.base.to_lowercase();
        let mut folders = Vec::new();
        for entry in entries {
            if !entry.is_folder {
                self.add_file(entry, looks, seen);
                continue;
            }
            let entry = Rc::new(entry);
            if entry.is_link {
                self.skip_link(&entry);
            } else if !entry.is_hidden || looks.at_hidden {
                if is_base {
                    self.folders.add(&entry.name);
                }
                folders.push(entry);
            }
        }
        Ok(folders)
    }

    /// Takes in what the person has chosen one by one, and gives the folders among that.
    async fn add_chosen(&mut self, chosen: &[Item], looks: Looks, seen: &mut HashSet<String>) -> Done<Vec<Rc<Item>>> {
        let mut folders = Vec::new();
        for item in chosen {
            if !item.is_folder {
                self.add_file(item.clone(), looks, seen);
                continue;
            }
            let item = Rc::new(item.clone());
            if item.is_link {
                self.skip_link(&item);
            } else if !item.is_hidden || looks.at_hidden {
                self.folders.add(&item.name);
                folders.push(item);
            }
        }
        // What is beside them is there only so that a folder isn't made in another case. It can be that nobody may look.
        if !self.base.is_empty()
            && let Some(Some(base)) = unless_stopped(item_at(&self.base).await)?
            && base.is_folder
            && let Some(beside) = unless_stopped(base.list().await)?
        {
            for item in beside.iter().filter(|item| item.is_folder && !item.is_link) {
                self.folders.add(&item.name);
            }
        }
        Ok(folders)
    }

    /// Looks into folders for such as are empty, or only around a single file.
    async fn look_into(&mut self, folders: &[Rc<Item>], looks: Looks) -> Done {
        for folder in folders.iter().take(MOST_FOLDERS) {
            if is_protected_folder(&folder.name) {
                continue;
            }
            match inside_of(folder, looks.at_hidden).await? {
                Inside::Nothing => self.empty.push(Rc::clone(folder)),
                Inside::One { inner, depth } => self.wrappers.push(Wrapper {
                    folder: Rc::clone(folder),
                    inner: Rc::new(inner),
                    depth,
                }),
                Inside::Much => {}
            }
        }
        Ok(())
    }
}

/// What is in a folder.
enum Inside {
    Nothing,
    /// A file, in so many folders.
    One {
        inner: Item,
        depth: usize,
    },
    Much,
}

async fn inside_of(folder: &Item, has_hidden: bool) -> Done<Inside> {
    let mut folder = folder.clone();
    for depth in 1..=DEEPEST {
        let Some(mut entries) = unless_stopped(folder.list().await)? else {
            return Ok(Inside::Much);
        };
        if entries.is_empty() && depth == 1 {
            return Ok(Inside::Nothing);
        }
        // Something hidden can be what a tool keeps there.
        let is_open = has_hidden || entries.iter().all(|entry| !entry.is_hidden);
        let Some(only) = entries.pop().filter(|_| is_open && entries.is_empty()) else {
            return Ok(Inside::Much);
        };
        let is_protected = if only.is_folder {
            is_protected_folder(&only.name)
        } else {
            is_protected(&only.name)
        };
        if only.is_link || is_protected {
            return Ok(Inside::Much);
        }
        if !only.is_folder {
            return Ok(Inside::One { inner: only, depth });
        }
        folder = only;
    }
    Ok(Inside::Much)
}

/// Looks at what was chosen: folders, or files that lie together. `tells` how far it is.
pub async fn scope_of<F: Future<Output = Done>>(
    chosen: &[Item],
    looks: Looks,
    tells: impl Fn(String) -> F,
) -> Done<Scope> {
    let first = chosen
        .first()
        .ok_or_else(|| Fault::broken("There is nothing to put in order"))?;
    let is_selection = chosen.iter().any(|item| !item.is_folder);
    let base = if is_selection {
        parent_of(&first.path)
    } else {
        first.path.clone()
    };
    let name = name_at(&base);
    let mut scope = Scope {
        base_name: if name.is_empty() { base.clone() } else { name },
        base: base.into(),
        is_selection,
        files: Vec::new(),
        folders: Folders::default(),
        wrappers: Vec::new(),
        empty: Vec::new(),
        copies: HashMap::new(),
        skipped: Vec::new(),
    };
    let (mut seen, mut folders) = (HashSet::new(), Vec::new());
    if is_selection {
        folders = scope.add_chosen(chosen, looks, &mut seen).await?;
    } else {
        for folder in chosen {
            folders.extend(scope.add_folder(&Rc::new(folder.clone()), looks, &mut seen).await?);
        }
    }
    if looks.into_folders {
        scope.look_into(&folders, looks).await?;
    }
    if looks.at_copies {
        scope.copies = copies_in(&scope.files, tells).await?;
    }
    Ok(scope)
}

/// What the bytes of files come to, each asked for once.
#[derive(Default)]
struct Sums(HashMap<String, String>);

impl Sums {
    async fn of(&self, item: &Item) -> Done<Option<String>> {
        match self.0.get(&item.path) {
            Some(known) => Ok(Some(known.clone())),
            None => unless_stopped(item.hash(0, None).await),
        }
    }

    /// Whether two files have the same bytes.
    async fn are_same(&mut self, one: &Item, other: &Item) -> Done<bool> {
        let (first, second) = run::both(self.of(one), self.of(other)).await;
        let (first, second) = (first?, second?);
        let is_same = first.is_some() && first == second;
        for (item, sum) in [(one, first), (other, second)] {
            if let Some(sum) = sum {
                self.0.insert(item.path.clone(), sum);
            }
        }
        Ok(is_same)
    }
}

/// Files that are called like copies and have the same bytes as their originals, by their paths, with the names of those.
async fn copies_in<F: Future<Output = Done>>(
    files: &[Rc<Item>],
    tells: impl Fn(String) -> F,
) -> Done<HashMap<String, String>> {
    let place = |folder: &str, name: &str| format!("{}\\{}", folder.to_lowercase(), name.to_lowercase());
    let by_name: HashMap<String, &Rc<Item>> = files
        .iter()
        .map(|file| (place(file.parent(), &file.name), file))
        .collect();
    let can_be_read = |item: &Item| !item.is_online && item.size <= LARGEST;
    let (mut sums, mut copies) = (Sums::default(), HashMap::new());
    for file in files {
        if !can_be_read(file) {
            continue;
        }
        let Some(name) = original_of(file) else { continue };
        let original = match by_name.get(&place(file.parent(), &name)) {
            Some(known) => Some(Item::clone(known)),
            None => match file.beside(&name) {
                Ok(beside) => unless_stopped(item_at(&beside.path).await)?
                    .flatten()
                    .filter(|item| !item.is_folder && !item.is_link),
                Err(_) => None,
            },
        };
        let is_other = |item: &Item| {
            let is_as_large = item.size.total_cmp(&file.size).is_eq();
            is_as_large && plain(&item.path) != plain(&file.path)
        };
        let Some(original) = original.filter(is_other) else {
            continue;
        };
        tells(say!("Comparing {name}", name = &file.name)).await?;
        // Two names of one file aren't copies: with one of them gone, nothing is won.
        let (own, its) = run::both(file.identity(), original.identity()).await;
        if let (Some(own), Some(its)) = (unless_stopped(own)?, unless_stopped(its)?)
            && own.id == its.id
        {
            continue;
        }
        if can_be_read(&original) && sums.are_same(file, &original).await? {
            copies.insert(file.path.clone(), original.name.clone());
        }
    }
    Ok(copies)
}
