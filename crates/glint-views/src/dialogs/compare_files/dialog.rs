//! The dialog that holds the views, and the functions that open it.

use super::backend::{Backend, CoreBackend, Side, is_picture};
use super::bytes::BytesPane;
use super::pictures::PicturesPane;
use super::text::{PaneEvent, TextModel, TextPane, side_tone};
use crate::actions;
use crate::components::segments::{Segment, segmented_small};
use crate::components::settings::tools::Tools;
use crate::dialogs::typing;
use crate::kit::page_list;
use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use glint_model::paths::parent_path;
use gpui_kit::KeyDownEvent;
use std::sync::Arc;

/// Which view of the two files the dialog shows (`View`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Text,
    Pictures,
    Bytes,
}

/// The view's entity.
enum Body {
    Text(Entity<TextPane>),
    Pictures(Entity<PicturesPane>),
    Bytes(Entity<BytesPane>),
}

/// What the views are made of, besides the two files.
#[derive(Clone)]
struct Wiring {
    backend: Arc<dyn Backend>,
    tools: Option<Entity<Tools>>,
    /// The dialog's focus: where the keyboard goes when a row or a button is used.
    focus: FocusHandle,
}

/// Two files, side by side.
pub struct CompareDialog {
    wiring: Wiring,
    left: Side,
    right: Side,
    swapped: bool,
    view: View,
    /// Both are pictures: the Pictures view is offered, and shown first.
    pictures: bool,
    body: Body,
    body_subscription: Option<Subscription>,
}

impl CompareDialog {
    /// A comparison of `left` and `right`, comparing at once.
    pub fn new(
        backend: Arc<dyn Backend>,
        tools: Option<Entity<Tools>>,
        left: Side,
        right: Side,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let pictures = is_picture(&left.path) && is_picture(&right.path);
        let wiring = Wiring {
            backend,
            tools,
            focus: cx.focus_handle(),
        };
        let view = if pictures { View::Pictures } else { View::Text };
        let (body, body_subscription) = Self::build_body(view, &wiring, left.clone(), right.clone(), window, cx);
        window.focus(&wiring.focus, cx);
        Self {
            wiring,
            left,
            right,
            swapped: false,
            view,
            pictures,
            body,
            body_subscription,
        }
    }

    /// The view for `view` over `a` and `b`, which starts its work at once.
    fn build_body(
        view: View,
        wiring: &Wiring,
        a: Side,
        b: Side,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Body, Option<Subscription>) {
        match view {
            View::Text => {
                let model = cx.new(|_| TextModel::new(wiring.backend.clone(), a, b));
                let (tools, focus) = (wiring.tools.clone(), wiring.focus.clone());
                let pane = cx.new(|cx| TextPane::new(model, tools, focus, window, cx));
                let subscription =
                    cx.subscribe_in(&pane, window, |this, _, event: &PaneEvent, window, cx| match event {
                        PaneEvent::ShowBytes => this.set_view(View::Bytes, window, cx),
                    });
                (Body::Text(pane), Some(subscription))
            }
            View::Pictures => {
                let focus = wiring.focus.clone();
                (Body::Pictures(cx.new(|cx| PicturesPane::new(&a, &b, focus, cx))), None)
            }
            View::Bytes => {
                let (backend, focus) = (wiring.backend.clone(), wiring.focus.clone());
                (
                    Body::Bytes(cx.new(|cx| BytesPane::new(backend, &a, &b, focus, window, cx))),
                    None,
                )
            }
        }
    }

    /// The views on offer, in order.
    pub fn views(&self) -> Vec<View> {
        let mut views = vec![View::Text];
        if self.pictures {
            views.push(View::Pictures);
        }
        views.push(View::Bytes);
        views
    }

    /// The view shown.
    #[cfg(test)]
    pub fn view(&self) -> View {
        self.view
    }

    /// The files as shown, left then right (swapped or not).
    pub fn sides(&self) -> (Side, Side) {
        if self.swapped {
            (self.right.clone(), self.left.clone())
        } else {
            (self.left.clone(), self.right.clone())
        }
    }

    /// The text view, when that is the view shown.
    #[cfg(test)]
    pub(super) fn text_pane(&self) -> Option<&Entity<TextPane>> {
        match &self.body {
            Body::Text(pane) => Some(pane),
            _ => None,
        }
    }

    /// The bytes view, when that is the view shown.
    #[cfg(test)]
    pub(super) fn bytes_pane(&self) -> Option<&Entity<BytesPane>> {
        match &self.body {
            Body::Bytes(pane) => Some(pane),
            _ => None,
        }
    }

    /// The pictures view, when that is the view shown.
    #[cfg(test)]
    pub(super) fn pictures_pane(&self) -> Option<&Entity<PicturesPane>> {
        match &self.body {
            Body::Pictures(pane) => Some(pane),
            _ => None,
        }
    }

