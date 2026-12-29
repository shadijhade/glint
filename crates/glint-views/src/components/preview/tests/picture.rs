//! Pictures: how sharp they are held, zooming and moving them, their tools, and the ones nobody can draw.

mod words;

use super::*;
use crate::components::preview::MIN_WIDTH;
use crate::components::preview::look::Look;
use crate::components::preview::picture::{ahead, stet};
use crate::components::preview::trouble::Trouble;
use crate::components::settings::tests::Fake as Installs;
use crate::explorer::{Drive, DriveKind};
use crate::testing::around::{Around, turn_wheel};
use crate::testing::pictures::{png, psd};
use glint_core::postscript;
use gpui_kit::{PinchEvent, ScrollEvent};
use std::sync::LazyLock;
use std::sync::atomic::Ordering;

/// A photo, all black, whose own size is more both ways than the tests' windows have.
static PHOTO: LazyLock<Vec<u8>> = LazyLock::new(|| png(2400, 1800, |_, _| [0, 0, 0, 255]));
const PHOTO_SIZE: Size<f32> = size(2400., 1800.);

/// A picture in the pane.
struct Picture {
    env: Env,
    view: Entity<PictureView>,
}

impl Picture {
    /// Shows `bytes`, the picture file `name`, alone in its folder, in a window so low that a photo in it is drawn on
    /// a fraction of its pixels.
    fn open(cx: &mut TestAppContext, name: &str, bytes: &[u8]) -> Self {
        let mut env = setup(cx);
        env.visual.simulate_resize(size(px(1000.), px(500.)));
        env.open_files("pictures", &[(name, bytes)]);
        env.select(name);
        let view = env.picture();
        Self { env, view }
    }

    /// The photo of the harness's folder, 4 x 2 and of one color.
    fn small(cx: &mut TestAppContext) -> Self {
        let mut env = setup(cx);
        env.select("photo.bmp");
        let view = env.picture();
        Self { env, view }
    }

    fn photo(cx: &mut TestAppContext) -> Self {
        Self::open(cx, "photo.png", &PHOTO)
    }

    fn read<R>(&self, read: impl FnOnce(&PictureView) -> R) -> R {
        self.view.read_with(&self.env.visual, |view, _| read(view))
    }

    /// Where it is drawn, in the window.
    fn placed(&self) -> Bounds<Pixels> {
        self.read(PictureView::placed).expect("it is shown")
    }

    /// The space it has, in the window.
    fn space(&self) -> Bounds<Pixels> {
        self.read(PictureView::space)
    }

    /// How many pixels are held of it, and on how many of the screen's it is drawn: the test window has two to each
    /// logical pixel.
    fn held_and_drawn(&self) -> (Size<f32>, Size<f32>) {
        let (width, height) = self.read(PictureView::held).expect("it is shown");
        let drawn = self.placed().size.map(|side| f32::from(side) * 2.);
        (size(width, height), drawn)
    }

    /// The zoom, as the row under the picture says it.
    fn zoom(&mut self) -> String {
        let level = self.env.visual.update(|window, cx| {
            window.render_frame(cx);
            window.find("preview-zoom-level").label().map(str::to_owned)
        });
        level.expect("it has a name")
    }

    /// Turns the wheel `notches` up at `at` in the window.
    fn wheel(&mut self, at: Point<Pixels>, notches: Point<f32>, modifiers: Modifiers) {
        self.send(&ScrollEvent {
            position: at,
            delta: ScrollDelta::Lines(point(notches.x * 3., notches.y * 3.)),
            modifiers,
            ..ScrollEvent::default()
        });
    }

    fn send(&mut self, event: &(impl Clone + gpui_kit::InputEvent)) {
        self.env
            .visual
            .update(|window, cx| window.dispatch_event(event.clone().to_platform_input(), cx));
        self.rest();
    }

    /// Lets it be read again, if it is, and draws it.
    fn rest(&mut self) {
        self.env.visual.run_until_parked();
        self.env.visual.update(TestWindowExt::render_frame);
    }

    fn press(&mut self, key: &str) {
        self.env.press(key);
        self.rest();
    }

    fn click(&mut self, id: impl Into<ElementId>) {
        self.env.click(id);
        self.rest();
    }

    /// The rows of its menu, which is left open.
    fn menu(&mut self) -> Vec<String> {
        self.click("preview-picture-more");
        self.view.read_with(&self.env.visual, PictureView::menu_labels)
    }

    /// Makes the window so large that the picture's space is `room`.
    fn give_room(&mut self, room: Size<Pixels>) {
        // What else is in the pane may take more or fewer lines at the new size, and then it is made up for that.
        for _ in 0..10 {
            if self.space().size == room {
                return;
            }
            let window = self.env.visual.update(|window, _| window.viewport_size());
            self.env.visual.simulate_resize(window - self.space().size + room);
            // The space is measured by one frame and used by the next.
            testing::frames(&mut self.env.visual);
            self.rest();
        }
        panic!("the picture's space is {:?}, not {room:?}", self.space().size);
    }

    fn give_width(&mut self, width: f32) {
        self.give_room(size(px(width), self.space().size.height));
    }
}

/// Where one of an area's edges is.
type Edge = fn(&Bounds<Pixels>) -> Pixels;

/// Where `at` of the window is in `placed`, as parts of its size.
fn part_of(placed: Bounds<Pixels>, at: Point<Pixels>) -> (f32, f32) {
    let from = at - placed.origin;
    (from.x / placed.size.width, from.y / placed.size.height)
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

#[gpui_kit::test]
fn gif_controls_in_the_pane_and_quick_look_leave_stills_and_space_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let moving = testing::pictures::gif((60, 34), (60, 34), 5, &[]);
    let still = testing::pictures::gif((60, 34), (60, 34), 1, &[]);
    env.open_files("motion", &[("moving.gif", &moving), ("still.gif", &still)]);
    env.select("moving.gif");
    let button = "preview-gif-play";
    assert!(env.has_id(button));
    let label = |env: &mut Env| testing::by_id(&mut env.visual, button).label().unwrap().to_string();
    let initial = label(&mut env);
    assert!(matches!(initial.as_str(), "Play" | "Pause"));
    env.click(button);
    assert_ne!(label(&mut env), initial);
    env.click(button);
    assert_eq!(label(&mut env), initial);
    env.look();
    env.click_in_look(button);
    env.press("space");
    assert!(env.looked_at().is_none());
    env.select("still.gif");
    assert!(!env.has_id(button));
    env.select("moving.gif");
    assert!(env.has_id(button), "reopening should still animate");
}

#[gpui_kit::test]
fn switching_back_or_opening_quick_look_reuses_the_decoded_gif(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let animated = testing::pictures::gif((64, 40), (64, 40), 9, &[]);
    let still = testing::pictures::gif((20, 14), (20, 14), 1, &[]);
    env.open_files("reuse", &[("active.gif", &animated), ("static.gif", &still)]);
    env.select("active.gif");
    assert!(env.has_id("preview-gif-play"));
    // A second disk access would fail. Only the harness's temporary fixture goes away.
    std::fs::remove_file(env.path("active.gif")).expect("remove temporary test file");
    env.look();
    env.click_in_look("preview-gif-play");
    env.press("space");
    env.select("static.gif");
    assert!(!env.has_id("preview-gif-play"));
    env.select("active.gif");
    assert!(
        env.has_id("preview-gif-play"),
        "the cached animation must survive switching away"
    );
}

#[gpui_kit::test]
fn a_picture_is_drawn_here_and_says_its_size(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::small(cx);
    let env = &mut picture.env;
    assert_eq!(env.body(), Some(Body::Picture));
    assert!(env.has("4 × 2 px"));
    let drawn = testing::element(&mut env.visual, "Picture: photo.bmp").expect("the picture is there");
    assert_eq!(drawn.role(), Some(Role::Image));
    assert_eq!(drawn.description(), Some("Zoom 100%, 4 × 2"));
    // Windows' tools for a picture on disk, most used first: BMPs rotate, and are wallpaper. Nothing shows through one,
    // so it has no backdrop to choose.
    for id in [
        "preview-rotate",
        "preview-colors",
        "preview-copy-picture",
        "preview-copy-text",
        "preview-wallpaper",
    ] {
        assert!(env.has_id(id), "{id}");
    }
    assert!(!env.has_id("preview-backdrop"));
}

