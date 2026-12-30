//! The map by what is taken up on the disk (#167): the choice beside the colors, the two kinds of maps kept apart, the
//! menu of an item, and an index that still reads what the drive's files take up.

use super::model::Pace;
use super::*;
use crate::explorer::fake::indexed;
use crate::state;

/// The maps of `C:\data` and of its photos as `engine` makes them, by size and by what they take up on the disk.
fn both(engine: UsageEngine) -> Fake {
    let by_size = [data_map(engine), photos_map(engine)];
    let by_disk = by_size.clone().map(on_disk);
    Fake::with(by_size.into_iter().chain(by_disk).collect())
}

impl Env {
    /// Has Settings say what is taken up on the disk, or not.
    fn say_on_disk(&mut self, on: bool) {
        self.visual
            .update(|_, cx| state::update(cx, |settings| settings.say_on_disk(on)));
        self.settle();
    }

    /// The index has the drive.
    fn index_the_drive(&mut self) {
        self.explorer
            .update(&mut self.visual, |e, cx| e.set_search_index(Some(indexed(&["C:"])), cx));
    }

    /// Picks what the tiles go by.
    fn choose(&mut self, sizes: SizedBy) {
        self.click(match sizes {
            SizedBy::Length => "disk-usage-sizes-0",
            SizedBy::Disk => "disk-usage-sizes-1",
        });
    }

    fn wait_for(&mut self, sizes: SizedBy) {
        self.settle_until("the map by the sizes chosen", |env| {
            let live = env.view.read_with(&env.visual, |view, cx| {
                view.live(cx).map(|drawn| drawn.shown.map.sized_by)
            });
            live == Some(sizes)
        });
    }

    /// What was asked for: the folders, and the sizes their maps were to go by.
    fn asked_for(&self) -> Vec<(String, SizedBy)> {
        let asked = self.fake.asked().into_iter();
        asked
            .map(|ask| (ask.folder.text().into_owned(), ask.sized_by))
            .collect()
    }

    fn line(&mut self) -> String {
        let tab = self.tab;
        let line = self.visual.update(|_, cx| status(cx, tab));
        line.map(|line| line.text.to_string()).unwrap_or_default()
    }
}

#[gpui_kit::test]
fn a_map_goes_by_what_is_taken_up_on_the_disk_where_settings_have_it_said(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, both(UsageEngine::Pdu));
    env.show_map();
    assert_eq!(env.role_of("Map by"), None, "Settings doesn't have it said");
    env.say_on_disk(true);
    assert_eq!(env.role_of("Map by"), Some(Role::RadioGroup));
    assert_eq!(env.role_of("Size on disk"), Some(Role::RadioButton));
    let data = |sizes| ("C:\\data".to_string(), sizes);
    assert_eq!(env.asked_for(), [data(SizedBy::Length)], "the map stays as it is");
    env.choose(SizedBy::Disk);
    env.wait_for(SizedBy::Disk);
    assert_eq!(env.asked_for(), [data(SizedBy::Length), data(SizedBy::Disk)]);
    assert_eq!(env.fake.asked()[1].since, None, "what grew is known by size only");
    let line = env.line();
    assert!(line.starts_with("Glint · mapped 500 B on disk in "), "{line}");
    // Both are kept to show again.
    env.choose(SizedBy::Length);
    env.wait_for(SizedBy::Length);
    let line = env.line();
    assert!(line.starts_with("pdu · mapped 1000 B in "), "{line}");
    env.choose(SizedBy::Disk);
    env.wait_for(SizedBy::Disk);
    assert_eq!(env.asked_for().len(), 2);
    // Switched off in Settings while it shows.
    env.say_on_disk(false);
    env.wait_for(SizedBy::Length);
    assert_eq!(env.role_of("Map by"), None);
}

#[gpui_kit::test]
fn a_tab_behind_takes_the_sizes_chosen_once_it_is_on_screen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, both(UsageEngine::Pdu));
    env.say_on_disk(true);
    env.show_map();
    let first = env.tab;
    env.explorer.update(&mut env.visual, |e, cx| {
        e.new_tab(Some(Location::parse("C:\\data\\photos")), cx);
    });
    env.settle();
    env.tab = env.explorer.read_with(&env.visual, |e, _| e.pane_tab_id(0));
    env.show_map();
    env.choose(SizedBy::Disk);
    env.wait_for(SizedBy::Disk);
    let photos = |sizes| ("C:\\data\\photos".to_string(), sizes);
    assert_eq!(env.asked_for()[1..], [photos(SizedBy::Length), photos(SizedBy::Disk)]);
    env.explorer.update(&mut env.visual, |e, cx| e.activate_tab(first, cx));
    env.tab = first;
    env.wait_for(SizedBy::Disk);
    assert_eq!(env.asked_for()[3..], [("C:\\data".to_string(), SizedBy::Disk)]);
}

/// A map by what is taken up on the disk doesn't have the items' own sizes, which their menu tells and goes by.
#[gpui_kit::test]
fn the_menu_of_an_item_has_its_own_size_whatever_the_map_goes_by(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, both(UsageEngine::Pdu));
    env.say_on_disk(true);
    env.show_map();
    env.choose(SizedBy::Disk);
    env.wait_for(SizedBy::Disk);
    let asked_of = |env: &Env| -> Vec<(String, u64)> {
        let events = std::mem::take(&mut *env.events.borrow_mut());
        let [DiskUsageEvent::ItemMenu { entries, .. }] = events.as_slice() else {
            panic!("one item menu, got {events:?}")
        };
        entries.iter().map(|entry| (entry.name.clone(), entry.size)).collect()
    };
    env.right_click_node("C:\\data\\photos\\b.jpg");
    assert_eq!(asked_of(&env), [("b.jpg".to_string(), 250)]);
    env.right_click_node("C:\\data\\movie.mp4");
    env.events.borrow_mut().clear();
    env.view.update(&mut env.visual, DiskUsage::keyboard_menu);
    env.settle();
    assert_eq!(asked_of(&env), [("movie.mp4".to_string(), 250)]);
}

