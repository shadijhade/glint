//! Copying text off the pages. Pages that weren't read yet are read for it, one after another, and the words on scanned
//! ones are recognized. That can take a while, and can be stopped.

use super::search::reading_page;
use super::select::Selection;
use super::texts::{Texts, Written};
use super::{PdfView, State};
use crate::components::preview::previewer::Copyable;
use crate::kit::prelude::*;
use crate::{clipboard, t};
use glint_core::ocr;
use glint_model::cut::Cut;
use glint_model::format::plural_sentence;
use gpui_kit::AsyncApp;
use std::ops::Range;
use std::time::Duration;

/// How long it takes before the button says so, and stops it.
const SLOW: Duration = Duration::from_millis(300);

/// Text that is being copied.
pub(super) struct Copying {
    /// The page being read (0 is the first).
    page: usize,
    slow: bool,
    _copy: Task<()>,
    _slow: Task<()>,
}

/// What was read off the pages of a selection.
#[derive(Default)]
struct ReadOff {
    /// The text selected on each page that has some.
    parts: Vec<String>,
    /// Why words couldn't be recognized on the pages that are pictures.
    failed: Option<ocr::Error>,
}

impl ReadOff {
    /// Reads the pages that `selection` is on. None once `view` is gone.
    async fn of(
        selection: &Selection,
        texts: &Texts,
        view: &WeakEntity<PdfView>,
        cx: &mut AsyncApp,
    ) -> Option<ReadOff> {
        let mut read = ReadOff::default();
        for page in selection.pages() {
            view.update(cx, |view, cx| view.copies_page(page, cx)).ok()?;
            let text = match texts.written(page).await {
                Written::Text(text) => text,
                Written::Bare if read.failed.is_some() => continue,
                Written::Bare => match cx.background_spawn(texts.clone().read(page)).await {
                    Ok(text) => text,
                    Err(error) => {
                        read.failed = Some(error);
                        continue;
                    }
                },
            };
            let text = text.as_str();
            let part = text.cut(selection.on_page(page, text.len()));
            if !part.is_empty() {
                read.parts.push(part.to_owned());
            }
        }
        Some(read)
    }

    /// Puts it on the clipboard. Returns what there is to say then: `copied`, when all went well.
    fn copy(&self, copied: Option<SharedString>, cx: &mut App) -> Option<Notification> {
        if self.parts.is_empty() {
            return Some(match &self.failed {
                Some(error) => Notification::error(error.to_string()).title(t!("Couldn't copy the text")),
                None => Notification::info(t!("No text found")),
            });
        }
        if clipboard::copy_text(cx, self.parts.join("\n")).is_err() {
            return Some(clipboard::not_copied(t!("Couldn't copy the text")));
        }
        match &self.failed {
            Some(error) => {
                Some(Notification::warning(error.to_string()).title(t!("Copied without the pages that are pictures")))
            }
            None => copied.map(Notification::success),
        }
    }
}

/// What to say once `pages` pages were copied, when that is more than one sees.
fn copied_pages(pages: usize) -> Option<SharedString> {
    let said = || {
        plural_sentence(
            pages,
            "Copied the text of {n} page",
            "Copied the text of {n} pages",
            &[],
        )
    };
    (pages > 1).then(|| said().into())
}

impl PdfView {
    /// What the menu offers to copy: the text selected, when it is on one page and that was read.
    pub(super) fn selected_text(&self) -> Option<Copyable> {
        if self.state != State::Ready {
            return None;
        }
        let Some(selection) = self.selected() else {
            return Some(Copyable::Text(SharedString::default()));
        };
        let Range { start: page, end } = selection.pages();
        let text = (page + 1 == end).then(|| self.known_text(page)).flatten();
        Some(text.map_or(Copyable::Unread, |text| {
            let text = text.as_str();
            Copyable::Text(text.cut(selection.on_page(page, text.len())).to_owned().into())
        }))
    }

    /// Copies the text selected. A notice says how much that was when it is more than a page.
    pub(super) fn copy_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(selection) = self.selected().cloned() {
            let copied = copied_pages(selection.pages().len());
            self.copy(selection, copied, window, cx);
        }
    }

    /// Copy text: what is selected, or else all of the page in view.
    pub(super) fn copy_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(selection) = self.selected().cloned() {
            let copied = copied_pages(selection.pages().len()).unwrap_or_else(|| t!("Copied"));
            self.copy(selection, Some(copied), window, cx);
        } else if let Some(n) = self.current_page() {
            let copied = t!("Copied the text of page {n}", n = n);
            self.copy(Selection::of(n - 1..n), Some(copied), window, cx);
        }
    }

    /// Reads what is selected off its pages and copies it. `copied` is what to say then.
    fn copy(
        &mut self,
        selection: Selection,
        copied: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(texts) = self.texts.clone() else {
            return;
        };
        let page = selection.pages().start;
        let copy = cx.spawn_in(window, async move |this, cx| {
            let Some(read) = ReadOff::of(&selection, &texts, &this, cx).await else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                this.copying = None;
                cx.notify();
                if let Some(notice) = read.copy(copied, cx) {
                    window.push_notification(notice, cx);
                }
            })
            .ok();
        });
        let slow = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SLOW).await;
            this.update(cx, |this, cx| {
                if let Some(copying) = &mut this.copying {
                    copying.slow = true;
                    cx.notify();
                }
            })
            .ok();
        });
        self.copying = Some(Copying {
            page,
            slow: false,
            _copy: copy,
            _slow: slow,
        });
    }

    fn copies_page(&mut self, page: usize, cx: &mut Context<Self>) {
        if let Some(copying) = &mut self.copying {
            copying.page = page;
            cx.notify();
        }
    }

    /// Which page is being read to copy its text, when copying takes a while.
    pub(super) fn copying(&self) -> Option<SharedString> {
        let copying = self.copying.as_ref().filter(|copying| copying.slow)?;
        Some(reading_page(copying.page, self.page_count().unwrap_or(0)))
    }
}