#[gpui_kit::test]
fn a_photo_is_held_about_as_large_as_it_is_drawn(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::photo(cx);
    let (held, drawn) = picture.held_and_drawn();
    assert!(drawn.width < PHOTO_SIZE.width / 2., "{drawn:?}");
    assert!(
        held.width >= drawn.width && held.width < drawn.width * 2.,
        "{held:?} for {drawn:?}"
    );
    assert!(picture.env.has("2400 × 1800 px"), "its own size is said all the same");
}

/// Bug: a photo read for less room than it has now was read again with the room for a step of the zoom, though it only
/// fits its space. Quick Look begins with what the pane holds of a photo, which is less: a 3000 x 2000 photo was held
/// whole there, in 24 MB where 6 serve, and the GPU had as much again.
#[gpui_kit::test]
fn a_photo_read_for_less_room_is_held_about_as_large_as_it_is_drawn_in_more(cx: &mut TestAppContext) {
    fn held_and_drawn(view: &Entity<PictureView>, env: &Env) -> (Size<f32>, Size<f32>) {
        view.read_with(&env.visual, |picture, _| {
            let (width, height) = picture.held().expect("it is shown");
            let drawn = picture.placed().expect("it is shown").size;
            (size(width, height), drawn.map(|side| f32::from(side) * 2.))
        })
    }
    fn read_for_its_room(view: &Entity<PictureView>, env: &mut Env) -> (Size<f32>, Size<f32>) {
        env.until("it is read for the room it has now", |env| {
            let (held, drawn) = held_and_drawn(view, env);
            held.width >= drawn.width
        });
        env.settle();
        held_and_drawn(view, env)
    }

    let _guard = testing::lock();
    let mut env = setup(cx);
    env.visual.simulate_resize(size(px(300.), px(200.)));
    env.open_files("pictures", &[("photo.png", &PHOTO)]);
    env.select("photo.png");
    let in_pane = env.picture();
    let (small, _) = held_and_drawn(&in_pane, &env);

    env.visual.simulate_resize(size(px(1000.), px(500.)));
    let (held, drawn) = read_for_its_room(&in_pane, &mut env);
    assert!(
        small.width < drawn.width,
        "{small:?} was held, it is drawn on {drawn:?}"
    );
    assert!(held.width < drawn.width * 2., "in the pane: {held:?} for {drawn:?}");

    env.look();
    let looked = env.looked_as::<PictureView>();
    let (held, drawn) = read_for_its_room(&looked, &mut env);
    assert!(
        small.width < drawn.width,
        "{small:?} was held, Quick Look draws it on {drawn:?}"
    );
    assert!(held.width < drawn.width * 2., "in Quick Look: {held:?} for {drawn:?}");
}

#[gpui_kit::test]
fn zooming_in_reads_a_photo_again_and_zooming_out_lets_go_of_that(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::photo(cx);
    let (fitted, _) = picture.held_and_drawn();
    let middle = picture.space().center();
    picture.env.focus(&picture.view);
    picture.press("1");
    assert_eq!(picture.zoom(), "Zoom: 100%");
    assert_eq!(picture.held_and_drawn(), (PHOTO_SIZE, PHOTO_SIZE));
    // There is no more of it to read.
    picture.wheel(middle, point(0., 8.), Modifiers::control());
    assert_eq!(picture.held_and_drawn().0, PHOTO_SIZE);
    picture.press("0");
    assert_eq!(picture.held_and_drawn().0, fitted);
}

/// What is drawn while a photo is read again, and when it can't be any more, is what was there.
#[gpui_kit::test]
fn a_photo_that_is_gone_when_it_is_zoomed_stays_as_sharp_as_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::photo(cx);
    let (fitted, _) = picture.held_and_drawn();
    std::fs::remove_file(picture.env.path("photo.png")).expect("the photo is deleted");
    picture.env.focus(&picture.view);
    picture.press("1");
    picture
        .env
        .until("Windows is asked for it", |env| env.fake.count("thumbnail") > 0);
    let (held, drawn) = picture.held_and_drawn();
    assert_eq!((held, drawn), (fitted, PHOTO_SIZE));
    picture.env.settle();
    assert_eq!(picture.env.fake.count("thumbnail"), 1, "once, not at each frame");
}

#[gpui_kit::test]
fn a_picture_wider_than_the_gpu_takes_is_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let panorama = png(20_000, 8, |_, _| [0, 0, 0, 255]);
    let mut picture = Picture::open(cx, "panorama.png", &panorama);
    let (held, drawn) = picture.held_and_drawn();
    assert!(held.width <= 16_384. && held.width >= drawn.width, "{held:?}");
    assert!(picture.env.has("20000 × 8 px"));
    assert!(drawn.height >= 1., "a line this long doesn't vanish");
}

#[gpui_kit::test]
fn a_drawing_has_its_own_size_and_is_sharp_at_any_other(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let drawing =
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20"/></svg>"#;
    let mut picture = Picture::open(cx, "drawing.svg", drawing.as_bytes());
    assert!(picture.env.has("40 × 20 px"));
    assert_eq!(picture.placed().size, size(px(40.), px(20.)));
    assert_eq!(picture.held_and_drawn(), (size(80., 40.), size(80., 40.)));
    picture.env.focus(&picture.view);
    for _ in 0..4 {
        picture.press("=");
    }
    assert_eq!(picture.zoom(), "Zoom: 400%");
    let (held, drawn) = picture.held_and_drawn();
    assert_eq!(drawn, size(320., 160.));
    assert!(held.width >= drawn.width && held.height >= drawn.height, "{held:?}");
}

#[gpui_kit::test]
fn the_keyboard_zooms_a_photo_and_moves_it_to_its_edges(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::photo(cx);
    let fitted = picture.placed();
    picture.env.tab_to(&picture.view);
    for _ in 0..20 {
        picture.press("=");
    }
    assert_eq!(picture.zoom(), "Zoom: 800%");
    let drawn = testing::element(&mut picture.env.visual, "Picture: photo.png").expect("the picture is there");
    assert_eq!(drawn.description(), Some("Zoom 800%, 2400 × 1800"));
    // An arrow looks further that way: the photo moves the other.
    let before = picture.placed();
    picture.press("right");
    picture.press("shift-down");
    let (after, space) = (picture.placed(), picture.space());
    assert_eq!(after.left(), before.left() - px(48.));
    assert!(
        after.top() < before.top() - space.size.height / 2.,
        "Shift moves it further"
    );
    // It stops at its edges, at its own size sooner than at eight times that.
    picture.press("1");
    let edges: [(_, Edge); 4] = [
        ("shift-left", Bounds::left),
        ("shift-up", Bounds::top),
        ("shift-right", Bounds::right),
        ("shift-down", Bounds::bottom),
    ];
    for (key, edge) in edges {
        for _ in 0..10 {
            picture.press(key);
        }
        assert_eq!(edge(&picture.placed()), edge(&space), "{key}");
    }
    for _ in 0..20 {
        picture.press("-");
    }
    assert_eq!(picture.placed(), fitted, "it is in the middle again");
    picture.press("-");
    assert_eq!(picture.placed(), fitted, "and no smaller than its space");
}

#[gpui_kit::test]
fn the_wheel_zooms_with_ctrl_and_what_is_under_the_pointer_stays_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::photo(cx);
    let middle = picture.space().center();
    // Larger than its space both ways, so that it can be anywhere in it.
    picture.env.focus(&picture.view);
    picture.press("1");
    picture.press("=");
    picture.press("=");
    assert_eq!(picture.zoom(), "Zoom: 200%");
    let at = middle + point(px(120.), px(-40.));
    let before = part_of(picture.placed(), at);
    picture.wheel(at, point(0., 1.), Modifiers::control());
    assert_eq!(picture.zoom(), "Zoom: 240%");
    let after = part_of(picture.placed(), at);
    assert!(
        close(before.0, after.0) && close(before.1, after.1),
        "{before:?}, then {after:?}"
    );
    // So do two fingers on a touchpad, though a key was the last thing pressed and the pointer hasn't moved since.
    picture.press("shift");
    picture.send(&PinchEvent {
        position: at,
        delta: 0.25,
        ..PinchEvent::default()
    });
    assert_eq!(picture.zoom(), "Zoom: 300%");
    let after = part_of(picture.placed(), at);
    assert!(
        close(before.0, after.0) && close(before.1, after.1),
        "{before:?}, then {after:?}"
    );
}

