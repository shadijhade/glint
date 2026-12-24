//! Thumbnails that plugins draw.

use super::{Fake, answer, none, service, want};
use crate::components::file_grid::thumbnail::{
    Look, Origin, Thumbnail, Thumbnails, Want, come_back, draw_anew, refresh,
};
use crate::explorer::fake::file;
use crate::explorer::{ExplorerEvent, TabId, explorer};
use crate::kit::prelude::*;
use crate::persistence;
use crate::plugins::fake::{self as plugins, Asked, Sends};
use crate::plugins::look_again;
use crate::testing;
use glint_core::plugins::{Error, Stopped};
use glint_model::plugins::Agreed;
use glint_model::store::AppState;
use gpui_kit::VisualTestContext;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

const MODELS: &str = r#"{"name": "Models", "main": "main.js", "thumbnails": [{"call": "look", "types": ["stl"]}]}"#;

/// The service over a source, with the plugin "Models" beside it, and a view.
struct Rig {
    cx: VisualTestContext,
    service: Entity<Thumbnails>,
    source: Rc<Fake>,
    plugins: Arc<plugins::Fake>,
}

/// One that may draw STL files.
fn rig(cx: &mut TestAppContext) -> Rig {
    let source = Rc::new(Fake::default());
    let (mut cx, service) = service(cx, &source);
    let plugins = plugins::fake(&[("models", MODELS)]);
    cx.update(|_, cx| {
        let app = AppState {
            allowed_plugins: BTreeMap::from([("models".to_owned(), Agreed::default())]),
            ..AppState::default()
        };
        persistence::init_with(cx, app);
        plugins.install(cx);
    });
    cx.run_until_parked();
    Rig {
        cx,
        service,
        source,
        plugins,
    }
}

fn path(name: &str) -> String {
    format!(r"C:\x\{name}")
}

impl Rig {
    /// The view numbered so shows exactly the files of these names, in the tab of the same number.
    fn shows(&mut self, view: u64, names: &[&str]) {
        let wants = names.iter().map(|name| want(&path(name))).collect();
        self.service.update(&mut self.cx, |service, cx| {
            service.show(EntityId::from(view), &format!("tab{view}"), wants, cx);
        });
        self.cx.run_until_parked();
    }

    /// The names of the files that the source was asked about since this was asked last.
    fn asked(&self) -> Vec<String> {
        let asked = std::mem::take(&mut *self.source.asked.borrow_mut());
        asked.iter().map(|ask| ask.path.replace(r"C:\x\", "")).collect()
    }

    /// The file that the plugin is asked about, whose turn it is, and who waits for the picture.
    fn next(&self) -> Option<(String, Sends<Option<Thumbnail>>)> {
        let Asked::Thumbnail(path, side, sends) = self.plugins.next_list()? else {
            panic!("it is asked for thumbnails");
        };
        assert_eq!(side, 96);
        let name = path.file_name().expect("a name").to_str().expect("one in Unicode");
        Some((name.to_owned(), sends))
    }

    /// The plugin gives this `answer` about the file of this name, whose turn it is.
    fn says(&mut self, name: &str, answer: Result<Option<Thumbnail>, Error>) {
        let (asked, sends) = self.next().expect("it is asked");
        assert_eq!(asked, name);
        assert!(sends.try_send(answer).is_ok(), "somebody waits for {name}");
        self.cx.run_until_parked();
    }

    /// It draws that file, `wide` pixels wide.
    fn draws(&mut self, name: &str, wide: u32) {
        let picture = answer(wide, 8, [1, 2, 3, 255], true, Origin::Made);
        self.says(name, Ok(Some(picture)));
    }

    /// It does, from what lies beside the file too.
    fn draws_from_others(&mut self, name: &str, wide: u32) {
        let picture = answer(wide, 8, [1, 2, 3, 255], false, Origin::Made);
        self.says(name, Ok(Some(picture)));
    }

    /// The folder in the first tab is listed, or the `same` one again.
    fn lists(&mut self, same: bool) {
        let tab = TabId(1);
        let listed = ExplorerEvent::ListingChanged { tab, same };
        self.cx.update(|_, cx| explorer(cx).update(cx, |_, cx| cx.emit(listed)));
        self.cx.run_until_parked();
    }

    /// The person comes back to the window.
    fn comes_back(&mut self) {
        self.cx.update(|_, cx| come_back(cx));
        self.cx.run_until_parked();
    }

    /// How wide the picture of the file of this name is, if it has one.
    fn wide(&self, name: &str) -> Option<f32> {
        let entry = file(r"C:\x", name, 2, 1);
        match self
            .service
            .read_with(&self.cx, |service, _| service.look(&entry, 96., 1.))
        {
            Look::Picture(drawn) => Some(drawn.width),
            _ => None,
        }
    }

    /// The plugins there are now are read.
    fn reads(&mut self) {
        self.cx.update(|_, cx| look_again(cx));
        self.cx.run_until_parked();
    }
}

#[gpui_kit::test]
fn a_plugin_draws_the_files_that_it_is_for(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx);
    rig.service
        .update(&mut rig.cx, |service, cx| service.time("tab1", "x", cx));
    rig.shows(1, &["boat.STL", "photo.jpg"]);
    assert_eq!(rig.asked(), ["photo.jpg"]);
    rig.draws("boat.STL", 16);
    assert_eq!((rig.wide("boat.STL"), rig.asked()), (Some(16.), Vec::new()));
    let made = rig
        .service
        .read_with(&rig.cx, |service, _| service.run("tab1").map(|run| run.made));
    assert_eq!(made, Some(1), "the status bar counts it");
}

#[gpui_kit::test]
fn a_file_that_the_plugin_has_nothing_for_is_drawn_as_without_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx);
    let of_windows = answer(24, 8, [1, 2, 3, 255], true, Origin::Cache);
    rig.source
        .answers
        .borrow_mut()
        .insert(path("empty.stl"), of_windows.clone());
    rig.source.answers.borrow_mut().insert(path("broken.stl"), of_windows);
    rig.shows(1, &["empty.stl", "broken.stl"]);
    assert_eq!(rig.asked(), [""; 0]);
    rig.says("empty.stl", Ok(None));
    rig.says("broken.stl", Err(Error::Stopped(Stopped::Said("no model".into()))));
    assert_eq!(rig.asked(), ["empty.stl", "broken.stl"]);
    assert_eq!((rig.wide("empty.stl"), rig.wide("broken.stl")), (Some(24.), Some(24.)));
}

