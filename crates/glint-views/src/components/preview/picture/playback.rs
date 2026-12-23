//! Playback for file previews. The native image tools still operate on the displayed frame.
//! A single wake-up is scheduled from render. Closing or replacing a picture drops the task.

use super::{Held, Load, PERMITS, PictureView, Place, Ready, movie::Ticket, while_waited_for};
use crate::components::preview::{quick_look, toolbar::tool_button};
use crate::components::wallpaper::frames;
use crate::kit::prelude::*;
use crate::t;
use gpui_kit::{IsZero as _, Task};
use std::time::{Duration, Instant};

/// Count only the time the picture was actually playing. The saved position is
/// the last one drawn, so pausing freezes exactly what the user saw.
#[derive(Default)]
struct Timeline {
    elapsed: Duration,
    last: Option<Instant>,
    frame: usize,
}

impl Timeline {
    fn draw(&mut self, now: Instant, running: bool, delays: &[u32]) -> Option<Duration> {
        if !running {
            self.last = None;
            return None;
        }
        if let Some(last) = self.last.replace(now) {
            self.elapsed = self.elapsed.saturating_add(now.saturating_duration_since(last));
        }
        let millis = u64::try_from(self.elapsed.as_millis()).unwrap_or(u64::MAX);
        let (frame, left) = frames::at(delays, millis)?;
        self.frame = frame;
        Some(Duration::from_millis(left.max(1)))
    }
}

pub(super) struct Playback {
    // Frame zero belongs to the original fitted picture, so it stays in the normal viewer.
    rest: Vec<Option<Picture>>,
    ticket: Ticket,
    time: Timeline,
    // Follow reduced motion unless the user presses Play or Pause for this file.
    manual: Option<bool>,
    wake: Option<Task<()>>,
    activation: Option<Subscription>,
}

impl Playback {
    pub(super) fn new(ticket: Ticket) -> Self {
        Self {
            rest: (0..ticket.clip.rest.len()).map(|_| None).collect(),
            ticket,
            time: Timeline::default(),
            manual: None,
            wake: None,
            activation: None,
        }
    }

    fn wants_motion(&self, reduced: bool, sampling: bool) -> bool {
        wants_motion(self.manual, reduced, sampling)
    }

    /// A delayed worker must not make us loop a short prefix. Hold the
    /// last visible frame and retry only while playback is requested.
    fn advance(&mut self, now: Instant, running: bool) -> Option<Duration> {
        let previous = self.time.frame;
        let left = self.time.draw(now, running, &self.ticket.clip.delays)?;
        if let Some(at) = self.time.frame.checked_sub(1) {
            if let Some(image) = self.ticket.clip.rest[at].get() {
                self.rest[at].get_or_insert_with(|| Picture::new(image.clone()));
            } else {
                // Freeze the clock at the requested position. Retrying must not
                // make the previous frame wait out its whole delay again.
                self.time.frame = previous;
                self.time.last = None;
                return Some(Duration::from_millis(12));
            }
        }
        Some(left)
    }
}

fn wants_motion(manual: Option<bool>, reduced: bool, sampling: bool) -> bool {
    !sampling && manual.unwrap_or(!reduced)
}

impl PictureView {
    /// Keep one full-size canvas only while Colors is on. It belongs to this view,
    /// not the shared cache. Closing the lens drops the task or the result.
    pub(super) fn keep_gif_colors(&mut self, cx: &mut Context<Self>) {
        let Some(movie) = &self.playback else { return };
        let Load::Ready(ready) = &mut self.load else { return };
        if !self.colors {
            self.sharpening = None;
            ready.sharper = None;
            return;
        }
        if !movie.ticket.clip.reduced() || ready.sharper.is_some() || self.sharpening.is_some() {
            return;
        }
        let frame = movie.time.frame;
        let clip = movie.ticket.clip.clone();
        let permits = PERMITS.with(Clone::clone);
        let background = cx.background_executor().clone();
        self.sharpening = Some(cx.spawn(async move |this, cx| {
            let permit = permits.take().await;
            let exact = while_waited_for(&background, move |needed| {
                let _permit = permit;
                clip.for_colors(frame, needed)
            })
            .await;
            this.update(cx, |this, cx| {
                this.sharpening = None;
                let Load::Ready(ready) = &mut this.load else { return };
                if let Some(decoded) = exact {
                    ready.sharper = Some(Held::new(decoded.image, true));
                } else {
                    this.colors = false;
                    this.pointer = None;
                }
                cx.notify();
            })
            .ok();
        }));
    }

