//! Glint's memory while nobody looks at it.
//!
//! What a window read and drew stays in RAM for as long as Windows has room, and Task Manager counts all of it: also
//! for a Glint that sits in the tray or behind other windows all day. Once no window of this process has been in front
//! for a while, with nothing drawn and nothing playing meanwhile, its pages are handed back
//! ([`glint_win::process::rest_memory`]). They stay Glint's, and each comes back when it is next used, so a Glint that
//! is looked at again holds what it then needs and no more. `GLINT_KEEP_MEMORY=1` leaves the memory where it is, to
//! measure what Glint holds.

use super::App;
use crate::art;
use std::time::Duration;

/// How often Glint looks whether it is out of sight.
const EVERY: Duration = Duration::from_secs(30);
/// Out of sight and quiet for this many more looks, the memory rests again: what ran meanwhile (a folder that
/// changed, a cache that let go of what it kept) brought pages back.
const AGAIN: u32 = 20;

/// For how long Glint has been out of sight with nothing drawn.
#[derive(Default)]
struct Away {
    /// The looks in a row that found Glint out of use and no frame drawn since the look before.
    looks: u32,
    /// The frame that was drawn last, at the look before.
    drawn: Option<art::Moment>,
    /// The look before found Glint out of use.
    out: bool,
}

impl Away {
    /// A look: whether the memory rests now. It does at the first look that finds Glint out of use (`in_use`: a
    /// window of it is in front, or something plays) as the look before did, with nothing drawn in between, and at
    /// every [`AGAIN`]th after that one. A frame is drawn for a copy's progress, for a film and for a folder that
    /// changes, so none of those is slowed by it; a song plays on behind a minimized window, which draws nothing.
    fn rests(&mut self, in_use: bool, drawn: art::Moment) -> bool {
        let quiet = self.drawn.replace(drawn) == Some(drawn);
        let was_out = std::mem::replace(&mut self.out, !in_use);
        if in_use || !was_out || !quiet {
            self.looks = 0;
            return false;
        }
        self.looks += 1;
        self.looks % AGAIN == 1
    }
}

/// Whether Glint is in use: the window in front is one of this process, or something plays.
fn in_use() -> bool {
    let in_front = glint_win::window::foreground().is_some_and(|window| window.process_id() == std::process::id());
    in_front || glint_win::media::engine::plays()
}

/// Starts the looks, for as long as Glint runs.
pub(super) fn start(cx: &mut App) {
    if std::env::var_os("GLINT_KEEP_MEMORY").is_some() {
        return;
    }
    cx.spawn(async move |cx| {
        let mut away = Away::default();
        loop {
            cx.background_executor().timer(EVERY).await;
            if away.rests(in_use(), art::now()) {
                // Off the UI thread: Windows goes through every page the process has in RAM.
                cx.background_executor()
                    .spawn(async { glint_win::process::rest_memory() })
                    .detach();
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The frame drawn last after `frames` more were drawn.
    fn drawn(frames: usize) -> art::Moment {
        for _ in 0..frames {
            drop(art::take_evicted());
        }
        art::now()
    }

    #[test]
    fn the_memory_rests_once_glint_is_out_of_sight_and_nothing_was_drawn_between_two_looks() {
        let mut away = Away::default();
        assert!(!away.rests(true, drawn(1)), "in front");
        assert!(!away.rests(false, drawn(1)), "it left, and a frame was drawn for that");
        assert!(
            away.rests(false, drawn(0)),
            "out of sight and quiet since the look before"
        );
        assert!(!away.rests(false, drawn(0)), "it rests once");
    }

    #[test]
    fn what_is_drawn_out_of_sight_keeps_the_memory_and_a_quiet_time_after_it_rests_it_again() {
        let mut away = Away::default();
        assert!(!away.rests(false, drawn(1)));
        assert!(away.rests(false, drawn(0)));
        assert!(!away.rests(false, drawn(3)), "a copy's progress, a film");
        assert!(!away.rests(true, drawn(0)), "a song behind a minimized window");
        assert!(!away.rests(false, drawn(3)));
        assert!(away.rests(false, drawn(0)));
    }

    #[test]
    fn a_window_in_front_keeps_its_memory_however_quiet_it_is() {
        let mut away = Away::default();
        for _ in 0..50 {
            assert!(!away.rests(true, drawn(0)));
        }
        assert!(!away.rests(false, drawn(0)), "the look before found it in front");
    }

    #[test]
    fn a_long_time_out_of_sight_rests_the_memory_again_now_and_then() {
        let mut away = Away::default();
        let rests: Vec<bool> = (0..=2 * AGAIN + 1).map(|_| away.rests(false, drawn(0))).collect();
        let at: Vec<usize> = rests
            .iter()
            .enumerate()
            .filter(|(_, rests)| **rests)
            .map(|(at, _)| at)
            .collect();
        assert_eq!(at, [1, 1 + AGAIN as usize, 1 + 2 * AGAIN as usize]);
    }
}
