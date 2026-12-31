//! The player, headless: a fake engine behind the view, so what is drawn, and what clicks and keys send, are seen
//! without Windows' media engine. The Arabic UI and Arabic content are used where direction or text matters.

mod cover;
mod silent;

use super::fake::{self, Answers, Opening};
use super::scrub::{STAYS_FOR, Scrub, ShowingChanged};
use super::sources::init_with;
use super::*;
use crate::components::preview::previewer::Previewer;
use crate::explorer::fake::file;
use crate::testing;
use glint_core::scrub::{Strip, VideoFrame};
use glint_model::entries::attr;
use glint_win::media::engine::{EngineError, MediaError};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
use gpui_kit::{TestAppContext, VisualTestContext, point, px};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::time::Duration;
use windows::Win32::Media::MediaFoundation::MF_E_UNSUPPORTED_BYTESTREAM_TYPE;

struct Env {
    view: Entity<PlayerView>,
    visual: VisualTestContext,
    opening: Rc<Opening>,
    answers: Rc<Answers>,
}

fn entry(name: &str, size: u64) -> FileEntry {
    file("C:\\media", name, size, 3)
}

/// A player for `entry`; `answers` is filled in by `setup` before it starts.
fn open_entry(cx: &mut TestAppContext, entry: FileEntry, kind: Kind, setup: impl FnOnce(&Answers)) -> Env {
    open_made(cx, setup, move |window, cx| PlayerView::new(entry, kind, window, cx))
}

/// The player that `make` makes, over the answers that `setup` fills in.
fn open_made(
    cx: &mut TestAppContext,
    setup: impl FnOnce(&Answers),
    make: impl FnOnce(&mut Window, &mut Context<PlayerView>) -> PlayerView + 'static,
) -> Env {
    let opening = Rc::new(Opening::default());
    let answers = Rc::new(Answers::default());
    setup(&answers);
    cx.update(|cx| {
        testing::init(cx);
        init_with(cx, fake::sources(&opening, &answers));
    });
    let (visual, view) = testing::open_window(cx, move |window, cx| cx.new(|cx| make(window, cx)));
    let mut env = Env {
        view,
        visual,
        opening,
        answers,
    };
    env.settle();
    env
}

fn open(cx: &mut TestAppContext, name: &str, kind: Kind) -> Env {
    open_entry(cx, entry(name, 5_000_000), kind, |_| {})
}

impl Env {
    /// A few frames, and everything that was waiting for them.
    fn settle(&mut self) {
        testing::frames(&mut self.visual);
    }

    /// The engine says these, in order.
    fn say(&mut self, events: impl IntoIterator<Item = Event>) {
        for event in events {
            self.opening.say(event);
        }
        self.settle();
    }

    fn has(&mut self, label: &str) -> bool {
        testing::has(&mut self.visual, label)
    }

    fn has_id(&mut self, id: impl Into<ElementId>) -> bool {
        testing::has_id(&mut self.visual, id)
    }

    fn click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
        });
        self.settle();
    }

    /// The width of an element drawn, in pixels.
    fn width_of(&mut self, id: &'static str) -> f32 {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            f32::from(window.find(id).bounds().size.width)
        })
    }

    /// Clicks an element that far across it (0 to 1).
    fn click_across(&mut self, id: &'static str, fraction: f32) {
        let width = self.width_of(id);
        assert!(width > 20., "{id} is {width} wide");
        self.visual
            .update(|window, cx| window.click_at(id, point(px(width * fraction), px(8.)), cx));
        self.settle();
    }

    fn press(&mut self, key: &str) {
        self.visual.update(|window, cx| window.press(key, cx));
        self.settle();
    }

    /// Gives the keyboard to one of the view's handles.
    fn focus(&mut self, pick: impl FnOnce(&PlayerView) -> FocusHandle) {
        let handle = self.view.read_with(&self.visual, |view, _| pick(view));
        self.visual.update(|window, cx| handle.focus(window, cx));
        self.settle();
    }

    fn last_seek(&self) -> Option<f64> {
        self.opening.last(|c| match c {
            Command::Seek(at) => Some(*at),
            _ => None,
        })
    }

    fn last_volume(&self) -> Option<f64> {
        self.opening.last(|c| match c {
            Command::Volume(v) => Some(*v),
            _ => None,
        })
    }

    fn read<T>(&self, f: impl FnOnce(&PlayerView) -> T) -> T {
        self.view.read_with(&self.visual, |view, _| f(view))
    }
}

