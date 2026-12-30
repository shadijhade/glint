//! What a folder and those in it take up on the disk, where the index can't say: Glint's own walk, which reads every
//! file's size and what it takes up in one pass over the folders. pdu's engine, which measures the sizes alone, has the
//! latter on other systems only.

use super::Node;
use glint_model::num::nearest_f32;
use glint_model::paths::into_text;
use glint_win::files::SizedScan;
use rayon::prelude::*;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// What is measured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Wanted {
    /// The folder's own total and that of each folder right in it: their sizes, and what they take up on the disk. A file
    /// with several names counts once in every folder that has one of them, as the index counts it.
    Folders,
    /// What the folder and those in it take up on the disk, a file once: under the name that is closest to the top.
    Map {
        /// How many levels down the items are named.
        depth: u32,
        /// The part of the whole under which an item is left out.
        min_ratio: f32,
    },
}

impl Wanted {
    /// The words of the worker's command line for this.
    pub(super) fn args(self) -> Vec<String> {
        match self {
            Self::Folders => vec!["folders".into()],
            Self::Map { depth, min_ratio } => vec!["map".into(), depth.to_string(), min_ratio.to_string()],
        }
    }

    /// What the worker's command line asks for, taken off the front of it.
    pub(super) fn of_args(args: &mut impl Iterator<Item = OsString>) -> Option<Self> {
        match args.next()?.to_str()? {
            "folders" => Some(Self::Folders),
            "map" => Some(Self::Map {
                depth: args.next()?.to_str()?.parse().ok()?,
                min_ratio: super::ratio(&args.next()?)?,
            }),
            _ => None,
        }
    }
}

/// A folder or file that the answer names.
struct Item {
    /// Where the folder it is in stands among the items. The top's own is itself.
    parent: usize,
    name: OsString,
    /// Of all files in it, each by every name it has.
    size: u64,
    /// Of all files in it that count for it.
    on_disk: u64,
}

/// A folder that wasn't read yet.
struct Unread {
    path: PathBuf,
    /// The item that its files count for: its own, or that of the last folder above it that has one.
    item: usize,
}

/// What a file that its volume numbers takes up on the disk, and the item that it counts for. A file with several names
/// has one number under all of them.
#[derive(Clone, Copy)]
struct Numbered {
    number: u128,
    item: usize,
    on_disk: u64,
}

/// A file that the answer names.
struct File {
    name: OsString,
    size: u64,
    on_disk: u64,
    number: Option<u128>,
}

/// What is in one folder.
#[derive(Default)]
struct Inside {
    folders: Vec<OsString>,
    /// Its files, where they are named.
    files: Vec<File>,
    /// The size of its files, and what those without a number take up, where they aren't named.
    size: u64,
    on_disk: u64,
    /// The numbers of the others, each with what it takes up.
    numbered: Vec<(u128, u64)>,
}

/// What is in the folder at `path`, with its files by name when they are `named`. What can't be read is left out.
fn read(path: &Path, named: bool) -> Inside {
    let mut inside = Inside::default();
    let Ok(mut scan) = SizedScan::open(path) else {
        return inside;
    };
    while let Some(Ok(entry)) = scan.next_entry() {
        if entry.is_folder() {
            if !entry.is_dot() && !entry.is_link() {
                inside.folders.push(entry.name());
            }
            continue;
        }
        if named {
            inside.files.push(File {
                name: entry.name(),
                size: entry.size(),
                on_disk: entry.on_disk(),
                number: entry.number(),
            });
            continue;
        }
        inside.size += entry.size();
        match entry.number() {
            // Counted once or not, it takes up nothing.
            _ if entry.on_disk() == 0 => {}
            Some(number) => inside.numbered.push((number, entry.on_disk())),
            None => inside.on_disk += entry.on_disk(),
        }
    }
    inside
}

