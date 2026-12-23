//! What a plugin may do, and the lines it runs: in the questions about it, and on its page in the marketplace.

use super::grants::{in_order, sign, words};
use crate::kit::page_scroll;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::plugins::{Agreed, Permission, Plugin, PluginCommand};
use gpui_kit::KeyDownEvent;

/// The list of both in a question. It scrolls by itself, with the keyboard too, so that the question's buttons stay in
/// sight and every line can be read.
pub(super) struct Rights {
    plugin: Plugin,
    /// What the person agreed to before, if they were asked already.
    before: Option<Agreed>,
    /// The command that was chosen, until the list went to it: its line is the one about to run.
    goes_to: Option<String>,
    /// What the question needs beside the list, in rems.
    beside: f32,
    focus: FocusHandle,
    scrolled: ScrollHandle,
}

impl Rights {
    pub(super) fn new(
        plugin: Plugin,
        before: Option<Agreed>,
        goes_to: Option<String>,
        beside: f32,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            plugin,
            before,
            goes_to,
            beside,
            focus: cx.focus_handle().tab_stop(true),
            scrolled: ScrollHandle::new(),
        }
    }

    /// Whether the plugin wants something that the person agreed to it without.
    pub(super) fn wants_more(&self) -> bool {
        self.plugin.may.iter().any(|permission| self.is_new(permission))
    }

    /// Whether the plugin asks for `permission` only now, and the person agreed to it without.
    fn is_new(&self, permission: &Permission) -> bool {
        let before = self.before.as_ref();
        before.is_some_and(|before| !before.has(permission))
    }

    /// Page Up and Page Down in the list.
    fn page(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if Page::of(&event.keystroke).is_some_and(|page| page_scroll(&self.scrolled, page)) {
            cx.stop_propagation();
            cx.notify();
        }
    }
}

/// What it comes to that `plugin` may do. One that `is_listed` in the marketplace comes with its updates from there, and
/// one press is enough for them.
pub(super) fn trust(plugin: &Plugin, is_listed: bool) -> SharedString {
    if plugin.starts_programs() && is_listed {
        t!(
            "It can do whatever you can: change and delete your files, and use the internet. Install it only if you trust who made it."
        )
    } else if plugin.starts_programs() {
        t!(
            "It can do whatever you can: change and delete your files, and use the internet. Allow it only if you trust where it comes from. Glint asks again once its files change."
        )
    } else if plugin.may.is_empty() {
        t!("It can only show you something. It reaches none of your files and no other computer.")
    } else {
        t!("It can do what is listed here and nothing else. Glint asks again when it wants more.")
    }
}

/// What `plugin` may do by the entry `number` of its `may`, and what it says it needs that for.
pub(super) fn permission(
    plugin: &Plugin,
    (number, permission): (usize, &Permission),
    is_new: bool,
    t: &theme::Tokens,
) -> impl IntoElement + Styled + use<> {
    let lines: Vec<SharedString> = permission.grants.iter().map(words).collect();
    let reason = t!(
        "Its reason: {reason}",
        reason = isolate(plugin.say(&permission.reason).to_owned())
    );
    let not_yet = t!("Not allowed yet");
    let mut said = vec![reason.clone()];
    if is_new {
        said.insert(0, not_yet.clone());
    }
    align_row(3.)
        .id(("plugin-may", number))
        .role(Role::ListItem)
        .aria_label(SharedString::from(lines.join("\n")))
        .aria_description(SharedString::from(said.join("\n")))
        .test_support()
        .items_start()
        .w_full()
        .px(space(3.))
        .py(space(2.))
        .child(permission.grants.first().map_or_else(div, |grant| {
            div()
                .flex_none()
                .pt(space(0.5))
                .child(
                    icon(sign(grant))
                        .size_4()
                        .text_color(if is_new { t.warning } else { t.muted_foreground }),
                )
        }))
        .child(
            col().flex_1().min_w_0().children(lines).child(
                div()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(reason),
            ),
        )
        .when(is_new, |row| {
            row.child(
                div()
                    .flex_none()
                    .text_size(theme::size::XS)
                    .text_color(t.warning)
                    .child(not_yet),
            )
        })
}

/// What `command` is called, which is `name` to the person, and the whole line it runs.
pub(super) fn command(
    command: &PluginCommand,
    name: &str,
    t: &theme::Tokens,
) -> impl IntoElement + ParentElement + Styled + use<> {
    let line = command.command.command_line();
    col()
        .id(SharedString::from(format!("plugin-command-{}", command.command.label)))
        .role(Role::ListItem)
        .aria_label(SharedString::from(name.to_owned()))
        .aria_description(line.clone())
        .test_support()
        .w_full()
        .px(space(3.))
        .py(space(2.))
        .child(isolate(name.to_owned()))
        .child(
            div()
                .w_full()
                .text_size(theme::size::XS)
                .font_family(theme::CONSOLAS)
                .text_color(t.muted_foreground)
                .child(in_order(&line)),
        )
}

impl Render for Rights {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let goes_to = self.goes_to.take();
        let plugin = &self.plugin;
        // What is new stands first.
        let mut may: Vec<(usize, &Permission)> = plugin.may.iter().enumerate().collect();
        may.sort_by_key(|(_, permission)| !self.is_new(permission));
        let mut rows: Vec<AnyElement> = may
            .into_iter()
            .map(|entry| permission(plugin, entry, self.is_new(entry.1), &t).into_any_element())
            .collect();
        let name = if rows.is_empty() {
            t!("What it runs")
        } else {
            t!("What it may do")
        };
        let lines = plugin.commands.iter().filter(|command| command.call.is_none());
        rows.extend(lines.map(|line| {
            let label = &line.command.label;
            command(line, plugin.say(label), &t)
                .when(goes_to.as_ref() == Some(label), |row| {
                    row.relative()
                        .child(bring_into_view(self.scrolled.clone(), cx.entity_id()))
                })
                .into_any_element()
        }));
        if rows.is_empty() {
            return div().into_any_element();
        }
        let (rem, ring) = (window.rem_size(), t.ring);
        col()
            .id("plugin-commands")
            .role(Role::List)
            .aria_label(name)
            .test_support()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::page))
            .relative()
            .max_h((window.viewport_size().height - rem * self.beside).clamp(rem * 6., rem * 24.))
            .rounded(theme::size::RADIUS_LG)
            .border_1()
            .border_color(t.border)
            .focus_visible(move |list| list.border_color(ring))
            .child(keeps_wheel(&self.scrolled))
            .child(
                div()
                    .id("plugin-commands-scrolled")
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scrolled)
                    .children(rows),
            )
            .vertical_scrollbar(&self.scrolled)
            .into_any_element()
    }
}
