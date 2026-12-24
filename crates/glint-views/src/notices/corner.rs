//! The notices in the window's corner, as Escape sees them. It closes the newest, but passes over those of work that goes
//! on: they leave when the work ends, and many have its Stop.

use crate::kit::prelude::*;
use gpui_kit::{Global, WeakEntity};

/// The notices that Escape passes over.
#[derive(Default)]
struct Passed {
    /// Those of work that goes on.
    under_way: Vec<WeakEntity<Notification>>,
    /// Those that it closed, which are on their way out for a moment.
    closed: Vec<WeakEntity<Notification>>,
}

impl Global for Passed {}

/// Adds `notice` to `list`, and forgets those of it that are gone.
fn remember(list: &mut Vec<WeakEntity<Notification>>, notice: &Entity<Notification>) {
    list.retain(|notice| notice.upgrade().is_some());
    list.push(notice.downgrade());
}

/// Whether `list` has `notice`.
fn has(list: &[WeakEntity<Notification>], notice: &Entity<Notification>) -> bool {
    list.iter().any(|one| one.entity_id() == notice.entity_id())
}

/// Shows `note` of work that goes on, until it is taken down or another with its id comes.
pub fn show_under_way(note: Notification, window: &mut Window, cx: &mut App) {
    window.push_notification(note.autohide(false), cx);
    // The one shown last is the last of them.
    if let Some(shown) = window.notifications(cx).last() {
        remember(&mut cx.default_global::<Passed>().under_way, shown);
    }
}

/// Whether there is a notice for Escape. One that is on its way out counts, so that a second press in a row does nothing
/// else.
pub fn has_one_to_close(window: &mut Window, cx: &mut App) -> bool {
    let notices = window.notifications(cx);
    let under_way = &cx.default_global::<Passed>().under_way;
    notices.iter().any(|notice| !has(under_way, notice))
}

/// Closes the newest notice that Escape doesn't pass over.
pub fn close_newest(window: &mut Window, cx: &mut App) {
    let notices = window.notifications(cx);
    let passed = cx.default_global::<Passed>();
    let is_passed = |notice: &&Entity<Notification>| has(&passed.under_way, notice) || has(&passed.closed, notice);
    let Some(newest) = notices.iter().rev().find(|notice| !is_passed(notice)) else {
        return;
    };
    remember(&mut passed.closed, newest);
    newest.update(cx, |notice, cx| notice.dismiss(window, cx));
}
