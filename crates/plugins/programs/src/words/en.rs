//! English.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "Update {n} programs",
        Counted(&[(One, "Update {n} program"), (Other, "Update {n} programs")]),
    ),
    (
        "Install {n} programs",
        Counted(&[(One, "Install {n} program"), (Other, "Install {n} programs")]),
    ),
];
