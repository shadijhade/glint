//! The keys that press a button of a page, which its plugin gives it: Ctrl+Z for its own "Undo", say.
//!
//! They are bindings of the page's own key context, which is inside that of the window: there the same keys can do something
//! else, and with the keyboard on a page that has them they do what the page has them for.
//!
//! A text box has Ctrl+Z and Ctrl+Y for its typing. On a page with buttons for them, they take back what the person did
//! last: what they typed, or else what they pressed.

use super::PluginPage;
use crate::kit::prelude::*;
use glint_model::plugins::page::Keys;
use gpui_kit::KeyBindingContextPredicate;
use gpui_kit::base::actions::Cancel;
use gpui_kit::component::input::{AnyInputState, InputContextMenuCapabilities};
use std::collections::HashSet;
use std::rc::Rc;

/// The page's key context.
pub(super) const CONTEXT: &str = "PluginPage";

/// That of a text box on the page. A binding of it goes before the box's own.
const IN_A_BOX: &str = "PluginPage > Input";

/// Presses the button of the page that has these keys.
#[derive(Clone, Debug, PartialEq, gpui_kit::Action)]
#[action(namespace = glint_plugins, no_json)]
struct PressKeys(Keys);

/// The keys that are bound in this app.
#[derive(Default)]
struct Bound(HashSet<String>);

impl Global for Bound {}

/// Binds those of `keys` that no page has had before.
pub(super) fn bind<'a>(keys: impl Iterator<Item = &'a Keys>, cx: &mut App) {
    let [Ok(on_page), Ok(in_a_box)] = [CONTEXT, IN_A_BOX].map(KeyBindingContextPredicate::parse) else {
        return;
    };
    let (on_page, in_a_box) = (Rc::new(on_page), Rc::new(in_a_box));
    for keys in keys {
        let stroke = stroke_of(keys);
        if !cx.default_global::<Bound>().0.insert(stroke.clone()) {
            continue;
        }
        let of_a_box = OfABox::of(&stroke).map(|_| in_a_box.clone());
        for context in [Some(on_page.clone()), of_a_box].into_iter().flatten() {
            let presses = Box::new(PressKeys(keys.clone()));
            // Whatever a plugin writes: what can't be read as keys never presses anything.
            if let Ok(binding) = KeyBinding::load(&stroke, presses, Some(context), false, None, cx) {
                cx.bind_keys([binding]);
            }
        }
    }
}

/// What a text box does with keys that a button of the page can have as well.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OfABox {
    Undo,
    Redo,
}

impl OfABox {
    fn of(stroke: &str) -> Option<Self> {
        match stroke {
            "ctrl-z" => Some(Self::Undo),
            "ctrl-y" => Some(Self::Redo),
            _ => None,
        }
    }

    /// Whether `input` has some typing for this.
    fn is_there(self, input: &AnyInputState, cx: &App) -> bool {
        let can: InputContextMenuCapabilities = match input {
            AnyInputState::Input(input) => input.read(cx).context_menu_capabilities(),
            AnyInputState::Textarea(input) => input.read(cx).context_menu_capabilities(),
            AnyInputState::Editor(input) => input.read(cx).context_menu_capabilities(),
            AnyInputState::Otp(_) => return false,
        };
        match self {
            Self::Undo => can.can_undo(),
            Self::Redo => can.can_redo(),
        }
    }
}

/// A text box that had the keyboard when something was pressed, and what was in it then.
pub(super) struct Typed {
    input: AnyInputState,
    text: SharedString,
}

impl Typed {
    /// The one with the keyboard now.
    pub(super) fn now(window: &mut Window, cx: &mut App) -> Option<Self> {
        let input = window.focused_input(cx)?;
        let text = input.value(cx);
        Some(Self { input, text })
    }
}

/// Whether `keys` are Escape alone.
fn is_escape(keys: &Keys) -> bool {
    stroke_of(keys) == "escape"
}

/// `keys` as a binding is written.
fn stroke_of(keys: &Keys) -> String {
    let mut stroke = String::new();
    for (is_held, name) in [(keys.ctrl, "ctrl-"), (keys.alt, "alt-"), (keys.shift, "shift-")] {
        if is_held {
            stroke.push_str(name);
        }
    }
    stroke.push_str(&keys.key.to_lowercase());
    stroke
}

impl PluginPage {
    /// Has the keys of the page's buttons press them in `page`.
    pub(super) fn with_keys_of_buttons(page: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        page.key_context(CONTEXT)
            .on_action(cx.listener(|page, PressKeys(keys): &PressKeys, window, cx| page.takes(keys, window, cx)))
            // A table and a list of choices have Escape before the page has it, and let it go on where nothing is open in
            // them. Next comes the dialog that the page is in.
            .on_action(
                cx.listener(|page, _: &Cancel, window, cx| match page.escape_of_a_button() {
                    Some(escape) => page.takes(&escape, window, cx),
                    None => cx.propagate(),
                }),
            )
    }

    /// Escape, if a button of the page has it.
    fn escape_of_a_button(&self) -> Option<Keys> {
        self.each_button()
            .filter_map(|button| button.keys.clone())
            .find(is_escape)
    }

    /// Presses the button that has these `keys`. They go on to what is around the page where none has them.
    fn takes(&mut self, keys: &Keys, window: &mut Window, cx: &mut Context<Self>) {
        let button = self.each_button().find(|button| button.keys.as_ref() == Some(keys));
        let button = button.cloned();
        let can_press = button.as_ref().is_some_and(|button| !self.is_off(button));
        if self.has_menu() || self.is_for_a_box(keys, can_press, window, cx) {
            return cx.propagate();
        }
        match button {
            // What runs or is open goes first.
            Some(_) if is_escape(keys) && self.ends_something(window, cx) => {}
            Some(button) if can_press => self.press_button(&button, window, cx),
            // One that can't be pressed now has them still: they are not to do something else then.
            Some(_) => {}
            None => cx.propagate(),
        }
    }

    /// Whether the text box with the keyboard has `keys` for its typing: that is what the person did last, or there is no
    /// button that they `can_press` with them.
    fn is_for_a_box(&self, keys: &Keys, can_press: bool, window: &mut Window, cx: &mut App) -> bool {
        let Some(does) = OfABox::of(&stroke_of(keys)) else {
            return false;
        };
        let Some(now) = Typed::now(window, cx) else {
            return false;
        };
        let was_pressed_last = || {
            let before = self.typed.as_ref();
            before.is_some_and(|before| before.input == now.input && before.text == now.text)
        };
        does.is_there(&now.input, cx) && !(can_press && was_pressed_last())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::Keystroke;

    #[test]
    fn keys_are_bound_as_they_are_written() {
        let stroke = |keys: &str| stroke_of(&Keys::try_from(keys.to_owned()).expect("keys"));
        for (keys, written) in [("Ctrl+Z", "ctrl-z"), ("Ctrl+Shift+Z", "ctrl-shift-z"), ("F5", "f5")] {
            assert_eq!(stroke(keys), written, "{keys}");
            assert!(Keystroke::parse(written).is_ok(), "{written}");
        }
    }
}
