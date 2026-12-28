//! Settings → Keyboard shortcuts: every command of Glint with its keys, and a person's own in their place.
//!
//! A press on a command's keys records the next ones pressed, which do nothing else meanwhile. They are the command's at
//! once, unless it can't have them or another command has them: that one is named, and loses them only when the person
//! says so. The rules are [`glint_model::shortcuts`]'s, and only what differs from Glint's own keys is saved.

use super::widgets;
use crate::components::keyed::{combination, is_about, key_label, key_text};
use crate::kit::label_and_value;
use crate::kit::prelude::*;
use crate::shortcuts::{self, COMMANDS, Command, Group};
use crate::{actions, i18n, state, t, theme};
use glint_model::keys::Keys;
use glint_model::shortcuts::{Assigned, MOST_KEYS, Refusal, Shortcuts};
use gpui_kit::canvas;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

/// How many rows are drawn while it isn't known yet where they stand: more than a tall window shows.
const AT_FIRST: usize = 32;

/// Why the keys pressed aren't the command's yet.
#[derive(Debug, PartialEq, Eq)]
enum Answer {
    /// It can't have them.
    Refused(Refusal),
    /// It has them.
    Has,
    /// These other commands have them.
    Taken(Vec<&'static str>),
}

/// Keys being recorded.
struct Recording {
    /// The command that they are for, by its name.
    command: &'static str,
    /// The keys that they take the place of. None: they come beside those that the command has.
    old: Option<Keys>,
    /// What was pressed last. A press with the Windows key has no keys to show.
    pressed: Option<(Option<Keys>, Answer)>,
    /// What is held down for the next press.
    held: Modifiers,
}

/// Where the rows of the commands were drawn last, from the top of all that scrolls. A row that can't be seen is an empty
/// box of its height, with its name for a screen reader: a frame has no time for more than a hundred rows with their
/// buttons.
#[derive(Clone, Default)]
struct Places(Rc<RefCell<HashMap<&'static str, Range<Pixels>>>>);

impl Places {
    /// The height of the row of `command`, if it isn't `in_sight`. None: it is, or nobody knows, and then the first ones are
    /// taken to be. It is the `at`th.
    fn out_of_sight(&self, command: &str, at: usize, in_sight: &Range<Pixels>) -> Option<Length> {
        match self.0.borrow().get(command) {
            Some(place) if place.end < in_sight.start || place.start > in_sight.end => {
                Some((place.end - place.start).into())
            }
            None if at >= AT_FIRST => Some(space(10.).into()),
            _ => None,
        }
    }

    /// Laid over the row of `command`, notes where it is drawn in what goes by `scroll`. An empty one that can be seen after
    /// all is drawn in the next frame of `view`.
    fn note(
        &self,
        command: &'static str,
        is_empty: bool,
        scroll: ScrollHandle,
        view: EntityId,
    ) -> impl IntoElement + use<> {
        let places = self.0.clone();
        canvas(
            move |row, window, _| {
                let seen = scroll.bounds();
                let top = seen.top() + scroll.offset().y;
                places.borrow_mut().insert(command, row.top() - top..row.bottom() - top);
                if is_empty && row.intersects(&seen) {
                    window.on_next_frame(move |_, cx| cx.notify(view));
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0()
    }
}

/// Settings → Keyboard shortcuts: a row a command, and the box that finds some of them.
pub(crate) struct ShortcutRows {
    /// The words that the rows shown are about.
    typed: Entity<InputState>,
    recording: Option<Recording>,
    /// The command whose keys were pressed or changed last, and which of them. Its row stays while the words do, though it
    /// may not be about them any longer.
    left: Option<(&'static str, Option<Keys>)>,
    /// The keyboard's place in the row of `left`: the keys being recorded, those that were, or the button that adds some.
    /// On the whole page while there is no such row. Nowhere, and Escape wouldn't close Settings.
    focus: FocusHandle,
    /// Hears each press before anything else does, while keys are recorded and until the key that ended it is let go.
    hears: Option<Subscription>,
    /// The key that is down: held, it comes again and again.
    down: Option<String>,
    /// The row of `left` just grew or shrank, and isn't drawn yet.
    is_changed: bool,
    /// The page's scroll, which brings that row into view.
    scroll: ScrollHandle,
    places: Places,
    _subscriptions: [Subscription; 3],
}

impl ShortcutRows {
    pub(super) fn new(scroll: ScrollHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let typed = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Find a shortcut")));
        let focus = cx.focus_handle();
        let subscriptions = [
            escape_clears(&typed, cx),
            cx.subscribe(&typed, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.left = None;
                    this.places = Places::default();
                    cx.notify();
                }
            }),
            // The keyboard went to something else, or to another window.
            cx.on_focus_out(&focus, window, |this, _, _, cx| this.let_go(cx)),
        ];
        Self {
            typed,
            recording: None,
            left: None,
            focus,
            hears: None,
            down: None,
            is_changed: false,
            scroll,
            places: Places::default(),
            _subscriptions: subscriptions,
        }
    }

    /// Has the next keys pressed be those of `command`, in the place of the `old` ones or beside all that it has.
    fn record(&mut self, command: &'static str, old: Option<Keys>, window: &mut Window, cx: &mut Context<Self>) {
        let (this, here) = (cx.weak_entity(), window.window_handle());
        self.hears = Some(cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() != here {
                return;
            }
            let heard = this.update(cx, |this, cx| this.hear(&event.keystroke, window, cx));
            if heard.unwrap_or_default() {
                cx.stop_propagation();
            }
        }));
        self.recording = Some(Recording {
            command,
            old: old.clone(),
            pressed: None,
            held: window.modifiers(),
        });
        self.go_to(command, old, window, cx);
    }

    /// Puts the keyboard on these `keys` of `command`, or on the button that adds some to it.
    fn go_to(&mut self, command: &'static str, keys: Option<Keys>, window: &mut Window, cx: &mut Context<Self>) {
        self.left = Some((command, keys));
        self.is_changed = true;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Takes a press, and says whether it is for nothing else.
    fn hear(&mut self, pressed: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.focus.is_focused(window) {
            self.let_go(cx);
            return false;
        }
        if self.down.as_ref() == Some(&pressed.key) {
            return true;
        }
        let Some(recording) = &self.recording else {
            self.let_go(cx);
            return false;
        };
        if pressed.is_modifier_key() {
            return true;
        }
        self.down = Some(pressed.key.clone());
        let is_offer = matches!(recording.pressed, Some((_, Answer::Taken(_))));
        match pressed.key.as_str() {
            "escape" if !pressed.modifiers.modified() => self.end(cx),
            "enter" if !pressed.modifiers.modified() && is_offer => self.accept(window, cx),
            _ => self.consider(pressed, window, cx),
        }
        true
    }

    /// Gives the command the keys of a press, or says why not.
    fn consider(&mut self, pressed: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        let Some(recording) = &mut self.recording else {
            return;
        };
        let (command, own) = (recording.command, shortcuts::own());
        let keys = shortcuts::pressed(pressed, cx);
        let answer = match &keys {
            None => Answer::Refused(Refusal::Windows),
            Some(keys) if recording.old.as_ref().is_some_and(|old| own.is_one(old, keys)) => return self.end(cx),
            Some(keys) if keys_of(command).iter().any(|had| own.is_one(had, keys)) => Answer::Has,
            Some(keys) => match own.refusal(command, keys) {
                Some(refusal) => Answer::Refused(refusal),
                None => Answer::Taken(own.owners(&state::settings(cx).shortcuts, command, keys)),
            },
        };
        let is_free = matches!(&answer, Answer::Taken(owners) if owners.is_empty());
        recording.pressed = Some((keys, answer));
        self.is_changed = true;
        cx.notify();
        if is_free {
            self.accept(window, cx);
        }
    }

    /// Gives the command the keys pressed last. No other has them then.
    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let recording = self.recording.take();
        self.end(cx);
        if let Some(Recording {
            command,
            old,
            pressed: Some((Some(keys), _)),
            ..
        }) = recording
        {
            state::update(cx, |settings| {
                shortcuts::own().give(&mut settings.shortcuts, command, &keys, old.as_ref());
            });
            self.go_to(command, Some(keys), window, cx);
        }
    }

    /// Takes `keys` from `command`. The keyboard goes to those that are in their place then.
    fn take(&mut self, command: &'static str, keys: &Keys, window: &mut Window, cx: &mut Context<Self>) {
        self.end(cx);
        let at = keys_of(command).iter().position(|had| had == keys).unwrap_or_default();
        state::update(cx, |settings| {
            shortcuts::own().take(&mut settings.shortcuts, command, keys);
        });
        let left = keys_of(command);
        let next = left.get(at).or_else(|| left.last());
        self.go_to(command, next.cloned(), window, cx);
    }

    /// Gives `command` Glint's own keys again.
    fn put_back(&mut self, command: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.end(cx);
        state::update(cx, |settings| {
            shortcuts::own().put_back(&mut settings.shortcuts, command);
        });
        self.go_to(command, keys_of(command).first().cloned(), window, cx);
    }

    /// Gives every command Glint's own keys again. What was changed comes back with Undo, under what is changed until then.
    fn reset_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end(cx);
        self.left = None;
        super::change_with_undo(
            "settings-undo-shortcuts",
            t!("Every command has Glint's keys again"),
            |settings| &mut settings.shortcuts,
            Shortcuts::default(),
            |_, before, now| {
                let mut all = before.clone();
                all.lay_over(now);
                all
            },
            window,
            cx,
        );
        window.focus(&self.focus, cx);
    }

    /// Records no longer. The press that ended it is heard until its key is let go: it would press or close something.
    fn end(&mut self, cx: &mut Context<Self>) {
        self.recording = None;
        if self.down.is_none() {
            self.hears = None;
        }
        cx.notify();
    }

    /// The key that was down is up.
    fn key_up(&mut self) {
        self.down = None;
        if self.recording.is_none() {
            self.hears = None;
        }
    }

    /// Records no longer, and hears nothing more: the keyboard is elsewhere, or another key is pressed.
    fn let_go(&mut self, cx: &mut Context<Self>) {
        self.down = None;
        self.end(cx);
    }
}

/// The keys that the command called `command` has now.
fn keys_of(command: &str) -> Vec<Keys> {
    let assigned = shortcuts::assigned();
    let assigned = assigned.iter().find(|assigned| assigned.command == command);
    assigned.map(|assigned| assigned.keys.clone()).unwrap_or_default()
}

/// What `command` does. One that gives a label says which, and is None when there is no such label.
fn does(command: &Command, cx: &App) -> Option<SharedString> {
    let action = (command.action)();
    match action.as_any().downcast_ref::<actions::LabelSelection>() {
        Some(label) => {
            let label = state::settings(cx).labels.get(label.index)?;
            Some(t!("Label: {name}", name = label.name.clone()))
        }
        None => Some(command.label()),
    }
}

/// The commands called `names`, as a sentence has them: “New tab” and “Close tab”.
fn quoted(names: &[&'static str], cx: &App) -> String {
    let commands = COMMANDS.iter().filter(|command| names.contains(&command.name()));
    let commands = commands.map(|command| does(command, cx).unwrap_or_else(|| command.label()));
    i18n::list(&commands.map(|does| i18n::quoted(&does)).collect::<Vec<_>>())
}

/// Why a command can't have some keys.
fn why(refusal: Refusal) -> SharedString {
    match refusal {
        // For translators: said about a letter, a digit or a sign that a person pressed for a command. Pressed in a folder,
        // they go to the file whose name starts with them.
        Refusal::Typed => t!("Letters, digits and signs find a file by its name. Hold Ctrl or Alt with them."),
        // For translators: said about an arrow key, Home, End, Page Up or Page Down that a person pressed for a command.
        Refusal::Moves => t!("These keys move through the files. Hold Alt with them."),
        Refusal::Glints => t!("Glint has these keys for moving around with the keyboard."),
        Refusal::Windows => t!("Windows has these keys for itself."),
        // For translators: said about keys such as Ctrl+C that a person pressed for a command of a part of the window that
        // has a text box. "There" is that part.
        Refusal::Edits => t!("These keys edit text there."),
    }
}

/// The names of the keys that are `held`: "Ctrl+Shift".
fn held(held: Modifiers) -> String {
    let all = [(held.control, "Ctrl"), (held.alt, "Alt"), (held.shift, "Shift")];
    let names: Vec<&str> = all
        .into_iter()
        .filter_map(|(is_held, name)| is_held.then_some(name))
        .collect();
    names.join("+")
}

/// The place among `all` keys of a command of those that the keyboard is `on`. None: it is on the button that adds some,
/// which a command with the most that there can be doesn't have.
fn place(all: &[Keys], on: Option<&Keys>) -> Option<usize> {
    let at = on.and_then(|on| all.iter().position(|keys| keys == on));
    at.or_else(|| all.len().checked_sub(1).filter(|_| all.len() >= MOST_KEYS))
}

/// How a row's keys are written, for the words that find it: "Alt+←" and "Alt+Left", "Del" and "Delete".
fn written(keys: &[Keys]) -> Vec<String> {
    let ways = |keys: &Keys| [key_label(keys), key_text(keys), keys.to_string()];
    keys.iter().flat_map(ways).collect()
}

/// A line of the page: what a command does at the start, and what it has at the end.
fn line(does: SharedString, has: Vec<AnyElement>) -> Div {
    row_start()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_x(space(6.))
        .gap_y(space(1.))
        .min_h(space(10.))
        .px(space(4.))
        .py(space(1.))
        .child(div().flex_1().min_w(space(48.)).text_start().child(does))
        .child(
            row_start()
                .flex_none()
                .max_w_full()
                .flex_wrap()
                .pack_end()
                .gap(space(0.5))
                .children(has),
        )
}

impl ShortcutRows {
    /// The row of the command that `does` this and has `assigned`.
    fn row(
        &self,
        does: &SharedString,
        assigned: &Assigned,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let command = assigned.command;
        let recording = self.recording.as_ref().filter(|recording| recording.command == command);
        let is_left = self.left.as_ref().filter(|(left, _)| *left == command);
        // While keys are recorded, their box has the keyboard.
        let on = is_left.filter(|_| recording.is_none());
        let on = on.map(|(_, keys)| place(&assigned.keys, keys.as_ref()));
        let old = recording.and_then(|recording| recording.old.as_ref());
        let mut has: Vec<AnyElement> = Vec::new();
        for (at, keys) in assigned.keys.iter().enumerate() {
            has.push(match recording.filter(|_| old == Some(keys)) {
                Some(recording) => self.recorder(recording, does, t, cx).into_any_element(),
                None => self
                    .chip(command, does, (at, keys), on == Some(Some(at)), t, cx)
                    .into_any_element(),
            });
        }
        if let Some(recording) = recording.filter(|_| old.is_none_or(|old| !assigned.keys.contains(old))) {
            has.push(self.recorder(recording, does, t, cx).into_any_element());
        }
        if assigned.is_changed {
            has.push(
                Self::reset(command, cx)
                    .disabled(recording.is_some())
                    .into_any_element(),
            );
        }
        if assigned.keys.len() < MOST_KEYS {
            let add = widgets::icon_button(
                &format!("shortcut-add-{command}"),
                IconName::Plus,
                t!("Add keys to “{name}”", name = does.clone()),
            );
            has.push(
                add.disabled(recording.is_some())
                    .when(on == Some(None), |add| add.track_focus(&self.focus))
                    .on_click(cx.listener(move |this, _, window, cx| this.record(command, None, window, cx)))
                    .into_any_element(),
            );
        }
        col()
            .id(widgets::id(&["settings-shortcutrow", command]))
            .role(Role::Group)
            .aria_label(does.clone())
            .test_support()
            .relative()
            .when(recording.is_some(), |row| {
                // As the press ends, not as it starts: what it is on stays where it is until then.
                row.bg(t.primary.opacity(0.06))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.end(cx)))
            })
            .when(is_left.is_some() && self.is_changed, |row| {
                row.child(bring_into_view(self.scroll.clone(), cx.entity_id()))
            })
            .child(self.places.note(command, false, self.scroll.clone(), cx.entity_id()))
            .child(line(does.clone(), has))
            .children(recording.map(|recording| Self::answer(recording, t, cx)))
    }

