//! A folder's picture: by the icon it was given in Windows or in the color of its label, as every view draws it, and by
//! itself for the preview of a folder, larger than any tile has it.

use super::covers::{FolderCovers, PrintSize};
use super::thumbnail::{self, Face, Thumbnails, Want};
use crate::art::Print;
use crate::components::row_facts::{self, on_this_disk};
use crate::dialogs::tags::label_color;
use crate::explorer;
use crate::kit::prelude::*;
use crate::{art, state, theme};
use glint_model::entries::FileEntry;
use glint_model::location::Location;
use glint_model::paths::KnownId;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A folder `across` wide in the color of its `label`, if it has one, with the first two of `prints` in it
/// ([`folder_showing`]).
pub(crate) fn labeled_folder(label: Option<Hsla>, prints: &[Print], across: Pixels, cx: &App) -> Div {
    let color = label.unwrap_or_else(|| theme::folder_tone(cx));
    let folder = match prints {
        [front, behind @ ..] => folder_showing(None, across, color, front, behind.first(), cx),
        [] => art::folder(across, color, None, cx),
    };
    folder.when(label.is_some(), |folder| {
        folder.child(div().id(labeled_in(color)).test_support().absolute())
    })
}

/// The folder of `place`, or any other one, `across` wide and in `color`, with one picture or two: they stand in its pocket,
/// or lie on its front where the person would rather have them so.
pub(super) fn folder_showing(
    place: Option<KnownId>,
    across: Pixels,
    color: Hsla,
    front: &Print,
    behind: Option<&Print>,
    cx: &App,
) -> Div {
    if !state::settings(cx).grid.pictures_in_front {
        return art::folder_holding(place, across, color, front, behind, cx);
    }
    let folder = art::folder_under(place, across, color, front, behind, cx);
    folder.child(div().id(PICTURES_LYING).test_support().absolute())
}

/// The id by which a test finds a folder with its pictures on its front.
pub(super) const PICTURES_LYING: &str = "folder-pictures-lying";

/// Whether the pictures in a folder are shown on it: the person has them, and folders are Glint's own or a theme's, not
/// Windows'.
pub(super) fn have_pictures(cx: &App) -> bool {
    state::settings(cx).grid.folder_pictures && !thumbnail::has_windows_folders(cx)
}

/// The id by which a test finds a labeled folder that is drawn in `color`.
pub(crate) fn labeled_in(color: Hsla) -> ElementId {
    ("folder-labeled", u32::from(Rgba::from(color))).into()
}

/// The folder at `place` by the icon it was given in Windows, if it was, in a square `across` wide. For where a folder is only
/// named: one in a listing has its [`Face`].
pub(crate) fn given_icon(place: &Location, across: Pixels, cx: &App) -> Option<Div> {
    let face = Face::at(place, across, cx);
    face.is_of_windows().then(|| face.drawn(across, false, cx))
}

/// [`given_icon`], or else the folder in the color of its `label`.
pub(crate) fn folder_at(place: &Location, label: Option<Hsla>, across: Pixels, cx: &App) -> Div {
    given_icon(place, across, cx).unwrap_or_else(|| labeled_folder(label, &[], across, cx))
}

/// The folder that is open at `place`, for the head of its pane and its card in the preview. They follow [`RowFacts`].
///
/// [`RowFacts`]: row_facts::RowFacts
pub(crate) fn open_folder(place: &Location, across: Pixels, cx: &mut App) -> Div {
    let label = match place {
        Location::Disk(path) => label_of(path, cx),
        Location::Archive { .. } | Location::Device(_) | Location::Place(_) => None,
    };
    folder_at(place, label, across, cx)
}

/// The color of the label of the folder at `path`. Its marks are read for it, and until they are those of its row or tile
/// count. Documents and the like have none: they keep their own color.
fn label_of(path: &Path, cx: &mut App) -> Option<Hsla> {
    let text = with_label(path, cx)?;
    row_facts::shared(cx).update(cx, |facts, cx| facts.ask_by_itself(text, cx));
    label_read(path, cx)
}

/// The color of the label of the folder at `path`, as far as its marks are read: nothing is read for it.
pub(crate) fn label_read(path: &Path, cx: &App) -> Option<Hsla> {
    let path = with_label(path, cx)?;
    let facts = row_facts::try_shared(cx)?;
    label_color(&state::try_settings(cx)?.labels, facts.read(cx).marks_anywhere(path)?)
}

/// `path` as text, if the folder there can be drawn in the color of a label.
fn with_label<'a>(path: &'a Path, cx: &App) -> Option<&'a str> {
    let known = explorer::try_explorer(cx).and_then(|explorer| explorer.read(cx).known_id_of(path));
    path.to_str().filter(|_| known.is_none())
}

/// The labels of the folders that a view shows as small icons, for the sidebar and the tabs. Each folder's marks are
/// read once, and again when they change or the drives do.
#[derive(Default)]
pub(crate) struct SmallFolders {
    /// What was drawn in the last frame.
    drawn: RefCell<HashMap<PathBuf, Option<Hsla>>>,
}

impl SmallFolders {
    /// A frame begins.
    pub(crate) fn begin(&self) {
        self.drawn.borrow_mut().clear();
    }

    /// The color of the label of the folder at `place`, which is being drawn.
    pub(crate) fn label_of(&self, place: &Location, cx: &mut App) -> Option<Hsla> {
        let Location::Disk(path) = place else {
            return None;
        };
        let label = Self::read(path, cx);
        self.drawn.borrow_mut().insert(path.clone(), label);
        label
    }

    /// Whether a folder has another color than it was drawn in. The marks that changed are asked for.
    pub(crate) fn changed(&self, cx: &mut App) -> bool {
        self.drawn.borrow().iter().fold(false, |changed, (path, was)| {
            let is = Self::read(path, cx);
            changed || is != *was
        })
    }

    fn read(path: &Path, cx: &mut App) -> Option<Hsla> {
        let path = with_label(path, cx)?;
        let facts = row_facts::shared(cx);
        facts.update(cx, |facts, cx| facts.ask_in_passing(path, cx));
        let marks = facts.read(cx).marks_in_passing(path)?;
        label_color(&state::settings(cx).labels, marks)
    }
}

/// A folder as its tile in the grid draws it: by the icon it was given in Windows, in its own color with its sign for
/// Documents or Pictures, and otherwise in the color of its label with the first of the pictures that are in it standing in
/// its pocket, once they are read.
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
        if have_pictures(cx) {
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
        let face = Face::of(&self.folder, across, cx);
        if face.is_of_windows() {
            return face.drawn(across, false, cx);
        }
        let known = explorer::explorer(cx).read(cx).known_id_of(&self.folder.path);
        if let Some(known) = known {
            return art::known_folder(known, across, cx);
        }
        let readable = on_this_disk(&self.folder);
        let label = readable.then(|| label_of(&self.folder.path, cx)).flatten();
        // This large, a theme's own drawing is to be seen, and not what is stuck on it: it has no pocket, but where
        // the theme has drawn it open too.
        if !art::folder_opens(None, cx) {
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
