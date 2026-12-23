//! Drawing the PDF preview: the pages in view with what is marked on them, the toolbar, and what shows instead of a
//! document.

use super::select::Drag;
use super::{PdfView, State, Zoom};
use crate::actions::FindInPreview;
use crate::components::preview::cards::password_card;
use crate::components::preview::find::{FindCommand, FindStatus, Searched};
use crate::components::preview::previewer::{Copyable, Previewer};
use crate::components::preview::room::Room;
use crate::components::preview::toolbar::{ZoomCommand, tool_button, zoom_level};
use crate::components::preview::trouble::{Told, cant_show};
use crate::kit::prelude::*;
use crate::theme::Tailwind;
use crate::{t, theme};
use glint_model::cut::Cut;
use glint_model::page_text::{Area, PageText};
use gpui_kit::{
    Bounds, CursorStyle, DispatchPhase, Hsla, MouseButton, MouseUpEvent, ObjectFit, ScrollEvent, canvas, fill, img,
};

/// A page is always white: the PDF is drawn for paper, so these are not the theme's.
const PAGE_WHITE: u32 = 0xff_ff_ff;
const PAGE_INK: u32 = 0x71_71_7a;

/// What the matches are marked with, and the one gone to. The marks lie over the page's picture, so its words show
/// through them.
pub(super) fn match_tone() -> Hsla {
    Tailwind::Amber400.hsla().opacity(0.4)
}

pub(super) fn found_tone() -> Hsla {
    Tailwind::Orange500.hsla().opacity(0.5)
}

impl Previewer for PdfView {
    fn is_ready(&self, _: &App) -> bool {
        self.state != State::Opening
    }

    fn zoom_with(&mut self, command: ZoomCommand, cx: &mut Context<Self>) -> bool {
        match command {
            ZoomCommand::In => self.zoom_in(cx),
            ZoomCommand::Out => self.zoom_out(cx),
            ZoomCommand::Fit => self.fit_width(cx),
            ZoomCommand::Actual => self.set_zoom(Zoom::Factor(1.), cx),
        }
        true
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

    fn copyable(&self, _: &Window, _: &App) -> Option<Copyable> {
        self.selected_text()
    }

    fn copy_unread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.copy_selection(window, cx);
    }

    fn select_all(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.select_everything(cx);
    }

    fn searched(&self, _: &App) -> Option<Searched> {
        matches!(self.state, State::Opening | State::Ready).then_some(Searched::ByBar)
    }

    fn find_with(&mut self, command: FindCommand, _: &mut Window, cx: &mut Context<Self>) {
        match command {
            FindCommand::Look(typed) => self.look_for(typed, cx),
            FindCommand::Next => self.step_match(true, cx),
            FindCommand::Previous => self.step_match(false, cx),
        }
    }

    fn find_status(&self, _: &App) -> Option<FindStatus> {
        self.search_status()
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
            .on_key_down(cx.listener(Self::on_key_down));
        match self.state.clone() {
            State::Opening => return root.child(self.waiting.clone()),
            State::Failed(trouble) => {
                let told = Told::new(&trouble).or_again(cx.listener(|this, _, window, cx| this.start(window, cx)));
                return root.child(cant_show(&self.entry, told, cx));
            }
            State::Password { wrong } => return root.child(self.password_card(wrong, &t, cx)),
            State::Ready => {}
        }
        self.sync(window, cx);
        if self.layout.is_none() {
            return root;
        }

        let (vw, _) = self.scroll.viewport();
        let overflows = self.scroll.get().content.0 > vw + 0.5;
        let held = match self.drag {
            Some(Drag::Text) => Some(CursorStyle::IBeam),
            Some(Drag::Pages { .. }) => overflows.then_some(CursorStyle::ClosedHand),
            None => None,
        };
        let cursor = match (held, self.over_text) {
            (None, true) => Some(CursorStyle::IBeam),
            (None, false) => overflows.then_some(CursorStyle::OpenHand),
            (held, _) => held,
        };
        let following = following(held, cx);
        let area = div()
            .id("pdf-pages")
            .role(Role::List)
            .aria_label(t!("Pages of {name}", name = self.entry.name.clone()))
            .test_support()
            .track_focus(&self.focus)
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .bg(t.muted)
            .when_some(cursor, Styled::cursor)
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                this.wheel(event, cx);
                cx.stop_propagation();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| this.pointer_down(event, window, cx)),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| this.pointer_over(event, cx)))
            .child(Self::pages(cx))
            .child(following)
            .children(focus_ring(&self.focus, window, cx))
            .scrollbar(&self.scroll, base::ScrollbarAxis::Both);

        let tools = self.toolbar(&t, cx);
        if self.room.is_little(cx) {
            let tools = self.room.over_the_foot(tools, window, cx);
            return Room::around(root).child(area).child(tools);
        }
        root.child(area).child(tools)
    }
}

