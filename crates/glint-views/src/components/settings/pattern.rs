//! An add-a-pattern box with removable chips, for the folders and patterns searches skip, for the quick renames and
//! folders, and for the types of files that have Windows' icons. It edits one of those lists in the settings and keeps only
//! the text being typed.

use super::widgets::{self, chip};
use crate::kit::prelude::*;
use crate::{state, t, theme};
use glint_model::store::{Settings, WindowsIcons};

/// Which list of the settings an editor edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// Folders and patterns name searches skip (`findExclusions`).
    FindExclusions,
    /// Glob patterns text searches skip (`exclusions`).
    TextExclusions,
    /// The patterns of the item menu's "Rename as" (`quickRenames`).
    QuickRenames,
    /// The names New's quick folders get (`quickFolders`).
    QuickFolders,
    /// The types of files that have Windows' icons (`windowsIconTypes`).
    IconTypes,
}

impl Which {
    fn list(self, settings: &Settings) -> &Vec<String> {
        match self {
            Which::FindExclusions => &settings.find_exclusions,
            Which::TextExclusions => &settings.exclusions,
            Which::QuickRenames => &settings.quick_renames,
            Which::QuickFolders => &settings.quick_folders,
            Which::IconTypes => &settings.windows_icons.types,
        }
    }

    fn list_mut(self, settings: &mut Settings) -> &mut Vec<String> {
        match self {
            Which::FindExclusions => &mut settings.find_exclusions,
            Which::TextExclusions => &mut settings.exclusions,
            Which::QuickRenames => &mut settings.quick_renames,
            Which::QuickFolders => &mut settings.quick_folders,
            Which::IconTypes => &mut settings.windows_icons.types,
        }
    }

    /// What of the list is `typed`: one pattern, or as many types as are written there.
    fn written(self, typed: &str) -> Vec<String> {
        match self {
            Which::FindExclusions | Which::TextExclusions | Which::QuickRenames | Which::QuickFolders => {
                vec![typed.to_owned()]
            }
            Which::IconTypes => WindowsIcons::written(typed).collect(),
        }
    }

    fn slot(self) -> &'static str {
        match self {
            Which::FindExclusions => "find-exclusions",
            Which::TextExclusions => "exclusions",
            Which::QuickRenames => "quick-renames",
            Which::QuickFolders => "quick-folders",
            Which::IconTypes => "icon-types",
        }
    }

    /// What the text box is called.
    fn add_label(self) -> SharedString {
        match self {
            Which::FindExclusions => t!("Add a folder or pattern"),
            Which::TextExclusions => t!("Add a pattern"),
            Which::QuickRenames => t!("Add a quick rename"),
            Which::QuickFolders => t!("Add a quick folder"),
            Which::IconTypes => t!("Add types of files"),
        }
    }

    /// What the text box shows while it is empty.
    fn example(self) -> SharedString {
        match self {
            Which::FindExclusions => t!("Add a folder or pattern, e.g. node_modules or *.tmp"),
            Which::TextExclusions => t!("Add a pattern: folder, *.log, or file name"),
            // Not `t!`: it would read the braces as blanks to fill.
            Which::QuickRenames => "{now:yyyyMMdd}_{name}".into(),
            Which::QuickFolders => "{now:yyyy-MM-dd}".into(),
            Which::IconTypes => t!("Add types, e.g. docx, xlsx, zip"),
        }
    }

    /// What the list of chips is called.
    fn list_label(self) -> SharedString {
        match self {
            Which::FindExclusions => t!("Skipped by name searches"),
            Which::TextExclusions => t!("Skipped by text searches"),
            Which::QuickRenames => t!("Quick renames"),
            Which::QuickFolders => t!("Quick folders"),
            Which::IconTypes => t!("Types with Windows' icons"),
        }
    }

    /// What the list says when it's empty.
    fn empty(self) -> SharedString {
        match self {
            Which::FindExclusions | Which::TextExclusions => t!("Nothing is excluded."),
            Which::QuickRenames => t!("None: the item menu has no Rename as."),
            Which::QuickFolders => t!("None: New has no quick folders."),
            Which::IconTypes => t!("None: every type has Windows' icon."),
        }
    }

    /// What the cross on `name`'s chip is called.
    fn remove_label(self, name: &str) -> SharedString {
        match self {
            Which::FindExclusions | Which::TextExclusions => t!("Stop excluding {name}", name = name),
            Which::QuickRenames | Which::QuickFolders | Which::IconTypes => t!("Remove {name}", name = name),
        }
    }
}

