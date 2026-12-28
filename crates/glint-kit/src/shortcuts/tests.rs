use super::*;
use crate::actions;
use crate::kit::prelude::*;
use crate::testing;
use gpui_kit::private::serde_json;
use gpui_kit::{KeyContext, TestAppContext, actions as make_actions};
use std::collections::HashSet;

make_actions!(glint_shortcuts_tests, [OfABox, BoundLater]);

fn chosen(json: &str) -> Shortcuts {
    serde_json::from_str(json).expect("shortcuts")
}

fn stroke(keys: &'static str) -> Keystroke {
    Keystroke::parse(keys).expect("a keystroke written in the tests")
}

/// What `keys` run in the last of `contexts`, which are inside each other: the first action, and each after it when those
/// before don't take the keys.
fn all_in(contexts: &[&str], keys: &'static str, cx: &App) -> Vec<&'static str> {
    let contexts: Vec<KeyContext> = contexts
        .iter()
        .map(|context| KeyContext::parse(context).expect("a context"))
        .collect();
    let keymap = cx.key_bindings();
    let (found, _) = keymap.borrow().bindings_for_input(&[stroke(keys)], &contexts);
    found.iter().map(|binding| binding.action().name()).collect()
}

/// The first of them ([`all_in`]).
fn runs_in(contexts: &[&str], keys: &'static str, cx: &App) -> Option<&'static str> {
    all_in(contexts, keys, cx).first().copied()
}

fn written(keys: &[Keys]) -> Vec<String> {
    keys.iter().map(ToString::to_string).collect()
}

#[gpui_kit::test]
fn every_binding_is_a_keystroke_gpui_can_parse(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(|cx| {
        testing::init(cx);
        let (_, refused) = load(cx);
        assert!(refused.is_empty(), "{refused:?}");
        assert_eq!(rows().len(), BINDINGS.len());
    });
}

/// A new command belongs in the list too, or nobody can change its keys.
#[gpui_kit::test]
fn every_command_is_listed_once(cx: &mut TestAppContext) {
    let names: Vec<&str> = COMMANDS.iter().map(Command::name).collect();
    let listed: HashSet<&str> = names.iter().copied().collect();
    assert_eq!(listed.len(), names.len(), "{names:?}");
    // Glint's keys for moving around in Quick Look are always the same.
    let is_fixed = |name: &str| name.starts_with("QuickLook") && name != "QuickLook";
    for binding in BINDINGS {
        let name = name_of(&*(binding.action)()).expect("a name");
        assert!(listed.contains(name) != is_fixed(name), "{name}");
    }
    let several = [
        "GoToTab",
        "GoToPane",
        "MovePane",
        "LabelSelection",
        "OtherPaneFromFiles",
    ];
    cx.update(|cx| {
        for name in cx.all_action_names() {
            if let Some(name) = name.strip_prefix("glint::")
                && !several.contains(&name)
            {
                assert!(listed.contains(name) != is_fixed(name), "{name}");
            }
        }
    });
    for command in COMMANDS {
        assert!(!command.label().contains('{'), "{}", command.label());
        assert_eq!(command.label(), command.in_english());
        assert!(command_of(&*(command.action)()).is_some_and(|found| found.name() == command.name()));
    }
    let assigned: Vec<&str> = assigned().iter().map(|assigned| assigned.command).collect();
    assert_eq!(assigned, names);
}

#[gpui_kit::test]
fn a_changed_key_runs_its_command_at_once_and_the_old_one_does_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(|cx| {
        testing::init(cx);
        let window = ["Workspace"];
        assert_eq!(runs_in(&window, "alt-left", cx), Some("glint::Back"));
        assert_eq!(runs_in(&window, "alt-a", cx), None);
        set(
            cx,
            &chosen(r#"{"Back":["Alt+A"],"OpenThemes":["Ctrl+Alt+T"],"Up":["Alt+T"]}"#),
        );
        assert_eq!(runs_in(&window, "alt-left", cx), None);
        assert_eq!(runs_in(&window, "alt-a", cx), Some("glint::Back"));
        assert_eq!(runs_in(&window, "ctrl-alt-t", cx), Some("glint::OpenThemes"));
        // The files had Alt+T for the tags, and Ctrl+Backspace to go up.
        let files = ["Workspace", "FileList"];
        assert_eq!(runs_in(&files, "alt-t", cx), Some("glint::Up"));
        assert_eq!(runs_in(&files, "ctrl-backspace", cx), None);
        assert_eq!(runs_in(&files, "alt-n", cx), Some("glint::EditComment"));

        set(cx, &Shortcuts::default());
        assert_eq!(runs_in(&window, "alt-left", cx), Some("glint::Back"));
        assert_eq!(runs_in(&window, "alt-a", cx), None);
        assert_eq!(runs_in(&files, "alt-t", cx), Some("glint::EditTags"));
    });
}

#[gpui_kit::test]
fn what_is_bound_later_still_goes_before_changed_keys(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(|cx| {
        cx.bind_keys([KeyBinding::new("f5", OfABox, Some("Workspace"))]);
        testing::init(cx);
        cx.bind_keys([KeyBinding::new("alt-a", BoundLater, Some("Workspace"))]);
        let all = |cx: &App| cx.key_bindings().borrow().bindings().len();
        let before = all(cx);
        set(cx, &chosen(r#"{"Back":["Alt+A"]}"#));
        assert_eq!(all(cx), before, "one key for the other, and nothing twice");
        assert_eq!(runs_in(&["Workspace"], "alt-a", cx), Some(BoundLater.name()));
        assert_eq!(runs_in(&["Workspace"], "f5", cx), Some("glint::Refresh"));
    });
}

#[gpui_kit::test]
fn the_keys_to_show_are_those_that_work(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(|cx| {
        testing::init(cx);
        let shown = |action: &dyn Action| written(&keys_of(action));
        assert_eq!(shown(&actions::Up), ["Alt+Up", "Ctrl+Backspace"]);
        assert_eq!(shown(&actions::OtherPaneFromFiles), ["F6", "Tab"]);
        assert_eq!(shown(&actions::OpenItem), ["Enter"], "in the files and in Quick Look");
        assert_eq!(key_of(&actions::GoToTab { index: 2 }), Some(Keys::of_stroke("ctrl-3")));
        assert_eq!(key_of(&actions::OpenThemes), None);
        let everywhere = actions::ShowHistory { query: String::new() };
        let of_a_folder = actions::ShowHistory {
            query: r"C:\Work".to_owned(),
        };

        set(
            cx,
            &chosen(r#"{"Up":["Alt+W","F9"],"ShowHistory":["Alt+H"],"GoToTab3":[],"OtherPane":["Tab"]}"#),
        );
        assert_eq!(shown(&actions::Up), ["Alt+W", "F9"]);
        assert_eq!(shown(&everywhere), ["Alt+H"]);
        assert_eq!(shown(&of_a_folder), [""; 0], "the menu's, which no key runs");
        assert_eq!(key_of(&actions::GoToTab { index: 2 }), None);
        assert_eq!(shown(&actions::OtherPane), ["Tab"]);
        let tab = rows().iter().find(|row| row.command == "OtherPane").cloned();
        let tab = tab.expect("the other pane has a key");
        assert_eq!((tab.action)().name(), "glint::OtherPaneFromFiles", "Tab's own");
    });
}

#[gpui_kit::test]
fn a_view_beside_the_files_hears_the_keys_in_use(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(|cx| {
        testing::init(cx);
        assert!(runs(&stroke("backspace"), &actions::BackOrUp));
        assert!(runs(&stroke("alt-3"), &actions::LabelSelection { index: 2 }));
        assert!(runs(&stroke("f5"), &actions::Refresh));
        assert!(in_files(&stroke("alt-c")).is_none(), "the search box's");
        assert!(in_files(&stroke("win-e")).is_none() && in_files(&stroke("z")).is_none());
        set(cx, &chosen(r#"{"BackOrUp":["F9"],"Delete":["Alt+Delete"]}"#));
        assert!(runs(&stroke("f9"), &actions::BackOrUp));
        assert!(runs(&stroke("alt-delete"), &actions::Delete));
        assert!(in_files(&stroke("backspace")).is_none() && in_files(&stroke("delete")).is_none());
    });
}

/// The box is in the files, so that a key that nothing in it takes would run what the files have for it.
#[gpui_kit::test]
fn a_name_being_typed_keeps_its_keys(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(|cx| {
        testing::init(cx);
        cx.bind_keys([KeyBinding::new("delete", OfABox, Some("Input"))]);
        let name = ["Workspace", "FileList", "RenameBox", "Input"];
        // The box hands on some that it has taken, such as Enter.
        let is_off = |keys, cx: &App| all_in(&name, keys, cx).iter().all(|name| !name.starts_with("glint::"));
        let off = ["space", "enter", "shift-delete", "ctrl-shift-a", "f7", "ctrl-shift-z"];
        for keys in off {
            assert!(runs_in(&["Workspace", "FileList"], keys, cx).is_some(), "{keys}");
            assert!(is_off(keys, cx), "{keys}");
        }
        assert_eq!(runs_in(&name, "delete", cx), Some(OfABox.name()));
        assert!(is_off("delete", cx) && is_off("backspace", cx));
        assert_eq!(runs_in(&name, "f2", cx), Some("glint::Rename"), "another part of it");

        set(
            cx,
            &chosen(r#"{"Rename":["Enter"],"OpenItem":["Alt+O"],"QuickLook":["F9"],"Delete":["Ctrl+Backspace"]}"#),
        );
        assert!(is_off("enter", cx) && is_off("f9", cx) && is_off("ctrl-backspace", cx));
        assert_eq!(runs_in(&name, "alt-o", cx), Some("glint::OpenItem"));
        assert_eq!(runs_in(&["Workspace", "FileList"], "enter", cx), Some("glint::Rename"));
    });
}

#[gpui_kit::test]
fn the_keys_that_open_the_palette_close_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(|cx| {
        testing::init(cx);
        let palette = Some("glint::CommandPalette");
        for context in ["Palette", "Input"] {
            let inside = ["Palette", context];
            assert_eq!(runs_in(&inside, "ctrl-k", cx), palette);
            assert_eq!(runs_in(&inside, "ctrl-t", cx), None, "the window doesn't hear it");
        }
        set(cx, &chosen(r#"{"CommandPalette":["Alt+Q"]}"#));
        assert_eq!(runs_in(&["Palette", "Input"], "alt-q", cx), palette);
        assert_eq!(runs_in(&["Palette", "Input"], "ctrl-k", cx), None);
    });
}

/// A settings file can say what is so anyway.
#[gpui_kit::test]
fn glints_own_keys_given_again_change_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(|cx| {
        testing::init(cx);
        let said = |rows: &[Row]| -> HashSet<(String, &str, &str)> {
            let said = rows.iter().map(|row| {
                let action = (row.action)().name();
                (row.keys.to_string(), context_of(row.area), action)
            });
            said.collect()
        };
        let own = said(&rows());
        for command in COMMANDS {
            let keys = written(&super::own().own_keys(command.name()));
            let given = serde_json::json!({ command.name(): keys }).to_string();
            set(cx, &chosen(&given));
            assert_eq!(said(&rows()), own, "{given}");
        }
    });
}

#[gpui_kit::test]
fn a_press_is_read_as_the_keyboard_has_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(|cx| {
        testing::init(cx);
        let read = |keys| pressed(&stroke(keys), cx).map(|keys| keys.to_string());
        assert_eq!(read("ctrl-shift-z").as_deref(), Some("Ctrl+Shift+Z"));
        assert_eq!(read("alt-pageup").as_deref(), Some("Alt+PageUp"));
        assert_eq!(read("ctrl--").as_deref(), Some("Ctrl+-"));
        assert_eq!(read("win-e"), None, "Windows has it for itself");
    });
}

/// Counts how often it was told to go back.
struct Heard {
    focus: FocusHandle,
    times: usize,
}

impl Render for Heard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context("Workspace")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &actions::Back, _, _| this.times += 1))
    }
}

#[gpui_kit::test]
fn an_open_window_hears_a_changed_key(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let (mut visual, heard) = testing::open_window(cx, |window, cx| {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.new(|_| Heard { focus, times: 0 })
    });
    let mut press = |keys: &str| {
        visual.simulate_keystrokes(keys);
        visual.update(|_, cx| heard.read(cx).times)
    };
    assert_eq!((press("alt-left"), press("alt-a")), (1, 1));
    cx.update(|cx| set(cx, &chosen(r#"{"Back":["Alt+A"]}"#)));
    let mut press = |keys: &str| {
        visual.simulate_keystrokes(keys);
        visual.update(|_, cx| heard.read(cx).times)
    };
    assert_eq!((press("alt-left"), press("alt-a")), (1, 2));
}
