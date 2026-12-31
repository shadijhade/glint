//! Tests of a page beside the files, of a plugin whose code is the test's own, and of what that asks about the look.

use super::*;
use crate::components::style::keep::Kept;
use crate::explorer::NavOptions;
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::plugins::fake::{Code, Fake, fake, lock};
use crate::testing::{self, has_id, press};
use crate::{persistence, state};
use glint_core::plugins::{AskedLook, Event, Reply};
use glint_model::location::Location;
use glint_model::plugins::Agreed;
use glint_model::plugins::look::{LookAnswer, LookAsk, Now};
use glint_model::store::AppState;
use glint_model::style::{Corners, ThemeFile};
use gpui_kit::{
    FileDropEvent, InputEvent as _, PlatformInput, ScrollDelta, ScrollEvent, Task, TestAppContext, VisualTestContext,
    point, size,
};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

mod handles;
mod pad;
mod scenery;
mod surfaces;

const STUDIO: &str = r#"{"name": "Studio", "main": "main.js", "may": [{"looks": true, "why": "It makes themes"}],
    "places": [{"label": "Workshop", "call": "studio", "icon": "palette", "beside": true}],
    "commands": [{"label": "Colors of it…", "call": "colors", "beside": true}]}"#;

/// A page that has tabs, a small button with keys, and wants to hear when the look changes.
const PAGE: &str = r#"[{"id": "tabs", "tabs": {"open": 0, "each": [{"label": "Start", "icon": "sparkles"},
        {"label": "Colors", "icon": "palette"}], "change": "turns"}},
    "What it is all about",
    {"id": "rows", "rows": ["corners"]},
    {"id": "changed", "changed": "look"},
    {"id": "own", "buttons": [{"label": "Back", "press": "back", "icon": "undo-2", "small": true, "keys": "Ctrl+Z"}]}]"#;

/// What the code hears of what it asked: `None` when nobody answers.
type Heard = Task<Option<Result<LookAnswer, String>>>;

/// The window as far as this goes: the page that it was asked for last, and what that lays over the rest.
struct Beside {
    page: Option<Entity<PluginBeside>>,
    closed: Rc<RefCell<usize>>,
    _explorer: Subscription,
}

impl Render for Beside {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let overlay = self.page.as_ref().and_then(|page| page.read(cx).overlay(cx));
        row_start()
            .size_full()
            .child(div().relative().flex_1().h_full().children(overlay))
            .child(div().w(px(360.)).h_full().children(self.page.clone()))
    }
}

struct World {
    visual: VisualTestContext,
    window: Entity<Beside>,
    plugins: Arc<Fake>,
    closed: Rc<RefCell<usize>>,
}

/// A window with a folder in it, of a person who agreed to what the plugin does.
fn world(cx: &mut TestAppContext) -> World {
    let plugins = fake(&[("studio", STUDIO)]);
    cx.update(|cx| {
        testing::init(cx);
        let agreed = Agreed {
            may: ["looks".to_owned()].into(),
            ..Agreed::default()
        };
        let app = AppState {
            allowed_plugins: BTreeMap::from([("studio".to_owned(), agreed)]),
            ..AppState::default()
        };
        persistence::init_with(cx, app);
        plugins.install(cx);
        let disk = FakeDisk::new();
        disk.folder("C:\\", vec![folder("C:\\", "x")]);
        disk.folder("C:\\x", vec![file("C:\\x", "a.txt", 1, 1)]);
        crate::explorer::init_with(cx, disk.source());
    });
    let closed = Rc::new(RefCell::new(0));
    let counts = closed.clone();
    let (mut visual, window) = testing::open_window(cx, |window, cx| {
        cx.new(|cx| Beside {
            page: None,
            closed: counts,
            _explorer: cx.subscribe_in(&explorer(cx), window, |this: &mut Beside, _, event, window, cx| {
                if let ExplorerEvent::Request(Request::PageBeside(page)) = event {
                    let page = cx.new(|cx| PluginBeside::new(page.clone(), window, cx));
                    let closed = this.closed.clone();
                    cx.subscribe(&page, move |_, _, _: &BesideEvent, _| *closed.borrow_mut() += 1)
                        .detach();
                    cx.observe(&page, |_, _, cx| cx.notify()).detach();
                    this.page = Some(page);
                    cx.notify();
                }
            }),
        })
    });
    visual.update(|window, _| window.activate_window());
    let mut w = World {
        visual,
        window,
        plugins,
        closed,
    };
    w.goes("C:\\x");
    w
}

