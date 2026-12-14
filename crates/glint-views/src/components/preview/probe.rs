//! Text and Markdown: the start of the file is read once, off the UI thread, and what it holds says what is shown.
//!
//! Text goes to an editor ([`TextPreview`]) and Markdown to a document ([`MarkdownPreview`]). A file that isn't text
//! goes to Windows' previewer for it, or its bytes are shown; one that can't be read says why, and an empty one that
//! it is empty.

use super::cards::password_card;
use super::find::{FindCommand, FindStatus, Searched};
use super::frame::Place;
use super::hex::HexPreview;
use super::markdown::{Document, MarkdownPreview};
use super::previewer::{AnyPreviewer, Copyable, Previewer};
use super::shell::ShellHost;
use super::sources::{Unread, read_text};
use super::states::{Waiting, empty};
use super::text::{Start, TextPreview};
use super::trouble::{Told, Trouble, cant_show};
use crate::dialogs::password::PasswordForm;
use crate::keep::Keep;
use crate::kit::prelude::*;
use glint_core::fsx::TextPreview as TextRead;
use glint_model::entries::{FileEntry, is_archived};
use gpui_kit::Task;

/// What the file is read to be shown as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum As {
    Text,
    Markdown,
}

/// What the start of a file holds, ready to show.
enum Found {
    /// Bytes, not text.
    Binary,
    /// Nothing, or blanks alone in the whole of the file.
    Empty,
    Text(Start),
    Markdown(Document),
}

impl Found {
    /// Readies what was read to be shown as `kind`. It goes over the whole text, which isn't work for the UI thread.
    fn of(read: TextRead, kind: As) -> Self {
        if read.binary {
            return Found::Binary;
        }
        if !read.truncated && read.text.trim().is_empty() {
            return Found::Empty;
        }
        match kind {
            As::Text => Found::Text(Start::of(read)),
            As::Markdown => Found::Markdown(Document::of(read)),
        }
    }
}

/// How the start of the file read.
pub enum Probed {
    /// Being read.
    Reading,
    /// Couldn't be read, and why.
    Failed(Trouble),
    /// In an archive that wants its password, as the sentence says, which the form takes.
    Locked(SharedString, Entity<PasswordForm>),
    /// Nothing in it.
    Empty,
    /// Not text: Windows' previewer for it over its bytes, or its bytes alone.
    Binary(AnyPreviewer),
    /// Text: the previewer.
    Text(AnyPreviewer),
}

/// A file read to be shown as text or Markdown.
pub struct TextProbe {
    entry: FileEntry,
    kind: As,
    place: Option<Place>,
    waiting: Entity<Waiting>,
    state: Probed,
    /// The words looked for before there is a previewer to look for them in.
    words: SharedString,
    /// The previewer it became tells this view when its own reading is in.
    inner: Keep<Subscription>,
    reading: Keep<Task<()>>,
}

impl TextProbe {
    /// Reads the start of `entry`, then shows it as `kind`. When it isn't text, Windows' previewer for it is shown for
    /// `place`; without one, its bytes are.
    pub fn new(entry: &FileEntry, kind: As, place: Option<Place>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut probe = TextProbe {
            entry: entry.clone(),
            kind,
            place,
            waiting: cx.new(|cx| Waiting::new(entry, None, cx)),
            state: Probed::Reading,
            words: SharedString::default(),
            inner: Keep::default(),
            reading: Keep::default(),
        };
        probe.read(window, cx);
        probe
    }

