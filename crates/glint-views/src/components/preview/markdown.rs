//! Markdown rendered with the kit's `TextView`, which parses CommonMark and GitHub's extensions itself (no HTML is
//! made, so nothing can run).
//!
//! `document.rs` has a document and the view that draws it, and `trail.rs` the ones that take each other's place. What
//! is in one: the properties before its text (`properties.rs`), its alerts (`alerts.rs`), its headings (`outline.rs`),
//! where its links lead (`links.rs`), its pictures (`pictures.rs`), and the buttons that copy its code and its tables
//! (`copy.rs`). `quoted.rs` shows a line of it that the list's search found.

mod alerts;
mod copy;
mod document;
mod links;
mod outline;
mod pictures;
mod properties;
mod quoted;
mod trail;

pub use document::Document;

use super::find::{FindCommand, FindStatus, Searched, TextSearch};
use super::more;
use super::previewer::{Copyable, Previewer};
use super::probe::NoText;
use super::room::Room;
use super::states::only_the_start;
use super::toolbar::{corner_tools, in_corner};
use super::{Place, Quoted};
use crate::components::menus::{OpenMenu, Opens};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::{i18n, t};
use document::Opened;
use glint_core::fsx::TextPreview as TextRead;
use glint_model::entries::FileEntry;
use gpui_kit::Task;
use links::LinkAction;
use trail::Trail;

/// Markdown rendered with the kit's `TextView`, and the Markdown its links lead to.
pub struct MarkdownPreview {
    /// The document on screen.
    shown: Opened,
    trail: Trail,
    search: Option<TextSearch>,
    /// The words to look for once there is a text to look in.
    words: SharedString,
    /// What the list's search found, to be shown then as well.
    wanted: Option<Quoted>,
    /// Hears of the lines pressed in the list.
    pressed: Keep<Subscription>,
    /// The outline, while it is open.
    menu: Option<OpenMenu>,
    /// Where the document is, and so when its tools show.
    room: Room,
    /// Waits until the first document has been parsed.
    _parsing: Task<()>,
}

impl EventEmitter<NoText> for MarkdownPreview {}

impl MarkdownPreview {
    /// The document drawn at `place`, which says how much room there is for its tools. What the list's search found in it
    /// is shown there.
    #[must_use]
    pub(super) fn at(mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) -> Self {
        self.room.is_at(place);
        self.show_quoted(place, window, cx);
        self
    }

    /// The document of `entry`'s file, whose start has been read.
    pub fn new(entry: &FileEntry, document: &Document, cx: &mut Context<Self>) -> Self {
        let shown = Opened::new(entry, document, cx.weak_entity(), cx);
        let parsed = shown.parsed(cx);
        let parsing = cx.spawn(async move |this, cx| {
            parsed.await;
            this.update(cx, |this, cx| {
                let words = std::mem::take(&mut this.words);
                if !words.is_empty() {
                    this.look_for(words, cx);
                }
                this.show_wanted(cx);
                cx.notify();
            })
            .ok();
        });
        Self {
            shown,
            trail: Trail::new(cx),
            search: None,
            words: SharedString::default(),
            wanted: None,
            pressed: Keep::default(),
            menu: None,
            room: Room::new(cx),
            _parsing: parsing,
        }
    }

    /// Looks for what is typed from what was gone to last on, from the selection, or from the beginning. An empty text
    /// ends the search.
    fn look_for(&mut self, typed: SharedString, cx: &mut Context<Self>) {
        if !self.shown.is_parsed(cx) {
            self.words = typed;
            return;
        }
        let gone_to = self
            .shown
            .leave_found()
            .or_else(|| self.search.as_ref()?.matches.current());
        let from = gone_to.or_else(|| self.shown.selection(cx));
        self.search_from(from.map_or(0, |place| place.start), typed, true, cx);
    }

    /// Looks for what is typed and marks it. The match gone to is the first one from the byte `from` of the text on,
    /// which the document is scrolled to if it is to be `revealed`.
    fn search_from(&mut self, from: usize, typed: SharedString, revealed: bool, cx: &mut Context<Self>) {
        self.search = TextSearch::new(typed, self.shown.text(cx).as_str(), from);
        self.show_matches(revealed, cx);
    }

    fn show_matches(&mut self, revealed: bool, cx: &mut Context<Self>) {
        let matches = self.search.as_ref().map(|search| &search.matches);
        self.shown.mark(matches, revealed, cx);
        cx.notify();
    }

    /// Opens the outline below the click. The heading chosen in it is scrolled to.
    fn open_outline(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = more::open(
            self.shown.outline(cx),
            t!("Outline"),
            at,
            Opens::DownToStart,
            window,
            cx,
            |this, heading: Option<LinkAction>, window, cx| {
                this.menu = None;
                if let Some(heading) = heading {
                    this.follow(&heading, window, cx);
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    /// The button over the document that opens its outline, if there is one.
    fn tools(&self, cx: &mut Context<Self>) -> Option<Div> {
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
        self.shown
            .has_outline()
            .then(|| in_corner(tools, self.shown.starts_at_the_right()))
    }

    /// The text as the view draws it, once it has been parsed.
    #[cfg(test)]
    pub fn rendered_text(&self, cx: &App) -> String {
        self.shown.text(cx).as_str().to_string()
    }
}

impl Previewer for MarkdownPreview {
    fn is_ready(&self, cx: &App) -> bool {
        self.shown.is_parsed(cx)
    }

    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        self.shown.page(page, cx)
    }

    fn copyable(&self, window: &Window, cx: &App) -> Option<Copyable> {
        let selected = SharedString::from(self.shown.selected_text(cx).trim().to_owned());
        let can_copy = !selected.is_empty() || self.shown.focus_handle(cx).is_focused(window);
        can_copy.then_some(Copyable::Text(selected))
    }

    fn select_all(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.shown.select_all(cx);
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
            self.shown.leave_found();
            search.matches.step(forward);
            self.show_matches(true, cx);
        }
    }

    fn find_status(&self, _: &App) -> Option<FindStatus> {
        let search = self.search.as_ref()?;
        Some(search.matches.status(self.shown.more))
    }

    fn renew(&mut self, entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.read_anew(entry, window, cx);
        true
    }
}

impl Render for MarkdownPreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tools = self.tools(cx).map(|tools| {
            if self.room.is_little(cx) {
                self.room.with_the_pointer(tools, window, cx).into_any_element()
            } else {
                tools.into_any_element()
            }
        });
        let margin = space(5.);
        let document = div()
            .id("markdown-document")
            .role(Role::Document)
            .aria_label(self.shown.name.clone())
            .test_support()
            .size_full()
            .py(space(4.));
        let view = self.shown.view().size_full();
        // The margin at the scrollbar's side is the view's own, so that the bar is beside the lines, and beside the tools
        // in the corner over them.
        let (document, view) = if i18n::is_rtl() {
            (document.pr(margin), view.pl(margin))
        } else {
            (document.pl(margin), view.pr(margin))
        };
        Room::around(col())
            .id("markdown-preview")
            .size_full()
            .min_h_0()
            .text_start()
            .children(self.trail_bar(cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(document.child(view))
                    .children(tools),
            )
            .children(self.shown.more.then(|| only_the_start(cx)))
            .children(self.menu.as_ref().map(OpenMenu::layer))
    }
}

#[cfg(test)]
mod tests;