impl World {
    /// The tab with the keyboard is to go to `place`. Where it is then.
    fn goes(&mut self, place: &str) -> String {
        let explorer = self.visual.update(|_, cx| {
            let plugins = plugins::known(cx).read(cx).plugins().clone();
            explorer(cx).update(cx, |explorer, cx| explorer.set_plugins(&plugins, cx));
            explorer(cx)
        });
        explorer.update(&mut self.visual, |explorer, cx| {
            explorer.navigate(Location::parse(place), NavOptions::default(), cx);
        });
        self.settles();
        explorer.read_with(&self.visual, |explorer, _| {
            explorer.current_location().text().into_owned()
        })
    }

    fn settles(&mut self) {
        self.visual.run_until_parked();
        testing::frames(&mut self.visual);
    }

    /// The page of the place, whose code shows [`PAGE`].
    fn opens(&mut self) -> Arc<Code> {
        assert_eq!(self.goes("plugin:studio/Workshop"), "C:\\x", "no tab goes there");
        let code = self.plugins.code();
        code.shows_first(PAGE, &mut self.visual);
        assert!(has_id(&mut self.visual, "plugin-page"));
        code
    }

    /// The page has no place in the window any more, and goes on.
    fn goes_aside(&mut self) -> Entity<PluginBeside> {
        let page = self.window.update(&mut self.visual, |window, _| window.page.take());
        let page = page.expect("there is one");
        self.visual
            .update(|window, cx| page.update(cx, |page, cx| page.goes_out_of_sight(window, cx)));
        self.settles();
        page
    }

    fn passes(&mut self, time: Duration) {
        self.visual.executor().advance_clock(time);
        testing::settle_notifications(&mut self.visual);
        self.settles();
    }

    /// Presses the button of this name in a notice.
    fn presses(&mut self, button: &str) {
        testing::click_label(&mut self.visual, button);
        testing::settle_notifications(&mut self.visual);
        self.settles();
    }

    fn has(&mut self, label: &str) -> bool {
        testing::has(&mut self.visual, label)
    }

    /// What the window answers when `code` asks this of the look.
    fn asks(&mut self, code: &Code, ask: LookAsk) -> LookAnswer {
        let answer = self.begins_to_ask(code, ask);
        let told = self.visual.foreground_executor().block_test(answer);
        told.expect("it is answered").expect("it can be done")
    }

    fn begins_to_ask(&mut self, code: &Code, ask: LookAsk) -> Heard {
        let (answer, heard) = Reply::new();
        lock(&code.looks).push_back(AskedLook { ask, answer });
        code.says(Event::Look, &mut self.visual);
        self.settles();
        self.visual.foreground_executor().spawn(heard)
    }

    fn now(&mut self, code: &Code) -> Now {
        match self.asks(code, LookAsk::Now { page: 1 }) {
            LookAnswer::Now(now) => *now,
            other => panic!("{other:?}"),
        }
    }

    fn wears(&mut self, code: &Code, theme: &ThemeFile, dark: Option<bool>) {
        let theme = Box::new(theme.clone());
        let done = self.asks(code, LookAsk::Wear { theme, dark, page: 1 });
        assert_eq!(done, LookAnswer::Nothing);
    }
}

