//! Where Quick Look's box is in the window: in the shape of what is in it, where it was dragged to, and with what was
//! pressed still under the pointer.

use super::*;
use crate::components::preview::player::PlayerView;
use crate::testing::pictures::png;
use std::sync::LazyLock;

/// A picture twice as wide as it is high, and one twice as high as it is wide. The test window draws two of their pixels
/// on each of its own.
static WIDE: LazyLock<Vec<u8>> = LazyLock::new(|| png(1600, 800, |_, _| [90, 90, 90, 255]));
static HIGH: LazyLock<Vec<u8>> = LazyLock::new(|| png(800, 1600, |_, _| [90, 90, 90, 255]));

impl Env {
    /// Quick Look on the first of these files, in a window of 1200 by 800.
    fn look_at_files(cx: &mut TestAppContext, files: &[(&str, &[u8])]) -> Self {
        let mut env = setup(cx);
        env.visual.simulate_resize(size(px(1200.), px(800.)));
        env.open_files("pictures", files);
        env.select(files[0].0);
        env.look();
        env.in_place()
    }

    /// Lets the box take the place it goes by: one frame measures what the next one is laid out for.
    fn in_place(mut self) -> Self {
        testing::frames(&mut self.visual);
        self
    }

    /// Where the box is once it shows `name`.
    fn box_of(&mut self, name: &str) -> Bounds<Pixels> {
        assert_eq!(self.stands_at().0, name);
        testing::frames(&mut self.visual);
        self.bounds("quick-look")
    }

    /// Where the picture in the box is.
    fn drawn(&mut self) -> Bounds<Pixels> {
        let picture = self.looked_as::<PictureView>();
        let placed = picture.read_with(&self.visual, |picture, _| picture.placed());
        placed.expect("it is shown")
    }

    /// Presses the button at `from`, takes the pointer `by` as much and lets go.
    fn drag(&mut self, from: Point<Pixels>, by: Point<Pixels>) {
        let (left, none) = (MouseButton::Left, Modifiers::none());
        self.visual.simulate_mouse_down(from, left, none);
        self.visual.simulate_mouse_move(from + by, left, none);
        self.visual.simulate_mouse_up(from + by, left, none);
        testing::frames(&mut self.visual);
    }
}

/// Whether they are the same place: the box is put on whole pixels.
fn meet(one: Point<Pixels>, other: Point<Pixels>) -> bool {
    (one - other).magnitude() < 1.
}

fn is_in_the_middle(at: Bounds<Pixels>) -> bool {
    meet(at.center(), point(px(600.), px(400.)))
}

/// Issue #83.
#[gpui_kit::test]
fn the_box_ends_where_the_picture_does(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let files: [(&str, &[u8]); 3] = [("a.png", &WIDE), ("b.png", &HIGH), ("c.txt", b"text")];
    let mut env = Env::look_at_files(cx, &files);
    let wide = env.box_of("a.png");
    let picture = env.drawn();
    assert_eq!((picture.left(), picture.right()), (wide.left(), wide.right()));
    assert_eq!(picture.size, size(px(800.), px(400.)), "as large as it is");
    assert_eq!(picture.top(), env.bounds("quick-look-header").bottom());
    assert!(is_in_the_middle(wide), "{wide:?}");
    env.press("right");
    let high = env.box_of("b.png");
    let picture = env.drawn();
    assert!(high.size.width < wide.size.width && high.size.height > wide.size.height);
    assert_eq!(picture.top(), env.bounds("quick-look-header").bottom());
    assert!(is_in_the_middle(high), "{high:?}");
    env.press("right");
    let text = env.box_of("c.txt");
    assert!(text.size.width > px(1100.) && text.size.height > px(700.), "{text:?}");
}

#[gpui_kit::test]
fn the_button_to_the_next_item_stays_under_the_pointer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let files: [(&str, &[u8]); 4] = [("a.png", &HIGH), ("b.png", &WIDE), ("c.txt", b"text"), ("d.png", &HIGH)];
    let mut env = Env::look_at_files(cx, &files);
    let pressed = env.bounds("quick-look-next").center();
    for name in ["b.png", "c.txt", "d.png"] {
        env.visual.simulate_click(pressed, Modifiers::default());
        env.box_of(name);
        assert!(meet(env.bounds("quick-look-next").center(), pressed), "{name}");
    }
    env.press("left");
    env.press("left");
    let after_keys = env.box_of("b.png");
    assert!(is_in_the_middle(after_keys), "{after_keys:?}");
}

