//! Reading the file again, from its start each time: to show more of it, in another encoding, or as it was saved since.
//! The text on screen stays until then, and what is still in the new one stays where it is.

use super::TextPreview;
use super::go_to::Goal;
use super::start::{Extent, Start};
use crate::components::preview::probe::{NoText, has_text};
use crate::components::preview::sources::{Unread, read_text};
use crate::kit::prelude::*;
use crate::t;
use glint_core::fsx::TextPreview as TextRead;
use glint_model::entries::FileEntry;
use gpui_kit::{AsyncApp, AsyncWindowContext, Task};
use std::path::Path;
use std::time::Duration;

/// How long reading may take before the status line says that it does.
const SLOW: Duration = Duration::from_millis(300);

/// What is read of the file, and what for.
#[derive(Clone, Debug)]
struct Ask {
    extent: Extent,
    /// The encoding to read it in. None: as detected.
    encoding: Option<&'static str>,
    /// How many lines are wanted. The file is read on until they are there.
    lines: usize,
    /// What to go to then.
    goal: Option<Goal>,
    /// The file was written since. Nobody asked for this, so nobody is told that it failed.
    renews: bool,
    /// It goes on to the line that is wrong, which nobody asked for either.
    leads: bool,
}

/// A read under way.
pub(super) struct Reading {
    /// It has taken [`SLOW`].
    slow: bool,
    /// The file was written since it began.
    again: bool,
    _read: Task<()>,
    _slow: Task<()>,
}

impl TextPreview {
    /// Whether reading takes so long that there is something to say about it.
    pub(super) fn reads_slowly(&self) -> bool {
        self.reading.as_ref().is_some_and(|reading| reading.slow)
    }

    /// Shows about twice as much of the file, and a line more at the least.
    pub(super) fn show_more(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(extent) = self.start.further() {
            let lines = self.start.count + 1;
            self.read(
                Ask {
                    extent,
                    lines,
                    ..self.as_shown()
                },
                window,
                cx,
            );
        }
    }

    /// Shows the file on to `line` (1 is the first), and goes there. Past the last line that can be shown, to that.
    pub(super) fn go_to(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.go_on_to(Goal { line, part: None }, window, cx);
    }

    /// Shows the file on to the line of `goal`, and goes to that.
    pub(super) fn go_on_to(&mut self, goal: Goal, window: &mut Window, cx: &mut Context<Self>) {
        self.wrong.leads = false;
        match self.on_to(goal.line) {
            Some(ask) => self.read(
                Ask {
                    goal: Some(goal),
                    ..ask
                },
                window,
                cx,
            ),
            None => self.reveal(goal, window, cx),
        }
    }

