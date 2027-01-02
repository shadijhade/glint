//! Reads the tables of winget and Scoop. Neither has another output for them, so the columns are found as a person finds them:
//! they begin where the words above the dashes do.

use glint_plugin::letters::{is_space, trimmed};
use std::collections::BTreeMap;
use unicode_segmentation::UnicodeSegmentation;

/// A table of winget's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// The line above its heads, which can say what it is about.
    pub above: String,
    /// What stands in its rows, column by column.
    pub rows: Vec<Vec<String>>,
}

/// What takes two places in a terminal: the letters of Chinese, Japanese and Korean, and emoji, but for flags.
const WIDE: [(char, char); 89] = [
    ('\u{1100}', '\u{115f}'),
    ('\u{231a}', '\u{231b}'),
    ('\u{23e9}', '\u{23ec}'),
    ('\u{23f0}', '\u{23f0}'),
    ('\u{23f3}', '\u{23f3}'),
    ('\u{25fd}', '\u{25fe}'),
    ('\u{2614}', '\u{2615}'),
    ('\u{2648}', '\u{2653}'),
    ('\u{267f}', '\u{267f}'),
    ('\u{2693}', '\u{2693}'),
    ('\u{26a1}', '\u{26a1}'),
    ('\u{26aa}', '\u{26ab}'),
    ('\u{26bd}', '\u{26be}'),
    ('\u{26c4}', '\u{26c5}'),
    ('\u{26ce}', '\u{26ce}'),
    ('\u{26d4}', '\u{26d4}'),
    ('\u{26ea}', '\u{26ea}'),
    ('\u{26f2}', '\u{26f3}'),
    ('\u{26f5}', '\u{26f5}'),
    ('\u{26fa}', '\u{26fa}'),
    ('\u{26fd}', '\u{26fd}'),
    ('\u{2705}', '\u{2705}'),
    ('\u{270a}', '\u{270b}'),
    ('\u{2728}', '\u{2728}'),
    ('\u{274c}', '\u{274c}'),
    ('\u{274e}', '\u{274e}'),
    ('\u{2753}', '\u{2755}'),
    ('\u{2757}', '\u{2757}'),
    ('\u{2795}', '\u{2797}'),
    ('\u{27b0}', '\u{27b0}'),
    ('\u{27bf}', '\u{27bf}'),
    ('\u{2b1b}', '\u{2b1c}'),
    ('\u{2b50}', '\u{2b50}'),
    ('\u{2b55}', '\u{2b55}'),
    ('\u{2e80}', '\u{a4cf}'),
    ('\u{ac00}', '\u{d7a3}'),
    ('\u{f900}', '\u{faff}'),
    ('\u{fe30}', '\u{fe6f}'),
    ('\u{ff01}', '\u{ff60}'),
    ('\u{ffe0}', '\u{ffe6}'),
    ('\u{17000}', '\u{1b2ff}'),
    ('\u{1f004}', '\u{1f004}'),
    ('\u{1f0cf}', '\u{1f0cf}'),
    ('\u{1f18e}', '\u{1f18e}'),
    ('\u{1f191}', '\u{1f19a}'),
    ('\u{1f201}', '\u{1f201}'),
    ('\u{1f21a}', '\u{1f21a}'),
    ('\u{1f22f}', '\u{1f22f}'),
    ('\u{1f232}', '\u{1f236}'),
    ('\u{1f238}', '\u{1f23a}'),
    ('\u{1f250}', '\u{1f251}'),
    ('\u{1f300}', '\u{1f320}'),
    ('\u{1f32d}', '\u{1f335}'),
    ('\u{1f337}', '\u{1f37c}'),
    ('\u{1f37e}', '\u{1f393}'),
    ('\u{1f3a0}', '\u{1f3ca}'),
    ('\u{1f3cf}', '\u{1f3d3}'),
    ('\u{1f3e0}', '\u{1f3f0}'),
    ('\u{1f3f4}', '\u{1f3f4}'),
    ('\u{1f3f8}', '\u{1f43e}'),
    ('\u{1f440}', '\u{1f440}'),
    ('\u{1f442}', '\u{1f4fc}'),
    ('\u{1f4ff}', '\u{1f53d}'),
    ('\u{1f54b}', '\u{1f54e}'),
    ('\u{1f550}', '\u{1f567}'),
    ('\u{1f57a}', '\u{1f57a}'),
    ('\u{1f595}', '\u{1f596}'),
    ('\u{1f5a4}', '\u{1f5a4}'),
    ('\u{1f5fb}', '\u{1f64f}'),
    ('\u{1f680}', '\u{1f6c5}'),
    ('\u{1f6cc}', '\u{1f6cc}'),
    ('\u{1f6d0}', '\u{1f6d2}'),
    ('\u{1f6d5}', '\u{1f6d8}'),
    ('\u{1f6dc}', '\u{1f6df}'),
    ('\u{1f6eb}', '\u{1f6ec}'),
    ('\u{1f6f4}', '\u{1f6fc}'),
    ('\u{1f7e0}', '\u{1f7eb}'),
    ('\u{1f7f0}', '\u{1f7f0}'),
    ('\u{1f90c}', '\u{1f93a}'),
    ('\u{1f93c}', '\u{1f945}'),
    ('\u{1f947}', '\u{1f9ff}'),
    ('\u{1fa70}', '\u{1fa7c}'),
    ('\u{1fa80}', '\u{1fa8a}'),
    ('\u{1fa8e}', '\u{1fac6}'),
    ('\u{1fac8}', '\u{1fac8}'),
    ('\u{1facd}', '\u{1fadc}'),
    ('\u{1fadf}', '\u{1faea}'),
    ('\u{1faef}', '\u{1faf8}'),
    ('\u{20000}', '\u{3fffd}'),
];

