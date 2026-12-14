//! Where PDFs were looked at last, to open them there again. Kept until Glint quits.

use super::{Anchor, Zoom};
use gpui_kit::{App, Global};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// How many PDFs' places are kept.
const MOST: usize = 200;

/// A place in a PDF.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Place {
    /// What is at the top of the box.
    pub(super) top: Anchor,
    /// How far the pages are scrolled to the right.
    pub(super) x: f32,
    pub(super) zoom: Zoom,
}

/// The places by the PDFs' paths, the one that changed last at the end. Clones share them.
#[derive(Clone, Default)]
pub(super) struct Places(Rc<RefCell<Vec<(PathBuf, Place)>>>);

impl Global for Places {}

impl Places {
    /// The ones all previews share.
    pub(super) fn of(cx: &mut App) -> Self {
        cx.default_global::<Self>().clone()
    }

    pub(super) fn get(&self, path: &Path) -> Option<Place> {
        let places = self.0.borrow();
        places.iter().find(|(of, _)| of == path).map(|(_, place)| *place)
    }

    pub(super) fn keep(&self, path: &Path, place: Place) {
        let mut places = self.0.borrow_mut();
        let of = match places.iter().position(|(of, _)| of == path) {
            Some(known) => places.remove(known).0,
            None => path.to_path_buf(),
        };
        if places.len() == MOST {
            places.remove(0);
        }
        places.push((of, place));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(page: usize) -> Place {
        Place {
            top: Anchor { page, fraction: 0.5 },
            x: 0.,
            zoom: Zoom::Factor(2.),
        }
    }

    #[test]
    fn the_places_that_changed_last_are_kept() {
        let places = Places::default();
        let path = |n: usize| PathBuf::from(format!("{n}.pdf"));
        for n in 0..MOST {
            places.keep(&path(n), at(n));
        }
        // The first one changes, so the second is the oldest now.
        places.keep(&path(0), at(7));
        places.keep(&path(MOST), at(MOST));
        assert_eq!(places.get(&path(0)), Some(at(7)));
        assert_eq!(places.get(&path(1)), None);
        assert_eq!(places.get(&path(2)), Some(at(2)));
        assert_eq!(places.get(&path(MOST)), Some(at(MOST)));
        assert_eq!(places.0.borrow().len(), MOST);
    }
}
