//! The page of a plugin that belongs beside the files, as `"beside": true` in its `plugin.json` says: the person sees what it
//! does to the rest of the window, and can go on in their folders meanwhile. There is one at a time, and those that go on
//! out of sight because an agent is at work for them (`aside`).

use crate::components::menus::plugins::icon_of as icon_of_command;
use crate::components::panel_header::close_tip;
use crate::components::plugin_pages::{Named, icon_of, inside};
use crate::components::settings::widgets;
use crate::dialogs::plugin::ask;
use crate::explorer::{ExplorerEvent, PageBeside, Request, explorer};
use crate::kit::prelude::*;
use crate::plugins;
use crate::plugins::page::{PluginPage, Room};
use crate::plugins::showing::{Closed, Showing, State};
use crate::{t, theme};
use aside::Aside;
use glint_core::plugins::Shows;

mod aside;
#[cfg(test)]
mod tests;

/// What it tells the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BesideEvent {
    /// It is to go, and the keyboard to go back to the files.
    Closed,
}

/// Has the window show `page` beside the files.
pub(crate) fn open(page: PageBeside, cx: &mut App) {
    explorer(cx).update(cx, |_, cx| {
        cx.emit(ExplorerEvent::Request(Request::PageBeside(page)));
    });
}

/// The page, under a head of its own.
pub struct PluginBeside {
    of: PageBeside,
    showing: Entity<Showing>,
    /// The page that has come, and what hears when it changes.
    page: Option<(EntityId, Subscription)>,
    /// Whether the person has been asked what they have to agree to.
    has_asked: bool,
    /// What there is to it while it goes on out of sight.
    aside: Option<Aside>,
    /// The keyboard, where nothing on the page has it.
    focus: FocusHandle,
    _heard: [Subscription; 3],
}

impl EventEmitter<BesideEvent> for PluginBeside {}

impl Focusable for PluginBeside {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl PluginBeside {
    /// The page `of` a plugin, which has the keyboard.
    pub fn new(of: PageBeside, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let showing = cx.new(|cx| {
            let (plugin, shows, targets) = (of.plugin.clone(), of.shows.clone(), of.targets.clone());
            Showing::new(plugin, shows, targets, Room::Beside, window, cx)
        });
        showing.update(cx, |showing, cx| showing.comes_into_sight(true, window, cx));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        // What had the keyboard on the page is gone: the page has it again. The files would, and there Ctrl+Z takes back what
        // was done to files.
        let focus_lost = cx.on_focus_lost(window, |this, window, cx| {
            let left = window.focus_lost_restore_target(cx);
            if left.is_some_and(|left| this.focus.contains(&left, window)) {
                this.focus.focus(window, cx);
                this.focus_page(window, cx);
            }
        });
        let heard = [
            cx.observe_in(&showing, window, |this, _, window, cx| this.shows_other(window, cx)),
            cx.subscribe(&showing, |_, _, _: &Closed, cx| cx.emit(BesideEvent::Closed)),
            focus_lost,
        ];
        Self {
            of,
            showing,
            page: None,
            has_asked: false,
            aside: None,
            focus,
            _heard: heard,
        }
    }

    /// Whether it is this page of a plugin.
    #[must_use]
    pub fn is_of(&self, page: &PageBeside) -> bool {
        self.of == *page
    }

    /// The folder of the plugin whose page it is.
    #[must_use]
    pub fn plugin(&self) -> &str {
        &self.of.plugin
    }

    /// Gives the page the keyboard, unless it is there already.
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.contains_focused(window, cx) {
            self.focus.focus(window, cx);
            self.focus_page(window, cx);
        }
    }

    /// What the page lays over the rest of the window: what outlines the part that is pointed at, or handles.
    #[must_use]
    pub fn overlay(&self, cx: &App) -> Option<AnyElement> {
        self.shown(cx)?.read(cx).overlay(cx)
    }

