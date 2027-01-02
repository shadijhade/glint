//! Goes through a folder with projects, and finds which there are and what their tools can make again.

use crate::builds::{self, Made, maker_of};
use crate::kinds::{is_code, kind_of, main_kinds};
use crate::paths::{self, folder_of, is_installed};
use crate::signs::Signs;
use glint_plugin::fault::Done;
use glint_plugin::files::{Finds, Item, find, item_at};
use glint_plugin::js;
use glint_plugin::letters::trimmed;
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::rc::Rc;
use std::sync::LazyLock;

/// A folder that a project's tools make again.
#[derive(Debug, Clone, PartialEq)]
pub struct Build {
    /// The folder.
    pub item: Item,
    /// What makes it.
    pub made: Made,
    /// Where the repository begins that it is in. There is nothing when that is above what was looked through.
    pub repository_at: Option<String>,
}

/// How the folder of a project has to do with a repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repository {
    /// It is one of its own.
    Own,
    /// It is a second folder that belongs to one.
    Worktree,
}

/// A project, or a folder that belongs to none and has something in it that can be made again.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// The folder that was looked through.
    pub root: Rc<Item>,
    /// Where it is.
    pub path: String,
    /// Whether it is a project.
    pub is_project: bool,
    /// What it is made with, as "Rust". There is nothing for a repository without code.
    pub kinds: Vec<&'static str>,
    /// What it has to do with a repository, when it has.
    pub repository: Option<Repository>,
    /// The folders of the repositories that are parts of it.
    pub submodules: Vec<String>,
    /// When the newest of its files was changed, in milliseconds since 1970. It is 0 when there are none.
    pub worked: f64,
    /// What its tools can make again.
    pub builds: Vec<Build>,
}

impl Found {
    fn new(root: &Rc<Item>, path: &str, repository: Option<Repository>) -> Self {
        Self {
            root: Rc::clone(root),
            path: path.to_owned(),
            is_project: true,
            kinds: Vec::new(),
            repository,
            submodules: Vec::new(),
            worked: 0.0,
            builds: Vec::new(),
        }
    }
}

/// What is known of a folder that was looked at.
#[derive(Debug, Default)]
struct Folder {
    signs: Signs,
    /// When the newest of the files in it was changed.
    newest: f64,
    /// What stands in the file ".git", which submodules and worktrees have where others have a folder.
    git_file: String,
}

impl Folder {
    /// Whether the files of a repository are here for a second time, so that two branches can be worked on.
    fn is_worktree(&self) -> bool {
        let last = self.git_file.rsplit_once('/');
        last.is_some_and(|(before, name)| !name.is_empty() && before.ends_with("/worktrees"))
    }

    /// Whether the folder has a repository that is a part of the one around it.
    fn is_submodule(&self) -> bool {
        let is_line = |line: &str| {
            let of_git = line.split_once(".git/").map(|(before, _)| before.len() + ".git".len());
            let within = of_git.and_then(|at| line.get(at..)).unwrap_or_default();
            let module = within.rsplit_once("/modules/");
            module.is_some_and(|(_, name)| !name.contains("/worktrees/"))
        };
        self.git_file.split(['\n', '\r', '\u{2028}', '\u{2029}']).any(is_line)
    }
}

/// The folders that were looked at, in the order in which something was found in them.
#[derive(Debug, Default)]
struct Folders {
    all: Vec<(Rc<str>, Folder)>,
    at: HashMap<Rc<str>, usize>,
    /// The one that was asked for last. What is in one folder comes in a row.
    last: usize,
}

impl Folders {
    fn get(&self, path: &str) -> Option<&Folder> {
        self.at.get(path).map(|at| &self.all[*at].1)
    }

    /// What is known of the folder at `path`, which is nothing at first.
    fn of(&mut self, path: &str) -> &mut Folder {
        if self.all.get(self.last).is_none_or(|(last, _)| **last != *path) {
            self.last = self.at.get(path).copied().unwrap_or_else(|| {
                let path: Rc<str> = path.into();
                self.at.insert(Rc::clone(&path), self.all.len());
                self.all.push((path, Folder::default()));
                self.all.len() - 1
            });
        }
        &mut self.all[self.last].1
    }

    fn has_git(&self, path: &str) -> bool {
        self.get(path).is_some_and(|folder| folder.signs.has_git())
    }

    /// Them all, a folder before what is in it.
    fn outwards(&self) -> Vec<&(Rc<str>, Folder)> {
        let mut all: Vec<_> = self.all.iter().collect();
        all.sort_by_cached_key(|(path, _)| js::length(path));
        all
    }
}

