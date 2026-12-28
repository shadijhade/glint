//! Links from one document to the next, and the way back, in the pane over a folder of documents. And a document that is
//! written while it is shown.

use super::super::trail::MOST_LEFT;
use super::*;
use crate::components::preview::probe::{Probed, TextProbe};
use crate::components::preview::sources::{Unread, fake};
use crate::components::preview::tests::{Env, setup};
use crate::explorer::ExplorerEvent;
use crate::explorer::fake::file;
use glint_core::doctext::Reading;
use glint_model::entries::attr;
use glint_model::location::Location;
use gpui_kit::accesskit::Live;
use gpui_kit::{ListOffset, point};
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

/// The pane on the first of some documents in a folder.
struct Docs {
    env: Env,
    view: Entity<MarkdownPreview>,
}

impl Docs {
    /// `documents` are their names and texts.
    fn open(cx: &mut TestAppContext, documents: &[(&str, &str)]) -> Self {
        let mut env = setup(cx);
        let files: Vec<_> = documents.iter().map(|&(name, text)| (name, text.as_bytes())).collect();
        env.open_files("docs", &files);
        for &(name, text) in documents {
            let path = env.path(name);
            env.fake.texts.borrow_mut().insert(path, Ok(read_of(text)));
        }
        let (first, _) = documents[0];
        env.select(first);
        let view = in_pane(&mut env);
        Self { env, view }
    }

    /// The name of the document on screen.
    fn shown(&self) -> String {
        self.view.read_with(&self.env.visual, |v, _| v.shown.name.to_string())
    }

    /// Does what a click on a link to `address` does.
    fn follow(&mut self, address: &str) {
        self.view.update_in(&mut self.env.visual, |v, window, cx| {
            let action = v.shown.links.action(address);
            v.follow(&action, window, cx);
        });
        self.env.visual.run_until_parked();
    }

    /// Follows the link to `address` until the document it leads to, `name`, is on screen.
    fn go_on(&mut self, address: &str, name: &str) {
        self.follow(address);
        self.until_shown(name);
    }

    fn go_back(&mut self) {
        self.env.click("markdown-back");
    }

    fn until_shown(&mut self, name: &str) {
        let view = self.view.clone();
        self.env.until("the document the link leads to is on screen", |env| {
            view.read_with(&env.visual, |v, _| v.shown.name == *name)
        });
    }

    /// Another program writes `text` to `guide.md`, the document that is previewed.
    fn save_guide(&mut self, text: &str) {
        let path = self.env.path("guide.md");
        let entry = entry_of(&path);
        self.env.fake.texts.borrow_mut().insert(path, Ok(read_of(text)));
        let renews = |v: &mut MarkdownPreview, window: &mut Window, cx: &mut Context<MarkdownPreview>| {
            v.renew(&entry, window, cx)
        };
        assert!(self.view.update_in(&mut self.env.visual, renews));
        self.env.visual.run_until_parked();
    }

    fn top_block(&mut self) -> usize {
        top_block(&self.view, &mut self.env.visual)
    }

    /// Where the document is scrolled to.
    fn place(&mut self) -> ListOffset {
        self.top_block();
        self.view.read_with(&self.env.visual, |v, cx| {
            v.shown.state().read(cx).list_state().logical_scroll_top()
        })
    }

    fn find(&mut self, command: FindCommand) -> String {
        find(&mut self.env.visual, &self.view, command)
    }

    /// The text of the document on screen, as it is drawn.
    fn drawn(&self) -> String {
        let text = self.view.read_with(&self.env.visual, MarkdownPreview::rendered_text);
        text.trim_end().to_owned()
    }

    /// Whether the keyboard is in the document on screen.
    fn is_typed_in(&mut self) -> bool {
        let view = self.view.clone();
        self.env
            .visual
            .update(|window, cx| view.read(cx).shown.focus_handle(cx).is_focused(window))
    }
}

/// The document in the pane.
pub(super) fn in_pane(env: &mut Env) -> Entity<MarkdownPreview> {
    let probe = env.body_as::<TextProbe>().expect("a text is read");
    read_by(&probe, env)
}