    fn shown<'a>(&self, cx: &'a App) -> Option<&'a Entity<PluginPage>> {
        self.showing.read(cx).page(cx)
    }

    /// Gives the keyboard to what is there for it on the page, once there is one.
    fn focus_page(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.shown(cx).cloned() {
            page.update(cx, |page, cx| page.takes_keyboard(window, cx));
        }
    }

    /// There is something else to see: the page has come, say, or a question before it.
    fn shows_other(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_command = self.of.shows.0 == Shows::Command;
        if let State::Asks(question) = self.showing.read(cx).state()
            && is_command
            && !self.has_asked
        {
            // They chose it just now.
            self.has_asked = true;
            let question = question.clone();
            ask(question, window, cx);
        }
        let page = self.shown(cx).cloned();
        let is_new = page.as_ref().map(Entity::entity_id) != self.page.as_ref().map(|(page, _)| *page);
        if is_new {
            self.page = page.map(|page| {
                let heard = cx.observe_in(&page, window, |this, _, window, cx| {
                    this.looks_who_works(window, cx);
                    // What it lays over the window is the window's to draw.
                    cx.notify();
                });
                (page.entity_id(), heard)
            });
        }
        self.looks_who_works(window, cx);
        // It is there now, and has the keyboard that waited for it.
        if self.focus.is_focused(window) {
            self.focus_page(window, cx);
        }
        cx.notify();
    }

    /// What the page is called: as it says itself, or as what has it is `named`.
    fn title(&self, named: &Named, cx: &App) -> SharedString {
        let title = self.shown(cx).map(|page| page.read(cx).title());
        title.unwrap_or_else(|| named.name.clone())
    }

    /// What the place or the command is called that has the page, and its picture.
    fn named(&self, cx: &mut App) -> Named {
        let (shows, label) = &self.of.shows;
        let known = plugins::known(cx);
        let plugin = known
            .read(cx)
            .plugins()
            .iter()
            .find(|plugin| plugin.id == self.of.plugin);
        let icon = plugin.and_then(|plugin| match shows {
            Shows::Place => plugin.places.iter().find(|place| place.label == *label).map(icon_of),
            Shows::Command => {
                let command = plugin.commands.iter().find(|command| command.command.label == *label);
                command.map(icon_of_command)
            }
            Shows::Preview => None,
        });
        let name = plugin.map_or(&**label, |plugin| plugin.say(label));
        Named {
            name: name.trim_end_matches('…').to_owned().into(),
            icon: icon.unwrap_or(IconName::Puzzle),
        }
    }

    /// Escape, which nothing on the page had a use for.
    fn key(event: &KeyDownEvent, cx: &mut Context<Self>) {
        let is_escape = event.keystroke.key == "escape" && !event.keystroke.modifiers.modified();
        if is_escape && !event.is_held {
            cx.stop_propagation();
            cx.emit(BesideEvent::Closed);
        }
    }
}

impl Render for PluginBeside {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let named = self.named(cx);
        let title = self.title(&named, cx);
        let close = widgets::icon_button("plugin-beside-close", IconName::X, t!("Close {title}", title = title))
            .tooltip(close_tip(&title))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(BesideEvent::Closed)));
        let head = row_start()
            .flex_none()
            .w_full()
            .h(space(11.))
            .ps(4.)
            .pe(2.)
            .gap(space(2.))
            .child(icon(named.icon).size_4().flex_none().text_color(t.muted_foreground))
            .child(
                div()
                    .id("plugin-beside-title")
                    .role(Role::Heading)
                    .aria_label(title.clone())
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_start()
                    .text_size(theme::size::SM)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(isolate(title.clone())),
            )
            .child(close);
        col()
            .id("plugin-beside")
            .role(Role::Complementary)
            .aria_label(title)
            .test_support()
            .track_focus(&self.focus)
            .occlude()
            .on_key_down(cx.listener(|_, event, _, cx| Self::key(event, cx)))
            // A press anywhere on it brings the keyboard there.
            .capture_any_mouse_down(cx.listener(|this, _, window, cx| this.focus(window, cx)))
            .size_full()
            .bg(t.popover)
            .text_color(t.popover_foreground)
            .child(head)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .px(space(4.))
                    .pb(space(3.))
                    .child(inside(&self.showing, &self.of.plugin, &named, cx)),
            )
    }
}