#[gpui_kit::test]
fn a_video_opens_in_the_engine_and_shows_its_length_time_and_picture(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = open(cx, "clip.mp4", Kind::Video);
    assert_eq!(
        *env.opening.opened.borrow(),
        [(PathBuf::from("C:\\media\\clip.mp4"), Kind::Video)]
    );
    assert!(env.has("Video: clip.mp4"));
    env.say([Event::Loaded(fake::film(65., 1920, 1080))]);
    assert_eq!(env.read(PlayerView::duration), 65.);
    assert!(env.has("0:00 of 1:05"));
    // It asks for pictures the size it draws them: the measured box, in device pixels.
    let asked = env.opening.last(|c| match c {
        Command::Frame { width, height } => Some((*width, *height)),
        _ => None,
    });
    assert!(asked.is_some_and(|(w, h)| w > 100 && h > 100), "{asked:?}");
    assert!(!env.read(PlayerView::has_frame));
    env.opening
        .show(fake::picture(480, 270, [0x99, 0x66, 0x33, 255]), 480, 270);
    env.settle();
    assert!(env.read(PlayerView::has_frame));
    env.say([Event::Time(12.)]);
    assert!(env.has("0:12 of 1:05"));
    // A second picture replaces the first.
    env.opening.show(fake::picture(480, 270, [0, 0, 0, 255]), 480, 270);
    env.settle();
    assert!(env.read(PlayerView::has_frame));
}

#[gpui_kit::test]
fn it_plays_by_itself_in_quick_look_alone_and_not_once_settings_says_no(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = open(cx, "song.mp3", Kind::Audio);
    let plays = |env: &Env| env.opening.sent().iter().filter(|c| **c == Command::Play).count();
    assert_eq!(plays(&env), 0);
    let place = |env: &mut Env, place: Place| {
        env.visual.update(|window, cx| {
            cx.new(|cx| PlayerView::new(entry("song.mp3", 5_000_000), Kind::Audio, window, cx).at(place, cx))
        })
    };
    let _pane = place(&mut env, Place::Pane);
    assert_eq!(plays(&env), 0, "the pane waits for Play");
    let _over = place(&mut env, Place::QuickLook);
    assert_eq!(plays(&env), 1);
    env.visual
        .update(|_, cx| crate::state::update(cx, |s| s.quick_look.plays = false));
    let _silent = place(&mut env, Place::QuickLook);
    assert_eq!(plays(&env), 1);
}

#[gpui_kit::test]
fn play_and_pause_follow_the_engine_and_click_on_the_picture_toggles(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = open(cx, "clip.mp4", Kind::Video);
    env.say([Event::Loaded(fake::film(65., 640, 360))]);
    assert!(env.has("Play") && !env.has("Pause"));
    env.click("player-play");
    assert!(env.opening.was_sent(&Command::Play));
    // The button says Pause once the engine says it plays, not before.
    assert!(env.has("Play"));
    env.say([Event::Playing(true)]);
    assert!(env.read(PlayerView::is_playing));
    assert!(env.has("Pause") && !env.has("Play"));
    env.click("player-play");
    assert!(env.opening.was_sent(&Command::Pause));
    env.say([Event::Playing(false)]);
    assert!(env.has("Play"));
    // A click on the picture plays.
    let before = env.opening.sent().iter().filter(|c| **c == Command::Play).count();
    env.click("player-video");
    let after = env.opening.sent().iter().filter(|c| **c == Command::Play).count();
    assert_eq!(after, before + 1);
}

/// Issue #78: in Quick Look the arrows go to another item, so Ctrl goes with them to seek. What asks for it is told
/// whether there is anything to seek in.
#[gpui_kit::test]
fn what_holds_the_player_can_seek_in_it(cx: &mut TestAppContext) {
    use crate::components::preview::previewer::Previewer;

    let _guard = testing::lock();
    let mut env = open(cx, "song.mp3", Kind::Audio);
    env.say([Event::Loaded(fake::film(65., 0, 0)), Event::Time(12.)]);
    let by = |env: &mut Env, seconds: f64| {
        let view = env.view.clone();
        view.update(&mut env.visual, |view, cx| Previewer::seek_by(view, seconds, cx))
    };
    assert!(by(&mut env, 5.));
    assert_eq!(env.last_seek(), Some(17.));
    assert!(by(&mut env, -20.));
    assert_eq!(env.last_seek(), Some(0.), "not before the start");
}

#[gpui_kit::test]
fn the_keys_seek_change_the_volume_and_mute(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = open(cx, "clip.mp4", Kind::Video);
    env.say([Event::Loaded(fake::film(65., 640, 360)), Event::Time(12.)]);
    // Tab gets to the picture and to each slider.
    for pick in [
        |v: &PlayerView| v.focus.clone(),
        |v: &PlayerView| v.volume_focus.clone(),
        |v: &PlayerView| v.seek_focus.clone(),
    ] {
        let focus = env.read(pick);
        assert!(testing::tab_reaches(&mut env.visual, &focus));
    }
    env.press("right");
    assert_eq!(env.last_seek(), Some(17.));
    env.press("left");
    assert_eq!(
        env.last_seek(),
        Some(12.),
        "the engine's time hasn't moved; the view's has"
    );
    env.press("l");
    assert_eq!(env.last_seek(), Some(22.));
    env.press("j");
    assert_eq!(env.last_seek(), Some(12.));
    env.press("end");
    assert_eq!(env.last_seek(), Some(65.));
    env.press("home");
    assert_eq!(env.last_seek(), Some(0.));
    env.press("left");
    assert_eq!(env.last_seek(), Some(0.), "never before the start");
    env.press("space");
    assert!(env.opening.was_sent(&Command::Play));
    env.say([Event::Playing(true)]);
    env.press("k");
    assert!(env.opening.was_sent(&Command::Pause));
    env.press("down");
    assert!((env.last_volume().unwrap_or(0.) - 0.9).abs() < 1e-9);
    env.press("up");
    env.press("up");
    assert_eq!(env.last_volume(), Some(1.), "never past full");
    env.press("m");
    assert!(env.opening.was_sent(&Command::Muted(true)));
    assert!(env.read(PlayerView::is_muted) && env.has("Unmute"));
    env.press("m");
    assert!(env.opening.was_sent(&Command::Muted(false)));
}