/// Folders in which nothing is the person's own work, though there can be thousands of files. See [`is_installed`].
const CLOSED: [&str; 4] = [".*", "node_modules", "site-packages", "AppData"];

/// The names of what a tool can make again. Glint doesn't look into folders that are called so, and this does where nothing
/// says that a tool made them.
static BUILDS: LazyLock<BTreeSet<&str>> = LazyLock::new(|| builds::names().collect());

/// After how many files somebody hears again how many there were.
const MANY: usize = 5_000;

/// Looks through one folder after another.
struct Looking {
    root: Rc<Item>,
    folders: Folders,
    count: usize,
}

impl Looking {
    /// Keeps what is below a `folder`, and adds to `suspects` what a tool may have made.
    async fn look_into(&mut self, folder: &Item, suspects: &mut Vec<Item>, seen: &impl AsyncFn(usize) -> Done) -> Done {
        // What there is on a drive beside that. A folder of a project can have such a name, too.
        let on_drive = self.root.parent().is_empty().then_some(paths::INSTALLED);
        let skip: Vec<&str> = CLOSED
            .into_iter()
            .chain(BUILDS.iter().copied())
            .chain(on_drive.into_iter().flatten())
            .collect();
        let finds = Finds {
            skip: &skip,
            ..Finds::default()
        };
        let mut found = find(folder, finds).await?;
        while let Some(item) = found.next().await? {
            self.count += 1;
            if self.count.is_multiple_of(MANY) {
                seen(self.count).await?;
            }
            // What a link leads to is somewhere else, and is found there.
            if item.is_link {
                continue;
            }
            let about = self.folders.of(item.parent());
            about.signs.note(&item);
            if !item.is_folder {
                about.newest = about.newest.max(item.modified);
                if item.name == ".git" {
                    about.git_file = begin(&item).await;
                }
            } else if BUILDS.contains(item.name.to_lowercase().as_str()) {
                suspects.push(item);
            }
        }
        Ok(())
    }

    /// What of the `suspects` a tool has made. What else there is of them is to be looked through, too.
    async fn tell_apart(&self, suspects: Vec<Item>, builds: &mut Vec<Build>, left: &mut VecDeque<Item>) -> Done {
        let nothing = Signs::default();
        for item in suspects {
            if is_installed(item.parent()) {
                continue;
            }
            // What is beside it is only known now, as the items come in no order.
            let beside = self.folders.get(item.parent()).map_or(&nothing, |folder| &folder.signs);
            if let Some(made) = maker_of(&item, beside).await? {
                let repository = nearest(item.parent(), &self.root, |path| self.folders.has_git(path));
                builds.push(Build {
                    made,
                    repository_at: repository.map(str::to_owned),
                    item,
                });
            } else if !is_installed(&item.path) {
                // A folder of the person's own can be called "build", too.
                left.push_back(item);
            }
        }
        Ok(())
    }
}

/// Finds what is below the folder `root`. `seen` is called now and then with how many files that were so far.
pub async fn scan(root: &Rc<Item>, seen: impl AsyncFn(usize) -> Done) -> Done<Vec<Found>> {
    let mut looking = Looking {
        root: Rc::clone(root),
        folders: Folders::default(),
        count: 0,
    };
    let (mut builds, mut left) = (Vec::new(), VecDeque::new());
    let mut suspects = Vec::new();
    looking.look_into(root, &mut suspects, &seen).await?;
    looking.tell_apart(suspects, &mut builds, &mut left).await?;
    while let Some(folder) = left.pop_front() {
        let mut suspects = Vec::new();
        // A search passes over the folders that nobody can read. So does this where it goes on in one of them, but not where
        // the whole drive was unplugged: nothing that was known of it may be forgotten.
        if let Err(fault) = looking.look_into(&folder, &mut suspects, &seen).await
            && (!fault.is_for_person() || item_at(&root.path).await?.is_none())
        {
            return Err(fault);
        }
        looking.tell_apart(suspects, &mut builds, &mut left).await?;
    }
    Ok(sorted(root, &looking.folders, builds))
}

/// How a text file begins. One that can't be read is as good as empty.
async fn begin(file: &Item) -> String {
    let bytes = file.bytes_from(0, Some(4_096)).await.unwrap_or_default();
    trimmed(&js::from_utf8(&bytes)).to_owned()
}

/// What was found, by its paths.
#[derive(Default)]
struct Owners {
    all: Vec<Found>,
    at: HashMap<String, usize>,
}

impl Owners {
    fn add(&mut self, found: Found) -> usize {
        let at = self.all.len();
        self.at.insert(found.path.clone(), at);
        self.all.push(found);
        at
    }

