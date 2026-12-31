//! The line that is wrong, in a file that can't be read as the data its name says: a JSON with a comma missing. It is
//! marked, and shown without anybody asking for it. So it isn't selected, and the text isn't scrolled away from what
//! somebody went to since.

use super::start::Extent;
use super::{TextPreview, marked};
use crate::kit::prelude::*;
use crate::kit::{RangeDecorationCollection, RopeExt as _};
use crate::theme;

/// The line that is wrong.
pub(super) struct Wrong {
    /// It, in the file as it is now (1 is the first). None: no line is.
    line: Option<usize>,
    /// What it is marked with, as soon as it is there.
    mark: RangeDecorationCollection,
    /// The text is to be scrolled to it.
    pub(super) leads: bool,
}

impl Wrong {
    pub(super) fn marked_with(mark: RangeDecorationCollection) -> Self {
        Self {
            line: None,
            mark,
            leads: false,
        }
    }
}

impl TextPreview {
    /// `line` is wrong in the file as it is now (1 is the first). None: no line is any more.
    pub(in crate::components::preview) fn show_wrong(
        &mut self,
        line: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.wrong.leads |= self.wrong.line.is_none() && self.editing.is_none();
        self.wrong.line = line;
        // Else what is shown is the file as it was.
        if self.reading.is_none() {
            self.mark_wrong(window, cx);
        }
    }

    /// Whether the line marked as wrong is in view.
    pub(super) fn has_wrong_in_view(&self, cx: &App) -> bool {
        let editor = self.editor.read(cx);
        let Some(place) = self.wrong.mark.get_ranges(cx).pop() else {
            return false;
        };
        let row = editor.text().offset_to_point(place.start).row;
        // Some rows are laid out under the view, too.
        let foot = editor.input_bounds().bottom();
        editor.visible_row_range().is_some_and(|rows| rows.contains(&row))
            && editor.range_to_bounds(&place).is_some_and(|line| line.top() < foot)
    }

    /// Marks the wrong line in the text that is shown now. The text is scrolled to it when it leads there and nothing is
    /// selected or looked for. Nobody has to be shown the only line of a text.
    pub(super) fn mark_wrong(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A line past the first one says that there are more, however few have been read.
        let Some(line) = self.wrong.line.filter(|line| *line > 1 || self.start.count > 1) else {
            return self.wrong.mark.clear(cx);
        };
        let editor = self.editor.read(cx);
        let is_free = self.search.is_none() && editor.selected_range().is_empty();
        let leads = std::mem::take(&mut self.wrong.leads) && is_free;
        if line > self.start.count {
            self.wrong.mark.clear(cx);
            if leads && line <= Extent::MOST.lines {
                self.wrong.leads = true;
                self.read_on_to_wrong(line, window, cx);
            }
            return;
        }
        let (row, text) = (line.saturating_sub(1), editor.text());
        let place = text.line_start_offset(row)..text.line_end_offset(row);
        let tone = theme::tokens(cx).destructive.opacity(0.2);
        self.wrong.mark.set(vec![marked(&place, tone)], cx);
        if leads {
            self.editor.update(cx, |editor, cx| {
                editor.reveal_line(row, cx);
                // Nobody selected it, so it isn't what a copy is of.
                editor.set_selected_range(place.start..place.start, cx);
            });
        }
    }

    /// The text of the line that is marked as wrong.
    #[cfg(test)]
    #[must_use]
    pub fn marked_wrong(&self, cx: &App) -> Option<String> {
        let place = self.wrong.mark.get_ranges(cx).pop()?;
        Some(self.editor.read(cx).text().slice(place).to_string())
    }
}