#[gpui_kit::test]
fn the_seek_bar_follows_the_pointer_and_mirrors_in_arabic(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = open(cx, "clip.mp4", Kind::Video);
    // Before the length is known there is nowhere to seek.
    env.click_across("player-seek", 0.5);
    assert_eq!(env.last_seek(), None);
    env.say([Event::Loaded(fake::film(100., 640, 360))]);
    env.click_across("player-seek", 0.25);
    assert!(
        (env.last_seek().unwrap_or(-1.) - 25.).abs() < 1.,
        "{:?}",
        env.last_seek()
    );
    assert!((env.read(PlayerView::position) - 25.).abs() < 1.);
    assert!(env.has("Seek"));
    let role = env
        .visual
        .update(|window, _| window.try_find_by_label("Seek").and_then(|e| e.role()));
    assert_eq!(role, Some(Role::Slider));

    // In Arabic the bar starts at the right: the same click is near the end, and the left arrow goes later.
    testing::set_rtl(true);
    env.view.update(&mut env.visual, |_, cx| cx.notify());
    env.settle();
    env.click_across("player-seek", 0.1);
    assert!(
        (env.last_seek().unwrap_or(-1.) - 90.).abs() < 1.,
        "{:?}",
        env.last_seek()
    );
    env.say([Event::Time(10.)]);
    env.focus(|v| v.seek_focus.clone());
    env.press("left");
    assert_eq!(env.last_seek(), Some(15.));
    env.press("right");
    assert_eq!(env.last_seek(), Some(10.));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn volume_mute_and_speed_have_their_controls(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = open(cx, "clip.mp4", Kind::Video);
    env.say([Event::Loaded(fake::film(65., 640, 360))]);
    env.click_across("player-volume", 0.5);
    assert!(
        (env.last_volume().unwrap_or(-1.) - 0.5).abs() < 0.1,
        "{:?}",
        env.last_volume()
    );
    assert!(env.has("Volume"));
    env.click("player-mute");
    assert!(env.read(PlayerView::is_muted));
    assert!(env.has("Unmute"));
    // Raising the volume unmutes.
    env.view.update(&mut env.visual, |v, cx| v.set_volume(0.3, cx));
    assert!(!env.read(PlayerView::is_muted));
    assert!(env.opening.was_sent(&Command::Muted(false)));
    // The speed button goes through the speeds and round.
    assert!(env.has("Playback speed: 1×"));
    env.click("player-speed");
    assert_eq!(env.read(PlayerView::rate), 1.25);
    assert!(env.has("Playback speed: 1.25×"));
    assert!(env.opening.was_sent(&Command::Rate(1.25)));
    for _ in 0..5 {
        env.click("player-speed");
    }
    assert_eq!(env.read(PlayerView::rate), 1.);
    // The keys on the volume slider are its own: the arrows change the volume, not the time.
    env.view.update(&mut env.visual, |v, cx| v.set_volume(0.5, cx));
    env.focus(|v| v.volume_focus.clone());
    env.press("right");
    assert!((env.last_volume().unwrap_or(0.) - 0.6).abs() < 1e-9);
    testing::set_rtl(true);
    env.view.update(&mut env.visual, |_, cx| cx.notify());
    env.settle();
    env.press("right");
    assert!(
        (env.last_volume().unwrap_or(0.) - 0.5).abs() < 1e-9,
        "mirrored in Arabic"
    );
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_next_song_is_as_loud_as_the_last_was_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut first = open(cx, "a.mp3", Kind::Audio);
    first.click_across("player-volume", 0.5);
    let left = first.last_volume().expect("it was changed");
    assert!(left < 1.);
    let next = open(cx, "b.mp3", Kind::Audio);
    assert_eq!(next.last_volume(), Some(left));
    assert!(!next.opening.was_sent(&Command::Muted(true)));
    first.click("player-mute");
    let mut muted = open(cx, "c.mp3", Kind::Audio);
    assert!(muted.opening.was_sent(&Command::Muted(true)));
    assert!(muted.has("Unmute"));
}

#[gpui_kit::test]
fn a_video_that_ended_plays_again_from_the_start(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = open(cx, "clip.mp4", Kind::Video);
    env.say([
        Event::Loaded(fake::film(10., 640, 360)),
        Event::Playing(true),
        Event::Time(10.),
        Event::Ended,
    ]);
    assert!(env.read(|v| v.is_ended() && !v.is_playing()));
    env.click("player-play");
    let sent = env.opening.sent();
    let at = sent.iter().rposition(|c| *c == Command::Play).expect("Play was sent");
    assert_eq!(sent.get(at - 1), Some(&Command::Seek(0.)), "{sent:?}");
}

#[gpui_kit::test]
fn a_video_with_no_picture_shows_its_icon(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = open(cx, "talk.mp4", Kind::Video);
    env.say([Event::Loaded(fake::song(30.))]);
    // Nothing is asked for: there is no picture to size.
    assert_eq!(
        env.opening.last(|c| matches!(c, Command::Frame { .. }).then_some(())),
        None
    );
    assert!(env.has("0:00 of 0:30"));
}

#[gpui_kit::test]
fn a_recording_has_its_cover_a_waveform_and_no_pictures(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = open_entry(cx, entry("أغنية.mp3", 5_000_000), Kind::Audio, |answers| {
        *answers.cover.borrow_mut() = Some(fake::picture(64, 64, [1, 2, 3, 255]));
        *answers.peaks.borrow_mut() = Some((0..48).map(|i| glint_model::num::nearest_f32(i) / 47.).collect());
    });
    assert_eq!(env.opening.opened.borrow()[0].1, Kind::Audio);
    assert!(env.has("Recording: أغنية.mp3"));
    env.say([Event::Loaded(fake::song(200.))]);
    assert!(env.has("Cover"));
    assert!(env.has("Waveform: click to play from there"));
    assert!(env.read(|v| v.waveform().is_some()));
    assert!(!env.has_id("player-video"));
    assert_eq!(
        env.opening.last(|c| matches!(c, Command::Frame { .. }).then_some(())),
        None
    );
    // A click on the waveform moves there, and only moves.
    env.click_across("player-waveform", 0.5);
    assert!(
        (env.last_seek().unwrap_or(-1.) - 100.).abs() < 2.,
        "{:?}",
        env.last_seek()
    );
    assert!(!env.opening.was_sent(&Command::Play));
    // Mirrored in Arabic: the start of the recording is at the right.
    testing::set_rtl(true);
    env.view.update(&mut env.visual, |_, cx| cx.notify());
    env.settle();
    env.click_across("player-waveform", 0.1);
    assert!(
        (env.last_seek().unwrap_or(-1.) - 180.).abs() < 2.,
        "{:?}",
        env.last_seek()
    );
    // Arabic text in the name and in the labels.
    assert!(env.has("Recording: أغنية.mp3"));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_song_with_no_cover_shows_its_icon_and_a_huge_recording_has_no_waveform(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = open_entry(cx, entry("big.wav", wave::MAX_BYTES + 1), Kind::Audio, |answers| {
        *answers.peaks.borrow_mut() = Some(vec![0.5; 10]);
    });
    env.say([Event::Loaded(fake::song(5000.))]);
    assert!(env.has_id("player-icon") && !env.has("Cover"));
    assert!(env.read(|v| v.waveform().is_none()));
    assert!(!env.has("Waveform: click to play from there"));
    let mut env = open_entry(cx, entry("small.wav", 1000), Kind::Audio, |answers| {
        *answers.peaks.borrow_mut() = Some(vec![]);
    });
    env.say([Event::Loaded(fake::song(5.))]);
    assert!(env.read(|v| v.waveform().is_none()), "no bars is no waveform");
}

/// Quick Look's card is wide and low: the cover is at its start, and what plays the recording is beside it. The pane has
/// them one under the other.
#[gpui_kit::test]
fn on_quick_looks_card_a_recordings_controls_are_beside_its_cover(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = open_entry(cx, entry("song.mp3", 5_000_000), Kind::Audio, |answers| {
        *answers.cover.borrow_mut() = Some(fake::picture(64, 64, [1, 2, 3, 255]));
        *answers.peaks.borrow_mut() = Some(vec![0.5; 10]);
    });
    let bounds = |env: &mut Env, id: &'static str| testing::bounds_of(&mut env.visual, id);
    let show = |env: &mut Env, change: fn(&mut PlayerView)| {
        env.view.update(&mut env.visual, |view, cx| {
            change(view);
            cx.notify();
        });
        env.settle();
    };
    assert!(bounds(&mut env, "player-controls").top() > bounds(&mut env, "player-cover").bottom());

    show(&mut env, |view| view.room.is_at(Place::QuickLook));
    let (cover, controls) = (bounds(&mut env, "player-cover"), bounds(&mut env, "player-controls"));
    assert!(controls.left() > cover.right() && controls.bottom() <= cover.bottom());
    assert!(bounds(&mut env, "player-waveform").bottom() < controls.top());
    // The waveform takes a while to read, and its place is kept until it is there.
    show(&mut env, |view| view.peaks = Beside::Coming);
    assert!(!env.has_id("player-waveform"));
    assert_eq!(bounds(&mut env, "player-controls"), controls);
    // One without a cover has its icon in the cover's place.
    show(&mut env, |view| view.set_cover(Beside::None));
    assert_eq!(bounds(&mut env, "player-icon"), cover);

    let mut env = open_entry(cx, entry("أغنية.mp3", 5_000_000), Kind::Audio, |answers| {
        *answers.cover.borrow_mut() = Some(fake::picture(64, 64, [1, 2, 3, 255]));
    });
    testing::set_rtl(true);
    show(&mut env, |view| view.room.is_at(Place::QuickLook));
    let (cover, controls) = (bounds(&mut env, "player-cover"), bounds(&mut env, "player-controls"));
    assert!(controls.right() < cover.left(), "{controls:?} beside {cover:?}");
    testing::set_rtl(false);
}

/// Until then the preview before it stays, or its icon would show for a moment where its cover comes.
#[gpui_kit::test]
fn a_recording_is_ready_to_be_shown_once_its_cover_is_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = open(cx, "one.mp3", Kind::Audio);
    let next = env.visual.update(|window, cx| {
        let view = cx.new(|cx| PlayerView::new(entry("two.mp3", 1000), Kind::Audio, window, cx));
        assert!(!view.read(cx).is_ready(cx));
        view
    });
    env.settle();
    // It has none, which is known now.
    assert!(next.read_with(&env.visual, PlayerView::is_ready));
}

#[gpui_kit::test]
fn a_recording_in_an_archive_is_played_and_shown_from_its_copy(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut archived = entry("inside.mp3", 1000);
    archived.attrs |= attr::IN_ARCHIVE;
    let mut env = open_entry(cx, archived, Kind::Audio, |answers| {
        *answers.extracted.borrow_mut() = Some(Ok("C:\\tmp\\inside.mp3".into()));
        *answers.peaks.borrow_mut() = Some(vec![0.5; 10]);
    });
    let copy = Path::new("C:\\tmp\\inside.mp3");
    assert_eq!(env.opening.opened.borrow()[0].0, copy);
    env.say([Event::Loaded(fake::song(5.))]);
    assert_eq!(*env.answers.drawn.borrow(), [copy]);
    assert_eq!(*env.answers.covered.borrow(), [copy]);
    assert!(env.has("Waveform: click to play from there"));
}

/// Nothing is read from the archive while it plays, so Glint would forget the password in the middle of a long film.
#[gpui_kit::test]
fn what_plays_from_an_archive_has_its_password_in_use(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = open(cx, "film.mp4", Kind::Video);
    env.say([Event::Playing(true)]);
    assert!(env.read(|view| view.in_use.is_none()), "it isn't in one");

    let mut archived = entry("inside.mp4", 1000);
    archived.attrs |= attr::IN_ARCHIVE;
    let mut env = open_entry(cx, archived, Kind::Video, |answers| {
        *answers.extracted.borrow_mut() = Some(Ok("C:\\tmp\\inside.mp4".into()));
    });
    for (event, uses) in [
        (Event::Loaded(fake::film(60., 640, 360)), false),
        (Event::Playing(true), true),
        (Event::Time(1.), true),
        (Event::Playing(false), false),
        (Event::Playing(true), true),
        (Event::Ended, false),
    ] {
        env.say([event]);
        assert_eq!(env.read(|view| view.in_use.is_some()), uses);
    }
}

/// The card is given the copy that was made of the file in the archive, which FFmpeg can read.
#[gpui_kit::test]
fn a_video_in_an_archive_windows_cannot_play_offers_a_copy_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut archived = entry("inside.flv", 600 << 20);
    archived.attrs |= attr::IN_ARCHIVE;
    let mut env = open_entry(cx, archived, Kind::Video, |answers| {
        *answers.extracted.borrow_mut() = Some(Ok("C:\\tmp\\inside.flv".into()));
    });
    env.say([fake::stopped(MediaError::NotSupported)]);
    let card = env.read(|v| v.cant_play().cloned()).expect("the can't-play card");
    assert_eq!(
        card.read_with(&env.visual, |card, _| card.path().to_string()),
        "C:\\tmp\\inside.flv"
    );
}