/// Its code does one thing after another, and what isn't on this PC would have to come here first.
#[gpui_kit::test]
fn a_plugin_is_asked_about_what_is_in_sight_and_on_this_pc(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx);
    let far = Want {
        is_here: false,
        ..want(&path("far.stl"))
    };
    rig.service.update(&mut rig.cx, |service, cx| {
        service.prefetch("tab1", vec![want(&path("later.stl"))], cx);
        service.show(EntityId::from(1u64), "tab1", vec![far], cx);
    });
    rig.cx.run_until_parked();
    assert_eq!(rig.asked(), ["far.stl"]);
    assert!(rig.next().is_none());
}

#[gpui_kit::test]
fn a_plugin_stops_drawing_what_has_scrolled_away(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx);
    rig.shows(1, &["boat.stl", "ship.stl"]);
    rig.shows(2, &["ship.stl"]);
    rig.shows(1, &[]);
    let (boat, ship) = (rig.next().expect("asked"), rig.next().expect("asked"));
    assert_eq!((boat.0.as_str(), boat.1.is_closed()), ("boat.stl", true));
    assert_eq!((ship.0.as_str(), ship.1.is_closed()), ("ship.stl", false));
    assert_eq!(rig.asked(), [""; 0]);
}

/// Plugins are read a moment after Glint has begun, and come and go at any time.
#[gpui_kit::test]
fn files_are_drawn_anew_when_another_has_the_word_on_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx);
    rig.plugins.loses("models");
    rig.reads();
    rig.shows(1, &["hidden.stl"]);
    rig.shows(1, &["boat.stl", "photo.jpg"]);
    assert_eq!(rig.asked(), ["hidden.stl", "boat.stl", "photo.jpg"]);

    rig.plugins.has("models", MODELS);
    rig.reads();
    rig.draws("boat.stl", 16);
    assert_eq!(rig.wide("boat.stl"), Some(16.));
    assert!(rig.next().is_none(), "nobody sees the other one");
    rig.shows(1, &["hidden.stl", "boat.stl"]);
    rig.draws("hidden.stl", 16);
    assert_eq!(rig.asked(), [""; 0]);

    // A picture stays until the one that takes its place is there.
    rig.source.held_back.borrow_mut().insert(path("boat.stl"));
    rig.plugins.loses("models");
    rig.reads();
    assert_eq!(rig.asked(), ["hidden.stl", "boat.stl"]);
    assert_eq!((rig.wide("hidden.stl"), rig.wide("boat.stl")), (None, Some(16.)));
}

#[gpui_kit::test]
fn files_are_drawn_anew_when_somebody_changes_the_plugin(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx);
    rig.shows(1, &["boat.stl", "ship.stl", "photo.jpg"]);
    rig.draws("boat.stl", 16);
    assert_eq!(rig.asked(), ["photo.jpg"]);
    let (_, ship) = rig.next().expect("it is asked");
    rig.cx.update(|_, cx| draw_anew("models", cx));
    rig.cx.run_until_parked();
    assert!(ship.is_closed(), "the code from before isn't waited for");
    rig.draws("boat.stl", 32);
    rig.draws("ship.stl", 32);
    assert_eq!((rig.wide("boat.stl"), rig.wide("ship.stl")), (Some(32.), Some(32.)));
    assert_eq!(rig.asked(), [""; 0]);
}