impl PdfView {
    /// The pages in their box, laid out for the room that this very frame has for them: while the pane is resized, they
    /// go with its edge.
    fn pages(cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity();
        fitted(move |bounds, window, cx| {
            let id = view.entity_id();
            view.update(cx, |view, cx| {
                let resized = view.scroll.get().viewport.size != bounds.size;
                view.scroll.edit(|state| state.viewport = bounds);
                if resized {
                    view.sync(window, cx);
                    // What is around them, such as how far they are zoomed, is told by the frame after this one. (GPUI
                    // drops a redraw asked for during a draw.)
                    window.on_next_frame(move |_, cx| cx.notify(id));
                }
                div()
                    .size_full()
                    .children(view.page_views(window, cx))
                    .into_any_element()
            })
        })
        .absolute()
        .size_full()
    }

    /// The pages in view, each at its place in the column, with its picture and what is marked on it.
    fn page_views(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(layout) = &self.layout else {
            return Vec::new();
        };
        let t = &theme::tokens(cx).clone();
        let scroll = self.scroll.get();
        let content_width = layout.width(self.scroll.viewport().0);
        // As many of the screen's pixels as the picture has, which is drawn one for one then.
        let scale = window.scale_factor();
        let whole = |length: f32| px((length * scale).round() / scale);
        let is_heard = window.is_a11y_active() || cfg!(any(test, feature = "test-support"));
        self.pages_in_view()
            .map(|index| {
                let (width, height) = layout.extent(index);
                let x = (content_width - width) / 2. - scroll.x;
                let y = layout.top(index) - scroll.y;
                let text = self.known_text(index);
                let shown = match self.drawn.get(&index) {
                    Some(drawn) => img(drawn.image.clone())
                        .object_fit(ObjectFit::Fill)
                        .id("pdf-picture")
                        .test_support()
                        .size_full()
                        .into_any_element(),
                    None if self.failed.contains_key(&index) => cant_draw(index, cx).into_any_element(),
                    None => in_the_middle().child((index + 1).to_string()).into_any_element(),
                };
                div()
                    .id(("pdf-page", index))
                    .role(Role::ListItem)
                    .aria_label(t!("Page {n}", n = index + 1))
                    .aria_position_in_set(index + 1)
                    .aria_size_of_set(layout.len())
                    .test_support()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(whole(width))
                    .h(whole(height))
                    .bg(rgb(PAGE_WHITE))
                    .shadow(theme::elevation::raised(cx))
                    .overflow_hidden()
                    .child(shown)
                    .children(marked(self.marks_on(index, text.as_deref(), t)))
                    .children(text.filter(|_| is_heard).map(|text| lines_of(&text, width, height)))
                    // Over the picture, which would be squeezed into what a border around it leaves.
                    .child(div().absolute().inset_0().border_1().border_color(t.border))
                    .into_any_element()
            })
            .collect()
    }

    /// What is marked on page `page`, with its color: the words found, and over them what is selected.
    fn marks_on(&self, page: usize, text: Option<&PageText>, t: &theme::Tokens) -> Vec<(Area, Hsla)> {
        let mut marks = Vec::new();
        if let (Some(search), Some(text)) = (&self.search, text) {
            let (places, current) = (search.on_page(page), search.current());
            let on_page = places.iter().map(|place| place.start.at..place.end.at);
            for (place, areas) in places.iter().zip(text.areas_of(on_page)) {
                let gone_to = current.as_ref() == Some(place);
                let tone = if gone_to { found_tone() } else { match_tone() };
                marks.extend(areas.into_iter().map(|area| (area, tone)));
            }
        }
        if let Some(selection) = self.selected() {
            let tone = t.primary.opacity(0.3);
            match text {
                Some(text) => {
                    let place = selection.on_page(page, text.as_str().len());
                    marks.extend(text.areas_of([place]).flatten().map(|area| (area, tone)));
                }
                // A page whose text isn't known is selected as a whole.
                None if selection.on_page(page, usize::MAX) == (0..usize::MAX) => marks.push((Area::PAGE, tone)),
                None => {}
            }
        }
        marks
    }
}

impl PdfView {
    /// A PDF that needs a password: the sentence and the form (the viewer asked for one itself).
    fn password_card(&self, wrong: bool, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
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
        password_card(t!("This file is password-protected."), form, cx)
    }