#[gpui_kit::test]
fn a_file_that_cannot_be_copied_out_says_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut archived = entry("inside.mp4", 1000);
    archived.attrs |= attr::IN_ARCHIVE;
    let mut env = open_entry(cx, archived, Kind::Video, |answers| {
        *answers.extracted.borrow_mut() = Some(Err(glint_core::archive::Failure::Damaged(
            glint_core::archive::Damage::Zip("bad header".to_string()),
        )));
    });
    assert!(env.opening.opened.borrow().is_empty());
    assert!(env.has("Can't show this file · The archive is damaged: bad header."));
    assert!(!env.has("Try again"), "it would be damaged all the same");
}

/// The file itself is told from what keeps it from being played now.
#[gpui_kit::test]
fn a_file_is_opened_again_only_where_that_may_help(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = open(cx, "odd.mp3", Kind::Audio);
    env.say([fake::stopped(MediaError::Encrypted)]);
    assert!(env.has("This recording can't be played here · It's copy-protected."));
    assert!(!env.has("Try again"));

    let mut env = open(cx, "odd.mp3", Kind::Audio);
    env.say([Event::Failed(PlayError::Engine(EngineError::ResourceLost))]);
    assert!(env.has("This recording can't be played here · Something went wrong while reading it."));
    env.click("preview-error-details");
    assert!(env.has("the media engine lost a resource it plays with"));
    env.click("preview-try-again");
    assert_eq!(env.opening.opened.borrow().len(), 2);
    assert!(env.read(|v| v.failure().is_none()));
}

