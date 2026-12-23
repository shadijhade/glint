//! Settings → Right-click menu: the plugins in Glint's own folder for them, each with its commands, or with what is
//! wrong in it.

use super::backend::Backend;
use super::custom_menu;
use super::widgets;
use crate::explorer::try_explorer;
use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use glint_core::plugins::{Found, LONGEST_MANIFEST, NotRead};
use glint_model::custom::MOST_COMMANDS;
use glint_model::format::format_size;
use glint_model::location::Location;
use glint_model::plugins::{Fault, MANIFEST};
use std::sync::Arc;

/// The plugins found, read when Settings opens and each time the person comes back to it: whoever writes one has been in
/// an editor.
pub(crate) struct PluginRows {
    backend: Arc<dyn Backend>,
    found: Vec<Found>,
    /// Why they couldn't be read, or their folder opened.
    error: Option<SharedString>,
    _subscription: Subscription,
}

impl PluginRows {
    pub(super) fn new(backend: Arc<dyn Backend>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let this = Self {
            backend,
            found: Vec::new(),
            error: None,
            _subscription: cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.read(cx);
                }
            }),
        };
        this.read(cx);
        this
    }

    /// Reads the plugins in the background.
    fn read(&self, cx: &mut Context<Self>) {
        let reading = self.backend.plugins();
        cx.spawn(async move |this, cx| {
            let read = reading.await;
            this.update(cx, |this, cx| {
                match read {
                    Ok(found) => {
                        this.found = found;
                        this.error = None;
                    }
                    Err(error) => this.error = Some(error.to_string().into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Opens the folder that plugins go in, in a tab, and closes Settings. It is made when it isn't there.
    fn open_folder(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let making = self.backend.plugins_folder();
        // Settings, which another dialog may lie over by the time the folder is made.
        let settings = window.newest_dialog(cx);
        cx.spawn_in(window, async move |this, cx| {
            let made = making.await;
            this.update_in(cx, |this, window, cx| match made {
                Ok(folder) => {
                    if let Some(settings) = settings {
                        window.close_dialog_by_id(settings, cx);
                    }
                    if let Some(explorer) = try_explorer(cx) {
                        let folder = Location::from_path(folder);
                        explorer.update(cx, |explorer, cx| explorer.new_tab(Some(folder), cx));
                    }
                }
                Err(error) => {
                    this.error = Some(error.to_string().into());
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

/// Why a folder there is no plugin.
pub(super) fn words(why: &NotRead) -> SharedString {
    match why {
        NotRead::NoManifest => t!("There is no {file} in this folder", file = MANIFEST),
        NotRead::TooLong => t!(
            "Its {file} is over {size}",
            file = MANIFEST,
            size = format_size(LONGEST_MANIFEST)
        ),
        NotRead::NotUtf8 => t!("Its {file} isn't saved as UTF-8", file = MANIFEST),
        NotRead::Unreadable(reason) => t!("Couldn't read its {file}: {reason}", file = MANIFEST, reason = reason),
        // For translators: {reason} is in English, and says what isn't as JSON has it, and in which line.
        NotRead::Fault(Fault::Json(reason)) => t!("Its {file} is wrong: {reason}", file = MANIFEST, reason = reason),
        NotRead::Fault(Fault::NoCommands) => t!("Its {file} has no commands", file = MANIFEST),
        NotRead::Fault(Fault::TooManyCommands) => t!("{count} commands at most", count = MOST_COMMANDS),
        NotRead::Fault(Fault::Command { number, problem }) => t!(
            "Command {number}: {problem}",
            number = number,
            problem = custom_menu::words(problem)
        ),
    }
}

/// The row of a plugin: what it is called, and under it its commands or why it can't be used.
fn row(found: &Found, t: &theme::Tokens) -> AnyElement {
    let row = col()
        .id(widgets::id(&["settings-plugin", &found.id]))
        .role(Role::Group)
        .aria_label(SharedString::from(found.name().to_owned()))
        .test_support()
        .px(space(4.))
        .py(space(3.))
        .gap(space(0.5))
        .text_start()
        .child(isolate(found.name().to_owned()));
    match &found.plugin {
        Ok(plugin) => {
            let labels: Vec<_> = plugin.commands.iter().map(|one| &one.command.label).collect();
            let commands = SharedString::from(i18n::join(&labels, i18n::Separator::Comma));
            row.aria_description(commands.clone())
                .child(
                    div()
                        .text_size(theme::size::XS)
                        .text_color(t.muted_foreground)
                        .child(isolate(commands)),
                )
                .into_any_element()
        }
        Err(why) => row
            .child(widgets::refusal(&["settings-plugin-error", &found.id], words(why), t))
            .into_any_element(),
    }
}

impl Render for PluginRows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let open = widgets::button("plugins-folder", t!("Open"), Some(IconName::FolderOpen))
            .on_click(cx.listener(Self::open_folder));
        let hint = t!(
            "Each folder in it with a {file} adds commands to the right-click menus and the command palette. Glint asks before a plugin runs for the first time, and again once its files change.",
            file = MANIFEST
        );
        let mut rows = vec![widgets::setting_row(
            t!("Plugins folder"),
            Some(hint),
            vec![open.into_any_element()],
            &t,
        )];
        rows.extend(self.found.iter().map(|found| row(found, &t)));
        if let Some(error) = &self.error {
            let error = widgets::refusal(&["settings-plugins-error"], error.clone(), &t);
            rows.push(div().px(space(4.)).py(space(3.)).child(error).into_any_element());
        }
        widgets::section("plugins", t!("Plugins"), None, rows, &t)
    }
}
