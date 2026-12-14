//! The copy that plays, for a video or a recording the player can't play as it is.
//!
//! A small view the preview pane places in place of the player, not a dialog. It talks to the player with
//! [`CantPlayEvent::Ready`], so it works with whatever plays. [`Backend`] makes the playable copy, which the card
//! stops with a flag of its own when Stop is pressed or the card goes.
//!
//! When a file on disk fails to play, call `media_tools::cant_play(cx, path, kind, size)`, subscribe to
//! [`CantPlayEvent::Ready`] and play the copy at that path.

use super::action_run::{CoreError, Fut, Tooling};
use crate::components::preview::player::Kind;
use crate::core_bridge::CallError;
use crate::kit::prelude::*;
use crate::{core_bridge, t, theme};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// A file this big waits for a click before a playable copy is made (`512 * 1024 * 1024`).
const AUTOMATIC_BELOW: u64 = 512 * 1024 * 1024;

/// The calls into glint-core for the playable copy. The app uses [`CoreBackend`]; tests a fake.
pub trait Backend: Send + Sync {
    /// A copy of the file that plays, made once and kept: its path. `progress` gets how far along it is, 0 to 1.
    /// Setting `stop` stops this copy, which then ends as [`CallError::Cancelled`].
    fn playable(
        &self,
        path: String,
        progress: glint_core::host::ipc::Channel<f32>,
        stop: Arc<AtomicBool>,
    ) -> Fut<String, CallError>;
    /// What the install cards ask about tools (none: every tool counts as there).
    fn tools(&self) -> Option<Arc<dyn crate::components::settings::Backend>>;
}

/// glint-core's playable copy.
pub struct CoreBackend {
    app: glint_core::host::AppHandle,
}

impl CoreBackend {
    /// The backend over core's handle (from `core_bridge::Core`).
    #[must_use]
    pub fn new(app: glint_core::host::AppHandle) -> Self {
        Self { app }
    }
}

impl Backend for CoreBackend {
    fn playable(
        &self,
        path: String,
        progress: glint_core::host::ipc::Channel<f32>,
        stop: Arc<AtomicBool>,
    ) -> Fut<String, CallError> {
        let making = glint_core::media_tools::media_playable(path.into(), progress, stop);
        core_bridge::call(async move { making.await.map_err(CallError::new) })
    }

    fn tools(&self) -> Option<Arc<dyn crate::components::settings::Backend>> {
        Some(Arc::new(crate::components::settings::CoreBackend::new(
            self.app.clone(),
        )))
    }
}

/// Stands in when core isn't started (never in the app).
struct Unavailable;

impl Backend for Unavailable {
    fn playable(
        &self,
        _: String,
        _: glint_core::host::ipc::Channel<f32>,
        _: Arc<AtomicBool>,
    ) -> Fut<String, CallError> {
        Box::pin(async { Err(CallError::Failed(CoreError::NotRunning.to_string())) })
    }
    fn tools(&self) -> Option<Arc<dyn crate::components::settings::Backend>> {
        None
    }
}

/// The backend for the app: core's, or a stand-in without core.
fn backend_of(cx: &App) -> Arc<dyn Backend> {
    match cx.try_global::<core_bridge::Core>() {
        Some(core) => Arc::new(CoreBackend::new(core.app.clone())),
        None => Arc::new(Unavailable),
    }
}

/// What the card reports to the preview pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CantPlayEvent {
    /// The copy is made: play the file at this path.
    Ready(String),
}

impl EventEmitter<CantPlayEvent> for CantPlay {}

