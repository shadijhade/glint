//! Drawing the PDF preview: the pages in view, the toolbar, and what shows instead of a document.

use super::layout::Layout;
use super::{PAGE_INK, PAGE_WHITE, PdfView, State, Texts};
use crate::components::preview::previewer::Previewer;
use crate::components::preview::states::{big_icon, centered, sentence};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::format::plural_sentence;
use gpui_kit::{MouseButton, ObjectFit, ScrollEvent, canvas, img};

impl Previewer for PdfView {
    fn is_ready(&self, _: &App) -> bool {
        self.state != State::Opening
    }

    /// 0.85 of the box's height, as the other previewers move.
    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        let (_, vh) = self.scroll.viewport();
        let step = vh * 0.85;
        let moved = self.scroll.by(
            0.,
            match page {
                Page::Down => step,
                Page::Up => -step,
            },
        );
        if moved {
            cx.notify();
        }
        moved
    }
}

impl Render for PdfView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let root = col()
            .id("pdf-view")
            .size_full()
            .min_h_0()
            .min_w_0()
            .text_start()
            .track_focus(&self.focus)
            .tab_stop(true)
            .on_key_down(cx.listener(Self::on_key_down));
        match self.state.clone() {
            State::Opening => return root.child(self.waiting.clone()),
            State::Failed(note) => return root.child(big_icon(&self.entry, Some(note), None, cx)),
            State::Password { wrong } => return root.child(self.password_card(wrong, &t, cx)),
            State::Ready => {}
        }
        self.sync(window);
        let Some(layout) = self.layout.as_ref() else {
            return root;
        };

        let scroll = self.scroll.get();
        let (vw, _) = self.scroll.viewport();
        let pages = self.page_views(layout, &t);
        let measuring = self.measuring(cx);

        let overflows = scroll.content.0 > vw + 0.5;
        let area = div()
            .id("pdf-pages")
            .role(Role::List)
            .aria_label(t!("Pages of {name}", name = self.entry.name.clone()))
            .test_support()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .bg(t.muted)
            .when(overflows, Styled::cursor_grab)
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                this.wheel(event, cx);
                cx.stop_propagation();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| this.pointer_down(event, window, cx)),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| this.pointer_moved(event, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.drag = None))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, _| this.drag = None))
            .child(measuring)
            .children(pages)
            .scrollbar(&self.scroll, base::ScrollbarAxis::Both);

        let find = self.finding.then(|| self.find_row(&t, cx));
        root.children(find).child(area).child(self.toolbar(&t, cx))
    }
}

/// Where the text looked for is: "On 1 page", "On 3 pages".
pub(super) fn on_pages(pages: usize) -> SharedString {
    plural_sentence(pages, "On {n} page", "On {n} pages", &[]).into()
}