/// The heads of two words that Korean has. Versions such as `7.30 (55)` can have a blank just where these have it.
const TWO_WORDS: [(&str, &str); 2] = [("사용 가능", "사용_가능"), ("장치 ID", "장치_ID")];

/// The letters of a line by the places that they have in a terminal. After a wide one there is a place with nothing.
type Places<'a> = Vec<&'a str>;

/// The tables of winget in `lines`. Their heads are in the language of Windows, and other lines can follow at once.
#[must_use]
pub fn winget_tables(lines: &[String]) -> Vec<Table> {
    let is_dashes = |line: &str| line.len() >= 4 && line.bytes().all(|sign| sign == b'-');
    let dashes: Vec<usize> = (1..lines.len()).filter(|at| is_dashes(&lines[*at])).collect();
    let table = |(number, at): (usize, &usize)| {
        let heads = TWO_WORDS
            .iter()
            .fold(lines[at - 1].clone(), |heads, (two, one)| heads.replace(two, one));
        let heads = places_of(&heads);
        let starts: Vec<usize> = (0..heads.len()).filter(|place| begins_at(&heads, *place)).collect();
        let end = dashes.get(number + 1).map_or(lines.len(), |next| next - 1);
        let rows = rows_of(lines.get(at + 1..end).unwrap_or_default(), starts.get(1).copied());
        // A head can have two words, but only a column has values that begin below its word, with a space before all.
        let is_column = |start: &usize| {
            rows.iter().all(|row| is_blank_before(row, *start)) && rows.iter().any(|row| begins_at(row, *start))
        };
        let columns: Vec<usize> = starts.into_iter().filter(is_column).collect();
        Table {
            above: at.checked_sub(2).map(|above| lines[above].clone()).unwrap_or_default(),
            rows: rows.iter().map(|row| cells_of(row, &columns)).collect(),
        }
    };
    dashes.iter().enumerate().map(table).collect()
}

