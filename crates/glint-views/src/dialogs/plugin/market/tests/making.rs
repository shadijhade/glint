//! Making a plugin: the dialog that asks what it is to be, what there is for its maker on the page about it, and the way
//! into the marketplace.

use super::*;
use crate::clipboard::refusing;
use crate::plugins::making::fake::{Fake as Maker, fake as maker, idle, wrong};
use crate::plugins::making::is_made;
use glint_core::plugins::New;
use glint_model::plugins::check::Step;
use glint_model::plugins::make::{Begins, Ground};
use glint_model::plugins::market::send_address;
use gpui_kit::Role;

const COUNT: &str = r#"{"name": "Word Count", "version": "1.0.0", "author": "Ada", "main": "main.ts",
    "commands": [{"label": "Count words", "call": "count", "types": ["txt", "md"]}],
    "thumbnails": [{"call": "page", "types": ["md"]}],
    "search": [{"label": "Words", "call": "words", "keyword": "word"}]}"#;

/// Everything that the tests of a maker play.
struct World {
    visual: VisualTestContext,
    market: Arc<Fake>,
    there: Arc<Plugins>,
    maker: Arc<Maker>,
}

/// The dialog of "Make a plugin" on a PC without plugins. Whatever is made in it comes out as [`COUNT`].
fn new_one(cx: &mut TestAppContext) -> World {
    let (mut visual, market) = window(cx, Vec::new());
    let there = crate::plugins::fake::fake(&[]);
    let maker = visual.update(|_, cx| {
        there.install(cx);
        idle(cx)
    });
    visual.update(make_one);
    visual.run_until_parked();
    frames(&mut visual);
    World {
        visual,
        market,
        there,
        maker,
    }
}

/// The page about the plugin called `id` with this `manifest`, which the person makes.
fn own_page(cx: &mut TestAppContext, id: &str, manifest: &str) -> World {
    let (mut visual, market) = window(cx, vec![own(id, manifest)]);
    let there = crate::plugins::fake::fake(&[(id, manifest)]);
    let maker = visual.update(|_, cx| {
        there.install(cx);
        maker(id, manifest, cx)
    });
    opens(&mut visual, Place::Installed);
    click(&mut visual, ("market-line", 0_usize));
    visual.run_until_parked();
    frames(&mut visual);
    World {
        visual,
        market,
        there,
        maker,
    }
}

impl World {
    fn click(&mut self, id: impl Into<ElementId>) {
        click(&mut self.visual, id);
        self.visual.run_until_parked();
        frames(&mut self.visual);
    }

    fn has(&mut self, id: impl Into<ElementId>) -> bool {
        found(&mut self.visual, id).is_some()
    }

    fn label(&mut self, id: impl Into<ElementId>) -> String {
        let element = found(&mut self.visual, id).expect("it is there");
        element.label().unwrap_or_default().to_owned()
    }

    fn is_off(&mut self, id: &'static str) -> bool {
        by_id(&mut self.visual, id).disabled() == Some(true)
    }

    /// What is in the box called `label`.
    fn typed(&mut self, label: &str) -> String {
        let field = testing::element(&mut self.visual, label).expect("a box");
        field.value().unwrap_or_default().to_owned()
    }

    /// Types `text` in the box called `label`, in place of what is there.
    fn types(&mut self, label: &str, text: &str) {
        let field = testing::element(&mut self.visual, label).expect("a box");
        testing::press_at(&mut self.visual, field.bounds().center(), 1);
        press(&mut self.visual, "ctrl-a");
        types(&mut self.visual, text);
        frames(&mut self.visual);
    }

    /// The one that was to be made.
    fn made(&self) -> New {
        let made = crate::plugins::fake::lock(&self.maker.made);
        made.first().expect("one was made").clone()
    }

    /// The plugin that is made is on this PC from then on.
    fn comes_out(&self) {
        self.maker.has("word-count", COUNT);
        self.there.has("word-count", COUNT);
        lock(&self.market.here).push(own("word-count", COUNT));
    }

