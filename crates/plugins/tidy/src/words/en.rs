//! English.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "{n} changes applied (press Ctrl+Z in Glint to undo)",
        Counted(&[
            (One, "{n} change applied (press Ctrl+Z in Glint to undo)"),
            (Other, "{n} changes applied (press Ctrl+Z in Glint to undo)"),
        ]),
    ),
    ("{n} moves", Counted(&[(One, "{n} move"), (Other, "{n} moves")])),
    ("{n} renames", Counted(&[(One, "{n} rename"), (Other, "{n} renames")])),
    (
        "Added {n} starter rules",
        Counted(&[(One, "Added {n} starter rule"), (Other, "Added {n} starter rules")]),
    ),
    (
        "Apply {n} changes…",
        Counted(&[(One, "Apply {n} change…"), (Other, "Apply {n} changes…")]),
    ),
    (
        "Imported {n} rules",
        Counted(&[(One, "Imported {n} rule"), (Other, "Imported {n} rules")]),
    ),
    (
        "Installer older than {n} days",
        Counted(&[
            (One, "Installer older than {n} day"),
            (Other, "Installer older than {n} days"),
        ]),
    ),
    (
        "Sweep all Tidy Desks ({n} changes)",
        Counted(&[
            (One, "Sweep all Tidy Desks ({n} change)"),
            (Other, "Sweep all Tidy Desks ({n} changes)"),
        ]),
    ),
    (
        "Tidy {name} ({n} changes)",
        Counted(&[(One, "Tidy {name} ({n} change)"), (Other, "Tidy {name} ({n} changes)")]),
    ),
];