    /// A box as high as the row of the command that `does` this and has `assigned`, which can't be seen.
    fn empty_row(
        &self,
        does: &str,
        assigned: &Assigned,
        height: Length,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let keys: Vec<String> = assigned.keys.iter().map(key_text).collect();
        div()
            .id(widgets::id(&["settings-shortcutrow", assigned.command]))
            .role(Role::Group)
            .aria_label(label_and_value(does, &i18n::list(&keys)))
            .test_support()
            .relative()
            .h(height)
            .child(
                self.places
                    .note(assigned.command, true, self.scroll.clone(), cx.entity_id()),
            )
    }

    /// Keys that `command` has, and their place among them: a press records others.
    fn chip(
        &self,
        command: &'static str,
        does: &str,
        (at, keys): (usize, &Keys),
        has_focus: bool,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (old, taken) = (keys.clone(), keys.clone());
        let chip = Button::new(widgets::id(&["settings-shortcut", command, &at.to_string()]))
            .ghost()
            .small()
            .compact()
            .accessibility_label(label_and_value(does, &key_text(keys)))
            // For translators: about the keys of a command, in Settings. Delete is the key.
            .tooltip(t!("Press to change, Delete to remove"))
            .when(has_focus, |chip| chip.track_focus(&self.focus))
            .child(combination(&key_label(keys), t))
            .on_click(cx.listener(move |this, _, window, cx| this.record(command, Some(old.clone()), window, cx)));
        div()
            .flex_none()
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                let is_alone = !event.keystroke.modifiers.modified() && !event.is_held;
                if is_alone && matches!(event.keystroke.key.as_str(), "delete" | "backspace") {
                    cx.stop_propagation();
                    this.take(command, &taken, window, cx);
                }
            }))
            .child(chip)
    }

    /// The button that gives `command` Glint's own keys again.
    fn reset(command: &'static str, cx: &mut Context<Self>) -> Button {
        let own: Vec<String> = shortcuts::own().own_keys(command).iter().map(key_text).collect();
        let name = if own.is_empty() {
            // For translators: beside a command whose keys a person changed. Glint gives it none.
            t!("Reset to no keys")
        } else {
            t!("Reset to {keys}", keys = i18n::list(&own))
        };
        widgets::icon_button(&format!("shortcut-reset-{command}"), IconName::RotateCcw, name)
            .on_click(cx.listener(move |this, _, window, cx| this.put_back(command, window, cx)))
    }

    /// The box in the place of the keys being recorded: what is held for them, or what was pressed last.
    fn recorder(
        &self,
        recording: &Recording,
        does: &str,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let words = t!("Press the new keys");
        let shown = match &recording.pressed {
            Some((Some(keys), _)) => key_label(keys),
            _ => held(recording.held),
        };
        row()
            .id("settings-shortcut-recorder")
            .role(Role::Group)
            .aria_label(label_and_value(does, &words))
            .aria_description(t!("Esc cancels"))
            .test_support()
            .track_focus(&self.focus)
            .on_modifiers_changed(cx.listener(|this, event: &ModifiersChangedEvent, _, cx| {
                if let Some(recording) = &mut this.recording {
                    recording.held = event.modifiers;
                    cx.notify();
                }
            }))
            .flex_none()
            .justify_center()
            .h(space(7.))
            .min_w(space(36.))
            .px(space(2.))
            .rounded(theme::size::RADIUS_SM)
            .border_1()
            .border_color(t.primary)
            .bg(t.background)
            .child(if shown.is_empty() {
                div()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(words)
            } else {
                combination(&shown, t)
            })
    }

    /// The line under the row whose keys are recorded: why they aren't the command's yet, and what can be done.
    fn answer(recording: &Recording, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (role, color, words) = match &recording.pressed {
            None => (Role::Status, t.muted_foreground, t!("Esc cancels")),
            Some((_, Answer::Refused(refusal))) => (Role::Alert, t.destructive, why(*refusal)),
            Some((_, Answer::Has)) => (Role::Alert, t.muted_foreground, t!("It has these keys already")),
            Some((keys, Answer::Taken(owners))) => {
                let keys = keys.as_ref().map(Keys::to_string).unwrap_or_default();
                // For translators: {keys} are keys that a person pressed for a command, such as Ctrl+T, and {commands} what
                // they run now, such as “New tab”. A button beside it says "Use it here". Enter is the key.
                let words = t!(
                    "{keys} runs {commands} now. Press Enter to use it here.",
                    keys = keys,
                    commands = quoted(owners, cx)
                );
                (Role::Alert, t.foreground, words)
            }
        };
        let is_offer = matches!(recording.pressed, Some((_, Answer::Taken(_))));
        let use_here = is_offer.then(|| {
            // For translators: a button: take the keys from the command that has them, for the one that they were pressed
            // for.
            widgets::primary_button("shortcut-use", t!("Use it here"), None)
                .on_click(cx.listener(|this, _, window, cx| this.accept(window, cx)))
        });
        let remove = recording.old.clone().map(|keys| {
            let command = recording.command;
            widgets::quiet_button("shortcut-remove", t!("Remove"))
                .on_click(cx.listener(move |this, _, window, cx| this.take(command, &keys, window, cx)))
        });
        let cancel =
            widgets::quiet_button("shortcut-cancel", t!("Cancel")).on_click(cx.listener(|this, _, _, cx| this.end(cx)));
        row_start()
            .flex_wrap()
            .items_center()
            .gap(space(1.5))
            .px(space(4.))
            .pb(space(2.))
            .child(
                div()
                    .id("settings-shortcut-answer")
                    .tells(role, words.clone())
                    .test_support()
                    .flex_1()
                    .min_w(space(48.))
                    .text_size(theme::size::XS)
                    .text_start()
                    .text_color(color)
                    .child(words),
            )
            .children(use_here)
            .children(remove)
            .child(cancel)
    }

    /// Quick search's keys, which are Windows' to give and have a page of their own.
    fn quick_search(words: &[String], t: &theme::Tokens, cx: &App) -> Option<AnyElement> {
        let keys = state::settings(cx).quick_shortcut.clone();
        let (does, off) = (t!("Quick search, from any app"), t!("Off"));
        if !is_about(words, &does, "Quick search, from any app", keys.as_slice()) {
            return None;
        }
        let change = widgets::quiet_button("shortcut-quick-search", t!("Change…")).on_click(|_, window, cx| {
            super::open_at(window, cx, Some("settings-quick-search"));
        });
        let label = label_and_value(&does, keys.as_deref().unwrap_or(&off));
        let shown = match &keys {
            Some(keys) => combination(keys, t),
            None => div().text_color(t.muted_foreground).child(off),
        };
        let row = div()
            .id("settings-shortcutrow-quick-search")
            .role(Role::Group)
            .aria_label(label)
            .test_support()
            .child(line(does, vec![shown.into_any_element(), change.into_any_element()]));
        Some(row.into_any_element())
    }

    /// The top of the page: the box that finds a command, and what can be done about all of them.
    fn head(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let reset = (!state::settings(cx).shortcuts.is_empty()).then(|| {
            widgets::quiet_button("shortcuts-reset", t!("Reset all"))
                .on_click(cx.listener(|this, _, window, cx| this.reset_all(window, cx)))
        });
        let find = Input::new(&self.typed)
            .prefix(icon(IconName::Search).size_4().text_color(t.muted_foreground))
            .cleanable(true)
            .aria_label(t!("Find a shortcut"));
        widgets::with_mark(col().relative(), &t!("Keyboard shortcuts"), t)
            .gap(space(1.5))
            .child(
                row_start()
                    .justify_between()
                    .gap(space(3.))
                    .child(div().w(space(72.)).min_w_0().child(find))
                    .children(reset),
            )
            .child(
                div()
                    .text_size(theme::size::XS)
                    .text_start()
                    .text_color(t.muted_foreground)
                    .child(t!("Press a command's keys to change them")),
            )
    }
}