    /// The looks that go on have found nothing.
    fn finds_nothing(&mut self) {
        self.maker.finds_nothing(&mut self.visual);
        frames(&mut self.visual);
    }
}

#[gpui_kit::test]
fn a_new_plugin_needs_no_more_than_a_name(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = new_one(cx);
    assert!(w.is_off("make-go"));
    // The keyboard is where the name goes.
    types(&mut w.visual, "Word Count");
    assert_eq!(w.typed("Folder"), "word-count");
    w.comes_out();
    press(&mut w.visual, "enter");
    w.visual.run_until_parked();
    frames(&mut w.visual);
    let made = w.made();
    assert_eq!(
        (made.id.as_str(), made.name.as_str(), made.author.as_str(), made.begins),
        ("word-count", "Word Count", "", Begins::Command)
    );
    w.visual.executor().advance_clock(Duration::from_secs(1));
    w.visual.run_until_parked();
    assert!(!w.has("make-plugin"));
    assert_eq!(w.label("market-about-head"), "Word Count", "its page comes up");
    assert!(w.has("market-making"));
    assert!(w.visual.update(|_, cx| is_made("word-count", cx)));
}

#[gpui_kit::test]
fn a_folder_that_is_taken_is_another_for_the_new_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = new_one(cx);
    w.types("Name", "Data Peek");
    assert_eq!(w.typed("Folder"), "data-peek-2", "the marketplace has one");
    for (folder, why) in [
        ("data-peek", "A plugin of the marketplace is called this already."),
        ("windows", "This would be taken for something of Glint's own."),
        (
            "My Plugin",
            "Use 2 to 40 small letters and digits, with single dashes between them.",
        ),
    ] {
        w.types("Folder", folder);
        assert_eq!(w.label("make-no-id"), why);
        assert!(w.is_off("make-go"));
    }
    w.types("Folder", "peek");
    w.types("Name", "Peek into data");
    assert_eq!(w.typed("Folder"), "peek", "it is as the person has called it");
    assert!(!w.has("make-no-id") && !w.is_off("make-go"));
}

#[gpui_kit::test]
fn the_icon_goes_with_what_the_plugin_begins_with(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = new_one(cx);
    // All of the page is in sight.
    w.visual.simulate_resize(size(px(1280.), px(1400.)));
    let is_on = |w: &mut World, id: &'static str| by_id(&mut w.visual, id).checked() == Some(true);
    assert!(is_on(&mut w, "make-kind-command") && is_on(&mut w, "make-sign-wand-sparkles"));
    w.click("make-kind-preview");
    assert!(is_on(&mut w, "make-kind-preview") && is_on(&mut w, "make-sign-eye"));
    w.click(("make-ground", 3_usize));
    w.types("Look for a sign", "roller coaster");
    w.click("make-sign-roller-coaster");
    // What the person has chosen stays.
    w.click("make-kind-place");
    assert!(is_on(&mut w, "make-sign-roller-coaster"));
    w.types("Name", "Fun Fair");
    w.click("make-go");
    let made = w.made();
    assert_eq!(made.begins, Begins::Place);
    let color = format!("#{:06x}", Ground::ALL[3].top);
    assert!(made.icon.contains(&color), "{color} in {}", made.icon);
}

#[gpui_kit::test]
fn who_makes_another_plugin_is_known_already(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = own_page(cx, "word-count", COUNT);
    w.click("market-make");
    assert_eq!(w.typed("Made by"), "Ada");
    press(&mut w.visual, "escape");
    assert!(!w.has("make-plugin"));
}

#[gpui_kit::test]
fn a_plugin_is_made_while_what_runs_it_is_on_its_way(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = new_one(cx);
    w.there.has_engine.store(false, Ordering::Relaxed);
    w.visual.update(|_, cx| look_again(cx));
    w.visual.run_until_parked();
    assert_eq!(w.label("make-go"), "Download and make");
    assert!(w.has("plugin-engine"));
    types(&mut w.visual, "Word Count");
    w.comes_out();
    w.click("make-go");
    assert_eq!(w.made().id, "word-count");
    assert!(w.there.engine_ends(Ok(())), "it was on its way");
}