    /// The folder of each file, in the order shown.
    fn folders(&self) -> [String; 2] {
        let (a, b) = self.sides();
        [parent_path(&a.path), parent_path(&b.path)]
    }

    /// Makes the view for the current choice (a new one every time).
    fn rebuild(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.release_pictures(window, cx);
        let (a, b) = self.sides();
        self.body_subscription = None;
        let (body, subscription) = Self::build_body(self.view, &self.wiring, a, b, window, cx);
        self.body = body;
        self.body_subscription = subscription;
        window.focus(&self.wiring.focus, cx);
        cx.notify();
    }

    /// Lets the pictures go of the GPU (the dialog is closing, or the view changing).
    pub fn release_pictures(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Body::Pictures(pane) = &self.body {
            pane.update(cx, |pane, _| pane.release(window));
        }
    }

    /// Shows `view`, unless it is shown.
    pub fn set_view(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        if view != self.view && self.views().contains(&view) {
            self.view = view;
            self.rebuild(window, cx);
        }
    }

    /// Swaps the sides.
    pub fn swap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.swapped = !self.swapped;
        self.rebuild(window, cx);
    }

    fn previous_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.body {
            Body::Text(pane) => pane.update(cx, |pane, cx| pane.go(-1, cx)),
            Body::Bytes(pane) => pane.update(cx, |pane, cx| pane.prev(window, cx)),
            Body::Pictures(_) => {}
        }
    }

    fn next_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.body {
            Body::Text(pane) => pane.update(cx, |pane, cx| pane.go(1, cx)),
            Body::Bytes(pane) => pane.update(cx, |pane, cx| pane.next(window, cx)),
            Body::Pictures(_) => {}
        }
    }

    fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Body::Text(pane) = &self.body {
            pane.update(cx, |pane, cx| pane.open_find(window, cx));
        }
    }

    /// The paging keys, when no box has the keyboard.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_focused_input(cx) {
            return;
        }
        let page = match event.keystroke.key.as_str() {
            "pagedown" => Page::Down,
            "pageup" => Page::Up,
            _ => return,
        };
        let handled = match &self.body {
            Body::Text(text) => {
                let scroll = text.read(cx).scroll.clone();
                page_list(&scroll, page)
            }
            Body::Bytes(bytes) => bytes.update(cx, |bytes, _| bytes.page(page)),
            Body::Pictures(_) => false,
        };
        if handled {
            cx.stop_propagation();
        }
    }

    /// The Text / Pictures / Bytes switch.
    fn switch(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let views = self.views().into_iter().map(|view| {
            let label = match view {
                View::Text => t!("Text"),
                View::Pictures => t!("Pictures"),
                View::Bytes => t!("Bytes"),
            };
            Segment::new(view, label)
        });
        let this = cx.weak_entity();
        segmented_small(
            "compare-view",
            t!("Compare as"),
            &self.view,
            views.collect(),
            move |view, window, cx| {
                this.update(cx, |this, cx| this.set_view(view, window, cx)).ok();
            },
            cx,
        )
    }

    /// The names of both files over what they hold, with Swap between them. Files of two folders say which.
    fn names(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let sides: [Side; 2] = self.sides().into();
        let folders = self.folders();
        let apart = folders[0] != folders[1];
        let halves = sides.into_iter().zip(folders).enumerate().map(|(n, (side, folder))| {
            let path = SharedString::from(side.path.clone());
            row()
                .id(("compare-name", n))
                .role(Role::Group)
                .aria_label(side.name())
                .test_support()
                .flex_1()
                .min_w_0()
                .gap(space(2.))
                .px(space(3.5))
                .py(space(1.5))
                // Room for Swap, which stands on the line between the two.
                .map(|half| {
                    if n == 0 {
                        half.pr(space(6.))
                    } else {
                        half.pl(space(6.)).border_l_1().border_color(t.border)
                    }
                })
                .tooltip(move |window, cx| tooltip(path.clone(), window, cx))
                .child(div().size_2().flex_none().rounded_full().bg(side_tone(n).opacity(0.7)))
                .child(
                    div()
                        .flex_shrink_0()
                        .max_w_full()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(t.foreground)
                        .child(isolate(side.name())),
                )
                .when(apart, |half| {
                    half.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(t.muted_foreground)
                            .child(isolate(folder)),
                    )
                })
        });
        let swap = Button::new("compare-swap")
            .outline()
            .xsmall()
            .icon(IconName::ArrowLeftRight)
            .tooltip(t!("Swap the sides"))
            .accessibility_label(t!("Swap the sides"))
            .on_click(cx.listener(|this, _, window, cx| this.swap(window, cx)));
        row()
            .id("compare-names")
            .relative()
            .w_full()
            .flex_none()
            .border_b_1()
            .border_color(t.border)
            .bg(t.chrome.opacity(0.6))
            .text_size(theme::size::XS)
            .children(halves)
            .child(
                row()
                    .absolute()
                    .inset_0()
                    .justify_center()
                    .child(div().rounded(theme::size::RADIUS_SM).bg(t.background).child(swap)),
            )
    }
}

