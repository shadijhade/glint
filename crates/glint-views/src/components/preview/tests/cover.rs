//! A video that shows its cover first (issue #155), because it was chosen or Settings says so: in the pane, and in
//! Quick Look.

use super::*;
use crate::components::preview::player::fake::plays_all;
use crate::components::preview::player::{Kind, PlayerView};
use glint_core::thumbs::{Shows, Thumbnail};

const VIDEO: Option<Body> = Some(Body::Player(Kind::Video));

/// The pane over two videos and a picture. Whether videos begin with their `covers` is chosen in Settings.
fn films(cx: &mut TestAppContext, covers: bool) -> Env {
    let mut env = setup(cx);
    env.visual.update(|_, cx| drop(plays_all(cx)));
    begin_with_covers(&mut env, covers);
    let photo = bmp(4, 2, [1, 2, 3]);
    env.open_files(
        "films",
        &[("a.mp4", b"film"), ("b.mp4", b"film"), ("photo.bmp", &photo)],
    );
    env
}

fn begin_with_covers(env: &mut Env, covers: bool) {
    env.visual
        .update(|_, cx| crate::state::update(cx, |s| s.videos.covers = covers));
    env.settle();
}

/// Whether the video in the pane plays.
fn plays(env: &mut Env) -> bool {
    let player = env.body_as::<PlayerView>().expect("a video is shown");
    player.read_with(&env.visual, |player, _| player.is_playing())
}

#[gpui_kit::test]
fn a_video_plays_once_its_cover_is_pressed_and_the_next_one_has_its_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = films(cx, true);
    env.select("a.mp4");
    assert_eq!(views(&mut env), "Cover*, Video, Hex");
    assert!(env.has_id("player-cover"));
    env.click("player-video");
    env.settle();
    assert_eq!((env.body(), plays(&mut env)), (VIDEO, true));
    assert_eq!(views(&mut env), "Cover, Video*, Hex");
    // What the switch says already changes nothing.
    env.click("preview-views-1");
    env.settle();
    assert!(plays(&mut env), "it goes on");
    env.click("preview-views-0");
    env.settle();
    assert_eq!(views(&mut env), "Cover*, Video, Hex");
    // Pressed once more, it is the cover that comes back, for the same video too.
    env.click("player-video");
    env.settle();
    assert_eq!(env.body(), VIDEO);
    env.click("preview-views-0");
    env.settle();
    assert_eq!(env.body(), Some(Body::Cover));
    env.click("player-video");
    env.settle();
    env.select("b.mp4");
    assert_eq!(views(&mut env), "Cover*, Video, Hex");
}

#[gpui_kit::test]
fn covers_chosen_over_one_video_are_there_for_all_of_them_and_nothing_else(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = films(cx, false);
    env.select("a.mp4");
    assert_eq!((env.body(), plays(&mut env)), (VIDEO, false));
    assert_eq!(views(&mut env), "Video*, Cover, Hex");
    env.click("preview-views-1");
    env.settle();
    for (name, there) in [
        ("b.mp4", "Video, Cover*, Hex"),
        ("photo.bmp", "File*, Hex"),
        ("a.mp4", "Video, Cover*, Hex"),
    ] {
        env.select(name);
        assert_eq!(views(&mut env), there, "{name}");
    }
    env.click("preview-views-0");
    env.settle();
    env.select("b.mp4");
    assert_eq!(views(&mut env), "Video*, Cover, Hex");
}

#[gpui_kit::test]
fn the_video_on_screen_follows_settings(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = films(cx, false);
    env.select("a.mp4");
    begin_with_covers(&mut env, true);
    assert_eq!(views(&mut env), "Cover*, Video, Hex");
    env.click("player-video");
    env.settle();
    begin_with_covers(&mut env, false);
    assert_eq!(views(&mut env), "Video*, Cover, Hex");
    assert!(plays(&mut env), "one that plays goes on");
}

/// It plays videos as it opens them, unless Settings says otherwise.
#[gpui_kit::test]
fn quick_look_shows_a_cover_where_it_waits_for_play(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = films(cx, true);
    let look = |env: &mut Env| {
        env.select("a.mp4");
        env.look();
        let view = env.looked();
        view.read_with(&env.visual, |view, _| view.body())
    };
    assert_eq!(look(&mut env), Body::Player(Kind::Video));
    assert_eq!(env.body(), Some(Body::Cover), "the pane waits for Play");
    let playing = env.looked_as::<PlayerView>();
    assert!(playing.read_with(&env.visual, |player, _| player.is_playing()));
    env.press("escape");
    env.visual
        .update(|_, cx| crate::state::update(cx, |s| s.quick_look.plays = false));
    assert_eq!(look(&mut env), Body::Cover);
}

/// With little room the switch is there only as a way back from a view that was chosen.
#[gpui_kit::test]
fn a_cover_that_was_pressed_needs_no_way_back_with_little_room(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = films(cx, true);
    env.visual.update(|_, cx| crate::components::preview::move_pane(cx));
    env.settle();
    env.select("a.mp4");
    assert_eq!((env.body(), views(&mut env)), (Some(Body::Cover), String::new()));
    env.click("player-video");
    env.settle();
    assert_eq!((env.body(), views(&mut env)), (VIDEO, String::new()));
    env.show_as(View::Video);
    assert_eq!(views(&mut env), "Cover, Video*, Hex");
}

/// Windows answers with the icon of the video's type where it has no picture of it.
#[gpui_kit::test]
fn a_cover_is_a_picture_of_the_video_and_no_icon(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    begin_with_covers(&mut env, true);
    for (shows, has_cover) in [(Shows::Contents, true), (Shows::Icon, false)] {
        *env.fake.thumbnail.borrow_mut() = Some(Thumbnail {
            shows,
            ..thumbnail_answer(4, 6, [1, 2, 3])
        });
        env.select("notes.txt");
        env.select("movie.mp4");
        assert_eq!(env.body(), Some(Body::Cover));
        assert_eq!(env.has_id("player-cover"), has_cover, "{shows:?}");
    }
}
