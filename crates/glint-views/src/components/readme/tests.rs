//! Headless tests of the README card, in Arabic too. The README is read from a fake source, and the explorer runs on
//! a fake disk.

use super::{ReadmeCard, readme_of};
use crate::components::preview::markdown::MarkdownPreview;
use crate::components::preview::previewer::Previewer;
use crate::components::preview::sources::{Unread, fake};
use crate::explorer;
use crate::explorer::fake::{FakeDisk, file};
use crate::kit::prelude::*;
use crate::testing::{self, read_of};
use glint_core::fsx::TextPreview as TextRead;
use glint_model::entries::{FileEntry, RawEntry, attr, with_details};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
use gpui_kit::{ElementId, TestAppContext, VisualTestContext};

struct Env {
    visual: VisualTestContext,
}

impl Env {
    /// Runs the executors and draws frames until `done` holds.
    fn settle_until(&mut self, what: &str, done: impl FnMut(&mut Env) -> bool) {
        let frame = |env: &mut Env| {
            env.visual.run_until_parked();
            env.visual.update(TestWindowExt::render_frame);
        };
        testing::until(self, what, frame, done);
    }

    fn click(&mut self, id: impl Into<ElementId>) {
        testing::click(&mut self.visual, id);
    }

    fn has(&mut self, label: &str) -> bool {
        testing::has(&mut self.visual, label)
    }

    fn role_of(&mut self, label: &str) -> Option<Role> {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.try_find_by_label(label).and_then(|e| e.role())
        })
    }
}

/// A window holding the card of a README that reads as `read`.
struct Host {
    card: Entity<ReadmeCard>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        col().size_full().child(self.card.clone())
    }
}

fn with_readme(
    cx: &mut TestAppContext,
    rtl: bool,
    read: Result<TextRead, fn() -> Unread>,
) -> (Env, Entity<ReadmeCard>) {
    with_readme_after(cx, rtl, read, |_| ())
}

/// [`with_readme`], with the app prepared further before the window opens.
fn with_readme_after(
    cx: &mut TestAppContext,
    rtl: bool,
    read: Result<TextRead, fn() -> Unread>,
    prepare: impl FnOnce(&mut App),
) -> (Env, Entity<ReadmeCard>) {
    cx.update(testing::init);
    testing::set_rtl(rtl);
    cx.update(|cx| {
        explorer::init_with(cx, FakeDisk::new().source());
        fake::texts(cx, move || read.clone().map_err(|failure| failure()));
        prepare(cx);
    });
    let (visual, host) = testing::open_window(cx, move |_, cx| {
        let entry = file("C:\\repo", "README.md", 40, 4);
        let card = cx.new(|cx| ReadmeCard::new(entry, cx));
        cx.new(|_| Host { card })
    });
    let card = host.read_with(&visual, |host, _| host.card.clone());
    (Env { visual }, card)
}

#[gpui_kit::test]
fn a_readme_is_folded_to_its_title_until_it_is_opened(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, card) = with_readme(cx, false, Ok(read_of("# Glint\n\nA fast file explorer.\n")));
    env.settle_until("the title", |env| {
        card.read_with(&env.visual, |c, _| c.title().is_some_and(|title| title == "Glint"))
    });
    assert_eq!(env.role_of("README: README.md"), Some(Role::Button));
    assert!(!env.has("README.md"), "folded: no document yet");
    assert!(card.read_with(&env.visual, |c, _| c.document().is_none()));
    assert!(!env.visual.update(|_, cx| crate::state::settings(cx).folder.readme_open));

    // Opening it is kept in Settings, from folder to folder.
    env.click("readme-toggle");
    assert!(env.visual.update(|_, cx| crate::state::settings(cx).folder.readme_open));
    env.settle_until("the document", |env| {
        card.read_with(&env.visual, |c, _| c.document().is_some()) && env.has("README.md")
    });
    let document = card
        .read_with(&env.visual, |c, _| c.document().cloned())
        .expect("a document");
    env.settle_until("the Markdown is parsed", |env| {
        document.read_with(&env.visual, Previewer::is_ready)
    });
    let text = document.read_with(&env.visual, MarkdownPreview::rendered_text);
    assert!(text.contains("A fast file explorer."), "{text}");
    // Folding it again.
    env.click("readme-toggle");
    assert!(!env.visual.update(|_, cx| crate::state::settings(cx).folder.readme_open));
}

/// How tall the document's box is in the frame on screen: nothing while there is none.
fn document_height(env: &mut Env) -> Pixels {
    env.visual.update(|window, _| {
        window
            .try_find("readme-document")
            .map_or(px(0.), |document| document.bounds().size.height)
    })
}