#[gpui_kit::test]
fn the_wheel_without_ctrl_moves_a_zoomed_photo_and_zooms_none(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::photo(cx);
    let fitted = picture.placed();
    let middle = picture.space().center();
    let plain = Modifiers::default();
    picture.wheel(middle, point(0., 1.), plain);
    picture.wheel(middle, point(1., 0.), plain);
    assert_eq!(picture.placed(), fitted, "all of it shows: there is nowhere to move it");
    picture.env.focus(&picture.view);
    picture.press("1");
    let before = picture.placed();
    picture.wheel(middle, point(0., -1.), plain);
    assert_eq!(picture.placed().origin, before.origin - point(px(0.), px(144.)));
    picture.wheel(middle, point(0., 1.), Modifiers::shift());
    assert_eq!(picture.zoom(), "Zoom: 100%");
}

#[gpui_kit::test]
fn the_wheel_goes_on_to_the_pane_once_a_photo_is_at_its_edge(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let env = setup(cx);
    let path = env.dir.join("photo.png");
    std::fs::write(&path, &*PHOTO).expect("the photo is written");
    let entry = testing::entry_of(path.to_str().expect("a plain path"));
    let (mut visual, view, pane) = Around::open(cx, |window, cx| cx.new(|cx| PictureView::new(entry, window, cx)));
    testing::settle(&mut visual, "the photo is read", |visual| {
        view.read_with(visual, |view, _| view.dimensions().is_some())
    });
    let mut left = |notches, modifiers| turn_wheel(&mut visual, &pane, "preview-picture", notches, modifiers);
    assert!(left(-1., Modifiers::default()), "all of the photo shows");
    assert!(!left(12., Modifiers::control()), "it zooms");
    assert!(!left(-1., Modifiers::default()), "it moves");
    for _ in 0..80 {
        left(-1., Modifiers::default());
    }
    assert!(left(-1., Modifiers::default()), "it is at its end");
    // Zooming past the largest is no scroll either.
    assert!(!left(12., Modifiers::control()));
}

#[gpui_kit::test]
fn a_press_takes_hold_of_a_photo_and_two_go_to_its_own_size_and_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::photo(cx);
    let fitted = picture.placed();
    let double_click = |picture: &mut Picture| {
        picture
            .env
            .visual
            .update(|window, cx| window.double_click("preview-picture", cx));
        picture.rest();
    };
    let middle = picture.space().center();
    testing::second_click_at(&mut picture.env.visual, middle);
    picture.rest();
    assert_eq!(picture.placed(), fitted, "the photo had one click");
    double_click(&mut picture);
    assert_eq!(picture.zoom(), "Zoom: 100%");
    let before = picture.placed();
    picture
        .env
        .visual
        .update(|window, cx| window.drag(middle, middle + point(px(-30.), px(20.)), cx));
    picture.rest();
    assert_eq!(picture.placed().origin, before.origin + point(px(-30.), px(20.)));
    // The pointer alone moves nothing once the button is up.
    picture
        .env
        .visual
        .simulate_mouse_move(middle, None, Modifiers::default());
    assert_eq!(picture.placed().origin, before.origin + point(px(-30.), px(20.)));
    double_click(&mut picture);
    assert_eq!(picture.placed(), fitted);
    let focused = picture
        .env
        .visual
        .update(|window, cx| picture.view.focus_handle(cx).is_focused(window));
    assert!(
        !focused,
        "the keyboard stays in the files, where an arrow goes to the next"
    );
}

#[gpui_kit::test]
fn a_photo_stays_fitted_as_its_pane_grows_and_a_zoomed_one_fills_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::photo(cx);
    let narrow_room = size(px(200.), px(300.));
    picture.give_room(narrow_room);
    let narrow = picture.placed();
    assert_eq!(narrow.size.width, px(200.));
    picture.env.focus(&picture.view);
    picture.press("1");
    for _ in 0..20 {
        picture.press("shift-right");
    }
    assert_eq!(picture.placed().right(), picture.space().right());
    picture.give_room(size(px(500.), px(400.)));
    assert_eq!(
        picture.placed().right(),
        picture.space().right(),
        "no gap opens beside it"
    );
    picture.press("0");
    picture.give_room(narrow_room);
    assert_eq!(picture.placed(), narrow);
}

/// A pane whose edge is dragged has another room in each frame, and a picture that is a frame late wobbles beside it.
#[gpui_kit::test]
fn a_photo_fits_its_pane_in_the_very_frame_that_the_pane_is_resized_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::photo(cx);
    picture.give_room(size(px(200.), px(300.)));
    let window = picture.env.visual.update(|window, _| window.viewport_size());
    for wider in [40., 90., 10.] {
        picture.env.visual.simulate_resize(window + size(px(wider), px(0.)));
        picture.env.visual.update(TestWindowExt::render_frame);
        let (placed, space) = (picture.placed(), picture.space());
        assert_eq!(
            (placed.left(), placed.right()),
            (space.left(), space.right()),
            "{wider}"
        );
    }
}

#[gpui_kit::test]
fn the_zoom_keys_work_in_quick_look(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("photo.bmp");
    env.look();
    let picture = env.looked_as::<PictureView>();
    let width = |env: &Env| picture.read_with(&env.visual, |p, _| p.placed().expect("it is shown").size.width);
    assert_eq!(width(&env), px(2.));
    env.press("=");
    env.press("=");
    assert_eq!(width(&env), px(4.));
    env.press("-");
    assert_eq!(width(&env), px(3.));
    env.press("0");
    assert_eq!(width(&env), px(2.));
}

#[gpui_kit::test]
fn the_row_has_the_zoom_the_size_and_then_as_many_tools_as_fit(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::photo(cx);
    for (width, ids) in [
        (
            900.,
            &[
                "preview-fit",
                "preview-dimensions",
                "preview-rotate",
                "preview-wallpaper",
            ][..],
        ),
        (400., &["preview-fit", "preview-dimensions", "preview-rotate"]),
        (224., &["preview-fit"]),
    ] {
        picture.give_width(width);
        for id in ids {
            assert!(picture.env.has_id(id), "{id} at {width}");
        }
    }
    assert!(!picture.env.has_id("preview-dimensions") && !picture.env.has_id("preview-rotate"));
    assert_eq!(
        picture.menu(),
        [
            "Rotate",
            "Colors",
            "Copy picture",
            "Copy text",
            "Wallpaper",
            "Fit to pane",
            "Actual size",
            "Fill the pane"
        ]
    );
    testing::click_label(&mut picture.env.visual, "Fill the pane");
    picture.rest();
    let (placed, space) = (picture.placed(), picture.space());
    assert!(placed.size.width >= space.size.width && placed.size.height >= space.size.height);
    // Narrower still, the zoom is in the menu too.
    picture.give_width(120.);
    assert!(!picture.env.has_id("preview-fit"));
    let rows = picture.menu();
    let zooms = ["Zoom in", "Zoom out", "Fit to pane", "Actual size", "Fill the pane"];
    assert!(rows.ends_with(&zooms.map(str::to_owned)), "{rows:?}");
}

/// The row is measured as it is drawn, so it ends within its space in any language and either direction.
#[gpui_kit::test]
fn the_row_never_outgrows_its_space(cx: &mut TestAppContext) {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    let mut picture = Picture::photo(cx);
    for language in [
        Language::Pseudo,
        Language::De,
        Language::ZhHans,
        Language::Ar,
        Language::Ru,
        Language::Es,
        Language::Pl,
        Language::PtBr,
        Language::He,
    ] {
        speaking(language, || {
            for width in [180., 224., 300., 345., 420., 560., 700., 900.] {
                picture.env.visual.update(|window, _| window.refresh());
                picture.give_width(width);
                let space = picture.space();
                let (first, last) = picture.env.visual.update(|window, _| {
                    let row = window.find("preview-picture-tools").bounds();
                    let more = window.find("preview-picture-more").bounds();
                    let zoom = window.try_find("preview-zoom-out").map_or(more, |out| out.bounds());
                    assert_eq!(row.size.width, space.size.width);
                    (more.left().min(zoom.left()), more.right().max(zoom.right()))
                });
                assert!(
                    first >= space.left() && last <= space.right(),
                    "{language:?} at {width}: {first:?} to {last:?} in {space:?}"
                );
            }
        });
    }
}

#[gpui_kit::test]
fn the_buttons_zoom_a_photo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::photo(cx);
    let fitted = picture.placed();
    let disabled = |picture: &mut Picture| {
        let out = testing::element(&mut picture.env.visual, "Zoom out").expect("the button is there");
        out.disabled() == Some(true)
    };
    assert!(disabled(&mut picture), "it is as small as it gets");
    picture.click("preview-zoom-in");
    assert!(picture.placed().size.width > fitted.size.width);
    assert!(!disabled(&mut picture));
    picture.click("preview-zoom-out");
    assert_eq!(picture.placed(), fitted);
    picture.click("preview-zoom-in");
    picture.click("preview-zoom-in");
    picture.click("preview-fit");
    assert_eq!(picture.placed(), fitted);
}

