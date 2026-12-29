//! Do the rest: the names that two renames by hand offer the items like them (the explorer's `rest.rs`), given in one
//! go, with one Undo after.

use super::model::{Applied, Source, core_source, renamed, run};
use crate::explorer::{TabId, try_explorer};
use crate::kit::prelude::*;
use crate::t;
use glint_core::batch_rename::RenamePair;
use glint_model::paths::into_text;

/// Gives the items of `tab` the names Do the rest shows for them: all of them or none, said with Undo after
/// (`renamed`). The offer is over either way. Whether there was one.
pub fn do_the_rest(tab: TabId, window: &mut Window, cx: &mut App) -> bool {
    do_the_rest_with(tab, &core_source(), window, cx)
}

/// [`do_the_rest`] with a given [`Source`] (tests pass a fake).
pub(super) fn do_the_rest_with(tab: TabId, source: &Source, window: &mut Window, cx: &mut App) -> bool {
    let offer = try_explorer(cx).and_then(|explorer| explorer.update(cx, |explorer, cx| explorer.take_rest(tab, cx)));
    let Some(offer) = offer else {
        return false;
    };
    let pair = |(path, name): &(std::path::PathBuf, std::sync::Arc<str>)| RenamePair {
        from: into_text(path),
        to: into_text(path.with_file_name(&**name)),
    };
    let asked: Vec<RenamePair> = offer.names.iter().map(pair).collect();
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
    true
}