#[gpui_kit::test]
fn a_plugin_that_cannot_be_made_says_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = new_one(cx);
    types(&mut w.visual, "Word Count");
    *crate::plugins::fake::lock(&w.maker.makes_not) = Some(plugins::Error::Administrator);
    w.click("make-go");
    assert_eq!(w.label("make-trouble"), plugins::Error::Administrator.to_string());
    assert!(!w.is_off("make-go"), "the next try can go well");
}

#[gpui_kit::test]
fn the_page_about_an_own_plugin_says_what_is_wrong_with_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = own_page(cx, "word-count", COUNT);
    assert_eq!(w.maker.looks(), 1, "it is looked at as soon as somebody sees that");
    w.finds_nothing();
    assert_eq!(w.label("market-is-fine"), "Nothing is wrong with its code");
    w.maker.saves("word-count", &mut w.visual);
    let fault = wrong("main.ts", 12, "There is no “cuont”");
    w.maker.finds(Step::Types, vec![fault.clone()], &mut w.visual);
    w.maker.ends(Ok(()), &mut w.visual);
    assert!(!w.has("market-is-fine"));
    let line = by_id(&mut w.visual, ("market-fault", 0_usize));
    assert_eq!(
        (line.label(), line.description(), line.role()),
        (Some("There is no “cuont”"), Some("main.ts:12"), Some(Role::Button))
    );
    assert_eq!(testing::notices(&mut w.visual), 0, "it is before their eyes");
    w.click(("market-fault", 0_usize));
    w.click("market-edit");
    let id = "word-count".to_owned();
    assert_eq!(w.maker.edited(), [(id.clone(), fault.spot()), (id, None)]);
}

#[gpui_kit::test]
fn the_page_about_an_own_plugin_says_where_to_try_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = own_page(cx, "word-count", COUNT);
    let try_at = |w: &mut World, n: usize| {
        let line = by_id(&mut w.visual, ("market-try", n));
        format!(
            "{}: {}",
            line.label().unwrap_or_default(),
            line.description().unwrap_or_default()
        )
    };
    assert_eq!(
        [0, 1, 2].map(|n| try_at(&mut w, n)),
        [
            "Count words: Right-click a file of these types: TXT, MD",
            "Thumbnails: Look at files of these types in the grid (Ctrl+Shift+2): MD",
            "Words: Press Ctrl+K and type “word” first"
        ]
    );
}

#[gpui_kit::test]
fn what_the_code_prints_is_read_on_the_page_about_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = own_page(cx, "word-count", COUNT);
    assert!(!w.has("market-log"));
    *crate::plugins::fake::lock(&w.maker.log) = vec!["Counting…".to_owned(), "3 words".to_owned()];
    w.visual.executor().advance_clock(Duration::from_secs(1));
    w.visual.run_until_parked();
    let log = by_id(&mut w.visual, "market-log");
    assert_eq!(log.description(), Some("Counting…\n3 words"));
}

#[gpui_kit::test]
fn whoever_works_on_a_plugin_no_more_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = own_page(cx, "word-count", COUNT);
    let switch = "settings-switch-market-made";
    assert_eq!(by_id(&mut w.visual, switch).checked(), Some(true));
    for is_made_now in [false, true] {
        w.click(switch);
        assert_eq!(w.has("market-making"), is_made_now);
        assert_eq!(w.visual.update(|_, cx| is_made("word-count", cx)), is_made_now);
    }
}

/// Opens the dialog that sends the plugin in.
fn sends(w: &mut World) {
    w.finds_nothing();
    w.click("settings-button-market-send");
    assert!(w.has("submit"));
}