    /// The row under the pages: the page box, Previous and Next page, zoom, Find and Copy text.
    fn toolbar(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let count = self.page_count().unwrap_or(0);
        let current = self.current_page().unwrap_or(1);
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
        .toggled(self.is_fit())
        .on_click(cx.listener(|this, _, _, cx| this.fit_width(cx)));
        let focus = self.focus.clone();
        let find = tool_button("pdf-find", IconName::Search, t!("Find"), t!("Find in what's previewed"))
            // Not a listener of this view, which the action's handler reads: it runs before this returns.
            .on_click(move |_, window, cx| focus.dispatch_action(&FindInPreview, window, cx));
        let copy = match self.copying() {
            Some(reading) => tool_button("pdf-copy-text", IconName::LoaderCircle, t!("Stop"), reading).on_click(
                cx.listener(|this, _, _, cx| {
                    this.give_up(cx);
                }),
            ),
            None => tool_button(
                "pdf-copy-text",
                IconName::Copy,
                t!("Copy text"),
                t!("Copy the selected text, or all text of this page"),
            )
            .on_click(cx.listener(|this, _, window, cx| this.copy_text(window, cx))),
        };

        let row = row_start()
            .id("pdf-tools")
            .role(Role::Toolbar)
            .aria_label(t!("PDF tools"))
            .test_support()
            .flex_none()
            .justify_center()
            .items_center()
            .gap(space(1.5))
            .text_size(theme::size::XS);
        if self.room.is_little(cx) {
            // The pages fit the width, and the wheel zooms with Ctrl held: turning them is what is left to do.
            return row.child(previous).child(page_status(status)).child(next).child(find);
        }
        row.flex_wrap()
            .px(space(3.))
            .py(space(1.5))
            .border_t_1()
            .border_color(t.border)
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
            .child(zoom_level("pdf-zoom-level", self.zoom()))
            .child(zoom_in)
            .child(fit)
            .child(find)
            .child(copy)
    }
}

/// Follows the pointer wherever it goes in the window while its button is `held`, which shows as that cursor.
fn following(held: Option<CursorStyle>, cx: &mut Context<PdfView>) -> impl IntoElement + use<> {
    let view = cx.weak_entity();
    canvas(
        |_, _, _| {},
        move |_, (), window, _| {
            if let Some(cursor) = held {
                window.set_window_cursor_style(cursor);
            }
            window.on_mouse_event({
                let view = view.clone();
                move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        view.update(cx, |view, cx| view.pointer_moved(event, cx)).ok();
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    view.update(cx, PdfView::let_go).ok();
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

/// What a page says in its middle, instead of its picture.
fn in_the_middle() -> Div {
    col()
        .size_full()
        .items_center()
        .justify_center()
        .gap(space(2.))
        .text_color(rgb(PAGE_INK))
        .text_size(theme::size::SM)
}

/// What is on page `page` when Windows couldn't draw it.
fn cant_draw(page: usize, cx: &mut Context<PdfView>) -> impl IntoElement + use<> {
    let sentence = t!("Couldn't draw this page");
    in_the_middle()
        .child(
            div()
                .id("pdf-page-failed")
                .role(Role::Label)
                .aria_label(sentence.clone())
                .test_support()
                .child(sentence),
        )
        .child(
            Button::new("pdf-draw-again")
                .small()
                .label(t!("Try again"))
                .on_click(cx.listener(move |this, _, _, cx| this.draw_again(page, cx))),
        )
}

/// `marks` on a page, each in its color.
fn marked(marks: Vec<(Area, Hsla)>) -> Option<impl IntoElement> {
    (!marks.is_empty()).then(|| {
        canvas(
            |_, _, _| {},
            move |page, (), window, _| {
                for (area, tone) in marks {
                    let [left, top, right, bottom] = area.on_page(page.size.width.into(), page.size.height.into());
                    let corner = |x: f32, y: f32| page.origin + point(px(x), px(y));
                    window.paint_quad(fill(
                        Bounds::from_corners(corner(left, top), corner(right, bottom)),
                        tone,
                    ));
                }
            },
        )
        .absolute()
        .inset_0()
    })
}

/// The lines of `text` where they stand on a page this wide and high, for a screen reader: the page is a picture.
fn lines_of(text: &PageText, width: f32, height: f32) -> impl IntoElement + use<> {
    let lines = text.lines().zip(text.areas_of(text.lines())).enumerate();
    div()
        .absolute()
        .inset_0()
        .children(lines.filter_map(|(n, (line, areas))| {
            let [left, top, right, bottom] = areas
                .into_iter()
                .map(|area| area.on_page(width, height))
                .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])?;
            Some(
                div()
                    .id(("pdf-line", n))
                    .role(Role::Label)
                    .aria_label(text.as_str().cut(line).to_owned())
                    .test_support()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(right - left))
                    .h(px(bottom - top)),
            )
        }))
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
