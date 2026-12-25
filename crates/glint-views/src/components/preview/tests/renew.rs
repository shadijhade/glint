//! A file that another program writes while it is previewed, and the line of a text that Ctrl+G goes to.

use super::*;
use crate::components::preview::text::TextPreview;

impl Env {
    /// Another program writes `text` to the file `name`, the only one in its folder.
    pub(in crate::components::preview) fn save(&mut self, name: &str, text: &str) {
        let written = self.explorer.read_with(&self.visual, |e, _| {
            let rows = e
                .active_tab()
                .map(|tab| tab.rows.iter().map(|row| row.modified).collect());
            rows.unwrap_or_else(Vec::new)
        });
        self.save_dated(name, text, written.first().map_or(1, |at| at + 60_000));
    }

    /// [`Env::save`], where the file has that date afterwards.
    fn save_dated(&mut self, name: &str, text: &str, at: i64) {
        self.fake.texts.borrow_mut().insert(self.path(name), Ok(read_of(text)));
        let entry = file(&self.folder, name, text.len() as u64, at);
        self.disk.folder(&self.folder, vec![entry]);
        self.explorer
            .update(&mut self.visual, |e, cx| e.reload(None, cx).detach());
        self.settle();
    }

    /// The text in `view`.
    fn text_in(&self, view: &Entity<EntryView>) -> Entity<TextPreview> {
        let body = view.read_with(&self.visual, |view, _| view.body_view());
        let probe = body.downcast::<TextProbe>().expect("a text is read");
        let text = probe.read_with(&self.visual, |probe, _| match probe.state() {
            Probed::Text(previewer) => previewer.view().downcast::<TextPreview>().ok(),
            _ => None,
        });
        text.expect("the text is shown")
    }

    /// What is selected in the text in `view`.
    pub(super) fn selected_in(&self, view: &Entity<EntryView>) -> String {
        let text = self.text_in(view);
        text.read_with(&self.visual, |text, cx| {
            text.editor().read(cx).selected_text().to_string()
        })
    }
}

/// `n` lines of text, the first one "line 1".
fn lines(n: usize) -> String {
    (1..=n)
        .flat_map(|n| ["line ".to_owned(), n.to_string(), "\n".to_owned()])
        .collect()
}

#[gpui_kit::test]
fn a_text_saved_while_it_is_previewed_stays_where_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_folder("saved", |_| Vec::new());
    env.save("a.txt", &lines(900));
    env.select("a.txt");
    let view = env.entry_view().expect("the file is previewed");
    let (text, path) = (env.text_in(&view), env.path("a.txt"));
    env.visual
        .update(|_, cx| super::super::spot(cx, super::super::FoundLine::whole(&path, 450)));
    env.settle();
    assert_eq!(env.selected_in(&view), "line 450");

    env.save("a.txt", &lines(900).replace("line 7\n", "line seven\n"));
    assert_eq!(env.entry_view().as_ref(), Some(&view), "it is the same view");
    assert_eq!(env.text_in(&view), text);
    let now = text.read_with(&env.visual, TextPreview::shown_text);
    assert!(now.contains("line seven"));
    assert_eq!(env.selected_in(&view), "line 450");
    // What is said of the file is said anew too.
    let (shown, listed) = (
        view.read_with(&env.visual, |view, _| view.entry().clone()),
        env.explorer.read_with(&env.visual, |e, _| {
            e.active_tab().and_then(|tab| tab.rows.iter().next().cloned())
        }),
    );
    let listed = listed.expect("the file is listed");
    assert_eq!((shown.modified, shown.size), (listed.modified, listed.size));
}

#[gpui_kit::test]
fn a_text_in_quick_look_stays_where_it_is_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_folder("saved", |_| Vec::new());
    env.save("a.txt", &lines(900));
    env.select("a.txt");
    env.look();
    let view = env.looked();
    let text = env.text_in(&view);
    env.press("ctrl-g");
    env.type_in("700");
    env.press("enter");
    env.save("a.txt", &lines(1000));
    let now = env.looked();
    assert_eq!((&now, env.text_in(&now)), (&view, text));
    assert_eq!(env.selected_in(&view), "line 700");
    // The pane under it read nothing meanwhile, and shows the file as it is once it is seen again.
    let pane = env.entry_view().expect("the pane keeps its preview");
    env.press("escape");
    env.settle();
    let pane = env.text_in(&pane);
    let now = pane.read_with(&env.visual, TextPreview::shown_text);
    assert_eq!(now, lines(1000));
}