#[gpui_kit::test]
fn a_plugin_without_a_fault_goes_into_the_form(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = own_page(cx, "word-count", COUNT);
    sends(&mut w);
    assert!(w.is_off("submit-go"));
    assert_eq!(
        by_id(&mut w.visual, "submit-step-files").description(),
        Some("Looking…")
    );
    assert_eq!(by_id(&mut w.visual, "submit-step-types").description(), Some("Not yet"));
    // One without tests has none to run.
    for step in Step::ALL.into_iter().filter(|step| *step != Step::Tests) {
        w.maker.finds(step, Vec::new(), &mut w.visual);
    }
    w.maker.ends(Ok(()), &mut w.visual);
    assert_eq!(
        by_id(&mut w.visual, "submit-step-files").description(),
        Some("Nothing is wrong")
    );
    assert!(!w.has("submit-step-tests"));
    assert!(w.label("submit-tells").contains("the name “Ada”"));
    w.click("submit-go");
    assert_eq!(*crate::plugins::fake::lock(&w.maker.packed), ["word-count"]);
    let form = send_address("word-count", Version::read("1.0.0").expect("a version"));
    assert_eq!(w.visual.opened_url(), Some(form));
    assert!(w.label("submit-goes").contains("then Ctrl+V and Enter"));
    let copied = testing::clipboard_text(&mut w.visual);
    assert_eq!(copied.as_deref(), Some(r"C:\Data\sent\word-count-1.0.0.zip"));
    w.click("submit-done");
    assert!(!w.has("submit-done"));
}

#[gpui_kit::test]
fn a_file_whose_path_the_clipboard_does_not_take_is_dragged(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = own_page(cx, "word-count", COUNT);
    sends(&mut w);
    w.finds_nothing();
    let _refused = refusing();
    w.click("submit-go");
    assert!(w.label("submit-goes").contains("Drag the plugin's file into the box"));
    assert!(w.has("submit-show"));
}

#[gpui_kit::test]
fn what_the_marketplace_would_refuse_is_said_before_anything_is_sent(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = own_page(cx, "word-count", COUNT);
    sends(&mut w);
    let fault = wrong("plugin.json", 2, "“license” is missing");
    w.maker.finds(Step::Files, Vec::new(), &mut w.visual);
    w.maker.finds(Step::Manifest, vec![fault.clone()], &mut w.visual);
    w.maker.ends(Ok(()), &mut w.visual);
    assert_eq!(
        by_id(&mut w.visual, "submit-step-manifest").description(),
        Some("1 fault")
    );
    assert!(w.is_off("submit-go") && !w.has("submit-tells") && !w.has("submit-step-code"));
    w.click("submit-fault-manifest-0");
    assert_eq!(w.maker.edited(), [("word-count".to_owned(), fault.spot())]);
    // Once it is put right, all of it is looked at again.
    w.maker.saves("word-count", &mut w.visual);
    assert_eq!(w.maker.looks(), 2, "for the page, and for this");
    w.finds_nothing();
    assert!(!w.is_off("submit-go"));
}

/// Nobody can change what others have installed already.
#[gpui_kit::test]
fn a_version_that_the_marketplace_has_is_not_sent_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let tidy = r#"{"name": "Tidy Text", "version": "0.3.0", "main": "main.ts",
        "commands": [{"label": "Count words", "call": "count"}]}"#;
    let mut w = own_page(cx, "tidy-text", tidy);
    sends(&mut w);
    w.finds_nothing();
    let why = "The marketplace has version 0.3.0 of it. Give this one a higher number.";
    assert!(w.label("submit-fault-manifest-0").contains(why));
    assert!(w.is_off("submit-go"));
}

#[gpui_kit::test]
fn a_plugin_is_not_sent_unseen_where_nothing_can_look_at_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = own_page(cx, "word-count", COUNT);
    w.there.has_engine.store(false, Ordering::Relaxed);
    w.visual.update(|_, cx| look_again(cx));
    sends(&mut w);
    w.maker.ends(Err(plugins::Error::NoEngine), &mut w.visual);
    assert!(!w.has("submit-steps") && !w.has("submit-trouble") && w.is_off("submit-go"));
    w.click("submit-engine");
    assert!(w.there.engine_ends(Ok(())));
    w.visual.run_until_parked();
    assert_eq!(w.maker.looks(), 2, "for the page, and for this");
    w.finds_nothing();
    assert!(w.has("submit-steps") && !w.is_off("submit-go"));
}