/// The patterns a list holds with `pattern` (trimmed) added, or `None` when there's nothing new to add:
/// blank, or already there.
#[must_use]
pub fn with_pattern(list: &[String], pattern: &str) -> Option<Vec<String>> {
    let pattern = pattern.trim();
    if pattern.is_empty() || list.iter().any(|p| p == pattern) {
        return None;
    }
    let mut next = list.to_vec();
    next.push(pattern.to_string());
    Some(next)
}

/// The text box, the Add button and the chips of one list.
pub struct PatternEditor {
    which: Which,
    input: Entity<InputState>,
    /// What the chips scroll by, once they are taller than their room.
    chips: ScrollHandle,
    _on_input: Subscription,
}

impl PatternEditor {
    pub fn new(which: Which, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| text_box(move || which.example(), window, cx));
        let on_input = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.add(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        Self {
            which,
            input,
            chips: ScrollHandle::new(),
            _on_input: on_input,
        }
    }

    /// The text typed so far.
    pub fn typed(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// The text box, for a test to type into.
    #[cfg(test)]
    #[must_use]
    pub fn input(&self) -> &Entity<InputState> {
        &self.input
    }

    /// How far down the chips are scrolled.
    #[cfg(test)]
    #[must_use]
    pub fn chips_scrolled(&self) -> Pixels {
        -self.chips.offset().y
    }

    /// Adds what's typed, if it's new, and empties the box (`add`).
    pub fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.typed(cx);
        let which = self.which;
        for pattern in which.written(&typed) {
            if let Some(next) = with_pattern(which.list(state::settings(cx)), &pattern) {
                state::update(cx, |settings| *which.list_mut(settings) = next);
            }
        }
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
    }
}

impl Render for PatternEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let which = self.which;
        let slot = which.slot();
        let list = which.list(state::settings(cx)).clone();
        let can_add = !self.typed(cx).trim().is_empty();
        let mono = theme::mono_font(cx);
        let chips = row_start()
            .id(widgets::id(&["settings-chips", slot]))
            .role(Role::List)
            .aria_label(which.list_label())
            .test_support()
            .flex_wrap()
            .gap(space(1.5))
            .max_h(space(44.))
            .overflow_y_scroll()
            .track_scroll(&self.chips)
            .when(list.is_empty(), |this| {
                this.child(
                    div()
                        .id(widgets::id(&["settings-nothing", slot]))
                        .role(Role::Status)
                        .aria_label(which.empty())
                        .test_support()
                        .text_color(t.muted_foreground)
                        .child(which.empty()),
                )
            })
            .children(list.into_iter().enumerate().map(|(i, pattern)| {
                let remove_label = which.remove_label(&pattern);
                let removed = pattern.clone();
                chip(
                    &format!("{slot}-{i}"),
                    pattern.into(),
                    remove_label,
                    mono.clone(),
                    move |_, cx| {
                        let removed = removed.clone();
                        state::update(cx, |settings| which.list_mut(settings).retain(|p| *p != removed));
                    },
                    &t,
                )
            }));
        col()
            .gap(space(3.))
            .text_size(theme::size::SM)
            .child(
                row_start()
                    .gap(space(2.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.input).aria_label(which.add_label())),
                    )
                    .child(
                        widgets::button(&format!("{slot}-add"), t!("Add"), Some(IconName::Plus))
                            .disabled(!can_add)
                            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
                    ),
            )
            // The page behind the chips scrolls too, and a scrolling area leaves the wheel to those around it: a turn
            // over chips taller than their room moved the page as well.
            .child(div().relative().child(keeps_wheel(&self.chips)).child(chips))
    }
}