impl Render for ShortcutRows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let typed = self.typed.read(cx).value();
        let words: Vec<String> = typed.split_whitespace().map(str::to_lowercase).collect();
        let left = self.left.as_ref().map(|(command, _)| *command);
        let assigned = shortcuts::assigned();
        // Half as much again over and under what is seen: Tab goes on to what is there.
        let (top, height) = (-self.scroll.offset().y, self.scroll.bounds().size.height);
        let in_sight = top - height / 2.0..top + height * 1.5;
        let (mut is_left_shown, mut count) = (false, 0);
        let mut groups: Vec<AnyElement> = Vec::new();
        for group in Group::ALL {
            let mut rows: Vec<AnyElement> = Vec::new();
            for (command, assigned) in COMMANDS.iter().zip(assigned.iter()) {
                let Some(does) = Some(command)
                    .filter(|command| command.group == group)
                    .and_then(|command| does(command, cx))
                else {
                    continue;
                };
                let is_left = left == Some(assigned.command);
                let is_found = || is_about(&words, &does, &command.in_english(), &written(&assigned.keys));
                if !is_left && !words.is_empty() && !is_found() {
                    continue;
                }
                is_left_shown |= is_left;
                let out_of_sight = self.places.out_of_sight(assigned.command, count, &in_sight);
                count += 1;
                rows.push(match out_of_sight.filter(|_| !is_left) {
                    Some(height) => self.empty_row(&does, assigned, height, cx).into_any_element(),
                    None => self.row(&does, assigned, &t, cx).into_any_element(),
                });
            }
            if group == Group::Search {
                rows.extend(Self::quick_search(&words, &t, cx));
            }
            if !rows.is_empty() {
                let slot = format!("shortcuts-{group:?}").to_lowercase();
                groups.push(widgets::section(&slot, group.name(), None, rows, &t));
            }
        }
        self.is_changed = false;
        let nothing = groups.is_empty().then(|| {
            let words = t!("No shortcut has “{words}” in it", words = typed.trim());
            div()
                .id("settings-shortcuts-none")
                .tells(Role::Status, words.clone())
                .test_support()
                .py(space(10.))
                .text_center()
                .text_color(t.muted_foreground)
                .child(words)
        });
        col()
            .id("settings-shortcuts")
            .role(Role::Group)
            .aria_label(t!("Keyboard shortcuts"))
            .test_support()
            .w_full()
            .gap(space(6.))
            .when(!is_left_shown, |page| page.track_focus(&self.focus))
            .capture_key_up(cx.listener(|this, _: &KeyUpEvent, _, _| this.key_up()))
            .child(self.head(&t, cx))
            .children(groups)
            .children(nothing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyboard_is_on_the_keys_it_was_on_or_on_the_button_that_adds_some() {
        let keys = |strokes: &[&str]| strokes.iter().map(|stroke| Keys::of_stroke(stroke)).collect::<Vec<_>>();
        let two = keys(&["alt-left", "alt-a"]);
        assert_eq!(place(&two, Some(&two[1])), Some(1));
        assert_eq!(place(&two, Some(&Keys::of_stroke("f9"))), None);
        assert_eq!((place(&two, None), place(&[], None)), (None, None));
        let full = keys(&["f1", "f2", "f3", "f4", "f5", "f6"]);
        assert_eq!(full.len(), MOST_KEYS);
        assert_eq!(place(&full, None), Some(5));
    }

    #[test]
    fn what_is_held_is_said_in_the_order_of_a_menu() {
        assert_eq!(held(Modifiers::default()), "");
        let all = Modifiers {
            shift: true,
            alt: true,
            control: true,
            ..Modifiers::default()
        };
        assert_eq!(held(all), "Ctrl+Alt+Shift");
        assert_eq!(held(Modifiers { alt: false, ..all }), "Ctrl+Shift");
    }

    #[test]
    fn keys_are_found_under_every_name_they_go_by() {
        let left = written(&[Keys::of_stroke("alt-left"), Keys::of_stroke("delete")]);
        for words in [["alt+←"], ["alt+left"], ["del"], ["delete"], ["left"]] {
            assert!(
                is_about(&words.map(str::to_owned), "Zurück", "Back", &left),
                "{words:?}"
            );
        }
        assert!(!is_about(&["ctrl".to_owned()], "Zurück", "Back", &left));
    }
}
