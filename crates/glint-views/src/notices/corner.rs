//! The notices in the window's corner, as Escape sees them. It closes the newest, but passes over those of work that goes
//! on: they leave when the work ends, and many have its Stop.

use crate::kit::prelude::*;
use gpui_kit::{Global, WeakEntity};

/// The notices that Escape closed, which are on their way out for a moment.
#[derive(Default)]
struct Closed(Vec<WeakEntity<Notification>>);

impl Global for Closed {}

/// Shows `note` of work that goes on, until it is taken down. One of the same work that is shown already, with its id,
/// changes to it where it is: a new one would arrive again at every percent. One that the person closed stays closed
/// until the work ends.
pub fn show_under_way(note: Notification, window: &mut Window, cx: &mut App) {
    window.push_notification(note.under_way(), cx);
}

/// Whether there is a notice for Escape. One that is on its way out counts, so that a second press in a row does nothing
/// else.
pub fn has_one_to_close(window: &mut Window, cx: &mut App) -> bool {
    let notices = window.notifications(cx);
    notices.iter().any(|notice| !notice.read(cx).is_under_way())
}

/// Closes the newest notice that Escape doesn't pass over.
pub fn close_newest(window: &mut Window, cx: &mut App) {
    let mut notices = window.notifications(cx).to_vec();
    notices.retain(|notice| !notice.read(cx).is_under_way());
    let closed = &mut cx.default_global::<Closed>().0;
    closed.retain(|notice| notice.upgrade().is_some());
    let is_closed = |notice: &Entity<Notification>| closed.iter().any(|one| one.entity_id() == notice.entity_id());
    let Some(newest) = notices.into_iter().rev().find(|notice| !is_closed(notice)) else {
        return;
    };
    closed.push(newest.downgrade());
    newest.update(cx, |notice, cx| notice.dismiss(window, cx));
}

#[cfg(test)]
mod tests {
    use super::show_under_way;
    use crate::kit::prelude::*;
    use crate::testing;
    use gpui_kit::{TestAppContext, VisualTestContext};

    struct Work;

    fn say(visual: &mut VisualTestContext, percent: u8) {
        let note = Notification::info(format!("{percent}%")).id1::<Work>(1_usize);
        visual.update(|window, cx| show_under_way(note, window, cx));
        visual.run_until_parked();
    }

    /// Presses the X of the only notice, which is there while the pointer is on the notice.
    fn close(visual: &mut VisualTestContext) {
        let notice = testing::bounds_of(visual, "notification").center();
        visual.simulate_mouse_move(notice, None, Modifiers::none());
        testing::click(visual, "close");
    }

    /// Bug: one that was closed was back with the next percent.
    #[gpui_kit::test]
    fn a_closed_notice_of_work_stays_closed_until_the_work_ends(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = testing::window(cx);
        let ends: [fn(&mut Window, &mut App); 2] = [
            |window, cx| window.remove_notification1::<Work>(1_usize, cx),
            |window, cx| window.remove_notification::<Work>(cx),
        ];
        say(&mut visual, 40);
        for end in ends {
            testing::settle_notifications(&mut visual);
            close(&mut visual);
            // One percent comes while it leaves, and one after it has left.
            say(&mut visual, 41);
            testing::settle_notifications(&mut visual);
            say(&mut visual, 42);
            assert_eq!(testing::notices(&mut visual), 0);
            visual.update(end);
            say(&mut visual, 0);
            assert_eq!(testing::notices(&mut visual), 1, "the next work has its notice");
        }
    }
}