#[gpui_kit::test]
fn a_see_through_picture_has_a_backdrop_to_choose(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let half = png(8, 8, |x, _| [10, 20, 30, if x < 4 { 255 } else { 0 }]);
    let mut picture = Picture::open(cx, "half.png", &half);
    let backdrop = |picture: &Picture| picture.read(PictureView::backdrop);
    assert_eq!(backdrop(&picture), Backdrop::Checks);
    picture.click("preview-backdrop");
    assert_eq!(backdrop(&picture), Backdrop::Dark);
    assert!(picture.env.has("Backdrop: Dark"));
    // From the menu too, where the row has no room for it.
    picture.give_width(224.);
    assert!(picture.menu().contains(&"Backdrop: Dark".to_owned()));
    testing::click_label(&mut picture.env.visual, "Backdrop: Dark");
    assert_eq!(backdrop(&picture), Backdrop::Light);
}

#[gpui_kit::test]
fn rotate_and_wallpaper_ask_windows_and_a_turned_photo_is_read_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::photo(cx);
    picture.env.focus(&picture.view);
    picture.press("1");
    let turned = png(1200, 1600, |_, _| [0, 0, 0, 255]);
    std::fs::write(picture.env.path("photo.png"), turned).expect("the photo is turned");
    picture.click("preview-rotate");
    picture.env.until("the turned photo is read", {
        let view = picture.view.clone();
        move |env| view.read_with(&env.visual, |view, _| view.dimensions()) == Some((1200., 1600.))
    });
    assert_eq!(picture.env.fake.count("rotate"), 1);
    let (placed, space) = (picture.placed(), picture.space());
    assert!(placed.size.height <= space.size.height, "all of it shows");
    picture.click("preview-wallpaper");
    assert_eq!(picture.env.fake.count("wallpaper"), 1);
}

#[gpui_kit::test]
fn copy_picture_asks_windows_for_it_and_says_how_it_went(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::small(cx);
    for (notices, busy) in [(1, false), (2, true)] {
        picture.env.fake.clipboard_busy.set(busy);
        picture.click("preview-copy-picture");
        picture
            .env
            .until("a notice", |env| testing::notices(&mut env.visual) == notices);
    }
    assert_eq!(picture.env.fake.count("copy"), 2);
}

#[gpui_kit::test]
fn copy_text_puts_the_text_on_the_clipboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::small(cx);
    *picture.env.fake.lines.borrow_mut() = vec!["Invoice".into(), "2026-10-24".into()];
    picture.click("preview-copy-text");
    picture.env.until("the text is copied", |env| {
        testing::clipboard_text(&mut env.visual).as_deref() == Some("Invoice\n2026-10-24")
    });
    // With the clipboard held by another program, nothing is copied and a notice says so.
    let _held = testing::held_clipboard(&mut picture.env.visual, "before");
    picture.click("preview-copy-text");
    picture
        .env
        .until("a notice", |env| testing::notices(&mut env.visual) > 0);
    assert!(testing::take_down_not_copied(&mut picture.env.visual));
    assert_eq!(
        testing::clipboard_text(&mut picture.env.visual).as_deref(),
        Some("before")
    );
}

/// What Windows read in a picture reaches the clipboard even when the window closed while Windows was reading.
#[gpui_kit::test]
fn the_text_in_a_picture_reaches_the_clipboard_after_its_window_closes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let Picture { mut env, .. } = Picture::small(cx);
    *env.fake.lines.borrow_mut() = vec!["Invoice".into()];
    env.visual
        .write_to_clipboard(ClipboardItem::new_string("before".into()));
    let (release, gate) = async_channel::bounded(1);
    *env.fake.ocr_gate.borrow_mut() = Some(gate);
    env.click("preview-copy-text");
    env.visual.update(|window, _| window.remove_window());
    release.try_send(()).expect("the gate opens");
    env.visual.run_until_parked();
    assert_eq!(testing::clipboard_text(&mut env.visual).as_deref(), Some("Invoice"));
}

#[gpui_kit::test]
fn colors_on_a_reduced_gif_copies_original_pixels_and_releases_them_afterwards(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    // The playback limit halves the width. Every pair of columns gets blended.
    let mut bytes = Vec::new();
    {
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
        for background in [0, 255] {
            let stripes = image::RgbaImage::from_fn(8192, 64, |x, _| {
                image::Rgba(match x {
                    4000 => [255, 0, 0, 255],
                    4001 => [0, 0, 255, 255],
                    _ => [background, background, background, 255],
                })
            });
            encoder.encode_frame(image::Frame::new(stripes)).unwrap();
        }
    }
    let mut picture = Picture::open(cx, "stripes.gif", &bytes);
    let fitted = picture.held_and_drawn().0;
    assert_eq!(fitted, size(4096., 32.));
    picture.click("preview-colors");
    let placed = picture.placed();
    for (column, color) in [(4000., "#FF0000"), (4001., "#0000FF")] {
        let at = placed.origin + point(placed.size.width * ((column + 0.5) / 8192.), placed.size.height / 2.);
        picture.env.visual.simulate_mouse_move(at, None, Modifiers::default());
        assert!(picture.env.has(color), "column {column}");
        picture.env.visual.simulate_click(at, Modifiers::default());
        assert_eq!(testing::clipboard_text(&mut picture.env.visual).as_deref(), Some(color));
    }
    assert_eq!(picture.held_and_drawn().0, size(8192., 64.));
    picture.click("preview-colors");
    assert_eq!(picture.held_and_drawn().0, fitted);
}

/// A photo drawn smaller than it is has fewer pixels on screen. The lens names its own, not a mix of them.
#[gpui_kit::test]
fn the_colors_lens_names_every_pixel_of_a_photo_drawn_smaller(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    // More than twice the pixels of the room the pane gives a picture, each way.
    let stripes = png(2400, 1800, |x, _| {
        if x % 2 == 0 {
            [0x33, 0x66, 0x99, 255]
        } else {
            [0xCC, 0xAA, 0x11, 255]
        }
    });
    let mut picture = Picture::open(cx, "stripes.png", &stripes);
    assert!(picture.held_and_drawn().0.width < 2400.);
    picture.click("preview-colors");
    assert_eq!(picture.held_and_drawn().0.width, 2400.);
    let placed = picture.placed();
    for (column, color) in [(900., "#336699"), (901., "#CCAA11"), (1800., "#336699")] {
        let at = placed.origin + point(placed.size.width * ((column + 0.5) / 2400.), placed.size.height / 2.);
        picture.env.visual.simulate_mouse_move(at, None, Modifiers::default());
        assert!(picture.env.has(color), "column {column}");
    }
    // A press copies it, and zooms nothing however many come after another.
    picture
        .env
        .visual
        .update(|window, cx| window.double_click("preview-picture", cx));
    let copied = testing::clipboard_text(&mut picture.env.visual);
    assert!(["#336699", "#CCAA11"].contains(&copied.as_deref().unwrap_or_default()));
    assert_eq!(picture.placed(), placed);
    // Off the picture there is no lens.
    let outside = picture.space().origin + point(px(1.), px(1.));
    picture
        .env
        .visual
        .simulate_mouse_move(outside, None, Modifiers::default());
    assert!(!picture.env.has_id("preview-loupe"));
    // Without the lens those pixels aren't needed any more.
    picture.click("preview-colors");
    assert!(picture.held_and_drawn().0.width < 2400.);
}

#[gpui_kit::test]
fn a_color_that_isnt_copied_is_said(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::small(cx);
    picture.click("preview-colors");
    let _held = testing::held_clipboard(&mut picture.env.visual, "before");
    picture.click("preview-picture");
    assert_eq!(
        testing::clipboard_text(&mut picture.env.visual).as_deref(),
        Some("before")
    );
    assert!(testing::take_down_not_copied(&mut picture.env.visual));
}