/// For a file the player can't play (an FLV, an AIFF, an MKV of codecs it lacks): FFmpeg makes a copy it can,
/// remuxed as stored when only the container is the problem (seconds), converted otherwise; the copy is kept for
/// next time. A file under 512 MB starts at once; a big one waits for a click, so selecting it doesn't set the PC
/// converting. The copy under way stops when the card goes, so arrowing past videos leaves none converting.
pub struct CantPlay {
    path: String,
    kind: Kind,
    /// Whether the copy starts without a click: a file under 512 MB, until Stop is pressed.
    automatic: bool,
    started: bool,
    /// How far the copy is, 0 to 1, while it is made.
    part: Option<f32>,
    /// Stops the copy under way, and only that one.
    stop: Option<Arc<AtomicBool>>,
    error: Option<SharedString>,
    backend: Arc<dyn Backend>,
    gate: Tooling,
    _subscriptions: Vec<Subscription>,
}

impl CantPlay {
    /// The card for the file at `path`, `size` bytes of a video or a recording, calling `backend`. It starts when FFmpeg
    /// is there.
    pub fn new(path: String, kind: Kind, size: u64, backend: Arc<dyn Backend>, cx: &mut Context<Self>) -> Self {
        let gate = Tooling::from_backend(backend.tools(), cx);
        let subscriptions = gate
            .observe(cx, |this, cx| {
                this.begin(cx);
                cx.notify();
            })
            .into_iter()
            .collect();
        let mut this = Self {
            path,
            kind,
            automatic: size < AUTOMATIC_BELOW,
            started: false,
            part: None,
            stop: None,
            error: None,
            backend,
            gate,
            _subscriptions: subscriptions,
        };
        this.begin(cx);
        this
    }

    /// The file a copy is made of.
    #[cfg(test)]
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// How far the copy is, 0 to 1, while it is made.
    #[cfg(test)]
    #[must_use]
    pub fn part(&self) -> Option<f32> {
        self.part
    }