    /// Shows the file on to `line`, which is wrong.
    pub(super) fn read_on_to_wrong(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ask) = self.on_to(line) {
            self.read(Ask { leads: true, ..ask }, window, cx);
        }
    }

    /// The file on to `line`. None when that is shown, or there is no more to read.
    fn on_to(&self, line: usize) -> Option<Ask> {
        let further = self.start.further().filter(|_| line > self.start.count)?;
        Some(Ask {
            extent: further.with_room_for(line),
            lines: line,
            ..self.as_shown()
        })
    }

    /// Shows the file read in the encoding with this label. None: as detected.
    pub(super) fn read_as(&mut self, encoding: Option<&'static str>, window: &mut Window, cx: &mut Context<Self>) {
        self.read(
            Ask {
                encoding,
                ..self.as_shown()
            },
            window,
            cx,
        );
    }

    /// Shows the file as it is now that it was written since, `entry` in its listing.
    pub(super) fn read_anew(&mut self, entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) {
        self.entry = entry.clone();
        if self.editing.is_some() {
            return self.follow_file(window, cx);
        }
        match &mut self.reading {
            // What is being read is wanted still. And a log written all the time would never be read to the end.
            Some(reading) => reading.again = true,
            None => self.renew_shown(window, cx),
        }
    }

    pub(super) fn renew_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let renews = Ask {
            renews: true,
            ..self.as_shown()
        };
        self.read(renews, window, cx);
    }

    /// What is on screen, read again.
    fn as_shown(&self) -> Ask {
        Ask {
            extent: self.start.extent,
            encoding: self.encoding,
            lines: 0,
            goal: None,
            renews: false,
            leads: false,
        }
    }

    /// Reads `ask` instead of what is being read.
    fn read(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        // Nothing takes the place of what somebody changes. All of the text is there then.
        if self.editing.is_some() {
            return;
        }
        let path = self.entry.path.clone();
        let read = cx.spawn_in(window, async move |this, cx| {
            let read = read_on(&path, &ask, cx).await;
            this.update_in(cx, |this, window, cx| this.has_read(ask, read, window, cx))
                .ok();
        });
        let slow = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SLOW).await;
            this.update(cx, |this, cx| {
                if let Some(reading) = &mut this.reading {
                    reading.slow = true;
                    cx.notify();
                }
            })
            .ok();
        });
        let again = self.reading.take().is_some_and(|reading| reading.again);
        self.reading = Some(Reading {
            slow: false,
            again,
            _read: read,
            _slow: slow,
        });
    }

    /// `ask` was read: shows it, or says why it can't.
    fn has_read(&mut self, ask: Ask, read: Result<Option<Start>, Unread>, window: &mut Window, cx: &mut Context<Self>) {
        let again = self.reading.take().is_some_and(|reading| reading.again);
        match read {
            Ok(Some(start)) => self.show(start, ask, window, cx),
            // What is in the file now isn't for this view.
            Ok(None) | Err(_) if ask.renews => return cx.emit(NoText),
            Ok(None) | Err(_) if ask.leads => {}
            Ok(None) => cannot_read(t!("It isn't a text file"), window, cx),
            Err(error) => cannot_read(error.to_string().into(), window, cx),
        }
        if again {
            self.renew_shown(window, cx);
        }
        cx.notify();
    }

    /// Shows `start`, which was read for `ask`, in the place of what was read before.
    fn show(&mut self, start: Start, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        let follows = ask.renews && self.is_at_end(cx);
        // Somebody who looks at the wrong line is shown where it is now.
        self.wrong.leads |= ask.goal.is_none() && self.has_wrong_in_view(cx);
        self.editor
            .update(cx, |editor, cx| editor.change_value(&start.lines, window, cx));
        self.start = start;
        self.encoding = ask.encoding;
        if follows {
            self.go_to_end(cx);
        }
        if let Some(search) = self.search.take() {
            self.look_for(search.typed, cx);
        }
        if let Some(goal) = ask.goal {
            self.reveal(goal, window, cx);
        }
        self.mark_wrong(window, cx);
        // The button that showed more goes when there is no more. The keyboard goes on to the text then.
        if self.more_button.is_focused(window) && self.start.further().is_none() {
            self.editor.update(cx, |editor, cx| editor.focus(window, cx));
        }
    }
}

/// Says why what was asked for can't be read. What is shown stays.
fn cannot_read(reason: SharedString, window: &mut Window, cx: &mut App) {
    let notice = Notification::error(reason).title(t!("Couldn't read the text"));
    window.push_notification(notice, cx);
}

/// Reads `ask` of the file at `path`, and more of it until it has the lines asked for. None when it isn't text.
///
/// # Errors
///
/// When the file can't be read.
async fn read_on(path: &Path, ask: &Ask, cx: &mut AsyncWindowContext) -> Result<Option<Start>, Unread> {
    let mut extent = ask.extent;
    loop {
        let ready = move |read: TextRead| has_text(&read).then(|| Start::of(read, extent));
        let encoding = ask.encoding.map(str::to_owned);
        let reading = AsyncApp::update(cx, |cx| read_text(path, extent.bytes, encoding, ready, cx));
        let read = reading.await?;
        let short = read.as_ref().filter(|start| start.count < ask.lines);
        match short.and_then(Start::further) {
            Some(further) => extent = further,
            None => return Ok(read),
        }
    }
}
