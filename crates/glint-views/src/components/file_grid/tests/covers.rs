//! Folders that show what is in them: which files stand for a folder, which folders are looked into, and when.

use super::*;
use crate::components::file_grid::covers::PrintSize;
use crate::components::file_grid::folder_picture::PICTURES_LYING;
use crate::components::row_facts::fake::MarksBackend;
use crate::testing::marks;
use glint_model::entries::{FileEntry, attr};
use glint_model::marks::Marks;

/// `C:\x` with a folder of photos, one of notes, and a photo of its own.
fn disk() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\x",
        vec![
            folder("C:\\x", "notes"),
            folder("C:\\x", "trip"),
            file("C:\\x", "own.jpg", 2_000, 1),
        ],
    );
    disk.folder("C:\\x\\notes", vec![file("C:\\x\\notes", "a.txt", 5, 1)]);
    disk.folder(
        "C:\\x\\trip",
        ["3.jpg", "1.jpg", "2.jpg"]
            .map(|name| file("C:\\x\\trip", name, 2_000, 1))
            .into(),
    );
    disk
}

const IN_TRIP: [&str; 3] = ["C:\\x\\trip\\1.jpg", "C:\\x\\trip\\2.jpg", "C:\\x\\trip\\3.jpg"];

/// A source with a picture of each of `paths`, as big as a photo's.
fn pictures(paths: &[&str]) -> Rc<Fake> {
    let fake = plain();
    for path in paths {
        let photo = answer(96, 64, [7, 7, 7, 255], true, Origin::Cache);
        fake.answers.borrow_mut().insert((*path).into(), photo);
    }
    fake
}

/// What was asked of the source, in order.
fn asked(fake: &Fake) -> Vec<String> {
    fake.asked.borrow().iter().map(|ask| ask.path.clone()).collect()
}

/// Whether a folder in the window is drawn in the color of the label Red.
fn has_a_red_folder(visual: &mut VisualTestContext) -> bool {
    testing::has_id(visual, labeled_in(theme::label_tone(0x00ef_4444)))
}

impl Env {
    /// How many pictures stand in the folder on tile `i`.
    fn prints(&mut self, i: usize) -> usize {
        self.frame();
        let scale = self.visual.update(|window, _| window.scale_factor());
        self.grid.read_with(&self.visual, |grid, cx| {
            let rows = grid.drawn.as_ref().expect("the grid was drawn");
            let size = PrintSize {
                square: grid.thumb,
                scale,
            };
            let folder = rows.get(i).expect("a tile");
            grid.covers
                .read(cx)
                .prints(folder, grid.thumbs.read(cx), size, true)
                .len()
        })
    }

    /// Whether tile `i` is drawn as a folder with pictures in it.
    fn is_open(&mut self, i: usize) -> bool {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.try_find(("file-grid-prints", i)).is_some()
        })
    }

    fn rest(&mut self) {
        for _ in 0..4 {
            self.visual.run_until_parked();
            self.frame();
        }
    }
}

#[gpui_kit::test]
fn the_first_pictures_in_a_folder_stand_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = pictures(&IN_TRIP);
    let mut env = env(cx, &disk(), fake.clone());
    env.settle(|env| env.prints(1) == 2);
    // The grid's own picture first, then the first two of the folder's by name: the third isn't asked for.
    assert_eq!(asked(&fake), ["C:\\x\\own.jpg", IN_TRIP[0], IN_TRIP[1]]);
    assert!(env.is_open(1));
    // A folder with no pictures is the plain one, and its tile says what it did.
    assert!(!env.is_open(0));
    assert_eq!(env.tile_names(), ["notes", "trip", "own.jpg"]);
}

/// Issue #140.
#[gpui_kit::test]
fn a_folder_that_was_given_an_icon_shows_it_and_not_its_label_or_pictures_also_in_the_preview(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let trip = "C:\\x\\trip";
    let backend = MarksBackend::with(&[(trip, marks(Some("Red"), &[], None))]);
    marked_tiles::read_from(cx, &backend);
    let disk = disk();
    disk.folder("C:\\x", vec![testing::folder_with_icon("C:\\x", "trip")]);
    testing::give_icon(&disk, trip);
    let mut env = env(cx, &disk, pictures(&IN_TRIP));
    let (mut preview, _) = testing::open_window(&mut env.visual, |_, cx| {
        cx.new(|cx| FolderPicture::new(testing::folder_with_icon("C:\\x", "trip"), rems(8.), cx))
    });
    env.settle(|env| env.prints(0) == 2);
    env.settle(|env| testing::has_given_icon(&mut env.visual) && testing::has_given_icon(&mut preview));
    assert!(!env.is_open(0));
    assert!(!has_a_red_folder(&mut env.visual) && !has_a_red_folder(&mut preview));
    // It was taken off in Windows meanwhile.
    disk.give_icon(trip, None);
    env.explorer.update(&mut env.visual, Explorer::look_again);
    env.settle(|env| env.is_open(0) && has_a_red_folder(&mut env.visual) && has_a_red_folder(&mut preview));
    assert!(!testing::has_given_icon(&mut env.visual) && !testing::has_given_icon(&mut preview));
}

