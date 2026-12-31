//! The dialog that the page of a command comes up in. It is as wide and as tall as the page needs, or as wide as the person
//! made it (`sides`), and closing it ends what the plugin's code does.

use super::Chosen;
use super::sides::{self, Sides};
use crate::dialogs::{self, Live};
use crate::kit::prelude::*;
use crate::plugins::making::{Changed, making};
use crate::plugins::page::{PluginPage, Room};
use crate::plugins::{self, Came, Session};
use crate::{core_bridge, theme};
use glint_core::plugins::{Error, Event, Shows};
use glint_model::plugins::Plugin;

/// How wide the dialog is, and how wide where a table or a picture needs the room.
const WIDTH: Pixels = px(560.);
const WIDER: Pixels = px(860.);

/// Shows `dialog`.
pub(super) fn show(dialog: &Entity<PageDialog>, window: &mut Window, cx: &mut App) {
    window
        .observe_release(dialog, cx, |_, window, cx| super::next_comes_up(window, cx))
        .detach();
    dialogs::show_live(window, cx, dialog.clone());
    dialog.update(cx, |dialog, cx| {
        dialog.is_up = true;
        dialog.takes_keyboard(window, cx);
        dialog.ask(window, cx);
    });
}

/// The page of a command, or of something that a plugin found, in a dialog or on its way there. Nothing else holds the page.
pub(super) struct PageDialog {
    page: Entity<PluginPage>,
    /// The command.
    chosen: Option<Chosen>,
    /// Whether it has come up, and whether what is on the page has had the keyboard.
    is_up: bool,
    had_keyboard: bool,
    /// Has the command begin once more.
    begins: Option<Task<()>>,
    pub(super) sides: Sides,
    _changes: Subscription,
}

impl PageDialog {
    /// The page called `title` of `plugin`, whose code runs in the `session` and says in `heard` what is new. A command was
    /// `chosen` for it.
    pub(super) fn new(
        plugin: Plugin,
        title: SharedString,
        chosen: Option<Chosen>,
        session: Box<dyn Session>,
        heard: async_channel::Receiver<Event>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let making = making(cx);
        let key = chosen.as_ref().map(|chosen| sides::key(&plugin.id, &chosen.label));
        let sides = Sides::of(key.as_deref(), cx);
        let page = cx.new(|cx| {
            let page = PluginPage::new(plugin, title, Room::Dialog, session, heard, window, cx);
            // What a search has found is gone with the code that found it.
            if chosen.is_some() { page } else { page.only_once() }
        });
        Self {
            page,
            chosen,
            is_up: false,
            had_keyboard: false,
            begins: None,
            sides,
            _changes: cx.subscribe_in(&making, window, |dialog, _, Changed(id), window, cx| {
                dialog.is_changed(id, window, cx);
            }),
        }
    }

    /// The files of the plugin called `id` are others now. If this is of that one, its command runs again, unless something
    /// would be done twice by that: there is a button for it then.
    fn is_changed(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.page.read(cx);
        if page.plugin().id != id {
            return;
        }
        if page.may_begin_again() {
            self.runs_again(window, cx);
        } else {
            self.page.update(cx, PluginPage::grows_old);
        }
    }

    /// Has the command run once more. What it shows takes the place of what is there.
    pub(super) fn runs_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chosen) = self.chosen.clone() else {
            return;
        };
        let (events, heard) = core_bridge::stream();
        let id = self.page.read(cx).plugin().id.clone();
        let agreed = plugins::agreed_to(&id, cx);
        let shows = (Shows::Command, chosen.label);
        let opening = plugins::backend(cx).open(id, shows, chosen.targets, agreed, events);
        self.begins = Some(cx.spawn_in(window, async move |this, cx| {
            let opened = opening.await;
            this.update_in(cx, |this, window, cx| this.opened(opened, heard, window, cx))
                .ok();
        }));
    }

    /// The command runs again, or can't.
    fn opened(
        &mut self,
        opened: Result<Came, Error>,
        heard: async_channel::Receiver<Event>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.begins = None;
        let Some(chosen) = self.chosen.clone() else {
            return;
        };
        let asks = match opened {
            Ok(Came::Runs { plugin, session }) => {
                let of = (*plugin, chosen.title);
                let begins = |page: &mut PluginPage, cx: &mut Context<PluginPage>| {
                    page.begins_again(of, session, heard, window, cx);
                };
                return self.page.update(cx, begins);
            }
            Err(error) => {
                return self.page.update(cx, |page, cx| page.fails((&error).into(), window, cx));
            }
            Ok(Came::Ask(_)) => true,
            Ok(Came::Started) => false,
        };
        // The person has to be asked about more first, or there is nothing to see any more.
        let (dialog, id) = (cx.entity(), self.page.read(cx).plugin().id.clone());
        window.defer(cx, move |window, cx| {
            super::closes(&dialog, window, cx);
            if asks {
                super::run(id, chosen.label, chosen.title, chosen.targets, window, cx);
            }
        });
    }

    pub(super) fn page(&self) -> &Entity<PluginPage> {
        &self.page
    }

    /// What the width is known by that the person gave it, where it is of a command.
    pub(super) fn key(&self, cx: &App) -> Option<String> {
        let chosen = self.chosen.as_ref()?;
        Some(sides::key(&self.page.read(cx).plugin().id, &chosen.label))
    }

    /// Whether it is of what was `chosen` from the plugin in the folder called `plugin`.
    pub(super) fn is_of(&self, plugin: &str, chosen: &Chosen, cx: &App) -> bool {
        self.chosen.as_ref() == Some(chosen) && self.page.read(cx).plugin().id == plugin
    }

    /// Has the person asked for what the page's code wants, if they can see whose page it is.
    pub(super) fn ask(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_up {
            self.page.update(cx, |page, cx| page.ask(window, cx));
        }
    }

    /// Gives the keyboard to the page when it comes up, and once more to what is on it as soon as there is something. While
    /// another dialog lies over it, that keeps the keyboard.
    pub(super) fn takes_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.had_keyboard || !dialogs::is_newest(cx.entity_id(), window, cx) {
            return;
        }
        self.page.update(cx, |page, cx| {
            page.takes_keyboard(window, cx);
            self.had_keyboard = page.has_page();
        });
    }
}

impl Live for PageDialog {
    fn head(&self, cx: &App) -> AnyElement {
        let page = self.page.read(cx);
        let plugin = page.plugin().title().to_owned();
        col()
            .w_full()
            .text_start()
            .child(isolate(page.title()))
            .child(
                // Whose page it is, which the page itself can't say otherwise.
                div()
                    .text_size(theme::size::XS)
                    .font_weight(FontWeight::NORMAL)
                    .text_color(theme::tokens(cx).muted_foreground)
                    .child(isolate(plugin)),
            )
            .into_any_element()
    }

    fn width(&self, cx: &App) -> Pixels {
        let by_itself = if self.page.read(cx).is_wide() { WIDER } else { WIDTH };
        self.sides.own().unwrap_or(by_itself)
    }

    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.page.update(cx, |page, cx| page.leave(window, cx))
    }

    fn over(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.sides(cx)
    }
}

impl Render for PageDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let enters = self.page.read(cx).enters();
        dialogs::main_action(cx, enters, |dialog, window, cx| {
            dialog.page.update(cx, |page, cx| page.enter(window, cx));
        });
        self.page.clone()
    }
}