impl Render for CompareDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let rem = theme::rem_size(cx);
        // 92% of the window's height less the dialog's title and padding, within 64 rem.
        let height = (window.viewport_size().height * 0.92 - rem * 8.).clamp(rem * 20., rem * 64.);
        let (a, b) = self.sides();
        let [folder, other] = self.folders();
        // Files of two folders say theirs beside their names.
        let place = if folder == other { folder } else { String::new() };
        let body: AnyElement = match &self.body {
            Body::Text(pane) => pane.clone().into_any_element(),
            Body::Pictures(pane) => pane.clone().into_any_element(),
            Body::Bytes(pane) => pane.clone().into_any_element(),
        };
        col()
            .id("compare")
            .role(Role::Group)
            .aria_label(t!("Compare {a} and {b}", a = a.name(), b = b.name()))
            .test_support()
            .key_context("Compare")
            .track_focus(&self.wiring.focus)
            .on_action(
                cx.listener(|this, _: &actions::ComparePreviousChange, window, cx| this.previous_change(window, cx)),
            )
            .on_action(cx.listener(|this, _: &actions::CompareNextChange, window, cx| this.next_change(window, cx)))
            .on_action(cx.listener(|this, _: &actions::CompareFind, window, cx| this.find(window, cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.on_key_down(event, window, cx)))
            .w_full()
            .h(height)
            .gap(space(2.))
            .text_size(theme::size::SM)
            // The dialog layer is outside the workspace's tree, so the start-aligned text is set here too.
            .text_start()
            .child(
                row_start()
                    .w_full()
                    .flex_none()
                    .gap(space(3.))
                    .child(
                        div()
                            .id("compare-folders")
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .child(isolate(place)),
                    )
                    .child(self.switch(cx)),
            )
            .child(
                col()
                    .flex_1()
                    .min_h_0()
                    .rounded(theme::size::RADIUS_LG)
                    .border_1()
                    .border_color(t.border)
                    .overflow_hidden()
                    .child(self.names(&t, cx))
                    .child(div().flex_1().min_h_0().child(body)),
            )
    }
}

/// What closing the dialog does (its X, Escape): lets go of the pictures and closes.
fn close_requested(view: &Entity<CompareDialog>, window: &mut Window, cx: &mut App) -> bool {
    view.update(cx, |view, cx| view.release_pictures(window, cx));
    true
}

// Wired: `MenuEvent::Compare` and the `CompareFiles` action (Ctrl+M) in workspace/, and `versions::Request::
// CompareFiles` there too.
/// Opens two files side by side (`MenuEvent::Compare { left, right }` and the `CompareFiles` action call this): text,
/// or pictures when both are, or bytes.
pub fn open(window: &mut Window, cx: &mut App, left: String, right: String) {
    let tools = crate::dialogs::action_run::tools_model(cx);
    open_with(
        window,
        cx,
        Arc::new(CoreBackend),
        tools,
        Side::new(left),
        Side::new(right),
    );
}

/// [`open`] for a given backend (tests pass a fake).
pub fn open_with(
    window: &mut Window,
    cx: &mut App,
    backend: Arc<dyn Backend>,
    tools: Option<Entity<Tools>>,
    left: Side,
    right: Side,
) -> Entity<CompareDialog> {
    let view = cx.new(|cx| CompareDialog::new(backend, tools, left, right, window, cx));
    let rem = theme::rem_size(cx);
    // min(96vw, 120rem).
    let width = (window.viewport_size().width * 0.96).min(rem * 120.).max(px(480.));
    let shown = view.clone();
    // The dialog layer takes the keyboard when it opens; Alt+Down and the others need it in the content.
    let after = view.clone();
    window.open_dialog(cx, move |dialog, _window, _cx| {
        let closing = shown.clone();
        dialog
            .title(t!("Compare files"))
            .right_to_left(i18n::is_rtl())
            .w(width)
            .centered()
            // Enter belongs to the dialog's own boxes, buttons and folds, not to the dialog layer (which would close it).
            .on_ok(|_, window, cx| {
                if !typing(window) {
                    cx.propagate();
                }
                false
            })
            .on_cancel(move |_, window, cx| close_requested(&closing, window, cx))
            .child(shown.clone())
    });
    after.update(cx, |view, cx| window.focus(&view.wiring.focus, cx));
    view
}