#[gpui_kit::test]
fn a_labeled_folder_with_pictures_in_it_is_open_in_its_labels_color_also_in_the_preview(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let red = marks(Some("Red"), &[], None);
    let backend = MarksBackend::with(&[("C:\\x\\trip", red.clone())]);
    marked_tiles::read_from(cx, &backend);
    let mut env = env(cx, &disk(), pictures(&IN_TRIP));
    let trip = folder("C:\\x", "trip");
    let (mut preview, _) = testing::open_window(&mut env.visual, |_, cx| {
        cx.new(|cx| FolderPicture::new(trip, rems(8.), cx))
    });
    // A search found it before: its row there isn't on screen, and keeps the marks it was drawn with.
    env.visual.update(|_, cx| {
        let facts = row_facts::shared(cx);
        facts.update(cx, |facts, cx| facts.ask_tags_of("find:0", ["C:\\x\\trip"], cx));
    });
    env.settle(|env| env.is_open(1) && has_a_red_folder(&mut env.visual) && has_a_red_folder(&mut preview));
    env.visual
        .update(|_, cx| backend.change("C:\\x\\trip", Marks::default(), cx));
    env.settle(|env| env.is_open(1) && !has_a_red_folder(&mut env.visual) && !has_a_red_folder(&mut preview));
    // Another program labels it: the folder is listed again, and nothing says what changed.
    backend.put("C:\\x\\trip", red);
    env.explorer
        .update(&mut env.visual, |e, cx| e.reload(None, cx))
        .detach();
    env.settle(|env| has_a_red_folder(&mut env.visual) && has_a_red_folder(&mut preview));
}

#[gpui_kit::test]
fn a_file_without_a_picture_gives_its_place_to_the_next(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    // The first has no picture, and the second's is an icon's size.
    let fake = pictures(&IN_TRIP[2..]);
    let icon = answer(16, 16, [7, 7, 7, 255], true, Origin::Cache);
    fake.answers.borrow_mut().insert(IN_TRIP[1].into(), icon);
    let mut env = env(cx, &disk(), fake.clone());
    env.settle(|env| env.prints(1) == 1);
    assert_eq!(asked(&fake), ["C:\\x\\own.jpg", IN_TRIP[0], IN_TRIP[1], IN_TRIP[2]]);
    env.rest();
    assert_eq!(fake.asked.borrow().len(), 4, "nothing is asked for twice");
}

#[gpui_kit::test]
fn a_picture_behind_waits_for_the_one_in_front(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = pictures(&IN_TRIP);
    fake.held_back.borrow_mut().insert(IN_TRIP[0].into());
    let mut env = env(cx, &disk(), fake.clone());
    env.settle(|_| fake.asked.borrow().len() == 3);
    env.rest();
    assert_eq!(
        env.prints(1),
        0,
        "the second one would change places when the first comes"
    );
}

#[gpui_kit::test]
fn folders_on_the_network_are_looked_into_and_links_and_computers_are_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let with = |name: &str, attrs: u32| FileEntry {
        attrs: attr::DIRECTORY | attrs,
        ..folder("C:\\x", name)
    };
    let disk = FakeDisk::new();
    let entries = vec![
        with("cloud", attr::RECALL_ON_DATA_ACCESS),
        with("here", 0),
        with("link", attr::REPARSE_POINT),
        FileEntry {
            path: "\\\\nas".into(),
            ..with("nas", 0)
        },
    ];
    disk.folder("C:\\x", entries);
    disk.folder("\\\\nas\\media", vec![folder("\\\\nas\\media", "films")]);
    let mut env = env(cx, &disk, plain());
    env.settle(|_| !disk.looked_into().is_empty());
    env.rest();
    assert_eq!(disk.looked_into(), [PathBuf::from("C:\\x\\here")]);
    env.go("\\\\nas\\media");
    env.rest();
    assert_eq!(env.tile_names(), ["films"]);
    let films = PathBuf::from("\\\\nas\\media\\films");
    assert_eq!(disk.looked_into().last(), Some(&films));
}