fn theme(style: &str) -> ThemeFile {
    let text = format!(r#"{{"glint": "theme", "version": 1, "name": "Harbor", "style": {style}}}"#);
    ThemeFile::parse(&text).expect("a theme")
}

#[gpui_kit::test]
fn a_page_beside_the_files_takes_no_tab_and_goes_with_escape(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    let beside = testing::by_id(&mut w.visual, "plugin-beside");
    assert_eq!(
        (beside.role(), beside.label()),
        (Some(Role::Complementary), Some("Workshop"))
    );
    // The keyboard is on the page, whose button has these keys.
    press(&mut w.visual, "ctrl-z");
    assert_eq!(code.pressed(), ["back"]);
    code.ends(Ok(()), &mut w.visual);
    press(&mut w.visual, "escape");
    assert_eq!(*w.closed.borrow(), 1);
}

#[gpui_kit::test]
fn a_command_can_have_its_page_beside_the_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let label = "Colors of it…".to_owned();
    w.visual.update(|window, cx| {
        crate::dialogs::plugin::run("studio".into(), label, "Colors".into(), Arc::default(), window, cx);
    });
    w.settles();
    w.plugins.code().shows_first(r#"["Seven of them"]"#, &mut w.visual);
    assert!(has_id(&mut w.visual, "plugin-beside"));
    w.visual
        .update(|window, cx| assert!(!window.has_active_dialog(cx), "it has no dialog"));
}

#[gpui_kit::test]
fn a_tab_of_a_page_is_told_which_one_is_pressed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    testing::click(&mut w.visual, "plugin-tab-tabs-1");
    assert_eq!((code.last().press.as_str(), code.last().row), ("turns", Some(1)));
}

/// The first click of a double click can bring a page that has something else at that place.
#[gpui_kit::test]
fn the_second_of_a_double_click_is_not_for_what_the_first_one_brought(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    let tiles = r#"[{"id": "drawings", "tiles": {"each": [{"title": "Cat"}, {"title": "Comet"}], "open": "opens"}},
        {"id": "own", "buttons": [{"label": "Take it off", "press": "off"}]}]"#;
    code.shows(tiles, &mut w.visual);
    for id in [
        ElementId::from("plugin-button-own-0"),
        ElementId::from(("plugin-tile", 0_usize)),
    ] {
        let middle = testing::by_id(&mut w.visual, id).bounds().center();
        testing::second_click_at(&mut w.visual, middle);
        assert_eq!(code.pressed(), [""; 0]);
    }
    testing::click(&mut w.visual, "plugin-button-own-0");
    assert_eq!(code.pressed(), ["off"]);
}

/// Tiles that are all in sight leave the wheel to the page, from its first turn on.
#[gpui_kit::test]
fn the_wheel_over_tiles_scrolls_the_page(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    let tile = |number: usize| {
        let theme = r#"{"glint": "theme", "version": 1, "name": "Harbor", "style": {}}"#;
        format!(r#"{{"id": "{number}", "title": "Harbor {number}", "picture": {{"look": {theme}}}}}"#)
    };
    let tiles: Vec<String> = (0..14).map(tile).collect();
    let page = format!(
        r#"[{{"id": "looks", "tiles": {{"each": [{}]}}}}, "That is all"]"#,
        tiles.join(",")
    );
    w.visual.simulate_resize(size(px(1000.), px(600.)));
    code.shows(&page, &mut w.visual);
    w.settles();
    let mut top_after = |lines: f32| {
        w.visual.update(|window, cx| {
            let turn = ScrollEvent {
                position: point(px(800.), px(300.)),
                delta: ScrollDelta::Lines(point(0., lines)),
                ..ScrollEvent::default()
            };
            window.dispatch_event(turn.to_platform_input(), cx);
        });
        w.settles();
        testing::by_id(&mut w.visual, "plugin-tiles").bounds().top()
    };
    let tops = [0., -3., -3., 3., 3.].map(&mut top_after);
    assert!(tops[1] < tops[0] - px(20.) && tops[2] < tops[1] - px(20.), "{tops:?}");
    assert_eq!((tops[3], tops[4]), (tops[1], tops[0]));
}

#[gpui_kit::test]
fn files_are_dropped_on_a_page_that_takes_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    let page = r#"["Drop something here",
        {"id": "sign", "dropped": {"label": "Add a sticker", "types": ["svg"], "press": "sticks"}},
        {"id": "read", "dropped": {"label": "Read it", "types": ["json", "png"], "press": "reads"}}]"#;
    code.shows(page, &mut w.visual);
    w.settles();
    let drops = |names: &[&str], w: &mut World| {
        let files: Vec<PathBuf> = names.iter().map(|name| format!("C:\\x\\{name}").into()).collect();
        let position = testing::by_id(&mut w.visual, "plugin-page").bounds().center();
        let paths = ExternalPaths(files.into());
        for event in [
            FileDropEvent::Entered { position, paths },
            FileDropEvent::Pending { position },
            FileDropEvent::Submit { position },
        ] {
            w.visual
                .update(|window, cx| window.dispatch_event(PlatformInput::FileDrop(event), cx));
            w.settles();
        }
    };
    drops(&["notes.txt"], &mut w);
    assert_eq!(code.pressed(), [""; 0], "it takes no such files");
    drops(&["notes.txt", "sea.PNG", "dusk.json"], &mut w);
    assert_eq!(code.pressed(), ["reads"]);
    let dropped: Vec<PathBuf> = vec!["C:\\x\\sea.PNG".into(), "C:\\x\\dusk.json".into()];
    assert_eq!(code.dropped(), dropped);
    // One thing after another.
    drops(&["fox.svg"], &mut w);
    assert_eq!(code.pressed(), ["reads"]);
    code.ends(Ok(()), &mut w.visual);
    w.settles();
    drops(&["fox.svg"], &mut w);
    assert_eq!(code.pressed(), ["reads", "sticks"]);
}

