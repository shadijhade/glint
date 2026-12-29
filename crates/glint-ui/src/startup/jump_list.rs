//! The taskbar button: Back, Forward and Up under its preview, and its Jump List.

use super::{App, Global, Task, core_bridge, explorer, main_hwnd, persistence, window_state};
use crate::i18n;
use glint_model::i18n::Language;
use glint_model::location::Location;
use glint_model::store::AppState;

/// Back, Forward and Up under the taskbar button's preview follow the folder on screen, and act on it.
pub(super) fn keep_thumb_buttons(cx: &mut App) {
    let explorer = explorer::explorer(cx);
    let mut shown = None;
    cx.observe(&explorer, move |explorer, cx| {
        let Some(tab) = explorer.read(cx).active_tab() else {
            return;
        };
        let (back, forward, up) = (!tab.back.is_empty(), !tab.forward.is_empty(), !tab.is_this_pc());
        // Their names are in the language spoken.
        let now = Some((back, forward, up, i18n::language()));
        if shown == now {
            return;
        }
        shown = now;
        core_bridge::post_to_ui(move || {
            if let Some(hwnd) = main_hwnd() {
                window_state::set_thumb_buttons_hwnd(hwnd, back, forward, up);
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
    /// What its headings and its tasks are in.
    language: Language,
    key: String,
    pinned: Vec<Location>,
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

/// The taskbar button's Jump List follows the pinned folders and the most-used ones, and the language spoken.
pub(super) fn keep_jump_list(cx: &mut App) {
    update_jump_list_now(cx);
    cx.observe_global::<persistence::Persistence>(schedule_jump_list)
        .detach();
    cx.observe_global::<i18n::Spoken>(schedule_jump_list).detach();
}

fn schedule_jump_list(cx: &mut App) {
    let Some(saved) = persistence::app(cx) else {
        return;
    };
    let visits_len = saved.visits.len();
    let visits_last = saved.visits.iter().map(|(_, v)| v.last).max().unwrap_or(0);
    if cx.try_global::<JumpListShown>().is_some_and(|shown| {
        shown.language == i18n::language()
            && shown.visits_len == visits_len
            && shown.visits_last == visits_last
            && shown.pinned == saved.pinned
    }) {
        return;
    }
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_secs(5)).await;
        cx.update(update_jump_list_now);
    });
    cx.set_global(JumpListPending { _task: Some(task) });
}

/// The most-used folders the list shows after the pinned ones.
const MOST_USED: usize = 8;

/// What the Jump List shows: the pinned folders as text, then the most-used ones, highest
/// frecency first (a stable sort keeps ties in the order they were first visited), at most
/// [`MOST_USED`] of them, and never one that is pinned too.
fn jump_list_entries(saved: &AppState, now: i64) -> (Vec<String>, Vec<String>) {
    let pinned = &saved.pinned;
    // A visit is kept under its folder's map key.
    let mut ranked: Vec<(Location, f64)> = saved
        .visits
        .iter()
        .map(|(key, visit)| (Location::from_map_key(key), glint_model::rank::frecency(visit, now)))
        .filter(|(folder, _)| !pinned.contains(folder))
        .collect();
    // Highest first; a stable sort keeps ties in the order they were first visited.
    ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    // The Jump List takes its folders as text.
    let pinned_text: Vec<String> = pinned.iter().map(|p| p.text().into_owned()).collect();
    let frequent: Vec<String> = ranked
        .into_iter()
        .take(MOST_USED)
        .map(|(folder, _)| folder.text().into_owned())
        .collect();
    (pinned_text, frequent)
}

/// The key of what the Jump List shows: an equal key means a sync would change nothing while the language is the same.
fn key_of(pinned: &[String], frequent: &[String]) -> String {
    format!("{}\n{}", pinned.join("|"), frequent.join("|"))
}

/// Brings the Jump List up to date with the saved folders. True when it was handed to Windows.
fn update_jump_list_now(cx: &mut App) -> bool {
    let Some(saved) = persistence::app(cx) else {
        return false;
    };
    let visits_len = saved.visits.len();
    let visits_last = saved.visits.iter().map(|(_, v)| v.last).max().unwrap_or(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    let pinned = saved.pinned.clone();
    let (pinned_text, frequent) = jump_list_entries(saved, now);
    let key = key_of(&pinned_text, &frequent);
    let language = i18n::language();
    let unchanged = cx
        .try_global::<JumpListShown>()
        .is_some_and(|shown| shown.language == language && shown.key == key);
    cx.set_global(JumpListShown {
        language,
        key,
        pinned,
        visits_len,
        visits_last,
    });
    if unchanged {
        return false;
    }
    window_state::sync_jump_list_in_background(pinned_text, frequent);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::secondary;
    use crate::{state, testing};
    use glint_model::rank::Visit;
    use gpui_kit::TestAppContext;
    use std::time::Duration;

    /// A moment in the middle of the range, in Unix milliseconds.
    const NOW: i64 = 1_000_000_000_000;
    const HOUR: i64 = 3_600_000;

    fn visit(count: u64, last: i64) -> Visit {
        Visit { count, last }
    }

    fn saved(pinned: &[&str], visits: &[(&str, Visit)]) -> AppState {
        let mut app = AppState {
            pinned: pinned.iter().map(|p| Location::from_path(*p)).collect(),
            ..AppState::default()
        };
        for (folder, visit) in visits {
            app.visits
                .insert(Location::from_path(*folder).map_key().into_owned(), *visit);
        }
        app
    }

    #[test]
    fn the_most_used_folders_rank_by_frecency_and_leave_out_the_pinned_ones() {
        let state = saved(
            &["C:\\Pinned"],
            &[
                ("C:\\Pinned", visit(100, NOW - 60_000)),
                ("C:\\Once", visit(1, NOW - 60_000)),
                ("C:\\Many", visit(10, NOW - 30 * 24 * HOUR)),
                ("C:\\Often", visit(3, NOW - 3 * 24 * HOUR)),
            ],
        );
        let (pinned, frequent) = jump_list_entries(&state, NOW);
        assert_eq!(pinned, ["C:\\Pinned"]);
        assert_eq!(
            frequent,
            ["C:\\Once", "C:\\Many", "C:\\Often"],
            "a recent visit beats an older, more often one, and a pinned folder is not listed twice"
        );
    }

    #[test]
    fn the_list_shows_at_most_eight_most_used_folders() {
        let visits: Vec<(String, Visit)> = (1..=10).map(|n| (format!("C:\\f{n}"), visit(n, NOW))).collect();
        let mut state = AppState::default();
        for (folder, visit) in &visits {
            state
                .visits
                .insert(Location::from_path(folder.as_str()).map_key().into_owned(), *visit);
        }
        let (_, frequent) = jump_list_entries(&state, NOW);
        assert_eq!(
            frequent,
            (3..=10).rev().map(|n| format!("C:\\f{n}")).collect::<Vec<_>>()
        );
    }

    #[test]
    fn equal_ranks_keep_the_order_they_were_first_visited() {
        let state = saved(
            &[],
            &[
                ("C:\\first", visit(2, NOW)),
                ("C:\\second", visit(2, NOW)),
                ("C:\\third", visit(2, NOW)),
            ],
        );
        let (_, frequent) = jump_list_entries(&state, NOW);
        assert_eq!(frequent, ["C:\\first", "C:\\second", "C:\\third"]);
    }

    #[test]
    fn the_key_changes_only_when_what_the_list_shows_changes() {
        let pinned = vec!["C:\\Pinned".to_string()];
        let frequent = vec!["C:\\A".to_string(), "C:\\B".to_string()];
        assert_eq!(key_of(&pinned, &frequent), key_of(&pinned, &frequent));
        // The same folders in another order are another list.
        let swapped = vec!["C:\\B".to_string(), "C:\\A".to_string()];
        assert_ne!(key_of(&pinned, &frequent), key_of(&pinned, &swapped));
        assert_ne!(key_of(&pinned, &frequent), key_of(&[], &frequent));
        assert_ne!(key_of(&pinned, &frequent), key_of(&pinned, &frequent[..1]));
    }

    /// The app with a saved state that has nothing in it yet.
    fn app_with_state(cx: &mut TestAppContext) {
        cx.update(testing::init);
        cx.update(|cx| persistence::init_with(cx, AppState::default()));
    }

    fn add_visit(cx: &mut TestAppContext, folder: &str, visit: Visit) {
        cx.update(|cx| {
            persistence::update_app(cx, |app| {
                app.visits
                    .insert(Location::from_path(folder).map_key().into_owned(), visit);
            });
        });
    }

    fn shown_visits(cx: &mut TestAppContext) -> usize {
        cx.update(|cx| cx.global::<JumpListShown>().visits_len)
    }

    #[gpui_kit::test]
    fn the_jump_list_is_synced_only_when_what_it_shows_changes(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        app_with_state(cx);
        // The real Jump List belongs to the person at the PC: a secondary window's sync leaves it alone.
        let _secondary = secondary::as_secondary(secondary::window_on("C:\\"));
        add_visit(cx, "C:\\A", visit(1, 0));
        assert!(cx.update(update_jump_list_now), "the first list is made");
        assert!(
            !cx.update(update_jump_list_now),
            "nothing changed, so nothing is synced"
        );
        // More visits to the same folder: the list shows the same, so there is nothing to sync.
        add_visit(cx, "C:\\A", visit(9, 0));
        assert!(!cx.update(update_jump_list_now), "the shown folders are the same");
        // A folder that joins them changes the list.
        add_visit(cx, "C:\\B", visit(9, 0));
        assert!(cx.update(update_jump_list_now), "a new folder is shown");
    }

    #[gpui_kit::test]
    fn another_language_makes_the_jump_list_anew(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        app_with_state(cx);
        // The real Jump List belongs to the person at the PC: a secondary window's sync leaves it alone.
        let _secondary = secondary::as_secondary(secondary::window_on("C:\\"));
        cx.update(keep_jump_list);
        let shown = |cx: &mut TestAppContext| cx.update(|cx| cx.global::<JumpListShown>().language);
        assert_eq!(shown(cx), Language::En);
        cx.update(|cx| state::update(cx, |settings| settings.language = Some(Language::Tr)));
        cx.executor().advance_clock(Duration::from_secs(5));
        assert_eq!(shown(cx), Language::Tr);
        assert!(!cx.update(update_jump_list_now), "made once");
        cx.update(|cx| state::update(cx, |settings| settings.language = None));
    }

    #[gpui_kit::test]
    fn a_change_waits_five_seconds_and_rapid_changes_share_one_update(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        app_with_state(cx);
        // The real Jump List belongs to the person at the PC: a secondary window's sync leaves it alone.
        let _secondary = secondary::as_secondary(secondary::window_on("C:\\"));
        cx.update(keep_jump_list);
        let base = shown_visits(cx);
        add_visit(cx, "C:\\A", visit(1, 10));
        cx.executor().advance_clock(Duration::from_secs(4));
        assert_eq!(shown_visits(cx), base, "not before five seconds");
        // A change in the meantime replaces the wait: the first five seconds are not counted any more.
        add_visit(cx, "C:\\B", visit(1, 10));
        cx.executor().advance_clock(Duration::from_secs(2));
        assert_eq!(
            shown_visits(cx),
            base,
            "five seconds after the last change, not the first"
        );
        cx.executor().advance_clock(Duration::from_secs(3));
        assert_eq!(shown_visits(cx), base + 2, "one update shows both");
    }
}