/// Measures the folder at `top`. What can't be read counts as nothing.
pub(super) fn measure(top: &Path, wanted: Wanted) -> Node {
    let mut items = vec![Item {
        parent: 0,
        name: top.as_os_str().to_owned(),
        size: 0,
        on_disk: 0,
    }];
    let mut numbered = Vec::new();
    let mut unread = vec![Unread {
        path: top.to_path_buf(),
        item: 0,
    }];
    // Level by level, so that what is closest to the top always comes first, however the threads share the work.
    for level in 0u32.. {
        if unread.is_empty() {
            break;
        }
        let (names_folders, names_files) = match wanted {
            Wanted::Folders => (level == 0, false),
            Wanted::Map { depth, .. } => (level < depth, level < depth),
        };
        let read: Vec<Inside> = unread
            .par_iter()
            .map(|folder| read(&folder.path, names_files))
            .collect();
        let mut next = Vec::new();
        for (folder, inside) in unread.into_iter().zip(read) {
            items[folder.item].size += inside.size;
            items[folder.item].on_disk += inside.on_disk;
            numbered.extend(inside.numbered.into_iter().map(|(number, on_disk)| Numbered {
                number,
                item: folder.item,
                on_disk,
            }));
            for file in inside.files {
                let item = items.len();
                let is_numbered = file.number.is_some();
                numbered.extend(file.number.map(|number| Numbered {
                    number,
                    item,
                    on_disk: file.on_disk,
                }));
                items.push(Item {
                    parent: folder.item,
                    name: file.name,
                    size: file.size,
                    on_disk: if is_numbered { 0 } else { file.on_disk },
                });
            }
            for name in inside.folders {
                let path = folder.path.join(&name);
                let item = if names_folders {
                    items.push(Item {
                        parent: folder.item,
                        name,
                        size: 0,
                        on_disk: 0,
                    });
                    items.len() - 1
                } else {
                    folder.item
                };
                next.push(Unread { path, item });
            }
        }
        unread = next;
    }
    match wanted {
        Wanted::Folders => folders(items, numbered),
        Wanted::Map { min_ratio, .. } => map(items, numbered, min_ratio),
    }
}

/// The answer to [`Wanted::Folders`].
fn folders(mut items: Vec<Item>, mut numbered: Vec<Numbered>) -> Node {
    numbered.par_sort_unstable_by_key(|file| (file.number, file.item));
    let mut total: u64 = items.iter().map(|item| item.on_disk).sum();
    for names in numbered.chunk_by(|a, b| a.number == b.number) {
        total += names[0].on_disk;
        for once in names.chunk_by(|a, b| a.item == b.item) {
            items[once[0].item].on_disk += once[0].on_disk;
        }
    }
    let size = items.iter().map(|item| item.size).sum();
    let mut items = items.into_iter();
    let top = items.next().map(|top| into_text(top.name)).unwrap_or_default();
    Node {
        size,
        name: top,
        children: items
            .map(|item| Node {
                size: item.size,
                name: into_text(item.name),
                children: Vec::new(),
                on_disk: Some(item.on_disk),
            })
            .collect(),
        on_disk: Some(total),
    }
}

