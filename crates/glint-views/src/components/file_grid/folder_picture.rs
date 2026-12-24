//! A folder's picture: in the color of its label, as every view draws it, and by itself for the preview of a folder,
//! larger than any tile has it.

use super::covers::{FolderCovers, PrintSize};
use super::thumbnail::{self, Thumbnails, Want};
use crate::art::Print;
use crate::components::row_facts::{self, on_this_disk};
use crate::dialogs::tags::label_color;
use crate::explorer;
use crate::kit::prelude::*;
use crate::{art, state, theme};
use glint_model::entries::FileEntry;
use glint_model::location::Location;
use std::path::Path;

/// A folder `across` wide in the color of its `label`, if it has one, with the first two of `prints` in its pocket.
pub(crate) fn labeled_folder(label: Option<Hsla>, prints: &[Print], across: Pixels, cx: &App) -> Div {
    let color = label.unwrap_or_else(|| theme::folder_tone(cx));
    let folder = match prints {
        [front, behind @ ..] => art::folder_holding(across, color, front, behind.first(), cx),
        [] => art::folder(across, color, None, cx),
    };
    folder.when(label.is_some(), |folder| {
        folder.child(div().id(labeled_in(color)).test_support().absolute())
    })
}

/// The id by which a test finds a labeled folder that is drawn in `color`.
pub(crate) fn labeled_in(color: Hsla) -> ElementId {
    ("folder-labeled", u32::from(Rgba::from(color))).into()
}

/// The folder that is open at `place`, for the head of its pane and its card in the preview. They follow [`RowFacts`].
///
/// [`RowFacts`]: row_facts::RowFacts
pub(crate) fn open_folder(place: &Location, across: Pixels, cx: &mut App) -> Div {
    let label = match place {
        Location::Disk(path) => label_of(path, cx),
        Location::Archive { .. } | Location::Place(_) => None,
    };
    labeled_folder(label, &[], across, cx)
}

/// The color of the label of the folder at `path`. Its marks are read for it, and until they are those of its row or tile
/// count. Documents and the like have none: they keep their own color.
fn label_of(path: &Path, cx: &mut App) -> Option<Hsla> {
    let known = explorer::explorer(cx).read(cx).known_id_of(path);
    let path = path.to_str().filter(|_| known.is_none())?;
    let facts = row_facts::shared(cx);
    facts.update(cx, |facts, cx| facts.ask_by_itself(path, cx));
    let marks = facts.read(cx).marks_anywhere(path)?;
    label_color(&state::settings(cx).labels, marks)
}

/// A folder as its tile in the grid draws it: in its own color with its sign for Documents or Pictures, and otherwise in
/// the color of its label with the first of the pictures that are in it standing in its pocket, once they are read.
pub struct FolderPicture {
    folder: FileEntry,
    across: Rems,
    covers: Entity<FolderCovers>,
    thumbs: Entity<Thumbnails>,
    _redraws: [Subscription; 3],
}

impl FolderPicture {
    /// The picture of `folder`, `across` wide and high. What is in the folder is looked into at once.
    pub fn new(folder: FileEntry, across: Rems, cx: &mut Context<Self>) -> Self {
        let covers = cx.new(|cx| FolderCovers::new(explorer::explorer(cx)));
        let thumbs = thumbnail::thumbnails(cx);
        let facts = row_facts::shared(cx);
        if state::settings(cx).grid.folder_pictures {
            covers.update(cx, |covers, cx| covers.show(0, std::iter::once(&folder), cx));
        }
        let redraws = [
            cx.observe(&covers, |_, _, cx| cx.notify()),
            cx.observe(&thumbs, |_, _, cx| cx.notify()),
            cx.observe(&facts, |_, _, cx| cx.notify()),
        ];
        let (viewer, asked) = (cx.entity_id(), thumbs.clone());
        cx.on_release(move |_, cx| asked.update(cx, |thumbs, cx| thumbs.release(viewer, cx)))
            .detach();
        Self {
            folder,
            across,
            covers,
            thumbs,
            _redraws: redraws,
        }
    }
}

impl FolderPicture {
    /// Makes the picture `across` wide and high, for the frame that is being drawn and those after it.
    pub const fn resize(&mut self, across: Rems) {
        self.across = across;
    }
}

impl Render for FolderPicture {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let across = self.across.to_pixels(window.rem_size()).round();
        let known = explorer::explorer(cx).read(cx).known_id_of(&self.folder.path);
        if let Some(known) = known {
            return art::known_folder(known, across, cx);
        }
        let readable = on_this_disk(&self.folder);
        let label = readable.then(|| label_of(&self.folder.path, cx)).flatten();
        // This large, a theme's own drawing is to be seen, and not what is stuck on it.
        if art::has_own_folder(cx) {
            return labeled_folder(label, &[], across, cx);
        }
        let size = PrintSize {
            square: f32::from(across),
            scale: window.scale_factor(),
        };
        let (covers, folder) = (self.covers.read(cx), &self.folder);
        let wants: Vec<Want> = covers
            .files(folder, self.thumbs.read(cx), size)
            .filter_map(|file| Want::for_entry(file, size.square, size.scale))
            .collect();
        let viewer = cx.entity_id();
        self.thumbs
            .update(cx, |thumbs, cx| thumbs.show(viewer, "folder-picture", wants, cx));
        let still = cx.reduce_motion();
        let prints = self.covers.read(cx).prints(folder, self.thumbs.read(cx), size, still);
        if prints.iter().any(|print| print.out < 1.) {
            window.request_animation_frame();
        }
        labeled_folder(label, &prints, across, cx)
    }
}