/// A folder can change all the time, and the code of a plugin takes a while.
#[gpui_kit::test]
fn a_picture_of_other_files_too_is_drawn_anew_once_somebody_comes_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx);
    rig.shows(1, &["boat.stl", "ship.stl"]);
    rig.draws_from_others("boat.stl", 16);
    rig.draws("ship.stl", 16);
    rig.comes_back();
    assert!(rig.next().is_none(), "nothing has changed there");
    rig.lists(true);
    assert!(rig.next().is_none(), "nobody has come back");
    rig.comes_back();
    rig.draws_from_others("boat.stl", 32);
    assert!(rig.next().is_none(), "the other is as its file is");
    assert_eq!((rig.wide("boat.stl"), rig.wide("ship.stl")), (Some(32.), Some(16.)));
    rig.comes_back();
    assert!(rig.next().is_none());
}

#[gpui_kit::test]
fn a_picture_of_other_files_too_is_drawn_anew_as_its_folder_is_opened_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx);
    rig.shows(1, &["boat.stl", "ship.stl"]);
    rig.draws_from_others("boat.stl", 16);
    rig.draws("ship.stl", 16);
    rig.shows(1, &["ship.stl"]);
    rig.shows(1, &["boat.stl"]);
    assert!(rig.next().is_none(), "it has only scrolled away");
    // Another folder comes, while this one is in another pane too.
    rig.shows(2, &["boat.stl"]);
    rig.lists(false);
    rig.shows(1, &[]);
    rig.shows(1, &["boat.stl"]);
    assert!(rig.next().is_none());
    rig.shows(1, &[]);
    rig.shows(2, &[]);
    rig.lists(false);
    rig.shows(1, &["boat.stl", "ship.stl"]);
    rig.draws("boat.stl", 32);
    assert!(rig.next().is_none());
}

#[gpui_kit::test]
fn a_plugin_is_asked_again_for_what_it_had_nothing_for(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx);
    rig.shows(1, &["boat.stl", "photo.jpg"]);
    rig.says("boat.stl", Ok(None));
    assert_eq!(rig.asked(), ["photo.jpg", "boat.stl"]);
    rig.cx.update(|_, cx| refresh(cx));
    rig.cx.run_until_parked();
    rig.draws("boat.stl", 16);
    assert_eq!((rig.wide("boat.stl"), rig.asked()), (Some(16.), Vec::new()));
}

/// Each time that can take as long as the code of a plugin may.
#[gpui_kit::test]
fn a_plugin_that_gives_no_answer_isnt_asked_for_ever(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx);
    let late = || Err(Error::Stopped(Stopped::Late));
    rig.shows(1, &["1.stl", "2.stl", "3.stl", "4.stl", "5.stl", "6.stl"]);
    rig.says("1.stl", late());
    rig.draws("2.stl", 16);
    rig.says("3.stl", late());
    rig.says("4.stl", late());
    assert_eq!(rig.asked(), ["1.stl", "3.stl", "4.stl"]);
    rig.says("5.stl", late());
    assert_eq!(rig.asked(), ["5.stl", "6.stl"], "the third in a row was the last");
    assert!(rig.next().expect("it was asked").1.is_closed());
    assert_eq!(rig.wide("2.stl"), Some(16.), "what it has drawn stays");
    // It may do better in another folder.
    rig.service
        .update(&mut rig.cx, |service, cx| service.forget_lane("tab1", cx));
    rig.shows(1, &["7.stl"]);
    rig.draws("7.stl", 16);
}

#[gpui_kit::test]
fn a_plugin_can_draw_what_glint_draws_itself(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx);
    let manifest = MODELS.replace("stl", "svg");
    rig.plugins.has("models", &manifest);
    rig.reads();
    let shows = |rig: &mut Rig, name: &str| {
        let drawing = Want {
            vector: true,
            ..want(&path(name))
        };
        rig.service.update(&mut rig.cx, |service, cx| {
            service.show(EntityId::from(1u64), "tab1", vec![drawing], cx);
        });
        rig.cx.run_until_parked();
    };
    shows(&mut rig, "logo.svg");
    rig.draws("logo.svg", 16);
    shows(&mut rig, "plan.svg");
    rig.says("plan.svg", Ok(None));
    testing::settle(&mut rig.cx, "the drawing", |cx| {
        rig.service.read_with(cx, |service, _| service.held_count() == 2)
    });
    assert_eq!(rig.asked(), [""; 0], "Windows has none of a drawing");
    rig.cx.update(|_, cx| refresh(cx));
    rig.cx.run_until_parked();
    rig.draws("plan.svg", 16);
    assert!(rig.next().is_none(), "the other one is as its file is");
}

/// The tab that asked goes to another folder while a view in another one waits.
#[gpui_kit::test]
fn a_picture_that_two_tabs_wait_for_comes_when_one_of_them_moves_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx);
    rig.source.answers.borrow_mut().insert(path("photo.jpg"), none(false));
    rig.source.held_back.borrow_mut().insert(path("photo.jpg"));
    rig.shows(1, &["photo.jpg"]);
    rig.shows(2, &["photo.jpg"]);
    assert_eq!(rig.asked(), ["photo.jpg"]);
    rig.service
        .update(&mut rig.cx, |service, cx| service.forget_lane("tab1", cx));
    let asked = rig.source.asked.borrow().clone();
    assert_eq!(asked.iter().map(|ask| ask.lane.as_str()).collect::<Vec<_>>(), ["tab2"]);
}
