//! Markdown rendered with the kit's `TextView`, which parses CommonMark and GitHub's extensions itself (no HTML is
//! made, so nothing can run). [`outline`] has its headings, [`links`] where its links lead, and [`pictures`] its
//! pictures.

mod links;
mod outline;
mod pictures;

use super::find::{FindCommand, FindStatus, Matches, Searched, TextSearch};
use super::more;
use super::previewer::{Copyable, Previewer};
use super::states::only_the_start;
use super::toolbar::{corner_tools, in_corner};
use crate::components::menus::{OpenMenu, Opens};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::kit::{RangeHighlight, TextView, TextViewState};
use crate::{t, theme};
use glint_core::fsx::TextPreview as TextRead;
use glint_model::entries::FileEntry;
use glint_model::paths::{into_text, parent_path, volume_of};
use links::{LinkAction, Links};
use outline::Heading;
use pictures::{Pictures, StandIn};
use std::sync::Arc;

/// The start of a Markdown file, ready to show.
#[derive(Clone)]
pub struct Document {
    text: SharedString,
    headings: Arc<Vec<Heading>>,
    /// The file goes on past `text`.
    more: bool,
}

impl Document {
    /// Readies what was read. It goes over the whole text, which isn't work for the UI thread.
    #[must_use]
    pub fn of(read: TextRead) -> Self {
        Self {
            headings: Arc::new(outline::headings(&read.text)),
            more: read.truncated,
            text: read.text.into(),
        }
    }
}

/// Markdown rendered with the kit's `TextView`.
pub struct MarkdownPreview {
    name: SharedString,
    links: Arc<Links>,
    more: bool,
    state: Entity<TextViewState>,
    search: Option<TextSearch>,
    pictures: Entity<Pictures>,
    /// The outline, while it is open.
    menu: Option<OpenMenu>,
    /// Draws the document again when one of its pictures has been read.
    _picture_read: Subscription,
    /// Tells when the document has been parsed: a long one is, off the UI thread, a moment after it is given.
    parsed: Keep<Subscription>,
}

impl MarkdownPreview {
    /// The document of `entry`'s file, whose start has been read.
    pub fn new(entry: &FileEntry, document: &Document, cx: &mut Context<Self>) -> Self {
        let state = cx.new(|cx| TextViewState::markdown(&document.text, cx).selectable(true));
        let mut parsed = Keep::default();
        if !state.read(cx).is_parsed() {
            parsed.hold(cx.observe(&state, |this: &mut Self, state, cx| {
                if state.read(cx).is_parsed() {
                    this.parsed.hold(None);
                    if let Some(search) = this.search.take() {
                        this.look_for(search.typed, cx);
                    }
                    cx.notify();
                }
            }));
        }
        // Links are told apart as text.
        let path = into_text(entry.path.clone());
        let links = Arc::new(Links {
            folder: parent_path(&path),
            root: format!("{}\\", volume_of(&path)),
            headings: document.headings.clone(),
            document: state.downgrade(),
        });
        let pictures = cx.new(|cx| Pictures::new(links.clone(), cx));
        // The document is a view of its own, inside this one.
        let picture_read = cx.observe(&pictures, |this, _, cx| this.state.update(cx, |_, cx| cx.notify()));
        Self {
            name: entry.name.clone().into(),
            links,
            more: document.more,
            state,
            search: None,
            pictures,
            menu: None,
            _picture_read: picture_read,
            parsed,
        }
    }

    /// Looks for what is typed from the match gone to last on, from the selection, or from the beginning. An empty
    /// text ends the search.
    fn look_for(&mut self, typed: SharedString, cx: &mut Context<Self>) {
        let document = self.state.read(cx);
        let text = document.rendered_text();
        let gone_to = self.search.as_ref().and_then(|search| search.matches.current());
        let from = gone_to.or_else(|| text.range_for_source(document.selected_source_range()?));
        self.search = TextSearch::new(typed, text.as_str(), from.map_or(0, |place| place.start));
        self.show_matches(cx);
    }