#[gpui_kit::test]
fn a_picture_gpui_cannot_decode_is_shown_from_windows_thumbnail(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    // A "picture" of a kind GPUI can't read (HEIC); Windows has a thumbnail of it.
    std::fs::write(env.dir.join("shot.heic"), b"\0\0\0\x18ftypheic").expect("written");
    *env.fake.thumbnail.borrow_mut() = Some(thumbnail_answer(6, 3, [1, 2, 3]));
    let entry = file(&env.folder, "shot.heic", 14, 20);
    let view = env
        .visual
        .update(|window, cx| cx.new(|cx| PictureView::new(entry, window, cx)));
    env.until("the thumbnail stands in", |env| {
        view.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    assert_eq!(view.read_with(&env.visual, |p, _| p.dimensions()), Some((6., 3.)));
    assert_eq!(env.fake.count("thumbnail"), 1);
}

/// An AVIF of 48 x 32.
#[rustfmt::skip]
const AVIF: &[u8] = &[
    0x00, 0x00, 0x00, 0x20, 0x66, 0x74, 0x79, 0x70, 0x61, 0x76, 0x69, 0x66, 0x00, 0x00, 0x00, 0x00, 0x61, 0x76,
    0x69, 0x66, 0x6d, 0x69, 0x66, 0x31, 0x6d, 0x69, 0x61, 0x66, 0x4d, 0x41, 0x31, 0x41, 0x00, 0x00, 0x00, 0xeb,
    0x6d, 0x65, 0x74, 0x61, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x21, 0x68, 0x64, 0x6c, 0x72, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x70, 0x69, 0x63, 0x74, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0e, 0x70, 0x69, 0x74, 0x6d, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x00, 0x00, 0x1e, 0x69, 0x6c, 0x6f, 0x63, 0x00, 0x00, 0x00, 0x00, 0x44, 0x00, 0x00, 0x01, 0x00,
    0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x01, 0x13, 0x00, 0x00, 0x01, 0x0f, 0x00, 0x00, 0x00, 0x28, 0x69,
    0x69, 0x6e, 0x66, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x1a, 0x69, 0x6e, 0x66, 0x65, 0x02,
    0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x61, 0x76, 0x30, 0x31, 0x43, 0x6f, 0x6c, 0x6f, 0x72, 0x00, 0x00,
    0x00, 0x00, 0x6a, 0x69, 0x70, 0x72, 0x70, 0x00, 0x00, 0x00, 0x4b, 0x69, 0x70, 0x63, 0x6f, 0x00, 0x00, 0x00,
    0x14, 0x69, 0x73, 0x70, 0x65, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x30, 0x00, 0x00, 0x00, 0x20, 0x00,
    0x00, 0x00, 0x10, 0x70, 0x69, 0x78, 0x69, 0x00, 0x00, 0x00, 0x00, 0x03, 0x08, 0x08, 0x08, 0x00, 0x00, 0x00,
    0x0c, 0x61, 0x76, 0x31, 0x43, 0x81, 0x20, 0x00, 0x00, 0x00, 0x00, 0x00, 0x13, 0x63, 0x6f, 0x6c, 0x72, 0x6e,
    0x63, 0x6c, 0x78, 0x00, 0x01, 0x00, 0x0d, 0x00, 0x06, 0x80, 0x00, 0x00, 0x00, 0x17, 0x69, 0x70, 0x6d, 0x61,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0x04, 0x01, 0x02, 0x83, 0x04, 0x00, 0x00, 0x01,
    0x17, 0x6d, 0x64, 0x61, 0x74, 0x12, 0x00, 0x0a, 0x09, 0x38, 0x15, 0x2f, 0xfb, 0x48, 0x08, 0x68, 0x34, 0x80,
    0x32, 0xff, 0x01, 0x47, 0x10, 0x98, 0xb9, 0x13, 0x4d, 0x34, 0xc2, 0xc5, 0x41, 0x80, 0xf1, 0x41, 0x56, 0x31,
    0x49, 0xa1, 0x0f, 0x93, 0x76, 0xdb, 0x53, 0xe5, 0x69, 0xef, 0xb5, 0x46, 0xc4, 0x6b, 0xa7, 0x06, 0x74, 0x60,
    0x46, 0xd2, 0x38, 0x48, 0x78, 0x81, 0xb3, 0xfe, 0x8c, 0x1a, 0xf9, 0x2a, 0x36, 0x1f, 0x11, 0x9a, 0xff, 0xfb,
    0x90, 0x73, 0x69, 0x36, 0x63, 0x30, 0xe4, 0xa3, 0x63, 0x42, 0x37, 0x94, 0x99, 0x55, 0xc0, 0x03, 0x1b, 0x00,
    0x38, 0x2f, 0x94, 0x5d, 0x45, 0x05, 0x08, 0x8c, 0xb0, 0x56, 0x7f, 0xf5, 0x52, 0xf8, 0xe5, 0x37, 0x67, 0xf4,
    0xe1, 0xc9, 0x29, 0xff, 0x76, 0x2d, 0xc3, 0xc2, 0xfb, 0x57, 0xda, 0x56, 0xeb, 0xc2, 0x36, 0xff, 0xf0, 0x29,
    0xa9, 0x0b, 0x79, 0x59, 0x91, 0x0b, 0x2f, 0x4e, 0x8a, 0x20, 0x7e, 0xa5, 0xa4, 0x74, 0x6a, 0x38, 0x1a, 0xcf,
    0xb0, 0xee, 0xc1, 0x74, 0x04, 0x30, 0x3b, 0x21, 0x6d, 0x0a, 0x88, 0xfd, 0xbe, 0xed, 0xbb, 0x46, 0xec, 0x72,
    0xa7, 0xc5, 0x0d, 0xa2, 0xbd, 0xd0, 0x2b, 0xd7, 0x21, 0xc2, 0x27, 0x6d, 0xcd, 0x13, 0x72, 0x0f, 0x6f, 0x3c,
    0x70, 0x56, 0xc2, 0xc1, 0xd5, 0xd2, 0xb4, 0x2f, 0x1c, 0xee, 0xa2, 0x9f, 0xdf, 0xe8, 0xd3, 0x2d, 0xfc, 0xb3,
    0x16, 0x12, 0xb6, 0x31, 0xe8, 0xf7, 0xa9, 0x35, 0x90, 0xd7, 0x1c, 0x69, 0x65, 0xbe, 0xf6, 0x01, 0xfc, 0x05,
    0x6d, 0x8d, 0x34, 0xad, 0x9f, 0x8a, 0x8e, 0xf0, 0xbd, 0x75, 0xf3, 0x7f, 0x20, 0xa6, 0x81, 0xef, 0x35, 0x96,
    0xb2, 0xb8, 0x45, 0x1e, 0x65, 0xe2, 0x26, 0x48, 0x96, 0x24, 0x5d, 0xf8, 0x0d, 0xce, 0x17, 0x8b, 0xa0, 0x09,
    0x59, 0x5a, 0x53, 0xc1, 0x75, 0x2d, 0x66, 0x9f, 0x20, 0xaf, 0x4b, 0x97, 0xd0, 0x79, 0xf6, 0x3e, 0x7a, 0x70,
    0x9f, 0xd1, 0x5b, 0x30, 0x5b, 0x80,
];

/// Without Microsoft's extensions, Windows has neither a thumbnail nor a codec for it.
#[gpui_kit::test]
fn an_avif_windows_cannot_read_is_read_here(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    std::fs::write(env.dir.join("shot.avif"), AVIF).expect("written");
    let entry = file(&env.folder, "shot.avif", AVIF.len() as u64, 20);
    let view = env
        .visual
        .update(|window, cx| cx.new(|cx| PictureView::new(entry, window, cx)));
    env.until("the picture is there", |env| {
        view.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    assert_eq!(view.read_with(&env.visual, |p, _| p.dimensions()), Some((48., 32.)));
    assert_eq!(env.fake.count("thumbnail"), 1, "Windows is asked first");
}

/// A photo of 2400 x 1800 that only Windows' codecs read, with a thumbnail of `small`.
fn codec_photo(cx: &mut TestAppContext, small: (u32, u32), is_broken: bool) -> Picture {
    let mut env = setup(cx);
    env.visual.simulate_resize(size(px(1000.), px(500.)));
    *env.fake.thumbnail.borrow_mut() = Some(thumbnail_answer(small.0, small.1, [1, 2, 3]));
    *env.fake.codecs.size.lock().unwrap() = Some((2400, 1800));
    env.fake.codecs.is_broken.store(is_broken, Ordering::Relaxed);
    // A RAW file begins as a TIFF does.
    env.open_files("photos", &[("shot.nef", b"II*\0 and what only a camera's maker knows")]);
    env.select("shot.nef");
    let view = env.picture();
    Picture { env, view }
}

#[gpui_kit::test]
fn a_codecs_photo_has_its_own_size_and_all_its_pixels_when_it_is_zoomed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for is_broken in [false, true] {
        let small = size(1024., 768.);
        let mut picture = codec_photo(cx, (1024, 768), is_broken);
        let read = |picture: &Picture| picture.env.fake.codecs.read.load(Ordering::Relaxed);
        assert!(picture.env.has("2400 × 1800 px"));
        assert_eq!((picture.held_and_drawn().0, read(&picture)), (small, 0));
        picture.env.focus(&picture.view);
        picture.press("1");
        assert_eq!(picture.zoom(), "Zoom: 100%");
        assert_eq!(read(&picture), 0, "one that is only passed by isn't read");
        let reads = picture.env.fake.codecs.clone();
        picture
            .env
            .until("it is read", |_| reads.read.load(Ordering::Relaxed) > 0);
        picture.env.settle();
        let held = if is_broken { small } else { PHOTO_SIZE };
        assert_eq!(picture.held_and_drawn(), (held, PHOTO_SIZE), "broken: {is_broken}");
        assert_eq!(read(&picture), 1);
    }
}

/// A camera may put a picture of another shape in its RAW file, which would be drawn too wide.
#[gpui_kit::test]
fn a_thumbnail_of_another_shape_doesnt_stand_in_for_a_codecs_photo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = codec_photo(cx, (1024, 576), false);
    let (held, drawn) = picture.held_and_drawn();
    assert!(
        held.width >= drawn.width && close(held.width / held.height, 4. / 3.),
        "{held:?}"
    );
    assert!(picture.env.has("2400 × 1800 px"));
}

/// The picture of its layers that is in a Photoshop document is read here. Windows has no thumbnail of one.
#[gpui_kit::test]
fn a_photoshop_document_is_shown_by_the_picture_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_files(
        "art",
        &[
            ("cover.psd", &psd(60, 40, [200, 30, 30], true)),
            ("layers.psd", &psd(60, 40, [200, 30, 30], false)),
        ],
    );
    env.select("cover.psd");
    let view = env.body_as::<PictureView>().expect("it is a picture");
    assert_eq!(view.read_with(&env.visual, |p, _| p.dimensions()), Some((60., 40.)));
    assert_eq!(env.fake.count("thumbnail"), 0);
    let mut picture = Picture { env, view };
    picture.give_width(120.);
    let tools = picture.menu();
    for (tool, offered) in [
        ("Colors", true),
        ("Copy text", false),
        ("Rotate", false),
        ("Wallpaper", false),
    ] {
        assert_eq!(tools.iter().any(|name| name == tool), offered, "{tool}: {tools:?}");
    }
    let mut env = picture.env;
    env.select("layers.psd");
    assert!(env.has(
        "Can't show this file · It was saved without the picture its layers make. Photoshop saves one with “Maximize compatibility” turned on."
    ));
}

/// An EPS file, which only the stand-in for stet draws.
const EPS: &[u8] = b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 300 150\n";
/// The size of a drawing of the stand-in, in logical pixels.
const EPS_SIZE: (f32, f32) = (400., 200.);

/// A folder of two EPS files, and what installs tools.
fn eps_files(cx: &mut TestAppContext) -> (Env, Arc<Installs>) {
    let mut env = setup(cx);
    let installs = Arc::new(Installs::new());
    let sources = Sources {
        tools: Some(installs.clone()),
        ..env.fake.sources()
    };
    env.visual.update(|_, cx| sources::init_with(cx, sources));
    env.open_files("art", &[("logo.eps", EPS), ("mark.eps", EPS)]);
    (env, installs)
}

fn size_shown(env: &mut Env) -> Option<(f32, f32)> {
    env.picture().read_with(&env.visual, |picture, _| picture.dimensions())
}

#[gpui_kit::test]
fn an_eps_file_with_nothing_to_show_offers_stet_and_is_drawn_once_that_is_here(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, installs) = eps_files(cx);
    env.select("logo.eps");
    assert!(env.has(
        "Can't show this file · Glint shows the small picture saved in an EPS file, and this one has none. Illustrator and Photoshop save one with “Preview” set to TIFF."
    ));
    assert!(env.has("Install stet"));
    // Installed from Quick Look, it draws the file in the pane under it as well.
    env.look();
    env.fake.stet.install();
    env.click_in_look("settings-button-needed-stet-install");
    let looked = env.looked_as::<PictureView>();
    env.until("it is drawn in both", |env| {
        let in_look = looked.read_with(&env.visual, |picture, _| picture.dimensions());
        [in_look, size_shown(env)] == [Some(EPS_SIZE); 2]
    });
    assert!(!env.has("Install stet"));
    assert_eq!(installs.calls(), ["tool_install stet"]);
}

