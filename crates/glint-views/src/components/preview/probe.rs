//! Text, Markdown and what is made into it: the start of the file is read once, off the UI thread, and what it holds
//! says what is shown.
//!
//! Text goes to an editor ([`TextPreview`]) and Markdown to a document ([`MarkdownPreview`]), as which a Word document
//! or a presentation is read too. A file that isn't text goes to Windows' previewer for it, or its bytes are shown, unless
//! its name says that it is a video then; one that can't be read says why, and an empty one that it is empty.

use super::cards::password_card;
use super::find::{FindCommand, FindStatus, Searched};
use super::frame::Place;
use super::hex::HexPreview;
use super::markdown::{Document, MarkdownPreview};
use super::player::{Kind, PlayerView};
use super::previewer::{AnyPreviewer, Copyable, Framed, Previewer};
use super::shell::ShellHost;
use super::sources::{Fut, TEXT_BYTES, Unread, read_document, read_text};
use super::states::{Waiting, empty};
use super::text::{Extent, Start, TextPreview};
use super::trouble::{Told, Trouble, cant_show, no_preview};
use crate::dialogs::password::PasswordForm;
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::t;
use glint_core::fsx::TextPreview as TextRead;
use glint_model::entries::{FileEntry, is_archived, is_off_disk};
use glint_model::file_types::is_source_or_video;
use gpui_kit::Task;

/// What the file is read to be shown as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum As {
    Text,
    Markdown,
    /// A document that is made into Markdown.
    Document,
}

/// What the previewer of a text says when the file was written since and holds no text any more, or can't be read.
#[derive(Clone, Copy, Debug)]
pub struct NoText;

/// Whether the start of a file is text, and not blanks alone in the whole of the file.
#[must_use]
pub fn has_text(read: &TextRead) -> bool {
    !read.binary && (read.truncated || !read.text.trim().is_empty())
}

/// What the start of a file holds, ready to show.
enum Found {
    /// Bytes, not text.
    Binary,
    /// Nothing, or blanks alone in the whole of the file.
    Empty,
    /// Nothing of what is read of a document.
    Nothing,
    Text(Start),
    Markdown(Document),
}

impl Found {
    /// Reads `entry`'s file to be shown as `kind`, off the UI thread.
    fn read(entry: &FileEntry, kind: As, cx: &mut App) -> Fut<Result<Self, Unread>> {
        if kind != As::Document {
            return read_text(&entry.path, TEXT_BYTES, None, move |read| Self::of(read, kind), cx);
        }
        let nothing = if entry.size == 0 { Self::Empty } else { Self::Nothing };
        let ready = |file, reading| Document::converted(file, reading).map_or(nothing, Self::Markdown);
        read_document(entry, ready, cx)
    }

