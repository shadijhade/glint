//! A video that plays without its sound: why it does, and FFmpeg for one that needs it.

use super::*;
use crate::components::settings::tests::{Fake as Installs, lock, tool};
use crate::components::settings::tools::Tools;
use glint_model::store::PreviewPlace;
use windows::Win32::Media::MediaFoundation::MF_E_CANNOT_CREATE_SINK;

const NEEDS: &str = "Windows can't play this video's sound. FFmpeg can.";

fn film_with(sound: Sound) -> Event {
    Event::Loaded(Facts {
        sound,
        ..fake::film(65., 640, 360)
    })
}

/// A video whose sound needs FFmpeg, on a PC without it, and what installs it there.
fn needs_ffmpeg(cx: &mut TestAppContext) -> (Env, Arc<Installs>) {
    let installs = Arc::new(Installs::new());
    lock(&installs.tools).push(tool("ffmpeg", "FFmpeg", None));
    let tools = installs.clone();
    let mut env = open_entry(cx, entry("film.mkv", 5_000_000), Kind::Video, |answers| {
        *answers.tools.borrow_mut() = Some(tools);
    });
    env.say([film_with(Sound::NeedsFfmpeg), Event::Playing(true)]);
    (env, installs)
}

#[gpui_kit::test]
fn a_video_whose_sound_needs_ffmpeg_goes_on_with_it_once_that_is_installed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (mut env, installs) = needs_ffmpeg(cx);
    assert!(env.has(NEEDS) && env.has("Install FFmpeg"));
    assert!(!env.has("Mute") && !env.has("Volume"), "there is nothing to mute");
    env.click("settings-button-needed-ffmpeg-install");
    assert_eq!(installs.calls(), ["tool_install ffmpeg"]);
    let asks = env.opening.sent().iter().filter(|c| **c == Command::TrySound).count();
    assert_eq!(asks, 1);
    assert!(!env.has("Install FFmpeg"));
    env.say([film_with(Sound::Plays)]);
    assert!(env.has("Mute") && env.has("Volume") && !env.has(NEEDS));
    assert_eq!(env.opening.opened.borrow().len(), 1, "it isn't opened again");
    assert!(env.read(PlayerView::is_playing));
}

#[gpui_kit::test]
fn the_video_gets_its_sound_too_when_ffmpeg_is_installed_from_settings(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (mut env, installs) = needs_ffmpeg(cx);
    let settings = env.visual.update(|_, cx| cx.new(|cx| Tools::new(installs, cx)));
    env.visual.update(|window, cx| {
        settings.update(cx, |tools, cx| tools.install("ffmpeg".into(), window, cx));
    });
    env.settle();
    assert!(env.opening.was_sent(&Command::TrySound));
    assert!(!env.has("Install FFmpeg"));
}

/// There is no room for the offer at the foot of the sidebar. The sign says it there.
#[gpui_kit::test]
fn with_little_room_a_sign_says_that_the_sound_needs_ffmpeg(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (mut env, _) = needs_ffmpeg(cx);
    env.visual
        .update(|_, cx| crate::state::update(cx, |s| s.preview_place = PreviewPlace::Sidebar));
    env.view.update(&mut env.visual, |view, cx| {
        view.room.is_at(Place::Pane);
        cx.notify();
    });
    env.settle();
    assert!(env.has(NEEDS) && !env.has("Install FFmpeg"));
}

/// The volume is how loud the next song or video begins, so one that can't be heard leaves it as it is.
#[gpui_kit::test]
fn a_sound_that_cannot_be_played_says_why_and_leaves_the_volume(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = open(cx, "film.mkv", Kind::Video);
    env.focus(|view| view.focus.clone());
    for (sound, why) in [
        (Sound::Unplayable, "This video's sound can't be played here."),
        (Sound::NoDevice, "Windows has no device to play sound on right now."),
        // Without core there is nothing to install it with.
        (Sound::NeedsFfmpeg, NEEDS),
    ] {
        env.say([film_with(sound)]);
        assert!(
            env.has(why) && !env.has("Mute") && !env.has("Install FFmpeg"),
            "{sound:?}"
        );
        env.press("m");
        env.press("down");
        assert_eq!(
            (env.read(PlayerView::is_muted), env.last_volume()),
            (false, None),
            "{sound:?}"
        );
    }
    env.say([film_with(Sound::Plays)]);
    env.press("m");
    assert!(env.read(PlayerView::is_muted));
}

/// A copy of a song would be no louder.
#[gpui_kit::test]
fn a_song_with_nothing_to_play_it_on_says_so_and_offers_no_copy(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = open(cx, "song.mp3", Kind::Audio);
    env.say([Event::Failed(PlayError::Engine(EngineError::Stopped {
        error: MediaError::NotSupported,
        code: Some(MF_E_CANNOT_CREATE_SINK.into()),
    }))]);
    assert!(env.read(|view| view.cant_play().is_none()));
    assert!(env.has("This recording can't be played here · Windows has no device to play sound on right now."));
    // Headphones may be there by now.
    env.click("preview-try-again");
    assert_eq!(env.opening.opened.borrow().len(), 2);
}