#[gpui_kit::test]
fn a_video_windows_cannot_play_offers_a_copy_that_plays(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    // Big enough that the copy waits for a click, so nothing runs behind the test.
    let mut env = open_entry(cx, entry("old.avi", 600 << 20), Kind::Video, |_| {});
    env.say([fake::stopped(MediaError::NotSupported)]);
    assert!(env.opening.is_dropped(), "the engine is let go of");
    let card = env.read(|v| v.cant_play().cloned()).expect("the can't-play card");
    assert!(env.has("This video doesn't play here as it is"));
    // The copy is ready: it plays.
    card.update(&mut env.visual, |_, cx| {
        cx.emit(CantPlayEvent::Ready("C:\\copies\\old.mp4".into()));
    });
    env.settle();
    let opened = env.opening.opened.borrow().clone();
    assert_eq!(opened.len(), 2);
    assert_eq!(opened[1], (PathBuf::from("C:\\copies\\old.mp4"), Kind::Video));
    assert!(env.read(|v| v.cant_play().is_none()));
    // The copy failing too is the end of it.
    env.say([fake::stopped(MediaError::NotSupported)]);
    assert!(env.has("This video can't be played here · It's damaged, or Windows has no codec for it."));
}

/// Windows has no reader for an AIFF, so its waveform comes from the copy.
#[gpui_kit::test]
fn a_recording_windows_cannot_play_offers_a_copy_and_has_its_waveform(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = open_entry(cx, entry("old.aiff", 600 << 10), Kind::Audio, |_| {});
    env.say([fake::stopped(MediaError::NotSupported)]);
    let card = env.read(|v| v.cant_play().cloned()).expect("the can't-play card");
    assert!(env.has("This recording doesn't play here as it is"));
    *env.answers.peaks.borrow_mut() = Some(vec![0.5; 10]);
    card.update(&mut env.visual, |_, cx| {
        cx.emit(CantPlayEvent::Ready("C:\\copies\\old.m4a".into()));
    });
    env.settle();
    env.say([Event::Loaded(fake::song(5.))]);
    let waveforms = [Path::new("C:\\media\\old.aiff"), Path::new("C:\\copies\\old.m4a")];
    assert_eq!(*env.answers.drawn.borrow(), waveforms);
    assert!(env.has("Waveform: click to play from there"));
    // The copy failing too is the end of it.
    env.say([fake::stopped(MediaError::Decode)]);
    assert!(env.has("This recording can't be played here · It's damaged, or Windows has no codec for it."));
}

