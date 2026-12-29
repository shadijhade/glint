//! A video that shows its cover first (issue #155): the file is opened once that is pressed.

use super::super::draw::size_of_cover;
use super::*;
use crate::components::preview::picture::drawn_in;
use gpui_kit::{DevicePixels, size};
use std::time::Duration;

/// The player over the cover of `entry`, or over its icon where it has none.
fn covered(cx: &mut TestAppContext, entry: FileEntry, has_cover: bool) -> Env {
    let cover = has_cover.then(|| fake::picture(60, 90, [1, 2, 3, 255]));
    let setup = |answers: &Answers| {
        *answers.cover.borrow_mut() = cover;
        *answers.extracted.borrow_mut() = Some(Ok("C:\\tmp\\clip.mp4".into()));
    };
    open_made(cx, setup, |_, cx| PlayerView::covered(entry, cx))
}

fn clip() -> FileEntry {
    entry("clip.mp4", 5_000_000)
}

#[gpui_kit::test]
fn the_file_is_opened_once_its_cover_is_pressed_and_the_cover_stays_until_there_is_a_picture(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = covered(cx, clip(), true);
    assert_eq!(*env.answers.covered.borrow(), [PathBuf::from("C:\\media\\clip.mp4")]);
    assert!(env.has("Cover") && env.has("Play") && !env.has_id("player-loading"));
    assert!(env.opening.opened.borrow().is_empty());
    assert!(!env.read(PlayerView::is_past_cover));

    env.click("player-video");
    assert_eq!(env.opening.opened.borrow().len(), 1);
    assert!(env.opening.was_sent(&Command::Play));
    assert!(env.read(PlayerView::is_past_cover));
    assert!(
        env.has("Cover") && !env.has("Loading clip.mp4"),
        "it may be there at once"
    );
    env.visual.executor().advance_clock(Duration::from_millis(300));
    env.settle();
    assert!(env.has("Cover") && env.has("Loading clip.mp4"));
    env.say([Event::Loaded(fake::film(65., 640, 360)), Event::Playing(true)]);
    assert!(env.has("Cover") && env.has("0:00 of 1:05"));

    env.opening.show(fake::picture(48, 27, [9, 9, 9, 255]), 48, 27);
    env.settle();
    assert!(!env.has("Cover") && !env.has_id("player-loading"));
    env.click("player-video");
    assert!(env.opening.was_sent(&Command::Pause), "it is the video that is pressed");
    assert_eq!(env.opening.opened.borrow().len(), 1);
}

#[gpui_kit::test]
fn the_keys_and_the_button_play_a_video_from_its_cover(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    for key in ["space", "k"] {
        let mut env = covered(cx, clip(), true);
        env.focus(|view| view.focus.clone());
        env.press(key);
        assert!(env.opening.was_sent(&Command::Play), "{key}");
    }
    let mut env = covered(cx, clip(), true);
    // There is nothing to go to or to pause yet.
    env.focus(|view| view.focus.clone());
    env.press("right");
    env.view.update(&mut env.visual, PlayerView::suspend);
    assert!(env.opening.opened.borrow().is_empty());
    env.click("player-play");
    assert!(env.opening.was_sent(&Command::Play));
}

/// It has its icon there, and plays from it.
#[gpui_kit::test]
fn a_video_windows_has_no_picture_of_plays_as_well(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = covered(cx, clip(), false);
    assert!(!env.has("Cover"));
    assert!(env.view.read_with(&env.visual, PlayerView::is_ready));
    env.click("player-video");
    assert!(env.opening.was_sent(&Command::Play));
}

/// It is there while the file is copied out, which can take a while.
#[gpui_kit::test]
fn a_video_in_an_archive_is_copied_out_once_its_cover_is_pressed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut archived = clip();
    archived.attrs |= attr::IN_ARCHIVE;
    let mut env = covered(cx, archived, true);
    assert!(env.has("Cover") && env.opening.opened.borrow().is_empty());
    let view = env.view.clone();
    env.visual.update(|window, cx| {
        view.update(cx, |view, cx| view.toggle_play(window, cx));
        assert!(matches!(view.read(cx).phase, Phase::Extracting));
        window.render_frame(cx);
        assert_eq!(window.find_all_by_label("Cover").len(), 1);
    });
    env.settle();
    assert_eq!(env.opening.opened.borrow()[0].0, Path::new("C:\\tmp\\clip.mp4"));
    assert!(env.opening.was_sent(&Command::Play));
}

#[gpui_kit::test]
fn what_is_chosen_over_a_cover_is_how_the_video_plays(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = covered(cx, clip(), true);
    env.click("player-mute");
    env.click("player-speed");
    env.click("player-play");
    let sent = env.opening.sent();
    let at = |command| sent.iter().position(|sent| *sent == command);
    assert!(at(Command::Muted(true)).is_some(), "{sent:?}");
    assert!(at(Command::Rate(1.25)) < at(Command::Play), "{sent:?}");
    assert!(env.has("Playback speed: 1.25×") && env.has("Unmute"));
    env.click("player-mute");
}

#[test]
fn a_cover_fits_its_place_and_is_no_larger_than_its_pixels() {
    let drawn = |(across, down): (f32, f32), (width, height): (i32, i32), density: f32| {
        let own = size_of_cover(size(DevicePixels(width), DevicePixels(height)), density);
        let drawn = drawn_in(own, size(px(across), px(down)), density);
        (f32::from(drawn.width), f32::from(drawn.height))
    };
    assert_eq!(drawn((400., 300.), (600, 900), 1.), (200., 300.));
    assert_eq!(drawn((400., 300.), (320, 240), 1.), (320., 240.));
    assert_eq!(drawn((400., 300.), (320, 240), 2.), (160., 120.));
    // Windows made this one smaller than its video, which fills the place.
    assert_eq!(drawn((1600., 900.), (1024, 576), 1.), (1600., 900.));
    // Its edges are on the screen's pixels.
    let (width, _) = drawn((333., 900.), (1000, 500), 1.25);
    assert_eq!(width * 1.25, (width * 1.25).round());
}
