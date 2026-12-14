//! The documents that links led on from. A link to another Markdown document opens it in the place of the one the link
//! is in, with a bar over it that leads back. Whatever else a link names, the explorer goes to.

use super::document::{Document, Opened};
use super::links::LinkAction;
use super::{MarkdownPreview, TextRead};
use crate::components::preview::choose::{Body, View, choose};
use crate::components::preview::sources::read_text;
use crate::components::preview::toolbar::tool_button;
use crate::core_bridge::entry_at;
use crate::explorer::try_explorer;
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::entries::FileEntry;
use gpui_kit::accesskit::Live;
use gpui_kit::{AsyncWindowContext, Task};
use std::path::{Path, PathBuf};

/// The most documents kept to go back to.
pub(super) const MOST_LEFT: usize = 20;

/// The way from the document that is previewed to the one on screen.
pub(super) struct Trail {
    /// The documents gone on from, the last one last.
    left: Vec<Opened>,
    /// On the bar, to tell whether the keyboard is in it.
    bar: FocusHandle,
    /// Reads the document that a link leads to.
    going: Keep<Task<()>>,
}

impl Trail {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            left: Vec::new(),
            bar: cx.focus_handle(),
            going: Keep::default(),
        }
    }
}

impl MarkdownPreview {
    /// Does what a click on a link does.
    pub(super) fn follow(&mut self, action: &LinkAction, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            LinkAction::None => {}
            LinkAction::Start => self.shown.go_to_start(cx),
            LinkAction::Heading(place) => self.shown.go_to(place.clone(), cx),
            LinkAction::Web(address) => cx.open_url(address),
            LinkAction::Path { path, fragment } => self.go_on(path.clone(), fragment.clone(), window, cx),
        }
    }

    /// Goes on to what is at `path`, and there to the heading that `fragment` names. The document on screen stays until
    /// the next one can be drawn.
    fn go_on(&mut self, path: String, fragment: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.trail.going.hold(cx.spawn_in(window, async move |this, cx| {
            let Some((entry, document)) = document_at(PathBuf::from(&path), cx).await else {
                cx.update(|_, cx| {
                    if let Some(explorer) = try_explorer(cx) {
                        explorer.update(cx, |explorer, cx| explorer.go_to(&path, cx).detach());
                    }
                })
                .ok();
                return;
            };
            let opening = this.update(cx, |_, cx| {
                let next = Opened::new(&entry, &document, cx.weak_entity(), cx);
                let parsed = next.parsed(cx);
                (next, parsed)
            });
            let Ok((next, parsed)) = opening else {
                return;
            };
            parsed.await;
            this.update_in(cx, |this, window, cx| {
                if this.trail.left.len() == MOST_LEFT {
                    this.trail.left.remove(0);
                }
                let left = this.turn_to(next, window, cx);
                this.trail.left.push(left);
                if let Some(fragment) = fragment {
                    let place = this.shown.links.place(&fragment);
                    this.follow(&place, window, cx);
                }
            })
            .ok();
        }));
    }

    /// Goes back to the document that the link to this one is in, where it was left.
    fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // One that is still on its way isn't wanted any more.
        self.trail.going.hold(None);
        if let Some(before) = self.trail.left.pop() {
            self.turn_to(before, window, cx);
        }
    }

    /// Shows `next`, and gives the document it takes the place of.
    fn turn_to(&mut self, next: Opened, window: &mut Window, cx: &mut Context<Self>) -> Opened {
        // The bar goes with the last document there was to go back to.
        let in_bar = self.trail.left.is_empty() && self.trail.bar.contains_focused(window, cx);
        let in_document = self.shown.focus_handle(cx).is_focused(window);
        let mut left = std::mem::replace(&mut self.shown, next);
        left.rest(cx);
        // The outline was the other one's.
        self.menu = None;
        if in_bar || in_document {
            window.focus(&self.shown.focus_handle(cx), cx);
        }
        // What is looked for is marked here too, but the document stays where the link leads.
        if let Some(search) = self.search.take() {
            self.search_from(0, search.typed, false, cx);
        }
        cx.notify();
        left
    }

    /// The bar over a document that a link led to: the way back, what it is called, and the way to its folder.
    pub(super) fn trail_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let before = self.trail.left.last()?;
        let t = theme::tokens(cx);
        // For translators: {name} is the document with the link that was followed.
        let back = t!("Back to {name}", name = before.name.clone());
        let back = tool_button("markdown-back", back_icon(), back.clone(), back)
            .on_click(cx.listener(|this, _, window, cx| this.go_back(window, cx)));
        let path = self.shown.links.path.clone();
        let in_folder = t!("Show it in its folder");
        let in_folder =
            tool_button("markdown-in-folder", IconName::FolderOpen, in_folder.clone(), in_folder).on_click({
                let path = path.clone();
                move |_, _, cx| {
                    if let Some(explorer) = try_explorer(cx) {
                        explorer.update(cx, |explorer, cx| explorer.reveal_in_app(Path::new(&path), cx).detach());
                    }
                }
            });
        let path = SharedString::from(path);
        // A screen reader is told what came in the other one's place.
        let name = div()
            .id("markdown-name")
            .role(Role::Label)
            .aria_label(self.shown.name.clone())
            .aria_live(Live::Polite)
            .test_support()
            .flex_1()
            .min_w_0()
            .truncate()
            .tooltip(move |window, cx| tooltip(path.clone(), window, cx))
            .child(isolate(self.shown.name.clone()));
        Some(
            row_start()
                .id("markdown-trail")
                .track_focus(&self.trail.bar)
                // A press beside the buttons leaves the keyboard where it is.
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .flex_none()
                .gap(space(1.5))
                .px(space(1.5))
                .py(space(1.))
                .border_b_1()
                .border_color(t.border)
                .text_size(theme::size::XS)
                .child(back)
                .child(name)
                .child(in_folder),
        )
    }
}

/// The Markdown document at `path`, ready to show. None for anything else, as a folder, a file kept online only, or one
/// that can't be read: the explorer goes to what is there, and its preview says the rest.
async fn document_at(path: PathBuf, cx: &mut AsyncWindowContext) -> Option<(FileEntry, Document)> {
    let entry = cx.background_spawn(async move { entry_at(&path) }).await?;
    if choose(&entry, View::File) != Body::Markdown {
        return None;
    }
    let ready = |read: TextRead| (!read.binary && !read.text.trim().is_empty()).then(|| Document::of(read));
    let reading = cx.update(|_, cx| read_text(&entry.path, None, ready, cx)).ok()?;
    let document = reading.await.ok()??;
    Some((entry, document))
}
