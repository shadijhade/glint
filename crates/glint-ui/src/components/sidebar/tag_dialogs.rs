//! The two dialogs a tag's menu opens: renaming it everywhere, and taking it off every file.

use crate::dialogs::tags;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::format::plural;

/// *Rename everywhere…*: a small dialog over the items that have the tag (`None` while they are being found).
pub(super) struct RenameTag {
    tag: String,
    paths: Option<Vec<String>>,
    input: Entity<InputState>,
    said: Option<SharedString>,
    _enter: Subscription,
}

/// Why `new` can't be the name of `old`'s replacement: it is empty, the same (in any case: tags are compared so) or has
/// a line break. `new` is the box as it is, before trimming.
fn refused(old: &str, new: &str) -> Option<SharedString> {
    let trimmed = new.trim();
    (new.contains(['\n', '\r']) || trimmed.is_empty() || trimmed.to_lowercase() == old.to_lowercase())
        .then(|| t!("Give the tag another name"))
}

impl RenameTag {
    fn new(tag: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(tag.clone()));
        // Enter in the box saves, as the button does.
        let enter = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.save(window, cx);
            }
        });
        Self {
            tag,
            paths: None,
            input,
            said: None,
            _enter: enter,
        }
    }

    /// The items that have the tag are known: Rename can act.
    pub(super) fn found(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        self.paths = Some(paths);
        cx.notify();
    }

    /// Renames: one change over every item, so one Undo step. A name that is refused is said in the dialog.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        let typed = self.input.read(cx).value().to_string();
        if let Some(why) = refused(&self.tag, &typed) {
            self.said = Some(why);
            cx.notify();
            return;
        }
        window.close_dialog(cx);
        tags::set_tags(
            window,
            cx,
            paths,
            vec![typed.trim().to_string()],
            vec![self.tag.clone()],
        );
    }
}

impl Render for RenameTag {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let title = t!("Rename the tag “{tag}”", tag = isolate(self.tag.clone()));
        let known = self.paths.is_some();
        crate::dialogs::main_action(cx, known, RenameTag::save);
        let finding = (!known).then(|| t!("Finding what has “{tag}”…", tag = isolate(self.tag.clone())));
        col()
            .id("rename-tag")
            .role(Role::Group)
            .aria_label(title)
            .test_support()
            .gap(space(3.))
            .text_size(theme::size::SM)
            // The dialog layer is outside the workspace's tree, so the start-aligned text is set here too.
            .text_start()
            .pt(space(1.))
            .child(Input::new(&self.input).aria_label(t!("New name")))
            .children(self.said.clone().map(|said| {
                div()
                    .id("rename-tag-said")
                    .role(Role::Alert)
                    .aria_label(said.clone())
                    .test_support()
                    .text_size(theme::size::XS)
                    .text_color(t.destructive)
                    .child(said)
            }))
            .children(finding.map(|finding| {
                div()
                    .id("rename-tag-finding")
                    .role(Role::Status)
                    .aria_label(finding.clone())
                    .test_support()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(finding)
            }))
            .child(
                row_start()
                    .justify_end()
                    .gap(space(2.))
                    .child(
                        Button::new("rename-tag-cancel")
                            .ghost()
                            .label(t!("Cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("rename-tag-ok")
                            .primary()
                            .label(t!("Rename"))
                            .disabled(!known)
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
    }
}

/// Opens the rename dialog for `tag`; it waits for the items (`RenameTag::found`) to act.
pub(super) fn open_rename_tag(tag: String, window: &mut Window, cx: &mut App) -> Entity<RenameTag> {
    let title = t!("Rename the tag “{tag}”", tag = isolate(tag.clone()));
    let view = cx.new(|cx| RenameTag::new(tag, window, cx));
    let input = view.read(cx).input.clone();
    crate::dialogs::show(window, cx, title, px(420.), view.clone());
    input.update(cx, |input, cx| input.focus(window, cx));
    view
}

/// *Take off every file…*: asks, with the number, before taking the tag off the items that have it (`None` while
/// they are being found); one change, one Undo step.
pub(super) struct TakeOffTag {
    tag: String,
    paths: Option<Vec<String>>,
}

impl TakeOffTag {
    /// The items that have the tag are known: the number can be said and the button acts.
    pub(super) fn found(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        self.paths = Some(paths);
        cx.notify();
    }

    fn take_off(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        window.close_dialog(cx);
        tags::set_tags(window, cx, paths, Vec::new(), vec![self.tag.clone()]);
    }
}

impl Render for TakeOffTag {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = isolate(self.tag.clone());
        let title = t!("Take off “{tag}”", tag = shown);
        let message = match &self.paths {
            Some(paths) => t!("Take “{tag}” off {n}?", tag = shown, n = plural(paths.len(), "item")),
            None => t!("Finding what has “{tag}”…", tag = shown),
        };
        let known = self.paths.is_some();
        crate::dialogs::main_action(cx, known, TakeOffTag::take_off);
        col()
            .id("take-off-tag")
            .role(Role::Group)
            .aria_label(title)
            .aria_description(message.clone())
            .test_support()
            .gap(space(3.))
            .text_size(theme::size::SM)
            // The dialog layer is outside the workspace's tree, so the start-aligned text is set here too.
            .text_start()
            .child(
                div()
                    .id("take-off-tag-said")
                    .role(Role::Status)
                    .aria_label(message.clone())
                    .test_support()
                    .child(message),
            )
            .child(
                row_start()
                    .justify_end()
                    .gap(space(2.))
                    .child(
                        Button::new("take-off-tag-cancel")
                            .ghost()
                            .label(t!("Cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("take-off-tag-ok")
                            .primary()
                            .label(t!("Take off"))
                            .disabled(!known)
                            .on_click(cx.listener(|this, _, window, cx| this.take_off(window, cx))),
                    ),
            )
    }
}

/// Opens the take-off question for `tag`; it waits for the items (`TakeOffTag::found`) to say the number.
pub(super) fn open_take_off_tag(tag: String, window: &mut Window, cx: &mut App) -> Entity<TakeOffTag> {
    let title = t!("Take off “{tag}”", tag = isolate(tag.clone()));
    let view = cx.new(|_| TakeOffTag { tag, paths: None });
    crate::dialogs::show(window, cx, title, px(440.), view.clone());
    view
}
