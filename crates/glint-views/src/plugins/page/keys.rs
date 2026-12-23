//! The keys that press a button of a page, which its plugin gives it: Ctrl+Z for its own "Undo", say.
//!
//! They are bindings of the page's own key context, which is inside that of the window: there the same keys can do something
//! else, and with the keyboard on a page that has them they do what the page has them for.

use super::PluginPage;
use crate::kit::prelude::*;
use glint_model::plugins::page::Keys;
use gpui_kit::KeyBindingContextPredicate;
use std::collections::HashSet;
use std::rc::Rc;

/// The page's key context.
pub(super) const CONTEXT: &str = "PluginPage";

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
    let Ok(on_page) = KeyBindingContextPredicate::parse(CONTEXT) else {
        return;
    };
    let on_page = Rc::new(on_page);
    for keys in keys {
        let stroke = stroke_of(keys);
        if !cx.default_global::<Bound>().0.insert(stroke.clone()) {
            continue;
        }
        let presses = Box::new(PressKeys(keys.clone()));
        // Whatever a plugin writes: what can't be read as keys never presses anything.
        if let Ok(binding) = KeyBinding::load(&stroke, presses, Some(on_page.clone()), false, None, cx) {
            cx.bind_keys([binding]);
        }
    }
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
            .on_action(cx.listener(|page, PressKeys(keys): &PressKeys, window, cx| {
                // What the page itself has open goes first.
                if keys.key == "escape" && page.escape(window, cx) {
                    return;
                }
                let button = page.each_button().find(|button| button.keys.as_ref() == Some(keys));
                match button.cloned() {
                    // One that can't be pressed now has them still: they are not to do something else then.
                    Some(button) if page.is_off(&button) => {}
                    Some(button) => page.press_button(&button, window, cx),
                    None => cx.propagate(),
                }
            }))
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