    /// Marks the matches, over them the one gone to, and scrolls there.
    fn show_matches(&self, cx: &mut Context<Self>) {
        let t = theme::tokens(cx);
        let (tone, found) = (theme::match_tone(t), theme::found_tone(t));
        let matches = self.search.as_ref().map(|search| &search.matches);
        let current = matches.and_then(Matches::current);
        let marks = matches.into_iter().flat_map(Matches::places);
        let marks = marks.map(|place| RangeHighlight::new(place.clone(), tone));
        let mark = current.iter().map(|place| RangeHighlight::new(place.clone(), found));
        let shown = self.state.update(cx, |document, cx| {
            document.set_range_highlights(marks.chain(mark), cx)?;
            current.clone().map_or(Ok(()), |place| document.reveal_range(place, cx))
        });
        if let Err(e) = shown {
            glint_core::crash::note(format_args!("couldn't show what was found in a document: {e}"));
        }
        cx.notify();
    }

    /// Opens the outline below the click. The heading chosen in it is scrolled to.
    fn open_outline(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.state.read(cx).rendered_text();
        self.menu = more::open(
            outline::rows(&self.links.headings, &text),
            t!("Outline"),
            at,
            Opens::DownToStart,
            window,
            cx,
            |this, heading: Option<LinkAction>, _, cx| {
                this.menu = None;
                if let Some(heading) = heading {
                    this.links.follow(&heading, cx);
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    /// The button over the document that opens its outline, if there is more than a title to go to.
    fn tools(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let outline = Button::new("markdown-outline")
            .ghost()
            .compact()
            .icon(IconName::ListTree)
            .selected(self.menu.is_some())
            .aria_expanded(self.menu.is_some())
            .tooltip(t!("Outline"))
            .accessibility_label(t!("Outline"))
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                this.open_outline(more::below(event), window, cx);
            }));
        let tools = corner_tools("markdown-toolbar", cx).child(outline);
        (self.links.headings.len() > 1).then(|| in_corner(tools))
    }

    /// The text as the view draws it, once it has been parsed.
    #[cfg(test)]
    pub fn rendered_text(&self, cx: &App) -> String {
        self.state.read(cx).rendered_text().as_str().to_string()
    }

    /// The document's view, with its pictures and its links.
    fn document(&self) -> TextView {
        let (pictures, words, links) = (self.pictures.clone(), self.links.clone(), self.links.clone());
        TextView::new(&self.state)
            .selectable(true)
            .scrollable(true)
            .image_source(move |address| Pictures::source(&pictures, address))
            .image_fallback(move |missing| StandIn::new(missing, &words).into_any_element())
            .on_link_click(move |url, _, _, cx| links.follow(&links.action(url), cx))
    }
}

impl Previewer for MarkdownPreview {
    fn is_ready(&self, cx: &App) -> bool {
        self.state.read(cx).is_parsed()
    }

    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        self.state.update(cx, |state, cx| {
            let step = state.bounds().size.height * 0.85;
            let blocks = state.list_state();
            let before = blocks.logical_scroll_top();
            blocks.scroll_by(match page {
                Page::Down => step,
                Page::Up => -step,
            });
            cx.notify();
            blocks.logical_scroll_top() != before
        })
    }

    fn copyable(&self, window: &Window, cx: &App) -> Option<Copyable> {
        let state = self.state.read(cx);
        let selected = SharedString::from(state.selected_text().trim().to_owned());
        (!selected.is_empty() || state.focus_handle().is_focused(window)).then_some(Copyable::Text(selected))
    }

    fn select_all(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, TextViewState::select_all);
    }

    fn searched(&self, _: &App) -> Option<Searched> {
        Some(Searched::ByBar)
    }

    fn find_with(&mut self, command: FindCommand, _: &mut Window, cx: &mut Context<Self>) {
        let forward = match command {
            FindCommand::Look(typed) => return self.look_for(typed, cx),
            FindCommand::Next => true,
            FindCommand::Previous => false,
        };
        if let Some(search) = &mut self.search {
            search.matches.step(forward);
            self.show_matches(cx);
        }
    }

    fn find_status(&self, cx: &App) -> Option<FindStatus> {
        // Until it has been parsed, there is no text to look in.
        let search = self.search.as_ref().filter(|_| self.is_ready(cx))?;
        Some(search.matches.status(self.more))
    }
}

impl Render for MarkdownPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        col()
            .id("markdown-preview")
            .size_full()
            .min_h_0()
            .text_start()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("markdown-document")
                            .role(Role::Document)
                            .aria_label(self.name.clone())
                            .test_support()
                            .size_full()
                            .px(space(5.))
                            .py(space(4.))
                            .child(self.document().size_full()),
                    )
                    .children(self.tools(cx)),
            )
            .children(self.more.then(|| only_the_start(cx)))
            .children(self.menu.as_ref().map(OpenMenu::layer))
    }
}

#[cfg(test)]
mod tests;
