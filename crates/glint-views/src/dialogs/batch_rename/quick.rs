//! Quick names, from Settings' lists: renaming the selection by a saved pattern in one press (the item menu's "Rename
//! as"), and the name a folder made in one press gets (New's saved folder names). Both are written in the batch
//! renamer's pattern language, dates and times with formats included (`{now:yyyyMMdd_HHmm}_{name}`).

use super::dialog::open_with_pattern;
use super::engine::{
    Item, Moment, Moments, Rules, put_moments, simulate, validate_target_name, wants_details, wants_marks,
};
use super::model::{Applied, Source, core_source, gather, mark_map, marks_of, media_map, renamed, run};
use crate::kit::prelude::*;
use crate::t;
use glint_model::paths::base_name;
use glint_model::text::trim;
use std::collections::HashSet;

/// The rules of a quick rename: the pattern, and nothing found or replaced.
fn rules_of(pattern: &str) -> Rules {
    Rules {
        pattern: pattern.to_string(),
        ..Rules::default()
    }
}

/// What `item` would be called by `pattern` at `now` (Unix milliseconds), for a menu's row. `None` for a pattern that
/// needs something read from inside the files or from their marks first, which a menu doesn't wait for.
#[must_use]
pub fn preview(item: &Item, pattern: &str, now: i64) -> Option<String> {
    if wants_details(pattern) || wants_marks(pattern) {
        return None;
    }
    let one = std::slice::from_ref(item);
    let simulation = simulate(one, &HashSet::new(), &rules_of(pattern), None, None, now);
    simulation.rows.into_iter().next().map(|row| row.new_name)
}

/// The name `template` gives a folder made in `folder` at `now` (Unix milliseconds): `{parent}` is the folder's own
/// name, and `{date}`, `{taken}` and `{now}` are all now, the new folder's date. `None` when what comes out can't be a
/// Windows file name.
#[must_use]
pub fn folder_name(template: &str, folder: &str, now: i64) -> Option<String> {
    let now = Moment::local(now);
    let moments = Moments {
        date: now,
        taken: now,
        now,
    };
    let name = put_moments(template, moments).replace("{parent}", base_name(folder));
    let name = trim(&name).to_string();
    validate_target_name(&name).is_none().then_some(name)
}

/// Renames `items` by `pattern` at `now` in one go: the names the menu showed, all of them or none, with Undo after
/// (`renamed`). A name that needs the person's eye (one that's taken, or that two items would share) opens the batch
/// rename dialog with the pattern in it instead, rows marked. An item a program holds open stops the batch with
/// nothing renamed, and core's error says which program; so do labels and tags that the pattern asks for and that
/// can't be read.
///
/// The items are the menu's own, which named its rows by them. The names that are taken are the folder on screen's,
/// when it lists the items; for another folder's items core says so itself.
pub fn rename_as(window: &mut Window, cx: &mut App, items: Vec<Item>, pattern: &str, now: i64) {
    let paths: Vec<String> = items.iter().map(|item| item.path.clone()).collect();
    let (_, existing) = gather(&paths, cx);
    rename_as_with(window, cx, items, existing, core_source(), pattern.to_string(), now);
}

/// [`rename_as`] for given items and a given [`Source`] (tests pass fakes).
pub(super) fn rename_as_with(
    window: &mut Window,
    cx: &mut App,
    items: Vec<Item>,
    existing: HashSet<String>,
    source: Source,
    pattern: String,
    now: i64,
) {
    if items.is_empty() {
        return;
    }
    let item_paths: Vec<String> = items.iter().map(|item| item.path.clone()).collect();
    let media = wants_details(&pattern).then(|| (source.details)(item_paths.clone()));
    let marks = wants_marks(&pattern).then(|| marks_of(item_paths.clone(), cx));
    window
        .spawn(cx, async move |cx| {
            let media = match media {
                Some(reading) => Some(media_map(reading, item_paths.clone()).await),
                None => None,
            };
            let marks = match marks {
                Some(reading) => Some(reading.await),
                None => None,
            };
            cx.update(|window, cx| {
                let marks = match marks.transpose() {
                    Ok(found) => found.map(|found| mark_map(item_paths, found, cx)),
                    // Without them the names would leave the labels and tags out, and nobody would see it.
                    Err(error) => {
                        window.push_notification(
                            Notification::error(t!(
                                "Couldn't read the items' labels and tags: {reason}",
                                reason = error.to_string()
                            ))
                            .title(t!("Couldn't rename the items")),
                            cx,
                        );
                        return;
                    }
                };
                let rules = rules_of(&pattern);
                let simulation = simulate(&items, &existing, &rules, media.as_ref(), marks.as_ref(), now);
                if simulation.conflict_count > 0 {
                    open_with_pattern(window, cx, items, existing, source, pattern, now);
                    return;
                }
                if simulation.changed_count == 0 {
                    window.push_notification(Notification::info(t!("The names are like that already")), cx);
                    return;
                }
                let asked = simulation.pairs();
                let renaming = (source.rename)(asked.clone());
                window
                    .spawn(cx, async move |cx| {
                        let result = run(renaming).await;
                        cx.update(|window, cx| match result {
                            Ok(done) => renamed(Applied::of(done, &asked), window, cx),
                            Err(error) => window.push_notification(
                                Notification::error(error.to_string()).title(t!("Couldn't rename the items")),
                                cx,
                            ),
                        })
                        .ok();
                    })
                    .detach();
            })
            .ok();
        })
        .detach();
}