    pub(super) fn shown_frame<'a>(&'a self, ready: &'a Ready) -> &'a Picture {
        let Some(movie) = &self.playback else {
            return &ready.held().picture;
        };
        // Keep the native canvas off the GPU. A GIF may exceed its texture limit.
        movie
            .time
            .frame
            .checked_sub(1)
            .and_then(|index| movie.rest.get(index))
            .and_then(Option::as_ref)
            .unwrap_or(&ready.fitted.picture)
    }

    pub(super) fn sync_playback(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(movie) = &mut self.playback else { return };
        if movie.ticket.clip.failed() {
            // Freeze the last good frame. Colors still needs its original pixels.
            movie.wake = None;
            return;
        }
        if let Load::Ready(ready) = &mut self.load {
            ready.see_through |= movie.ticket.clip.transparent();
        }
        movie
            .activation
            .get_or_insert_with(|| cx.observe_window_activation(window, |_, _, cx| cx.notify()));
        let running = window.is_window_active()
            && !window.viewport_size().is_zero()
            && (self.place == Place::QuickLook || !quick_look::is_open(window, cx))
            && movie.wants_motion(cx.reduce_motion(), self.colors);
        let Some(left) = movie.advance(Instant::now(), running) else {
            movie.wake = None;
            return;
        };
        // Pointer movement, zoom or a window resize may draw the same frame again.
        // Only a real timer expiration is allowed to start another one.
        if movie.wake.is_none() {
            movie.wake = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(left).await;
                this.update(cx, |this, cx| {
                    if let Some(movie) = &mut this.playback {
                        movie.wake = None;
                        cx.notify();
                    }
                })
                .ok();
            }));
        }
    }

    pub(super) fn play_button(&self, cx: &Context<Self>) -> Option<Button> {
        let movie = self.playback.as_ref()?;
        if movie.ticket.clip.failed() {
            return None;
        }
        let playing = movie.wants_motion(cx.reduce_motion(), self.colors);
        let (icon, title) = if playing {
            (IconName::Pause, t!("Pause"))
        } else {
            (IconName::Play, t!("Play"))
        };
        Some(
            tool_button("preview-gif-play", icon, title.clone(), title).on_click(cx.listener(|this, _, _, cx| {
                let Some(movie) = &mut this.playback else { return };
                let play = !movie.wants_motion(cx.reduce_motion(), this.colors);
                movie.manual = Some(play);
                if play {
                    this.colors = false;
                    this.pointer = None;
                }
                cx.notify();
            })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playing_freezes_at_the_shown_frame_and_resumes_with_its_remaining_time() {
        let mut t = Timeline::default();
        let zero = Instant::now();
        let ms = Duration::from_millis;
        let delays = &[50, 110, 40];
        assert_eq!(t.draw(zero, true, delays), Some(ms(50)));
        assert_eq!(t.frame, 0);
        assert_eq!(t.draw(zero + ms(80), true, delays), Some(ms(80)));
        assert_eq!(t.frame, 1);
        assert_eq!(t.draw(zero + ms(90), false, delays), None);
        assert_eq!(t.draw(zero + ms(8000), false, delays), None);
        assert_eq!(t.frame, 1);
        assert_eq!(t.draw(zero + ms(8020), true, delays), Some(ms(80)));
        assert_eq!(t.draw(zero + ms(8100), true, delays), Some(ms(40)));
        assert_eq!(t.frame, 2);
        assert_eq!(t.draw(zero + ms(8140), true, delays), Some(ms(50)));
        assert_eq!(t.frame, 0);
    }

    #[test]
    fn selecting_a_color_stops_motion_and_manual_play_overrides_reduced_motion() {
        assert!(wants_motion(None, false, false));
        assert!(!wants_motion(None, true, false));
        assert!(wants_motion(Some(true), true, false));
        assert!(!wants_motion(Some(true), false, true));
        assert!(!wants_motion(Some(false), false, false));
    }
}