/// The document that `probe` read.
fn read_by(probe: &Entity<TextProbe>, env: &Env) -> Entity<MarkdownPreview> {
    let shown = probe.read_with(&env.visual, |probe, _| match probe.state() {
        Probed::Text(previewer) => previewer.view(),
        _ => panic!("the text is read"),
    });
    shown.downcast().expect("a document is shown")
}

#[gpui_kit::test]
fn a_link_to_another_document_opens_it_in_the_same_place(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut docs = Docs::open(
        cx,
        &[("guide.md", "[Go on](next.md)\n"), ("next.md", "# The next one\n")],
    );
    assert!(!docs.env.has_id("markdown-back"), "there is nothing to go back to");
    let link = docs.env.element("Go on").bounds();
    let at = point(link.left() + px(4.), link.center().y);
    docs.env.visual.simulate_click(at, Modifiers::none());
    docs.until_shown("next.md");
    let name = testing::by_id(&mut docs.env.visual, "markdown-name");
    assert_eq!((name.role(), name.label()), (Some(Role::Label), Some("next.md")));
    assert_eq!(name.live(), Some(Live::Polite), "a screen reader says what came");
    assert!(docs.env.has("The next one") && !docs.env.has("Go on"));
    assert_eq!(
        docs.env.header().as_deref(),
        Some("guide.md"),
        "the selection is as it was"
    );

    let back = testing::by_id(&mut docs.env.visual, "markdown-back");
    assert_eq!(back.label(), Some("Back to guide.md"));
    docs.go_back();
    assert_eq!(docs.shown(), "guide.md");
    assert!(docs.env.has("Go on") && !docs.env.has_id("markdown-back"));
}

#[gpui_kit::test]
fn a_link_leads_to_the_heading_it_names_and_back_to_where_it_was_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut docs = Docs::open(cx, &[("guide.md", &sections()), ("next.md", &sections())]);
    docs.follow("#section-7");
    assert_eq!(docs.top_block(), 13);
    docs.go_on("next.md#section-20", "next.md");
    assert_eq!(docs.top_block(), 39);
    docs.go_back();
    assert_eq!(docs.top_block(), 13);
    docs.go_on("next.md#no-such-heading", "next.md");
    assert_eq!(docs.top_block(), 0);
}

#[gpui_kit::test]
fn a_link_by_reference_leads_to_a_heading_and_to_a_document_beside_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let guide = format!(
        "[Seventh][7]\n\n[Go on]\n\n[Last]\n\n{}\n## [The end][go on]\n\n{}\n\
         [7]: #section-7\n[go on]: next.md#section-20\n[last]: #the-end\n",
        sections(),
        "Text.\n\n".repeat(40)
    );
    let mut docs = Docs::open(cx, &[("guide.md", &guide), ("next.md", &sections())]);
    let press = |docs: &mut Docs, words: &str| {
        let link = docs.env.element(words).bounds();
        let at = point(link.left() + px(4.), link.center().y);
        docs.env.visual.simulate_click(at, Modifiers::none());
        docs.env.visual.run_until_parked();
    };
    press(&mut docs, "Go on");
    docs.until_shown("next.md");
    assert_eq!(docs.top_block(), 39);
    docs.go_back();
    assert_eq!((docs.shown().as_str(), docs.top_block()), ("guide.md", 0));
    press(&mut docs, "Seventh");
    assert_eq!(docs.top_block(), 16);
    docs.follow("#top");
    press(&mut docs, "Last");
    assert_eq!(docs.top_block(), 84);
}

#[gpui_kit::test]
fn the_way_back_goes_through_each_document_but_not_without_end(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut docs = Docs::open(cx, &[("a.md", "A\n"), ("b.md", "B\n"), ("c.md", "C\n")]);
    docs.go_on("b.md", "b.md");
    docs.go_on("./c.md", "c.md");
    let back = |docs: &mut Docs| {
        let button = testing::by_id(&mut docs.env.visual, "markdown-back");
        button.label().map(str::to_owned)
    };
    assert_eq!(back(&mut docs).as_deref(), Some("Back to b.md"));
    docs.go_back();
    assert_eq!(
        (docs.shown().as_str(), back(&mut docs).as_deref()),
        ("b.md", Some("Back to a.md"))
    );
    for _ in 0..MOST_LEFT {
        docs.go_on("c.md", "c.md");
        docs.go_on("b.md", "b.md");
    }
    for _ in 0..MOST_LEFT {
        docs.go_back();
    }
    assert!(!docs.env.has_id("markdown-back"));
}

