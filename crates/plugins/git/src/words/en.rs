//! English.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "{n} commits to push",
        Counted(&[(One, "{n} commit to push"), (Other, "{n} commits to push")]),
    ),
    (
        "{n} commits to pull",
        Counted(&[(One, "{n} commit to pull"), (Other, "{n} commits to pull")]),
    ),
    (
        "{n} commits are pulled",
        Counted(&[(One, "{n} commit is pulled"), (Other, "{n} commits are pulled")]),
    ),
    (
        "{n} commits so far",
        Counted(&[(One, "{n} commit so far"), (Other, "{n} commits so far")]),
    ),
    (
        "Commit {n} files",
        Counted(&[(One, "Commit {n} file"), (Other, "Commit {n} files")]),
    ),
    (
        "Put {n} files away",
        Counted(&[(One, "Put {n} file away"), (Other, "Put {n} files away")]),
    ),
    (
        "{path} ({n} files)",
        Counted(&[(One, "{path} ({n} file)"), (Other, "{path} ({n} files)")]),
    ),
    (
        "{n} more changes are elsewhere in it",
        Counted(&[
            (One, "{n} more change is elsewhere in it"),
            (Other, "{n} more changes are elsewhere in it"),
        ]),
    ),
    (
        "{n} files are staged in part. Under “Staged” is what you staged of them, and under “Changed” all that is in them now",
        Counted(&[
            (
                One,
                "{n} file is staged in part. Under “Staged” is what you staged of it, and under “Changed” all that is in it now",
            ),
            (
                Other,
                "{n} files are staged in part. Under “Staged” is what you staged of them, and under “Changed” all that is in them now",
            ),
        ]),
    ),
];