    /// Readies text that was read to be shown as `kind`. It goes over the whole of it, which isn't work for the UI
    /// thread.
    fn of(read: TextRead, kind: As) -> Self {
        if read.binary {
            return Found::Binary;
        }
        if !has_text(&read) {
            return Found::Empty;
        }
        if kind == As::Text {
            Found::Text(Start::of(read, Extent::START))
        } else {
            Found::Markdown(Document::of(read))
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
    /// Nothing that is read of a document.
    Nothing,
    /// Not text: the player for a video, or Windows' previewer for it over its bytes, or its bytes alone.
    Binary(AnyPreviewer),
    /// Text: the previewer.
    Text(AnyPreviewer),
}

/// A file read to be shown as text, as Markdown or as a document.
pub struct TextProbe {
    entry: FileEntry,
    kind: As,
    /// Where Windows' previewer is shown when the file isn't text; none for its bytes instead, in another previewer.
    place: Option<Place>,
    /// Where what it becomes is drawn.
    at: Place,
    waiting: Entity<Waiting>,
    state: Probed,
    /// The words looked for, for the previewer that comes next.
    words: SharedString,
    /// The line of the text that is wrong, for one that comes next too.
    wrong: Option<usize>,
    /// The previewer it became tells this view when its own reading is in.
    inner: Keep<Subscription>,
    /// Or that the file has no text for it any more.
    no_text: Keep<Subscription>,
    reading: Keep<Task<()>>,
}

/// A file's text inside the view of another previewer, which shows it in the place of what it makes of the file.
pub(super) struct Raw {
    pub text: Entity<TextProbe>,
    /// What is looked for in it is said by what is around that view.
    _followed: Subscription,
}

impl Raw {
    /// The text of `entry`'s file, in `cx`'s view.
    pub(super) fn new<V: 'static>(entry: &FileEntry, window: &mut Window, cx: &mut Context<V>) -> Self {
        let text = cx.new(|cx| TextProbe::new(entry, As::Text, None, window, cx));
        let followed = cx.observe(&text, |_, _, cx| cx.notify());
        Self {
            text,
            _followed: followed,
        }
    }
}

impl TextProbe {
    /// Reads the start of `entry`, then shows it as `kind`. When it isn't text, Windows' previewer for it is shown for
    /// `place`; without one, its bytes are.
    pub fn new(entry: &FileEntry, kind: As, place: Option<Place>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut probe = TextProbe {
            entry: entry.clone(),
            kind,
            place,
            at: place.unwrap_or(Place::QuickLook),
            waiting: cx.new(|cx| Waiting::new(entry, None, cx)),
            state: Probed::Reading,
            words: SharedString::default(),
            wrong: None,
            inner: Keep::default(),
            no_text: Keep::default(),
            reading: Keep::default(),
        };
        probe.read(window, cx);
        probe
    }

    /// What it becomes is drawn at `place`, which says how much room there is for its tools.
    #[must_use]
    pub(super) fn at(mut self, place: Place) -> Self {
        self.at = place;
        self
    }

    /// Reads the start of the file. What is shown stays until then.
    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let reading = Found::read(&self.entry, self.kind, cx);
        self.reading.hold(cx.spawn_in(window, async move |this, cx| {
            let found = reading.await;
            this.update_in(cx, |this, window, cx| this.found(found, window, cx))
                .ok();
        }));
    }