#[gpui_kit::test]
fn what_isnt_a_document_is_gone_to_in_the_explorer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut docs = Docs::open(
        cx,
        &[
            ("guide.md", "# Guide\n"),
            ("plain.txt", "text"),
            ("blank.md", "\n \n"),
            ("unread.md", "text"),
            ("bytes.md", "text"),
        ],
    );
    let path = |docs: &Docs, name: &str| docs.env.path(name);
    let unread = || Unread::Read(std::io::Error::from(std::io::ErrorKind::PermissionDenied).into());
    let bytes = TextRead {
        binary: true,
        ..read_of("")
    };
    let (failing, binary) = (path(&docs, "unread.md"), path(&docs, "bytes.md"));
    docs.env.fake.texts.borrow_mut().insert(failing, Err(unread));
    docs.env.fake.texts.borrow_mut().insert(binary, Ok(bytes));
    for name in ["plain.txt", "blank.md", "unread.md", "bytes.md"] {
        let target = path(&docs, name);
        docs.env.disk.on_resolve(&target, &target, false);
        docs.follow(name);
        let explorer = docs.env.explorer.clone();
        docs.env.until("the file is selected", |env| {
            explorer.read_with(&env.visual, |e, _| e.selected_paths() == [target.clone()])
        });
        assert_eq!(docs.shown(), "guide.md", "{name}");
        // The pane has gone on to it.
        docs.env.select("guide.md");
        docs.view = in_pane(&mut docs.env);
    }

    let folder = path(&docs, "sub");
    std::fs::create_dir(&folder).expect("the folder is made");
    docs.env.disk.folder(&folder, Vec::new());
    docs.env.disk.on_resolve(&folder, &folder, true);
    docs.follow("sub");
    let location = docs
        .env
        .explorer
        .read_with(&docs.env.visual, |e, _| e.current_location().clone());
    assert_eq!(location, Location::from_path(Path::new(&folder)));
}

#[gpui_kit::test]
fn a_link_to_nothing_is_the_explorers_to_say(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut docs = Docs::open(cx, &[("guide.md", "# Guide\n")]);
    let said = Rc::new(Cell::new(0));
    let count = said.clone();
    let explorer = docs.env.explorer.clone();
    docs.env.visual.update(|_, cx| {
        cx.subscribe(&explorer, move |_, event: &ExplorerEvent, _| {
            if matches!(event, ExplorerEvent::Notice(..)) {
                count.set(count.get() + 1);
            }
        })
        .detach();
    });
    docs.follow("gone.md");
    docs.env.until("the explorer says so", |_| said.get() == 1);
    assert_eq!(docs.shown(), "guide.md");
    assert!(!docs.env.has_id("markdown-back"));
}

#[gpui_kit::test]
fn the_document_stays_until_the_next_one_is_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut docs = Docs::open(cx, &[("guide.md", "Guide\n"), ("b.md", "B\n"), ("c.md", "C\n")]);
    let hold = docs.env.visual.update(|_, cx| fake::hold_texts(cx));
    docs.follow("b.md");
    assert!(docs.env.has("Guide") && docs.view.read_with(&docs.env.visual, Previewer::is_ready));
    assert!(!docs.env.has_id("markdown-back"));
    // Another link takes the place of the one that is still being followed.
    docs.follow("c.md");
    drop(hold);
    docs.until_shown("c.md");
    docs.go_back();
    assert_eq!(docs.shown(), "guide.md");
    assert!(!docs.env.has_id("markdown-back"));

    // And it ends with the preview.
    let hold = docs.env.visual.update(|_, cx| fake::hold_texts(cx));
    docs.follow("b.md");
    let gone = docs.view.downgrade();
    let Docs { mut env, view } = docs;
    drop(view);
    env.explorer.update(&mut env.visual, |e, cx| e.select_only(None, cx));
    env.settle();
    assert!(gone.upgrade().is_none());
    drop(hold);
    env.settle();
}