/// The answer to [`Wanted::Map`]. Each node's size is what it takes up on the disk.
fn map(mut items: Vec<Item>, mut numbered: Vec<Numbered>, min_ratio: f32) -> Node {
    // The names of a file stay in the order they were found in, the closest to the top first.
    numbered.par_sort_by_key(|file| file.number);
    for names in numbered.chunk_by(|a, b| a.number == b.number) {
        items[names[0].item].on_disk += names[0].on_disk;
    }
    // Every item comes after the folder it is in.
    for at in (1..items.len()).rev() {
        let (parent, on_disk) = (items[at].parent, items[at].on_disk);
        items[parent].on_disk += on_disk;
    }
    let least = nearest_f32(items[0].on_disk) * min_ratio;
    let node = |item: Item, children: Vec<Node>| Node {
        size: item.on_disk,
        name: into_text(item.name),
        children,
        on_disk: None,
    };
    let mut inside: Vec<Vec<Node>> = items.iter().map(|_| Vec::new()).collect();
    let below = items.split_off(1);
    for (at, item) in below.into_iter().enumerate().rev() {
        let (parent, children) = (item.parent, std::mem::take(&mut inside[at + 1]));
        // A folder takes up at least what is in it does, so that no item is kept without its own.
        if item.on_disk > 0 && nearest_f32(item.on_disk) >= least {
            inside[parent].push(node(item, children));
        }
    }
    node(items.swap_remove(0), inside.swap_remove(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;

    /// A folder for one test with files of these lengths, and what it takes up on the disk by each file's own account.
    fn sample(name: &str, files: &[(&str, usize)]) -> Scratch {
        let scratch = Scratch::new(name);
        for (file, length) in files {
            let file = scratch.path().join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, vec![7; *length]).unwrap();
        }
        scratch
    }

    /// What the file takes up, as Windows says when it is asked for itself.
    fn taken(scratch: &Scratch, file: &str) -> u64 {
        glint_win::files::on_disk(&scratch.path().join(file)).unwrap()
    }

    /// What `node` holds: names, sizes and what is taken up on the disk, in the order of the names.
    fn inside(node: &Node) -> Vec<(&str, u64, Option<u64>)> {
        let mut inside: Vec<_> = node
            .children
            .iter()
            .map(|child| (child.name.as_str(), child.size, child.on_disk))
            .collect();
        inside.sort_unstable();
        inside
    }

    #[test]
    fn folders_have_their_sizes_and_what_they_take_up_with_a_file_once_in_each() {
        let files = [
            ("a/one.bin", 30_000),
            ("a/deep/two.bin", 5_000),
            ("b/three.bin", 9_000),
            ("top.bin", 700),
        ];
        let scratch = sample("on-disk-folders", &files);
        std::fs::create_dir(scratch.path().join("empty")).unwrap();
        // Three more names of one file: beside it, deeper in the same folder, and in the other one.
        for name in ["a/again.bin", "a/deep/again.bin", "b/again.bin"] {
            std::fs::hard_link(scratch.path().join("a/one.bin"), scratch.path().join(name)).unwrap();
        }
        let [one, two, three, top] = files.map(|(file, _)| taken(&scratch, file));
        let found = measure(scratch.path(), Wanted::Folders);
        assert_eq!(
            inside(&found),
            [
                ("a", 95_000, Some(one + two)),
                ("b", 39_000, Some(one + three)),
                ("empty", 0, Some(0)),
            ]
        );
        assert_eq!((found.size, found.on_disk), (134_700, Some(one + two + three + top)));
        // As the window reads it, what is taken up in the order of the sizes.
        let json = serde_json::to_string(&serde_json::json!({ "tree": found })).unwrap();
        let read = super::super::parse(&json).unwrap();
        let Some(super::super::SizesOnDisk::Known { total, sizes }) = read.on_disk else {
            panic!("it is known: {json}");
        };
        assert_eq!((read.total, total), (134_700, one + two + three + top));
        let mut read: Vec<_> = read.sizes.into_iter().zip(sizes).collect();
        read.sort_unstable();
        assert_eq!(read[0], (("a".to_string(), 95_000), one + two));
    }

    #[test]
    fn a_map_has_a_file_at_its_name_closest_to_the_top_and_leaves_out_the_small_ones() {
        let files = [
            ("a/deep/below/big.bin", 90_000),
            ("a/deep/mid.bin", 40_000),
            ("b/other.bin", 50_000),
            ("small.bin", 3_000),
        ];
        let scratch = sample("on-disk-map", &files);
        std::fs::hard_link(
            scratch.path().join("a/deep/below/big.bin"),
            scratch.path().join("b/big.bin"),
        )
        .unwrap();
        let [big, mid, other, small] = files.map(|(file, _)| taken(&scratch, file));
        let map = |depth, min_ratio| measure(scratch.path(), Wanted::Map { depth, min_ratio });
        let sizes = |node: &Node| -> Vec<(String, u64)> {
            inside(node)
                .into_iter()
                .map(|(name, size, _)| (name.to_string(), size))
                .collect()
        };
        // Two levels, everything named: `below` is under them, and big.bin is at its other name.
        let found = map(2, 0.0);
        assert_eq!(found.size, big + mid + other + small);
        assert_eq!(
            sizes(&found),
            [
                ("a".to_string(), mid),
                ("b".to_string(), big + other),
                ("small.bin".to_string(), small)
            ]
        );
        let of = |name: &str| found.children.iter().find(|child| child.name == name).unwrap();
        assert_eq!(sizes(of("a")), [("deep".to_string(), mid)]);
        assert_eq!(
            sizes(of("b")),
            [("big.bin".to_string(), big), ("other.bin".to_string(), other)]
        );
        // One level, and only what is a tenth of the whole or more.
        let found = map(1, 0.1);
        assert_eq!(sizes(&found), [("a".to_string(), mid), ("b".to_string(), big + other)]);
        assert!(found.children.iter().all(|child| child.children.is_empty()));
    }

    #[test]
    fn links_to_folders_arent_followed_and_whats_missing_is_nothing() {
        let scratch = sample("on-disk-links", &[("real/a.bin", 9_000)]);
        glint_win::files::make_junction(&scratch.path().join("link"), &scratch.path().join("real")).unwrap();
        let found = measure(scratch.path(), Wanted::Folders);
        assert_eq!(inside(&found), [("real", 9_000, Some(taken(&scratch, "real/a.bin")))]);
        let gone = measure(&scratch.path().join("gone"), Wanted::Folders);
        assert_eq!((gone.size, gone.on_disk, gone.children.len()), (0, Some(0), 0));
    }
}