// Bug: a photo in the Gallery has the date it was taken also after it was written anew, and its old preview stayed.
#[gpui_kit::test]
fn a_file_written_under_its_old_date_is_read_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_folder("saved", |_| Vec::new());
    env.save_dated("a.txt", "one", 1);
    env.select("a.txt");
    env.save_dated("a.txt", "one and two", 1);
    let view = env.entry_view().expect("the file is previewed");
    let text = env.text_in(&view);
    assert_eq!(text.read_with(&env.visual, TextPreview::shown_text), "one and two");
}

/// Each time it is written, what is in a file says what it is shown as.
#[gpui_kit::test]
fn a_file_that_holds_something_else_since_is_shown_as_that(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_folder("saved", |_| Vec::new());
    env.save("a.txt", "text");
    env.select("a.txt");
    let state = |env: &mut Env| {
        let probe = env.body_as::<TextProbe>().expect("a text is read");
        probe.read_with(&env.visual, |probe, _| match probe.state() {
            Probed::Text(_) => "text",
            Probed::Binary(_) => "bytes",
            Probed::Empty => "nothing",
            _ => "something else",
        })
    };
    assert_eq!(state(&mut env), "text");
    env.save("a.txt", "");
    assert_eq!(state(&mut env), "nothing");
    env.save("a.txt", "text again");
    assert_eq!(state(&mut env), "text");
}

#[gpui_kit::test]
fn ctrl_g_asks_for_a_line_in_quick_look_and_gives_the_keyboard_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_folder("saved", |_| Vec::new());
    env.save("a.txt", &lines(900));
    env.select("a.txt");
    env.look();
    let view = env.looked();
    let focused = |env: &mut Env| env.visual.update(|window, cx| window.focused(cx));
    let look = focused(&mut env);
    env.press("ctrl-g");
    assert!(env.has("Go to line"));
    // The space bar and the arrows are the box's while it is typed in.
    env.type_in("12 0");
    assert!(env.dialog_open());
    env.press("enter");
    assert_eq!(env.selected_in(&view), "line 120");
    assert!(!env.has("Go to line"));
    assert_eq!(focused(&mut env), look);

    env.press("ctrl-g");
    env.press("escape");
    assert!(env.dialog_open(), "Escape closes the box alone");
    assert!(!env.has("Go to line"));
    assert_eq!(focused(&mut env), look);
    env.press("escape");
    assert!(!env.dialog_open());
}

/// There is no line under a text there, but for as long as the box is open.
#[gpui_kit::test]
fn ctrl_g_shows_its_box_at_the_foot_of_the_sidebar_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_folder("saved", |_| Vec::new());
    env.save("a.txt", &lines(900));
    env.select("a.txt");
    env.visual.update(|_, cx| super::super::move_pane(cx));
    env.settle();
    assert!(!env.has_id("text-status"));
    let view = env.entry_view().expect("the file is previewed");
    let editor = env
        .text_in(&view)
        .read_with(&env.visual, |text, _| text.editor().clone());
    env.focus(&editor);
    env.press("ctrl-g");
    assert!(env.has("Go to line"));
    env.type_in("120");
    env.press("enter");
    assert_eq!(env.selected_in(&view), "line 120");
    assert!(!env.has("Go to line") && !env.has_id("text-status"));
}

/// A picture has no lines, and the key is left to whoever else has a use for it.
#[gpui_kit::test]
fn ctrl_g_does_nothing_where_there_are_no_lines(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    for name in ["photo.bmp", "readme.md", "table.csv"] {
        env.select(name);
        env.look();
        env.press("ctrl-g");
        assert!(!env.has("Go to line"), "{name}");
        let view = env.looked();
        let went = view.update_in(&mut env.visual, EntryView::go_to_line);
        assert!(!went, "{name}");
        env.press("escape");
    }
}