#[gpui_kit::test]
fn what_is_looked_for_is_marked_in_the_next_document_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut docs = Docs::open(cx, &[("guide.md", "One section\n"), ("next.md", &sections())]);
    assert_eq!(docs.find(look("section")), "1 of 1");
    docs.go_on("next.md#section-20", "next.md");
    assert_eq!(docs.top_block(), 39, "where the link leads, not at the first match");
    let status = docs.view.read_with(&docs.env.visual, Previewer::find_status);
    assert_eq!(status.map(|status| status.text.to_string()).as_deref(), Some("1 of 40"));
    assert!(!marks(&mut docs.env.visual).is_empty(), "those on screen");
    docs.go_back();
    assert_eq!(marks(&mut docs.env.visual), [false, true]);
}

#[gpui_kit::test]
fn the_keyboard_goes_along(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut docs = Docs::open(cx, &[("a.md", "A\n"), ("b.md", "B\n"), ("c.md", "C\n")]);
    docs.go_on("b.md", "b.md");
    assert!(!docs.is_typed_in(), "it is taken from nothing else");
    docs.go_back();
    let view = docs.view.clone();
    docs.env.visual.update(|window, cx| {
        let focus = view.read(cx).shown.focus_handle(cx);
        window.focus(&focus, cx);
    });
    docs.go_on("b.md", "b.md");
    assert!(docs.is_typed_in());
    docs.go_on("c.md", "c.md");

    let on_button = |env: &mut Env| testing::by_id(&mut env.visual, "markdown-back").focused() == Some(true);
    docs.env.until("Tab gets to the way back", |env| {
        env.press("tab");
        on_button(env)
    });
    docs.env.press("enter");
    assert_eq!(docs.shown(), "b.md");
    assert!(on_button(&mut docs.env), "there is more to go back to");
    docs.env.press("enter");
    assert_eq!(docs.shown(), "a.md");
    assert!(docs.is_typed_in(), "the button is gone");
}

#[gpui_kit::test]
fn a_document_a_link_led_to_is_shown_in_its_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut docs = Docs::open(cx, &[("guide.md", "Guide\n"), ("next.md", "Next\n")]);
    docs.go_on("next.md", "next.md");
    docs.env.click("markdown-in-folder");
    docs.env.settle();
    assert_eq!(docs.env.header().as_deref(), Some("next.md"));
}

#[gpui_kit::test]
fn the_bar_reads_from_the_right_in_arabic_and_in_the_interfaces_language(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut docs = Docs::open(cx, &[("guide.md", "Guide\n"), ("next.md", "Next\n")]);
    docs.go_on("next.md", "next.md");
    let order = |docs: &mut Docs| {
        let mut left = |id| testing::by_id(&mut docs.env.visual, id).bounds().left();
        (
            left("markdown-back") < left("markdown-name"),
            left("markdown-name") < left("markdown-in-folder"),
        )
    };
    assert_eq!(order(&mut docs), (true, true));
    testing::set_rtl(true);
    docs.env.visual.update(|window, _| window.refresh());
    let mirrored = order(&mut docs);
    testing::set_rtl(false);
    assert_eq!(mirrored, (false, false));
    speaking(Language::Pseudo, || {
        docs.env.visual.update(|window, _| window.refresh());
        assert!(docs.env.has(&t!("Back to {name}", name = "guide.md")));
        assert!(docs.env.has(&t!("Show it in its folder")));
    });
}

#[gpui_kit::test]
fn links_lead_on_in_quick_look_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut docs = Docs::open(cx, &[("guide.md", "Guide\n"), ("next.md", "Next\n")]);
    docs.env.look();
    let probe = docs.env.looked_as::<TextProbe>();
    docs.view = read_by(&probe, &docs.env);
    docs.go_on("next.md", "next.md");
    assert!(docs.env.has_id("markdown-back"));
    assert_eq!(docs.env.looked_at().as_deref(), Some("guide.md"));
}

