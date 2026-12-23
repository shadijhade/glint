//! One folder's picture by itself, larger than any tile has it: for the preview of a folder.

use super::covers::{FolderCovers, PrintSize};
use super::thumbnail::{self, Thumbnails, Want};
use crate::components::row_facts::{self, RowFacts};
use crate::dialogs::tags::label_color;
use crate::explorer;
use crate::kit::prelude::*;
use crate::{art, state, theme};
use glint_model::entries::FileEntry;

/// A folder as its tile in the grid draws it: in its own color with its sign for Documents or Pictures, and otherwise in
/// the color of its label with the first of the pictures that are in it standing in its pocket, once they are read.
pub struct FolderPicture {
    folder: FileEntry,
    across: Rems,
    covers: Entity<FolderCovers>,
    thumbs: Entity<Thumbnails>,
    facts: Entity<RowFacts>,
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
            facts,
            _redraws: redraws,
        }
    }
}

impl FolderPicture {
    /// Makes the picture `across` wide and high, for the frame that is being drawn and those after it.
    pub const fn resize(&mut self, across: Rems) {
        self.across = across;
    }

    /// The color of the folder: its label's, once the marks of its row or tile are read.
    pub(super) fn color(&self, cx: &App) -> Hsla {
        let path = self.folder.path.to_str();
        path.and_then(|path| self.facts.read(cx).marks_anywhere(path))
            .and_then(|marks| label_color(&state::settings(cx).labels, marks))
            .unwrap_or_else(|| theme::folder_tone(cx))
    }
}

impl Render for FolderPicture {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let across = self.across.to_pixels(window.rem_size()).round();
        let known = explorer::explorer(cx).read(cx).known_id_of(&self.folder.path);
        if let Some(known) = known {
            return art::known_folder(known, across, cx);
        }
        let color = self.color(cx);
        // This large, a theme's own drawing is to be seen, and not what is stuck on it.
        if art::has_own_folder(cx) {
            return art::folder(across, color, None, cx);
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
        match prints.as_slice() {
            [front, behind @ ..] => art::folder_holding(across, color, front, behind.first(), cx),
            [] => art::folder(across, color, None, cx),
        }
    }
}