impl PdfView {
    /// The pages in view, each at its place in the column and with its picture or, until that is drawn, its number.
    fn page_views(&self, layout: &Layout, t: &theme::Tokens) -> Vec<AnyElement> {
        let scroll = self.scroll.get();
        let (viewport_width, viewport_height) = self.scroll.viewport();
        let content_width = layout.width(viewport_width);
        layout
            .visible(scroll.y, scroll.y + viewport_height)
            .map(|index| {
                let (width, height) = layout.extent(index);
                let x = (content_width - width) / 2. - scroll.x;
                let y = layout.top(index) - scroll.y;
                let picture = self.drawn.get(&index).map(|d| d.image.clone());
                div()
                    .id(("pdf-page", index))
                    .role(Role::Image)
                    .aria_label(t!("Page {n}", n = index + 1))
                    .test_support()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(width))
                    .h(px(height))
                    .bg(rgb(PAGE_WHITE))
                    .border_1()
                    .border_color(t.border)
                    .shadow_sm()
                    .overflow_hidden()
                    .map(|page| match picture {
                        Some(image) => page.child(img(image).object_fit(ObjectFit::Fill).size_full()),
                        None => page.child(centered_number(index + 1)),
                    })
                    .into_any_element()
            })
            .collect()
    }

    /// The canvas over the pages that measures their box, and asks for a frame when its size changes.
    fn measuring(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let area = self.scroll.clone();
        let id = cx.entity_id();
        canvas(
            move |bounds, window, _| {
                if area.get().viewport != bounds {
                    let resized = area.get().viewport.size != bounds.size;
                    area.edit(|state| state.viewport = bounds);
                    if resized {
                        // Not `cx.notify` here: GPUI drops a redraw asked for during a draw. After this frame it
                        // counts.
                        window.on_next_frame(move |_, cx| cx.notify(id));
                    }
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
    }
}

impl PdfView {
    /// A PDF that needs a password: the sentence and the form (the viewer asked for one itself).
    fn password_card(&self, wrong: bool, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let line = t!("This file is password-protected.");
        let empty = self.password.read(cx).value().is_empty();
        let form = col()
            .id("pdf-password")
            .w_full()
            .max_w(space(72.))
            .gap(space(1.5))
            .text_size(theme::size::SM)
            .text_start()
            .child(
                align_row(1.5)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .on_key_down(clears_on_escape(&self.password))
                            .child(Input::new(&self.password).aria_label(t!("Password"))),
                    )
                    .child(
                        Button::new("pdf-password-open")
                            .primary()
                            .label(t!("Open"))
                            .when(!self.password_busy, |b| b.icon(IconName::KeyRound))
                            .loading(self.password_busy)
                            .disabled(empty || self.password_busy)
                            .on_click(cx.listener(|this, _, window, cx| this.submit_password(window, cx))),
                    ),
            )
            .when(wrong, |form| {
                let note = t!("That password didn't open it.");
                form.child(
                    div()
                        .id("pdf-password-error")
                        .role(Role::Alert)
                        .aria_label(note.clone())
                        .test_support()
                        .text_size(theme::size::XS)
                        .text_color(t.destructive)
                        .child(note),
                )
            });
        centered(cx)
            .id("pdf-locked")
            .role(Role::Group)
            .aria_label(line.clone())
            .test_support()
            .child(
                icon(IconName::FileLock)
                    .size(px(56.))
                    .flex_none()
                    .text_color(t.muted_foreground),
            )
            .child(sentence(line))
            .child(div().w_full().flex().justify_center().child(form))
    }

    /// Find: the box, Previous and Next, and what was found.
    fn find_row(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.find.read(cx).value().trim().to_string();
        let status: SharedString = match &self.texts {
            Texts::Reading | Texts::Unread => t!("Reading the text…"),
            Texts::Failed(error) => error.to_string().into(),
            Texts::Ready(_) if query.is_empty() => t!("Type the words to look for"),
            Texts::Ready(_) if self.matches.is_empty() => t!("Not found"),
            Texts::Ready(_) => on_pages(self.matches.len()),
        };
        let step = |id: &'static str, glyph: IconName, label: SharedString, forward: bool, cx: &mut Context<Self>| {
            Button::new(id)
                .ghost()
                .small()
                .icon(glyph)
                .accessibility_label(label.clone())
                .tooltip(label)
                .disabled(self.matches.is_empty())
                .on_click(cx.listener(move |this, _, window, cx| this.find_step(forward, window, cx)))
        };
        let previous = step(
            "pdf-find-previous",
            IconName::ChevronUp,
            t!("Previous match"),
            false,
            cx,
        );
        let next = step("pdf-find-next", IconName::ChevronDown, t!("Next match"), true, cx);
        row_start()
            .id("pdf-find")
            .role(Role::Group)
            .aria_label(t!("Find bar"))
            .test_support()
            .flex_none()
            .gap(space(1.5))
            .px(space(3.))
            .py(space(1.5))
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.close_find(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .w(space(48.))
                    .flex_none()
                    .child(Input::new(&self.find).small().aria_label(t!("Find in this PDF"))),
            )
            .child(previous)
            .child(next)
            .child(
                div()
                    .id("pdf-find-status")
                    .role(Role::Status)
                    .aria_label(status.clone())
                    .test_support()
                    .min_w_0()
                    .truncate()
                    .text_color(t.muted_foreground)
                    .child(status),
            )
    }

    /// The row under the pages: the page box, Previous and Next page, zoom, Find and Copy text.
    fn toolbar(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.page_count().unwrap_or(0);
        let current = self.current_page().unwrap_or(1);
        let zoom = self.zoom();
        let percent = t!("{n}%", n = (zoom * 100.).round());
        let previous = tool_button(
            "pdf-previous",
            IconName::ChevronUp,
            t!("Previous page"),
            t!("The previous page (Page Up scrolls a screen)"),
        )
        .disabled(current <= 1)
        .on_click(cx.listener(|this, _, _, cx| {
            let n = this.current_page().unwrap_or(1);
            this.go_to_page(n.saturating_sub(1).max(1), cx);
        }));
        let next = tool_button(
            "pdf-next",
            IconName::ChevronDown,
            t!("Next page"),
            t!("The next page (Page Down scrolls a screen)"),
        )
        .disabled(current >= count)
        .on_click(cx.listener(|this, _, _, cx| {
            let n = this.current_page().unwrap_or(1);
            this.go_to_page(n + 1, cx);
        }));
        let status = t!("Page {n} of {count}", n = current, count = count);
        let zoom_out = tool_button("pdf-zoom-out", IconName::ZoomOut, t!("Zoom out"), t!("Zoom out (-)"))
            .on_click(cx.listener(|this, _, _, cx| this.zoom_out(cx)));
        let zoom_in = tool_button("pdf-zoom-in", IconName::ZoomIn, t!("Zoom in"), t!("Zoom in (+)"))
            .on_click(cx.listener(|this, _, _, cx| this.zoom_in(cx)));
        let fit = tool_button(
            "pdf-fit",
            IconName::MoveHorizontal,
            t!("Fit width"),
            t!("Fit the page to the width of the pane (0)"),
        )
        .selected(self.is_fit())
        .on_click(cx.listener(|this, _, _, cx| this.fit_width(cx)));
        let find = tool_button(
            "pdf-find-toggle",
            IconName::Search,
            t!("Find"),
            t!("Find words: which pages have them (a page is a picture, so they aren't marked on it)"),
        )
        .selected(self.finding)
        .on_click(cx.listener(|this, _, window, cx| this.toggle_find(window, cx)));
        let copy = tool_button(
            "pdf-copy-text",
            if matches!(self.texts, Texts::Reading) && self.then.copy.is_some() {
                IconName::LoaderCircle
            } else {
                IconName::Copy
            },
            t!("Copy text"),
            t!("Copy the text of this page (a page is a picture, so it can't be selected on it)"),
        )
        .on_click(cx.listener(|this, _, window, cx| this.copy_text(window, cx)));

        row_start()
            .id("pdf-tools")
            .role(Role::Toolbar)
            .aria_label(t!("PDF tools"))
            .test_support()
            .flex_none()
            .flex_wrap()
            .justify_center()
            .items_center()
            .gap(space(1.5))
            .px(space(3.))
            .py(space(1.5))
            .border_t_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .child(previous)
            .child(
                div()
                    .w(space(14.))
                    .flex_none()
                    .on_key_down(clears_on_escape(&self.go_to))
                    .child(Input::new(&self.go_to).small().aria_label(t!("Go to page"))),
            )
            .child(page_status(status))
            .child(next)
            .child(zoom_out)
            .child(zoom_level(percent))
            .child(zoom_in)
            .child(fit)
            .child(find)
            .child(copy)
    }
}

/// The page's number, in the middle of a page not drawn yet.
fn centered_number(n: usize) -> impl IntoElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(rgb(PAGE_INK))
        .text_size(theme::size::SM)
        .child(n.to_string())
}

/// One of the toolbar's icon buttons.
fn tool_button(id: &'static str, glyph: IconName, label: SharedString, hint: SharedString) -> Button {
    Button::new(id)
        .ghost()
        .small()
        .icon(glyph)
        .accessibility_label(label)
        .tooltip(hint)
}

/// Which page is in view, as the toolbar says it.
fn page_status(status: SharedString) -> impl IntoElement {
    div()
        .id("pdf-page-status")
        .role(Role::Status)
        .aria_label(status.clone())
        .test_support()
        .flex_none()
        .child(status)
}

/// The zoom, as the toolbar says it.
fn zoom_level(percent: SharedString) -> impl IntoElement {
    div()
        .id("pdf-zoom-level")
        .role(Role::Status)
        .aria_label(t!("Zoom: {percent}", percent = percent.clone()))
        .test_support()
        .flex_none()
        .min_w(space(9.))
        .text_center()
        .child(percent)
}