    /// Reads it again after it couldn't be read.
    fn try_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state = Probed::Reading;
        self.read(window, cx);
        cx.notify();
    }

    /// Has `view` show the file's text for as long as there is some.
    fn shows<V: Previewer + EventEmitter<NoText>>(
        &mut self,
        view: Entity<V>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Probed {
        let read = |this: &mut Self, _: &Entity<V>, _: &NoText, window: &mut Window, cx: &mut Context<Self>| {
            this.read(window, cx);
        };
        self.no_text.hold(cx.subscribe_in(&view, window, read));
        Probed::Text(view.into())
    }

    /// How it read.
    #[cfg(test)]
    #[must_use]
    pub fn state(&self) -> &Probed {
        &self.state
    }

    /// `line` of the text is wrong (1 is the first): it is marked and shown, once the text is there. None: no line is.
    pub(super) fn show_wrong(&mut self, line: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.wrong = line;
        let text = match &self.state {
            Probed::Text(previewer) => previewer.view().downcast::<TextPreview>().ok(),
            _ => None,
        };
        if let Some(text) = text {
            text.update(cx, |text, cx| text.show_wrong(line, window, cx));
        }
    }

    /// The previewer it became, once the start has been read.
    fn previewer(&self) -> Option<&AnyPreviewer> {
        match &self.state {
            Probed::Binary(previewer) | Probed::Text(previewer) => Some(previewer),
            Probed::Reading | Probed::Failed(_) | Probed::Locked(..) | Probed::Empty | Probed::Nothing => None,
        }
    }

    fn found(&mut self, found: Result<Found, Unread>, window: &mut Window, cx: &mut Context<Self>) {
        let entry = &self.entry.clone();
        self.state = match found {
            Err(error) if is_archived(entry) && error.wants_password() => Probed::Locked(
                error.to_string().into(),
                cx.new(|cx| PasswordForm::new(entry.path.clone(), window, cx)),
            ),
            Err(error) => Probed::Failed(Trouble::from(&error)),
            // A recording that is no larger than TypeScript can be.
            Ok(Found::Binary) if is_source_or_video(entry.ext()) => {
                let player = cx.new(|cx| PlayerView::new(entry.clone(), Kind::Video, window, cx).at(self.at, cx));
                Probed::Binary(player.into())
            }
            Ok(Found::Binary) => {
                let bytes = cx.new(|cx| HexPreview::new(entry, window, cx)).into();
                // Windows' previewers read the file from the disk themselves, and one in an archive or on a phone isn't
                // there.
                Probed::Binary(match self.place.filter(|_| !is_off_disk(entry)) {
                    Some(place) => cx.new(|cx| ShellHost::new(entry, place, Some(bytes), cx)).into(),
                    None => bytes,
                })
            }
            Ok(Found::Empty) => Probed::Empty,
            Ok(Found::Nothing) => Probed::Nothing,
            Ok(Found::Text(start)) => {
                let view = cx.new(|cx| {
                    let text = TextPreview::new(entry, start, window, cx).at(self.at);
                    match self.place {
                        Some(place) => text.showing_lines(place, window, cx),
                        None => text,
                    }
                });
                self.shows(view, window, cx)
            }
            Ok(Found::Markdown(document)) => {
                let view = cx.new(|cx| MarkdownPreview::new(entry, &document, cx).at(self.at, window, cx));
                self.shows(view, window, cx)
            }
        };
        if let Some(previewer) = self.previewer().cloned() {
            self.inner.hold(previewer.notifies(cx));
            if !self.words.is_empty() {
                previewer.find_with(FindCommand::Look(self.words.clone()), window, cx);
            }
        }
        if self.wrong.is_some() {
            self.show_wrong(self.wrong, window, cx);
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

    fn framed(&self, window: &Window, cx: &App) -> Option<Framed> {
        self.previewer()?.framed(window, cx)
    }

    fn holds_box(&self, at: Point<Pixels>, cx: &App) -> bool {
        self.previewer().is_some_and(|previewer| previewer.holds_box(at, cx))
    }

    fn suspend(&mut self, cx: &mut Context<Self>) {
        if let Some(previewer) = self.previewer() {
            previewer.suspend(cx);
        }
    }

    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        self.previewer().is_some_and(|previewer| previewer.page(page, cx))
    }

    fn seek_by(&mut self, seconds: f64, cx: &mut Context<Self>) -> bool {
        self.previewer().is_some_and(|previewer| previewer.seek_by(seconds, cx))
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
        if let FindCommand::Look(words) = &command {
            self.words = words.clone();
        }
        if let Some(previewer) = self.previewer() {
            previewer.find_with(command, window, cx);
        }
    }

    fn find_status(&self, cx: &App) -> Option<FindStatus> {
        self.previewer()?.find_status(cx)
    }

    fn go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.previewer()
            .is_some_and(|previewer| previewer.go_to_line(window, cx))
    }

    fn renew(&mut self, entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Probed::Text(previewer) = &self.state else {
            return false;
        };
        let renews = previewer.renew(entry, window, cx);
        if renews {
            self.entry = entry.clone();
        }
        renews
    }
}

impl Render for TextProbe {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.state {
            Probed::Reading => self.waiting.clone().into_any_element(),
            Probed::Failed(trouble) => {
                let told = Told::new(trouble).or_again(cx.listener(|this, _, window, cx| this.try_again(window, cx)));
                cant_show(&self.entry, told, cx).into_any_element()
            }
            Probed::Locked(line, form) => password_card(line.clone(), form.clone(), cx).into_any_element(),
            Probed::Empty => empty(cx).into_any_element(),
            Probed::Nothing => no_preview(&self.entry, t!("There is no text or picture in it."), cx).into_any_element(),
            // A long document is still being laid out from its Markdown.
            Probed::Text(previewer) if !previewer.is_ready(cx) => self.waiting.clone().into_any_element(),
            Probed::Binary(previewer) | Probed::Text(previewer) => previewer.view().into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests;