/// The rows among `lines`, by places. Each has the name that winget has for a program at the place `id`.
fn rows_of(lines: &[String], id: Option<usize>) -> Vec<Places<'_>> {
    // One without isn't the end of them: it can have an emoji that is newer than winget, which gives it less room.
    let has_id = |row: &Places<'_>| {
        let at = id.unwrap_or(0);
        is_blank_before(row, at) && begins_with_id(&row.get(at..).unwrap_or_default().concat())
    };
    lines.iter().map(|line| places_of(line)).filter(has_id).collect()
}

/// Whether `text` begins with a name of winget's for a program: `Mozilla.Firefox`, `9NP49GZ57VX6` in the Store, `ARP\…` for one
/// from elsewhere.
fn begins_with_id(text: &str) -> bool {
    let word = text.split(is_space).next().unwrap_or_default();
    let is_store = word.len() >= 12
        && word
            .bytes()
            .all(|sign| sign.is_ascii_uppercase() || sign.is_ascii_digit());
    let after_first = word
        .char_indices()
        .skip(1)
        .map(|(at, letter)| (letter, word.len() - at));
    let is_cut_or_has_dot = |(letter, left): (char, usize)| letter == '…' || (letter == '.' && left > 1);
    text.starts_with("ARP\\") || text.starts_with("MSIX\\") || is_store || { after_first }.any(is_cut_or_has_dot)
}

fn places_of(line: &str) -> Places<'_> {
    let places = line.graphemes(true).flat_map(|letter| {
        let is_wide = letter.chars().next().is_some_and(is_wide);
        std::iter::once(letter).chain(is_wide.then_some(""))
    });
    places.collect()
}

fn is_wide(letter: char) -> bool {
    let after = WIDE.partition_point(|(first, _)| *first <= letter);
    after > 0 && letter <= WIDE[after - 1].1
}

/// Whether nothing stands right before a place, which is so at the beginning of a line too.
fn is_blank_before(row: &Places<'_>, place: usize) -> bool {
    place
        .checked_sub(1)
        .and_then(|before| row.get(before))
        .is_none_or(|before| *before == " ")
}

fn begins_at(row: &Places<'_>, place: usize) -> bool {
    row.get(place).is_some_and(|letter| *letter != " ") && is_blank_before(row, place)
}

fn cells_of(row: &Places<'_>, columns: &[usize]) -> Vec<String> {
    let ends = columns.iter().skip(1).copied().chain([usize::MAX]);
    let cell = |(start, end): (&usize, usize)| {
        let places = row.get(*start..end.min(row.len())).unwrap_or_default();
        trimmed(&places.concat()).to_owned()
    };
    columns.iter().zip(ends).map(cell).collect()
}

/// A row of a table that PowerShell has written, by the heads of its columns.
pub type Row = BTreeMap<String, String>;

/// The rows of the PowerShell table in `lines`. Columns on the right are missing where it was too wide.
#[must_use]
#[expect(
    clippy::disallowed_methods,
    reason = "it is a part of a text, not a name of Windows'"
)]
pub fn powershell_table(lines: &[String]) -> Vec<Row> {
    let Some(dashes) = lines
        .iter()
        .position(|line| is_line_of_dashes(line))
        .filter(|at| *at > 0)
    else {
        return Vec::new();
    };
    let is_begin = |at: &usize| {
        let line = lines[dashes].as_bytes();
        line[*at] == b'-' && (*at == 0 || line[*at - 1] != b'-')
    };
    let starts: Vec<usize> = (0..lines[dashes].len()).filter(is_begin).collect();
    let cells = |line: &str| -> Vec<String> {
        // It counts as Windows does: a sign beyond the first 65,536 has two places.
        let units: Vec<u16> = line.encode_utf16().collect();
        let ends = starts.iter().skip(1).copied().chain([usize::MAX]);
        let cell = |(start, end): (&usize, usize)| {
            let part = units.get(*start..end.min(units.len())).unwrap_or_default();
            trimmed(&String::from_utf16_lossy(part)).to_owned()
        };
        starts.iter().zip(ends).map(cell).collect()
    };
    let heads = cells(&lines[dashes - 1]);
    let rows = lines[dashes + 1..].iter().take_while(|line| !trimmed(line).is_empty());
    rows.map(|line| heads.iter().cloned().zip(cells(line)).collect())
        .collect()
}