#[gpui_kit::test]
fn an_index_that_still_reads_the_disk_says_so_after_a_moment_and_can_be_stopped(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = both(UsageEngine::Index);
    let mut env = setup(cx, false, fake.clone());
    env.index_the_drive();
    env.say_on_disk(true);
    env.show_map();
    fake.hold("C:\\data");
    env.choose(SizedBy::Disk);
    let run = env.run().expect("a run");
    assert_eq!((run.engine, run.pace), (UsageEngine::Index, Pace::Quick));
    assert!(
        !env.has("Stop"),
        "it mostly answers at once, and the map before stays meanwhile"
    );
    env.visual.executor().advance_clock(model::PATIENCE);
    env.settle();
    assert_eq!(env.role_of("Mapping “data”…"), Some(Role::Status));
    assert_eq!(env.line(), "index · mapping…");
    env.click("disk-usage-stop");
    env.settle_until("stopped", |env| env.run().is_some_and(|run| !run.running));
    assert_eq!(env.role_of("Measuring stopped."), Some(Role::Status));
    // The map by size is there at once.
    fake.release("C:\\data");
    env.choose(SizedBy::Length);
    env.wait_for(SizedBy::Length);
}

#[gpui_kit::test]
fn a_service_too_old_for_sizes_on_disk_is_still_expected_to_map_by_size(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let measured = UsageMap {
        service_too_old: true,
        ..on_disk(data_map(UsageEngine::Pdu))
    };
    let fake = Fake::with(vec![
        data_map(UsageEngine::Index),
        measured,
        photos_map(UsageEngine::Index),
        on_disk(photos_map(UsageEngine::Pdu)),
    ]);
    let mut env = setup(cx, false, fake.clone());
    env.index_the_drive();
    env.say_on_disk(true);
    env.show_map();
    assert_eq!(env.role_of("Update instant search"), None);
    env.choose(SizedBy::Disk);
    env.wait_for(SizedBy::Disk);
    assert_eq!(env.role_of("Update instant search"), Some(Role::Button));
    fake.hold("C:\\data\\photos");
    env.go("C:\\data\\photos");
    env.settle_until("its part of the map before", |env| {
        env.run().is_some_and(|run| run.preview)
    });
    let run = env.run().expect("a run");
    assert_eq!((run.engine, run.pace), (UsageEngine::Glint, Pace::Slow));
    assert_eq!(env.line(), "Glint · measuring…");
    env.choose(SizedBy::Length);
    let run = env.run().expect("a run");
    assert_eq!((run.engine, run.pace), (UsageEngine::Index, Pace::Quick));
    fake.release("C:\\data\\photos");
    env.wait_for(SizedBy::Length);
}

#[gpui_kit::test]
fn a_folder_that_takes_up_nothing_on_the_disk_isnt_called_empty(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let nothing = UsageMap {
        sized_by: SizedBy::Disk,
        ..build_map("C:\\data", UsageEngine::Glint, &[("data", true, 0., NO_PARENT, 0.)])
    };
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Pdu), nothing]));
    env.say_on_disk(true);
    env.show_map();
    // What grew comes from instant search, which can be turned on for a map by size.
    env.view
        .update(&mut env.visual, |view, cx| view.set_mode(ColorMode::Growth, cx));
    env.settle();
    assert_eq!(env.role_of("Turn on instant search"), Some(Role::Button));
    env.choose(SizedBy::Disk);
    env.wait_for(SizedBy::Disk);
    let said = "Nothing in this folder takes up space on the disk.";
    assert_eq!(env.role_of(said), Some(Role::Status));
    assert_eq!(env.role_of("Turn on instant search"), None);
}

#[gpui_kit::test]
fn the_choice_of_sizes_is_whole_however_narrow_the_map_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, both(UsageEngine::Pdu));
    env.say_on_disk(true);
    env.show_map();
    for (wide, named, picker) in [(640., true, true), (400., true, false), (240., false, false)] {
        env.visual.simulate_resize(size(px(wide), px(600.)));
        // The first frame tells how wide the map is.
        env.has("Free up space");
        let has = ["disk-usage-folder", "disk-usage-sizes", "disk-usage-on-disk"].map(|id| env.has_id(id));
        assert_eq!(has, [named, picker, !picker], "{wide}");
        let button = testing::bounds_of(&mut env.visual, "disk-usage-free-up");
        assert!(button.right() <= px(wide), "{wide}: {button:?}");
    }
    env.click("disk-usage-on-disk");
    env.wait_for(SizedBy::Disk);
    env.click("disk-usage-on-disk");
    env.wait_for(SizedBy::Length);
}

#[test]
fn a_maps_words_say_on_disk_where_it_goes_by_that() {
    let _guard = testing::lock();
    let map = on_disk(data_map(UsageEngine::Index));
    let photos = words::tooltip_lines(&map, None, 1, false, false);
    assert_eq!(photos[2].text.to_string(), "300 B on disk · 60% · Folder");
}