/// A copy is no help where the file isn't what is wrong.
#[gpui_kit::test]
fn a_video_that_was_broken_off_is_opened_again_and_not_copied(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = open(cx, "clip.mp4", Kind::Video);
    env.say([Event::Failed(PlayError::Engine(EngineError::ResourceLost))]);
    assert!(env.read(|v| v.cant_play().is_none()));
    env.click("preview-try-again");
    assert_eq!(env.opening.opened.borrow().len(), 2);
}

struct Holder(Option<Entity<PlayerView>>);

impl Render for Holder {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        match &self.0 {
            Some(view) => div().size_full().child(view.clone()).into_any_element(),
            None => div().into_any_element(),
        }
    }
}

#[gpui_kit::test]
fn letting_go_of_the_view_stops_the_engine_and_a_playing_one_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let opening = Rc::new(Opening::default());
    let answers = Rc::new(Answers::default());
    cx.update(|cx| {
        testing::init(cx);
        init_with(cx, fake::sources(&opening, &answers));
    });
    let (mut visual, holder) = testing::open_window(cx, |window, cx| {
        let player = cx.new(|cx| PlayerView::new(entry("clip.mp4", 5_000_000), Kind::Video, window, cx));
        cx.new(|_| Holder(Some(player)))
    });
    visual.run_until_parked();
    opening.say(Event::Loaded(fake::film(60., 640, 360)));
    opening.say(Event::Playing(true));
    opening.show(fake::picture(64, 36, [9, 9, 9, 255]), 64, 36);
    visual.update(TestWindowExt::render_frame);
    visual.run_until_parked();
    assert!(!opening.is_dropped());
    holder.update(&mut visual, |holder, cx| {
        holder.0 = None;
        cx.notify();
    });
    visual.update(TestWindowExt::render_frame);
    visual.run_until_parked();
    assert!(opening.is_dropped(), "the sound stops with the view");
}

/// The pointer comes onto the tile and stays, for as long as it takes until its video's frames are read.
fn stays_on_tile(visual: &mut VisualTestContext) {
    visual.update(TestWindowExt::render_frame);
    visual.update(|window, cx| window.hover("video-scrub", cx));
    visual.executor().advance_clock(STAYS_FOR);
    for _ in 0..4 {
        visual.update(TestWindowExt::render_frame);
        visual.run_until_parked();
    }
}

