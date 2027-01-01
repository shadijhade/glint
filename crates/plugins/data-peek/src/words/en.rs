//! English.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "{name} ({n} rows)",
        Counted(&[(One, "{name} ({n} row)"), (Other, "{name} ({n} rows)")]),
    ),
    (
        "All {n} rows are counted.",
        Counted(&[(One, "The only row is counted."), (Other, "All {n} rows are counted.")]),
    ),
    (
        "The first {n} rows are counted.",
        Counted(&[
            (One, "The first row is counted."),
            (Other, "The first {n} rows are counted."),
        ]),
    ),
    (
        "{n} rows read",
        Counted(&[(One, "{n} row read"), (Other, "{n} rows read")]),
    ),
    (
        "{n} rows in {time} s",
        Counted(&[(One, "{n} row in {time} s"), (Other, "{n} rows in {time} s")]),
    ),
    (
        "More than {n} rows",
        Counted(&[(One, "More than {n} row"), (Other, "More than {n} rows")]),
    ),
    (
        "The {n} new files go beside the old ones.",
        Counted(&[
            (One, "The new file goes beside the old one."),
            (Other, "The new files go beside the old ones."),
        ]),
    ),
    (
        "{name}: {n} rows",
        Counted(&[(One, "{name}: {n} row"), (Other, "{name}: {n} rows")]),
    ),
    (
        "{n} files are made",
        Counted(&[(One, "The file is made"), (Other, "{n} files are made")]),
    ),
    (
        "{made} of {n} files are made",
        Counted(&[(One, "The file isn't made"), (Other, "{made} of {n} files are made")]),
    ),
    (
        "{n} lines above the table are left out",
        Counted(&[
            (One, "A line above the table is left out"),
            (Other, "{n} lines above the table are left out"),
        ]),
    ),
    (
        "{n} lines aren't JSON and are left out. The first one is line {line}",
        Counted(&[
            (One, "Line {line} isn't JSON and is left out"),
            (
                Other,
                "{n} lines aren't JSON and are left out. The first one is line {line}",
            ),
        ]),
    ),
    (
        "{name} takes {n} values",
        Counted(&[(One, "{name} takes {n} value"), (Other, "{name} takes {n} values")]),
    ),
    (
        "{name} takes {n} values or more",
        Counted(&[
            (One, "{name} takes {n} value or more"),
            (Other, "{name} takes {n} values or more"),
        ]),
    ),
    (
        "{number} means the column with this number, and there are {n}",
        Counted(&[
            (One, "{number} means the column with this number, and there is only one"),
            (Other, "{number} means the column with this number, and there are {n}"),
        ]),
    ),
    (
        "There is no table “{name}”. There are {names}",
        Counted(&[
            (One, "There is no table “{name}”. There is only {names}"),
            (Other, "There is no table “{name}”. There are {names}"),
        ]),
    ),
    (
        "There is no column “{name}”. There are {names}",
        Counted(&[
            (One, "There is no column “{name}”. There is only {names}"),
            (Other, "There is no column “{name}”. There are {names}"),
        ]),
    ),
    (
        "There is no file “{file}” here. There are {names}",
        Counted(&[
            (One, "There is no file “{file}” here. There is only {names}"),
            (Other, "There is no file “{file}” here. There are {names}"),
        ]),
    ),
    (
        "Behind UNION, ORDER BY takes a column of the answer. There are {names}",
        Counted(&[
            (
                One,
                "Behind UNION, ORDER BY takes a column of the answer. There is only {names}",
            ),
            (
                Other,
                "Behind UNION, ORDER BY takes a column of the answer. There are {names}",
            ),
        ]),
    ),
    (
        "There are {n} values here, and {first} in the first brackets",
        Counted(&[
            (One, "There is {n} value here, and {first} in the first brackets"),
            (Other, "There are {n} values here, and {first} in the first brackets"),
        ]),
    ),
    (
        "This SELECT has {n} columns, and the first one has {first}",
        Counted(&[
            (One, "This SELECT has {n} column, and the first one has {first}"),
            (Other, "This SELECT has {n} columns, and the first one has {first}"),
        ]),
    ),
];