    /// Reads the start of the file.
    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let kind = self.kind;
        let reading = read_text(&self.entry.path, None, move |read| Found::of(read, kind), cx);
        self.state = Probed::Reading;
        self.reading.hold(cx.spawn_in(window, async move |this, cx| {
            let found = reading.await;
            this.update_in(cx, |this, window, cx| this.found(found, window, cx))
                .ok();
        }));
        cx.notify();
    }

    /// How it read.
    #[cfg(test)]
    #[must_use]
    pub fn state(&self) -> &Probed {
        &self.state
    }

    /// The previewer it became, once the start has been read.
    fn previewer(&self) -> Option<&AnyPreviewer> {
        match &self.state {
            Probed::Binary(previewer) | Probed::Text(previewer) => Some(previewer),
            Probed::Reading | Probed::Failed(_) | Probed::Locked(..) | Probed::Empty => None,
        }
    }

    fn found(&mut self, found: Result<Found, Unread>, window: &mut Window, cx: &mut Context<Self>) {
        let entry = &self.entry;
        self.state = match found {
            Err(error) if is_archived(entry) && error.wants_password() => Probed::Locked(
                error.to_string().into(),
                cx.new(|cx| PasswordForm::new(entry.path.clone(), window, cx)),
            ),
            Err(error) => Probed::Failed(Trouble::from(&error)),
            Ok(Found::Binary) => {
                let bytes = cx.new(|cx| HexPreview::new(entry, window, cx)).into();
                // Windows' previewers read the file from the disk themselves, and one in an archive isn't there.
                Probed::Binary(match self.place.filter(|_| !is_archived(entry)) {
                    Some(place) => cx.new(|cx| ShellHost::new(entry, place, Some(bytes), cx)).into(),
                    None => bytes,
                })
            }
            Ok(Found::Empty) => Probed::Empty,
            Ok(Found::Text(start)) => Probed::Text(cx.new(|cx| TextPreview::new(entry, start, window, cx)).into()),
            Ok(Found::Markdown(document)) => {
                Probed::Text(cx.new(|cx| MarkdownPreview::new(entry, &document, cx)).into())
            }
        };
        if let Some(previewer) = self.previewer().cloned() {
            self.inner.hold(previewer.notifies(cx));
            if !self.words.is_empty() {
                let words = std::mem::take(&mut self.words);
                previewer.find_with(FindCommand::Look(words), window, cx);
            }
        }
        cx.notify();
    }
}

impl Previewer for TextProbe {
    fn is_ready(&self, cx: &App) -> bool {
        match self.previewer() {
            Some(previewer) => previewer.is_ready(cx),
            None => !matches!(self.state, Probed::Reading),
        }
    }

    fn is_native(&self, cx: &App) -> bool {
        self.previewer().is_some_and(|previewer| previewer.is_native(cx))
    }

    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        self.previewer().is_some_and(|previewer| previewer.page(page, cx))
    }

    fn copyable(&self, window: &Window, cx: &App) -> Option<Copyable> {
        self.previewer().and_then(|previewer| previewer.copyable(window, cx))
    }

    fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(previewer) = self.previewer() {
            previewer.select_all(window, cx);
        }
    }

    fn searched(&self, cx: &App) -> Option<Searched> {
        match self.previewer() {
            Some(previewer) => previewer.searched(cx),
            None => matches!(self.state, Probed::Reading).then_some(Searched::ByBar),
        }
    }

    fn find_with(&mut self, command: FindCommand, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(previewer) = self.previewer() {
            previewer.find_with(command, window, cx);
        } else if let FindCommand::Look(words) = command {
            self.words = words;
        }
    }

    fn find_status(&self, cx: &App) -> Option<FindStatus> {
        self.previewer()?.find_status(cx)
    }
}

impl Render for TextProbe {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.state {
            Probed::Reading => self.waiting.clone().into_any_element(),
            Probed::Failed(trouble) => {
                let told = Told::new(trouble).or_again(cx.listener(|this, _, window, cx| this.read(window, cx)));
                cant_show(&self.entry, told, cx).into_any_element()
            }
            Probed::Locked(line, form) => password_card(line.clone(), form.clone(), cx).into_any_element(),
            Probed::Empty => empty(cx).into_any_element(),
            // A long document is still being laid out from its Markdown.
            Probed::Text(previewer) if !previewer.is_ready(cx) => self.waiting.clone().into_any_element(),
            Probed::Binary(previewer) | Probed::Text(previewer) => previewer.view().into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests;