    /// What something at `path` belongs to.
    fn of(&self, path: &str, root: &Item) -> Option<usize> {
        let owner = nearest(path, root, |above| self.at.contains_key(above))?;
        self.at.get(owner).copied()
    }
}

/// Puts together which `folders` and `builds` are of one project.
fn sorted(root: &Rc<Item>, folders: &Folders, mut builds: Vec<Build>) -> Vec<Found> {
    let mut owners = projects_in(root, folders);
    builds.sort_by_cached_key(|build| js::length(&build.item.path));
    for build in builds {
        let parent = build.item.parent();
        let owner = owners.of(parent, root).unwrap_or_else(|| {
            owners.add(Found {
                is_project: false,
                ..Found::new(root, parent, None)
            })
        });
        owners.all[owner].builds.push(build);
    }
    let mut kinds: Vec<Vec<(&str, usize)>> = vec![Vec::new(); owners.all.len()];
    for (path, folder) in &folders.all {
        let Some(at) = owners.of(path, root) else { continue };
        let owner = &mut owners.all[at];
        owner.worked = owner.worked.max(folder.newest);
        if let Some(kind) = kind_of(&folder.signs) {
            let below = path.get(owner.path.len()..).unwrap_or_default();
            kinds[at].push((kind, below.split('\\').count()));
        }
    }
    for (owner, each) in owners.all.iter_mut().zip(kinds) {
        owner.kinds = main_kinds(each);
    }
    owners.all
}

/// The projects. One in another is a part of that, unless it is a repository of its own.
fn projects_in(root: &Rc<Item>, folders: &Folders) -> Owners {
    let mut owners = Owners::default();
    for (path, folder) in folders.outwards() {
        match owners.of(path, root) {
            Some(owner) if folder.is_submodule() => owners.all[owner].submodules.push((**path).to_owned()),
            _ if folder.signs.has_git() => {
                let repository = if folder.is_worktree() {
                    Repository::Worktree
                } else {
                    Repository::Own
                };
                owners.add(Found::new(root, path, Some(repository)));
            }
            None if **path != *root.path && is_code(&folder.signs) && !is_installed(path) => {
                owners.add(Found::new(root, path, None));
            }
            _ => {}
        }
    }
    // One stray package.json beside all projects doesn't make a single one of them, so this comes last.
    if owners.all.is_empty() && folders.get(&root.path).is_some_and(|folder| is_code(&folder.signs)) {
        owners.add(Found::new(root, &root.path, None));
    }
    owners
}

/// The first folder that `is` what is looked for, from the one at `path` up to `root`.
fn nearest<'a>(path: &'a str, root: &Item, is: impl Fn(&str) -> bool) -> Option<&'a str> {
    let mut at = path;
    while at.len() >= root.path.len() {
        if is(at) {
            return Some(at);
        }
        at = folder_of(at);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(git_file: &str) -> Folder {
        Folder {
            git_file: git_file.to_owned(),
            ..Folder::default()
        }
    }

    #[test]
    fn a_file_of_git_says_whether_the_repository_is_a_part_or_a_second_folder() {
        let part = with("gitdir: ../.git/modules/vendor/zlib");
        assert!(part.is_submodule() && !part.is_worktree());
        let second = with("gitdir: D:/Code/shop/.git/worktrees/shop-next");
        assert!(second.is_worktree() && !second.is_submodule());
        // That of a part.
        let both = with("gitdir: D:/Code/shop/.git/modules/zlib/worktrees/next");
        assert!(both.is_worktree() && !both.is_submodule());
        let nested = with("gitdir: ../../.git/modules/vendor/modules/worktrees/more");
        assert!(nested.is_submodule());
        for text in [
            "",
            "gitdir: D:/Code/shop.git",
            "gitdir: x/modules/y/.git/z",
            "a.git/\nmodules/x",
        ] {
            assert!(!with(text).is_submodule() && !with(text).is_worktree(), "{text}");
        }
    }

    #[test]
    fn folders_keep_the_order_in_which_something_was_found_in_them() {
        let mut folders = Folders::default();
        for path in [r"D:\b", r"D:\a\c", r"D:\b", r"D:\a"] {
            folders.of(path).newest += 1.0;
        }
        let all: Vec<(&str, f64)> = folders
            .all
            .iter()
            .map(|(path, folder)| (&**path, folder.newest))
            .collect();
        assert_eq!(all, [(r"D:\b", 2.0), (r"D:\a\c", 1.0), (r"D:\a", 1.0)]);
        let outwards: Vec<&str> = folders.outwards().iter().map(|(path, _)| &**path).collect();
        assert_eq!(outwards, [r"D:\b", r"D:\a", r"D:\a\c"]);
    }
}
