//! What is in the folders on screen, for their pictures: a folder's first pictures stand in its pocket.
//!
//! The grid says which folders it shows ([`FolderCovers::show`]). Each is looked into once, when nothing else wants the
//! disk, and what stands for it is kept while the folder has the date it had. A listing read again has the folders in
//! it looked into again, since a photo turned in place leaves its folder's date alone; what was known shows meanwhile.
//! The pictures are the tiles' own service's, asked for at the tiles' size: a folder that is opened has them at once.

use super::thumbnail::{Look, Lru, Thumbnails};
use crate::art::Print;
use crate::components::row_facts::on_this_disk;
use crate::explorer::Explorer;
use crate::kit::prelude::*;
use glint_model::covers::{CoverSort, Covers};
use glint_model::entries::{FileEntry, attr, is_online_only};
use glint_model::paths::server_alone;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

/// How many folders' covers are kept.
const KEPT: usize = 2000;

/// How long a print takes to come out of its folder.
const RISE: Duration = Duration::from_millis(320);

/// What stands for a folder, and when that was found.
struct Kept {
    covers: Covers,
    /// The folder's date then.
    modified: i64,
    /// Which reading of the grid's listing it was found under.
    reading: u64,
}

/// What stands for the folders that a grid shows, as far as it is known.
pub(super) struct FolderCovers {
    explorer: Entity<Explorer>,
    kept: Lru<PathBuf, Kept>,
    /// The folders being looked into. Dropping one's task spares the disk the look if its turn hasn't come.
    looking: HashMap<PathBuf, Task<()>>,
    /// Goes up when the grid's listing is read.
    reading: u64,
    /// The folders shown last, as the grid has them, and the reading they were shown under.
    shown: Option<(u64, u64)>,
}

/// The size pictures are asked for at: a tile's, at the window's scale.
#[derive(Clone, Copy)]
pub(super) struct PrintSize {
    pub square: f32,
    pub scale: f32,
}

/// How a file that stands for a folder has its picture.
enum Standing {
    Here(Print),
    /// It was asked for and isn't in yet.
    Coming,
    /// It wasn't asked for, or has none for now: it is only online.
    Unknown,
}

impl FolderCovers {
    pub(super) fn new(explorer: Entity<Explorer>) -> Self {
        FolderCovers {
            explorer,
            kept: Lru::new(),
            looking: HashMap::new(),
            reading: 0,
            shown: None,
        }
    }

    /// The grid's listing was read: the folders in it are looked into again as they are shown.
    pub(super) fn listed(&mut self) {
        self.reading += 1;
    }

    /// The grid went off the screen: nothing more is looked into for it.
    pub(super) fn pause(&mut self) {
        self.looking.clear();
        self.shown = None;
    }

