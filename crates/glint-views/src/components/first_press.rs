//! Whether a press on an item of the list or the grid makes a double click with one before it.

use crate::kit::prelude::*;
use glint_model::paths::into_text;
use std::ffi::OsStr;

/// The press on an item that a next one on the same item makes a double click with.
#[derive(Default)]
pub(crate) struct FirstPress(Option<Press>);

struct Press {
    /// The window's series of clicks it was in, and which click of the series it was.
    series: usize,
    click: usize,
    /// As text, which is how a matching line under a file's row names the file.
    path: String,
}

impl FirstPress {
    /// Whether `event`, a press on the item `path`, is the second click of a double click on it, or a later one.
    /// Windows counts clicks by the time and the place alone: the one before may have been on a dialog's button that
    /// was over the item, or on an item of the folder it opened this one from.
    pub(crate) fn doubled(&mut self, path: impl AsRef<OsStr>, event: &MouseDownEvent, window: &Window) -> bool {
        let press = Press {
            series: window.click_series(),
            click: event.click_count,
            path: into_text(path.as_ref()),
        };
        let doubled = self
            .0
            .as_ref()
            .is_some_and(|first| first.series == press.series && first.click < press.click && first.path == press.path);
        if !doubled {
            self.0 = Some(press);
        }
        doubled
    }
}
