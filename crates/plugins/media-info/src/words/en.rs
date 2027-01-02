//! English.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "{n} audio files",
        Counted(&[(One, "{n} audio file"), (Other, "{n} audio files")]),
    ),
    (
        "{n} audio tracks",
        Counted(&[(One, "{n} audio track"), (Other, "{n} audio tracks")]),
    ),
    ("{n} cues", Counted(&[(One, "{n} cue"), (Other, "{n} cues")])),
    (
        "{n} external subtitles",
        Counted(&[(One, "{n} external subtitle"), (Other, "{n} external subtitles")]),
    ),
    (
        "{n} files could not be read",
        Counted(&[
            (One, "{n} file could not be read"),
            (Other, "{n} files could not be read"),
        ]),
    ),
    (
        "{n} sidecar subtitle files will move or rename alongside their videos",
        Counted(&[
            (One, "{n} sidecar subtitle file will move or rename alongside its video"),
            (
                Other,
                "{n} sidecar subtitle files will move or rename alongside their videos",
            ),
        ]),
    ),
    (
        "{n} steps applied (press Ctrl+Z in Glint to undo)",
        Counted(&[
            (One, "{n} step applied (press Ctrl+Z in Glint to undo)"),
            (Other, "{n} steps applied (press Ctrl+Z in Glint to undo)"),
        ]),
    ),
    (
        "{n} subtitles",
        Counted(&[(One, "{n} subtitle"), (Other, "{n} subtitles")]),
    ),
    (
        "{n} technical differences found.",
        Counted(&[
            (One, "{n} technical difference found."),
            (Other, "{n} technical differences found."),
        ]),
    ),
    ("{n} videos", Counted(&[(One, "{n} video"), (Other, "{n} videos")])),
    (
        "Compare {n} media files",
        Counted(&[(One, "Compare {n} media file"), (Other, "Compare {n} media files")]),
    ),
    (
        "Export MediaInfo ({n} files)",
        Counted(&[
            (One, "Export MediaInfo ({n} file)"),
            (Other, "Export MediaInfo ({n} files)"),
        ]),
    ),
    (
        "Found {n} media files",
        Counted(&[(One, "Found {n} media file"), (Other, "Found {n} media files")]),
    ),
    (
        "Media Audit ({n} files)",
        Counted(&[(One, "Media Audit ({n} file)"), (Other, "Media Audit ({n} files)")]),
    ),
    (
        "Media Info ({n} files)",
        Counted(&[(One, "Media Info ({n} file)"), (Other, "Media Info ({n} files)")]),
    ),
    (
        "Rename {n} files",
        Counted(&[(One, "Rename {n} file"), (Other, "Rename {n} files")]),
    ),
    (
        "Rename {n} files by specs",
        Counted(&[(One, "Rename {n} file by specs"), (Other, "Rename {n} files by specs")]),
    ),
    (
        "Sort {n} files",
        Counted(&[(One, "Sort {n} file"), (Other, "Sort {n} files")]),
    ),
    (
        "Sort {n} files into folders",
        Counted(&[
            (One, "Sort {n} file into a folder"),
            (Other, "Sort {n} files into folders"),
        ]),
    ),
];
