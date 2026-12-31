//! Quick Look in a window of its own.

use super::*;
use crate::components::preview::quick_look::window;

impl Env {
    /// Turns the setting on, and opens Quick Look on `on` among these text files.
    fn look_beside(&mut self, names: &[&'static str], on: &str) -> VisualTestContext {
        self.visual
            .update(|_, cx| crate::state::update(cx, |s| s.quick_look.own_window = true));
        self.look_in(names, on);
        assert!(!self.dialog_open(), "nothing is over the files");
        let (_, handle) = self.own_window().expect("it has a window");
        VisualTestContext::from_window(handle, &self.visual)
    }

    fn own_window(&mut self) -> Option<(Entity<QuickLook>, AnyWindowHandle)> {
        self.visual.update(|_, cx| window::current(cx))
    }

    /// The name of the item in that window.
    fn beside(&mut self) -> Option<String> {
        self.settle();
        let (look, _) = self.own_window()?;
        Some(look.read_with(&self.visual, |look, cx| look.entry(cx).name))
    }
}

#[gpui_kit::test]
fn it_opens_in_its_own_window_which_space_and_escape_close(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    for key in ["space", "escape"] {
        let mut own = env.look_beside(&["a.txt", "b.txt"], "a.txt");
        assert_eq!(env.beside().as_deref(), Some("a.txt"));
        testing::press(&mut own, key);
        assert_eq!(env.beside(), None, "{key}");
        assert!(!env.explorer.read_with(&env.visual, |e, _| e.quick_look()), "{key}");
        assert_eq!(env.visual.update(|_, cx| cx.windows().len()), 1, "{key}");
    }
}

#[gpui_kit::test]
fn the_arrows_in_its_window_go_through_the_list_which_keeps_up(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = setup(cx);
    let mut own = env.look_beside(&["a.txt", "b.txt", "c.txt"], "a.txt");
    for (key, name) in [("right", "b.txt"), ("down", "c.txt"), ("left", "b.txt")] {
        testing::press(&mut own, key);
        assert_eq!(env.beside().as_deref(), Some(name), "{key}");
        assert_eq!(env.picked(), [name], "{key}");
    }
    // It follows what is selected in the main window, too.
    env.select("a.txt");
    assert_eq!(env.beside().as_deref(), Some("a.txt"));
}

#[gpui_kit::test]
fn it_goes_with_the_main_window_and_comes_back_over_the_files_once_the_setting_is_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.look_beside(&["a.txt"], "a.txt");
    env.visual.update(|_, cx| quick_look::leave_with_main(cx));
    env.visual.run_until_parked();
    assert!(env.own_window().is_none());
    env.visual
        .update(|_, cx| crate::state::update(cx, |s| s.quick_look.own_window = false));
    env.look();
    assert!(env.dialog_open());
    assert!(env.own_window().is_none());
}