#[gpui_kit::test]
fn a_plugin_changes_the_look_and_hears_who_else_does(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    let before = w.now(&code);
    assert!(!before.is_dark);
    let harbor = theme(r##"{"corners": "round", "light": {"accent": "#0f766e"}}"##);
    w.wears(&code, &harbor, Some(true));
    let now = w.now(&code);
    assert!(now.is_dark && now.theme.style == harbor.style);
    assert_eq!(code.pressed(), [""; 0], "it knows what it did itself");
    let is_kept = |cx: &App| cx.global::<Kept>().before.as_ref().map(|before| before.style.clone());
    let kept = w.visual.update(|_, cx| is_kept(cx));
    assert_eq!(
        kept.as_ref(),
        Some(&before.theme.style),
        "the look before it can be brought back"
    );
    w.visual
        .update(|_, cx| state::update(cx, |s| s.style.corners = Corners::Square));
    w.settles();
    assert_eq!(code.pressed(), ["look"]);
}

#[gpui_kit::test]
fn a_plugin_asks_glint_for_themes_and_colors(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    let harbor = theme(r##"{"light": {"accent": "#0f766e"}}"##);
    let ask = LookAsk::Colors {
        theme: Box::new(harbor.clone()),
        dark: false,
        page: 1,
    };
    let LookAnswer::Colors(colors) = w.asks(&code, ask) else {
        panic!("colors")
    };
    assert_eq!(Some(colors["accent"]), harbor.style.light.accent);
    assert!(
        ["sheet", "driveBar", "patternColor", "weatherColor", "pink"]
            .iter()
            .all(|name| colors.contains_key(name))
    );
    let away = |of: &str| colors[of].middle().contrast(colors["sheet"].middle());
    assert!(
        away("line") < 2. && away("text") > 10.,
        "a line is as faint as it is seen"
    );
    let LookAnswer::Options(options) = w.asks(&code, LookAsk::Options { page: 1 }) else {
        panic!("options")
    };
    assert!(
        options
            .iter()
            .any(|option| option.id == "corners" && option.section == "corners")
    );
    let save = |name: &str, over| LookAsk::Save {
        theme: Box::new(ThemeFile {
            name: name.into(),
            ..harbor.clone()
        }),
        over,
        page: 1,
    };
    for (over, name) in [(false, "Harbor"), (false, "Harbor 2"), (true, "Harbor")] {
        assert_eq!(w.asks(&code, save("Harbor", over)), LookAnswer::Text(name.into()));
    }
    let LookAnswer::Themes(saved) = w.asks(&code, LookAsk::Saved { page: 1 }) else {
        panic!("themes")
    };
    assert_eq!(saved.len(), 2);
}

#[gpui_kit::test]
fn a_part_of_the_window_is_pointed_at(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    let answer = w.begins_to_ask(&code, LookAsk::Point { page: 1 });
    assert!(has_id(&mut w.visual, "look-pointing"));
    press(&mut w.visual, "escape");
    let told = w.visual.foreground_executor().block_test(answer);
    assert_eq!(told, Some(Ok(LookAnswer::Nothing)));
    assert!(!has_id(&mut w.visual, "look-pointing"));
    assert_eq!(*w.closed.borrow(), 0, "the page stays");
}

#[gpui_kit::test]
fn a_page_goes_on_out_of_sight_for_as_long_as_an_agent_is_at_work(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    let works = |agent| *lock(&code.at_work) = agent;
    works(Some("Claude Code"));
    let page = w.goes_aside();
    assert_eq!(*lock(&code.sights), [false]);
    assert!(!has_id(&mut w.visual, "plugin-beside"));
    assert!(
        w.has("Show") && w.has("Stop"),
        "it says who is at work, and what can be done"
    );
    // However long that takes.
    for _ in 0..90 {
        w.passes(Duration::from_mins(1));
    }
    assert!(w.has("Stop") && !code.is_over() && *w.closed.borrow() == 0);
    works(None);
    w.passes(Duration::from_secs(2));
    assert_eq!(testing::notices(&mut w.visual), 0, "nobody is at work any more");
    w.passes(Duration::from_mins(4));
    assert_eq!(*w.closed.borrow(), 0, "they may want to see what came of it");
    w.passes(Duration::from_mins(1));
    assert_eq!(*w.closed.borrow(), 1);
    drop(page);
    w.settles();
    assert!(code.is_over());
}

#[gpui_kit::test]
fn the_notice_of_a_page_out_of_sight_leads_back_to_it_or_stops_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    *lock(&code.at_work) = Some("Claude Code");
    let page = w.goes_aside();
    w.presses("Stop");
    assert_eq!(*w.closed.borrow(), 1);
    w.presses("Show");
    assert!(
        w.window.read_with(&w.visual, |window, _| window.page.is_some()),
        "the window is asked for it"
    );
    // It is this one that the window shows again.
    w.window
        .update(&mut w.visual, |window, _| window.page = Some(page.clone()));
    w.visual
        .update(|window, cx| page.update(cx, |page, cx| page.comes_back(window, cx)));
    w.passes(Duration::ZERO);
    assert_eq!(*lock(&code.sights), [false, true]);
    assert_eq!(testing::notices(&mut w.visual), 0);
    assert!(has_id(&mut w.visual, "plugin-beside"));
    // The keyboard is on it.
    press(&mut w.visual, "ctrl-z");
    assert_eq!(code.pressed(), ["back"]);
}

#[gpui_kit::test]
fn what_the_code_says_out_of_sight_stays_and_leads_back_to_the_page(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    let says = |w: &mut World| {
        lock(&code.news).notice = Some("The theme is there".into());
        code.says(Event::News, &mut w.visual);
        w.settles();
    };
    says(&mut w);
    assert!(
        testing::notices(&mut w.visual) == 1 && !w.has("Show"),
        "they see the page"
    );
    w.passes(Duration::from_secs(20));
    assert_eq!(testing::notices(&mut w.visual), 0);
    let page = w.goes_aside();
    says(&mut w);
    says(&mut w);
    w.passes(Duration::from_secs(20));
    assert!(testing::notices(&mut w.visual) == 1 && w.has("Show"));
    w.presses("Show");
    assert_eq!(testing::notices(&mut w.visual), 0);
    assert!(w.window.read_with(&w.visual, |window, _| window.page.is_some()));
    // They can come back to it another way too.
    says(&mut w);
    w.visual
        .update(|window, cx| page.update(cx, |page, cx| page.comes_back(window, cx)));
    w.passes(Duration::ZERO);
    assert_eq!(testing::notices(&mut w.visual), 0);
}

#[gpui_kit::test]
fn a_page_with_nobody_at_work_gives_way_without_a_word(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    let page = w.window.read_with(&w.visual, |window, _| window.page.clone());
    let page = page.expect("there is one");
    let gives_way = |w: &mut World| {
        w.visual
            .update(|window, cx| page.update(cx, |page, cx| page.gives_way(window, cx)));
        w.settles();
        testing::notices(&mut w.visual)
    };
    assert_eq!(gives_way(&mut w), 0);
    *lock(&code.at_work) = Some("Claude Code");
    assert_eq!(gives_way(&mut w), 1);
    assert!(w.has("Show"));
}
