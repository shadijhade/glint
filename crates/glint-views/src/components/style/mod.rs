//! Glint's look: everything about it that can be chosen, and a theme of it as a file.
//!
//! What there is to choose is said once, in `knobs`: Settings draws those sections on its pages, and a plugin that makes
//! themes has them on its own ([`crate::plugins`]). The Theme Studio is such a plugin.

use crate::explorer::try_explorer;
use crate::kit::prelude::*;
use glint_model::plugins::Plugin;

pub(crate) mod choose;
pub(crate) mod keep;
pub(crate) mod knobs;
pub(crate) mod live;
pub(crate) mod own;
pub(crate) mod paint;
pub(crate) mod point;
pub(crate) mod rows;
mod samples;
pub(crate) mod saving;
pub(crate) mod stick;
#[cfg(test)]
mod tests;

/// The plugin that has the Theme Studio, and what its page is called.
pub const STUDIO: (&str, &str) = ("theme-studio", "Theme Studio");

/// Whether the Theme Studio is on this PC.
#[must_use]
pub fn has_studio(cx: &App) -> bool {
    try_explorer(cx).is_some_and(|explorer| is_studio_in(explorer.read(cx).plugins()))
}

/// Somebody goes on from the look there is, which can be brought back as it is now. A theme that was only tried on is theirs.
pub fn goes_on(cx: &mut App) {
    keep::begins(cx);
}

/// Turns Glint to its other side: dark where it is light, and light where it is dark. One that went with Windows does so
/// again once it is back at the side that Windows has.
pub fn turn_over(cx: &mut App) {
    keep::turn_over(cx);
}

/// Puts the Theme Studio on the PC that a test runs on.
#[cfg(test)]
pub(crate) fn has_studio_from_now_on(cx: &mut App) {
    use crate::explorer::{explorer, fake::FakeDisk, init_with};
    let about = r#"{"name": "Theme Studio", "main": "main.js", "commands": [{"label": "Open", "call": "open"}]}"#;
    let studio = Plugin::read(STUDIO.0, about).expect("a plugin");
    init_with(cx, FakeDisk::new().source());
    explorer(cx).update(cx, |explorer, cx| explorer.set_plugins(&[studio].into(), cx));
}

/// Whether the Theme Studio is one of `plugins`.
pub(crate) fn is_studio_in(plugins: &[Plugin]) -> bool {
    plugins.iter().any(|plugin| plugin.id == STUDIO.0)
}