    /// The grid shows `folders` now, and no others; `rows` tells one set of rows from another, so the frames that show
    /// the same ones do nothing. The new ones are looked into, and the ones gone out of sight aren't any more.
    pub(super) fn show<'a>(&mut self, rows: u64, folders: impl Iterator<Item = &'a FileEntry>, cx: &mut Context<Self>) {
        if self.shown.replace((rows, self.reading)) == Some((rows, self.reading)) {
            return;
        }
        let mut before = std::mem::take(&mut self.looking);
        for folder in folders.filter(|folder| is_looked_into(folder)) {
            if self.explorer.read(cx).known_id_of(&folder.path).is_some() {
                // Documents, Pictures…: they keep a picture of their own.
                continue;
            }
            if let Some(looking) = before.remove(&folder.path) {
                self.looking.insert(folder.path.clone(), looking);
            } else if self.is_known(folder) {
                self.kept.touch(&folder.path);
            } else {
                self.look_into(folder, cx);
            }
        }
        while self.kept.len() > KEPT && self.kept.pop_oldest(|_, _| false).is_some() {}
    }

    /// Whether what stands for `folder` is known, as the folder is now.
    fn is_known(&self, folder: &FileEntry) -> bool {
        let kept = self.kept.get(&folder.path);
        kept.is_some_and(|kept| (kept.modified, kept.reading) == (folder.modified, self.reading))
    }

    fn look_into(&mut self, folder: &FileEntry, cx: &mut Context<Self>) {
        let finding = self.explorer.read(cx).covers_of(&folder.path);
        let (path, modified, reading) = (folder.path.clone(), folder.modified, self.reading);
        let looking = cx.spawn(async move |this, cx| {
            let covers = finding.await;
            this.update(cx, |this, cx| {
                if let Some(looking) = this.looking.remove(&path) {
                    // This very task, which ends here by itself.
                    looking.detach();
                }
                let known = this.kept.get(&path).map(|kept| kept.covers.files.as_slice());
                let changed = known.unwrap_or_default() != covers.files;
                let kept = Kept {
                    covers,
                    modified,
                    reading,
                };
                this.kept.insert(path, kept);
                if changed {
                    cx.notify();
                }
            })
            .ok();
        });
        self.looking.insert(folder.path.clone(), looking);
    }

    /// The files that stand for `folder`, the one in front first, each with how its picture stands: the first of its
    /// covers that have a picture, or may have one.
    fn standing<'a>(
        &'a self,
        folder: &FileEntry,
        thumbs: &'a Thumbnails,
        size: PrintSize,
        rises: Duration,
    ) -> impl Iterator<Item = (&'a FileEntry, Standing)> {
        let covers = self.kept.get(&folder.path).map(|kept| &kept.covers);
        covers.into_iter().flat_map(move |covers| {
            let down = seen_at(covers.sort);
            let standing = move |file| Some((file, standing_of(file, thumbs, size, rises, down)?));
            covers.files.iter().filter_map(standing).take(covers.shown())
        })
    }

    /// The files whose pictures show `folder`.
    pub(super) fn files<'a>(
        &'a self,
        folder: &FileEntry,
        thumbs: &'a Thumbnails,
        size: PrintSize,
    ) -> impl Iterator<Item = &'a FileEntry> {
        self.standing(folder, thumbs, size, Duration::ZERO)
            .map(|(file, _)| file)
    }

    /// The pictures that stand in `folder` now, the one in front first. With `still` one is there all at once when it
    /// comes, and otherwise rises out of the folder: the view that draws it must draw on while [`Print::out`] is under 1.
    pub(super) fn prints(&self, folder: &FileEntry, thumbs: &Thumbnails, size: PrintSize, still: bool) -> Vec<Print> {
        let rises = if still { Duration::ZERO } else { RISE };
        let mut prints = Vec::new();
        for (_, standing) in self.standing(folder, thumbs, size, rises) {
            match standing {
                Standing::Here(print) => prints.push(print),
                // What comes after it waits for it, so that no print changes places.
                Standing::Coming => break,
                Standing::Unknown => {}
            }
        }
        prints
    }
}

/// Whether what is in `folder` is looked up. Reading one that is only online downloads what is in it, and a link may
/// lead to such a one. A computer on the network, listed as a folder, has only its shares.
fn is_looked_into(folder: &FileEntry) -> bool {
    folder.dir
        && on_this_disk(folder)
        && !is_online_only(folder)
        && folder.attrs & attr::REPARSE_POINT == 0
        && folder.path.to_str().is_some_and(|path| server_alone(path).is_none())
}

/// The part of a picture that is seen when it stands in a folder, as [`Print::down`] says it: a page's head, where its
/// title is, and a little above a photo's middle, where its faces are.
fn seen_at(sort: CoverSort) -> f32 {
    match sort {
        CoverSort::Page => 0.06,
        CoverSort::Picture | CoverSort::Song => 0.35,
    }
}

/// How `file` has its picture; `None` when it has none that can be shown.
fn standing_of(file: &FileEntry, thumbs: &Thumbnails, size: PrintSize, rises: Duration, down: f32) -> Option<Standing> {
    let PrintSize { square, scale } = size;
    match thumbs.look_over(file, square, scale, rises) {
        Look::Picture(drawn) | Look::StandIn(drawn) => {
            // A small one (an icon, a button of a web page) would be blown up to a blur.
            let fills = drawn.width >= square * 0.3 && drawn.height >= square * 0.12;
            fills.then(|| {
                Standing::Here(Print {
                    image: drawn.image,
                    out: drawn.shown,
                    down,
                })
            })
        }
        Look::Icon if thumbs.has_none(file, square, scale) => None,
        Look::Icon if thumbs.is_coming(file, square, scale) => Some(Standing::Coming),
        Look::Icon => Some(Standing::Unknown),
        Look::Folder(_) => None,
    }
}