/// `---- -------`: groups of dashes with spaces between them.
fn is_line_of_dashes(line: &str) -> bool {
    let line = line.trim_end_matches(is_space);
    line.starts_with('-') && line.ends_with('-') && line.bytes().all(|sign| sign == b'-' || sign == b' ')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_owned).collect()
    }

    fn rows(text: &str) -> Vec<Vec<String>> {
        let table = winget_tables(&lines(text)).into_iter().next();
        table.expect("a table").rows
    }

    /// Lines that `winget upgrade --include-unknown` of winget 1.30 wrote, all in their places.
    const UPGRADES: &str = "\
Name                          Id                                 Version       Available      Source
----------------------------------------------------------------------------------------------------
Google Cloud SDK              Google.CloudSDK                    Unknown       596.0.1        winget
PowerToys (Preview) x64       Microsoft.PowerToys                0.102.3290.0  0.103.3551     winget
Zoom Workplace                Zoom.Zoom.EXE                      7.2.5 (51704) 7.3.0 (55624)  winget
22 upgrades available.

The following packages have an upgrade available, but require explicit targeting for upgrade:
Name    Id              Version  Available Source
-------------------------------------------------
Discord Discord.Discord 1.0.9251 1.0.9275  winget
";

    #[test]
    fn a_table_of_winget_is_read_with_the_line_above_it_and_without_those_that_follow() {
        let tables = winget_tables(&lines(UPGRADES));
        let [first, second] = tables.as_slice() else {
            panic!("{} tables", tables.len());
        };
        assert_eq!(
            first.rows[0],
            ["Google Cloud SDK", "Google.CloudSDK", "Unknown", "596.0.1", "winget"]
        );
        assert_eq!(
            first.rows[2],
            [
                "Zoom Workplace",
                "Zoom.Zoom.EXE",
                "7.2.5 (51704)",
                "7.3.0 (55624)",
                "winget"
            ]
        );
        assert_eq!((first.rows.len(), first.above.as_str()), (3, ""));
        assert_eq!(
            second.rows,
            [["Discord", "Discord.Discord", "1.0.9251", "1.0.9275", "winget"]]
        );
        assert!(second.above.ends_with("explicit targeting for upgrade:"));
    }

    #[test]
    fn a_letter_of_chinese_and_an_emoji_take_two_places_and_a_mark_takes_none() {
        let found = rows(
            "Name                             Id                                        Version         Match        Source\n\
             --------------------------------------------------------------------------------------------------------------\n\
             Tencent Meeting                  Tencent.TencentMeeting                    3.50.0.441      Tag: tencent winget\n\
             腾讯视频                         Tencent.TencentVideo                      11.195.4346.0   Tag: tencent winget\n\
             Octop                            Tencent.Octop                             1.0.3b4                      winget",
        );
        assert_eq!(
            found[1],
            [
                "腾讯视频",
                "Tencent.TencentVideo",
                "11.195.4346.0",
                "Tag: tencent",
                "winget"
            ]
        );
        assert_eq!(found[2], ["Octop", "Tencent.Octop", "1.0.3b4", "", "winget"]);
        let marked = "Name      Id    Version\n-----------------------\n🎬 Films  A.One 1\nCafe\u{301} Bar  B.Two 2";
        assert_eq!(
            rows(marked),
            [["🎬 Films", "A.One", "1"], ["Cafe\u{301} Bar", "B.Two", "2"]]
        );
    }

    #[test]
    fn a_letter_that_winget_measures_otherwise_hides_none_of_the_rows_below_it() {
        // The second emoji is newer than Windows, which gives it one place. A flag takes one.
        let found = rows(
            "Name             Id           Version\n\
             -------------------------------------\n\
             7-Zip            7zip.7zip    26.06\n\
             \u{1f1fa}\u{1f1e6} Radio          Some.Radio   1.0\n\
             \u{1fadf} Splash         Some.Splash  2.0\n\
             VLC media player VideoLAN.VLC 3.0.24\n\
             4 packages.",
        );
        let ids: Vec<&str> = found.iter().map(|row| row[1].as_str()).collect();
        assert_eq!(ids, ["7zip.7zip", "Some.Radio", "VideoLAN.VLC"]);
    }

    #[test]
    fn a_head_can_have_two_words_and_a_version_a_blank_below_that() {
        let found = rows(
            "이름  ID         버전   사용 가능 원본\n\
             --------------------------------------\n\
             7-Zip 7zip.7zip  25.01  26.06     winget\n\
             Git   Git.Git    2.56.1           winget\n\
             Zoom  Zoom.Zoom  7.2    7.30 (55) winget",
        );
        assert_eq!(found[1], ["Git", "Git.Git", "2.56.1", "", "winget"]);
        assert_eq!(found[2], ["Zoom", "Zoom.Zoom", "7.2", "7.30 (55)", "winget"]);
        // Also when no other row shows that.
        let alone = "이름 장치 ID   버전 사용 가능\n-----------------------------\nZoom Zoom.Zoom 7.2  7.30 (55)";
        assert_eq!(rows(alone), [["Zoom", "Zoom.Zoom", "7.2", "7.30 (55)"]]);
    }

    #[test]
    fn a_row_is_what_has_a_name_of_winget_s_in_its_place() {
        for id in [
            "7zip.7zip",
            "9NP49GZ57VX6",
            "ARP\\Machine\\X64\\Microsoft SQL",
            "MSIX\\Microsoft.WindowsCalcula…",
            "Micro…",
            "a.b c",
        ] {
            assert!(begins_with_id(id), "{id}");
        }
        for other in [
            "",
            " a.b",
            "upgrades available.",
            ".b",
            "9NP49GZ57VX",
            "9NP49GZ57vx6",
            "…",
            "a b.c",
        ] {
            assert!(!begins_with_id(other), "{other}");
        }
    }

    #[test]
    fn what_is_no_table_gives_none_and_a_table_can_have_no_rows() {
        assert_eq!(winget_tables(&[]), []);
        for text in [
            "-----",
            "No installed package found matching input criteria.\n",
            "Name\n---",
        ] {
            assert_eq!(winget_tables(&lines(text)), []);
        }
        let empty = Table {
            above: String::new(),
            rows: Vec::new(),
        };
        assert_eq!(
            winget_tables(&lines("Name Id Version\n---------------\nNothing is there.")),
            [empty]
        );
    }

    #[test]
    fn a_table_of_powershell_is_read_by_its_heads_as_far_as_it_had_room_for_them() {
        // Written by `scoop status`.
        let found = powershell_table(&lines(
            "WARN  Scoop out of date. Run 'scoop update' to get the latest changes.\n\n\
             Name       Installed Version Latest Version Missing Dependencies Info\n\
             ----       ----------------- -------------- -------------------- ----\n\
             glint      0.26.0            0.27.0\n\
             7zip       26.05             26.06                               Held package\n\n\
             Something else",
        ));
        let texts = |head: &str| found.iter().map(|row| row[head].as_str()).collect::<Vec<_>>();
        assert_eq!(texts("Name"), ["glint", "7zip"]);
        assert_eq!(texts("Latest Version"), ["0.27.0", "26.06"]);
        assert_eq!(texts("Info"), ["", "Held package"]);
        let narrow = powershell_table(&lines("Name Version\n---- -------\n7zip 26.06"));
        assert_eq!((narrow[0]["Version"].as_str(), narrow[0].get("Info")), ("26.06", None));
        assert_eq!(powershell_table(&lines("WARN  No matches found.")), []);
        assert_eq!(powershell_table(&lines("---- ----\na b")), []);
    }
}