/// Such a picture shows without a word about stet. It isn't what there is to show any more once that is here, which may
/// be installed from Settings.
#[gpui_kit::test]
fn the_small_picture_in_an_eps_file_gives_way_to_the_drawing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, _) = eps_files(cx);
    *env.fake.thumbnail.borrow_mut() = Some(thumbnail_answer(60, 30, [1, 2, 3]));
    for name in ["mark.eps", "logo.eps"] {
        env.select(name);
        assert_eq!(size_shown(&mut env), Some((60., 30.)), "{name}");
        assert!(!env.has("Install stet"));
    }
    env.fake.stet.install();
    env.visual.update(|_, cx| stet::came(cx));
    env.until("it is drawn", |env| size_shown(env) == Some(EPS_SIZE));
    // The one shown before isn't shown from what was kept of it.
    env.select("mark.eps");
    assert_eq!(size_shown(&mut env), Some(EPS_SIZE));
}

#[gpui_kit::test]
fn an_eps_drawing_is_drawn_for_the_size_it_is_shown_at(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, _) = eps_files(cx);
    env.fake.stet.install();
    env.select("logo.eps");
    let view = env.picture();
    let mut picture = Picture { env, view };
    let (fitted, drawn) = picture.held_and_drawn();
    assert!(
        fitted.width >= drawn.width && fitted.width < drawn.width + 2.,
        "{fitted:?} for {drawn:?}"
    );
    assert_eq!(picture.env.fake.stet.asked().len(), 1);
    let middle = picture.space().center();
    picture.wheel(middle, point(0., 4.), Modifiers::control());
    let (closer, drawn) = picture.held_and_drawn();
    assert!(
        closer.width >= drawn.width && closer.width > fitted.width * 1.5,
        "{closer:?} for {drawn:?}"
    );
    assert_eq!(picture.env.fake.stet.asked().len(), 1);
    // The first drawing was kept for when it is fitted again.
    picture.env.focus(&picture.view);
    picture.press("0");
    assert_eq!(picture.held_and_drawn().0, fitted);
    assert_eq!(picture.env.fake.stet.asked().len(), 0);
}

#[gpui_kit::test]
fn an_eps_drawing_that_stet_cant_draw_says_why(cx: &mut TestAppContext) {
    type Why = fn() -> postscript::Error;
    let _guard = testing::lock();
    let (mut env, _) = eps_files(cx);
    env.fake.stet.install();
    let cases: [(Why, &str, bool); 3] = [
        (
            || postscript::Error::Failed,
            "It's damaged, or Glint doesn't read its kind of picture.",
            false,
        ),
        (|| postscript::Error::TooSlow, "It takes too long to draw.", true),
        (
            || postscript::Error::Io(std::io::ErrorKind::PermissionDenied.into()),
            "Glint couldn't run stet, the program that draws EPS files.",
            true,
        ),
    ];
    for (why, said, again) in cases {
        env.fake.stet.fail(why);
        env.select("logo.eps");
        assert!(env.has(&format!("Can't show this file · {said}")), "{said}");
        assert_eq!(env.has_id("preview-try-again"), again, "{said}");
        assert!(!env.has("Install stet"), "it is here: {said}");
        env.select("mark.eps");
    }
}

/// The pane as the window has it: beside the sidebar and the files, as wide as it was dragged. What is in it is measured
/// in another order than in a pane that is the whole window.
struct BesideFiles {
    pane: Entity<PreviewPane>,
    width: f32,
}

impl Render for BesideFiles {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let files_and_pane = h_resizable("files-preview")
            .child(resizable_panel().child(div().size_full()))
            .child(resizable_panel().size(px(self.width)).child(self.pane.clone()));
        let sheet = div().flex_1().min_w_0().h_full().child(files_and_pane);
        let sidebar = div().flex_none().w(px(240.));
        col()
            .size_full()
            .child(div().flex_none().h(px(48.)))
            .child(row_start().flex_1().min_h_0().child(sidebar).child(sheet))
    }
}

