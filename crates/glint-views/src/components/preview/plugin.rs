//! A file as a plugin shows it: the page that the plugin's code makes of it (`crate::plugins::showing`), where a preview is.

use super::previewer::Previewer;
use super::states::{Waiting, kind_picture, middle, sentence};
use super::trouble::{Told, Trouble, cant_show};
use crate::kit::prelude::*;
use crate::plugins::page::Room;
use crate::plugins::showing::{Showing, State, allow_button, waits_for_engine};
use crate::{t, theme};
use glint_core::plugins::{Question, Shows};
use glint_model::custom::Target;
use glint_model::entries::FileEntry;
use glint_model::file_types::type_label;
use glint_model::plugins::OfPlugin;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

/// A file as a plugin shows it.
pub struct PluginPreview {
    entry: FileEntry,
    /// The view of the plugin.
    of: OfPlugin,
    /// Floating over another preview rather than filling the preview area.
    is_overlay: bool,
    showing: Entity<Showing>,
    /// What there is before the code has shown something.
    waiting: Entity<Waiting>,
    _subscription: Subscription,
}

impl PluginPreview {
    /// What the plugin's view `of` has for `entry`.
    pub fn new(entry: FileEntry, of: OfPlugin, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::build(entry, of, None, window, cx)
    }

    /// What the plugin's view `of` has for `entry`, floating over another preview within `limit` height.
    pub fn overlay(
        entry: FileEntry,
        of: OfPlugin,
        limit: Rc<Cell<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::build(entry, of, Some(limit), window, cx)
    }

    fn build(
        entry: FileEntry,
        of: OfPlugin,
        limit: Option<Rc<Cell<Pixels>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let is_overlay = limit.is_some();
        let target = Target {
            path: entry.path.clone(),
            is_folder: false,
        };
        let room = if is_overlay { Room::Overlay } else { Room::Pane };
        let showing = cx.new(|cx| {
            let shows = (Shows::Preview, of.label().to_owned());
            let plugin = of.plugin().to_owned();
            let mut showing = Showing::new(plugin, shows, Arc::new([target]), room, window, cx);
            if let Some(limit) = limit {
                showing.set_limit(limit, cx);
            }
            showing.comes_into_sight(true, window, cx);
            showing
        });
        Self {
            waiting: cx.new(|cx| Waiting::new(&entry, None, cx)),
            entry,
            of,
            is_overlay,
            _subscription: cx.observe(&showing, |_, _, cx| cx.notify()),
            showing,
        }
    }

    /// What there is while the person hasn't agreed.
    fn card(&self, question: &Question, cx: &App) -> impl IntoElement + use<> {
        let title = question.plugin.title();
        let why = if question.is_agreed() {
            waits_for_engine(title)
        } else {
            let name = isolate(title.to_owned());
            t!("The plugin “{name}” shows this file once you allow it.", name = name)
        };
        if self.is_overlay {
            let t = theme::tokens(cx);
            return col()
                .id("preview-plugin-asks")
                .role(Role::Group)
                .aria_label(why.clone())
                .test_support()
                .w_full()
                .gap(space(2.5))
                .p(space(3.))
                .child(
                    div()
                        .id("preview-plugin-why")
                        .role(Role::Status)
                        .aria_label(why.clone())
                        .test_support()
                        .text_size(theme::size::XS)
                        .text_color(t.muted_foreground)
                        .child(why),
                )
                .child(row_start().child(allow_button("preview-plugin-allow", question)))
                .into_any_element();
        }
        middle("preview-plugin-asks", Role::Group, type_label(&self.entry), cx)
            .child(kind_picture(&self.entry, cx))
            .child(
                sentence(why.clone())
                    .id("preview-plugin-why")
                    .role(Role::Status)
                    .aria_label(why)
                    .test_support(),
            )
            .child(allow_button("preview-plugin-allow", question))
            .into_any_element()
    }
}

impl Previewer for PluginPreview {
    fn is_ready(&self, cx: &App) -> bool {
        let showing = self.showing.read(cx);
        showing.page(cx).is_some() || matches!(showing.state(), State::Asks(_) | State::Failed(_))
    }

    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        let shown = self.showing.read(cx).page(cx).cloned();
        shown.is_some_and(|shown| shown.update(cx, |shown, cx| shown.scroll(page, cx)))
    }

    fn passes_on(&self, key: &Keystroke, window: &Window, cx: &App) -> bool {
        let shown = self.showing.read(cx).page(cx);
        shown.is_some_and(|shown| shown.read(cx).passes_on(key, window, cx))
    }
}

impl Render for PluginPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let showing = self.showing.read(cx);
        if let Some(page) = showing.page(cx) {
            return if self.is_overlay {
                div().w_full().p(space(2.5)).child(page.clone()).into_any_element()
            } else {
                div().size_full().p(space(3.)).child(page.clone()).into_any_element()
            };
        }
        match showing.state() {
            State::Opens { .. } | State::Runs { .. } if self.is_overlay => {
                let t = theme::tokens(cx);
                align_row(2.)
                    .id("preview-overlay-waiting")
                    .role(Role::Status)
                    .aria_label(t!("Working…"))
                    .test_support()
                    .w_full()
                    .p(space(3.))
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(Spinner::new().small())
                    .child(t!("Working…"))
                    .into_any_element()
            }
            State::Opens { .. } | State::Runs { .. } => self.waiting.clone().into_any_element(),
            State::Asks(question) => self.card(question, cx).into_any_element(),
            State::Failed(fault) if self.is_overlay => {
                let t = theme::tokens(cx);
                let edit = fault.button("preview-plugin-edit", self.of.plugin(), cx);
                let again = Button::new("preview-try-again")
                    .outline()
                    .small()
                    .label(t!("Try again"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.showing.update(cx, |showing, cx| showing.begin(window, cx));
                    }));
                col()
                    .id("preview-overlay-failed")
                    .role(Role::Alert)
                    .aria_label(fault.why.clone())
                    .test_support()
                    .w_full()
                    .gap(space(2.5))
                    .p(space(3.))
                    .child(
                        align_row(2.)
                            .items_start()
                            .text_size(theme::size::XS)
                            .child(
                                icon(IconName::TriangleAlert)
                                    .size_4()
                                    .flex_none()
                                    .mt(space(0.5))
                                    .text_color(t.warning),
                            )
                            .child(div().flex_1().min_w_0().child(isolate(fault.why.clone()))),
                    )
                    .child(row_start().gap(space(2.)).child(again).children(edit))
                    .into_any_element()
            }
            State::Failed(fault) => {
                let trouble = Trouble::new(fault.why.clone()).passing();
                let edit = fault.button("preview-plugin-edit", self.of.plugin(), cx);
                let again = cx.listener(|this, _, window, cx| {
                    this.showing.update(cx, |showing, cx| showing.begin(window, cx));
                });
                let told = Told::new(&trouble).or_again(again).children(edit);
                cant_show(&self.entry, told, cx).into_any_element()
            }
        }
    }
}
