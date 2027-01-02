//! English.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "{folder}: {n} files so far",
        Counted(&[
            (One, "{folder}: {n} file so far"),
            (Other, "{folder}: {n} files so far"),
        ]),
    ),
    (
        "{n} of {all} projects have work that isn't on a server yet.",
        Counted(&[
            (One, "{n} of {all} projects has work that isn't on a server yet."),
            (Other, "{n} of {all} projects have work that isn't on a server yet."),
        ]),
    ),
];