#[gpui_kit::test]
fn the_offer_of_stet_fits_the_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, _) = eps_files(cx);
    env.select("logo.eps");
    let widths = [false, true].map(|rtl| [MIN_WIDTH, 320., 448.].map(|width| (rtl, width)));
    for (rtl, width) in widths.into_iter().flatten() {
        testing::set_rtl(rtl);
        let (mut visual, _) = testing::open_window(cx, |window, cx| {
            let pane = cx.new(|cx| PreviewPane::new(window, cx));
            cx.new(|_| BesideFiles { pane, width })
        });
        env.settle();
        let [pane, message, card, install] = visual.update(|window, cx| {
            window.render_frame(cx);
            [
                "preview-pane",
                "preview-trouble",
                "settings-needed-stet",
                "settings-button-needed-stet-install",
            ]
            .map(|id| window.find(id).bounds())
        });
        assert!(
            message.bottom() <= card.top(),
            "the message, then what helps: {message:?} {card:?}"
        );
        for (what, bounds) in [("the card", card), ("its button", install)] {
            assert!(
                bounds.left() >= pane.left() && bounds.right() <= pane.right(),
                "{what} is at {bounds:?} in {pane:?}, right to left: {rtl}"
            );
        }
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_picture_nobody_can_draw_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    std::fs::write(env.dir.join("broken.heic"), b"nothing a picture").expect("written");
    let entry = file(&env.folder, "broken.heic", 17, 21);
    let view = env
        .visual
        .update(|window, cx| cx.new(|cx| PictureView::new(entry, window, cx)));
    env.until("it fails", |env| {
        view.read_with(&env.visual, |p, _| p.failure().is_some())
    });
    assert_eq!(
        view.read_with(&env.visual, |p, _| p.failure().map(Trouble::line))
            .as_deref(),
        Some("Can't show this file · It's damaged, or Glint doesn't read its kind of picture.")
    );
}

#[gpui_kit::test]
fn a_picture_too_big_to_decode_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    std::fs::write(env.dir.join("huge.bmp"), bmp(2, 2, [0, 0, 0])).expect("written");
    let mut entry = file(&env.folder, "huge.bmp", 65 << 20, 22);
    entry.size = 65 << 20;
    let view = env
        .visual
        .update(|window, cx| cx.new(|cx| PictureView::new(entry, window, cx)));
    env.until("it is refused", |env| {
        view.read_with(&env.visual, |p, _| p.failure().is_some())
    });
    assert_eq!(
        view.read_with(&env.visual, |p, _| p.failure().map(Trouble::line))
            .as_deref(),
        Some("Can't show this file · Too big to preview here: open it to read it.")
    );
}

/// Reads a.png, then b.png, then a.png again after a.png was deleted: the picture is still there, from what was kept,
/// so the file is neither read nor Windows asked for a thumbnail.
#[gpui_kit::test]
fn going_back_to_a_photo_doesnt_read_it_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let red = png(40, 20, |_, _| [200, 10, 10, 255]);
    let blue = png(40, 20, |_, _| [10, 10, 200, 255]);
    env.open_files("pictures", &[("a.png", &red), ("b.png", &blue)]);
    env.select("a.png");
    env.select("b.png");
    std::fs::remove_file(env.path("a.png")).expect("a.png is deleted");
    env.select("a.png");
    let picture = env.picture();
    assert!(
        picture.read_with(&env.visual, |picture, _| picture.failure().is_none()),
        "a picture read before is shown again from what was kept"
    );
    assert_eq!(env.fake.count("thumbnail"), 0, "it is not asked of Windows again");
}

/// Bug: a photo that was looked at stayed in memory for as long as Glint ran, with up to 64 MB of others. Looks at
/// a.png, then at b.png for three minutes: a.png is let go of, so with its file gone there is nothing to show of it.
/// b.png was shown all the while and is kept.
#[gpui_kit::test]
fn a_photo_left_behind_is_let_go_of_after_a_minute_or_two(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let red = png(40, 20, |_, _| [200, 10, 10, 255]);
    let blue = png(40, 20, |_, _| [10, 10, 200, 255]);
    env.open_files("pictures", &[("a.png", &red), ("b.png", &blue), ("c.png", &red)]);
    env.select("a.png");
    env.select("b.png");
    for name in ["a.png", "b.png"] {
        std::fs::remove_file(env.path(name)).expect("the file is deleted");
    }
    for _ in 0..3 {
        env.executor.advance_clock(Duration::from_secs(60));
        env.visual.run_until_parked();
    }
    let shown = |env: &mut Env, name: &str| {
        env.select(name);
        let picture = env.picture();
        picture.read_with(&env.visual, |picture, _| picture.failure().is_none())
    };
    assert!(shown(&mut env, "c.png"));
    assert!(shown(&mut env, "b.png"), "one that was shown at the last round is kept");
    assert!(
        !shown(&mut env, "a.png"),
        "nothing is kept of one that no view showed for two rounds"
    );
}

/// The files in a folder on a drive in this PC, with the first of them in Quick Look.
fn photos_in_quick_look(cx: &mut TestAppContext, names: &[&str], kind: DriveKind) -> Env {
    let mut env = setup(cx);
    let photo = png(40, 20, |_, _| [200, 10, 10, 255]);
    let files = Vec::from_iter(names.iter().map(|name| (*name, photo.as_slice())));
    env.open_files("pictures", &files);
    on_a_drive(&mut env, kind);
    env.select(names[0]);
    env.look();
    env
}

/// Has the drive that the folder is on be one of this kind.
fn on_a_drive(env: &mut Env, kind: DriveKind) {
    let root = env.folder.get(..3).expect("a folder on a drive").to_owned();
    env.disk.set_drives(vec![Drive {
        path: root,
        label: String::new(),
        kind,
        fs: String::new(),
        total: 1000,
        free: 100,
    }]);
    let reading = env.explorer.update(&mut env.visual, Explorer::refresh_drives);
    env.visual.foreground_executor().block_test(reading);
}

/// Where the picture in Quick Look is drawn, once it is there.
fn placed(env: &mut Env) -> Bounds<Pixels> {
    env.settle();
    let picture = env.looked_as::<PictureView>();
    picture.read_with(&env.visual, |picture, _| picture.placed().expect("it is shown"))
}

/// The next picture is there before it is gone on to, so it shows even once its file is gone.
#[gpui_kit::test]
fn the_next_photo_is_read_while_this_one_is_looked_at(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = photos_in_quick_look(cx, &["a.png", "b.png", "c.png", "d.gif"], DriveKind::Removable);
    for (key, looked_at, next) in [
        ("", "a.png", Some("b.png")),
        ("right", "b.png", Some("c.png")),
        // One that may move is not.
        ("right", "c.png", None),
        // Back, both are kept from before.
        ("left", "b.png", None),
    ] {
        if !key.is_empty() {
            std::fs::remove_file(env.path(looked_at)).ok();
            env.press(key);
        }
        env.settle();
        assert_eq!(env.looked_at().as_deref(), Some(looked_at));
        let shown = env.looked_as::<PictureView>();
        assert!(shown.read_with(&env.visual, |picture, _| picture.failure().is_none()));
        env.executor.advance_clock(Duration::from_millis(300));
        env.until("the next one is here", |_| {
            ahead::now() == next.map(|name| (name.to_owned(), true))
        });
    }
    assert_eq!(env.fake.count("thumbnail"), 0, "Windows was asked for none");
    env.press("left");
    env.settle();
    env.press("right");
    env.press("escape");
    env.settle();
    assert_eq!(ahead::now(), None, "nothing is held once it is closed");
}