/// The document's box opens and folds over a moment, so that the files under the card are pushed down as it
/// comes and follow it back. With motion reduced it is open, and folded, at once.
#[gpui_kit::test]
fn the_document_opens_and_folds_over_a_moment(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, card) = with_readme(cx, false, Ok(read_of("# Glint\n\nA fast file explorer.\n")));
    env.settle_until("the title", |env| {
        card.read_with(&env.visual, |c, _| c.title().is_some())
    });
    let later = |env: &mut Env| {
        env.visual
            .executor()
            .advance_clock(std::time::Duration::from_millis(400));
        env.visual.run_until_parked();
        env.visual.update(TestWindowExt::render_frame);
    };
    env.click("readme-toggle");
    let whole = document_height(&mut env);
    assert!(whole > px(100.), "{whole:?}");
    env.click("readme-toggle");
    assert_eq!(document_height(&mut env), px(0.));
    // Opened: the frame after the click shows a little of it, and a moment later it is whole.
    env.visual.update(|_, cx| cx.set_reduce_motion(false));
    env.click("readme-toggle");
    let coming = document_height(&mut env);
    assert!(coming > px(0.) && coming < whole * 0.5, "{coming:?} of {whole:?}");
    later(&mut env);
    assert_eq!(document_height(&mut env), whole);
    // Folded: most of it is still there in the frame after the click, and then none.
    env.click("readme-toggle");
    let going = document_height(&mut env);
    assert!(going > whole * 0.5 && going < whole, "{going:?} of {whole:?}");
    later(&mut env);
    assert_eq!(document_height(&mut env), px(0.));
}

/// A card first drawn while READMEs are open is open: it doesn't unfold in every folder that has one.
#[gpui_kit::test]
fn a_card_first_drawn_open_is_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let read = Ok(read_of("# Glint\n\nA fast file explorer.\n"));
    let (mut env, _card) = with_readme_after(cx, false, read, |cx| {
        cx.set_reduce_motion(false);
        crate::state::update(cx, |s| s.folder.readme_open = true);
    });
    // As tall as it is in the first frame that draws it.
    let mut first = px(0.);
    env.settle_until("the document", |env| {
        first = document_height(env);
        first > px(0.)
    });
    env.visual
        .executor()
        .advance_clock(std::time::Duration::from_millis(400));
    env.visual.run_until_parked();
    env.visual.update(TestWindowExt::render_frame);
    let whole = document_height(&mut env);
    assert!(whole > px(100.), "{whole:?}");
    assert_eq!(first, whole);
}

#[gpui_kit::test]
fn a_readme_in_arabic_shows_its_title_and_its_text(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, card) = with_readme(cx, true, Ok(read_of("# مرحبا بكم في المشروع\n\nنص عربي طويل.\n")));
    env.visual
        .update(|_, cx| crate::state::update(cx, |s| s.folder.readme_open = true));
    env.settle_until("the title", |env| {
        card.read_with(&env.visual, |c, _| {
            c.title().is_some_and(|title| title == "مرحبا بكم في المشروع")
        })
    });
    env.settle_until("the document", |env| {
        card.read_with(&env.visual, |c, _| c.document().is_some())
    });
    let document = card
        .read_with(&env.visual, |c, _| c.document().cloned())
        .expect("a document");
    env.settle_until("the Markdown is parsed", |env| {
        document.read_with(&env.visual, Previewer::is_ready)
    });
    let text = document.read_with(&env.visual, MarkdownPreview::rendered_text);
    assert!(text.contains("نص عربي طويل."), "{text}");
    // The header's chevron points to the end in the Arabic interface, and the card is a group with a name.
    assert_eq!(env.role_of("README"), Some(Role::Group));
}

/// The error a read of a file that went away gives.
fn gone() -> Unread {
    Unread::Read(std::io::Error::from(std::io::ErrorKind::NotFound).into())
}

#[gpui_kit::test]
fn a_readme_that_cannot_be_shown_draws_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for read in [
        Ok(read_of("")),
        Ok(read_of(" \n\n")),
        Ok(TextRead {
            binary: true,
            ..read_of("\u{0}\u{1}")
        }),
        Err(gone as fn() -> Unread),
    ] {
        let (mut env, card) = with_readme(cx, false, read);
        env.settle_until("hidden", |env| card.read_with(&env.visual, |c, _| !c.is_shown()));
        assert!(!env.has("README"));
        assert!(!env.has("README: README.md"));
    }
}

#[gpui_kit::test]
fn the_cross_stops_showing_readmes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, card) = with_readme(cx, false, Ok(read_of("# T\n")));
    env.settle_until("shown", |env| card.read_with(&env.visual, |c, _| c.title().is_some()));
    assert!(env.visual.update(|_, cx| crate::state::settings(cx).folder.show_readme));
    env.click("readme-hide");
    assert!(!env.visual.update(|_, cx| crate::state::settings(cx).folder.show_readme));
}

fn entry(name: &str, dir: bool, attrs: u32) -> FileEntry {
    with_details(
        RawEntry {
            name: name.into(),
            dir,
            attrs,
            ..Default::default()
        },
        "C:\\repo",
    )
}

#[test]
fn the_readme_is_the_first_name_in_the_list_that_can_be_read() {
    let entries = vec![
        entry("README.markdown", false, 0),
        entry("readme.md", true, 0),
        entry("notes.md", false, 0),
        entry("Readme.MD", false, 0),
    ];
    // A folder named like one does not count; .md comes before .markdown.
    assert_eq!(readme_of(&entries).map(|e| e.name.as_str()), Some("Readme.MD"));
    assert!(readme_of(&entries[1..3]).is_none());
    // An online-only one would be downloaded to be read: the next is picked.
    let cloud = vec![entry("README.md", false, attr::OFFLINE), entry("readme.mkd", false, 0)];
    assert_eq!(readme_of(&cloud).map(|e| e.name.as_str()), Some("readme.mkd"));
    assert!(readme_of(&[]).is_none());
}