#[gpui_kit::test]
fn a_known_folder_keeps_its_own_picture(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let label = marks(Some("Red"), &[], None);
    marked_tiles::read_from(cx, &MarksBackend::with(&[("C:\\x\\trip", label)]));
    let disk = disk();
    disk.set_known(vec![explorer::KnownFolder {
        id: glint_model::paths::KnownId::Pictures,
        name: "Pictures",
        path: "C:\\x\\trip".into(),
    }]);
    let fake = pictures(&IN_TRIP);
    let mut env = env(cx, &disk, fake.clone());
    let explorer = env.explorer.clone();
    explorer
        .update(&mut env.visual, |e, cx| e.init_explorer(Vec::new(), cx))
        .detach();
    env.settle(|env| {
        let known = |e: &Explorer, _: &App| e.known_id_of(Path::new("C:\\x\\trip")).is_some();
        env.explorer.read_with(&env.visual, known)
    });
    env.go("C:\\x");
    env.rest();
    assert_eq!(env.tile_names(), ["notes", "trip, label Red", "own.jpg"]);
    assert!(!env.is_open(1) && !has_a_red_folder(&mut env.visual));
}

#[gpui_kit::test]
fn folders_are_plain_once_settings_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    disk.folder("C:\\y", vec![folder("C:\\y", "more")]);
    let mut env = env(cx, &disk, pictures(&IN_TRIP));
    let switch = |env: &mut Env, on: bool| {
        env.visual
            .update(|_, cx| state::update(cx, |s| s.grid.folder_pictures = on));
    };
    env.settle(|env| env.is_open(1));
    switch(&mut env, false);
    env.settle(|env| !env.is_open(1));
    let looked_into = disk.looked_into();
    env.go("C:\\y");
    env.rest();
    assert_eq!(env.tile_names(), ["more"]);
    assert_eq!(
        disk.looked_into(),
        looked_into,
        "nothing is looked into for plain folders"
    );
    env.go("C:\\x");
    switch(&mut env, true);
    env.settle(|env| env.is_open(1));
}

/// Issue #119.
#[gpui_kit::test]
fn the_pictures_lie_on_the_folders_front_once_settings_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(), pictures(&IN_TRIP));
    let are_lying = |env: &mut Env| testing::has_id(&mut env.visual, PICTURES_LYING);
    env.settle(|env| env.is_open(1));
    assert!(!are_lying(&mut env), "they stand in its pocket at first");
    env.visual
        .update(|_, cx| state::update(cx, |s| s.grid.pictures_in_front = true));
    env.settle(are_lying);
    assert!(env.is_open(1));
    assert_eq!(env.prints(1), 2);
    assert_eq!(env.tile_names(), ["notes", "trip", "own.jpg"]);
}

#[gpui_kit::test]
fn a_folder_scrolled_past_is_not_looked_into(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\x",
        (0..900).map(|n| folder("C:\\x", &format!("d{n:03}"))).collect(),
    );
    let gate = disk.hold("C:\\x\\d000");
    let mut env = env(cx, &disk, plain());
    env.settle(|_| disk.looked_into().contains(&PathBuf::from("C:\\x\\d001")));
    let shown = disk.looked_into().len();
    assert!(shown < 200, "{shown} folders were looked into for one screen");
    env.click(0);
    env.press("end");
    env.settle(|_| disk.looked_into().contains(&PathBuf::from("C:\\x\\d899")));
    drop(gate);
    env.rest();
    assert!(!disk.looked_into().contains(&PathBuf::from("C:\\x\\d000")));
}

#[gpui_kit::test]
fn a_folder_is_looked_into_again_when_the_listing_is_read_and_not_before(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut env = env(cx, &disk, pictures(&IN_TRIP));
    env.settle(|env| env.prints(1) == 2);
    env.rest();
    assert_eq!(disk.looked_into().len(), 2, "each folder once");
    let own = folder("C:\\x", "trip");
    disk.folder("C:\\x\\trip", vec![file("C:\\x\\trip", "3.jpg", 2_000, 1)]);
    assert_eq!(own.modified, 0);
    env.go("C:\\x\\notes");
    env.go("C:\\x");
    env.settle(|env| env.prints(1) == 1);
}