/// Bug: every arrow went back to the whole photo, so one face in five photos of a group took five zooms and drags.
#[gpui_kit::test]
fn the_next_photo_of_the_same_size_shows_the_part_that_was_looked_at(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let photo = |width, height| png(width, height, |x, _| [x.to_le_bytes()[0], 10, 10, 255]);
    let (wide, tall) = (photo(400, 300), photo(300, 400));
    env.open_files(
        "pictures",
        &[("a.png", &wide), ("b.png", &wide), ("c.png", &tall), ("d.png", &wide)],
    );
    env.select("a.png");
    env.look();
    let whole = placed(&mut env);
    for _ in 0..12 {
        env.press("=");
    }
    let from = whole.center();
    env.visual
        .update(|window, cx| window.drag(from, from + point(px(100.), px(-60.)), cx));
    let part = placed(&mut env);
    assert_eq!(
        part.size,
        size(px(1600.), px(1200.)),
        "8 times its size, on a screen with two pixels to one"
    );
    assert_ne!(part.center(), whole.center());
    env.press("right");
    assert_eq!(env.looked_at().as_deref(), Some("b.png"));
    assert_eq!(placed(&mut env), part);
    // One of another size is shown whole, and so is the one after it.
    env.press("right");
    assert_eq!(env.looked_at().as_deref(), Some("c.png"));
    assert_eq!(placed(&mut env).center(), whole.center());
    env.press("right");
    assert_eq!(placed(&mut env), whole);
    // It is over once Quick Look closed.
    env.press("=");
    env.press("=");
    assert_ne!(placed(&mut env), whole);
    env.press("escape");
    env.settle();
    env.select("a.png");
    env.look();
    assert_eq!(placed(&mut env), whole);
    env.press("escape");
    env.settle();
    // Bug: what was looked at in Time Machine's own look was where the next Quick Look began.
    let path = env.path("b.png");
    let entry = env.explorer.read_with(&env.visual, |explorer, _| {
        let rows = &explorer.active_tab().expect("a tab").rows;
        rows.iter()
            .find(|row| row.path == Path::new(&path))
            .expect("b.png")
            .clone()
    });
    env.visual.update(|window, cx| {
        let look = cx.new(|cx| Look::new("time-machine-look", &entry, window, cx));
        Look::open(&look, look.clone(), |_, _| None, window, cx);
    });
    env.settle();
    env.press("=");
    env.press("=");
    env.press("escape");
    env.settle();
    env.look();
    assert_eq!(placed(&mut env), whole);
}

/// Bug: in a photo that was still being read when it came, a part near an edge was out of sight. Until its size is known
/// the box is as wide as there is room for, and in that the edge can't be gone to.
#[gpui_kit::test]
fn the_part_that_was_looked_at_is_kept_while_the_next_photo_is_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let tall = png(300, 400, |x, _| [x.to_le_bytes()[0], 10, 10, 255]);
    env.open_files("pictures", &[("a.png", &tall), ("b.png", &tall)]);
    // None is read ahead there.
    on_a_drive(&mut env, DriveKind::Network);
    env.select("a.png");
    env.look();
    let whole = placed(&mut env).center();
    for _ in 0..12 {
        env.press("=");
    }
    env.visual
        .update(|window, cx| window.drag(whole, whole + point(px(300.), px(0.)), cx));
    let part = placed(&mut env);
    assert_eq!(part.center(), whole + point(px(300.), px(0.)));
    env.press("right");
    assert_eq!(env.looked_at().as_deref(), Some("b.png"));
    assert_eq!(placed(&mut env), part);
}

#[gpui_kit::test]
fn no_photo_is_read_ahead_over_a_network_or_while_an_arrow_key_is_held(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = photos_in_quick_look(cx, &["a.png", "b.png"], DriveKind::Network);
    env.executor.advance_clock(Duration::from_secs(1));
    env.visual.run_until_parked();
    assert_eq!(ahead::now(), None);
    env.press("escape");
    drop(env);

    let mut env = photos_in_quick_look(cx, &["a.png", "b.png", "c.png", "d.png", "e.png"], DriveKind::Fixed);
    for _ in 0..3 {
        env.press("right");
        env.executor.advance_clock(Duration::from_millis(70));
        env.visual.run_until_parked();
        assert_eq!(ahead::now(), None, "at {:?}", env.looked_at());
    }
    env.settle();
    env.until("the last one is read", |_| {
        ahead::now() == Some(("e.png".to_owned(), true))
    });
}

/// The same file listed with a newer date is another picture: what was kept of the old one is not shown.
#[gpui_kit::test]
fn a_photo_written_since_is_read_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let photo = png(40, 20, |_, _| [10, 20, 30, 255]);
    env.open_files("pictures", &[("a.png", &photo), ("b.png", &photo)]);
    env.select("a.png");
    env.select("b.png");
    // The listing says a.png was written since, though the disk has no a.png any more.
    std::fs::remove_file(env.path("a.png")).expect("a.png is deleted");
    let (folder, size) = (env.folder.clone(), photo.len() as u64);
    env.disk.folder(
        &folder,
        vec![file(&folder, "a.png", size, 2), file(&folder, "b.png", size, 1)],
    );
    env.explorer
        .update(&mut env.visual, |explorer, cx| explorer.reload(None, cx).detach());
    env.visual.run_until_parked();
    env.select("a.png");
    let picture = env.picture();
    assert!(
        picture.read_with(&env.visual, |picture, _| picture.failure().is_some()),
        "the picture kept for the old date is not shown for the new one"
    );
    assert_eq!(env.fake.count("thumbnail"), 1, "it was read again, and Windows asked");
}

#[gpui_kit::test]
fn a_picture_another_app_holds_is_shown_by_another_try(cx: &mut TestAppContext) {
    use std::os::windows::fs::OpenOptionsExt as _;
    let _guard = testing::lock();
    let mut env = setup(cx);
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(env.dir.join("photo.bmp"))
        .expect("the picture is there");
    env.select("photo.bmp");
    env.until("it fails", |env| {
        env.has("Can't show this file · Another app is using this file, so it can't be read right now.")
    });
    drop(held);
    env.click("preview-try-again");
    let picture = env.picture();
    env.until("it is shown", |env| {
        picture.read_with(&env.visual, |p, _| p.failure().is_none() && p.dimensions().is_some())
    });
}

/// A photo larger than the space it is drawn in, read, then another, then it again after it was deleted: what was kept
/// of it serves the second look, though the pane has not been measured yet when a new view asks.
#[gpui_kit::test]
fn going_back_to_a_large_photo_doesnt_read_it_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.visual.simulate_resize(size(px(1000.), px(500.)));
    env.open_files("pictures", &[("a.png", &PHOTO), ("b.png", &PHOTO)]);
    env.select("a.png");
    env.select("b.png");
    std::fs::remove_file(env.path("a.png")).expect("a.png is deleted");
    env.select("a.png");
    let picture = env.picture();
    assert!(
        picture.read_with(&env.visual, |picture, _| picture.failure().is_none()),
        "a large picture read before is shown again from what was kept"
    );
    assert_eq!(env.fake.count("thumbnail"), 0, "it is not asked of Windows again");
}

/// Times a first look at a photo against going back to it: a revisit no longer reads nor decodes it. Run in release,
/// where the decode isn't dwarfed by the test build:
/// `cargo test --release -p glint-views --locked -- --ignored --nocapture bench_going_back_to_a_photo`.
#[gpui_kit::test]
#[ignore = "a timing benchmark: run in release with --ignored --nocapture"]
fn bench_going_back_to_a_photo(cx: &mut TestAppContext) {
    use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
    use std::io::Cursor;

    fn summary(times: &mut [f64]) -> String {
        times.sort_by(f64::total_cmp);
        let median = times[times.len() / 2];
        format!(
            "min {:.1}, median {median:.1}, max {:.1} ms of {} runs",
            times[0],
            times[times.len() - 1],
            times.len()
        )
    }

    let _guard = testing::lock();
    let mut env = setup(cx);
    env.visual.simulate_resize(size(px(1000.), px(500.)));
    // Eight photos of 3000 x 2000, of every kind read here that can be written: PNG, JPEG and TIFF. HEIC comes
    // from Windows' thumbnail, which the fake doesn't have. All eight fit in the kept budget, so every revisit hits
    // it; a folder past it is the budget test's.
    let pixels = RgbImage::from_fn(3000, 2000, |x, y| Rgb([(x % 251) as u8, (y % 253) as u8, 77]));
    let photos: Vec<(String, Vec<u8>)> = (0..8)
        .map(|n| {
            let (kind, ext) = [
                (ImageFormat::Png, "png"),
                (ImageFormat::Jpeg, "jpg"),
                (ImageFormat::Tiff, "tif"),
            ][n % 3];
            let mut bytes = Cursor::new(Vec::new());
            DynamicImage::ImageRgb8(pixels.clone())
                .write_to(&mut bytes, kind)
                .expect("the photo is written");
            (format!("photo{n}.{ext}"), bytes.into_inner())
        })
        .collect();
    let listed: Vec<(&str, &[u8])> = photos
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    env.open_files("pictures", &listed);

    let time = |env: &mut Env, name: &str| {
        let started = std::time::Instant::now();
        env.select(name);
        started.elapsed().as_secs_f64() * 1000.
    };
    let mut firsts: Vec<f64> = photos.iter().map(|(name, _)| time(&mut env, name)).collect();
    // Going back, again and again: all of them are kept, as a folder of this size is.
    let mut backs: Vec<f64> = Vec::new();
    for _ in 0..5 {
        for (name, _) in photos.iter().rev() {
            backs.push(time(&mut env, name));
        }
    }
    println!("first look: {}", summary(&mut firsts));
    println!("revisit: {}", summary(&mut backs));
}