#[gpui_kit::test]
fn the_pointer_on_a_tile_shows_the_frame_it_is_across_with_the_time(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let opening = Rc::new(Opening::default());
    let answers = Rc::new(Answers::default());
    answers.frames.set(Some(125.));
    cx.update(|cx| {
        testing::init(cx);
        init_with(cx, fake::sources(&opening, &answers));
    });
    let (mut visual, scrub) = testing::open_window(cx, |_, cx| {
        cx.new(|cx| Scrub::new(&entry("tile.mp4", 5_000_000), 128, cx))
    });
    let told = Rc::new(Cell::new(0));
    let telling = told.clone();
    visual.update(|_, cx| {
        cx.subscribe(&scrub, move |_, _: &ShowingChanged, _| telling.set(telling.get() + 1))
            .detach();
    });
    stays_on_tile(&mut visual);
    assert!(scrub.read_with(&visual, |s, _| s.frames().is_some()));
    // The middle of the tile is the sixth tenth, 62 seconds into 125.
    let at = scrub.read_with(&visual, |s, _| s.at()).expect("the pointer is on it");
    assert!((at - 0.5).abs() < 0.05, "{at}");
    assert!(visual.update(|window, _| window.try_find_by_label("At 1:02").is_some()));
    // The tile hears of it, to take its thumbnail away from under the frame (#48).
    assert!(scrub.read_with(&visual, |s, _| s.showing()));
    assert_eq!(told.get(), 1);
    // Off the tile it draws nothing again.
    scrub.update(&mut visual, Scrub::leave);
    visual.update(TestWindowExt::render_frame);
    assert!(scrub.read_with(&visual, |s, _| s.at().is_none() && !s.showing()));
    assert_eq!(told.get(), 2);
    assert!(visual.update(|window, _| window.try_find_by_label("At 1:02").is_none()));
}

#[gpui_kit::test]
fn a_tile_whose_frames_cannot_be_read_stays_quiet(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    cx.update(|cx| {
        testing::init(cx);
        init_with(
            cx,
            fake::sources(&Rc::new(Opening::default()), &Rc::new(Answers::default())),
        );
    });
    let (mut visual, scrub) = testing::open_window(cx, |_, cx| {
        cx.new(|cx| Scrub::new(&entry("bad.mp4", 5_000_000), 128, cx))
    });
    stays_on_tile(&mut visual);
    assert!(scrub.read_with(&visual, |s, _| s.frames().is_none()));
}

/// Bug: each video that the pointer crossed was read to its last frame, all at the same time ([#163]).
///
/// [#163]: https://github.com/shadijhade/glint/issues/163
#[gpui_kit::test]
fn a_video_is_read_only_while_the_pointer_stays_on_its_tile(cx: &mut TestAppContext) {
    type Asked = (Strip, async_channel::Sender<VideoFrame>);
    let _guard = testing::lock();
    testing::set_rtl(false);
    let asked: Rc<RefCell<Vec<Asked>>> = Rc::default();
    let asking = asked.clone();
    cx.update(|cx| {
        testing::init(cx);
        let mut sources = fake::sources(&Rc::default(), &Rc::default());
        sources.frames = Rc::new(move |strip| {
            let (sender, read) = async_channel::unbounded();
            asking.borrow_mut().push((strip, sender));
            read
        });
        init_with(cx, sources);
    });
    let (mut visual, scrub) = testing::open_window(cx, |_, cx| {
        cx.new(|cx| Scrub::new(&entry("crossed.mp4", 5_000_000), 128, cx))
    });
    let entered = |visual: &mut VisualTestContext, stays: Duration| {
        scrub.update(visual, Scrub::enter);
        visual.executor().advance_clock(stays);
        visual.run_until_parked();
    };

    // One that only crosses the tile.
    entered(&mut visual, STAYS_FOR / 2);
    scrub.update(&mut visual, Scrub::leave);
    visual.executor().advance_clock(STAYS_FOR);
    visual.run_until_parked();
    assert!(asked.borrow().is_empty());

    // One that stays, until two of the frames are there.
    entered(&mut visual, STAYS_FOR);
    {
        let asked = asked.borrow();
        let [(strip, frames)] = asked.as_slice() else {
            panic!("asked {} times", asked.len())
        };
        assert_eq!(strip.there, [false; scrub::COUNT]);
        assert!(strip.pointer.upgrade().is_some());
        for place in [0, 1] {
            frames.try_send(fake::frame(place, 60.)).expect("it listens");
        }
    }
    visual.run_until_parked();
    scrub.update(&mut visual, Scrub::leave);
    visual.run_until_parked();
    {
        let asked = asked.borrow();
        let (strip, frames) = &asked[0];
        assert!(strip.pointer.upgrade().is_none(), "nobody wants the others");
        assert!(frames.try_send(fake::frame(2, 60.)).is_err());
    }

    // It comes back: the two are there, and only the others are read.
    entered(&mut visual, STAYS_FOR);
    let there: Vec<_> = asked.borrow().iter().map(|(strip, _)| strip.there.clone()).collect();
    assert_eq!(there.len(), 2);
    assert_eq!(there[1][..3], [true, true, false]);
}