#[gpui_kit::test]
fn a_document_written_since_is_shown_as_it_is_now_where_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut docs = Docs::open(cx, &[("guide.md", &sections())]);
    docs.follow("#section-20");
    let state = docs.view.read_with(&docs.env.visual, |v, _| v.shown.state().clone());
    state.update(&mut docs.env.visual, |state, cx| {
        state.list_state().scroll_by(px(5.));
        cx.notify();
    });
    let place = docs.place();
    assert_eq!((place.item_ix, place.offset_in_item), (39, px(5.)));

    // Something is written under what is in view, and then over it.
    let text = format!("{}\nThe last word.\n", sections());
    docs.save_guide(&text);
    assert!(docs.drawn().ends_with("The last word."));
    assert_eq!(docs.place(), place);
    docs.save_guide(&text.replace("# Guide\n", "# Guide\n\nThe first word.\n"));
    assert!(docs.drawn().contains("The first word."));
    let moved = docs.place();
    assert_eq!((moved.item_ix, moved.offset_in_item), (40, px(5.)));
    // There is nothing left where it was.
    docs.save_guide("# Guide\n\nAll over again.\n");
    assert!(docs.env.has("All over again."));
}

/// What is made into Markdown is made into it again, from the copy made of the file where it is in an archive.
#[gpui_kit::test]
fn a_word_document_written_since_is_read_again_as_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_folder("docs.zip", |dir| {
        let mut letter = file(dir, "letter.docx", 10, 1);
        letter.attrs = attr::IN_ARCHIVE;
        vec![letter]
    });
    let path = env.path("letter.docx");
    let copies = [("C:\\temp\\1.docx", "Dear all"), ("C:\\temp\\2.docx", "Dear nobody")];
    for (copy, text) in copies {
        let reading = Reading {
            text: text.to_owned(),
            more: false,
            ..Reading::default()
        };
        env.fake.documents.borrow_mut().insert(copy.to_owned(), Ok(reading));
    }
    let copied_to = |env: &Env, copy: &str| env.fake.extracted.borrow_mut().insert(path.clone(), copy.to_owned());
    copied_to(&env, copies[0].0);
    env.select("letter.docx");
    let view = in_pane(&mut env);
    let drawn = |env: &Env| view.read_with(&env.visual, MarkdownPreview::rendered_text);
    assert_eq!(drawn(&env).trim_end(), "Dear all");
    copied_to(&env, copies[1].0);
    let mut entry = file(&env.folder, "letter.docx", 11, 2);
    entry.attrs = attr::IN_ARCHIVE;
    assert!(view.update_in(&mut env.visual, |v, window, cx| v.renew(&entry, window, cx)));
    env.until("the document is read again", |env| {
        drawn(env).trim_end() == "Dear nobody"
    });
    assert_eq!(env.fake.count("text"), 0, "none of it is read as text");
}

#[gpui_kit::test]
fn the_search_and_the_keyboard_stay_in_a_document_written_since(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut docs = Docs::open(cx, &[("guide.md", &sections())]);
    assert_eq!(docs.find(look("section 30")), "1 of 1");
    docs.follow("#section-20");
    let view = docs.view.clone();
    docs.env.visual.update(|window, cx| {
        let focus = view.read(cx).shown.focus_handle(cx);
        window.focus(&focus, cx);
    });
    docs.save_guide(&format!("{}\nBack to section 30.\n", sections()));
    let status = docs.view.read_with(&docs.env.visual, Previewer::find_status);
    assert_eq!(status.map(|status| status.text.to_string()).as_deref(), Some("1 of 2"));
    assert_eq!(docs.top_block(), 39, "it isn't scrolled back to the match");
    assert!(docs.is_typed_in());
}

#[gpui_kit::test]
fn a_document_gone_on_from_is_gone_back_to_as_it_is_now(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut docs = Docs::open(cx, &[("guide.md", &sections()), ("next.md", "Next\n")]);
    docs.follow("#section-20");
    docs.go_on("next.md", "next.md");
    docs.save_guide(&sections().replace("# Guide\n", "# Guide\n\nThe first word.\n"));
    assert_eq!(docs.shown(), "next.md");
    docs.go_back();
    assert!(docs.drawn().contains("The first word."));
    assert_eq!(docs.top_block(), 40);
}