    /// Why the last try failed, if it did.
    #[cfg(test)]
    #[must_use]
    pub fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }

    /// Starts at once when FFmpeg is there and the file isn't big.
    fn begin(&mut self, cx: &mut Context<Self>) {
        if !self.started && self.automatic && self.gate.ready("ffmpeg", cx) {
            self.started = true;
            self.make(cx);
        }
    }

    /// Makes the copy (`make`).
    pub fn make(&mut self, cx: &mut Context<Self>) {
        if self.part.is_some() {
            return;
        }
        self.error = None;
        self.part = Some(0.);
        cx.notify();
        let (channel, receiver) = core_bridge::stream::<f32>();
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = Some(stop.clone());
        let call = self.backend.playable(self.path.clone(), channel, stop);
        cx.spawn(async move |this, cx| {
            while let Ok(mut latest) = receiver.recv().await {
                while let Ok(newer) = receiver.try_recv() {
                    latest = newer;
                }
                let alive = this.update(cx, |this, cx| {
                    if this.part.is_some() {
                        this.part = Some(latest);
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let result = call.await;
            this.update(cx, |this, cx| {
                this.part = None;
                this.stop = None;
                match result {
                    Ok(copy) => cx.emit(CantPlayEvent::Ready(copy)),
                    Err(CallError::Failed(reason)) => this.error = Some(reason.into()),
                    // Stopped, it waits for a click from then on, as a big file's card does.
                    Err(CallError::Cancelled) => this.automatic = false,
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Stops the copy under way, if there is one (`Stop`).
    fn stop(&self) {
        if let Some(stop) = &self.stop {
            stop.store(true, Ordering::SeqCst);
        }
    }
}

impl Drop for CantPlay {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Render for CantPlay {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let (title, glyph) = match self.kind {
            Kind::Video => (t!("This video doesn't play here as it is"), IconName::Film),
            Kind::Audio => (t!("This recording doesn't play here as it is"), IconName::Music),
        };
        let ready = self.gate.ready("ffmpeg", cx);
        let card = self.gate.card(
            "ffmpeg",
            t!("FFmpeg makes a copy that plays here, usually in seconds."),
            glyph,
            cx,
        );
        let part = self.part;
        col()
            .id("cant-play")
            .role(Role::Group)
            .aria_label(title.clone())
            .test_support()
            .max_w(space(112.))
            .items_center()
            .gap(space(3.))
            .text_center()
            .text_size(theme::size::SM)
            .child(icon(glyph).size_8().text_color(t.muted_foreground))
            .child(div().font_weight(FontWeight::MEDIUM).child(title))
            .children(card)
            .when_some(part, |this, part| {
                let words = t!("Making a copy that plays · {n}%", n = (part * 100.).round());
                this.child(
                    col()
                        .id("cant-play-progress")
                        .role(Role::ProgressIndicator)
                        .aria_label(words.clone())
                        .test_support()
                        .w(space(64.))
                        .gap(space(1.))
                        .child(
                            align_row(2.)
                                .justify_center()
                                .text_size(theme::size::XS)
                                .text_color(t.muted_foreground)
                                .child(Spinner::new())
                                .child(words),
                        )
                        .child(
                            row_start()
                                .h(space(1.5))
                                .w_full()
                                .overflow_hidden()
                                .rounded_full()
                                .bg(t.muted)
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(part.clamp(0., 1.)))
                                        .rounded_full()
                                        .bg(t.primary),
                                ),
                        )
                        .child(
                            Button::new("cant-play-stop")
                                .ghost()
                                .compact()
                                .label(t!("Stop"))
                                .on_click(cx.listener(|this, _, _, _| this.stop())),
                        ),
                )
            })
            .when(
                ready && !self.automatic && part.is_none() && self.error.is_none(),
                |this| {
                    this.child(
                        Button::new("cant-play-make")
                            .primary()
                            .icon(glyph)
                            .label(t!("Make a copy that plays"))
                            .on_click(cx.listener(|this, _, _, cx| this.make(cx))),
                    )
                },
            )
            .when_some(self.error.clone(), |this, error| {
                this.child(
                    div()
                        .id("cant-play-error")
                        .role(Role::Alert)
                        .aria_label(error.clone())
                        .test_support()
                        .text_size(theme::size::XS)
                        .text_color(t.destructive)
                        .child(error),
                )
                .when(ready, |this| {
                    this.child(
                        Button::new("cant-play-retry")
                            .outline()
                            .label(t!("Try again"))
                            .on_click(cx.listener(|this, _, _, cx| this.make(cx))),
                    )
                })
            })
    }
}

/// The card for a file the player can't play, calling core; `size` is the file's size in bytes.
pub fn cant_play(cx: &mut App, path: String, kind: Kind, size: u64) -> Entity<CantPlay> {
    let backend = backend_of(cx);
    cx.new(|cx| CantPlay::new(path, kind, size, backend, cx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, click, has, role_of};
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{TestAppContext, VisualTestContext};
    use std::sync::{Mutex, PoisonError};

    /// A backend with canned answers; a run waits for `release` when it has one. Each run's stop flag is kept.
    struct Fake {
        copies: Mutex<Vec<Result<String, CallError>>>,
        release: Option<async_channel::Receiver<()>>,
        made: Mutex<usize>,
        stops: Mutex<Vec<Arc<AtomicBool>>>,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                copies: Mutex::new(vec![Ok("C:\\tmp\\copy.mp4".to_string())]),
                release: None,
                made: Mutex::new(0),
                stops: Mutex::new(Vec::new()),
            }
        }

        /// Whether the `run`th run (from 0) was told to stop.
        fn stopped(&self, run: usize) -> bool {
            let stops = self.stops.lock().unwrap_or_else(PoisonError::into_inner);
            stops.get(run).is_some_and(|stop| stop.load(Ordering::SeqCst))
        }

        fn made(&self) -> usize {
            self.made.lock().map_or(0, |n| *n)
        }
    }

    impl Backend for Fake {
        fn playable(
            &self,
            _: String,
            progress: glint_core::host::ipc::Channel<f32>,
            stop: Arc<AtomicBool>,
        ) -> Fut<String, CallError> {
            if let Ok(mut n) = self.made.lock() {
                *n += 1;
            }
            self.stops.lock().unwrap_or_else(PoisonError::into_inner).push(stop);
            let _ = progress.send(0.4);
            let answer = {
                let mut copies = self.copies.lock().unwrap_or_else(PoisonError::into_inner);
                if copies.len() > 1 {
                    copies.remove(0)
                } else {
                    copies
                        .first()
                        .cloned()
                        .unwrap_or_else(|| Err(CallError::Failed("none".into())))
                }
            };
            let release = self.release.clone();
            Box::pin(async move {
                if let Some(release) = release {
                    let _ = release.recv().await;
                }
                answer
            })
        }

        fn tools(&self) -> Option<Arc<dyn crate::components::settings::Backend>> {
            None
        }
    }

    fn settle(cx: &mut VisualTestContext, done: impl FnMut(&mut VisualTestContext) -> bool) {
        testing::settle(cx, "the view's state", done);
    }

    fn present(cx: &mut VisualTestContext, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.try_find(id).is_some()
        })
    }

    #[test]
    fn the_icons_this_file_draws_are_embedded() {
        use gpui_kit::AssetSource as _;
        use gpui_kit::assets::AllAssets;
        for path in [IconName::Film.path(), IconName::Music.path()] {
            assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
        }
    }

    fn card(cx: &mut TestAppContext, fake: &Arc<Fake>, size: u64) -> (VisualTestContext, Entity<CantPlay>) {
        cx.update(testing::init);
        let backend: Arc<dyn Backend> = fake.clone();
        testing::open_window(cx, move |_, cx| {
            cx.new(|cx| CantPlay::new("C:\\v\\old.avi".into(), Kind::Video, size, backend, cx))
        })
    }

    fn ready_events(
        cx: &mut VisualTestContext,
        card: &Entity<CantPlay>,
    ) -> std::rc::Rc<std::cell::RefCell<Vec<String>>> {
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = seen.clone();
        cx.update(|_, cx| {
            cx.subscribe(card, move |_, event: &CantPlayEvent, _| {
                let CantPlayEvent::Ready(path) = event;
                sink.borrow_mut().push(path.clone());
            })
            .detach();
        });
        seen
    }

    #[gpui_kit::test]
    fn a_small_video_gets_its_copy_at_once_and_says_how_far_it_is(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (release, held) = async_channel::bounded(1);
        let mut fake = Fake::new();
        fake.release = Some(held);
        let fake = Arc::new(fake);
        let (mut visual, card) = card(cx, &fake, 10 * 1024 * 1024);
        let ready = ready_events(&mut visual, &card);
        assert_eq!(
            role_of(&mut visual, "This video doesn't play here as it is"),
            Some(Role::Group)
        );
        settle(&mut visual, |cx| has(cx, "Making a copy that plays · 40%"));
        assert_eq!(
            role_of(&mut visual, "Making a copy that plays · 40%"),
            Some(Role::ProgressIndicator)
        );
        assert_eq!(fake.made(), 1);
        assert!(!present(&mut visual, "cant-play-make"), "it started by itself");
        click(&mut visual, "cant-play-stop");
        assert!(fake.stopped(0));
        release.try_send(()).ok();
        settle(&mut visual, |_| !ready.borrow().is_empty());
        assert_eq!(*ready.borrow(), ["C:\\tmp\\copy.mp4"]);
        assert_eq!(card.read_with(&visual, |c, _| c.part()), None);
    }

    #[gpui_kit::test]
    fn a_big_video_waits_for_a_click_and_a_failure_can_be_tried_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let fake = Arc::new(Fake::new());
        if let Ok(mut copies) = fake.copies.lock() {
            *copies = vec![
                Err(CallError::Failed("Not enough room".to_string())),
                Ok("C:\\tmp\\copy.mp4".to_string()),
            ];
        }
        let (mut visual, card) = card(cx, &fake, 600 * 1024 * 1024);
        let ready = ready_events(&mut visual, &card);
        visual.run_until_parked();
        assert_eq!(fake.made(), 0, "a big video doesn't set the PC converting by itself");
        click(&mut visual, "cant-play-make");
        settle(&mut visual, |cx| has(cx, "Not enough room"));
        assert_eq!(role_of(&mut visual, "Not enough room"), Some(Role::Alert));
        assert!(ready.borrow().is_empty());
        assert!(!present(&mut visual, "cant-play-make") && present(&mut visual, "cant-play-retry"));
        click(&mut visual, "cant-play-retry");
        settle(&mut visual, |_| !ready.borrow().is_empty());
        assert_eq!(fake.made(), 2);
        assert!(!has(&mut visual, "Not enough room"));
    }

    #[gpui_kit::test]
    fn a_stopped_copy_is_not_an_error_and_arabic_works(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let fake = Arc::new(Fake::new());
        if let Ok(mut copies) = fake.copies.lock() {
            *copies = vec![Err(CallError::Cancelled)];
        }
        let (mut visual, card) = card(cx, &fake, 1024);
        let ready = ready_events(&mut visual, &card);
        settle(&mut visual, |_| fake.made() == 1);
        visual.run_until_parked();
        assert!(ready.borrow().is_empty());
        assert_eq!(card.read_with(&visual, |c, _| c.error().cloned()), None);
        assert!(!present(&mut visual, "cant-play-error"));

        testing::set_rtl(true);
        visual.update(|_, cx| card.update(cx, |_, cx| cx.notify()));
        assert_eq!(
            role_of(&mut visual, "This video doesn't play here as it is"),
            Some(Role::Group)
        );
        testing::set_rtl(false);
    }

    /// With the same video in the preview pane and in Quick Look, Stop in one leaves the other's copy going.
    #[gpui_kit::test]
    fn stop_stops_its_own_copy_and_no_other(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (_release, held) = async_channel::bounded::<()>(1);
        let mut fake = Fake::new();
        fake.release = Some(held);
        let fake = Arc::new(fake);
        let (mut pane, _first) = card(cx, &fake, 10 * 1024 * 1024);
        let (_quick_look, _second) = card(cx, &fake, 10 * 1024 * 1024);
        assert_eq!(fake.made(), 2);
        click(&mut pane, "cant-play-stop");
        assert!(fake.stopped(0));
        assert!(!fake.stopped(1));
    }

    /// Arrowing past a video lets its card go, and the copy it was making stops with it.
    #[gpui_kit::test]
    fn a_card_that_goes_stops_its_copy(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (_release, held) = async_channel::bounded::<()>(1);
        let mut fake = Fake::new();
        fake.release = Some(held);
        let fake = Arc::new(fake);
        cx.update(testing::init);
        let backend: Arc<dyn Backend> = fake.clone();
        let card = cx.update(|cx| {
            cx.new(|cx| CantPlay::new("C:\\v\\old.avi".into(), Kind::Video, 10 * 1024 * 1024, backend, cx))
        });
        assert_eq!(fake.made(), 1);
        assert!(!fake.stopped(0));
        drop(card);
        cx.update(|_| {});
        assert!(fake.stopped(0));
    }

    /// A copy stopped on a small video's card can be made again from the card.
    #[gpui_kit::test]
    fn a_stopped_copy_can_be_made_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (release, held) = async_channel::bounded::<()>(1);
        let mut fake = Fake::new();
        fake.release = Some(held);
        // Stopped, a run ends as core's does, cancelled.
        fake.copies = Mutex::new(vec![Err(CallError::Cancelled), Ok("C:\\tmp\\copy.mp4".to_string())]);
        let fake = Arc::new(fake);
        let (mut visual, card) = card(cx, &fake, 10 * 1024 * 1024);
        let ready = ready_events(&mut visual, &card);
        click(&mut visual, "cant-play-stop");
        release.try_send(()).ok();
        settle(&mut visual, |cx| present(cx, "cant-play-make"));
        click(&mut visual, "cant-play-make");
        release.try_send(()).ok();
        settle(&mut visual, |_| !ready.borrow().is_empty());
        assert_eq!(fake.made(), 2);
        assert_eq!(*ready.borrow(), ["C:\\tmp\\copy.mp4"]);
    }
}
