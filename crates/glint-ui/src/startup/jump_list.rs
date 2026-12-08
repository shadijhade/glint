//! The taskbar button: Back, Forward and Up under its preview, and its Jump List.

use super::{App, Global, THIS_PC, Task, core_bridge, explorer, main_hwnd, persistence, window_state};

/// Back, Forward and Up under the taskbar button's preview follow the folder on screen, and act on it.
pub(super) fn keep_thumb_buttons(cx: &mut App) {
    let explorer = explorer::explorer(cx);
    let mut shown = None;
    cx.observe(&explorer, move |explorer, cx| {
        let Some(tab) = explorer.read(cx).active_tab() else {
            return;
        };
        let now = (!tab.back.is_empty(), !tab.forward.is_empty(), tab.path != THIS_PC);
        if shown == Some(now) {
            return;
        }
        shown = Some(now);
        core_bridge::post_to_ui(move || {
            if let Some(hwnd) = main_hwnd() {
                window_state::set_thumb_buttons_hwnd(hwnd, now.0, now.1, now.2);
            }
        });
    })
    .detach();

    let clicks = window_state::thumb_button_events();
    cx.spawn(async move |cx| {
        while let Ok(button) = clicks.recv().await {
            cx.update(|cx| {
                explorer::explorer(cx).update(cx, |explorer, cx| match button {
                    window_state::ThumbButton::Back => explorer.go_back(cx).detach(),
                    window_state::ThumbButton::Forward => explorer.go_forward(cx).detach(),
                    window_state::ThumbButton::Up => explorer.go_up(cx).detach(),
                });
            });
        }
    })
    .detach();
}

/// The Jump List shown last: pinned folders, then the most-used ones.
struct JumpListShown {
    key: String,
    pinned: Vec<String>,
    visits_len: usize,
    visits_last: i64,
}

impl Global for JumpListShown {}

/// Debounce task so rapid folder visits coalesce into a single Jump List COM sync.
struct JumpListPending {
    /// Held so the task lives; replacing it drops the one before.
    _task: Option<Task<()>>,
}

impl Global for JumpListPending {}

/// The taskbar button's Jump List follows the pinned folders and the most-used ones.
pub(super) fn keep_jump_list(cx: &mut App) {
    update_jump_list_now(cx);
    cx.observe_global::<persistence::Persistence>(schedule_jump_list)
        .detach();
}

fn schedule_jump_list(cx: &mut App) {
    let Some(saved) = persistence::app(cx) else {
        return;
    };
    let visits_len = saved.visits.len();
    let visits_last = saved.visits.iter().map(|(_, v)| v.last).max().unwrap_or(0);
    if cx.try_global::<JumpListShown>().is_some_and(|shown| {
        shown.visits_len == visits_len && shown.visits_last == visits_last && shown.pinned == saved.pinned
    }) {
        return;
    }
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_secs(5)).await;
        cx.update(update_jump_list_now);
    });
    cx.set_global(JumpListPending { _task: Some(task) });
}

fn update_jump_list_now(cx: &mut App) {
    let Some(saved) = persistence::app(cx) else {
        return;
    };
    let visits_len = saved.visits.len();
    let visits_last = saved.visits.iter().map(|(_, v)| v.last).max().unwrap_or(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    let pinned = saved.pinned.clone();
    let mut ranked: Vec<(&str, f64)> = saved
        .visits
        .iter()
        .filter(|(path, _)| !pinned.iter().any(|p| p == path))
        .map(|(path, visit)| (path, glint_model::rank::frecency(visit, now)))
        .collect();
    // Highest first; a stable sort keeps ties in the order they were first visited.
    ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let frequent: Vec<String> = ranked.into_iter().take(8).map(|(path, _)| path.to_string()).collect();
    let key = format!("{}\n{}", pinned.join("|"), frequent.join("|"));
    let unchanged = cx.try_global::<JumpListShown>().is_some_and(|shown| shown.key == key);
    cx.set_global(JumpListShown {
        key,
        pinned: pinned.clone(),
        visits_len,
        visits_last,
    });
    if unchanged {
        return;
    }
    window_state::sync_jump_list_in_background(pinned, frequent);
}
