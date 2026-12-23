//! Files that are dropped on the Studio: somebody's theme is put on, a picture gives its colors to new ones, and a drawing is a
//! sticker at once.

use super::keep;
use crate::kit::prelude::*;
use crate::platform::dragdrop::{Answer, Under};
use crate::t;
use glint_model::wallpaper::is_picture;
use std::path::{Path, PathBuf};

/// What files are to the Studio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Dropped {
    /// Drawings, each for a sticker.
    Drawings(Vec<PathBuf>),
    /// A theme, of Glint's or of another program.
    Theme(PathBuf),
    /// A picture, for its colors.
    Picture(PathBuf),
}

impl Dropped {
    /// What `files` are, by their names. Of several, all the drawings are taken, or else the first that is anything here.
    /// `None` when none is.
    pub(super) fn of(files: &[PathBuf]) -> Option<Self> {
        let drawings: Vec<PathBuf> = files.iter().filter(|file| ends_in(file, &["svg"])).cloned().collect();
        if !drawings.is_empty() {
            return Some(Self::Drawings(drawings));
        }
        files.iter().find_map(|file| {
            if ends_in(file, &keep::KINDS) {
                Some(Self::Theme(file.clone()))
            } else {
                is_picture(file).then(|| Self::Picture(file.clone()))
            }
        })
    }

    /// What is said beside the pointer about dropping them.
    pub(super) fn answer(&self) -> Answer {
        let words = match self {
            Self::Drawings(_) => t!("Add a sticker"),
            Self::Theme(_) => t!("Import a theme"),
            Self::Picture(_) => t!("Make a theme of its colors"),
        };
        Answer::Accept(Under {
            copy: words.to_string(),
            moves: words.to_string(),
            ..Under::default()
        })
    }
}

/// Whether the name of `file` ends in one of `kinds`.
fn ends_in(file: &Path, kinds: &[&str]) -> bool {
    file.extension()
        .and_then(|kind| kind.to_str())
        .is_some_and(|kind| kinds.iter().any(|one| one.eq_ignore_ascii_case(kind)))
}

/// `panel` tinted while files that are something to the Studio are held over it.
pub(super) fn lit<E: InteractiveElement>(panel: E, t: &crate::theme::Tokens) -> E {
    let tinted = t.popover.blend(t.primary.opacity(0.1));
    panel.drag_over::<ExternalPaths>(move |style, files, _, _| {
        if Dropped::of(files.paths()).is_some() {
            style.bg(tinted)
        } else {
            style
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(names: &[&str]) -> Option<Dropped> {
        Dropped::of(&names.iter().map(PathBuf::from).collect::<Vec<_>>())
    }

    #[test]
    fn files_are_told_apart_by_their_names() {
        assert_eq!(of(&["Fox.SVG"]), Some(Dropped::Drawings(vec!["Fox.SVG".into()])));
        assert_eq!(of(&["dracula.json"]), Some(Dropped::Theme("dracula.json".into())));
        assert_eq!(of(&["nord.yaml"]), Some(Dropped::Theme("nord.yaml".into())));
        assert_eq!(of(&["sea.JPG"]), Some(Dropped::Picture("sea.JPG".into())));
        assert_eq!(of(&["notes.txt", "folder"]), None);
        assert_eq!(of(&[]), None);
    }

    #[test]
    fn of_several_all_the_drawings_are_taken_or_the_first_that_is_anything() {
        let both = Dropped::Drawings(vec!["a.svg".into(), "b.svg".into()]);
        assert_eq!(of(&["sea.jpg", "a.svg", "b.svg"]), Some(both));
        assert_eq!(
            of(&["notes.txt", "sea.jpg", "nord.json"]),
            Some(Dropped::Picture("sea.jpg".into()))
        );
    }
}