/// Issue #83.
#[gpui_kit::test]
fn the_box_is_dragged_by_its_header_and_by_a_picture_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = Env::look_at_files(cx, &[("a.png", &WIDE), ("b.png", &HIGH)]);
    let start = env.box_of("a.png");
    let name = env.bounds("quick-look-name").center();
    env.drag(name, point(px(3.), px(2.)));
    assert_eq!(env.bounds("quick-look"), start, "a hand slips");
    env.drag(name, point(px(-100.), px(60.)));
    let moved = env.bounds("quick-look");
    assert_eq!(moved, start + point(px(-100.), px(60.)));
    let on_picture = env.drawn().center();
    let on_button = env.in_look("preview-corner").expect("it is there").center();
    env.drag(on_button, point(px(-50.), px(40.)));
    assert_eq!(env.bounds("quick-look"), moved, "a button over the picture is pressed");
    env.drag(on_picture, point(px(150.), px(-40.)));
    let moved = env.bounds("quick-look");
    assert_eq!(moved, start + point(px(50.), px(20.)));

    // The next item's box is there too, and a zoomed picture is what is moved then.
    env.press("right");
    let next = env.box_of("b.png");
    assert!(
        (next.center().x - moved.center().x).abs() < px(1.),
        "{next:?} after {moved:?}"
    );
    env.press("left");
    assert_eq!(env.box_of("a.png"), moved);
    env.press("=");
    let before = env.drawn();
    let middle = moved.center();
    env.drag(middle, point(px(30.), px(10.)));
    assert_eq!(env.bounds("quick-look"), moved);
    assert_eq!(env.drawn().left(), before.left() + px(30.));

    // It has nowhere to go while it is maximized, and is back where it was put afterwards. Another opening is in the
    // middle again.
    env.click("quick-look-maximize");
    testing::frames(&mut env.visual);
    let large = env.bounds("quick-look");
    let name = env.bounds("quick-look-name").center();
    env.drag(name, point(px(0.), px(60.)));
    assert_eq!(env.bounds("quick-look"), large);
    env.click("quick-look-maximize");
    testing::frames(&mut env.visual);
    assert_eq!(env.bounds("quick-look"), moved);
    env.press("escape");
    env.look();
    assert_eq!(env.box_of("a.png"), start);
}

/// Issue #155. The video isn't opened yet while its cover is shown: its details tell its size, or else the cover does.
#[gpui_kit::test]
fn the_box_of_a_cover_has_the_shape_of_the_video(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.visual.simulate_resize(size(px(1200.), px(800.)));
    env.visual.update(|_, cx| {
        crate::state::update(cx, |s| (s.videos.covers, s.quick_look.plays) = (true, false));
    });
    *env.fake.thumbnail.borrow_mut() = Some(thumbnail_answer(1000, 600, [1, 2, 3]));
    for (pixels, drawn) in [
        (Some((1600, 800)), size(px(800.), px(400.))),
        (None, size(px(500.), px(300.))),
    ] {
        *env.fake.media.borrow_mut() = Some(Media {
            pixels,
            ..Media::default()
        });
        env.look_in(&["a.mp4"], "a.mp4");
        testing::frames(&mut env.visual);
        let video = env.in_look("player-video").expect("its place");
        assert_eq!(video.size, drawn, "{pixels:?}");
        env.press("escape");
    }
}

#[gpui_kit::test]
fn a_video_plays_on_while_the_box_is_dragged_by_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let _stop = env.visual.update(|_, cx| plays_all(cx));
    env.look_in(&["a.mp4"], "a.mp4");
    let player = env.looked_as::<PlayerView>();
    let plays = |env: &Env| player.read_with(&env.visual, |player, _| player.is_playing());
    let before = env.bounds("quick-look");
    let on_video = env.in_look("player-video").expect("the video").center();
    env.visual.simulate_click(on_video, Modifiers::default());
    assert!(plays(&env));
    env.drag(on_video, point(px(20.), px(10.)));
    assert_eq!(env.bounds("quick-look"), before + point(px(20.), px(10.)));
    assert!(plays(&env));
    env.visual.simulate_click(on_video, Modifiers::default());
    assert!(!plays(&env), "a press that drags nothing pauses it");
}

/// The rows of the details open over their line, as a card's do: the button that opened them is where it was.
#[gpui_kit::test]
fn the_details_open_over_their_line(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = Env::look_at_files(cx, &[("a.png", &WIDE), ("b.png", &WIDE)]);
    let folded = env.box_of("a.png");
    env.click("quick-look-details-toggle");
    let open = env.box_of("a.png");
    assert!(open.top() < folded.top(), "{open:?} after {folded:?}");
    assert_eq!(open.size.width, folded.size.width);
    assert!(
        meet(open.bottom_right(), folded.bottom_right()),
        "{open:?} after {folded:?}"
    );
    env.click("quick-look-details-toggle");
    let again = env.box_of("a.png");
    assert_eq!(again.size, folded.size);
    assert!(meet(again.origin, folded.origin), "{again:?} after {folded:?}");
}