#[gpui_kit::test]
fn a_video_written_over_under_its_name_shows_its_own_frames(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let answers = Rc::new(Answers::default());
    cx.update(|cx| {
        testing::init(cx);
        init_with(cx, fake::sources(&Rc::new(Opening::default()), &answers));
    });
    // The seconds of the frames a scrub of `video` shows, the pointer on its tile.
    let scrubbed = |cx: &mut TestAppContext, video: FileEntry| {
        let (mut visual, scrub) = testing::open_window(cx, move |_, cx| cx.new(|cx| Scrub::new(&video, 128, cx)));
        stays_on_tile(&mut visual);
        scrub.read_with(&visual, |s, _| s.frames().map(|frames| frames.seconds))
    };
    let first = entry("tile.mp4", 5_000_000);
    answers.frames.set(Some(125.));
    assert_eq!(scrubbed(cx, first.clone()), Some(125.));
    // Another video of the same size is saved under the name: its frames are read, not the first one's kept.
    answers.frames.set(Some(60.));
    let written_over = FileEntry {
        modified: first.modified + 1,
        ..first
    };
    assert_eq!(scrubbed(cx, written_over), Some(60.));
}

/// What plays in the pane would go on playing under Quick Look, out of reach and beside what plays there.
#[gpui_kit::test]
fn a_video_playing_in_the_pane_stops_when_quick_look_opens_over_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = crate::components::preview::tests::setup(cx);
    let opening = Rc::new(Opening::default());
    let sources = fake::sources(&opening, &Rc::default());
    env.visual.update(|_, cx| init_with(cx, sources));
    env.select("movie.mp4");
    opening.say(Event::Loaded(fake::film(65., 640, 360)));
    opening.say(Event::Playing(true));
    env.settle();
    assert!(!opening.was_sent(&Command::Pause));
    env.look();
    assert!(opening.was_sent(&Command::Pause));
}

/// Bug: a song went on after its window was closed to the tray, with nothing on screen to stop it.
#[gpui_kit::test]
fn what_plays_is_paused_and_kept_when_the_window_is_put_away(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = crate::components::preview::tests::setup(cx);
    let opening = Rc::new(Opening::default());
    let sources = fake::sources(&opening, &Rc::default());
    env.visual.update(|_, cx| init_with(cx, sources));
    env.select("movie.mp4");
    opening.say(Event::Loaded(fake::film(65., 640, 360)));
    opening.say(Event::Playing(true));
    env.settle();
    let pane = env.pane.clone();
    env.visual.update(|_, cx| pane.update(cx, |pane, cx| pane.pause(cx)));
    let pauses = || opening.sent().iter().filter(|c| **c == Command::Pause).count();
    assert_eq!(pauses(), 1);
    // In Quick Look, which pauses the pane's as it opens.
    env.look();
    assert_eq!(pauses(), 2);
    env.visual.update(|_, cx| crate::components::preview::look::pause(cx));
    assert_eq!(pauses(), 3);
    assert!(!opening.is_dropped(), "it can go on");
}

#[gpui_kit::test]
fn every_control_has_a_name_and_none_is_named_twice(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = open_entry(cx, entry("clip.mp4", 5_000_000), Kind::Video, |_| {});
    env.say([Event::Loaded(fake::film(65., 640, 360))]);
    for label in [
        "Play",
        "Mute",
        "Seek",
        "Volume",
        "Playback speed: 1×",
        "Player controls",
    ] {
        let count = env.visual.update(|window, cx| {
            window.render_frame(cx);
            window.find_all_by_label(label).len()
        });
        assert_eq!(count, 1, "{label}");
    }
}

#[test]
fn a_failure_is_noted_with_each_of_its_sources() {
    let thread = PlayError::Thread(std::io::Error::other("no threads left"));
    assert_eq!(
        WithSources(&thread).to_string(),
        "the player's thread couldn't be started: no threads left"
    );
    let stopped = PlayError::Engine(EngineError::Stopped {
        error: MediaError::Decode,
        code: None,
    });
    assert_eq!(
        WithSources(&stopped).to_string(),
        "the media engine stopped: the file couldn't be decoded"
    );
    // Windows' description of the code follows, in the language of this PC.
    let coded = PlayError::Engine(EngineError::Stopped {
        error: MediaError::NotSupported,
        code: Some(windows::core::Error::from_hresult(MF_E_UNSUPPORTED_BYTESTREAM_TYPE)),
    });
    let note = WithSources(&coded).to_string();
    let words = note.strip_prefix("the media engine stopped: Windows has no codec or reader for the file: ");
    assert!(words.is_some_and(|words| !words.is_empty()), "{note}");
    let lost = PlayError::Engine(EngineError::ResourceLost);
    assert_eq!(
        WithSources(&lost).to_string(),
        "the media engine lost a resource it plays with"
    );
}
